//! The air's pressure solve, for
//!
//!   d_i·x_i − Σ_j c_ij·x_j = b_i
//!
//! over the cells (c_ij = c_ji between open neighbours, d_i = m_i + Σ_j
//! c_ij + any pull of the outside). Cells with no equation (closed, asleep,
//! sealed) hold their value.
//!
//! With sound as fast as the gas needs it (so a fan or a draught barely
//! squeezes it), a step's pressure reaches across hundreds of cells: far
//! more than sweeps alone can carry it. So: conjugate gradients, each
//! step's direction from a multigrid V-cycle (cells merged 2×2 into each
//! coarser grid, its equations the sums of theirs), smoothed by red-black
//! Gauss-Seidel in bands of rows swept in parallel, each band doing all
//! its sweeps while it sits in the cache (memory bandwidth is what these
//! sweeps are bound by).
//!
//! Each row keeps its even cells first, then its odd ones: a red or black
//! half-sweep then runs straight along memory (and the compiler vectorises
//! it). Cell x of a row is at `sx(x, he)`, `he` the row's number of even
//! cells.

use rayon::prelude::*;

/// Where cell x of a row is kept.
#[inline]
pub fn sx(x: usize, he: usize) -> usize {
    if x & 1 == 0 { x >> 1 } else { he + (x >> 1) }
}

/// The equations and their solution.
#[derive(Default, Clone)]
pub struct Level {
    pub w: usize,
    pub h: usize,
    /// Even cells in a row.
    pub he: usize,
    /// Coupling to the cell to the right (+x) and below (+y).
    pub ce: Vec<f32>,
    pub cs: Vec<f32>,
    /// The reciprocal of the diagonal, and 1 where there is an equation
    /// (0: held).
    pub idg: Vec<f32>,
    pub m: Vec<f32>,
    /// The part of each diagonal that isn't coupling to a neighbour or the
    /// outside: what the coarse grids sum (couplings they halve).
    pub mass: Vec<f32>,
    /// Scratch: a V-cycle's residual on this grid.
    pub r: Vec<f32>,
    /// Right-hand side, and the solution.
    pub b: Vec<f32>,
    pub x: Vec<f32>,
}

impl Level {
    fn fit(&mut self, w: usize, h: usize) {
        self.w = w;
        self.h = h;
        self.he = w.div_ceil(2);
        let n = w * h;
        for v in [&mut self.ce, &mut self.cs, &mut self.idg, &mut self.m, &mut self.mass, &mut self.r, &mut self.b, &mut self.x] {
            if v.len() != n {
                v.clear();
                v.resize(n, 0.0);
            }
        }
    }
}

#[derive(Default, Clone)]
pub struct Mg {
    pub levels: Vec<Level>,
    /// Steps since the coarse grids' equations were last worked out.
    age: usize,
}

/// Over-relaxation of the plain sweeps, and of the V-cycle's smoothing.
const OMEGA: f32 = 1.7;
const SMOOTH_OMEGA: f32 = 1.0;
/// Smoothing sweeps before and after the coarse correction, sweeps on the
/// coarsest grid, and the size below which a grid is the coarsest.
const PRE: usize = 2;
const POST: usize = 2;
const COARSEST_SWEEPS: usize = 40;
const COARSEST: usize = 6;
/// Rows either side of a band it sweeps too (from where they stood when it
/// started, the rows past them held), keeping only its own: so bands meet
/// with no seam to speak of. And the fewest rows in a band.
const HALO: usize = 8;
const BAND_MIN: usize = 16;
/// Fewest cells worth handing to a thread of their own (small grids are
/// done in one: parcelling them out costs more than the work).
const TASK_CELLS: usize = 16384;

#[inline]
fn min_rows(w: usize) -> usize {
    (TASK_CELLS / w.max(1)).max(1)
}

impl Mg {
    /// Size the grid (the world).
    pub fn fit(&mut self, w: usize, h: usize) {
        self.levels.resize_with(1, Level::default);
        self.levels[0].fit(w, h);
        self.age = 0;
        let (mut cw, mut ch) = (w, h);
        while cw.max(ch) > COARSEST {
            cw = cw.div_ceil(2);
            ch = ch.div_ceil(2);
            let mut l = Level::default();
            l.fit(cw, ch);
            self.levels.push(l);
        }
    }

    /// `iters` plain sweeps (x holds the first guess, and the answer).
    /// `active[y / tile]` says whether row y has any equations.
    pub fn sweep(&mut self, active: &[bool], tile: usize, iters: usize) {
        if let Some(l) = self.levels.first_mut() {
            let mut x = std::mem::take(&mut l.x);
            sweep_banded(l, &l.b, &mut x, active, tile, iters, OMEGA);
            l.x = x;
        }
    }

    /// Two-grid solve, lean on synchronisation (each parallel pass waits
    /// for its slowest thread: on a busy machine, many short passes cost
    /// far more than their work): `nu1` sweeps of the finest grid (all in
    /// cache, band by band), then `rounds` times: its residual handed to
    /// the next grid down, solved there by `coarse` W-cycles, added back,
    /// and `nu2` sweeps more. The error each step leaves is the next
    /// step's to finish (it starts from this one's answer).
    pub fn solve(&mut self, active: &[bool], tile: usize, nu1: usize, nu2: usize, rounds: usize, coarse: usize) {
        // The grid the correction is solved on: a quarter of the finest's
        // width (cells merged 4×4), small enough to cycle on cheaply.
        const DROP: usize = 2;
        if self.levels.len() <= DROP {
            self.sweep(active, tile, nu1 + nu2);
            return;
        }
        // (The coarse equations only shape the correction: a few steps
        // old, they serve.)
        if self.age % 4 == 0 {
            self.coarsen();
        }
        self.age += 1;
        let (fine, rest) = self.levels.split_first_mut().unwrap();
        let mut x = std::mem::take(&mut fine.x);
        let b = std::mem::take(&mut fine.b);
        sweep_banded(fine, &b, &mut x, active, tile, nu1, OMEGA);
        for _ in 0..rounds {
            // The residual, handed down a grid as it's worked out.
            restrict_residual(fine, &b, &x, &mut rest[0], active, tile);
            // The rest on one thread: small grids, many short passes (on
            // many threads, each a wait for the slowest).
            let up = serial().install(|| {
                for k in 1..DROP {
                    let (lo, hi) = rest.split_at_mut(k);
                    let src = std::mem::take(&mut lo[k - 1].b);
                    restrict(&lo[k - 1], &src, &mut hi[0]);
                    lo[k - 1].b = src;
                }
                let (mid, low) = rest.split_at_mut(DROP - 1);
                let (next, below) = low.split_first_mut().unwrap();
                let (cb, mut cx) = (std::mem::take(&mut next.b), std::mem::take(&mut next.x));
                let rows = all_rows(next.h);
                cx.iter_mut().for_each(|v| *v = 0.0);
                let mut e = vec![0.0f32; cx.len()];
                let mut cr = vec![0.0f32; cx.len()];
                for k in 0..coarse {
                    if k == 0 {
                        cr.copy_from_slice(&cb);
                    } else {
                        residual(next, &cb, &cx, &mut cr, &rows, 1);
                    }
                    vcycle(next, below, &cr, &mut e, &rows, 1);
                    cx.iter_mut().zip(&e).for_each(|(a, b)| *a += b);
                }
                // Back up to the grid below the finest, piecewise.
                let mut up = cx.clone();
                next.b = cb;
                next.x = cx;
                for k in (1..DROP).rev() {
                    let l = &mid[k - 1];
                    let mut y = vec![0.0f32; l.w * l.h];
                    let c = if k == DROP - 1 { &*next } else { &mid[k] };
                    prolong(l, c, &up, &mut y);
                    up = y;
                }
                up
            });
            prolong(fine, &rest[0], &up, &mut x);
            sweep_banded(fine, &b, &mut x, active, tile, nu2, OMEGA);
        }
        self.levels[0].x = x;
        self.levels[0].b = b;
    }

    /// The coarser grids' equations, from the finest's. Each coarse cell
    /// stands for the (up to) four it covers, and has an equation if any of
    /// them does: their mass summed, their couplings (to each other coarse
    /// cell, and to held cells and the outside) halved: a coarse cell is
    /// twice as wide, its faces twice as long, so a coupling (which goes as
    /// face over distance) is the same, while two fine faces cross each
    /// coarse face.
    fn coarsen(&mut self) {
        for k in 1..self.levels.len() {
            let (lo, hi) = self.levels.split_at_mut(k);
            let f = &lo[k - 1];
            let c = &mut hi[0];
            let (fw, fh, fhe) = (f.w, f.h, f.he);
            let (cw, che) = (c.w, c.he);
            let Level { ce, cs, idg, m, mass, .. } = c;
            let rows: Vec<_> = ce.par_chunks_mut(cw).zip(cs.par_chunks_mut(cw)).zip(idg.par_chunks_mut(cw)).zip(m.par_chunks_mut(cw)).zip(mass.par_chunks_mut(cw)).collect();
            rows.into_par_iter().with_min_len(min_rows(cw)).enumerate().for_each(|(cy, ((((cer, csr), ir), mr), msr))| {
                // Per coarse cell: mass, and the halved held/outside couplings.
                let mut held = [0.0f32; 0].to_vec();
                held.resize(cw, 0.0);
                cer.fill(0.0);
                csr.fill(0.0);
                mr.fill(0.0);
                msr.fill(0.0);
                for fy in [2 * cy, 2 * cy + 1] {
                    if fy >= fh {
                        continue;
                    }
                    let row = fy * fw;
                    for fx in 0..fw {
                        let k = row + sx(fx, fhe);
                        if f.m[k] == 0.0 {
                            continue;
                        }
                        let cx = fx / 2;
                        let ck = sx(cx, che);
                        mr[ck] = 1.0;
                        msr[ck] += f.mass[k];
                        // The diagonal less the mass and the couplings to
                        // neighbours with equations: what holds it to held
                        // cells and the outside.
                        let mut rest = 1.0 / f.idg[k] - f.mass[k];
                        if fx + 1 < fw {
                            let j = row + sx(fx + 1, fhe);
                            if f.m[j] != 0.0 {
                                let e = f.ce[k];
                                rest -= e;
                                if (fx + 1) / 2 != cx {
                                    cer[ck] += 0.5 * e;
                                }
                            }
                        }
                        if fx > 0 {
                            let j = row + sx(fx - 1, fhe);
                            if f.m[j] != 0.0 {
                                rest -= f.ce[j];
                            }
                        }
                        if fy + 1 < fh {
                            let j = row + fw + sx(fx, fhe);
                            if f.m[j] != 0.0 {
                                let so = f.cs[k];
                                rest -= so;
                                if (fy + 1) / 2 != cy {
                                    csr[ck] += 0.5 * so;
                                }
                            }
                        }
                        if fy > 0 {
                            let j = row - fw + sx(fx, fhe);
                            if f.m[j] != 0.0 {
                                rest -= f.cs[j];
                            }
                        }
                        held[cx] += 0.5 * rest.max(0.0);
                    }
                }
                for cx in 0..cw {
                    let ck = sx(cx, che);
                    // (The diagonal's couplings to the coarse neighbours are
                    // added once all rows are done.)
                    ir[ck] = msr[ck] + held[cx];
                }
            });
            // Diagonals: mass, held, and every coupling to a coarse
            // neighbour with an equation.
            let (ch, cw2) = (c.h, c.w);
            let (ce, cs, m) = (&c.ce, &c.cs, &c.m);
            c.idg.par_chunks_mut(cw2).with_min_len(min_rows(cw2)).enumerate().for_each(|(cy, ir)| {
                let row = cy * cw2;
                for cx in 0..cw2 {
                    let ck = sx(cx, che);
                    let i = row + ck;
                    if m[i] == 0.0 {
                        ir[ck] = 0.0;
                        continue;
                    }
                    let mut d = ir[ck];
                    if cx + 1 < cw2 && m[row + sx(cx + 1, che)] != 0.0 {
                        d += ce[i];
                    }
                    if cx > 0 {
                        let j = row + sx(cx - 1, che);
                        if m[j] != 0.0 {
                            d += ce[j];
                        }
                    }
                    if cy + 1 < ch && m[i + cw2] != 0.0 {
                        d += cs[i];
                    }
                    if cy > 0 {
                        let j = i - cw2;
                        if m[j] != 0.0 {
                            d += cs[j];
                        }
                    }
                    ir[ck] = if d > 0.0 { 1.0 / d } else { 0.0 };
                }
            });
            let _ = cw;
        }
    }
}

/// Every row active (the coarse grids: small, swept whole).
fn all_rows(h: usize) -> Vec<bool> {
    vec![true; h]
}

/// A V-cycle for A·x = b on `fine` (x from zero), the coarser grids below.
fn vcycle(fine: &mut Level, coarse: &mut [Level], b: &[f32], x: &mut [f32], active: &[bool], tile: usize) {
    x.par_iter_mut().with_min_len(TASK_CELLS).for_each(|v| *v = 0.0);
    if coarse.is_empty() {
        sweep_banded(fine, b, x, active, tile, COARSEST_SWEEPS, 1.5);
        return;
    }
    sweep_banded(fine, b, x, active, tile, PRE, SMOOTH_OMEGA);
    let mut r = std::mem::take(&mut fine.r);
    residual(fine, b, x, &mut r, active, tile);
    let (next, rest) = coarse.split_first_mut().unwrap();
    restrict(fine, &r, next);
    fine.r = r;
    let (cb, mut cx) = (std::mem::take(&mut next.b), std::mem::take(&mut next.x));
    let crows = all_rows(next.h);
    vcycle(next, rest, &cb, &mut cx, &crows, 1);
    // A W-cycle: the coarse grid's answer bettered by a second cycle on
    // what it left (the coarse correction made with cells merged 2×2 is
    // too rough for one cycle to be enough).
    if !rest.is_empty() {
        let mut cr = std::mem::take(&mut next.r);
        residual(next, &cb, &cx, &mut cr, &crows, 1);
        let mut cx2 = vec![0.0f32; cx.len()];
        let rr = cr.clone();
        next.r = cr;
        vcycle(next, rest, &rr, &mut cx2, &crows, 1);
        cx.iter_mut().zip(&cx2).for_each(|(a, b)| *a += b);
    }
    prolong(fine, next, &cx, x);
    next.b = cb;
    next.x = cx;
    sweep_banded(fine, b, x, active, tile, POST, SMOOTH_OMEGA);
}

/// One row's part of rhs + sign·(Σ_j c_ij·v_j − d_i·v_i) (with sign 1,
/// b − A·v; sign −1 and no b, A·v), in the row's even/odd layout:
/// written to `o`. Slices as `half` takes them.
#[allow(clippy::too_many_arguments)]
#[inline(always)]
fn op_row(o: &mut [f32], v: &[f32], up: &[f32], dn: &[f32], ce: &[f32], cs: &[f32], cs_up: &[f32], idg: &[f32], m: &[f32], b: Option<&[f32]>, he: usize, sign: f32) {
    let w = v.len();
    let ho = w - he;
    let (ev, od) = v.split_at(he);
    let (cee, ceo) = ce.split_at(he);
    let (oe, oo) = o.split_at_mut(he);
    // Vertical neighbours and the diagonal, for every cell.
    let fin = |k: usize, s: f32| -> f32 {
        let t = s + cs[k] * dn[k] + cs_up[k] * up[k] - v[k] / idg[k].max(1e-30);
        let r = match b {
            Some(b) => b[k] + sign * t,
            None => sign * t,
        };
        m[k] * r
    };
    // Even cells 2k: east odd k, west odd k−1.
    for k in 0..he {
        let mut s = 0.0;
        if k < ho {
            s += cee[k] * od[k];
        }
        if k >= 1 {
            s += ceo[k - 1] * od[k - 1];
        }
        oe[k] = fin(k, s);
    }
    // Odd cells 2k+1: east even k+1, west even k.
    for k in 0..ho {
        let mut s = cee[k] * ev[k];
        if k + 1 < he {
            s += ceo[k] * ev[k + 1];
        }
        oo[k] = fin(he + k, s);
    }
}

/// A pool of one thread, for the small grids' work.
fn serial() -> &'static rayon::ThreadPool {
    static P: std::sync::LazyLock<rayon::ThreadPool> = std::sync::LazyLock::new(|| rayon::ThreadPoolBuilder::new().num_threads(1).build().expect("thread pool"));
    &P
}

/// The coarse grid's right-hand side from the fine grid's residual
/// b − A·x, worked out two rows at a time as it's summed (not stored).
fn restrict_residual(f: &Level, b: &[f32], x: &[f32], c: &mut Level, active: &[bool], tile: usize) {
    let (fw, fh, fhe, cw, che) = (f.w, f.h, f.he, c.w, c.he);
    if c.b.len() != cw * c.h {
        c.b.resize(cw * c.h, 0.0);
    }
    let zero = vec![0.0f32; fw];
    c.b.par_chunks_mut(cw).with_min_len(min_rows(cw).max(1) / 2 + 1).enumerate().for_each(|(cy, br)| {
        br.fill(0.0);
        let mut row = vec![0.0f32; fw];
        for fy in [2 * cy, 2 * cy + 1] {
            if fy >= fh || !active[fy / tile] {
                continue;
            }
            let g = fy * fw..(fy + 1) * fw;
            let up: &[f32] = if fy > 0 { &x[(fy - 1) * fw..fy * fw] } else { &zero };
            let dn: &[f32] = if fy + 1 < fh { &x[(fy + 1) * fw..(fy + 2) * fw] } else { &zero };
            let cs_up: &[f32] = if fy > 0 { &f.cs[(fy - 1) * fw..fy * fw] } else { &zero };
            op_row(&mut row, &x[g.clone()], up, dn, &f.ce[g.clone()], &f.cs[g.clone()], cs_up, &f.idg[g.clone()], &f.m[g.clone()], Some(&b[g.clone()]), fhe, 1.0);
            for fx in 0..fw {
                br[sx(fx / 2, che)] += row[sx(fx, fhe)];
            }
        }
    });
}

/// The coarse grid's right-hand side: the sum of the residuals it covers.
fn restrict(f: &Level, r: &[f32], c: &mut Level) {
    let (fw, fh, fhe, cw, che) = (f.w, f.h, f.he, c.w, c.he);
    if c.b.len() != cw * c.h {
        c.b.resize(cw * c.h, 0.0);
    }
    c.b.par_chunks_mut(cw).with_min_len(min_rows(cw)).enumerate().for_each(|(cy, br)| {
        br.fill(0.0);
        for fy in [2 * cy, 2 * cy + 1] {
            if fy >= fh {
                continue;
            }
            for fx in 0..fw {
                let k = fy * fw + sx(fx, fhe);
                br[sx(fx / 2, che)] += f.m[k] * r[k];
            }
        }
    });
}

/// Add the coarse grid's answer to each fine cell it covers (that has an
/// equation).
fn prolong(f: &Level, c: &Level, cx: &[f32], x: &mut [f32]) {
    let (fw, fhe, cw, che) = (f.w, f.he, c.w, c.he);
    x.par_chunks_mut(fw).with_min_len(min_rows(fw)).enumerate().for_each(|(fy, xr)| {
        let crow = (fy / 2) * cw;
        let row = fy * fw;
        for fx in 0..fw {
            let k = sx(fx, fhe);
            xr[k] += f.m[row + k] * cx[crow + sx(fx / 2, che)];
        }
    });
}

/// r = b − A·x where there are equations (0 elsewhere).
fn residual(l: &Level, b: &[f32], x: &[f32], r: &mut [f32], active: &[bool], tile: usize) {
    row_op(l, x, r, active, tile, Some(b), 1.0);
}

fn row_op(l: &Level, v: &[f32], out: &mut [f32], active: &[bool], tile: usize, b: Option<&[f32]>, sign: f32) {
    let (w, h, he) = (l.w, l.h, l.he);
    let zero = vec![0.0f32; w];
    out.par_chunks_mut(w).with_min_len(min_rows(w)).enumerate().for_each(|(y, or)| {
        if !active[y / tile] {
            or.fill(0.0);
            return;
        }
        let g = y * w..(y + 1) * w;
        let up: &[f32] = if y > 0 { &v[(y - 1) * w..y * w] } else { &zero };
        let dn: &[f32] = if y + 1 < h { &v[(y + 1) * w..(y + 2) * w] } else { &zero };
        let cs_up: &[f32] = if y > 0 { &l.cs[(y - 1) * w..y * w] } else { &zero };
        op_row(or, &v[g.clone()], up, dn, &l.ce[g.clone()], &l.cs[g.clone()], cs_up, &l.idg[g.clone()], &l.m[g.clone()], b.map(|b| &b[g.clone()]), he, sign);
    });
}

#[cfg(test)]
fn max_abs(a: &[f32]) -> f32 {
    a.par_chunks(4096).map(|a| a.iter().fold(0.0f32, |m, v| m.max(v.abs()))).reduce(|| 0.0, f32::max)
}

/// Relax one half of a row: its even cells (q = 0) or odd ones (q = 1).
/// Slices: this row's x, the rows above and below (zeros past the edge),
/// and this row's and the row above's coefficients.
#[allow(clippy::too_many_arguments)]
#[inline(always)]
fn half(x: &mut [f32], up: &[f32], dn: &[f32], ce: &[f32], cs: &[f32], cs_up: &[f32], idg: &[f32], m: &[f32], b: &[f32], he: usize, q: usize, om: f32) {
    let w = x.len();
    let ho = w - he;
    let (ev, od) = x.split_at_mut(he);
    let (cee, ceo) = ce.split_at(he);
    if q == 0 {
        // Even cells 2k: east = odd k, west = odd k−1 (whose coupling is
        // ce of odd k−1). Cell 0 has no west; if w is odd the last has no
        // east.
        let (b, cs, cs_up, dn, up, idg, m) = (&b[..he], &cs[..he], &cs_up[..he], &dn[..he], &up[..he], &idg[..he], &m[..he]);
        let rel = |k: usize, s: f32, v: f32| v + om * m[k] * (s * idg[k] - v);
        ev[0] = rel(0, b[0] + cs[0] * dn[0] + cs_up[0] * up[0] + if ho > 0 { cee[0] * od[0] } else { 0.0 }, ev[0]);
        let end = ho.min(he);
        if end > 1 {
            // Interior, as plain slices of one length (no bounds checks:
            // vectorised).
            let n = end - 1;
            let (e, b, cs, cs_up, dn, up, idg, m) = (&mut ev[1..end], &b[1..end], &cs[1..end], &cs_up[1..end], &dn[1..end], &up[1..end], &idg[1..end], &m[1..end]);
            let (oe, ow, ce_e, ce_w) = (&od[1..end], &od[..n], &cee[1..end], &ceo[..n]);
            for k in 0..n {
                let s = b[k] + cs[k] * dn[k] + cs_up[k] * up[k] + ce_e[k] * oe[k] + ce_w[k] * ow[k];
                e[k] += om * m[k] * (s * idg[k] - e[k]);
            }
        }
        for k in end.max(1)..he {
            ev[k] = rel(k, b[k] + cs[k] * dn[k] + cs_up[k] * up[k] + ceo[k - 1] * od[k - 1], ev[k]);
        }
    } else {
        // Odd cells 2k+1: east = even k+1, west = even k (coupling ce of
        // even k).
        let (b, cs, cs_up, dn, up, idg, m) = (&b[he..], &cs[he..], &cs_up[he..], &dn[he..], &up[he..], &idg[he..], &m[he..]);
        let end = ho.min(he - 1);
        {
            let (o, b, cs, cs_up, dn, up, idg, m) = (&mut od[..end], &b[..end], &cs[..end], &cs_up[..end], &dn[..end], &up[..end], &idg[..end], &m[..end]);
            let (ee, ew, ce_e, ce_w) = (&ev[1..end + 1], &ev[..end], &ceo[..end], &cee[..end]);
            for k in 0..end {
                let s = b[k] + cs[k] * dn[k] + cs_up[k] * up[k] + ce_e[k] * ee[k] + ce_w[k] * ew[k];
                o[k] += om * m[k] * (s * idg[k] - o[k]);
            }
        }
        for k in end..ho {
            let s = b[k] + cs[k] * dn[k] + cs_up[k] * up[k] + cee[k] * ev[k];
            od[k] += om * m[k] * (s * idg[k] - od[k]);
        }
    }
}

/// `iters` red-black sweeps of A·x = b, band by band in parallel.
fn sweep_banded(l: &Level, b: &[f32], x: &mut [f32], active: &[bool], tile: usize, iters: usize, om: f32) {
    if iters == 0 {
        return;
    }
    let (w, h, he) = (l.w, l.h, l.he);
    let threads = rayon::current_num_threads().max(1);
    let bh = h.div_ceil(threads).max(BAND_MIN).max(min_rows(w));
    let mut cuts: Vec<usize> = (0..h).step_by(bh).collect();
    cuts.push(h);
    let zero = vec![0.0f32; w];
    let (ce, cs, idg, m) = (&l.ce, &l.cs, &l.idg, &l.m);
    let xs: &[f32] = x;
    let done: Vec<(usize, Vec<f32>)> = cuts
        .par_windows(2)
        .filter_map(|c| {
            let (y0, y1) = (c[0], c[1]);
            if (y0..y1).all(|y| !active[y / tile]) {
                return None;
            }
            let (e0, e1) = (y0.saturating_sub(HALO), (y1 + HALO).min(h));
            let rows = e1 - e0;
            let mut band = xs[e0 * w..e1 * w].to_vec();
            let above: &[f32] = if e0 > 0 { &xs[(e0 - 1) * w..e0 * w] } else { &zero };
            let below: &[f32] = if e1 < h { &xs[e1 * w..(e1 + 1) * w] } else { &zero };
            for _ in 0..iters {
                for colour in 0..2usize {
                    for r in 0..rows {
                        let y = e0 + r;
                        if !active[y / tile] {
                            continue;
                        }
                        let g = y * w..(y + 1) * w;
                        let cs_up = if y > 0 { &cs[(y - 1) * w..y * w] } else { &zero[..] };
                        let lr = r * w;
                        let (head, tail) = band.split_at_mut(lr);
                        let (cur, after) = tail.split_at_mut(w);
                        let up: &[f32] = if r == 0 { above } else { &head[lr - w..] };
                        let dn: &[f32] = if r + 1 == rows { below } else { &after[..w] };
                        half(cur, up, dn, &ce[g.clone()], &cs[g.clone()], cs_up, &idg[g.clone()], &m[g.clone()], &b[g], he, (colour + y) & 1, om);
                    }
                }
            }
            let k0 = (y0 - e0) * w;
            Some((y0, band[k0..k0 + (y1 - y0) * w].to_vec()))
        })
        .collect();
    for (y0, rows) in done {
        x[y0 * w..y0 * w + rows.len()].copy_from_slice(&rows);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A grid of open cells with couplings a0 (a wall across its middle if
    /// `walls`), mass 1, some right-hand side.
    fn setup(w: usize, h: usize, a0: f32, walls: bool) -> Mg {
        let mut mg = Mg::default();
        mg.fit(w, h);
        let l = &mut mg.levels[0];
        let he = l.he;
        let open = |x: usize, y: usize| !(walls && x == w / 2 && y > h / 4 && y < 3 * h / 4);
        for y in 0..h {
            for x in 0..w {
                let k = y * w + sx(x, he);
                if !open(x, y) {
                    continue;
                }
                let nb = [(x + 1 < w && open(x + 1, y)), (x > 0 && open(x - 1, y)), (y + 1 < h && open(x, y + 1)), (y > 0 && open(x, y - 1))];
                l.ce[k] = if nb[0] { a0 } else { 0.0 };
                l.cs[k] = if nb[2] { a0 } else { 0.0 };
                let sum = nb.iter().filter(|&&b| b).count() as f32 * a0;
                l.mass[k] = 1.0;
                l.idg[k] = 1.0 / (1.0 + sum);
                l.m[k] = 1.0;
                l.b[k] = if (x * 7 + y * 13) % 5 == 0 { 0.01 } else { 0.0 };
            }
        }
        mg
    }

    /// Cycles bring the residual down by orders of magnitude, sound slow
    /// or fast, walls or none; and a step's solve does its share.
    #[test]
    fn cycles_converge() {
        for &(a0, walls) in &[(11.0f32, false), (278.0, true), (1111.0, true)] {
            let (w, h) = (200, 150);
            let mut mg = setup(w, h, a0, walls);
            mg.coarsen();
            let active = vec![true; h];
            let mut r = vec![0.0; w * h];
            let mut e = vec![0.0; w * h];
            let (fine, coarse) = mg.levels.split_first_mut().unwrap();
            let mut x = fine.x.clone();
            residual(fine, &fine.b, &x, &mut r, &active, 1);
            let r0 = max_abs(&r);
            for _ in 0..4 {
                vcycle(fine, coarse, &r, &mut e, &active, 1);
                x.iter_mut().zip(&e).for_each(|(x, e)| *x += e);
                residual(fine, &fine.b, &x, &mut r, &active, 1);
            }
            let r1 = max_abs(&r);
            assert!(r1 < 1e-3 * r0, "a0 {a0}: {r0:e} -> {r1:e}");
            let mut mg = setup(w, h, a0, walls);
            mg.solve(&active, 1, 8, 8, 2, 2);
            let l = &mg.levels[0];
            residual(l, &l.b, &l.x, &mut r, &active, 1);
            let r2 = max_abs(&r);
            assert!(r2 < 0.05 * r0, "a0 {a0}: one step {r0:e} -> {r2:e}");
        }
    }
}
