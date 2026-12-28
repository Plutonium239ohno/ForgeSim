//! The flow, on the cells' faces.
//!
//! Each face between two cells carries the speed of the gas across it (a
//! staggered grid). The pressure pushes the flow across each face by the
//! difference of the pressures either side of it, and the gas, heat,
//! oxygen and smoke a step moves go across faces: what leaves one cell
//! enters the next. So gas and heat are kept exactly, with nothing to put
//! right after, and the pressure solve and the gas it moves agree: what it
//! counts on a face carrying is what it carries. (Kept at the cells'
//! centres, the flow the solve counted on, between neighbours, and the
//! push it gave, across two cells, disagreed by an amount that grew as the
//! speed of sound squared: faster than a few m/s, fires blew at the speed
//! limit and the gas had to be put right every step.)
//!
//! A step:
//! - each face's flow is carried along the flow (looked for back along it,
//!   stopping at walls) and pushed by buoyancy, drag and fans (`predict`);
//! - what heat each face's flow carries is worked out from upstream of it,
//!   as far as the gas goes in a step (a fast jet's face carries what was
//!   several cells back: flux-form semi-Lagrangian), and how readily the
//!   pressure pushes it (`prep_faces`);
//! - the pressure is solved for, implicitly (sound crosses many cells in a
//!   step), from what those faces will carry (`assemble`, then airmg);
//! - each face's flow is pushed by the pressure across it (`correct`), its
//!   push carrying heat just as the solve had it (`face_fluxes`);
//! - each cell's heat (its pressure) changes by what its faces carry and
//!   the work of squeezing it; its gas goes with the heat that leaves it,
//!   at its gas per heat as the step leaves it, found as an implicit upwind
//!   step (`shares_after`, `settle_shares`), its oxygen and smoke with the
//!   gas (`carry`).
//!
//! Fans, powders and turbines hold back how far a face's flow gives to the
//! pressure (a fan holds its speed until its head is overcome; a bed of
//! powder lets gas through slowly, Darcy flow): implicitly, in the solve,
//! however stiff the gas.

use super::*;
use crate::airmg::Level;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

/// The x-face at the left of cell (x, y) (x = w: the right edge's).
#[inline]
pub(super) fn xf(w: usize, x: usize, y: usize) -> usize {
    y * (w + 1) + x
}
/// The y-face above cell (x, y) (y = h: the bottom edge's).
#[inline]
pub(super) fn yf(w: usize, x: usize, y: usize) -> usize {
    y * w + x
}

/// What is across a face: a cell, the open outside (a void edge), or a
/// solid edge.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Side {
    Cell(usize),
    Out,
    Wall,
}

/// The step's view of the world for the work on faces.
pub(super) struct Ctx<'a> {
    pub w: usize,
    pub h: usize,
    pub wrap: bool,
    pub void: bool,
    pub cf: &'a [u8],
    pub awake: &'a [bool],
    pub tw: usize,
    /// Each cell's gas, pressure, temperature over the ambient, oxygen and
    /// smoke at the start of the step.
    pub g: &'a [f32],
    pub p: &'a [f32],
    pub tg: &'a [f32],
    pub o2: &'a [f32],
    pub soot: &'a [f32],
    pub o2_amb: f32,
    /// How much of each cell gas can be in (of its 2×2 finer cells), how
    /// much of each x- and y-face it can cross, and each cell's gravity and
    /// fans' push (summed direction over its open finer cells), in its own
    /// cells/s².
    pub phi: &'a [f32],
    pub ax: &'a [f32],
    pub ay: &'a [f32],
    pub grav: &'a [[f32; 2]],
    pub fan: &'a [[f32; 2]],
}

/// The awake spans of tile rows, for this grid's tiles (half the finer
/// grid's in cells, the same tiles).
#[inline]
fn spans_of(s: &Spans, y: usize) -> &[(usize, usize)] {
    &s[y / CT]
}

impl Ctx<'_> {
    /// Gas can flow in and out of cell i (open, and not shut in by bodies).
    #[inline]
    pub fn flows(&self, i: usize) -> bool {
        self.cf[i] & (F_OPEN | F_SEALED) == F_OPEN
    }
    #[inline]
    pub fn awake(&self, i: usize) -> bool {
        let (x, y) = (i % self.w, i / self.w);
        self.awake[(y / CT) * self.tw + x / CT]
    }
    #[inline]
    fn edge(&self) -> Side {
        if self.void { Side::Out } else { Side::Wall }
    }
    /// Either side of x-face (x, y): left, right.
    #[inline]
    pub fn xsides(&self, x: usize, y: usize) -> (Side, Side) {
        let row = y * self.w;
        let l = if x > 0 {
            Side::Cell(row + x - 1)
        } else if self.wrap {
            Side::Cell(row + self.w - 1)
        } else {
            self.edge()
        };
        let r = if x < self.w {
            Side::Cell(row + x)
        } else if self.wrap {
            Side::Cell(row)
        } else {
            self.edge()
        };
        (l, r)
    }
    /// Either side of y-face (x, y): above, below.
    #[inline]
    pub fn ysides(&self, x: usize, y: usize) -> (Side, Side) {
        let u = if y > 0 {
            Side::Cell((y - 1) * self.w + x)
        } else if self.wrap {
            Side::Cell((self.h - 1) * self.w + x)
        } else {
            self.edge()
        };
        let d = if y < self.h {
            Side::Cell(y * self.w + x)
        } else if self.wrap {
            Side::Cell(x)
        } else {
            self.edge()
        };
        (u, d)
    }
    /// The next cell along (dx, dy) from cell i, or the edge.
    #[inline]
    fn next(&self, i: usize, dx: i32, dy: i32) -> Side {
        let (x, y) = ((i % self.w) as i64 + dx as i64, (i / self.w) as i64 + dy as i64);
        let (w, h) = (self.w as i64, self.h as i64);
        if x >= 0 && y >= 0 && x < w && y < h {
            Side::Cell((y * w + x) as usize)
        } else if self.wrap {
            Side::Cell((y.rem_euclid(h) * w + x.rem_euclid(w)) as usize)
        } else {
            self.edge()
        }
    }
    #[inline]
    fn ok(&self, s: Side) -> bool {
        match s {
            Side::Cell(i) => self.flows(i),
            Side::Out => true,
            Side::Wall => false,
        }
    }
    /// The face between a and b carries gas, and is worked on this step
    /// (a cell beside it is awake).
    #[inline]
    pub fn live(&self, a: Side, b: Side) -> bool {
        let aw = |s: Side| matches!(s, Side::Cell(i) if self.awake(i));
        self.ok(a) && self.ok(b) && (aw(a) || aw(b)) && !(a == Side::Out && b == Side::Out)
    }
    /// How much of a face gas can cross (0: none).
    #[inline]
    pub fn alpha(&self, along_x: bool, f: usize) -> f32 {
        if along_x { self.ax[f] } else { self.ay[f] }
    }
    /// A side's gas, pressure, oxygen and smoke (amounts, not shares).
    #[inline]
    pub fn q(&self, s: Side) -> [f32; 4] {
        match s {
            Side::Cell(i) => {
                let g = self.g[i];
                [g, self.p[i], self.o2[i] * g, self.soot[i] * g]
            }
            _ => [1.0, 1.0, self.o2_amb, 0.0],
        }
    }
    /// The gas's density at a face.
    #[inline]
    pub fn rho(&self, a: Side, b: Side) -> f32 {
        (0.5 * (self.q(a)[0] + self.q(b)[0])).max(RHO_MIN)
    }
    /// A side's temperature over the ambient.
    #[inline]
    fn temp(&self, s: Side) -> f32 {
        match s {
            Side::Cell(i) => self.tg[i],
            _ => 1.0,
        }
    }
}

impl Ctx<'_> {
    /// As `carried`, the pressure (heat) alone.
    pub fn carried_heat(&self, up: Side, dn: Side, c: f32, dx: i32, dy: i32) -> f32 {
        let pv = |s: Side| match s {
            Side::Cell(i) => self.p[i],
            _ => 1.0,
        };
        let i = match up {
            Side::Cell(i) => i,
            _ => return 1.0,
        };
        let pu = self.p[i];
        if c <= 1.0 {
            let back = self.next(i, -dx, -dy);
            let pb = if self.ok(back) { pv(back) } else { pu };
            return pu + 0.5 * (1.0 - c) * van_leer(pu - pb, pv(dn) - pu);
        }
        let (mut sum, mut len, mut left) = (0.0f32, 0.0f32, c);
        let mut s = up;
        loop {
            let take = if s == Side::Out { left } else { left.min(1.0) };
            sum += take * pv(s);
            len += take;
            left -= take;
            if left <= 0.0 {
                break;
            }
            match s {
                Side::Cell(j) => {
                    let nx = self.next(j, -dx, -dy);
                    if !self.ok(nx) {
                        break;
                    }
                    s = nx;
                }
                _ => break,
            }
        }
        sum / len
    }
}

/// A slope limited so a reconstruction doesn't overshoot (van Leer).
#[inline]
fn van_leer(a: f32, b: f32) -> f32 {
    if a * b > 0.0 { 2.0 * a * b / (a + b) } else { 0.0 }
}

/// The spans of tile rows a and b together (either may be missing).
fn union(s: &Spans, a: Option<usize>, b: Option<usize>) -> Vec<(usize, usize)> {
    let mut v: Vec<(usize, usize)> = Vec::new();
    for t in [a, b].into_iter().flatten() {
        v.extend_from_slice(&s[t]);
    }
    v.sort_unstable();
    let mut out: Vec<(usize, usize)> = Vec::with_capacity(v.len());
    for (x0, x1) in v {
        match out.last_mut() {
            Some(l) if x0 <= l.1 => l.1 = l.1.max(x1),
            _ => out.push((x0, x1)),
        }
    }
    out
}

/// The cells either side of y-face row y, as spans of the tile rows they
/// are in.
fn yrow_spans(c: &Ctx, live: &Spans, y: usize) -> Vec<(usize, usize)> {
    let above = if y > 0 { Some((y - 1) / CT) } else if c.wrap { Some((c.h - 1) / CT) } else { None };
    let below = if y < c.h { Some(y / CT) } else if c.wrap { Some(0) } else { None };
    union(live, above, below)
}

/// The x-face flow at a point (bilinear; x-faces sit at (x, y + ½)).
fn sample_x(fu: &[f32], w: usize, h: usize, wrap: bool, px: f32, py: f32) -> f32 {
    let (fx, fy) = (px, py - 0.5);
    let (x0, y0) = (fx.floor(), fy.floor());
    let (tx, ty) = (fx - x0, fy - y0);
    let (x0, y0) = (x0 as i64, y0 as i64);
    let get = |x: i64, y: i64| -> f32 {
        let (x, y) = if wrap { (x.rem_euclid(w as i64), y.rem_euclid(h as i64)) } else { (x.clamp(0, w as i64), y.clamp(0, h as i64 - 1)) };
        fu[xf(w, x as usize, y as usize)]
    };
    let a = get(x0, y0) * (1.0 - tx) + get(x0 + 1, y0) * tx;
    let b = get(x0, y0 + 1) * (1.0 - tx) + get(x0 + 1, y0 + 1) * tx;
    a * (1.0 - ty) + b * ty
}

/// The y-face flow at a point (y-faces sit at (x + ½, y)).
fn sample_y(fv: &[f32], w: usize, h: usize, wrap: bool, px: f32, py: f32) -> f32 {
    let (fx, fy) = (px - 0.5, py);
    let (x0, y0) = (fx.floor(), fy.floor());
    let (tx, ty) = (fx - x0, fy - y0);
    let (x0, y0) = (x0 as i64, y0 as i64);
    let get = |x: i64, y: i64| -> f32 {
        let (x, y) = if wrap { (x.rem_euclid(w as i64), y.rem_euclid(h as i64)) } else { (x.clamp(0, w as i64 - 1), y.clamp(0, h as i64)) };
        fv[yf(w, x as usize, y as usize)]
    };
    let a = get(x0, y0) * (1.0 - tx) + get(x0 + 1, y0) * tx;
    let b = get(x0, y0 + 1) * (1.0 - tx) + get(x0 + 1, y0 + 1) * tx;
    a * (1.0 - ty) + b * ty
}

/// Back from (x, y) by (dx, dy), stopping short of anything gas can't be
/// in (or a solid or void edge): where the flow arriving came from.
fn trace(c: &Ctx, x: f32, y: f32, dx: f32, dy: f32) -> (f32, f32) {
    let l = dx.abs().max(dy.abs());
    if l <= 0.5 {
        return (x + dx, y + dy);
    }
    let n = l.ceil();
    let (sx_, sy_) = (dx / n, dy / n);
    let (mut px, mut py) = (x, y);
    let (wf, hf) = (c.w as f32, c.h as f32);
    for _ in 0..n as usize {
        let (qx, qy) = (px + sx_, py + sy_);
        let (cx, cy) = if c.wrap { (qx.rem_euclid(wf), qy.rem_euclid(hf)) } else { (qx, qy) };
        if cx < 0.0 || cy < 0.0 || cx >= wf || cy >= hf {
            break;
        }
        let i = (cy as usize).min(c.h - 1) * c.w + (cx as usize).min(c.w - 1);
        if !c.flows(i) {
            break;
        }
        (px, py) = (qx, qy);
    }
    (px, py)
}

/// A side's gas per heat (r = g/p: one over its temperature, near
/// enough), oxygen share and smoke share.
#[inline]
fn shares(c: &Ctx, s: Side) -> [f32; 3] {
    match s {
        Side::Cell(i) => [c.g[i] / c.p[i].max(P_MIN), c.o2[i], c.soot[i]],
        _ => [1.0, c.o2_amb, 0.0],
    }
}

/// Shares at a point (cell centres at (x + ½, y + ½)), bilinear over the
/// cells gas is in (the outside past a void edge), `home`'s if none.
fn sample_shares(c: &Ctx, px: f32, py: f32, home: usize) -> [f32; 3] {
    let (fx, fy) = (px - 0.5, py - 0.5);
    let (x0, y0) = (fx.floor(), fy.floor());
    let (tx, ty) = (fx - x0, fy - y0);
    let (x0, y0) = (x0 as i64, y0 as i64);
    let (w, h) = (c.w as i64, c.h as i64);
    let (mut sum, mut wt) = ([0.0f32; 3], 0.0f32);
    for (dx, dy, k) in [(0, 0, (1.0 - tx) * (1.0 - ty)), (1, 0, tx * (1.0 - ty)), (0, 1, (1.0 - tx) * ty), (1, 1, tx * ty)] {
        if k <= 0.0 {
            continue;
        }
        let (mut x, mut y) = (x0 + dx, y0 + dy);
        if c.wrap {
            x = x.rem_euclid(w);
            y = y.rem_euclid(h);
        }
        let side = if x < 0 || y < 0 || x >= w || y >= h {
            if c.void { Side::Out } else { continue }
        } else {
            let i = (y * w + x) as usize;
            if !c.flows(i) {
                continue;
            }
            Side::Cell(i)
        };
        let q = shares(c, side);
        for n in 0..3 {
            sum[n] += k * q[n];
        }
        wt += k;
    }
    if wt <= 1e-6 {
        return shares(c, Side::Cell(home));
    }
    [sum[0] / wt, sum[1] / wt, sum[2] / wt]
}

/// Each flowing cell's shares as the step leaves them (where its gas came
/// from: back along the flow), for what flows out of it to carry: taken at
/// the end of the step, the carrying stays sound however far the gas goes
/// in it (as an implicit step does), and a cell the flow runs through is
/// filled with what comes in, not emptied of what it had.
#[allow(clippy::too_many_arguments)]
pub(super) fn shares_after(c: &Ctx, live: &Spans, fu: &[f32], fv: &[f32], sh: &mut [[f32; 3]], dt: f32, vmax: f32) {
    let w = c.w;
    sh.par_chunks_mut(w).enumerate().for_each(|(y, sr)| {
        for &(x0, x1) in spans_of(live, y) {
            for x in x0..x1 {
                let i = y * w + x;
                if !c.flows(i) {
                    continue;
                }
                let u = (0.5 * (fu[xf(w, x, y)] + fu[xf(w, x + 1, y)])).clamp(-vmax, vmax);
                let v = (0.5 * (fv[yf(w, x, y)] + fv[yf(w, x, y + 1)])).clamp(-vmax, vmax);
                sr[x] = if (u.abs() + v.abs()) * dt < 1e-3 {
                    shares(c, Side::Cell(i))
                } else {
                    let (cx, cy) = (x as f32 + 0.5, y as f32 + 0.5);
                    let (px, py) = trace(c, cx, cy, -u * dt, -v * dt);
                    sample_shares(c, px, py, i)
                };
            }
        }
    });
}

/// Settings for the face push.
pub(super) struct Push {
    pub dt: f32,
    pub damp: f32,
    pub porous: f32,
    /// A fan's push at the ambient density (cells/s²), and its free speed.
    pub fan_acc: f32,
    pub fan_speed: f32,
    pub heat_on: bool,
    /// The fastest the gas may go (cells/s).
    pub vmax: f32,
}

/// The gravity at a face (the mean of its cells').
#[inline]
fn grav(c: &Ctx, a: Side, b: Side) -> (f32, f32) {
    let (mut gx, mut gy, mut n) = (0.0, 0.0, 0.0);
    for s in [a, b] {
        if let Side::Cell(i) = s {
            gx += c.grav[i][0];
            gy += c.grav[i][1];
            n += 1.0;
        }
    }
    if n > 0.0 { (gx / n, gy / n) } else { (0.0, 0.0) }
}

/// The forces on one face's flow `u` (along x if `along_x`), between a
/// and b: buoyancy, drag, powders, fans, turbines. Returns the flow and
/// how far it gives to pressure (β).
#[inline]
fn forces(c: &Ctx, k: &Push, a: Side, b: Side, mut u: f32, along_x: bool) -> (f32, f32) {
    u *= k.damp;
    if k.heat_on {
        let (gx, gy) = grav(c, a, b);
        let g = if along_x { gx } else { gy };
        if g != 0.0 {
            // Hot gas is lighter (density ∝ 1/T): it rises, cold sinks.
            let t = 0.5 * (c.temp(a) + c.temp(b));
            u -= g * BUOYANCY * (t - 1.0) / t.max(1e-3) * k.dt;
        }
    }
    let (mut beta, mut fan, mut across, mut turbine) = (1.0f32, 0.0f32, false, false);
    for s in [a, b] {
        if let Side::Cell(i) = s {
            let f = c.cf[i];
            if f & F_POWDER != 0 {
                beta = beta.min(k.porous);
            }
            if f & F_FAN != 0 {
                let d = c.fan[i][if along_x { 0 } else { 1 }];
                if d != 0.0 {
                    // Half its push on each of its two faces along its
                    // axis (a face between two fan cells: both halves).
                    fan += 0.5 * k.fan_acc * d;
                } else {
                    across = true;
                }
            }
            if f & F_TURBINE != 0 {
                turbine = true;
            }
        }
    }
    // A bed of powder drags the gas through it (implicitly: as much to
    // what the pressure does as to the flow it had).
    u *= beta;
    if across {
        // A fan straightens the flow through it.
        u *= 0.5;
    }
    if fan != 0.0 {
        // A fan pushes hardest when the gas stands, less as it speeds up,
        // nothing at its free speed: a = A·(1 − u/U), taken implicitly
        // (A·dt is many times U when the gas is stiff). Its give to the
        // pressure is held back the same way: blowing against a closed
        // box it holds its head, A·ρ of pressure per cell, no more.
        let rho = c.rho(a, b);
        let a_ = fan.abs() / rho;
        let s = fan.signum();
        let kk = a_ * k.dt / k.fan_speed;
        u = s * (s * u + a_ * k.dt) / (1.0 + kk);
        beta /= 1.0 + kk;
    }
    if turbine {
        // A turbine takes a share of the flow's speed (implicitly too).
        u *= 1.0 - TURBINE_DRAG;
        beta *= 1.0 - TURBINE_DRAG;
    }
    (u.clamp(-k.vmax, k.vmax), beta)
}

/// Each live face's flow carried along and pushed (into nfu, nfv), its
/// give (bu, bv), and what it will carry (qx, qy).
#[allow(clippy::too_many_arguments)]
pub(super) fn predict(c: &Ctx, live: &Spans, fu: &[f32], fv: &[f32], nfu: &mut [f32], nfv: &mut [f32], bu: &mut [f32], bv: &mut [f32], k: &Push) {
    let (wd, h, wrap, dt) = (c.w, c.h, c.wrap, k.dt);
    // x-faces, row by row.
    nfu.par_chunks_mut(wd + 1).zip(bu.par_chunks_mut(wd + 1)).enumerate().for_each(|(y, (nr, br))| {
        for &(x0, x1) in spans_of(live, y) {
            for x in x0..=x1 {
                if wrap && x == wd {
                    continue;
                }
                let (a, b) = c.xsides(x, y);
                if !c.live(a, b) || c.ax[xf(wd, x, y)] == 0.0 {
                    nr[x] = 0.0;
                    br[x] = 0.0;
                    continue;
                }
                let u = fu[xf(wd, x, y)];
                // The flow across, from the four y-faces about it.
                let cols = [if x > 0 { Some(x - 1) } else if wrap { Some(wd - 1) } else { None }, if x < wd { Some(x) } else if wrap { Some(0) } else { None }];
                let (mut v, mut n) = (0.0f32, 0.0f32);
                for cx in cols.into_iter().flatten() {
                    v += fv[yf(wd, cx, y)] + fv[yf(wd, cx, y + 1)];
                    n += 2.0;
                }
                let v = if n > 0.0 { v / n } else { 0.0 };
                let un = if (u.abs() + v.abs()) * dt < 1e-3 {
                    u
                } else {
                    let (px, py) = trace(c, x as f32, y as f32 + 0.5, -u * dt, -v * dt);
                    sample_x(fu, wd, h, wrap, px, py)
                };
                let (un, beta) = forces(c, k, a, b, un, true);
                nr[x] = un;
                br[x] = beta;
            }
        }
        if wrap {
            nr[wd] = nr[0];
            br[wd] = br[0];
        }
    });
    // y-faces.
    nfv.par_chunks_mut(wd).zip(bv.par_chunks_mut(wd)).enumerate().for_each(|(y, (nr, br))| {
        if wrap && y == h {
            return;
        }
        for (x0, x1) in yrow_spans(c, live, y) {
            for x in x0..x1 {
                let (a, b) = c.ysides(x, y);
                if !c.live(a, b) || c.ay[yf(wd, x, y)] == 0.0 {
                    nr[x] = 0.0;
                    br[x] = 0.0;
                    continue;
                }
                let v = fv[yf(wd, x, y)];
                let rows = [if y > 0 { Some(y - 1) } else if wrap { Some(h - 1) } else { None }, if y < h { Some(y) } else if wrap { Some(0) } else { None }];
                let (mut u, mut n) = (0.0f32, 0.0f32);
                for ry in rows.into_iter().flatten() {
                    u += fu[xf(wd, x, ry)] + fu[xf(wd, x + 1, ry)];
                    n += 2.0;
                }
                let u = if n > 0.0 { u / n } else { 0.0 };
                let vn = if (u.abs() + v.abs()) * dt < 1e-3 {
                    v
                } else {
                    let (px, py) = trace(c, x as f32 + 0.5, y as f32, -u * dt, -v * dt);
                    sample_y(fv, wd, h, wrap, px, py)
                };
                let (vn, beta) = forces(c, k, a, b, vn, false);
                nr[x] = vn;
                br[x] = beta;
            }
        }
    });
    if wrap {
        nfv.copy_within(0..wd, h * wd);
        bv.copy_within(0..wd, h * wd);
    }
}

/// Each live face's entry of qx/qy set by `f(a, b, face index, along x,
/// the entry as it was)`, others zeroed (row-parallel; wrapped edges
/// mirrored).
fn each_face<F>(c: &Ctx, live: &Spans, qx: &mut [[f32; 4]], qy: &mut [[f32; 4]], f: F)
where
    F: Fn(Side, Side, usize, bool, [f32; 4]) -> [f32; 4] + Sync,
{
    let (wd, h, wrap) = (c.w, c.h, c.wrap);
    qx.par_chunks_mut(wd + 1).enumerate().for_each(|(y, qr)| {
        for &(x0, x1) in spans_of(live, y) {
            for x in x0..=x1 {
                if wrap && x == wd {
                    continue;
                }
                let (a, b) = c.xsides(x, y);
                let fi = xf(wd, x, y);
                qr[x] = if c.live(a, b) && c.ax[fi] > 0.0 { f(a, b, fi, true, qr[x]) } else { [0.0; 4] };
            }
        }
        if wrap {
            qr[wd] = qr[0];
        }
    });
    qy.par_chunks_mut(wd).enumerate().for_each(|(y, qr)| {
        if wrap && y == h {
            return;
        }
        for (x0, x1) in yrow_spans(c, live, y) {
            for x in x0..x1 {
                let (a, b) = c.ysides(x, y);
                let fi = yf(wd, x, y);
                qr[x] = if c.live(a, b) && c.ay[fi] > 0.0 { f(a, b, fi, false, qr[x]) } else { [0.0; 4] };
            }
        }
    });
    if wrap {
        qy.copy_within(0..wd, h * wd);
    }
}

/// Each live face's [H, k, P̄, a] into qx/qy, for the pressure solve
/// (see `assemble`) and the flows after it: H the heat (pressure) the flow
/// before the push (u*) carries per unit of it, the mean over the stretch
/// upstream it sweeps in the step; k = β/ρ, how readily the pressure
/// pushes it; P̄ the two sides' mean pressure, that the push carries heat
/// at; a = a0·k·P̄ its coupling in the solve.
#[allow(clippy::too_many_arguments)]
pub(super) fn prep_faces(c: &Ctx, live: &Spans, nfu: &[f32], nfv: &[f32], bu: &[f32], bv: &[f32], qx: &mut [[f32; 4]], qy: &mut [[f32; 4]], a0: f32, dt: f32) {
    each_face(c, live, qx, qy, |a, b, f, along_x, _| {
        let (us, beta) = if along_x { (nfu[f], bu[f]) } else { (nfv[f], bv[f]) };
        let pb = pbar(c, a, b).max(P_MIN);
        // (Where the pressure holds the flow back — fans, turbines, a bed
        // of powder — at P̄, as the push carries it: there the push undoes
        // much of the flow before it, and with that carrying H and the
        // push taking it back at P̄, a fan blowing into a shut box pumped
        // heat from one side to the other, 20 K apart.)
        let hf = if us == 0.0 {
            0.0
        } else if beta < 1.0 {
            pb
        } else {
            let (dx, dy) = if along_x { (1, 0) } else { (0, 1) };
            let cr = us.abs() * dt;
            if us > 0.0 { c.carried_heat(a, b, cr, dx, dy) } else { c.carried_heat(b, a, cr, -dx, -dy) }
        };
        let k = if beta > 0.0 { beta / c.rho(a, b) } else { 0.0 };
        [hf, k, pb, c.alpha(along_x, f) * a0 * k * pb]
    });
}

/// What crosses each live face from a to b per unit time, into qx/qy
/// (which held `prep_faces`'): [A, Q, P̄, a], A the heat it carries along
/// and Q that and the work it does: the flow before the push (u*)
/// carries H, the push (u − u*) carries heat at P̄, as the pressure solve
/// has it, and the whole flow works at (γ−1)·P̄ — squeezing the cell it
/// goes into, letting expand the one it leaves. (Work as a flux: what one
/// cell's gas gains by it the other's loses. Taken as each cell's own,
/// (γ−1)·p_i·div u for the flow before the push and the push's at P̄, the
/// two didn't cancel where the push undid the flow: a fan blowing into a
/// shut box made heat from nothing, its air at 350 K.) (Gas, oxygen and
/// smoke go along with A: see `carry`.)
pub(super) fn face_fluxes(c: &Ctx, live: &Spans, fu: &[f32], fv: &[f32], nfu: &[f32], nfv: &[f32], qx: &mut [[f32; 4]], qy: &mut [[f32; 4]]) {
    each_face(c, live, qx, qy, |_, _, f, along_x, q| {
        let (u, us) = if along_x { (fu[f], nfu[f]) } else { (fv[f], nfv[f]) };
        let du = u - us;
        let al = c.alpha(along_x, f);
        let carried = al * (us * q[0] + du * q[2]);
        [carried, carried + al * u * (GAMMA - 1.0) * q[2], q[2], q[3]]
    });
}

/// The face pressure the pressure's push carries heat at: the two sides'
/// mean (the same both ways, so the solve's couplings are).
#[inline]
fn pbar(c: &Ctx, a: Side, b: Side) -> f32 {
    0.5 * (c.q(a)[1] + c.q(b)[1])
}

/// The four faces of cell (x, y): (is an x-face, face index, the sides
/// across it, +1 if flow along the axis leaves the cell through it).
#[inline]
fn faces_of(c: &Ctx, x: usize, y: usize) -> [(bool, usize, (Side, Side), f32); 4] {
    let w = c.w;
    // (Wrapped round, the right edge's face is the left's, and the bottom
    // edge's the top's: the faces' passes keep the first only.)
    let xr = if c.wrap && x + 1 == w { 0 } else { x + 1 };
    let yb = if c.wrap && y + 1 == c.h { 0 } else { y + 1 };
    [
        (true, xf(w, x, y), c.xsides(x, y), -1.0),
        (true, xf(w, xr, y), c.xsides(xr, y), 1.0),
        (false, yf(w, x, y), c.ysides(x, y), -1.0),
        (false, yf(w, x, yb), c.ysides(x, yb), 1.0),
    ]
}

/// The pressure equations: for each awake cell that gas flows in, with
/// x = p′ − 1 (p′ the pressure after the step),
///   x_i + Σ_f a_f (x_i − x_j) = p̂_i − 1,
///   a_f = dt²·c²·β_f·P̄_f/ρ_f   (P̄_f/ρ_f: the face's temperature, near
///   enough: sound is faster in hot gas),
///   p̂_i = p_i − dt·Σ_f (H_f + (γ−1)·p_i)·u*_f   (u*_f: outward; H_f, the
///   pressure it carries, from upstream),
/// from the cell's heat (its pressure) changing by what its faces carry
/// and the work of squeezing it, each face's flow pushed by the pressure
/// across it: u_f = u*_f − dt·(c²/γ)·β_f/ρ_f·Δp′, that push carrying heat
/// (and doing work) at γ·P̄_f, P̄_f the two sides' mean pressure: the same
/// both ways, so the couplings are, as the solve needs; and `carry` does
/// just this, so the pressure the step leaves is the one solved for.
/// (Taken as γ·p_i, a cold cell beside a hot one got many times the heat
/// the solve gave it, and blew up.) Faces
/// to the outside hold it at one atmosphere; across a wrapped edge the
/// solve doesn't reach, and the far side is held as it was.
#[allow(clippy::too_many_arguments)]
pub(super) fn assemble(c: &Ctx, live: &Spans, nfu: &[f32], nfv: &[f32], qx: &[[f32; 4]], qy: &[[f32; 4]], l0: &mut Level, dt: f32) {
    let (w, h) = (c.w, c.h);
    let he = l0.he;
    // Whether a cell gets an equation.
    let has_eq = |j: usize| c.flows(j) && spans_of(live, j / w).iter().any(|&(x0, x1)| (x0..x1).contains(&(j % w)));
    let Level { ce, cs, idg, m, b, mass, x, seam_x, seam_y, .. } = l0;
    for (y, s) in seam_x.iter_mut().enumerate() {
        *s = if c.wrap && w > 1 && has_eq(y * w) && has_eq(y * w + w - 1) { qx[xf(w, 0, y)][3] } else { 0.0 };
    }
    for (xx, s) in seam_y.iter_mut().enumerate() {
        *s = if c.wrap && h > 1 && has_eq(xx) && has_eq((h - 1) * w + xx) { qy[yf(w, xx, 0)][3] } else { 0.0 };
    }
    rows_mut!(w, [ce, cs, idg, m, b, mass, x], |y, (er, sr, ir, mr, br, msr, xr)| {
        ir.fill(0.0);
        mr.fill(0.0);
        for &(x0, x1) in spans_of(live, y) {
            for xx in x0..x1 {
                let i = y * w + xx;
                let k = sx(xx, he);
                er[k] = if xx + 1 < w { qx[xf(w, xx + 1, y)][3] } else { 0.0 };
                sr[k] = if y + 1 < h { qy[yf(w, xx, y + 1)][3] } else { 0.0 };
                let flows = c.flows(i);
                // The first guess: the pressure as it stands (the last
                // step's answer, as carried, and whatever's warmed it since).
                xr[k] = if flows { c.p[i] - 1.0 } else { 0.0 };
                // (Asleep cells beside awake ones too: gas crosses into them,
                // and a cell that took it with no say in the pressure filled
                // without limit. Their faces to the asleep beyond are shut.)
                if !flows {
                    continue;
                }
                let p = c.p[i].max(P_MIN);
                let phi = c.phi[i];
                let (mut diag, mut lag, mut flux) = (phi, 0.0f32, 0.0f32);
                for (is_x, f, (a, b), out) in faces_of(c, xx, y) {
                    let (u, q) = if is_x { (nfu[f], qx[f]) } else { (nfv[f], qy[f]) };
                    let (a_, hf, pb) = (q[3], q[0], q[2]);
                    if a_ == 0.0 && u == 0.0 {
                        continue;
                    }
                    diag += a_;
                    let other = if out > 0.0 { b } else { a };
                    // Across a wrapped edge, to a cell without an equation:
                    // held as it was. (With one: coupled in the solve, as
                    // `seam_x`, `seam_y`. Held, the seam's pressure lagged
                    // a step behind, and stiff gas blew up along it.)
                    let wrapped = if is_x { (out < 0.0 && xx == 0) || (out > 0.0 && xx + 1 == w) } else { (out < 0.0 && y == 0) || (out > 0.0 && y + 1 == h) };
                    if wrapped && let Side::Cell(j) = other && !has_eq(j) {
                        lag += a_ * (c.p[j] - 1.0);
                    }
                    flux += out * u * c.alpha(is_x, f) * (hf + (GAMMA - 1.0) * pb);
                }
                // (The equation times the cell's share open: its mass φ,
                // its faces' couplings as open as they are, symmetric.)
                br[k] = phi * (p - 1.0) - dt * flux + lag;
                msr[k] = phi;
                ir[k] = 1.0 / diag;
                mr[k] = 1.0;
            }
        }
    });
}

/// Each live face's flow pushed by the pressure solved for (x, in the
/// solve's layout), into fu, fv.
#[allow(clippy::too_many_arguments)]
pub(super) fn correct(c: &Ctx, live: &Spans, xs: &[f32], dxs: &[f32], he: usize, nfu: &[f32], nfv: &[f32], qx: &[[f32; 4]], qy: &[[f32; 4]], fu: &mut [f32], fv: &mut [f32], kd: f32) {
    let (wd, h, wrap) = (c.w, c.h, c.wrap);
    // The solved pressure less one, as the first guess and the change to
    // it (differenced apart, for precision: see `Level::dx`).
    let pat = |s: Side| match s {
        Side::Cell(i) => {
            let k = (i / wd) * wd + sx(i % wd, he);
            (xs[k], dxs[k])
        }
        _ => (0.0, 0.0),
    };
    // (k = 0 and u* = 0 on faces that aren't live.)
    let push = |a: Side, b: Side, u: f32, k: f32| -> f32 {
        if k == 0.0 {
            return u;
        }
        let ((xa, da), (xb, db)) = (pat(a), pat(b));
        let ok = |x: f32, d: f32| (P_MIN..=P_MAX).contains(&(1.0 + x + d));
        let dp = if ok(xa, da) && ok(xb, db) { (xb - xa) + (db - da) } else { (1.0 + xb + db).clamp(P_MIN, P_MAX) - (1.0 + xa + da).clamp(P_MIN, P_MAX) };
        u - kd * k * dp
    };
    fu.par_chunks_mut(wd + 1).enumerate().for_each(|(y, fr)| {
        for &(x0, x1) in spans_of(live, y) {
            for x in x0..=x1 {
                if wrap && x == wd {
                    continue;
                }
                let (a, b) = c.xsides(x, y);
                let k = xf(wd, x, y);
                fr[x] = push(a, b, nfu[k], qx[k][1]);
            }
        }
        if wrap {
            fr[wd] = fr[0];
        }
    });
    fv.par_chunks_mut(wd).enumerate().for_each(|(y, fr)| {
        if wrap && y == h {
            return;
        }
        for (x0, x1) in yrow_spans(c, live, y) {
            for x in x0..x1 {
                let (a, b) = c.ysides(x, y);
                let k = yf(wd, x, y);
                fr[x] = push(a, b, nfv[k], qy[k][1]);
            }
        }
    });
    if wrap {
        fv.copy_within(0..wd, h * wd);
    }
}

/// Each flowing cell's heat (pressure) after the step: what crosses its
/// faces (qx, qy: see `face_fluxes`). (Just what the pressure solve has
/// it.)
#[inline]
fn heat_after(c: &Ctx, qx: &[[f32; 4]], qy: &[[f32; 4]], x: usize, y: usize, dt: f32) -> f32 {
    let i = y * c.w + x;
    let mut q = 0.0;
    for (is_x, f, _, o) in faces_of(c, x, y) {
        q -= dt * o * if is_x { qx[f][1] } else { qy[f][1] };
    }
    c.p[i] + q / c.phi[i]
}

/// One cell's gas balance for `settle_shares`: what it keeps (g, and its
/// oxygen and smoke, g·o, g·s), its heat after the step plus what leaves
/// it (den), and what comes in: from each neighbour (`nb`, NONE: none) its
/// heat carried (`w`, times that neighbour's r′ the gas), and from the
/// outside (`cin`: gas, oxygen, smoke).
#[derive(Clone, Copy, Default)]
pub(super) struct Balance {
    keep: [f32; 3],
    den: f32,
    w: [f32; 4],
    nb: [u32; 4],
    cin: [f32; 3],
}

const NONE: u32 = u32::MAX;

/// A pointer to share among threads that write disjoint cells.
#[derive(Clone, Copy)]
struct Shared(*mut [f32; 3]);
unsafe impl Send for Shared {}
unsafe impl Sync for Shared {}

/// The shares (sh, first guessed by `shares_after`) settled toward what
/// the cells' gas balances say: a cell's gas after the step is its heat
/// after (p′) times its gas per heat r′, and what leaves it carries r′ too:
///   r′_i·(p′_i + Σ_out A) = g_i + Σ_in A·r′_j,
/// its oxygen and smoke the mean of its own and what comes in, by gas. (A
/// backward step for the carrying, upwind: sound however far the gas goes
/// in a step. A sample back along the flow alone doesn't know a cell that's
/// being filled from upstream is filling, and emptied it.)
///
/// Solved by Gauss-Seidel sweeps, along x both ways then along y both
/// ways, each cell taking its neighbours as they stand: a sweep the way
/// the gas goes settles a whole stretch of it at once, however far it
/// goes in the step (a blast at a hundred cells a step), where rounds of
/// Jacobi took one cell per round. (Rows, or strips of columns, in
/// parallel: the even ones, then the odd, so none reads what another is
/// writing.) Rounds of four till no r′ moves by more than `tol` of itself
/// (`iters` the most); returns the rounds. (bal, pn: scratch.)
#[allow(clippy::too_many_arguments)]
pub(super) fn settle_shares(c: &Ctx, live: &Spans, qx: &[[f32; 4]], qy: &[[f32; 4]], sh: &mut [[f32; 3]], bal: &mut Vec<Balance>, pn: &mut [f32], iters: usize, tol: f32, dt: f32) -> usize {
    let (w, h) = (c.w, c.h);
    if bal.len() != w * h {
        bal.clear();
        bal.resize(w * h, Balance::default());
    }
    // The balances.
    pn.par_chunks_mut(w).zip(bal.par_chunks_mut(w)).enumerate().for_each(|(y, (pr, br))| {
        for &(x0, x1) in spans_of(live, y) {
            for x in x0..x1 {
                let i = y * w + x;
                br[x].den = 0.0;
                if !c.flows(i) {
                    continue;
                }
                pr[x] = heat_after(c, qx, qy, x, y, dt).max(P_MIN);
                let (g, phi) = (c.g[i], c.phi[i]);
                let mut b = Balance { keep: [phi * g, phi * g * c.o2[i], phi * g * c.soot[i]], den: phi * pr[x], nb: [NONE; 4], ..Default::default() };
                for (d, (is_x, f, (sa, sb), o)) in faces_of(c, x, y).into_iter().enumerate() {
                    let fl = o * dt * if is_x { qx[f][0] } else { qy[f][0] };
                    if fl > 0.0 {
                        b.den += fl;
                    } else if fl < 0.0 {
                        match if o > 0.0 { sb } else { sa } {
                            Side::Cell(j) => {
                                b.w[d] = -fl;
                                b.nb[d] = j as u32;
                            }
                            side => {
                                let q = shares(c, side);
                                let m = -fl * q[0];
                                b.cin[0] += m;
                                b.cin[1] += m * q[1];
                                b.cin[2] += m * q[2];
                            }
                        }
                    }
                }
                br[x] = b;
            }
        }
    });
    let bal = &*bal;
    let ptr = Shared(sh.as_mut_ptr());
    // One cell settled, its neighbours as they stand; how far its r′ moved.
    let settle = move |i: usize| -> f32 {
        let b = &bal[i];
        if b.den <= 0.0 {
            return 0.0;
        }
        let p = ptr;
        let (mut gm, mut go, mut gs) = (b.keep[0] + b.cin[0], b.keep[1] + b.cin[1], b.keep[2] + b.cin[2]);
        for d in 0..4 {
            if b.nb[d] != NONE {
                // SAFETY: neighbours are read while no other thread writes
                // them (see the phases below).
                let q = unsafe { *p.0.add(b.nb[d] as usize) };
                let m = b.w[d] * q[0];
                gm += m;
                go += m * q[1];
                gs += m * q[2];
            }
        }
        // SAFETY: cell i is written by this thread alone.
        let cur = unsafe { &mut *p.0.add(i) };
        if gm <= 1e-9 {
            return 0.0;
        }
        let r = gm / b.den;
        let moved = (r - cur[0]).abs() / cur[0].max(1e-6);
        *cur = [r, go / gm, gs / gm];
        moved
    };
    // By tiles: after the first round, only those where something moved
    // by more than `tol`, and those around them (most of the gas is
    // settled in one).
    let (tw, th) = (w.div_ceil(CT), h.div_ceil(CT));
    let mut act = vec![true; tw * th];
    let moved_t: Vec<AtomicU32> = (0..tw * th).map(|_| AtomicU32::new(0)).collect();
    let note = |t: usize, m: f32| {
        if m > tol {
            moved_t[t].fetch_max(m.to_bits(), Relaxed);
        }
    };
    // The phases: even, odd, and (wrapped round, an odd count) the last on
    // its own, as it neighbours the first.
    let phase_of = |k: usize, n: usize| if c.wrap && n % 2 == 1 && k + 1 == n { 2 } else { k % 2 };
    for k in 0..iters {
        moved_t.iter().for_each(|m| m.store(0, Relaxed));
        for (along_x, fwd) in [(true, true), (true, false), (false, true), (false, false)] {
            for phase in 0..3 {
                let act = &act;
                if along_x {
                    (0..h).into_par_iter().filter(|&y| phase_of(y, h) == phase).for_each(|y| {
                        let ty = y / CT;
                        let run = |x0: usize, x1: usize| {
                            let mut tx = x0 / CT;
                            let mut lo = x0;
                            while lo < x1 {
                                let hi = ((tx + 1) * CT).min(x1);
                                let t = ty * tw + tx;
                                if act[t] {
                                    let mut m = 0.0f32;
                                    if fwd {
                                        for x in lo..hi {
                                            m = m.max(settle(y * w + x));
                                        }
                                    } else {
                                        for x in (lo..hi).rev() {
                                            m = m.max(settle(y * w + x));
                                        }
                                    }
                                    note(t, m);
                                }
                                lo = hi;
                                tx += 1;
                            }
                        };
                        let spans = spans_of(live, y);
                        if fwd {
                            spans.iter().for_each(|&(x0, x1)| run(x0, x1));
                        } else {
                            // (Tiles backwards too.)
                            for &(x0, x1) in spans.iter().rev() {
                                let mut t1 = x1;
                                while t1 > x0 {
                                    let t0 = (((t1 - 1) / CT) * CT).max(x0);
                                    run(t0, t1);
                                    t1 = t0;
                                }
                            }
                        }
                    });
                } else {
                    (0..tw).into_par_iter().filter(|&st| phase_of(st, tw) == phase).for_each(|tx| {
                        let (sx0, sx1) = (tx * CT, ((tx + 1) * CT).min(w));
                        let mut row = |y: usize| {
                            let t = (y / CT) * tw + tx;
                            if !act[t] {
                                return;
                            }
                            let mut m = 0.0f32;
                            for &(x0, x1) in spans_of(live, y) {
                                for x in x0.max(sx0)..x1.min(sx1) {
                                    m = m.max(settle(y * w + x));
                                }
                            }
                            note(t, m);
                        };
                        if fwd {
                            (0..h).for_each(&mut row);
                        } else {
                            (0..h).rev().for_each(&mut row);
                        }
                    });
                }
            }
        }
        let mut any = false;
        for ty in 0..th {
            for tx in 0..tw {
                let mut a = false;
                'n: for dy in -1i32..=1 {
                    for dx in -1i32..=1 {
                        let (mut x, mut y) = (tx as i32 + dx, ty as i32 + dy);
                        if c.wrap {
                            x = x.rem_euclid(tw as i32);
                            y = y.rem_euclid(th as i32);
                        }
                        if x >= 0 && y >= 0 && (x as usize) < tw && (y as usize) < th && moved_t[y as usize * tw + x as usize].load(Relaxed) != 0 {
                            a = true;
                            break 'n;
                        }
                    }
                }
                act[ty * tw + tx] = a;
                any |= a;
            }
        }
        if !any {
            return k + 1;
        }
    }
    iters
}

/// The gas crossing a face from a to b per unit time (and the shares it
/// carries): its heat carried along (A) times the gas per heat of the side
/// it leaves, as that side ends the step (sh).
#[inline]
fn gas_flux(c: &Ctx, sh: &[[f32; 3]], a: Side, b: Side, flux: f32) -> (f32, [f32; 3]) {
    let s = match if flux > 0.0 { a } else { b } {
        Side::Cell(j) => sh[j],
        o => shares(c, o),
    };
    (flux * s[0], s)
}

/// Each cell's share of the gas leaving it that leaves (lam): less than
/// all if it would leave the cell (next to) empty. (qx, qy: the faces'
/// fluxes, see `face_fluxes`.)
#[allow(clippy::too_many_arguments)]
pub(super) fn limit(c: &Ctx, live: &Spans, qx: &[[f32; 4]], qy: &[[f32; 4]], sh: &[[f32; 3]], lam: &mut [f32], dt: f32) {
    let w = c.w;
    lam.par_chunks_mut(w).enumerate().for_each(|(y, lr)| {
        for &(x0, x1) in spans_of(live, y) {
            for x in x0..x1 {
                let i = y * w + x;
                lr[x] = 1.0;
                if !c.flows(i) {
                    continue;
                }
                let (mut inn, mut out) = (0.0f32, 0.0f32);
                for (is_x, f, (a, b), o) in faces_of(c, x, y) {
                    let fl = if is_x { qx[f][0] } else { qy[f][0] };
                    if fl == 0.0 {
                        continue;
                    }
                    let m = -o * dt * gas_flux(c, sh, a, b, fl).0;
                    if m > 0.0 { inn += m } else { out -= m }
                }
                let g = c.g[i] * c.phi[i];
                let floor = 0.02 * g + 1e-5;
                if out > 0.0 && g + inn - out < floor {
                    lr[x] = ((g + inn - floor) / out).clamp(0.0, 1.0);
                }
            }
        }
    });
}

/// Each cell's gas, heat, oxygen and smoke changed by what crosses its
/// faces (qx, qy: see `face_fluxes`; the gas leaving each cell scaled by
/// its `lam`), and the work of squeezing it by the flow before the push
/// (nfu, nfv). Out: new gas, pressure (heat), oxygen and smoke amounts.
#[allow(clippy::too_many_arguments)]
#[inline]
pub(super) fn carry(c: &Ctx, qx: &[[f32; 4]], qy: &[[f32; 4]], sh: &[[f32; 3]], lam: &[f32], x: usize, y: usize, dt: f32) -> ([f32; 4], [f32; 4]) {
    let i = y * c.w + x;
    let mut d = [0.0f32; 4];
    // (And the gas out through each face, for the air's other gases.)
    let mut mo = [0.0f32; 4];
    for (e, (is_x, f, (a, b), o)) in faces_of(c, x, y).into_iter().enumerate() {
        let fx = if is_x { qx[f] } else { qy[f] };
        d[1] -= dt * o * fx[1];
        if fx[0] == 0.0 {
            continue;
        }
        let (m, s) = gas_flux(c, sh, a, b, fx[0]);
        let l = match if fx[0] > 0.0 { a } else { b } {
            Side::Cell(j) => lam[j],
            _ => 1.0,
        };
        let m = dt * o * l * m;
        mo[e] = m;
        d[0] -= m;
        d[2] -= m * s[1];
        d[3] -= m * s[2];
    }
    // (Per its open share: the faces' fluxes are amounts.)
    let (q, k) = (c.q(Side::Cell(i)), 1.0 / c.phi[i]);
    ([q[0] + k * d[0], q[1] + k * d[1], q[2] + k * d[2], q[3] + k * d[3]], mo)
}

/// The air's other gases (see `gases`) carried across the faces with the
/// gas: each face's gas out of a cell (`mf`, as `carry` worked it out)
/// takes the gases of the cell it leaves as mixed with what comes into it
/// (upwind, conservatively: what one cell loses its neighbour gains).
/// `sp`: the shares as gathered; `out`: each cell's gas after. Into `res`,
/// over the spans `live` where the gases are (`spm`) only: elsewhere `res`
/// is left as it was, never read. (`scratch` for the rounds; both kept
/// from step to step.)
#[allow(clippy::too_many_arguments)]
pub(super) fn spread(c: &Ctx, live: &Spans, sp: &[f32], mf: &[[f32; 4]], out: &[[f32; 4]], amb: &crate::gases::Mix, spm: &[bool], fw: usize, ks: &[usize], res: &mut Vec<f32>, scratch: &mut [Vec<f32>; 3]) {
    // (Only the gases there are anywhere; the rest are the atmosphere's
    // everywhere, as they stay. Packed: kn of them a cell, `ks`.)
    let kn = ks.len();
    let n = c.w * c.h;
    for v in std::iter::once(&mut *res).chain(scratch.iter_mut()) {
        v.resize(n * kn, 0.0);
    }
    if kn == 0 {
        return;
    }
    let amb_rest: f32 = (0..crate::gases::NS).filter(|k| !ks.contains(k)).map(|k| amb[k]).sum();
    let side_of = |i: usize, sides: (Side, Side)| -> Side {
        match sides {
            (Side::Cell(a), b) if a == i => b,
            (a, _) => a,
        }
    };
    let on = |i: usize| c.flows(i) && super::coarse::sp_on(spm, fw, i % c.w, i / c.w);
    // The cells worked on: the spans where the gases are.
    let ms = super::coarse::mask_spans(live, spm, fw, CT);
    let ambk: Vec<f32> = ks.iter().map(|&k| amb[k]).collect();
    let own = sp;
    debug_assert_eq!(own.len(), n * kn);
    // (A cell's gases in a packed buffer. A neighbour's: as worked out
    // where worked on, as gathered where not.)
    let at = |j: usize| j * kn..j * kn + kn;
    // The gases each cell lets out: its own mixed with what comes in, the
    // gases of what comes in as its neighbours let them out (implicit
    // upwind: worked out over a few rounds; with a blast through it a cell
    // can let out more gas than it held).
    let [mixed, next, after_k] = scratch;
    for round in 0..SPREAD_ROUNDS {
        let prev: &[f32] = if round == 0 { own } else { &*mixed };
        next.par_chunks_mut(c.w * kn).enumerate().for_each(|(y, row)| {
            let mut a = [0.0f32; crate::gases::NS];
            for &(x0, x1) in spans_of(&ms, y) {
                for x in x0..x1 {
                    let i = y * c.w + x;
                    if !c.flows(i) {
                        continue;
                    }
                    let g = c.g[i] * c.phi[i];
                    for q in 0..kn {
                        a[q] = own[i * kn + q] * g;
                    }
                    let mut tot = g;
                    for (e, (_, _, sides, _)) in faces_of(c, x, y).into_iter().enumerate() {
                        let m = mf[i][e];
                        if m >= 0.0 {
                            continue;
                        }
                        let from: &[f32] = match side_of(i, sides) {
                            Side::Cell(j) => {
                                if on(j) { &prev[at(j)] } else { &own[at(j)] }
                            }
                            Side::Wall => continue,
                            _ => &ambk,
                        };
                        tot -= m;
                        for q in 0..kn {
                            a[q] -= m * from[q];
                        }
                    }
                    for q in 0..kn {
                        row[x * kn + q] = if tot > 1e-12 { (a[q] / tot).clamp(0.0, 1.0) } else { own[i * kn + q] };
                    }
                }
            }
        });
        std::mem::swap(mixed, next);
    }
    let mixed = &*mixed;
    // What each cell has after; and what crosses the edge of the world,
    // each way: the totals after should be the totals before and that.
    let edge: Vec<Vec<f64>> = after_k
        .par_chunks_mut(c.w * kn)
        .enumerate()
        .map(|(y, row)| {
            let mut net = vec![0.0f64; kn];
            let mut a = [0.0f32; crate::gases::NS];
            for &(x0, x1) in spans_of(&ms, y) {
                for x in x0..x1 {
                    let i = y * c.w + x;
                    if !c.flows(i) {
                        continue;
                    }
                    let g = c.g[i] * c.phi[i];
                    for q in 0..kn {
                        a[q] = own[i * kn + q] * g;
                    }
                    for (e, (_, _, sides, _)) in faces_of(c, x, y).into_iter().enumerate() {
                        let m = mf[i][e];
                        if m == 0.0 {
                            continue;
                        }
                        let nb = side_of(i, sides);
                        let from: &[f32] = if m > 0.0 {
                            &mixed[at(i)]
                        } else {
                            match nb {
                                Side::Cell(j) => {
                                    if on(j) { &mixed[at(j)] } else { &own[at(j)] }
                                }
                                Side::Wall => continue,
                                _ => &ambk,
                            }
                        };
                        let out_of_world = !matches!(nb, Side::Cell(_));
                        for q in 0..kn {
                            a[q] -= m * from[q];
                            if out_of_world {
                                net[q] -= (m * from[q]) as f64;
                            }
                        }
                    }
                    let gn = out[i][0] * c.phi[i];
                    for q in 0..kn {
                        row[x * kn + q] = if gn > 1e-12 { (a[q] / gn).max(0.0) } else { own[i * kn + q] };
                    }
                }
            }
            net
        })
        .collect();
    let after_k = &*after_k;
    // Totals kept: before, plus what came in over the edge, is after.
    let (before, after) = (0..c.h)
        .into_par_iter()
        .map(|y| {
            let (mut b, mut a) = (vec![0.0f64; kn], vec![0.0f64; kn]);
            for &(x0, x1) in spans_of(&ms, y) {
                for x in x0..x1 {
                    let i = y * c.w + x;
                    if !c.flows(i) {
                        continue;
                    }
                    let (g0, g1) = ((c.g[i] * c.phi[i]) as f64, (out[i][0] * c.phi[i]) as f64);
                    for q in 0..kn {
                        b[q] += own[i * kn + q] as f64 * g0;
                        a[q] += after_k[i * kn + q] as f64 * g1;
                    }
                }
            }
            (b, a)
        })
        .reduce(|| (vec![0.0f64; kn], vec![0.0f64; kn]), |(mut b1, mut a1), (b2, a2)| {
            for q in 0..kn {
                b1[q] += b2[q];
                a1[q] += a2[q];
            }
            (b1, a1)
        });
    let mut scale = vec![1.0f32; kn];
    for q in 0..kn {
        let want = before[q] + edge.iter().map(|e| e[q]).sum::<f64>();
        if after[q] > 1e-12 {
            scale[q] = (want.max(0.0) / after[q]) as f32;
        }
    }
    res.par_chunks_mut(c.w * kn).enumerate().for_each(|(y, row)| {
        for &(x0, x1) in spans_of(&ms, y) {
            for x in x0..x1 {
                let i = y * c.w + x;
                if !c.flows(i) {
                    // (Shut in: as it was.)
                    row[x * kn..x * kn + kn].copy_from_slice(&own[i * kn..i * kn + kn]);
                    continue;
                }
                let mut sum = 0.0;
                for q in 0..kn {
                    let v = (after_k[i * kn + q] * scale[q]).min(1.0);
                    row[x * kn + q] = v;
                    sum += v;
                }
                if sum + amb_rest > 1.0 && sum > 0.0 {
                    let k1 = ((1.0 - amb_rest).max(0.0) / sum).min(1.0);
                    for q in 0..kn {
                        row[x * kn + q] *= k1;
                    }
                }
            }
        }
    });
}

/// Rounds of working out the gases each air cell lets out (see `spread`).
const SPREAD_ROUNDS: usize = 2;
