//! The air's pressure solve, for
//!
//!   d_i·x_i − Σ_j c_ij·x_j = b_i
//!
//! over the cells (c_ij = c_ji between open neighbours, d_i = m_i + Σ_j
//! c_ij + any pull of the outside). Cells with no equation (closed, asleep,
//! sealed) hold their value. Red-black over-relaxed Gauss-Seidel, in
//! bands of rows swept in parallel, each band doing all its sweeps while
//! it sits in the cache (memory bandwidth is what these sweeps are bound
//! by: a sweep of the whole grid from memory costs about as much as all a
//! band's sweeps from the cache).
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
        for v in [&mut self.ce, &mut self.cs, &mut self.idg, &mut self.m, &mut self.b, &mut self.x] {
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
}

/// Over-relaxation.
const OMEGA: f32 = 1.7;
/// Rows either side of a band it sweeps too (from where they stood when it
/// started, the rows past them held), keeping only its own: so bands meet
/// with no seam to speak of. And the fewest rows in a band.
const HALO: usize = 8;
const BAND_MIN: usize = 16;

impl Mg {
    /// Size the grid (the world).
    pub fn fit(&mut self, w: usize, h: usize) {
        self.levels.resize_with(1, Level::default);
        self.levels[0].fit(w, h);
    }

    /// `iters` sweeps (x holds the first guess, and the answer).
    /// `active[y / tile]` says whether row y has any equations.
    pub fn solve(&mut self, active: &[bool], tile: usize, iters: usize) {
        if let Some(l) = self.levels.first_mut() {
            sweep_banded(l, active, tile, iters);
        }
    }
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

/// `iters` red-black sweeps, band by band in parallel.
fn sweep_banded(l: &mut Level, active: &[bool], tile: usize, iters: usize) {
    if iters == 0 {
        return;
    }
    let (w, h, he) = (l.w, l.h, l.he);
    let threads = rayon::current_num_threads().max(1);
    let bh = h.div_ceil(threads).max(BAND_MIN);
    let mut cuts: Vec<usize> = (0..h).step_by(bh).collect();
    cuts.push(h);
    let zero = vec![0.0f32; w];
    let (ce, cs, idg, m, b, x) = (&l.ce, &l.cs, &l.idg, &l.m, &l.b, &l.x);
    let done: Vec<(usize, Vec<f32>)> = cuts
        .par_windows(2)
        .filter_map(|c| {
            let (y0, y1) = (c[0], c[1]);
            if (y0..y1).all(|y| !active[y / tile]) {
                return None;
            }
            let (e0, e1) = (y0.saturating_sub(HALO), (y1 + HALO).min(h));
            let rows = e1 - e0;
            let mut band = x[e0 * w..e1 * w].to_vec();
            let above: &[f32] = if e0 > 0 { &x[(e0 - 1) * w..e0 * w] } else { &zero };
            let below: &[f32] = if e1 < h { &x[e1 * w..(e1 + 1) * w] } else { &zero };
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
                        half(cur, up, dn, &ce[g.clone()], &cs[g.clone()], cs_up, &idg[g.clone()], &m[g.clone()], &b[g], he, (colour + y) & 1, OMEGA);
                    }
                }
            }
            let k0 = (y0 - e0) * w;
            Some((y0, band[k0..k0 + (y1 - y0) * w].to_vec()))
        })
        .collect();
    for (y0, rows) in done {
        l.x[y0 * w..y0 * w + rows.len()].copy_from_slice(&rows);
    }
}
