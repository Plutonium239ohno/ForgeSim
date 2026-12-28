//! The layers inside the world (see `world::Layer`): what passes between
//! them where they overlap. Heat: cells at the same place on different
//! layers touch face to face (the world's open gas, where it's empty
//! there, counts as one), each layer with the next one that has something
//! there. Vapour made on a layer joins the world's air where the world is
//! open at that place (till then it drifts about its own layer). And
//! ports: what goes into one comes out at the same place on another layer.

use crate::heat::{flow, h_conv};
use crate::mat::{self, Kind, DX, EMPTY, FACE};
use crate::world::{TILE, World};
use rayon::prelude::*;

/// A temperature change (K) that wakes a tile.
const SETTLED: f32 = 1e-3;

#[derive(Clone, Copy)]
struct Ptr(*mut f32);
unsafe impl Send for Ptr {}
unsafe impl Sync for Ptr {}

/// Heat between layers at the same place.
pub fn couple(w: &mut World, live: &[u8], dt: f32) {
    if live.is_empty() {
        return;
    }
    let (width, h) = (w.w, w.h);
    let tw = w.act.tw;
    let gas_on = w.gas_active();
    let cg = w.gas_capacity();
    // Worked on: tiles where anything's awake or unsettled, on any layer.
    let mut on: Vec<bool> = (0..w.act.awake.len()).map(|t| w.act.awake[t] || !w.act.still[t] || w.air_awake.get(t).copied().unwrap_or(false)).collect();
    for &k in live {
        let a = &w.layers[k as usize - 1].act;
        for (t, o) in on.iter_mut().enumerate() {
            *o |= a.awake[t] || !a.still[t];
        }
    }
    let lt: Vec<Ptr> = live.iter().map(|&k| Ptr(w.layers[k as usize - 1].t.as_mut_ptr())).collect();
    let wt = Ptr(w.t.as_mut_ptr());
    let wg = Ptr(w.gt.as_mut_ptr());
    let wr: &World = w;
    (0..h).into_par_iter().for_each(|y| {
        let ty = y / TILE;
        // (Each place touched by this row only: no two rows share one.)
        let (lt, wt, wg) = (&lt, wt, wg);
        for tx in 0..tw {
            if !on[ty * tw + tx] {
                continue;
            }
            for x in tx * TILE..((tx + 1) * TILE).min(width) {
                let i = y * width + x;
                if !live.iter().any(|&k| wr.layers[k as usize - 1].mat[i] != EMPTY) {
                    continue;
                }
                // The things at this place, front to back: (layer index
                // in `live` + 1, or 0 the world; temperature; capacity;
                // conductivity; gas?).
                let mut c: [(usize, f32, f32, f32, bool); 5] = [(0, 0.0, 0.0, 0.0, false); 5];
                let mut n = 0;
                let m0 = wr.mat[i];
                // (A pump at the place takes no part: it takes no heat.)
                if mat::insulated(m0) {
                } else if m0 != EMPTY {
                    let t = unsafe { *wt.0.add(i) };
                    c[n] = (0, t, wr.cap_of(m0, wr.aux[i]), wr.cond_of(m0, wr.aux[i], t), false);
                    n += 1;
                } else if gas_on && wr.gd[i] >= 0.0 && wr.body[i] == 0 {
                    c[n] = (0, unsafe { *wg.0.add(i) }, cg * wr.gas_amount(i), 0.0, true);
                    n += 1;
                }
                for (q, &k) in live.iter().enumerate() {
                    let l = &wr.layers[k as usize - 1];
                    let m = l.mat[i];
                    if m == EMPTY || mat::insulated(m) {
                        continue;
                    }
                    let t = unsafe { *lt[q].0.add(i) };
                    c[n] = (q + 1, t, wr.cap_of(m, l.aux[i]), wr.cond_of(m, l.aux[i], t), false);
                    n += 1;
                }
                if n < 2 {
                    continue;
                }
                let mut d = [0.0f32; 5];
                for p in 0..n - 1 {
                    let (a, b) = (c[p], c[p + 1]);
                    let g = if a.4 {
                        h_conv(0.0) * FACE
                    } else {
                        2.0 * (a.3 * b.3) / (a.3 + b.3).max(1e-9) * DX
                    };
                    let q = flow(g, dt, a.1, b.1, a.2, b.2);
                    d[p] -= q;
                    d[p + 1] += q;
                }
                for p in 0..n {
                    if d[p] == 0.0 {
                        continue;
                    }
                    let (who, t, cap, _, gas) = c[p];
                    let dtk = d[p] / cap.max(1e-12);
                    let nt = (t + dtk).max(1.0);
                    unsafe {
                        if who == 0 {
                            if gas {
                                *wg.0.add(i) = nt;
                                *wt.0.add(i) = nt;
                            } else {
                                *wt.0.add(i) = nt;
                            }
                        } else {
                            *lt[who - 1].0.add(i) = nt;
                        }
                    }
                    if dtk.abs() > SETTLED {
                        if who == 0 {
                            wr.mark(i);
                        } else {
                            wr.layers[live[who - 1] as usize - 1].act.mark(i);
                        }
                    }
                }
            }
        }
    });
}

/// Turbines on layers: the power the air gave them (worked out with the
/// world's, at their places).
pub fn turbines(w: &mut World, live: &[u8]) {
    for &k in live {
        let l = &mut w.layers[k as usize - 1];
        let spans = l.act.spans.clone();
        for y in 0..w.h {
            for &(x0, x1) in &spans[y / TILE] {
                for i in y * w.w + x0..y * w.w + x1 {
                    if l.mat[i] == mat::TURBINE && w.mat[i] != mat::TURBINE {
                        // (Kept there too: the air smooths it step to step.)
                        l.power[i] = w.power[i];
                    }
                }
            }
        }
    }
}

/// Vapour on a layer, where the world is open at its place, joins the
/// world's air there (it's the air of every layer).
pub fn vent(w: &mut World, live: &[u8]) {
    let amb = w.settings.ambient;
    for &k in live {
        let li = k as usize - 1;
        let spans = w.layers[li].act.spans.clone();
        for y in 0..w.h {
            for &(x0, x1) in &spans[y / TILE] {
                for x in x0..x1 {
                    let i = y * w.w + x;
                    let m = w.layers[li].mat[i];
                    if m == EMPTY || m == mat::FIRE || mat::get(m).kind != Kind::Gas || w.layers[li].body[i] != 0 {
                        continue;
                    }
                    if w.mat[i] != EMPTY || w.body[i] != 0 || w.gd[i] < 0.0 {
                        continue;
                    }
                    let l = &mut w.layers[li];
                    let (t, aux, latent) = (l.t[i], l.aux[i], l.latent[i]);
                    l.clear_cell(i);
                    w.mark(i);
                    // At the pressure that was there (the air at the place
                    // gives way to it).
                    let p = w.pr[i].max(0.0);
                    // (One of the air's own gases: mixed into the air
                    // there, a cell's worth more.)
                    if let Some(g) = crate::gases::of(m, aux)
                        && crate::gases::carried(m)
                        && !w.settings.atmosphere.is_vacuum()
                    {
                        crate::gases::add(w, i, g, (p.max(0.2) * amb / t.max(1.0)).max(1e-4), t);
                        continue;
                    }
                    w.mat[i] = m;
                    w.t[i] = t;
                    w.aux[i] = aux;
                    w.latent[i] = latent;
                    w.fuel[i] = 1.0;
                    w.gt[i] = t;
                    w.gd[i] = (p * amb / t.max(1.0)).max(1e-4);
                }
            }
        }
    }
}

/// Set down what's on its way to another layer (through ports and pump
/// lines that cross): at its cell there, or the nearest free one (two may
/// arrive at once), or lost with no room at all.
pub fn ports(w: &mut World) {
    if w.transfers.is_empty() {
        return;
    }
    let amb = w.settings.ambient;
    let list = std::mem::take(&mut w.transfers);
    for tr in &list {
        let to = tr.to;
        let (mats, bodies) = if to == 0 { (&w.mat, &w.body) } else { (&w.layers[to as usize - 1].mat, &w.layers[to as usize - 1].body) };
        let Some(j) = room(mats, bodies, w.w, w.h, tr.dst as usize) else {
            w.drained += 1;
            continue;
        };
        let kind = mat::get(tr.mat).kind;
        if to == 0 {
            if kind == Kind::Gas
                && let Some(g) = crate::gases::of(tr.mat, tr.aux)
                && crate::gases::carried(tr.mat)
                && !w.settings.atmosphere.is_vacuum()
                && w.mat[j] == EMPTY
            {
                // (One of the air's own gases: into the air there.)
                let p = if w.gd[j] >= 0.0 { w.pr[j].max(0.2) } else { 1.0 };
                crate::gases::add(w, j, g, (p * amb / tr.t.max(1.0)).max(1e-4), tr.t);
            } else if kind == Kind::Gas {
                let p = if w.gd[j] >= 0.0 { w.pr[j].max(0.0) } else { 1.0 };
                w.mark(j);
                (w.mat[j], w.t[j], w.aux[j], w.latent[j], w.fuel[j]) = (tr.mat, tr.t, tr.aux, tr.latent, tr.fuel);
                w.gt[j] = tr.t;
                w.gd[j] = (p * amb / tr.t.max(1.0)).max(1e-4);
            } else {
                w.displace_gas(j);
                (w.mat[j], w.t[j], w.aux[j], w.latent[j], w.fuel[j]) = (tr.mat, tr.t, tr.aux, tr.latent, tr.fuel);
                if !mat::gas_open(tr.mat) {
                    w.gd[j] = -1.0;
                    w.u[j] = 0.0;
                    w.v[j] = 0.0;
                }
            }
            w.moved[j] = w.frame;
        } else {
            let frame = w.frame;
            let l = &mut w.layers[to as usize - 1];
            (l.mat[j], l.t[j], l.aux[j], l.latent[j], l.fuel[j]) = (tr.mat, tr.t, tr.aux, tr.latent, tr.fuel);
            l.moved[j] = frame;
            l.act.mark(j);
            l.used += 1;
            l.rev = l.rev.wrapping_add(1);
        }
    }
    w.transfers = list;
    w.transfers.clear();
}

/// Cell i if it's free on these cells, else the nearest free one within a
/// few cells.
fn room(mats: &[mat::Mat], bodies: &[u16], w: usize, h: usize, i: usize) -> Option<usize> {
    if mats[i] == EMPTY && bodies[i] == 0 {
        return Some(i);
    }
    let (x, y) = ((i % w) as i32, (i / w) as i32);
    for r in 1..=3i32 {
        for dy in -r..=r {
            for dx in -r..=r {
                if dx.abs() != r && dy.abs() != r {
                    continue;
                }
                let (nx, ny) = (x + dx, y + dy);
                if nx < 0 || ny < 0 || nx >= w as i32 || ny >= h as i32 {
                    continue;
                }
                let j = ny as usize * w + nx as usize;
                if mats[j] == EMPTY && bodies[j] == 0 {
                    return Some(j);
                }
            }
        }
    }
    None
}
