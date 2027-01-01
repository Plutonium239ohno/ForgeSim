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
//! Between the gathering and the hand-back (while the GPU works) heat,
//! fire, chemistry and phases change the world's cells: what a coarse
//! cell's world cells gained or lost meanwhile is added to what the air
//! left it, a cell changed in kind keeps what it has, and no cell comes
//! out hotter or colder than what went into it.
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
    /// Per coarse cell, its world cells' gas, heat, oxygen and smoke as
    /// gathered, summed (to tell what they gained or lost before the
    /// hand-back: see `hand_back`).
    pub sum0: Vec<[f32; 4]>,
    /// Per world cell of vapour taken, its temperature as gathered.
    pub vt0: Vec<f32>,
    /// The air's other gases' shares (see `gases`), and their amounts as
    /// gathered (summed, as `sum0`); the gas's own temperature over the
    /// ambient (`tg` is what its buoyancy goes by: that over how heavy the
    /// gas is for the atmosphere's).
    /// (Packed: the shares of the gases there are, `sp_k`, in turn.)
    pub sp: Vec<f32>,
    pub sp0: Vec<f32>,
    /// World tiles whose air holds other gases than the atmosphere's, or
    /// is beside one that does (see `sp_tiles`): elsewhere they're the
    /// atmosphere's, and the work on them is skipped.
    pub spm: Vec<bool>,
    /// The gases there are anywhere (others than the atmosphere's, or
    /// more or less of its own): the only ones worked on.
    pub sp_k: Vec<usize>,
    /// Gases found nowhere but at the atmosphere's share as gathered:
    /// their columns to let go.
    pub drop: Vec<usize>,
    pub tm: Vec<f32>,
}

impl Coarse {
    /// Gases there are now `ks` (some put in since they were gathered:
    /// those were the atmosphere's share everywhere then): the packed
    /// shares and amounts laid out for them.
    pub fn respecies(&mut self, ks: &[usize], amb: &crate::gases::Mix) {
        if ks == &self.sp_k[..] {
            return;
        }
        let (k0, k1) = (self.sp_k.len(), ks.len());
        let n = self.w * self.h;
        let from: Vec<Option<usize>> = ks.iter().map(|k| self.sp_k.iter().position(|q| q == k)).collect();
        let (mut sp, mut sp0) = (vec![0.0f32; n * k1], vec![0.0f32; n * k1]);
        sp.par_chunks_mut(k1.max(1)).zip(sp0.par_chunks_mut(k1.max(1))).enumerate().for_each(|(ci, (a, b))| {
            if k1 == 0 {
                return;
            }
            let gs = self.sum0[ci][0];
            for (q, f) in from.iter().enumerate() {
                match f {
                    Some(q0) => {
                        a[q] = self.sp[ci * k0 + q0];
                        b[q] = self.sp0[ci * k0 + q0];
                    }
                    None => {
                        a[q] = amb[ks[q]];
                        b[q] = amb[ks[q]] * gs;
                    }
                }
            }
        });
        self.sp = sp;
        self.sp0 = sp0;
        self.sp_k = ks.to_vec();
    }

    pub fn fit(&mut self, fw: usize, fh: usize) {
        let (w, h) = (fw.div_ceil(2), fh.div_ceil(2));
        self.w = w;
        self.h = h;
        let n = w * h;
        if self.map.len() != fw * fh {
            self.map = vec![NONE; fw * fh];
            self.vt0 = vec![0.0; fw * fh];
        }
        for v in [&mut self.phi, &mut self.g, &mut self.p, &mut self.tg, &mut self.o2, &mut self.soot] {
            v.resize(n, 0.0);
        }
        self.cf.resize(n, 0);
        self.n.resize(n, 0);
        self.grav.resize(n, [0.0; 2]);
        self.fan.resize(n, [0.0; 2]);
        self.sum0.resize(n, [0.0; 4]);
        self.tm.resize(n, 1.0);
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
/// Also each coarse cell's change of velocity since the air last left it
/// (the mean of its world cells' changes, `w.u − cu`, in coarse cells/s:
/// a blast, a body stamped) into `dv`, for `sync`.
#[allow(clippy::too_many_arguments)]
pub(super) fn gather(w: &World, fcf: &[u8], live: &Spans, c: &mut Coarse, cu: &[f32], cv: &[f32], dv: &mut [[f32; 4]], amb: f32, heat_on: bool, wrap: bool, void: bool) {
    let (fw, fh) = (w.w, w.h);
    let (cw, ch) = (c.w, c.h);
    let flows = |i: usize| fcf[i] & (F_OPEN | F_SEALED) == F_OPEN;
    // The world cells each coarse cell takes (all its open ones, but one of
    // a pair split by a diagonal wall).
    {
        let map_ptr = SharedU32(c.map.as_mut_ptr());
        let vt0_ptr = P(c.vt0.as_mut_ptr());
        let Coarse { cf, n, phi, grav, fan, g, p, tg, o2, soot, sum0, .. } = c;
        let rows: Vec<_> = cf.par_chunks_mut(cw).zip(n.par_chunks_mut(cw)).zip(phi.par_chunks_mut(cw)).zip(grav.par_chunks_mut(cw)).zip(fan.par_chunks_mut(cw)).zip(g.par_chunks_mut(cw)).zip(p.par_chunks_mut(cw)).zip(tg.par_chunks_mut(cw)).zip(o2.par_chunks_mut(cw)).zip(soot.par_chunks_mut(cw)).zip(dv.par_chunks_mut(cw)).zip(sum0.par_chunks_mut(cw)).collect();
        rows.into_par_iter().enumerate().for_each(|(cy, (((((((((((cfr, nr), phr), grr), fnr), gr), pr), tr), or), sr), dvr), s0r))| {
            let map = map_ptr;
            let vt0 = vt0_ptr;
            for &(x0, x1) in cspans_of(live, cy) {
                for cx in x0..x1 {
                    // (Fixed arrays: this runs for every coarse cell.)
                    let (mut cells, mut nc) = ([0usize; 4], 0usize);
                    for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                        let (x, y) = (2 * cx + dx, 2 * cy + dy);
                        if x < fw && y < fh {
                            cells[nc] = y * fw + x;
                            nc += 1;
                        }
                    }
                    let cells = &cells[..nc];
                    let (mut keep, mut nk) = ([0usize; 4], 0usize);
                    for &i in cells {
                        if flows(i) {
                            keep[nk] = i;
                            nk += 1;
                        }
                    }
                    if nk == 2 {
                        let (a, b) = (keep[0], keep[1]);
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
                            keep[0] = if around(b) > around(a) { b } else { a };
                            nk = 1;
                        }
                    }
                    let keep = &keep[..nk];
                    for &i in cells {
                        // SAFETY: each world cell is in one coarse cell,
                        // written by its row's thread alone.
                        unsafe { *map.0.add(i) = NONE };
                    }
                    let ci = cy * cw + cx;
                    let (mut gs, mut hs, mut os, mut ss) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
                    let (mut powder, mut fanv, mut fans, mut turbine) = (0usize, [0.0f32; 2], false, false);
                    let (mut du, mut dvv) = (0.0f32, 0.0f32);
                    for &i in keep {
                        unsafe { *map.0.add(i) = ci as u32 };
                        du += w.u[i] - cu[i];
                        dvv += w.v[i] - cv[i];
                        let f = fcf[i];
                        let gi = w.gd[i].max(0.0);
                        let t = gas_t(w, f, i, amb, heat_on);
                        gs += gi;
                        hs += gi * t / amb;
                        if f & F_VAPOUR != 0 {
                            // SAFETY: as the map's.
                            unsafe { vt0.put(i, t) };
                        }
                        os += gi * w.o2[i];
                        ss += gi * w.soot[i];
                        if f & F_POWDER != 0 {
                            powder += 1;
                        }
                        if f & F_FAN != 0 {
                            fans = true;
                            let (dx, dy) = DIRS[((f >> FAN_SHIFT) & 3) as usize];
                            fanv[0] += dx as f32;
                            fanv[1] += dy as f32;
                        }
                        if f & F_TURBINE != 0 {
                            turbine = true;
                        }
                    }
                    let k = keep.len();
                    nr[cx] = k as u8;
                    s0r[cx] = [gs, hs, os, ss];
                    dvr[cx] = if k > 0 { [0.5 * du / k as f32, 0.5 * dvv / k as f32, 0.0, 0.0] } else { [0.0; 4] };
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
    // The air's other gases: each coarse cell's shares and amounts; and
    // how heavy its gas is, for its buoyancy.
    {
        use crate::gases::{Mix, NS};
        let (ao2, amix) = crate::gases::ambient(w);
        // (Only the gases there are: packed, kn a cell.)
        let ks = w.sp.present();
        let kn = ks.len();
        let cols: Vec<&[f32]> = ks.iter().map(|&k| w.sp.col(k).unwrap_or(&[])).collect();
        let amb_w = crate::gases::mean_weight(ao2, &amix);
        let n = c.w * c.h;
        // (Kept from last step, the same gases in the same order: outside
        // the tiles looked at they're the atmosphere's still, as anything
        // else was in those tiles. Else all set afresh to it. The amounts,
        // sp0, are only read where the gases are.)
        let full = c.sp_k != ks || c.sp.len() != n * kn || c.sp0.len() != n * kn;
        if full {
            c.sp.clear();
            c.sp0.clear();
            c.sp.resize(n * kn, 0.0);
            c.sp0.resize(n * kn, 0.0);
        }
        // The tiles the gases may be in: where they were last step and
        // the tiles about them (in a step they go no further), and where
        // the world is awake or has changed (gas made, dew fallen). Elsewhere
        // the air is the atmosphere's.
        let tile = crate::world::TILE;
        let (tw, th) = (fw.div_ceil(tile), fh.div_ceil(tile));
        let wrap_e = w.settings.edges == crate::world::Edges::Wrap;
        let cand: Vec<bool> = if c.spm.len() == tw * th && w.act.awake.len() == tw * th {
            let mut v = dilate(&c.spm, tw, th, wrap_e);
            for (k, ch) in w.act.changed_now().into_iter().enumerate() {
                v[k] |= ch || w.act.awake[k];
            }
            v
        } else {
            vec![true; tw * th]
        };
        let cand = &cand[..];
        let h_amb = crate::gases::heaviness(ao2, &amix, amb_w).max(0.05);
        let Coarse { map, sp, sp0, tm, tg, o2, sum0, .. } = c;
        let map = &*map;
        let o2 = &*o2;
        let sum0 = &*sum0;
        let st = kn.max(1);
        let there = sp
            .par_chunks_mut(cw * st)
            .zip(sp0.par_chunks_mut(cw * st))
            .zip(tm.par_chunks_mut(cw))
            .zip(tg.par_chunks_mut(cw))
            .enumerate()
            .map(|(cy, (((sr, s0r), tmr), tgr))| {
                let mut there = [false; NS];
                // (Cells left out: the atmosphere's.)
                if kn > 0 && full {
                    for cx in 0..cw {
                        for q in 0..kn {
                            sr[cx * kn + q] = amix[ks[q]];
                            s0r[cx * kn + q] = amix[ks[q]] * sum0[cy * cw + cx][0];
                        }
                    }
                }
                for &(x0, x1) in cspans_of(live, cy) {
                    for cx in x0..x1 {
                        let ci = cy * cw + cx;
                        if kn == 0 || !cand[(2 * cy / tile) * tw + 2 * cx / tile] {
                            tmr[cx] = tgr[cx];
                            tgr[cx] /= if (o2[ci] - ao2).abs() > 1e-6 { crate::gases::heaviness(o2[ci], &amix, amb_w).max(0.05) } else { h_amb };
                            continue;
                        }
                        let mut gs = 0.0f32;
                        let mut xs = [0.0f32; NS];
                        for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                            let (x, y) = (2 * cx + dx, 2 * cy + dy);
                            if x >= fw || y >= fh {
                                continue;
                            }
                            let i = y * fw + x;
                            if map[i] != ci as u32 {
                                continue;
                            }
                            let gi = w.gd[i].max(0.0);
                            gs += gi;
                            for q in 0..kn {
                                xs[q] += gi * cols[q][i];
                            }
                        }
                        let mut full: Mix = amix;
                        for q in 0..kn {
                            s0r[cx * kn + q] = xs[q];
                            let f = if gs > 1e-9 { xs[q] / gs } else { amix[ks[q]] };
                            sr[cx * kn + q] = f;
                            full[ks[q]] = f;
                            there[q] |= (f - amix[ks[q]]).abs() > 1e-7;
                        }
                        tmr[cx] = tgr[cx];
                        tgr[cx] /= crate::gases::heaviness(o2[ci], &full, amb_w).max(0.05);
                    }
                }
                there
            })
            .reduce(|| [false; NS], |mut a, b| {
                for k in 0..NS {
                    a[k] |= b[k];
                }
                a
            });
        // Gases no longer anywhere (but at the atmosphere's share): their
        // columns let go (see `drop`), the rest kept.
        // (Looked for over the tiles it might be in: before letting one go,
        // all of it looked at, so none is ever lost.)
        let mut there = there;
        for q in 0..kn {
            if !there[q] {
                let a = amix[ks[q]];
                there[q] = cols[q].par_iter().any(|&v| (v - a).abs() > 1e-7);
            }
        }
        let keep: Vec<usize> = (0..kn).filter(|&q| there[q]).collect();
        c.drop = (0..kn).filter(|&q| !there[q]).map(|q| ks[q]).collect();
        c.sp_k = ks.clone();
        if keep.len() != kn {
            let kept: Vec<usize> = keep.iter().map(|&q| ks[q]).collect();
            c.respecies(&kept, &amix);
        }
        // And where they are.
        let kn = c.sp_k.len();
        let mut has = vec![false; tw * th];
        if kn > 0 {
            let rows: Vec<Vec<usize>> = (0..c.h)
                .into_par_iter()
                .map(|cy| {
                    let mut v = Vec::new();
                    for cx in 0..cw {
                        if !cand[(2 * cy / tile) * tw + 2 * cx / tile] {
                            continue;
                        }
                        let ci = cy * cw + cx;
                        if (0..kn).any(|q| (c.sp[ci * kn + q] - amix[c.sp_k[q]]).abs() > 1e-7) {
                            let t = (2 * cy / tile) * tw + 2 * cx / tile;
                            if v.last() != Some(&t) {
                                v.push(t);
                            }
                        }
                    }
                    v
                })
                .collect();
            for r in rows {
                for t in r {
                    has[t] = true;
                }
            }
        }
        // (Dew waiting to evaporate: a gas to be.)
        let dew: Vec<usize> = (0..tw * th)
            .into_par_iter()
            .filter(|&t| {
                if !cand[t] {
                    return false;
                }
                let (tx, ty) = (t % tw, t / tw);
                (ty * tile..((ty + 1) * tile).min(fh)).any(|y| (tx * tile..((tx + 1) * tile).min(fw)).any(|x| {
                    let i = y * fw + x;
                    w.mat[i] == crate::mat::EMPTY && w.aux[i] != 0 && w.fuel[i] > 0.0
                }))
            })
            .collect();
        for t in dew {
            has[t] = true;
        }
        c.spm = dilate(&has, tw, th, w.settings.edges == crate::world::Edges::Wrap);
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

/// The world's per-cell arrays the hand-back writes (taken out of the
/// world while it does: rows written by one thread each).
pub(super) struct Out {
    pub gd: Vec<f32>,
    pub gt: Vec<f32>,
    pub t: Vec<f32>,
    pub pr: Vec<f32>,
    pub soot: Vec<f32>,
    pub u: Vec<f32>,
    pub v: Vec<f32>,
    pub power: Vec<f32>,
    /// Oxygen shares as left (for diffusion after), and the velocities
    /// again (for `sync` next step).
    pub o2: Vec<f32>,
    pub cu: Vec<f32>,
    pub cv: Vec<f32>,
    /// The air's other gases' shares (the world's, as they were, written
    /// over as handed back).
    pub sp: crate::gases::Shares,
}

#[derive(Clone, Copy)]
pub(super) struct PM(pub(super) *mut f32);
unsafe impl Send for PM {}
unsafe impl Sync for PM {}

#[derive(Clone, Copy)]
struct P(*mut f32);
unsafe impl Send for P {}
unsafe impl Sync for P {}
impl P {
    /// SAFETY: i in bounds, and written by this thread alone.
    #[inline]
    unsafe fn put(self, i: usize, v: f32) {
        unsafe { *self.0.add(i) = v }
    }
    #[inline]
    unsafe fn get(self, i: usize) -> f32 {
        unsafe { *self.0.add(i) }
    }
}

/// Settings for the hand-back.
pub(super) struct Back {
    pub amb: f32,
    pub heat_on: bool,
    pub dt: f32,
    /// Fastest the gas may go (world cells/s).
    pub vmax: f32,
    /// Smoke's thinning this step; a cell's gas's kinetic energy per
    /// (cell/s)², and heat capacity per cell's worth.
    pub decay: f32,
    pub ke: f32,
    pub cg_unit: f32,
}

/// Each air cell's new gas (`out`: gas, heat, oxygen and smoke shares,
/// per world cell's room) handed back to its world cells: their
/// temperatures mixed toward the cell's mean as far as the flow crossed it
/// this step, then scaled so its heat is its new heat; their gas shared so
/// they all have its pressure; oxygen and smoke shifted to keep their
/// amounts. Vapour's new gas mixes into its matter by heat capacity. Each
/// world cell's velocity from its air cell's faces, as far across it as
/// it sits. (Over the air grid's spans `live`; world cells closed are
/// still, those not in an air cell left as they are.)
#[allow(clippy::too_many_arguments)]
pub(super) fn hand_back(w: &World, fcf: &[u8], live: &Spans, c: &Coarse, out: &[[f32; 4]], sp_tot: &[f32], fu: &[f32], fv: &[f32], o: &mut Out, k: &Back) {
    use crate::gases::NS;
    // (The gases there are, packed: kn of them, their columns.)
    let nk = c.sp_k.len();
    let pcols: Vec<PM> = c.sp_k.iter().map(|&z| PM(o.sp.col_mut(z).as_mut_ptr())).collect();
    let amb_rest: f32 = (0..NS).filter(|z| !c.sp_k.contains(z)).map(|z| o.sp.amb()[z]).sum();
    let pcols = &pcols[..];
    let (fw, fh, cw) = (w.w, w.h, c.w);
    let ps = [P(o.gd.as_mut_ptr()), P(o.gt.as_mut_ptr()), P(o.t.as_mut_ptr()), P(o.pr.as_mut_ptr()), P(o.soot.as_mut_ptr()), P(o.u.as_mut_ptr()), P(o.v.as_mut_ptr()), P(o.power.as_mut_ptr()), P(o.o2.as_mut_ptr()), P(o.cu.as_mut_ptr()), P(o.cv.as_mut_ptr())];
    let amb = k.amb;
    let o2_amb = w.settings.atmosphere.gas().o2;
    let lite = crate::mat::lite();
    (0..c.h).into_par_iter().for_each(|cy| {
        let [gd, gt, tt, pr, soot, uu, vv, pw, o2, cu, cv] = ps;
        for &(x0, x1) in cspans_of(live, cy) {
            for cx in x0..x1 {
                let ci = cy * cw + cx;
                // Its world cells: index, and whether taken into it.
                let mut cells = [(usize::MAX, false); 4];
                for (q, cell) in cells.iter_mut().enumerate() {
                    let (x, y) = (2 * cx + (q & 1), 2 * cy + (q >> 1));
                    if x < fw && y < fh {
                        let i = y * fw + x;
                        // (Taken, and as it was: one shut since the
                        // gathering, or turned to vapour or flame or back
                        // — a fire's work, vapour condensed — keeps all it
                        // has, as any cell changed between steps; the rest
                        // share the air cell's gas without what it brought.
                        // In a vapour or a flame, gas and matter are at one
                        // temperature: handed back as plain gas, a cell lit
                        // meanwhile had its flame's heat twice.)
                        let l = lite[w.mat[i] as usize];
                        let same = l.open && (l.kind == Kind::Gas) == (fcf[i] & F_VAPOUR != 0);
                        *cell = (i, c.map[i] == ci as u32 && same);
                    }
                }
                let kn = c.n[ci] as usize;
                let sp_live = !c.sp_k.is_empty() && sp_on(&c.spm, fw, cx, cy);
                // The plan: mixed temperatures, the scale, the shifts.
                let mut tm = [0.0f32; 4];
                let (mut mix, mut inv, mut scale, mut gn) = (0.0f32, 0.0f32, 1.0f32, 0.0f32);
                let (mut o_shift, mut s_shift) = (0.0f32, 0.0f32);
                // (The air's other gases: each world cell's share scaled
                // so the coarse cell keeps its amount — none pushed below
                // nothing, as a shift could — or, if it had none, the
                // shift.)
                let mut x_scale = [1.0f32; NS];
                let mut x_shift = [0.0f32; NS];
                if kn > 0 {
                    // SAFETY (all reads here): cells of this air cell,
                    // which this thread alone touches.
                    let t_now = |i: usize| unsafe { if fcf[i] & F_VAPOUR != 0 { tt.get(i) } else if k.heat_on { gt.get(i) } else { amb } }.max(1.0);
                    // What its world cells gained or lost since they were
                    // gathered (heat, burning, chemistry run meanwhile),
                    // counted as the gathering did, kept on top of what
                    // the air left: nothing made or lost by the overlap.
                    // (Vapour's gas at its temperature as gathered: what
                    // its matter gained or lost meanwhile stays there.)
                    let (mut gs, mut hs, mut os, mut ss) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
                    let mut xs = [0.0f32; NS];
                    let (mut p_lo, mut p_hi) = (f32::MAX, 0.0f32);
                    for &(i, mine) in &cells {
                        if !mine {
                            continue;
                        }
                        let f = fcf[i];
                        let gi = unsafe { gd.get(i) }.max(0.0);
                        gs += gi;
                        let t = if f & F_VAPOUR != 0 { c.vt0[i] } else if k.heat_on { unsafe { gt.get(i) } } else { amb }.max(1.0);
                        hs += gi * t / amb;
                        os += gi * w.o2[i];
                        ss += gi * unsafe { soot.get(i) };
                        if sp_live {
                            for q in 0..nk {
                                xs[q] += gi * unsafe { *pcols[q].0.add(i) };
                            }
                        }
                        let p = gi * t_now(i);
                        p_lo = p_lo.min(p);
                        p_hi = p_hi.max(p);
                    }
                    let s0 = c.sum0[ci];
                    let changed = gs != s0[0] || hs != s0[1];
                    let u = 0.5 * (fu[xf(cw, cx, cy)].abs() + fu[xf(cw, cx + 1, cy)].abs());
                    let v = 0.5 * (fv[yf(cw, cx, cy)].abs() + fv[yf(cw, cx, cy + 1)].abs());
                    mix = ((u + v) * k.dt).min(1.0);
                    if changed && p_hi > 0.0 {
                        // Its cells pushed apart meanwhile (a flame heating
                        // some of them where they stand) mix as far: the
                        // air's flow, worked out before, knew nothing of it.
                        // (Spread to one pressure as they are, the cells a
                        // flame left at 2000 K came to 4000.)
                        mix = mix.max(1.0 - p_lo / p_hi);
                    }
                    let t_mean = c.tm[ci] * amb;
                    let mut cnt = 0.0f32;
                    for q in 0..4 {
                        let (i, mine) = cells[q];
                        if !mine {
                            continue;
                        }
                        let t0 = t_now(i);
                        tm[q] = (t0 + mix * (t_mean - t0)).max(1.0);
                        inv += 1.0 / tm[q];
                        cnt += 1.0;
                    }
                    let ga = (out[ci][0] * kn as f32).max(1e-6);
                    gn = (ga + (gs - s0[0])).max(1e-6);
                    let mut hn = (out[ci][1] * kn as f32 + (hs - s0[1])).max(0.0);
                    if changed {
                        // A mix is no hotter than the hottest of what went
                        // into it, nor colder than the coldest: here the
                        // air's gas as it left it, and the cells' as they
                        // are. (Changes added up can say otherwise: the
                        // air let out gas it found cool, a flame passing
                        // meanwhile left it all hot; what stays would have
                        // the flame's heat for twice the gas.)
                        let ta = out[ci][1] / out[ci][0].max(1e-9) * amb;
                        let (mut lo, mut hi) = (ta, ta);
                        for &(i, mine) in &cells {
                            if mine {
                                let t = t_now(i);
                                lo = lo.min(t);
                                hi = hi.max(t);
                            }
                        }
                        // (Each of its cells, not just their mean: spread,
                        // the cell at tm is the mean × tm / the harmonic
                        // mean of them.)
                        let (mut tlo, mut thi) = (f32::MAX, 0.0f32);
                        for q in 0..4 {
                            if cells[q].1 {
                                tlo = tlo.min(tm[q]);
                                thi = thi.max(tm[q]);
                            }
                        }
                        let harm = cnt / inv.max(1e-12);
                        let (mut a, mut b) = (lo, hi);
                        if thi > 0.0 && lo * harm / tlo <= hi * harm / thi {
                            a = lo * harm / tlo;
                            b = hi * harm / thi;
                        }
                        hn = hn.clamp(gn * a / amb, gn * b / amb);
                    }
                    let (o_tot, s_tot) = ((out[ci][2] * ga + (os - s0[2])).max(0.0), (out[ci][3] * ga + (ss - s0[3])).max(0.0));
                    if k.heat_on {
                        scale = hn * amb * inv / (gn * cnt.max(1.0));
                    }
                    let (mut om, mut sm) = (0.0f32, 0.0f32);
                    let mut xm = [0.0f32; NS];
                    for q in 0..4 {
                        let (i, mine) = cells[q];
                        if !mine {
                            continue;
                        }
                        let gi = gn / (tm[q] * inv);
                        let (o0, s0) = unsafe { (w.o2[i], soot.get(i)) };
                        om += gi * (o0 + mix * (c.o2[ci] - o0));
                        sm += gi * (s0 + mix * (c.soot[ci] - s0));
                        if sp_live {
                            for z in 0..nk {
                                let xi = unsafe { *pcols[z].0.add(i) };
                                xm[z] += gi * (xi + mix * (c.sp[ci * nk + z] - xi));
                            }
                        }
                    }
                    o_shift = (o_tot - om) / gn;
                    s_shift = (s_tot - sm) / gn;
                    let _ = xs;
                    for z in 0..nk {
                        if !sp_live {
                            break;
                        }
                        let tot = sp_tot[ci * nk + z];
                        if xm[z] > 1e-9 {
                            x_scale[z] = tot / xm[z];
                        } else {
                            x_shift[z] = tot / gn;
                        }
                    }
                }
                // (A solve gone wrong, a NaN or an infinity in what it left
                // here, leaves the cells as they are rather than spreading
                // it: a save once held air cells of NaN, spreading a cell a
                // step.)
                let sane = gn.is_finite()
                    && inv.is_finite()
                    && scale.is_finite()
                    && o_shift.is_finite()
                    && s_shift.is_finite()
                    && tm.iter().all(|v| v.is_finite())
                    && x_scale.iter().chain(x_shift.iter()).all(|v| v.is_finite());
                for q in 0..4 {
                    let (i, mine) = cells[q];
                    if i == usize::MAX {
                        continue;
                    }
                    let cfi = fcf[i];
                    unsafe {
                        if cfi & F_OPEN == 0 {
                            uu.put(i, 0.0);
                            vv.put(i, 0.0);
                        }
                        o2.put(i, w.o2[i]);
                        if mine && sane {
                            let g = gn / (tm[q] * inv);
                            let mut t = (scale * tm[q]).clamp(1.0, T_MAX);
                            if cfi & F_VAPOUR != 0 {
                                let cap = w.cap(i);
                                let t0 = tt.get(i);
                                t = ((cap * t0 + k.cg_unit * g * t) / (cap + k.cg_unit * g).max(1e-9)).clamp(1.0, T_MAX);
                                tt.put(i, t);
                                gt.put(i, t);
                            } else {
                                if !k.heat_on {
                                    t = amb;
                                }
                                gt.put(i, t);
                                if w.mat[i] == crate::mat::EMPTY {
                                    tt.put(i, t);
                                }
                            }
                            gd.put(i, g);
                            pr.put(i, (g * t / amb).clamp(P_MIN, P_MAX));
                            let (o0, s0) = (w.o2[i], soot.get(i));
                            o2.put(i, (o0 + mix * (c.o2[ci] - o0) + o_shift).clamp(0.0, 1.0));
                            soot.put(i, (s0 + mix * (c.soot[ci] - s0) + s_shift).clamp(0.0, 1.0) * k.decay);
                            if sp_live {
                                let mut xi = [0.0f32; NS];
                                let mut sum = 0.0;
                                for z in 0..nk {
                                    let x0 = *pcols[z].0.add(i);
                                    xi[z] = ((x0 + mix * (c.sp[ci * nk + z] - x0)) * x_scale[z] + x_shift[z]).clamp(0.0, 1.0);
                                    sum += xi[z];
                                }
                                // (No more than all of it, with the gases
                                // that aren't anywhere but as ever.)
                                let k1 = if sum + amb_rest > 1.0 && sum > 0.0 { ((1.0 - amb_rest).max(0.0) / sum).min(1.0) } else { 1.0 };
                                for z in 0..nk {
                                    *pcols[z].0.add(i) = xi[z] * k1;
                                }
                            }
                            let fx = if q & 1 == 0 { 0.25 } else { 0.75 };
                            let fy = if q >> 1 == 0 { 0.25 } else { 0.75 };
                            let uc = (2.0 * (fu[xf(cw, cx, cy)] * (1.0 - fx) + fu[xf(cw, cx + 1, cy)] * fx)).clamp(-k.vmax, k.vmax);
                            let vc = (2.0 * (fv[yf(cw, cx, cy)] * (1.0 - fy) + fv[yf(cw, cx, cy + 1)] * fy)).clamp(-k.vmax, k.vmax);
                            uu.put(i, uc);
                            vv.put(i, vc);
                            if cfi & F_TURBINE != 0 {
                                // What the turbine took out of the flow.
                                let kk = 1.0 - TURBINE_DRAG;
                                let got = k.ke * (uc * uc + vc * vc) / (kk * kk) * (1.0 - kk * kk) / k.dt;
                                pw.put(i, pw.get(i) * 0.9 + got * 0.1);
                            }
                        } else if mine && !(gd.get(i).is_finite() && gt.get(i).is_finite() && w.o2[i].is_finite() && soot.get(i).is_finite()) {
                            // (A cell already gone to NaN: the room's air
                            // again, or it fed the next step's NaN.)
                            gd.put(i, 1.0);
                            gt.put(i, amb);
                            if w.mat[i] == crate::mat::EMPTY {
                                tt.put(i, amb);
                            }
                            pr.put(i, 1.0);
                            o2.put(i, o2_amb);
                            soot.put(i, 0.0);
                        }
                        cu.put(i, uu.get(i));
                        cv.put(i, vv.get(i));
                    }
                }
            }
        }
    });
}


/// Rounds of passing on what an air cell owes (see `species_totals`).
const DEBT_ROUNDS: usize = 4;

/// Each air cell's amount of each of the air's other gases to hand back:
/// what the air left it (`spn`, shares of its gas `out`) and what its world
/// cells gained or lost meanwhile (burning, condensing, reactions: their
/// gases now, `sp`, against those gathered). Where they lost more than the
/// air left (it had carried some of what was used up on to the next air
/// cell: a flame front burning through a mixture as it blows along), the
/// rest is taken from the air cells its gas went to, by how much went:
/// nothing burnt twice. (Over the air grid's spans `live`.)
#[allow(clippy::too_many_arguments)]
pub(super) fn species_totals(w: &World, fcf: &[u8], live: &Spans, c: &Coarse, out: &[[f32; 4]], spn: &[f32], mf: &[[f32; 4]], sp: &crate::gases::Shares, gd: &[f32], tot: &mut Vec<f32>) {
    // (Packed: the gases there are, nk of them. `tot` kept from step to
    // step: only the cells of the spans are written, and only they read.)
    let nk = c.sp_k.len();
    let (fw, fh, cw) = (w.w, w.h, c.w);
    let lite = crate::mat::lite();
    tot.resize(c.w * c.h * nk, 0.0);
    if nk == 0 {
        return;
    }
    let cols: Vec<&[f32]> = c.sp_k.iter().map(|&k| sp.col(k).unwrap_or(&[])).collect();
    let mine = |ci: usize, i: usize| {
        let l = lite[w.mat[i] as usize];
        c.map[i] == ci as u32 && l.open && (l.kind == Kind::Gas) == (fcf[i] & F_VAPOUR != 0)
    };
    // Each cell's, and (in the same pass) the totals all told as they
    // should be: the world cells' gases now, plus what the air brought in
    // over the world's edge (what it carried less what it gathered); and
    // as they are, before any debts are paid.
    let rows: Vec<(Vec<(usize, usize, f32)>, Vec<f64>, Vec<f64>)> = tot
        .par_chunks_mut(cw * nk)
        .enumerate()
        .map(|(cy, row)| {
            let mut debts = Vec::new();
            let (mut want, mut have) = (vec![0.0f64; nk], vec![0.0f64; nk]);
            for &(x0, x1) in cspans_of(live, cy) {
                for cx in x0..x1 {
                    let ci = cy * cw + cx;
                    let kn = c.n[ci] as usize;
                    if kn == 0 {
                        row[cx * nk..cx * nk + nk].fill(0.0);
                        continue;
                    }
                    let mut xs = [0.0f32; crate::gases::NS];
                    for q in 0..4 {
                        let (x, y) = (2 * cx + (q & 1), 2 * cy + (q >> 1));
                        if x >= fw || y >= fh {
                            continue;
                        }
                        let i = y * fw + x;
                        if !mine(ci, i) {
                            continue;
                        }
                        let gi = gd[i].max(0.0);
                        for z in 0..nk {
                            xs[z] += gi * cols[z][i];
                        }
                    }
                    let ga = (out[ci][0] * kn as f32).max(1e-6);
                    for z in 0..nk {
                        let t = spn[ci * nk + z] * ga + (xs[z] - c.sp0[ci * nk + z]);
                        want[z] += t as f64;
                        if t < 0.0 {
                            debts.push((ci, z, -t));
                            row[cx * nk + z] = 0.0;
                        } else {
                            row[cx * nk + z] = t;
                            have[z] += t as f64;
                        }
                    }
                }
            }
            (debts, want, have)
        })
        .collect();
    let (mut want, mut have) = (vec![0.0f64; nk], vec![0.0f64; nk]);
    let mut debts = Vec::new();
    for (d, wr, hr) in rows {
        debts.extend(d);
        for z in 0..nk {
            want[z] += wr[z];
            have[z] += hr[z];
        }
    }
    // The debts, from the air cells the gas went to (left, right, up,
    // down), and what they can't pay on along their own (a few rounds).
    // (Rare: a flame front burning through a mixture as it blows along.)
    let in_spans = |j: usize| {
        let (jx, jy) = (j % cw, j / cw);
        cspans_of(live, jy).iter().any(|&(a, b)| a <= jx && jx < b)
    };
    for _round in 0..DEBT_ROUNDS {
        if debts.is_empty() {
            break;
        }
        let mut left = Vec::new();
        for (ci, z, d) in debts {
            let (cx, cy) = (ci % cw, ci / cw);
            let nbs = [(cx.wrapping_sub(1), cy), (cx + 1, cy), (cx, cy.wrapping_sub(1)), (cx, cy + 1)];
            let outs: f32 = (0..4).map(|e| mf[ci][e].max(0.0)).sum();
            if outs <= 0.0 {
                continue;
            }
            for (e, &(nx, ny)) in nbs.iter().enumerate() {
                let m = mf[ci][e];
                if m <= 0.0 || nx >= cw || ny >= c.h {
                    continue;
                }
                let j = ny * cw + nx;
                // (Outside the spans there's nothing to pay with.)
                if !in_spans(j) {
                    continue;
                }
                let owe = d * m / outs;
                let paid = owe.min(tot[j * nk + z]);
                tot[j * nk + z] -= paid;
                have[z] -= paid as f64;
                if owe - paid > 1e-9 {
                    left.push((j, z, owe - paid));
                }
            }
        }
        debts = left;
    }
    let mut k = vec![1.0f32; nk];
    for z in 0..nk {
        if have[z] > 1e-9 {
            k[z] = (want[z].max(0.0) / have[z]) as f32;
        }
    }
    if k.iter().any(|&v| v != 1.0) {
        // (Over the spans: nothing elsewhere.)
        tot.par_chunks_mut(cw * nk).enumerate().for_each(|(cy, row)| {
            for &(x0, x1) in cspans_of(live, cy) {
                for t in row[x0 * nk..x1 * nk].chunks_mut(nk) {
                    for z in 0..nk {
                        t[z] *= k[z];
                    }
                }
            }
        });
    }
}


/// The parts of the spans `live` (a list of stretches per row of tiles,
/// in cells `unit` to a tile side: the world's TILE, or the air grid's CT)
/// over the tiles of `spm` (the world's tiles, `fw` wide): where the air's
/// other gases are, all their work is done.
pub(super) fn mask_spans(live: &Spans, spm: &[bool], fw: usize, unit: usize) -> Spans {
    let tw = fw.div_ceil(crate::world::TILE);
    live.iter()
        .enumerate()
        .map(|(ty, row)| {
            let mut v: Vec<(usize, usize)> = Vec::new();
            for &(x0, x1) in row {
                let mut tx = x0 / unit;
                while tx * unit < x1 {
                    if spm.get(ty * tw + tx).copied().unwrap_or(true) {
                        let (a, b) = (x0.max(tx * unit), x1.min((tx + 1) * unit));
                        match v.last_mut() {
                            Some(r) if r.1 == a => r.1 = b,
                            _ => v.push((a, b)),
                        }
                    }
                    tx += 1;
                }
            }
            v
        })
        .collect()
}

/// Is the air cell (cx, cy) in a tile whose gases are worked on (see
/// `Coarse::spm`)? (World width fw.)
#[inline]
pub(super) fn sp_on(spm: &[bool], fw: usize, cx: usize, cy: usize) -> bool {
    let tw = fw.div_ceil(crate::world::TILE);
    spm.get((2 * cy / crate::world::TILE) * tw + 2 * cx / crate::world::TILE).copied().unwrap_or(true)
}

/// The world's tiles whose air holds other gases than the atmosphere's
/// (or dew), and those about them (gas carried or spread a step goes no
/// further).
pub(super) fn sp_tiles(w: &World, ks: &[usize], awake_only: bool) -> Vec<bool> {
    use crate::world::TILE;
    let (fw, fh) = (w.w, w.h);
    let (tw, th) = (fw.div_ceil(TILE), fh.div_ceil(TILE));
    let amb = crate::world::ambient_mix(w.settings.atmosphere);
    let cols: Vec<(usize, &[f32])> = ks.iter().filter_map(|&k| w.sp.col(k).map(|c| (k, c))).collect();
    let has: Vec<bool> = (0..tw * th)
        .into_par_iter()
        .map(|t| {
            let (tx, ty) = (t % tw, t / tw);
            if awake_only && !w.awake_at(ty * TILE * fw + tx * TILE) {
                return false;
            }
            for y in ty * TILE..((ty + 1) * TILE).min(fh) {
                for x in tx * TILE..((tx + 1) * TILE).min(fw) {
                    let i = y * fw + x;
                    if cols.iter().any(|&(k, col)| (col[i] - amb[k]).abs() > 1e-7) || (w.mat[i] == crate::mat::EMPTY && w.aux[i] != 0 && w.fuel[i] > 0.0) {
                        return true;
                    }
                }
            }
            false
        })
        .collect();
    dilate(&has, tw, th, w.settings.edges == crate::world::Edges::Wrap)
}

/// Tiles flagged, and those about them.
fn dilate(has: &[bool], tw: usize, th: usize, wrap: bool) -> Vec<bool> {
    let mut out = has.to_vec();
    for ty in 0..th {
        for tx in 0..tw {
            if !has[ty * tw + tx] {
                continue;
            }
            for dy in -1i64..=1 {
                for dx in -1i64..=1 {
                    let (mut x, mut y) = (tx as i64 + dx, ty as i64 + dy);
                    if wrap {
                        x = x.rem_euclid(tw as i64);
                        y = y.rem_euclid(th as i64);
                    }
                    if x >= 0 && y >= 0 && (x as usize) < tw && (y as usize) < th {
                        out[y as usize * tw + x as usize] = true;
                    }
                }
            }
        }
    }
    out
}
