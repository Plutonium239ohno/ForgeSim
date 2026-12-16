//! The gas: flows around solids, rises where hot (against gravity), and
//! carries its heat, oxygen and smoke with it. A fire draws air in under
//! itself and sends hot gas up a chimney; in weightlessness nothing rises.
//!
//! A simple incompressible flow on the cell grid: buoyancy, advection
//! (semi-Lagrangian), then a pressure solve that removes divergence.

use crate::devices::DIRS;
use crate::mat::{self, Kind, DX, FAN, TURBINE, VOL};
use crate::world::{Edges, World};

/// Upward push on gas at twice the ambient temperature... (cells/s²).
const BUOYANCY: f32 = 520.0;
/// Velocity damping (1/s).
const DRAG: f32 = 0.6;
/// Drag on gas pushing through the gaps of a powder (1/s): a coal bed lets
/// a draught or a fan's blast through, slowly.
const POROUS_DRAG: f32 = 60.0;
/// Fastest gas (cells/s).
const MAX_SPEED: f32 = 180.0;
/// The speed a fan blows at (cells/s).
const FAN_SPEED: f32 = 120.0;
/// Share of the flow's speed a turbine takes, per step.
const TURBINE_DRAG: f32 = 0.2;
// (The pressure starts from last frame's, so few iterations are needed.)
const PRESSURE_ITERS: usize = 8;
/// Over-relaxation for the pressure sweeps.
const OMEGA: f32 = 1.7;

#[inline]
fn is_open(w: &World, i: usize) -> bool {
    w.open_mask[i]
}

// Neighbour flags, one byte per cell: bit k (k = 0 +x, 1 −x, 2 +y, 3 −y)
// set when that neighbour is open gas, bit 4 + k when it is outside a void
// edge (pressure 0, fresh gas). Neither: a wall.
const OPEN_BIT: u8 = 1;
const OUT_BIT: u8 = 16;

/// The neighbour of cell i in direction k (wrapping round the edges; only
/// used where the flags say there is one).
#[inline]
fn nbi(i: usize, k: usize, w: usize, n: usize) -> usize {
    match k {
        0 => {
            if (i + 1) % w == 0 { i + 1 - w } else { i + 1 }
        }
        1 => {
            if i % w == 0 { i + w - 1 } else { i - 1 }
        }
        2 => {
            if i + w >= n { i + w - n } else { i + w }
        }
        _ => {
            if i < w { i + n - w } else { i - w }
        }
    }
}

/// Which cells the gas can be in, and how each one's neighbours stand
/// (refreshed once per step).
fn refresh_open(w: &mut World) {
    use rayon::prelude::*;
    let mut m = std::mem::take(&mut w.open_mask);
    m.resize(w.mat.len(), true);
    m.par_iter_mut().zip(w.mat.par_iter()).for_each(|(o, &x)| *o = mat::gas_open(x));
    w.open_mask = m;
    let mut f = std::mem::take(&mut w.nb_buf);
    f.resize(w.mat.len(), 0);
    let wr: &World = w;
    let void = wr.settings.edges == Edges::Void;
    let width = wr.w;
    f.par_iter_mut().enumerate().for_each(|(i, fl)| {
        let (x, y) = (i % width, i / width);
        let mut b = 0u8;
        for (k, (dx, dy)) in [(1, 0), (-1, 0), (0, 1), (0, -1)].into_iter().enumerate() {
            match wr.nb(x, y, dx, dy) {
                Some(j) if wr.open_mask[j] => b |= OPEN_BIT << k,
                Some(_) => {}
                None if void => b |= OUT_BIT << k,
                None => {}
            }
        }
        *fl = b;
    });
    w.nb_buf = f;
}

/// Field value at a real position (bilinear), for gas: closed cells and
/// (unless wrapping) points outside the world give `fallback` / `outside`.
#[inline]
fn sample(w: &World, f: &[f32], px: f32, py: f32, fallback: f32, outside: f32) -> f32 {
    let (x, y) = (px - 0.5, py - 0.5);
    let (x0, y0) = (x.floor(), y.floor());
    let (fx, fy) = (x - x0, y - y0);
    // Fast path: all four corners inside the world and open.
    if x0 >= 0.0 && y0 >= 0.0 && x0 + 1.0 < w.w as f32 && y0 + 1.0 < w.h as f32 {
        let j = y0 as usize * w.w + x0 as usize;
        let (a, b, c, d) = (j, j + 1, j + w.w, j + w.w + 1);
        let om = &w.open_mask;
        if om[a] && om[b] && om[c] && om[d] {
            return (f[a] * (1.0 - fx) + f[b] * fx) * (1.0 - fy) + (f[c] * (1.0 - fx) + f[d] * fx) * fy;
        }
    }
    let (wf, hf) = (w.w as f32, w.h as f32);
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

/// Barely moving: advection leaves it as it is.
#[inline]
fn still(u: f32, v: f32, dt: f32) -> bool {
    (u.abs() + v.abs()) * dt < 1e-3
}

pub fn step(w: &mut World, dt: f32) {
    use rayon::prelude::*;
    if w.settings.atmosphere.is_vacuum() {
        return;
    }
    let width = w.w;
    let amb = w.settings.ambient;
    let gas = w.settings.atmosphere.gas();
    let heat_on = w.settings.gas_heat;
    refresh_open(w);

    // ---- Buoyancy, drag, fans ----
    {
        let damp = (1.0 - DRAG * dt).max(0.0);
        let porous = porous_factor(dt);
        let (mut u, mut v) = (std::mem::take(&mut w.u), std::mem::take(&mut w.v));
        let wr: &World = w;
        u.par_iter_mut().zip(v.par_iter_mut()).enumerate().for_each(|(i, (u, v))| {
            if !wr.open_mask[i] {
                *u = 0.0;
                *v = 0.0;
                return;
            }
            let (gx, gy) = wr.gravity_at(i % width, i / width);
            if heat_on && (gx != 0.0 || gy != 0.0) {
                // Hot gas is lighter (density ∝ 1/T): it rises, cold sinks.
                let t = wr.t_gas_or_vapour(i);
                let b = BUOYANCY * (t - amb) / t.max(1.0);
                *u -= gx * b * dt;
                *v -= gy * b * dt;
            }
            *u *= damp;
            *v *= damp;
            if mat::get(wr.mat[i]).kind == Kind::Powder {
                *u *= porous;
                *v *= porous;
            }
            if wr.mat[i] == FAN {
                let (dx, dy) = DIRS[(wr.aux[i] & 3) as usize];
                *u = dx as f32 * FAN_SPEED;
                *v = dy as f32 * FAN_SPEED;
            }
        });
        w.u = u;
        w.v = v;
    }

    // ---- Advect the velocity ----
    {
        let (mut nu, mut nv) = (std::mem::take(&mut w.scratch), std::mem::take(&mut w.scratch2));
        let wr: &World = w;
        nu.par_iter_mut().zip(nv.par_iter_mut()).enumerate().for_each(|(i, (a, b))| {
            let (u, v) = (wr.u[i], wr.v[i]);
            if !wr.open_mask[i] || still(u, v, dt) {
                *a = u;
                *b = v;
                return;
            }
            let (x, y) = ((i % width) as f32 + 0.5, (i / width) as f32 + 0.5);
            let (bx, by) = (x - u * dt, y - v * dt);
            *a = sample(wr, &wr.u, bx, by, 0.0, 0.0);
            *b = sample(wr, &wr.v, bx, by, 0.0, 0.0);
        });
        std::mem::swap(&mut w.u, &mut nu);
        std::mem::swap(&mut w.v, &mut nv);
        w.scratch = nu;
        w.scratch2 = nv;
    }

    // The fans hold their speed (advection mustn't carry it off, or they
    // only push and never draw air in).
    {
        let (u, v, m, aux) = (&mut w.u, &mut w.v, &w.mat, &w.aux);
        u.par_iter_mut().zip(v.par_iter_mut()).enumerate().for_each(|(i, (u, v))| {
            if m[i] == FAN {
                let (dx, dy) = DIRS[(aux[i] & 3) as usize];
                *u = dx as f32 * FAN_SPEED;
                *v = dy as f32 * FAN_SPEED;
            }
        });
    }
    // ---- Pressure: make the flow divergence-free ----
    project(w, dt);

    // ---- Speed limit; turbines take energy out ----
    {
        // Kinetic energy of one cell's gas per (cell/s)² of speed.
        let ke = 0.5 * gas.rho * VOL * w.gas_factor() * DX * DX;
        let (mut u, mut v, mut pw) = (std::mem::take(&mut w.u), std::mem::take(&mut w.v), std::mem::take(&mut w.power));
        let mat = &w.mat;
        u.par_iter_mut().zip(v.par_iter_mut()).zip(pw.par_iter_mut()).enumerate().for_each(|(i, ((u, v), p))| {
            let s2 = *u * *u + *v * *v;
            if s2 > MAX_SPEED * MAX_SPEED {
                let f = MAX_SPEED / s2.sqrt();
                *u *= f;
                *v *= f;
            }
            if mat[i] == TURBINE {
                let k = 1.0 - TURBINE_DRAG;
                *u *= k;
                *v *= k;
                let got = ke * s2.min(MAX_SPEED * MAX_SPEED) * (1.0 - k * k) / dt;
                *p = *p * 0.9 + got * 0.1;
            }
        });
        w.u = u;
        w.v = v;
        w.power = pw;
    }

    // ---- Carry heat, oxygen and smoke ----
    {
        let mut nt = std::mem::take(&mut w.scratch);
        let mut no = std::mem::take(&mut w.scratch2);
        let mut ns = std::mem::take(&mut w.div);
        let wr: &World = w;
        // Smoke thins out as it mixes into the air.
        let decay = 1.0 - 0.12 * dt;
        nt.par_iter_mut().zip(no.par_iter_mut()).zip(ns.par_iter_mut()).enumerate().for_each(|(i, ((t, o), sm))| {
            let (u, v) = (wr.u[i], wr.v[i]);
            if !wr.open_mask[i] || still(u, v, dt) {
                *t = if heat_on || !wr.open_mask[i] { wr.gt[i] } else { amb };
                *o = wr.o2[i];
                *sm = wr.soot[i] * if wr.open_mask[i] { decay } else { 1.0 };
                return;
            }
            let (x, y) = ((i % width) as f32 + 0.5, (i / width) as f32 + 0.5);
            let (bx, by) = (x - u * dt, y - v * dt);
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

    // Oxygen also spreads by diffusion, so a still fire can breathe.
    diffuse_o2(w, 1.0);
}

impl World {
    /// The gas temperature, or a vapour cell's own temperature.
    #[inline]
    pub(crate) fn t_gas_or_vapour(&self, i: usize) -> f32 {
        let m = self.mat[i];
        if m == mat::EMPTY || (mat::gas_open(m) && mat::get(m).kind != Kind::Gas) { self.gt[i] } else { self.t[i] }
    }
}

/// A raw pointer that may be shared between threads: the red-black sweep
/// writes only cells of one colour while reading the other.
#[derive(Clone, Copy)]
struct Shared(*mut f32);
unsafe impl Send for Shared {}
unsafe impl Sync for Shared {}

/// Implicit drag in a powder's gaps: velocity kept per step.
fn porous_factor(dt: f32) -> f32 {
    1.0 / (1.0 + POROUS_DRAG * dt)
}

/// How freely a cell's gas answers a pressure difference: 1 in open space,
/// little in a powder (Darcy flow through a bed), 0 in a fan, whose blades
/// hold their flow whatever the pressure (a blower or bellows: the air it
/// moves has to go somewhere, through the fire if that's the only way).
#[inline]
fn give(w: &World, i: usize, porous: f32) -> f32 {
    let m = w.mat[i];
    if m == FAN {
        0.0
    } else if mat::get(m).kind == Kind::Powder {
        porous
    } else {
        1.0
    }
}

fn project(w: &mut World, dt: f32) {
    use rayon::prelude::*;
    let n = w.mat.len();
    let width = w.w;
    let porous = porous_factor(dt);
    // Each cell's give (in scratch3).
    let mut beta = std::mem::take(&mut w.scratch3);
    {
        let wr: &World = w;
        beta.par_iter_mut().enumerate().for_each(|(i, b)| *b = if wr.open_mask[i] { give(wr, i, porous) } else { 0.0 });
    }
    let flags = &w.nb_buf;
    let open = &w.open_mask;
    let beta_r = &beta;
    // Face coefficient between a cell and its neighbour k (outside: its own).
    let face = move |i: usize, k: usize, fl: u8| -> f32 {
        if fl & (OPEN_BIT << k) != 0 {
            beta_r[i].min(beta_r[nbi(i, k, width, n)])
        } else if fl & (OUT_BIT << k) != 0 {
            beta_r[i]
        } else {
            0.0
        }
    };
    // Divergence (walls mirror the velocity: no flow through them).
    {
        let (u, v) = (&w.u, &w.v);
        w.div.par_iter_mut().enumerate().for_each(|(i, d)| {
            if !open[i] {
                *d = 0.0;
                return;
            }
            let fl = flags[i];
            let side = |f: &[f32], k: usize| {
                if fl & (OPEN_BIT << k) != 0 {
                    f[nbi(i, k, width, n)]
                } else if fl & (OUT_BIT << k) != 0 {
                    f[i]
                } else {
                    -f[i]
                }
            };
            *d = 0.5 * (side(u, 0) - side(u, 1) + side(v, 2) - side(v, 3));
        });
    }
    // Face weights for the sum (0 where closed or open to the outside,
    // whose pressure is 0) and 1 / the cell's total weight, once per step.
    let mut coef = std::mem::take(&mut w.coef);
    coef.resize(n, [0.0; 4]);
    let mut inv = std::mem::take(&mut w.inv);
    inv.resize(n, 0.0);
    coef.par_iter_mut().zip(inv.par_iter_mut()).enumerate().for_each(|(i, (c, iv))| {
        *c = [0.0; 4];
        *iv = 0.0;
        if !open[i] {
            return;
        }
        let fl = flags[i];
        let mut cnt = 0.0;
        for k in 0..4 {
            let f = face(i, k, fl);
            cnt += f;
            if fl & (OPEN_BIT << k) != 0 {
                c[k] = f;
            }
        }
        if cnt > 0.0 {
            *iv = 1.0 / cnt;
        }
    });
    // Red-black over-relaxed Gauss-Seidel for ∇·(β∇p) = div, from last
    // frame's pressure. Neighbours across an edge wrap (their weight is 0
    // unless the edges do).
    let mut p = std::mem::take(&mut w.p);
    let div = &w.div;
    let (coef_r, inv_r) = (&coef, &inv);
    let h = w.h;
    let ptr = Shared(p.as_mut_ptr());
    for _ in 0..PRESSURE_ITERS {
        for colour in 0..2usize {
            (0..h).into_par_iter().with_min_len(8).for_each(|y| {
                let ptr = ptr;
                let row = y * width;
                let down = if y + 1 == h { 0 } else { row + width };
                let up = if y == 0 { (h - 1) * width } else { row - width };
                let mut x = (colour + y) % 2;
                while x < width {
                    let i = row + x;
                    let iv = inv_r[i];
                    if iv != 0.0 {
                        let c = coef_r[i];
                        let r = if x + 1 == width { row } else { i + 1 };
                        let l = if x == 0 { row + width - 1 } else { i - 1 };
                        // SAFETY: neighbours are the other colour, not
                        // written in this half-sweep; each cell is written
                        // by one thread only.
                        unsafe {
                            let q = ptr.0;
                            let sum = c[0] * *q.add(r) + c[1] * *q.add(l) + c[2] * *q.add(down + x) + c[3] * *q.add(up + x);
                            let pi = q.add(i);
                            *pi += OMEGA * ((sum - div[i]) * iv - *pi);
                        }
                    }
                    x += 2;
                }
            });
        }
    }
    w.coef = coef;
    w.inv = inv;
    // Subtract the pressure gradient (scaled by each cell's give).
    {
        let pr = &p;
        w.u.par_iter_mut().zip(w.v.par_iter_mut()).enumerate().for_each(|(i, (u, v))| {
            let b = beta_r[i];
            if !open[i] || b == 0.0 {
                return;
            }
            let fl = flags[i];
            let pv = |k: usize| {
                if fl & (OPEN_BIT << k) != 0 {
                    pr[nbi(i, k, width, n)]
                } else if fl & (OUT_BIT << k) != 0 {
                    0.0
                } else {
                    pr[i]
                }
            };
            *u -= b * 0.5 * (pv(0) - pv(1));
            *v -= b * 0.5 * (pv(2) - pv(3));
        });
    }
    w.p = p;
    w.scratch3 = beta;
}

/// How readily oxygen gets through a cell: freely through gas, slowly
/// through the gaps in a powder (a coal bed, a pile of ash), not at all
/// through solids and liquids.
#[inline]
pub(crate) fn permeability(w: &World, i: usize) -> f32 {
    match mat::get(w.mat[i]).kind {
        Kind::Powder => 0.75,
        _ if w.open_mask[i] => 1.0,
        _ => 0.0,
    }
}

fn diffuse_o2(w: &mut World, rate: f32) {
    use rayon::prelude::*;
    let amb_o2 = w.settings.atmosphere.gas().o2;
    let void = w.settings.edges == Edges::Void;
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
                    if k > 0.0 {
                        d += k * (wr.o2[j] - wr.o2[i]);
                    }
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
