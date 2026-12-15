//! The gas: flows around solids, rises where hot (against gravity), and
//! carries its heat, oxygen and smoke with it. A fire draws air in under
//! itself and sends hot gas up a chimney; in weightlessness nothing rises.
//!
//! A simple incompressible flow on the cell grid: buoyancy, advection
//! (semi-Lagrangian), then a pressure solve that removes divergence.

use crate::mat::{self, Kind};
use crate::world::{Edges, World};

/// Upward push on gas at twice the ambient temperature... (cells/s²).
const BUOYANCY: f32 = 260.0;
/// Velocity damping (1/s).
const DRAG: f32 = 0.6;
/// Fastest gas (cells/s).
const MAX_SPEED: f32 = 90.0;
// (The pressure starts from last frame's, so few iterations are needed.)
const PRESSURE_ITERS: usize = 14;

#[inline]
fn is_open(w: &World, i: usize) -> bool {
    w.open_mask[i]
}

/// Which cells the gas can be in (refreshed once per step).
fn refresh_open(w: &mut World) {
    let mut m = std::mem::take(&mut w.open_mask);
    m.clear();
    m.extend(w.mat.iter().map(|&x| matches!(mat::get(x).kind, Kind::Empty | Kind::Gas)));
    w.open_mask = m;
}

/// Field value at a real position (bilinear), for gas: closed cells and
/// (unless wrapping) points outside the world give `fallback` / `outside`.
fn sample(w: &World, f: &[f32], px: f32, py: f32, fallback: f32, outside: f32) -> f32 {
    let (wf, hf) = (w.w as f32, w.h as f32);
    let (x, y) = (px - 0.5, py - 0.5);
    let (x0, y0) = (x.floor(), y.floor());
    let (fx, fy) = (x - x0, y - y0);
    let wrap = w.settings.edges == Edges::Wrap;
    let mut acc = 0.0;
    for (ox, oy, wt) in [(0.0, 0.0, (1.0 - fx) * (1.0 - fy)), (1.0, 0.0, fx * (1.0 - fy)), (0.0, 1.0, (1.0 - fx) * fy), (1.0, 1.0, fx * fy)] {
        let (mut cx, mut cy) = (x0 + ox, y0 + oy);
        let val = if cx < 0.0 || cy < 0.0 || cx >= wf || cy >= hf {
            if wrap {
                cx = cx.rem_euclid(wf);
                cy = cy.rem_euclid(hf);
                let j = cy as usize * w.w + cx as usize;
                if is_open(w, j) { f[j] } else { fallback }
            } else if w.settings.edges == Edges::Void {
                outside
            } else {
                fallback
            }
        } else {
            let j = cy as usize * w.w + cx as usize;
            if is_open(w, j) { f[j] } else { fallback }
        };
        acc += wt * val;
    }
    acc
}

pub fn step(w: &mut World, dt: f32) {
    if w.settings.atmosphere.is_vacuum() {
        return;
    }
    let n = w.mat.len();
    let (width, height) = (w.w, w.h);
    let amb = w.settings.ambient;
    let gas = w.settings.atmosphere.gas();
    let heat_on = w.settings.gas_heat;
    refresh_open(w);

    // ---- Buoyancy and drag ----
    let damp = (1.0 - DRAG * dt).max(0.0);
    for i in 0..n {
        if !is_open(w, i) {
            w.u[i] = 0.0;
            w.v[i] = 0.0;
            continue;
        }
        let (x, y) = (i % width, i / width);
        let (gx, gy) = w.gravity_at(x, y);
        if heat_on && (gx != 0.0 || gy != 0.0) {
            // Hot gas is lighter (density ∝ 1/T): it rises, cold sinks.
            let t = w.t_gas_or_vapour(i);
            let b = BUOYANCY * (t - amb) / t.max(1.0);
            w.u[i] -= gx * b * dt;
            w.v[i] -= gy * b * dt;
        }
        w.u[i] *= damp;
        w.v[i] *= damp;
    }

    // ---- Advect the velocity ----
    {
        use rayon::prelude::*;
        let (mut nu, mut nv) = (std::mem::take(&mut w.scratch), std::mem::take(&mut w.scratch2));
        let wr: &World = w;
        nu.par_iter_mut().zip(nv.par_iter_mut()).enumerate().for_each(|(i, (a, b))| {
            if !is_open(wr, i) {
                *a = 0.0;
                *b = 0.0;
                return;
            }
            let (x, y) = ((i % width) as f32 + 0.5, (i / width) as f32 + 0.5);
            let (bx, by) = (x - wr.u[i] * dt, y - wr.v[i] * dt);
            *a = sample(wr, &wr.u, bx, by, 0.0, 0.0);
            *b = sample(wr, &wr.v, bx, by, 0.0, 0.0);
        });
        std::mem::swap(&mut w.u, &mut nu);
        std::mem::swap(&mut w.v, &mut nv);
        w.scratch = nu;
        w.scratch2 = nv;
    }

    // ---- Pressure: make the flow divergence-free ----
    project(w);

    for i in 0..n {
        let s2 = w.u[i] * w.u[i] + w.v[i] * w.v[i];
        if s2 > MAX_SPEED * MAX_SPEED {
            let f = MAX_SPEED / s2.sqrt();
            w.u[i] *= f;
            w.v[i] *= f;
        }
    }

    // ---- Carry heat, oxygen and smoke ----
    {
        use rayon::prelude::*;
        let mut nt = std::mem::take(&mut w.scratch);
        let mut no = std::mem::take(&mut w.scratch2);
        let mut ns = std::mem::take(&mut w.div);
        let wr: &World = w;
        let decay = 1.0 - 0.03 * dt;
        nt.par_iter_mut().zip(no.par_iter_mut()).zip(ns.par_iter_mut()).enumerate().for_each(|(i, ((t, o), sm))| {
            if !is_open(wr, i) {
                *t = wr.gt[i];
                *o = wr.o2[i];
                *sm = wr.soot[i];
                return;
            }
            let (x, y) = ((i % width) as f32 + 0.5, (i / width) as f32 + 0.5);
            let (bx, by) = (x - wr.u[i] * dt, y - wr.v[i] * dt);
            *t = if heat_on { sample(wr, &wr.gt, bx, by, wr.gt[i], amb) } else { amb };
            *o = sample(wr, &wr.o2, bx, by, wr.o2[i], gas.o2);
            *sm = sample(wr, &wr.soot, bx, by, wr.soot[i], 0.0) * decay;
        });
        std::mem::swap(&mut w.gt, &mut nt);
        std::mem::swap(&mut w.o2, &mut no);
        std::mem::swap(&mut w.soot, &mut ns);
        w.scratch = nt;
        w.scratch2 = no;
        w.div = ns;
    }

    // Oxygen also spreads by diffusion (slowly), so a still fire can breathe.
    diffuse_o2(w, 0.5);
    let _ = height;
}

impl World {
    /// The gas temperature, or a vapour cell's own temperature.
    #[inline]
    pub(crate) fn t_gas_or_vapour(&self, i: usize) -> f32 {
        if self.mat[i] == mat::EMPTY { self.gt[i] } else { self.t[i] }
    }
}

/// Neighbour codes for the pressure solve: an open cell's index, or WALL
/// (zero gradient), or OUTSIDE (the void: pressure 0).
const WALL: u32 = u32::MAX;
const OUTSIDE: u32 = u32::MAX - 1;

fn project(w: &mut World) {
    use rayon::prelude::*;
    let n = w.mat.len();
    let width = w.w;
    let void = w.settings.edges == Edges::Void;
    let mut nbs = std::mem::take(&mut w.nb_buf);
    nbs.resize(n, [WALL; 4]);
    {
        let wr: &World = w;
        nbs.par_iter_mut().enumerate().for_each(|(i, nb)| {
            let (x, y) = (i % width, i / width);
            for (k, (dx, dy)) in [(1, 0), (-1, 0), (0, 1), (0, -1)].into_iter().enumerate() {
                nb[k] = match wr.nb(x, y, dx, dy) {
                    Some(j) if wr.open_mask[j] => j as u32,
                    Some(_) => WALL,
                    None if void => OUTSIDE,
                    None => WALL,
                };
            }
        });
    }
    let open = &w.open_mask;
    // Divergence (walls mirror the velocity: no flow through them).
    {
        let (u, v) = (&w.u, &w.v);
        w.div.par_iter_mut().enumerate().for_each(|(i, d)| {
            if !open[i] {
                *d = 0.0;
                return;
            }
            let nb = nbs[i];
            let side = |f: &[f32], k: usize| match nb[k] {
                WALL => -f[i],
                OUTSIDE => f[i],
                j => f[j as usize],
            };
            *d = 0.5 * (side(u, 0) - side(u, 1) + side(v, 2) - side(v, 3));
        });
    }
    // Jacobi iterations for ∇²p = div (in parallel).
    let mut p = std::mem::take(&mut w.p);
    let mut q = std::mem::take(&mut w.scratch3);
    let div = &w.div;
    for _ in 0..PRESSURE_ITERS {
        q.par_iter_mut().enumerate().for_each(|(i, out)| {
            if !open[i] {
                *out = 0.0;
                return;
            }
            let mut sum = 0.0;
            let mut cnt = 0.0;
            for &j in &nbs[i] {
                if j == WALL {
                    continue;
                }
                cnt += 1.0;
                if j != OUTSIDE {
                    sum += p[j as usize];
                }
            }
            *out = if cnt > 0.0 { (sum - div[i]) / cnt } else { 0.0 };
        });
        std::mem::swap(&mut p, &mut q);
    }
    // Subtract the pressure gradient.
    {
        let pr = &p;
        w.u.par_iter_mut().zip(w.v.par_iter_mut()).enumerate().for_each(|(i, (u, v))| {
            if !open[i] {
                return;
            }
            let nb = nbs[i];
            let pv = |k: usize| match nb[k] {
                WALL => pr[i],
                OUTSIDE => 0.0,
                j => pr[j as usize],
            };
            *u -= 0.5 * (pv(0) - pv(1));
            *v -= 0.5 * (pv(2) - pv(3));
        });
    }
    w.p = p;
    w.scratch3 = q;
    w.nb_buf = nbs;
}

/// How readily oxygen gets through a cell: freely through gas, slowly
/// through the gaps in a powder (a coal bed, a pile of ash), not at all
/// through solids and liquids.
#[inline]
pub(crate) fn permeability(w: &World, i: usize) -> f32 {
    match mat::get(w.mat[i]).kind {
        Kind::Empty | Kind::Gas => 1.0,
        Kind::Powder => 0.75,
        _ => 0.0,
    }
}

fn diffuse_o2(w: &mut World, rate: f32) {
    use rayon::prelude::*;
    let amb_o2 = w.settings.atmosphere.gas().o2;
    let void = w.settings.edges == Edges::Void;
    for _ in 0..2 {
        let mut out = std::mem::take(&mut w.scratch);
        let wr: &World = w;
        out.par_iter_mut().enumerate().for_each(|(i, o)| {
            let pi = permeability(wr, i);
            if pi == 0.0 {
                *o = wr.o2[i];
                return;
            }
            let (x, y) = (i % wr.w, i / wr.w);
            let mut d = 0.0;
            for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                match wr.nb(x, y, dx, dy) {
                    Some(j) => {
                        let k = pi.min(permeability(wr, j));
                        d += k * (wr.o2[j] - wr.o2[i]);
                    }
                    None if void => d += pi * (amb_o2 - wr.o2[i]),
                    None => {}
                }
            }
            *o = wr.o2[i] + rate * 0.25 * d;
        });
        std::mem::swap(&mut w.o2, &mut out);
        w.scratch = out;
    }
}
