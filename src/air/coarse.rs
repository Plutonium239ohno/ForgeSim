//! The air's own grid: cells 2×2 of the world's (10 mm), the flow worked
//! out on it, a quarter of the cells to work on.
//!
//! Each step the world's gas is gathered into it — each coarse cell the
//! gas, heat, oxygen and smoke of the open world cells it covers, the share
//! of it they fill (φ), and of each face between coarse cells the share
//! gas can cross (α: so a pipe or a port one world cell wide is a coarse
//! face half open, not shut) — and after the step what each coarse cell
//! gained or lost goes back to its world cells: the gas spread so they
//! share its pressure, their temperatures as they were but for the change
//! (and mixed as far as the flow crossed the cell). Velocities go back
//! interpolated from the coarse faces.
//!
//! A wall drawn corner to corner through a 2×2 (a diagonal line) leaves two
//! world cells that don't touch: one of them is left out of the coarse
//! cell (its gas held as it is), or the coarse cell would leak through the
//! wall.

use super::*;

/// No coarse cell (see `Coarse::map`).
pub(super) const NONE: u32 = u32::MAX;

/// The coarse grid and what was gathered into it.
#[derive(Default, Clone)]
pub struct Coarse {
    pub w: usize,
    pub h: usize,
    /// For each world cell, its coarse cell (NONE: not part of one: shut,
    /// sealed, held, or asleep).
    pub map: Vec<u32>,
    /// Per coarse cell: flags (F_OPEN, F_POWDER, F_FAN, F_TURBINE), open
    /// world cells, φ, gravity and fans' push (its cells/s²).
    pub cf: Vec<u8>,
    pub n: Vec<u8>,
    pub phi: Vec<f32>,
    pub grav: Vec<[f32; 2]>,
    pub fan: Vec<[f32; 2]>,
    /// Faces' open shares: x-faces (w + 1 a row), y-faces (h + 1 rows).
    pub ax: Vec<f32>,
    pub ay: Vec<f32>,
    /// Gas (per world cell's worth of room), pressure, temperature over
    /// the ambient, oxygen and smoke shares.
    pub g: Vec<f32>,
    pub p: Vec<f32>,
    pub tg: Vec<f32>,
    pub o2: Vec<f32>,
    pub soot: Vec<f32>,
    /// Handing back, per coarse cell: [the share mixed, Σ 1/T of its world
    /// cells once mixed, the temperature scale, oxygen and smoke shifts].
    pub back: Vec<[f32; 5]>,
}

impl Coarse {
    pub fn fit(&mut self, fw: usize, fh: usize) {
        let (w, h) = (fw.div_ceil(2), fh.div_ceil(2));
        self.w = w;
        self.h = h;
        let n = w * h;
        if self.map.len() != fw * fh {
            self.map = vec![NONE; fw * fh];
        }
        for v in [&mut self.phi, &mut self.g, &mut self.p, &mut self.tg, &mut self.o2, &mut self.soot] {
            v.resize(n, 0.0);
        }
        self.cf.resize(n, 0);
        self.n.resize(n, 0);
        self.grav.resize(n, [0.0; 2]);
        self.fan.resize(n, [0.0; 2]);
        self.back.resize(n, [0.0; 5]);
        self.ax.resize((w + 1) * h, 0.0);
        self.ay.resize(w * (h + 1), 0.0);
    }
}

/// The coarse spans for the world's (the same tiles, half the cells).
pub(super) fn coarse_spans(s: &Spans, cw: usize) -> Spans {
    s.iter().map(|r| r.iter().map(|&(x0, x1)| (x0 / 2, x1.div_ceil(2).min(cw))).collect()).collect()
}

/// A world cell's temperature for its gas (its matter's, for vapour).
#[inline]
pub(super) fn gas_t(w: &World, cf: u8, i: usize, amb: f32, heat_on: bool) -> f32 {
    (if cf & F_VAPOUR != 0 {
        w.t[i]
    } else if heat_on {
        w.gt[i]
    } else {
        amb
    })
    .max(1.0)
}

/// Gather the world's gas into the coarse grid (over the coarse spans
/// `live`). `fcf`: the world cells' flags.
#[allow(clippy::too_many_arguments)]
pub(super) fn gather(w: &World, fcf: &[u8], live: &Spans, c: &mut Coarse, amb: f32, heat_on: bool, wrap: bool, void: bool) {
    let (fw, fh) = (w.w, w.h);
    let (cw, ch) = (c.w, c.h);
    let flows = |i: usize| fcf[i] & (F_OPEN | F_SEALED) == F_OPEN;
    // The world cells each coarse cell takes (all its open ones, but one of
    // a pair split by a diagonal wall).
    {
        let map_ptr = SharedU32(c.map.as_mut_ptr());
        let Coarse { cf, n, phi, grav, fan, g, p, tg, o2, soot, .. } = c;
        let rows: Vec<_> = cf.par_chunks_mut(cw).zip(n.par_chunks_mut(cw)).zip(phi.par_chunks_mut(cw)).zip(grav.par_chunks_mut(cw)).zip(fan.par_chunks_mut(cw)).zip(g.par_chunks_mut(cw)).zip(p.par_chunks_mut(cw)).zip(tg.par_chunks_mut(cw)).zip(o2.par_chunks_mut(cw)).zip(soot.par_chunks_mut(cw)).collect();
        rows.into_par_iter().enumerate().for_each(|(cy, (((((((((cfr, nr), phr), grr), fnr), gr), pr), tr), or), sr))| {
            let map = map_ptr;
            for &(x0, x1) in cspans_of(live, cy) {
                for cx in x0..x1 {
                    let cells: Vec<usize> = [(0, 0), (1, 0), (0, 1), (1, 1)].iter().map(|&(dx, dy)| (2 * cx + dx, 2 * cy + dy)).filter(|&(x, y)| x < fw && y < fh).map(|(x, y)| y * fw + x).collect();
                    let open: Vec<usize> = cells.iter().copied().filter(|&i| flows(i)).collect();
                    let mut keep = open.clone();
                    if open.len() == 2 {
                        let (a, b) = (open[0], open[1]);
                        let diag = a % fw != b % fw && a / fw != b / fw;
                        if diag {
                            // Keep the one more open to the cells around.
                            let around = |i: usize| -> usize {
                                let (x, y) = ((i % fw) as i64, (i / fw) as i64);
                                [(1, 0), (-1, 0), (0, 1), (0, -1)].iter().filter(|&&(dx, dy)| {
                                    let (nx, ny) = (x + dx, y + dy);
                                    let (nx, ny) = if wrap { (nx.rem_euclid(fw as i64), ny.rem_euclid(fh as i64)) } else { (nx, ny) };
                                    nx >= 0 && ny >= 0 && nx < fw as i64 && ny < fh as i64 && flows(ny as usize * fw + nx as usize)
                                }).count()
                            };
                            keep = if around(b) > around(a) { vec![b] } else { vec![a] };
                        }
                    }
                    for &i in &cells {
                        // SAFETY: each world cell is in one coarse cell,
                        // written by its row's thread alone.
                        unsafe { *map.0.add(i) = NONE };
                    }
                    let ci = cy * cw + cx;
                    let (mut gs, mut hs, mut os, mut ss) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
                    let (mut powder, mut fanv, mut fans, mut turbine) = (0usize, [0.0f32; 2], false, false);
                    for &i in &keep {
                        unsafe { *map.0.add(i) = ci as u32 };
                        let f = fcf[i];
                        let gi = w.gd[i].max(0.0);
                        let t = gas_t(w, f, i, amb, heat_on);
                        gs += gi;
                        hs += gi * t / amb;
                        os += gi * w.o2[i];
                        ss += gi * w.soot[i];
                        if f & F_POWDER != 0 {
                            powder += 1;
                        }
                        if f & F_FAN != 0 {
                            fans = true;
                            let (dx, dy) = DIRS[(w.aux[i] & 3) as usize];
                            fanv[0] += dx as f32;
                            fanv[1] += dy as f32;
                        }
                        if f & F_TURBINE != 0 {
                            turbine = true;
                        }
                    }
                    let k = keep.len();
                    nr[cx] = k as u8;
                    if k == 0 {
                        cfr[cx] = 0;
                        phr[cx] = 0.0;
                        continue;
                    }
                    let kf = k as f32;
                    let mut fl = F_OPEN;
                    if 2 * powder >= k {
                        fl |= F_POWDER;
                    }
                    if fans {
                        fl |= F_FAN;
                    }
                    if turbine {
                        fl |= F_TURBINE;
                    }
                    cfr[cx] = fl;
                    phr[cx] = 0.25 * kf;
                    let (gx, gy) = w.gravity_at((2 * cx + 1).min(fw - 1), (2 * cy + 1).min(fh - 1));
                    grr[cx] = [0.5 * gx, 0.5 * gy];
                    fnr[cx] = [fanv[0] / kf, fanv[1] / kf];
                    let gm = (gs / kf).max(0.0);
                    gr[cx] = gm;
                    pr[cx] = hs / kf;
                    tr[cx] = if gs > 1e-9 { hs / gs } else { 1.0 };
                    or[cx] = if gs > 1e-9 { os / gs } else { w.settings.atmosphere.gas().o2 };
                    sr[cx] = if gs > 1e-9 { ss / gs } else { 0.0 };
                }
            }
        });
    }
    // The faces' open shares: of the (up to two) world-cell faces each
    // spans, those with a taken cell either side (or one, at an open edge).
    let map = &c.map;
    let side = |x: i64, y: i64| -> Option<u32> {
        let (x, y) = if wrap { (x.rem_euclid(fw as i64), y.rem_euclid(fh as i64)) } else { (x, y) };
        if x < 0 || y < 0 || x >= fw as i64 || y >= fh as i64 {
            return if void { Some(NONE - 1) } else { None };
        }
        let m = map[y as usize * fw + x as usize];
        if m == NONE { None } else { Some(m) }
    };
    c.ax.par_chunks_mut(cw + 1).enumerate().for_each(|(cy, ar)| {
        for (cx, a) in ar.iter_mut().enumerate() {
            let mut n = 0;
            for dy in 0..2 {
                let y = (2 * cy + dy) as i64;
                if y >= fh as i64 {
                    continue;
                }
                let x = (2 * cx) as i64;
                // (The right edge's faces: the last world column's right.)
                let xr = if cx == cw { fw as i64 } else { x };
                if let (Some(l), Some(r)) = (side(xr - 1, y), side(xr, y))
                    && l != r
                {
                    n += 1;
                }
            }
            *a = 0.5 * n as f32;
        }
    });
    c.ay.par_chunks_mut(cw).enumerate().for_each(|(cy, ar)| {
        for (cx, a) in ar.iter_mut().enumerate() {
            let mut n = 0;
            for dx in 0..2 {
                let x = (2 * cx + dx) as i64;
                if x >= fw as i64 {
                    continue;
                }
                let y = if cy == ch { fh as i64 } else { (2 * cy) as i64 };
                if let (Some(u), Some(d)) = (side(x, y - 1), side(x, y))
                    && u != d
                {
                    n += 1;
                }
            }
            *a = 0.5 * n as f32;
        }
    });
}

#[derive(Clone, Copy)]
struct SharedU32(*mut u32);
unsafe impl Send for SharedU32 {}
unsafe impl Sync for SharedU32 {}

/// Work out, per coarse cell, how its new gas (g, p, o2, soot: the coarse
/// grid's, after the step) goes back to its world cells (into `back`):
/// their temperatures mixed toward the cell's mean as far as the flow
/// crossed it, then scaled so the cell's heat is its new heat, their gas
/// shared so they all have its pressure.
#[allow(clippy::too_many_arguments)]
pub(super) fn plan_back(w: &World, fcf: &[u8], live: &Spans, c: &mut Coarse, ng: &[f32], np: &[f32], no: &[f32], ns: &[f32], fu: &[f32], fv: &[f32], amb: f32, heat_on: bool, dt: f32) {
    let (fw, fh, cw) = (w.w, w.h, c.w);
    let Coarse { map, n, g, p, o2, soot, back, .. } = c;
    let (map, n, g, p, o2, soot) = (&*map, &*n, &*g, &*p, &*o2, &*soot);
    back.par_chunks_mut(cw).enumerate().for_each(|(cy, br)| {
        for &(x0, x1) in cspans_of(live, cy) {
            for cx in x0..x1 {
                let ci = cy * cw + cx;
                if n[ci] == 0 {
                    continue;
                }
                // Across the cell this step (its cells: 1 to cross it).
                let u = 0.5 * (fu[xf(cw, cx, cy)].abs() + fu[xf(cw, cx + 1, cy)].abs());
                let v = 0.5 * (fv[yf(cw, cx, cy)].abs() + fv[yf(cw, cx, cy + 1)].abs());
                let mix = ((u + v) * dt).min(1.0);
                let t_mean = if g[ci] > 1e-9 { p[ci] / g[ci] * amb } else { amb };
                let (o_mean, s_mean) = (o2[ci], soot[ci]);
                let (mut inv, mut cnt) = (0.0f32, 0.0f32);
                for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                    let (x, y) = (2 * cx + dx, 2 * cy + dy);
                    if x >= fw || y >= fh {
                        continue;
                    }
                    let i = y * fw + x;
                    if map[i] != ci as u32 {
                        continue;
                    }
                    let t = gas_t(w, fcf[i], i, amb, heat_on);
                    let tm = t + mix * (t_mean - t);
                    inv += 1.0 / tm.max(1.0);
                    cnt += 1.0;
                }
                let kf = n[ci] as f32;
                let gn = (ng[ci] * kf).max(1e-6);
                let hn = (np[ci] * kf).max(0.0);
                // Temperatures scaled by `scale` (so Σ g·T/amb = hn with
                // g ∝ 1/T: each cell gets gn/(T·Σ 1/T)).
                let scale = if heat_on { hn * amb * inv / (gn * cnt.max(1.0)) } else { 1.0 };
                // The oxygen and smoke shifts (to keep their amounts).
                let (mut om, mut sm) = (0.0f32, 0.0f32);
                for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                    let (x, y) = (2 * cx + dx, 2 * cy + dy);
                    if x >= fw || y >= fh {
                        continue;
                    }
                    let i = y * fw + x;
                    if map[i] != ci as u32 {
                        continue;
                    }
                    let t = gas_t(w, fcf[i], i, amb, heat_on);
                    let tm = (t + mix * (t_mean - t)).max(1.0);
                    let gi = gn / (tm * inv);
                    om += gi * (w.o2[i] + mix * (o_mean - w.o2[i]));
                    sm += gi * (w.soot[i] + mix * (s_mean - w.soot[i]));
                }
                br[cx] = [mix, inv, scale, no[ci] - om / gn, ns[ci] - sm / gn];
            }
        }
    });
}
