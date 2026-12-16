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

/// The neighbours of the cells in row y (+x, −x, +y, −y): None across an
/// edge that doesn't wrap.
#[inline]
fn row_nbs(y: usize, width: usize, h: usize, wrap: bool) -> (Option<usize>, Option<usize>) {
    let row = y * width;
    let up = if y > 0 { Some(row - width) } else if wrap { Some((h - 1) * width) } else { None };
    let dn = if y + 1 < h { Some(row + width) } else if wrap { Some(0) } else { None };
    (up, dn)
}

#[inline]
fn nbs(x: usize, row: usize, width: usize, up: Option<usize>, dn: Option<usize>, wrap: bool) -> [Option<usize>; 4] {
    let i = row + x;
    let r = if x + 1 < width { Some(i + 1) } else if wrap { Some(row) } else { None };
    let l = if x > 0 { Some(i - 1) } else if wrap { Some(row + width - 1) } else { None };
    [r, l, dn.map(|d| d + x), up.map(|u| u + x)]
}

/// Side of the tiles the air sleeps in.
const TILE: usize = 32;

/// Still enough to sleep: speeds (cells/s), temperature (K), smoke and
/// oxygen away from the atmosphere's.
const EPS_V: f32 = 0.05;
const EPS_T: f32 = 0.05;
const EPS_SOOT: f32 = 1e-4;
const EPS_O2: f32 = 1e-4;

/// For each row of tiles, the stretches of cells (x0..x1) awake.
type Spans = Vec<Vec<(usize, usize)>>;

#[inline]
fn spans_of(s: &Spans, y: usize) -> &[(usize, usize)] {
    &s[y / TILE]
}

/// Which cells the gas can be in, how each one's neighbours stand, how
/// readily oxygen gets through each and how freely it answers a pressure
/// difference (refreshed once per step). Returns where the air is awake:
/// tiles where it moves, or differs from the still atmosphere, or whose
/// open cells changed, and the tiles around them. The rest is left as it
/// is (still air at the atmosphere's temperature stays so).
fn refresh_open(w: &mut World, dt: f32) -> Spans {
    use rayon::prelude::*;
    let (width, h, n) = (w.w, w.h, w.mat.len());
    let (tw, th) = (width.div_ceil(TILE), h.div_ceil(TILE));
    let first = w.open_mask.len() != n;
    let mut m = std::mem::take(&mut w.open_mask);
    m.resize(n, true);
    let mut perm = std::mem::take(&mut w.perm);
    perm.resize(n, 0.0);
    let mut beta = std::mem::take(&mut w.scratch3);
    beta.resize(n, 0.0);
    let porous = porous_factor(dt);
    let amb = w.settings.ambient;
    let o2_amb = w.settings.atmosphere.gas().o2;
    let heat_on = w.settings.gas_heat;
    let wr: &World = w;
    let raw: Vec<Vec<bool>> = m
        .par_chunks_mut(width * TILE)
        .zip(perm.par_chunks_mut(width * TILE))
        .zip(beta.par_chunks_mut(width * TILE))
        .enumerate()
        .map(|(ty, ((mc, pc), bc))| {
            let mut act = vec![first; tw];
            let base = ty * TILE * width;
            for k in 0..mc.len() {
                let (i, x) = (base + k, k % width);
                let mt = wr.mat[i];
                let o = mat::gas_open(mt);
                let tx = x / TILE;
                if mc[k] != o {
                    act[tx] = true;
                }
                mc[k] = o;
                let powder = o && mat::get(mt).kind == Kind::Powder;
                // Freely through gas, slowly through a powder's gaps.
                pc[k] = if !o { 0.0 } else if powder { 0.75 } else { 1.0 };
                bc[k] = if !o { 0.0 } else if mt == FAN && wr.aux[i] & crate::signals::OFF == 0 { 0.0 } else if powder { porous } else { 1.0 };
                if o && !act[tx] {
                    act[tx] = wr.u[i].abs() + wr.v[i].abs() > EPS_V
                        || (heat_on && (wr.t_gas_or_vapour(i) - amb).abs() > EPS_T)
                        || wr.soot[i] > EPS_SOOT
                        || (wr.o2[i] - o2_amb).abs() > EPS_O2
                        || mt == FAN
                        || mt == TURBINE;
                }
            }
            act
        })
        .collect();
    let mut f = std::mem::take(&mut w.nb_buf);
    f.resize(n, 0);
    let void = w.settings.edges == Edges::Void;
    let wrap = w.settings.edges == Edges::Wrap;
    let mr = &m;
    f.par_chunks_mut(width).enumerate().for_each(|(y, fl)| {
        let (up, dn) = row_nbs(y, width, h, wrap);
        let row = y * width;
        for x in 0..width {
            let mut b = 0u8;
            for (k, j) in nbs(x, row, width, up, dn, wrap).into_iter().enumerate() {
                match j {
                    Some(j) if mr[j] => b |= OPEN_BIT << k,
                    Some(_) => {}
                    None if void => b |= OUT_BIT << k,
                    None => {}
                }
            }
            fl[x] = b;
        }
    });
    w.open_mask = m;
    w.perm = perm;
    w.scratch3 = beta;
    w.nb_buf = f;
    // Awake: active, or next to an active tile.
    let mut awake = vec![false; tw * th];
    for ty in 0..th {
        for tx in 0..tw {
            if !raw[ty][tx] {
                continue;
            }
            for dy in -1i32..=1 {
                for dx in -1i32..=1 {
                    let (mut x, mut y) = (tx as i32 + dx, ty as i32 + dy);
                    if wrap {
                        x = x.rem_euclid(tw as i32);
                        y = y.rem_euclid(th as i32);
                    }
                    if x >= 0 && y >= 0 && (x as usize) < tw && (y as usize) < th {
                        awake[y as usize * tw + x as usize] = true;
                    }
                }
            }
        }
    }
    // Tiles falling asleep: their last slight drafts stop.
    if w.air_awake.len() == awake.len() {
        for t in 0..awake.len() {
            if w.air_awake[t] && !awake[t] {
                let (tx, ty) = (t % tw, t / tw);
                for y in ty * TILE..((ty + 1) * TILE).min(h) {
                    let (x0, x1) = (y * width + tx * TILE, y * width + ((tx + 1) * TILE).min(width));
                    w.u[x0..x1].fill(0.0);
                    w.v[x0..x1].fill(0.0);
                }
            }
        }
    }
    let spans = (0..th)
        .map(|ty| {
            let mut v: Vec<(usize, usize)> = Vec::new();
            for tx in 0..tw {
                if !awake[ty * tw + tx] {
                    continue;
                }
                let (x0, x1) = (tx * TILE, ((tx + 1) * TILE).min(width));
                match v.last_mut() {
                    Some(l) if l.1 == x0 => l.1 = x1,
                    _ => v.push((x0, x1)),
                }
            }
            v
        })
        .collect();
    w.air_awake = awake;
    spans
}

/// Copy the awake stretches of `from` into `to`.
fn copy_spans(to: &mut [f32], from: &[f32], spans: &Spans, width: usize) {
    use rayon::prelude::*;
    to.par_chunks_mut(width).zip(from.par_chunks(width)).enumerate().for_each(|(y, (t, f))| {
        for &(x0, x1) in spans_of(spans, y) {
            t[x0..x1].copy_from_slice(&f[x0..x1]);
        }
    });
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

/// Where a bilinear sample at (px, py) comes from: four cells and their
/// weights, when all four are inside and open (None: use `sample`).
#[inline]
fn corners(w: &World, px: f32, py: f32) -> Option<([usize; 4], [f32; 4])> {
    let (x, y) = (px - 0.5, py - 0.5);
    let (x0, y0) = (x.floor(), y.floor());
    if x0 >= 0.0 && y0 >= 0.0 && x0 + 1.0 < w.w as f32 && y0 + 1.0 < w.h as f32 {
        let (fx, fy) = (x - x0, y - y0);
        let j = y0 as usize * w.w + x0 as usize;
        let c = [j, j + 1, j + w.w, j + w.w + 1];
        let om = &w.open_mask;
        if om[c[0]] && om[c[1]] && om[c[2]] && om[c[3]] {
            return Some((c, [(1.0 - fx) * (1.0 - fy), fx * (1.0 - fy), (1.0 - fx) * fy, fx * fy]));
        }
    }
    None
}

#[inline]
fn mix(f: &[f32], c: &[usize; 4], k: &[f32; 4]) -> f32 {
    f[c[0]] * k[0] + f[c[1]] * k[1] + f[c[2]] * k[2] + f[c[3]] * k[3]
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
    let spans = refresh_open(w, dt);
    let sp = &spans;

    // ---- Buoyancy, drag, fans ----
    {
        let damp = (1.0 - DRAG * dt).max(0.0);
        let porous = porous_factor(dt);
        let (mut u, mut v) = (std::mem::take(&mut w.u), std::mem::take(&mut w.v));
        let wr: &World = w;
        u.par_chunks_mut(width).zip(v.par_chunks_mut(width)).enumerate().for_each(|(y, (ur, vr))| {
            for &(x0, x1) in spans_of(sp, y) {
                for x in x0..x1 {
                    let i = y * width + x;
                    let (u, v) = (&mut ur[x], &mut vr[x]);
                    if !wr.open_mask[i] {
                        *u = 0.0;
                        *v = 0.0;
                        continue;
                    }
                    let (gx, gy) = wr.gravity_at(x, y);
                    if heat_on && (gx != 0.0 || gy != 0.0) {
                        // Hot gas is lighter (density ∝ 1/T): it rises, cold sinks.
                        let t = wr.t_gas_or_vapour(i);
                        let b = BUOYANCY * (t - amb) / t.max(1.0);
                        *u -= gx * b * dt;
                        *v -= gy * b * dt;
                    }
                    *u *= damp;
                    *v *= damp;
                    let m = wr.mat[i];
                    if mat::get(m).kind == Kind::Powder {
                        *u *= porous;
                        *v *= porous;
                    }
                    if m == FAN && wr.aux[i] & crate::signals::OFF == 0 {
                        let (dx, dy) = DIRS[(wr.aux[i] & 3) as usize];
                        *u = dx as f32 * FAN_SPEED;
                        *v = dy as f32 * FAN_SPEED;
                    }
                }
            }
        });
        w.u = u;
        w.v = v;
    }

    // ---- Advect the velocity ----
    {
        let (mut nu, mut nv) = (std::mem::take(&mut w.scratch), std::mem::take(&mut w.scratch2));
        nu.resize(w.mat.len(), 0.0);
        nv.resize(w.mat.len(), 0.0);
        let wr: &World = w;
        nu.par_chunks_mut(width).zip(nv.par_chunks_mut(width)).enumerate().for_each(|(y, (ar, br))| {
            for &(x0, x1) in spans_of(sp, y) {
                for x in x0..x1 {
                    let i = y * width + x;
                    let (u, v) = (wr.u[i], wr.v[i]);
                    let (a, b) = (&mut ar[x], &mut br[x]);
                    if !wr.open_mask[i] || still(u, v, dt) {
                        *a = u;
                        *b = v;
                        continue;
                    }
                    let (bx, by) = (x as f32 + 0.5 - u * dt, y as f32 + 0.5 - v * dt);
                    if let Some((c, k)) = corners(wr, bx, by) {
                        *a = mix(&wr.u, &c, &k);
                        *b = mix(&wr.v, &c, &k);
                        continue;
                    }
                    *a = sample(wr, &wr.u, bx, by, 0.0, 0.0);
                    *b = sample(wr, &wr.v, bx, by, 0.0, 0.0);
                }
            }
        });
        copy_spans(&mut w.u, &nu, sp, width);
        copy_spans(&mut w.v, &nv, sp, width);
        w.scratch = nu;
        w.scratch2 = nv;
    }

    // The fans hold their speed (advection mustn't carry it off, or they
    // only push and never draw air in), and turbines take energy out;
    // the speed limit.
    {
        let (u, v, m, aux) = (&mut w.u, &mut w.v, &w.mat, &w.aux);
        u.par_chunks_mut(width).zip(v.par_chunks_mut(width)).enumerate().for_each(|(y, (ur, vr))| {
            for &(x0, x1) in spans_of(sp, y) {
                for x in x0..x1 {
                    let i = y * width + x;
                    if m[i] == FAN && aux[i] & crate::signals::OFF == 0 {
                        let (dx, dy) = DIRS[(aux[i] & 3) as usize];
                        ur[x] = dx as f32 * FAN_SPEED;
                        vr[x] = dy as f32 * FAN_SPEED;
                    }
                }
            }
        });
    }
    // ---- Pressure: make the flow divergence-free ----
    project(w, sp);

    // ---- Speed limit; turbines take energy out ----
    {
        // Kinetic energy of one cell's gas per (cell/s)² of speed.
        let ke = 0.5 * gas.rho * VOL * w.gas_factor() * DX * DX;
        let (mut u, mut v, mut pw) = (std::mem::take(&mut w.u), std::mem::take(&mut w.v), std::mem::take(&mut w.power));
        let mat = &w.mat;
        u.par_chunks_mut(width).zip(v.par_chunks_mut(width)).zip(pw.par_chunks_mut(width)).enumerate().for_each(|(y, ((ur, vr), pr))| {
            for &(x0, x1) in spans_of(sp, y) {
                for x in x0..x1 {
                    let (u, v, p) = (&mut ur[x], &mut vr[x], &mut pr[x]);
                    let s2 = *u * *u + *v * *v;
                    if s2 > MAX_SPEED * MAX_SPEED {
                        let f = MAX_SPEED / s2.sqrt();
                        *u *= f;
                        *v *= f;
                    }
                    if mat[y * width + x] == TURBINE {
                        let k = 1.0 - TURBINE_DRAG;
                        *u *= k;
                        *v *= k;
                        let got = ke * s2.min(MAX_SPEED * MAX_SPEED) * (1.0 - k * k) / dt;
                        *p = *p * 0.9 + got * 0.1;
                    }
                }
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
        ns.resize(w.mat.len(), 0.0);
        let wr: &World = w;
        // Smoke thins out as it mixes into the air.
        let decay = 1.0 - 0.12 * dt;
        nt.par_chunks_mut(width).zip(no.par_chunks_mut(width)).zip(ns.par_chunks_mut(width)).enumerate().for_each(|(y, ((tr, or), sr))| {
            for &(x0, x1) in spans_of(sp, y) {
                for x in x0..x1 {
                    let i = y * width + x;
                    let (t, o, sm) = (&mut tr[x], &mut or[x], &mut sr[x]);
                    let (u, v) = (wr.u[i], wr.v[i]);
                    if !wr.open_mask[i] || still(u, v, dt) {
                        *t = if heat_on || !wr.open_mask[i] { wr.gt[i] } else { amb };
                        *o = wr.o2[i];
                        *sm = wr.soot[i] * if wr.open_mask[i] { decay } else { 1.0 };
                        continue;
                    }
                    let (bx, by) = (x as f32 + 0.5 - u * dt, y as f32 + 0.5 - v * dt);
                    if let Some((c, k)) = corners(wr, bx, by) {
                        *t = if heat_on { mix(&wr.gt, &c, &k) } else { amb };
                        *o = mix(&wr.o2, &c, &k);
                        *sm = mix(&wr.soot, &c, &k) * decay;
                        continue;
                    }
                    *t = if heat_on { sample(wr, &wr.gt, bx, by, wr.gt[i], amb) } else { amb };
                    *o = sample(wr, &wr.o2, bx, by, wr.o2[i], gas.o2);
                    *sm = sample(wr, &wr.soot, bx, by, wr.soot[i], 0.0) * decay;
                }
            }
        });
        copy_spans(&mut w.gt, &nt, sp, width);
        copy_spans(&mut w.o2, &no, sp, width);
        copy_spans(&mut w.soot, &ns, sp, width);
        w.scratch = nt;
        w.scratch2 = no;
        w.div = ns;
    }

    // Oxygen also spreads by diffusion, so a still fire can breathe.
    diffuse_o2(w, 1.0, sp);
}

impl World {
    /// The gas temperature, or a vapour cell's own temperature.
    #[inline]
    pub fn t_gas_or_vapour(&self, i: usize) -> f32 {
        let m = self.mat[i];
        if m == mat::EMPTY || (mat::gas_open(m) && mat::get(m).kind != Kind::Gas) { self.gt[i] } else { self.t[i] }
    }
}


/// One red-black half-sweep over cells x0..x1 of a row: those whose x has
/// the parity `first`, every other one (neighbours across the row's ends
/// wrap; their weight is 0 unless the edges do).
#[inline]
#[allow(clippy::too_many_arguments)]
fn sweep_span(cur: &mut [f32], up: &[f32], dn: &[f32], coef: &[[f32; 4]], inv: &[f32], div: &[f32], first: usize, x0: usize, x1: usize) {
    let w = cur.len();
    let (up, dn, coef, inv, div) = (&up[..w], &dn[..w], &coef[..w], &inv[..w], &div[..w]);
    let mut x = if x0 % 2 == first { x0 } else { x0 + 1 };
    while x < x1 {
        let iv = inv[x];
        if iv != 0.0 {
            let l = if x == 0 { w - 1 } else { x - 1 };
            let r = if x + 1 == w { 0 } else { x + 1 };
            let c = coef[x];
            let sum = c[0] * cur[r] + c[1] * cur[l] + c[2] * dn[x] + c[3] * up[x];
            cur[x] += OMEGA * ((sum - div[x]) * iv - cur[x]);
        }
        x += 2;
    }
}

/// Implicit drag in a powder's gaps: velocity kept per step.
fn porous_factor(dt: f32) -> f32 {
    1.0 / (1.0 + POROUS_DRAG * dt)
}

/// How freely a cell's gas answers a pressure difference (in scratch3,
/// from `refresh_open`): 1 in open space, little in a powder (Darcy flow
/// through a bed), 0 in a fan, whose blades hold their flow whatever the
/// pressure (a blower or bellows: the air it moves has to go somewhere,
/// through the fire if that's the only way).
fn project(w: &mut World, sp: &Spans) {
    use rayon::prelude::*;
    let n = w.mat.len();
    let width = w.w;
    let beta = std::mem::take(&mut w.scratch3);
    let flags = &w.nb_buf;
    let open = &w.open_mask;
    let beta_r = &beta;
    let h = w.h;
    let wrap = w.settings.edges == Edges::Wrap;
    // Divergence (walls mirror the velocity: no flow through them).
    {
        let (u, v) = (&w.u, &w.v);
        w.div.resize(n, 0.0);
        w.div.par_chunks_mut(width).enumerate().for_each(|(y, d)| {
            let (up, dn) = row_nbs(y, width, h, wrap);
            let row = y * width;
            for &(x0, x1) in spans_of(sp, y) {
                for x in x0..x1 {
                    let i = row + x;
                    if !open[i] {
                        d[x] = 0.0;
                        continue;
                    }
                    let fl = flags[i];
                    let nb = nbs(x, row, width, up, dn, wrap);
                    let side = |f: &[f32], k: usize| {
                        if fl & (OPEN_BIT << k) != 0 {
                            f[nb[k].unwrap()]
                        } else if fl & (OUT_BIT << k) != 0 {
                            f[i]
                        } else {
                            -f[i]
                        }
                    };
                    d[x] = 0.5 * (side(u, 0) - side(u, 1) + side(v, 2) - side(v, 3));
                }
            }
        });
    }
    // Face weights for the sum (0 where closed or open to the outside,
    // whose pressure is 0) and 1 / the cell's total weight.
    let mut coef = std::mem::take(&mut w.coef);
    coef.resize(n, [0.0; 4]);
    let mut inv = std::mem::take(&mut w.inv);
    inv.resize(n, 0.0);
    coef.par_chunks_mut(width).zip(inv.par_chunks_mut(width)).enumerate().for_each(|(y, (cr, ir))| {
        let (up, dn) = row_nbs(y, width, h, wrap);
        let row = y * width;
        for x in 0..width {
            // Asleep: weight 0, so the sweeps pass it by.
            ir[x] = 0.0;
        }
        for &(x0, x1) in spans_of(sp, y) {
            for x in x0..x1 {
                let i = row + x;
                let (c, iv) = (&mut cr[x], &mut ir[x]);
                *c = [0.0; 4];
                if !open[i] {
                    continue;
                }
                let fl = flags[i];
                let bi = beta_r[i];
                let nb = nbs(x, row, width, up, dn, wrap);
                let mut cnt = 0.0;
                for k in 0..4 {
                    if fl & (OPEN_BIT << k) != 0 {
                        let f = bi.min(beta_r[nb[k].unwrap()]);
                        c[k] = f;
                        cnt += f;
                    } else if fl & (OUT_BIT << k) != 0 {
                        cnt += bi;
                    }
                }
                if cnt > 0.0 {
                    *iv = 1.0 / cnt;
                }
            }
        }
    });
    // Red-black over-relaxed Gauss-Seidel for ∇·(β∇p) = div, from last
    // step's pressure, in bands of rows, each swept all its iterations
    // while it sits in the cache. A band reads its neighbours' edge rows as
    // they were when it started; the band edges move every step, so no
    // seam stays put.
    let mut p = std::mem::take(&mut w.p);
    p.resize(n, 0.0);
    let div = &w.div;
    let (coef_r, inv_r) = (&coef, &inv);
    let threads = rayon::current_num_threads().max(1);
    let bh = h.div_ceil(threads * 2).max(4);
    let off = (w.frame as usize * 7) % bh;
    let mut cuts = vec![0];
    let mut y = if off == 0 { bh } else { off };
    while y < h {
        cuts.push(y);
        y += bh;
    }
    cuts.push(h);
    let halos: Vec<(Vec<f32>, Vec<f32>)> = cuts
        .windows(2)
        .map(|c| {
            let up = if c[0] == 0 { h - 1 } else { c[0] - 1 };
            let down = if c[1] == h { 0 } else { c[1] };
            (p[up * width..(up + 1) * width].to_vec(), p[down * width..(down + 1) * width].to_vec())
        })
        .collect();
    let mut bands: Vec<(usize, &mut [f32])> = Vec::with_capacity(cuts.len());
    let mut rest: &mut [f32] = &mut p;
    for c in cuts.windows(2) {
        let (a, b) = std::mem::take(&mut rest).split_at_mut((c[1] - c[0]) * width);
        bands.push((c[0], a));
        rest = b;
    }
    bands.into_par_iter().zip(halos.par_iter()).for_each(|((y0, band), (above, below))| {
        let rows = band.len() / width;
        if (y0..y0 + rows).all(|y| spans_of(sp, y).is_empty()) {
            return;
        }
        for _ in 0..PRESSURE_ITERS {
            for colour in 0..2usize {
                for r in 0..rows {
                    let y = y0 + r;
                    let s = spans_of(sp, y);
                    if s.is_empty() {
                        continue;
                    }
                    let row = y * width;
                    let lr = r * width;
                    // This row, and the ones above and below (a halo at
                    // the band's edges).
                    let (head, tail) = band.split_at_mut(lr);
                    let (cur, after) = tail.split_at_mut(width);
                    let up_row: &[f32] = if r == 0 { above } else { &head[lr - width..] };
                    let dn_row: &[f32] = if r + 1 == rows { below } else { &after[..width] };
                    for &(x0, x1) in s {
                        sweep_span(cur, up_row, dn_row, &coef_r[row..row + width], &inv_r[row..row + width], &div[row..row + width], (colour + y) % 2, x0, x1);
                    }
                }
            }
        }
    });
    w.coef = coef;
    w.inv = inv;
    // Subtract the pressure gradient (scaled by each cell's give).
    {
        let pr = &p;
        w.u.par_chunks_mut(width).zip(w.v.par_chunks_mut(width)).enumerate().for_each(|(y, (ur, vr))| {
            let (up, dn) = row_nbs(y, width, h, wrap);
            let row = y * width;
            for &(x0, x1) in spans_of(sp, y) {
                for x in x0..x1 {
                    let i = row + x;
                    let b = beta_r[i];
                    if !open[i] || b == 0.0 {
                        continue;
                    }
                    let fl = flags[i];
                    let nb = nbs(x, row, width, up, dn, wrap);
                    let pv = |k: usize| {
                        if fl & (OPEN_BIT << k) != 0 {
                            pr[nb[k].unwrap()]
                        } else if fl & (OUT_BIT << k) != 0 {
                            0.0
                        } else {
                            pr[i]
                        }
                    };
                    ur[x] -= b * 0.5 * (pv(0) - pv(1));
                    vr[x] -= b * 0.5 * (pv(2) - pv(3));
                }
            }
        });
    }
    w.p = p;
    w.scratch3 = beta;
}

fn diffuse_o2(w: &mut World, rate: f32, sp: &Spans) {
    use rayon::prelude::*;
    let amb_o2 = w.settings.atmosphere.gas().o2;
    let (width, h) = (w.w, w.h);
    let wrap = w.settings.edges == Edges::Wrap;
    let mut out = std::mem::take(&mut w.scratch);
    let (o2, perm, flags) = (&w.o2, &w.perm, &w.nb_buf);
    out.par_chunks_mut(width).enumerate().for_each(|(y, out)| {
        let (up, dn) = row_nbs(y, width, h, wrap);
        let row = y * width;
        for &(x0, x1) in spans_of(sp, y) {
            for x in x0..x1 {
                let i = row + x;
                let pi = perm[i];
                if pi == 0.0 {
                    out[x] = o2[i];
                    continue;
                }
                let fl = flags[i];
                let mut d = 0.0;
                for (k, j) in nbs(x, row, width, up, dn, wrap).into_iter().enumerate() {
                    if fl & (OPEN_BIT << k) != 0 {
                        let j = j.unwrap();
                        d += pi.min(perm[j]) * (o2[j] - o2[i]);
                    } else if fl & (OUT_BIT << k) != 0 {
                        d += pi * (amb_o2 - o2[i]);
                    }
                }
                out[x] = o2[i] + rate * 0.25 * d;
            }
        }
    });
    copy_spans(&mut w.o2, &out, sp, width);
    w.scratch = out;
}

