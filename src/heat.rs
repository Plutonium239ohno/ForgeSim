//! Heat: conduction between neighbouring cells (each material at its real
//! conductivity), exchange with the gas, thermal radiation across empty
//! space, and changes of phase with their latent heat.
//!
//! Cells are DX cubes: two touching cells exchange G·ΔT watts with
//! G = k·DX² / DX = k·DX (k the harmonic mean of theirs).

use crate::mat::{self, Kind, DX, EMPTY, FACE};
use crate::world::{Edges, TILE, World};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use rayon::prelude::*;

const SIGMA: f32 = 5.670_374e-8;
/// No pair may move more than this share of what would even them out in
/// one step (each cell has four pairs: their sum stays below 1, stable).
const LIMIT: f32 = 0.2;
/// A temperature changing less than this in a step (K: 0.06 K a second)
/// leaves its tile asleep for the rest of the world.
const SETTLED: f32 = 1e-3;
/// Heat itself stops only where it changes less than this in a step (K:
/// two kelvin an hour): there, settled, the tile's left out till woken,
/// but for those beside unsettled ones (so heat can still reach it). (Heat
/// moved every other step instead, twice as far, the gas warming in jumps,
/// cost the air's pressure solve a fifth more work.)
const STILL: f32 = 1e-5;

/// Heat moved from a (temperature ta, capacity ca) to b in time dt over
/// conductance g, kept stable. Exactly antisymmetric in (a, b), so cells
/// working it out from either side agree to the bit.
#[inline]
pub(crate) fn flow(g: f32, dt: f32, ta: f32, tb: f32, ca: f32, cb: f32) -> f32 {
    let q = g * dt * (ta - tb);
    let even = (ta - tb) * (ca * cb / (ca + cb));
    if even > 0.0 { q.min(LIMIT * even) } else { q.max(LIMIT * even) }
}

/// Convective heat transfer coefficient between a surface and the gas
/// (W/m²K): still gas ~10, faster flow more (speed in cells/s).
#[inline]
pub(crate) fn h_conv(speed: f32) -> f32 {
    12.0 + 0.3 * speed
}

#[inline]
fn speed(w: &World, i: usize) -> f32 {
    (w.u[i] * w.u[i] + w.v[i] * w.v[i]).sqrt()
}

#[inline]
fn gas_amount(gd: &[f32], i: usize) -> f32 {
    gd[i].clamp(0.05, 50.0)
}

/// Materials that hold gas inside them (vapours, fans, turbines) trade
/// heat with it.
#[inline]
fn holds_gas(m: mat::Mat) -> bool {
    m != EMPTY && mat::gas_open(m)
}

pub fn conduct(w: &mut World, dt: f32) {
    let gas_on = w.gas_active();
    let w_slice = w.slice;
    let cg = w.gas_capacity();
    let kg = w.settings.atmosphere.gas().k;
    let (width, h, n) = (w.w, w.h, w.mat.len());
    let wrap = w.settings.edges == Edges::Wrap;
    // Worked on: the awake tiles and the ring about them (a face counts if
    // either side is awake, for both: what one gains the other loses).
    let tw = w.act.tw;
    let mut awake = w.act.awake.clone();
    for (a, &b) in awake.iter_mut().zip(&w.air_awake) {
        *a |= b;
    }
    // Worked on: tiles awake or unsettled, and those beside them. A face
    // counts with both sides worked on (what one gains the other loses).
    let unsettled: Vec<bool> = awake.iter().zip(&w.act.still).map(|(&a, &s)| a || !s).collect();
    let on = w.act.grown(&unsettled, wrap);
    let spans = w.act.spans_of(&on, width);
    let sp = |y: usize| spans[y / TILE].as_slice();
    let tile = w.act.tiler();
    let worked = |j: usize| on[tile(j)];
    // Each cell's heat capacity and conductivity, worked out once.
    let mut cap = std::mem::take(&mut w.scratch);
    let mut cond = std::mem::take(&mut w.scratch2);
    cap.resize(n, 0.0);
    cond.resize(n, 0.0);
    {
        let wr: &World = w;
        cap.par_chunks_mut(width).zip(cond.par_chunks_mut(width)).enumerate().for_each(|(y, (cr, kr))| {
            for x in sp(y).iter().flat_map(|&(a, b)| a..b) {
                let i = y * width + x;
                if wr.mat[i] == EMPTY {
                    cr[x] = cg * wr.gas_amount(i);
                    kr[x] = 0.0;
                } else {
                    cr[x] = wr.cap(i);
                    kr[x] = if mat::insulated(wr.mat[i]) { 0.0 } else { wr.cond(i) };
                }
            }
        });
    }
    let mut de = std::mem::take(&mut w.de);
    let mut dg = std::mem::take(&mut w.scratch3);
    de.resize(n, 0.0);
    dg.resize(n, 0.0);
    {
        let wr: &World = w;
        let (cap, cond) = (&cap, &cond);
        de.par_chunks_mut(width).zip(dg.par_chunks_mut(width)).enumerate().for_each(|(y, (er, gr))| {
            let row = y * width;
            let up = if y > 0 { Some(row - width) } else if wrap { Some((h - 1) * width) } else { None };
            let dn = if y + 1 < h { Some(row + width) } else if wrap { Some(0) } else { None };
            for x in sp(y).iter().flat_map(|&(a, b)| a..b) {
                let i = row + x;
                let (mut e, mut g) = (0.0, 0.0);
                let mi = wr.mat[i];
                let empty_i = mi == EMPTY;
                // The gas in it (or beside it): its heat capacity goes as
                // how much of it there is.
                let cgi = cg * wr.gas_amount(i);
                let (ti, ci, ki) = if empty_i { (wr.gt[i], cgi, 0.0) } else { (wr.t[i], cap[i], cond[i]) };
                if gas_on && holds_gas(mi) {
                    let q = flow(4.0 * h_conv(speed(wr, i)) * FACE, dt, ti, wr.gt[i], ci, cgi);
                    e -= q;
                    g += q;
                }
                let r = if x + 1 < width { Some(i + 1) } else if wrap { Some(row) } else { None };
                let l = if x > 0 { Some(i - 1) } else if wrap { Some(row + width - 1) } else { None };
                for j in [r, l, dn.map(|d| d + x), up.map(|u| u + x)].into_iter().flatten() {
                    if !worked(j) {
                        continue;
                    }
                    let empty_j = wr.mat[j] == EMPTY;
                    match (empty_i, empty_j) {
                        (false, false) => {
                            let kj = cond[j];
                            let gk = 2.0 * (ki * kj) / (ki + kj).max(1e-9) * DX;
                            e -= flow(gk, dt, ti, wr.t[j], ci, cap[j]);
                        }
                        (true, true) => {
                            // (On a layer, the gas is the world's: its
                            // own conduction is done there, once.)
                            if gas_on && w_slice == 0 {
                                // Gas to gas: conduction plus small-scale mixing.
                                g -= flow(kg * DX * 4.0, dt, ti, wr.gt[j], cgi, cap[j]);
                            }
                        }
                        (false, true) => {
                            if gas_on && !mat::insulated(mi) {
                                e -= flow(h_conv(speed(wr, j)) * FACE, dt, ti, wr.gt[j], ci, cap[j]);
                            }
                        }
                        (true, false) => {
                            if gas_on && !mat::insulated(wr.mat[j]) {
                                g -= flow(h_conv(speed(wr, i)) * FACE, dt, ti, wr.t[j], cgi, cap[j]);
                            }
                        }
                    }
                }
                er[x] = e;
                gr[x] = g;
            }
        });
    }
    // Apply (in parallel; each cell only its own). Tiles where anything
    // changed more than SETTLED stay awake.
    let moved: Vec<AtomicBool> = (0..awake.len()).map(|_| AtomicBool::new(false)).collect();
    let stirred: Vec<AtomicBool> = (0..awake.len()).map(|_| AtomicBool::new(false)).collect();
    {
        let (mats, de, dg, cap, gd, moved, stirred) = (&w.mat, &de, &dg, &cap, &w.gd, &moved, &stirred);
        w.t.par_chunks_mut(width).zip(w.gt.par_chunks_mut(width)).enumerate().for_each(|(y, (tr, gr))| {
            let mut big = 0.0f32;
            let mut last_tile = usize::MAX;
            for x in sp(y).iter().flat_map(|&(a, b)| a..b) {
                let i = y * width + x;
                let tile = (y / TILE) * tw + x / TILE;
                if tile != last_tile {
                    if last_tile != usize::MAX && big > SETTLED {
                        moved[last_tile].store(true, Relaxed);
                    }
                    if last_tile != usize::MAX && big > STILL {
                        stirred[last_tile].store(true, Relaxed);
                    }
                    big = 0.0;
                    last_tile = tile;
                }
                if mats[i] != EMPTY {
                    if de[i] != 0.0 {
                        let d = de[i] / cap[i];
                        big = big.max(d.abs());
                        tr[x] = (tr[x] + d).max(1.0);
                    }
                    if gas_on && dg[i] != 0.0 {
                        let d = dg[i] / (cg * gas_amount(gd, i));
                        big = big.max(d.abs());
                        gr[x] = (gr[x] + d).max(1.0);
                    }
                } else if gas_on && (de[i] != 0.0 || dg[i] != 0.0) {
                    // (An empty cell's temperature is its gas's.)
                    let d = (de[i] + dg[i]) / cap[i];
                    big = big.max(d.abs());
                    gr[x] = (gr[x] + d).max(1.0);
                    tr[x] = gr[x];
                }
            }
            if last_tile != usize::MAX && big > SETTLED {
                moved[last_tile].store(true, Relaxed);
            }
            if last_tile != usize::MAX && big > STILL {
                stirred[last_tile].store(true, Relaxed);
            }
        });
    }
    // Settled: asleep, and next to nothing this step.
    for t in 0..awake.len() {
        if on[t] {
            w.act.still[t] = !awake[t] && !stirred[t].load(Relaxed);
        }
    }
    for (t, m) in moved.iter().enumerate() {
        if m.load(Relaxed) {
            w.mark_tile(t);
        }
    }
    w.de = de;
    w.scratch3 = dg;
    w.scratch = cap;
    w.scratch2 = cond;
}

/// Radiation, by sampling: each hot cell with an open face sends its
/// radiation along one random ray each step; whatever the ray hits first
/// (or the surroundings, if it leaves the world) trades heat with it by
/// the Stefan-Boltzmann law. Gas is transparent. Averaged over steps this
/// gives the right view factors; it conserves energy exactly.
pub fn radiate(w: &mut World, dt: f32) {
    const HOT: f32 = 420.0;
    const REACH: usize = 240;
    let amb = w.settings.ambient;
    let amb4 = amb.powi(4);
    let open = |w: &World, i: usize| matches!(mat::get(w.mat[i]).kind, Kind::Empty | Kind::Gas);
    // (A hot cell radiating keeps its tile awake, and wakes what it hits.)
    // (Whether a cell is hot is seen as it's reached: one warmed by a ray
    // earlier in the pass radiates this step too.)
    let spans = w.act.spans.clone();
    for y in 0..w.h {
        for &(x0, x1) in spans[y / crate::world::TILE].iter() {
            for x in x0..x1 {
                let i = y * w.w + x;
                let mi = w.mat[i];
                if mi == EMPTY || w.t[i] < HOT || mat::get(mi).kind == Kind::Gas || mat::insulated(mi) {
                    continue;
                }
                w.mark(i);
                let (x, y) = (i % w.w, i / w.w);
                // Open faces.
                let mut faces = [(0i32, 0i32); 4];
                let mut nf = 0;
                for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                    let o = match w.nb(x, y, dx, dy) {
                        Some(j) => open(w, j),
                        None => true, // facing out of the world
                    };
                    if o {
                        faces[nf] = (dx, dy);
                        nf += 1;
                    }
                }
                if nf == 0 {
                    continue;
                }
                // A ray out of one open face (cosine-weighted about its normal).
                let (nx, ny) = faces[w.rng.below(nf)];
                let s = w.rng.f32() * 2.0 - 1.0; // sin of the angle off the normal
                let c = (1.0 - s * s).sqrt();
                let (dx, dy) = (nx as f32 * c - ny as f32 * s, ny as f32 * c + nx as f32 * s);
                let ti = w.t[i];
                let ei = w.eps(i);
                let area = nf as f32 * FACE;
                let ci = w.cap(i);
                // March the ray.
                let (mut px, mut py) = (x as f32 + 0.5, y as f32 + 0.5);
                let mut hit: Option<usize> = None;
                let (wf, hf) = (w.w as f32, w.h as f32);
                for _ in 0..REACH {
                    px += dx;
                    py += dy;
                    if px < 0.0 || py < 0.0 || px >= wf || py >= hf {
                        if w.settings.edges == Edges::Wrap {
                            px = px.rem_euclid(wf);
                            py = py.rem_euclid(hf);
                        } else {
                            break;
                        }
                    }
                    let j = py as usize * w.w + px as usize;
                    if j == i {
                        continue;
                    }
                    if !open(w, j) {
                        hit = Some(j);
                        break;
                    }
                }
                match hit {
                    // (A pump stops it and takes none: no heat either way.)
                    Some(j) if mat::insulated(w.mat[j]) => {}
                    Some(j) => {
                        let ej = w.eps(j);
                        let tj = w.t[j];
                        let cj = w.cap(j);
                        let e = ei * ej / (ei + ej - ei * ej).max(1e-3);
                        // Both ends hot: each samples the pair, so each does half.
                        let half = if tj >= HOT { 0.5 } else { 1.0 };
                        let q = half * e * SIGMA * (ti.powi(4) - tj.powi(4)) * area * dt;
                        let even = (ti - tj) * ci * cj / (ci + cj);
                        let q = if even > 0.0 { q.min(0.25 * even) } else { q.max(0.25 * even) };
                        w.t[i] -= q / ci;
                        if mat::get(w.mat[j]).device.is_none() {
                            w.mark(j);
                            w.t[j] += q / cj;
                        }
                    }
                    None => {
                        // Out to the surroundings (open sky, or the walls of a
                        // solid edge, both at the ambient temperature).
                        let q = ei * SIGMA * (ti.powi(4) - amb4) * area * dt;
                        let q = if ti > amb { q.min(0.25 * (ti - amb) * ci) } else { q.max(0.25 * (ti - amb) * ci) };
                        w.t[i] -= q / ci;
                        w.energy_out += q as f64;
                    }
                }
            }
        }
    }
}

/// Melting, boiling, freezing and condensing. Past its transition
/// temperature a cell stops warming (or cooling) and stores the heat
/// towards the change; when it has the latent heat, it changes.
/// Does cell i touch somewhere gas can be?
fn touches_open(w: &World, i: usize) -> bool {
    let (x, y) = (i % w.w, i / w.w);
    [(1, 0), (-1, 0), (0, 1), (0, -1)].iter().any(|&(dx, dy)| w.nb(x, y, dx, dy).is_some_and(|j| mat::gas_open(w.mat[j])))
}

pub fn phases(w: &mut World) {
    w.liquid_pressure();
    w.each_awake(|w, i| {
        let m = w.mat[i];
        if m == EMPTY {
            return;
        }
        let x = mat::get(m);
        if x.up.is_none() && x.down.is_none() && !mat::is_alloy(m) && m != mat::OIL_VAPOUR {
            return;
        }
        let (up, down) = w.transitions(i);
        let c = w.cap(i);
        let mass = w.mass(i);
        if let Some(up) = up {
            if w.t[i] > up.t {
                w.mark(i);
                w.latent[i] += (w.t[i] - up.t) * c;
                w.t[i] = up.t;
                // A solid turning straight to gas (dry ice) does so from
                // its surface: inside, it waits (holding the heat).
                let sublimes = x.kind != Kind::Liquid && mat::get(up.to).kind == Kind::Gas;
                if w.latent[i] >= up.latent * mass && !(sublimes && !touches_open(w, i)) {
                    let extra = w.latent[i] - up.latent * mass;
                    if m == mat::MOLTEN_ALLOY {
                        // One of its metals boils out (see `chem::boil_out`).
                        w.latent[i] = 0.0;
                        crate::chem::boil_out(w, i);
                        w.t[i] = up.t + extra / w.cap(i);
                        return;
                    }
                    w.mat[i] = up.to;
                    w.latent[i] = 0.0;
                    crate::chem::changed(w, i, m);
                    w.t[i] = up.t + extra / w.cap(i);
                    return;
                }
            } else if w.latent[i] > 0.0 {
                w.mark(i);
                let give = w.latent[i].min((up.t - w.t[i]) * c);
                w.latent[i] -= give;
                w.t[i] += give / c;
            }
        }
        if let Some(down) = down {
            if w.t[i] < down.t {
                w.mark(i);
                w.latent[i] -= (down.t - w.t[i]) * c;
                w.t[i] = down.t;
                if -w.latent[i] >= down.latent * mass {
                    let extra = -w.latent[i] - down.latent * mass;
                    if x.kind == Kind::Gas && !mat::gas_open(down.to) {
                        w.vapour_condensed(i);
                    }
                    w.mat[i] = down.to;
                    w.latent[i] = 0.0;
                    crate::chem::changed(w, i, m);
                    w.t[i] = down.t - extra / w.cap(i);
                }
            } else if w.latent[i] < 0.0 {
                w.mark(i);
                let take = (-w.latent[i]).min((w.t[i] - down.t) * c);
                w.latent[i] += take;
                w.t[i] -= take / c;
            }
        }
    });
}
