//! The air's pressure solve, for
//!
//!   d_i·x_i − Σ_j c_ij·x_j = b_i
//!
//! over the cells (c_ij = c_ji between open neighbours, d_i = m_i + Σ_j
//! c_ij + any pull of the outside). Cells with no equation (closed, asleep,
//! sealed) hold their value.
//!
//! With sound as fast as the gas needs it (so a fan or a draught barely
//! squeezes it), a step's pressure reaches across a hundred cells and
//! more: far more than sweeps alone can carry it. So: conjugate gradients
//! (flexible: β by Polak–Ribière), each step's direction from a multigrid
//! cycle — cells merged 2×2 into each coarser grid, its equations the sums
//! of theirs (but no coarse cell reaching through a wall: see
//! `Mg::coarsen`), K-cycles below the finest grid — smoothed by red-black
//! Gauss-Seidel in bands of rows swept in parallel, each band doing all
//! its sweeps while it sits in the cache (memory bandwidth is what these
//! sweeps are bound by). The coarse grids are worked out afresh each solve
//! (where gas can go changes as things move).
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
    /// The diagonal less the couplings to neighbours with equations (what
    /// holds the cell to its mass, held cells and the outside), worked out
    /// so as not to lose it to rounding; −1 where there is no equation.
    /// (For the GPU's solve: see `airgpu`.)
    pub rest: Vec<f32>,
    /// Scratch: a V-cycle's residual on this grid.
    pub r: Vec<f32>,
    /// Right-hand side, and the solution: x, or (after `Mg::pcg`) x + dx,
    /// x the first guess, untouched, and dx the change to it (kept apart:
    /// in f32, x + dx would lose the last of dx, and with stiff gas a
    /// cell's equation turns that into a residual as big as is allowed).
    pub b: Vec<f32>,
    pub x: Vec<f32>,
    pub dx: Vec<f32>,
    /// Which cell of the next coarser grid each cell with an equation is
    /// part of (OWN: the one over it; else its coordinates, y << 16 | x;
    /// NONE: none): the one over it, or for a
    /// cell walled off from the rest of the 2×2 the coarse cell covers, the
    /// next one along that it opens onto (see `Mg::coarsen`).
    pub agg: Vec<u32>,
    /// The cells (layout indices) whose coarse cell isn't the one over
    /// them, and theirs (packed, or NONE).
    pub strays: Vec<(u32, u32)>,
    /// Couplings across a wrapped edge (the finest grid only): between the
    /// last cell and the first of each row (`seam_x`, by row) and of each
    /// column (`seam_y`, by column). In the solve's own equations, not its
    /// cycles' (which take them as held: still a fair guide).
    pub seam_x: Vec<f32>,
    pub seam_y: Vec<f32>,
}

/// No coarse cell, and the one over it (see `Level::agg`).
const NONE: u32 = u32::MAX;
const OWN: u32 = u32::MAX - 1;

impl Level {
    fn fit(&mut self, w: usize, h: usize) {
        self.w = w;
        self.h = h;
        self.he = w.div_ceil(2);
        let n = w * h;
        for v in [&mut self.ce, &mut self.cs, &mut self.idg, &mut self.m, &mut self.mass, &mut self.rest, &mut self.r, &mut self.b, &mut self.x, &mut self.dx] {
            if v.len() != n {
                v.clear();
                v.resize(n, 0.0);
            }
        }
        if self.agg.len() != n {
            self.agg.clear();
            self.agg.resize(n, NONE);
        }
        self.seam_x.resize(h, 0.0);
        self.seam_y.resize(w, 0.0);
    }
}

#[derive(Default, Clone)]
pub struct Mg {
    pub levels: Vec<Level>,
    /// Conjugate gradients' vectors: residual, preconditioned residual,
    /// direction, the operator on it, the last residual.
    cg: [Vec<f32>; 5],
    /// The solve's buffers on the GPU, if there is one (see `airgpu`).
    gpu: crate::airgpu::Slot,
    /// Solve on the CPU even with a GPU.
    pub cpu: bool,
}

/// Over-relaxation of the plain sweeps, and of the V-cycle's smoothing.
const OMEGA: f32 = 1.7;
const SMOOTH_OMEGA: f32 = 1.0;
/// Smoothing sweeps before and after the coarse correction, sweeps on the
/// coarsest grid, and the size below which a grid is the coarsest.
const PRE: usize = 3;
const POST: usize = 3;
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
        let (mut cw, mut ch) = (w, h);
        // (At least two grids: one alone has only plain sweeps, far too
        // few for stiff gas, even on a small world.)
        while cw.max(ch) > COARSEST || (self.levels.len() == 1 && cw.max(ch) > 1) {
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

    /// Conjugate gradients on the finest grid's equations (x holds the
    /// first guess, and the answer), each direction from a multigrid
    /// V-cycle on the residual (flexible: the V-cycle isn't quite
    /// symmetric, so β by Polak–Ribière), till no equation is out by more
    /// than `tol` (`iters` the most). The coarse grids' equations are
    /// worked out afresh. Returns the iterations and the largest residual.
    /// (Plain cycles stall where the couplings jump: powder beside open
    /// air, hot gas beside cold, cells walled in on three sides.)
    pub fn pcg(&mut self, active: &[bool], tile: usize, iters: usize, tol: f32) -> (usize, f32) {
        if self.levels.len() < 2 {
            self.sweep(active, tile, 40);
            self.levels[0].dx.iter_mut().for_each(|v| *v = 0.0);
            return (0, 0.0);
        }
        // (Afresh each step: where gas can flow changes as things move, and
        // grids grouped for the old walls guide the iterations astray.)
        let t0 = std::time::Instant::now();
        self.coarsen();
        crate::airgpu::add(0, t0);
        let t0 = std::time::Instant::now();
        let n = self.levels[0].w * self.levels[0].h;
        for v in self.cg.iter_mut() {
            if v.len() != n {
                v.clear();
                v.resize(n, 0.0);
            }
        }
        let worst = {
            let fine = &mut self.levels[0];
            let r = &mut self.cg[0];
            residual(fine, &fine.b, &fine.x, r, active, tile);
            seams(fine, &fine.x, r, 1.0);
            fine.dx.par_iter_mut().for_each(|v| *v = 0.0);
            max_abs(r)
        };
        crate::airgpu::add(1, t0);
        if worst <= tol {
            return (0, worst);
        }
        if !cpu_only() && !self.cpu {
            let wrap = self.levels[0].seam_x.iter().chain(&self.levels[0].seam_y).any(|&s| s != 0.0);
            let got = crate::airgpu::solve(&mut self.gpu, &mut self.levels, &self.cg[0], wrap, iters, tol);
            if let Some(got) = got {
                return got;
            }
        }
        let [r, z, d, q, r0] = &mut self.cg;
        let (fine, coarse) = self.levels.split_first_mut().unwrap();
        let mut x = std::mem::take(&mut fine.dx);
        let mut worst = worst;
        let mut k = 0;
        vcycle(fine, coarse, r, z, active, tile);
        d.par_iter_mut().zip(z.par_iter()).for_each(|(d, z)| *d = *z);
        let mut rz = dot(r, z);
        while k < iters {
            k += 1;
            row_op(fine, d, q, active, tile, None, -1.0);
            seams(fine, d, q, -1.0);
            let dq = dot(d, q);
            if dq <= 0.0 || rz == 0.0 {
                break;
            }
            let alpha = (rz / dq) as f32;
            r0.par_iter_mut().zip(r.par_iter()).for_each(|(o, r)| *o = *r);
            x.par_iter_mut().zip(d.par_iter()).for_each(|(x, d)| *x += alpha * d);
            r.par_iter_mut().zip(q.par_iter()).for_each(|(r, q)| *r -= alpha * q);
            worst = max_abs(r);
            if worst <= tol || k == iters {
                break;
            }
            vcycle(fine, coarse, r, z, active, tile);
            // β = z·(r − r_old) / (z_old·r_old).
            let zr: f64 = z.par_chunks(4096).zip(r.par_chunks(4096)).zip(r0.par_chunks(4096)).map(|((z, r), o)| z.iter().zip(r).zip(o).map(|((z, r), o)| *z as f64 * (*r as f64 - *o as f64)).sum::<f64>()).sum();
            let beta = (zr / rz).max(0.0) as f32;
            rz = dot(r, z);
            d.par_iter_mut().zip(z.par_iter()).for_each(|(d, z)| *d = *z + beta * *d);
        }
        fine.dx = x;
        (k, worst)
    }

    /// The coarser grids' equations, from the finest's. Each coarse cell
    /// stands for the (up to) four cells it covers that have equations and
    /// are joined to each other (the largest such group of them, if a wall
    /// splits them: the rest join the coarse cell next door they open onto,
    /// so no coarse cell reaches through a wall, and a correction on one
    /// side doesn't spill onto the other). Its mass is theirs summed, its
    /// couplings (to each other coarse cell, and to held cells and the
    /// outside) theirs halved: a coarse cell is twice as wide, its faces
    /// twice as long, so a coupling (which goes as face over distance) is
    /// the same, while two fine faces cross each coarse face. (Couplings
    /// that would join coarse cells corner to corner are left out.)
    fn coarsen(&mut self) {
        for k in 1..self.levels.len() {
            let (lo, hi) = self.levels.split_at_mut(k);
            aggregate(&mut lo[k - 1], hi[0].w, hi[0].h);
            coarse_equations(&lo[k - 1], &mut hi[0]);
        }
    }
}

/// A cell's layout index from its coordinates, and back.
#[inline]
fn at(w: usize, he: usize, x: usize, y: usize) -> usize {
    y * w + sx(x, he)
}
/// A coarse cell's coordinates packed (see `Level::agg`), and back.
#[inline]
fn pack(x: usize, y: usize) -> u32 {
    ((y as u32) << 16) | x as u32
}
#[inline]
fn unpack(a: u32) -> (usize, usize) {
    ((a & 0xffff) as usize, (a >> 16) as usize)
}

/// `f.agg`: each of f's cells' coarse cell (cw × ch grid).
fn aggregate(f: &mut Level, cw: usize, ch: usize) {
    let (fw, fh, fhe) = (f.w, f.h, f.he);
    // Per coarse cell, which of its four (0: top left, 1: top right, 2:
    // bottom left, 3: bottom right) are its own: the largest joined group.
    let cell = |cx: usize, cy: usize, q: usize| -> Option<usize> {
        let (x, y) = (2 * cx + (q & 1), 2 * cy + (q >> 1));
        if x < fw && y < fh {
            let k = at(fw, fhe, x, y);
            if f.m[k] != 0.0 { Some(k) } else { None }
        } else {
            None
        }
    };
    let groups = |cx: usize, cy: usize| -> ([u8; 4], u8) {
        // Union-find over four.
        let mut root = [0u8, 1, 2, 3];
        let find = |r: &[u8; 4], mut a: u8| {
            while r[a as usize] != a {
                a = r[a as usize];
            }
            a
        };
        let c = [cell(cx, cy, 0), cell(cx, cy, 1), cell(cx, cy, 2), cell(cx, cy, 3)];
        for (a, b, horiz) in [(0usize, 1usize, true), (2, 3, true), (0, 2, false), (1, 3, false)] {
            if let (Some(ka), Some(_)) = (c[a], c[b]) {
                let cpl = if horiz { f.ce[ka] } else { f.cs[ka] };
                if cpl > 0.0 {
                    let (ra, rb) = (find(&root, a as u8), find(&root, b as u8));
                    if ra != rb {
                        root[rb as usize] = ra;
                    }
                }
            }
        }
        let mut id = [u8::MAX; 4];
        let mut size = [0u8; 4];
        for q in 0..4 {
            if c[q].is_some() {
                let r = find(&root, q as u8);
                id[q] = r;
                size[r as usize] += 1;
            }
        }
        let best = (0..4u8).max_by_key(|&r| (size[r as usize], 4 - r)).unwrap();
        let mut own = 0u8;
        for q in 0..4 {
            if id[q] == best && size[best as usize] > 0 {
                own |= 1 << q;
            }
        }
        (id, own)
    };
    let blocks: Vec<([u8; 4], u8)> = (0..ch).into_par_iter().flat_map_iter(|cy| (0..cw).map(move |cx| (cx, cy))).map(|(cx, cy)| groups(cx, cy)).collect();
    let own_of = |cx: usize, cy: usize, x: usize, y: usize| -> bool {
        let q = (x & 1) | ((y & 1) << 1);
        blocks[cy * cw + cx].1 & (1 << q) != 0
    };
    f.agg.par_chunks_mut(fw).enumerate().for_each(|(y, ar)| {
        ar.fill(NONE);
        let cy = y / 2;
        for x in 0..fw {
            let k = sx(x, fhe);
            if f.m[y * fw + k] == 0.0 {
                continue;
            }
            let cx = x / 2;
            if own_of(cx, cy, x, y) {
                ar[k] = OWN;
                continue;
            }
            // Walled off from its coarse cell's own: join the coarse cell
            // next door that its whole group borders and opens onto most.
            let (ids, _) = blocks[cy * cw + cx];
            let me = ids[(x & 1) | ((y & 1) << 1)];
            let mates: Vec<(usize, usize)> = (0..4).filter(|&q| ids[q] == me).map(|q| (2 * cx + (q & 1), 2 * cy + (q >> 1))).collect();
            let mut best: (f32, u32) = (0.0, NONE);
            for (dx, dy) in [(1i64, 0i64), (-1, 0), (0, 1), (0, -1)] {
                let (ncx, ncy) = (cx as i64 + dx, cy as i64 + dy);
                if ncx < 0 || ncy < 0 || ncx >= cw as i64 || ncy >= ch as i64 {
                    continue;
                }
                let (ncx, ncy) = (ncx as usize, ncy as usize);
                // Every cell of the group must sit on that side.
                let mut sum = 0.0f32;
                let mut all = true;
                for &(mx, my) in &mates {
                    let (ox, oy) = (mx as i64 + dx, my as i64 + dy);
                    if (ox as usize) / 2 != ncx || (oy as usize) / 2 != ncy || ox < 0 || oy < 0 {
                        all = false;
                        break;
                    }
                    let (ox, oy) = (ox as usize, oy as usize);
                    if ox >= fw || oy >= fh {
                        continue;
                    }
                    let j = at(fw, fhe, ox, oy);
                    if f.m[j] == 0.0 || !own_of(ncx, ncy, ox, oy) {
                        continue;
                    }
                    let mk = at(fw, fhe, mx, my);
                    sum += match (dx, dy) {
                        (1, 0) => f.ce[mk],
                        (-1, 0) => f.ce[j],
                        (0, 1) => f.cs[mk],
                        _ => f.cs[j],
                    };
                }
                if all && sum > best.0 {
                    best = (sum, pack(ncx, ncy));
                }
            }
            ar[k] = best.1;
        }
    });
    let (agg, m) = (&f.agg, &f.m);
    let strays: Vec<(u32, u32)> = (0..fh).into_par_iter().flat_map_iter(|y| {
        (0..fw).filter_map(move |k| {
            let a = agg[y * fw + k];
            if a != OWN && m[y * fw + k] != 0.0 { Some(((y * fw + k) as u32, a)) } else { None }
        })
    }).collect();
    f.strays = strays;
}

/// A cell's coarse cell (packed), from its agg entry, or None.
#[inline]
fn coarse_of(a: u32, x: usize, y: usize) -> Option<(usize, usize)> {
    match a {
        NONE => None,
        OWN => Some((x / 2, y / 2)),
        a => Some(unpack(a)),
    }
}

/// The coarse grid's equations from the fine grid's and its `agg` (each
/// coarse row from the fine cells that make it up: its two fine rows, and
/// any cells joined to it from the rows either side).
fn coarse_equations(f: &Level, c: &mut Level) {
    let (fw, fh, fhe) = (f.w, f.h, f.he);
    let (cw, ch, che) = (c.w, c.h, c.he);
    let mut held = vec![0.0f32; cw * ch];
    {
        let Level { ce, cs, m, mass, .. } = c;
        let rows: Vec<_> = ce.par_chunks_mut(cw).zip(cs.par_chunks_mut(cw)).zip(m.par_chunks_mut(cw)).zip(mass.par_chunks_mut(cw)).zip(held.par_chunks_mut(cw)).collect();
        rows.into_par_iter().with_min_len(4).enumerate().for_each(|(cy, ((((cer, csr), mr), msr), hr))| {
            cer.fill(0.0);
            csr.fill(0.0);
            mr.fill(0.0);
            msr.fill(0.0);
            hr.fill(0.0);
            for y in (2 * cy).saturating_sub(1)..(2 * cy + 3).min(fh) {
                for x in 0..fw {
                    let k = at(fw, fhe, x, y);
                    if f.m[k] == 0.0 {
                        continue;
                    }
                    let Some((ix, iy)) = coarse_of(f.agg[k], x, y) else { continue };
                    if iy != cy {
                        continue;
                    }
                    let il = sx(ix, che);
                    mr[il] = 1.0;
                    msr[il] += f.mass[k];
                    // The diagonal less the mass and the couplings to
                    // neighbours with equations: what holds it to held
                    // cells and the outside.
                    let mut rest = 1.0 / f.idg[k] - f.mass[k];
                    let mut nb = |j: usize, nx: usize, ny: usize, cpl: f32| {
                        if f.m[j] == 0.0 {
                            return;
                        }
                        rest -= cpl;
                        let Some((jx, jy)) = coarse_of(f.agg[j], nx, ny) else {
                            hr[il] += 0.5 * cpl;
                            return;
                        };
                        if (jx, jy) == (ix, iy) {
                            return;
                        }
                        if jy == cy && jx == ix + 1 {
                            cer[il] += 0.5 * cpl;
                        } else if jx == ix && jy == cy + 1 {
                            csr[il] += 0.5 * cpl;
                        } else if !((jy == cy && jx + 1 == ix) || (jx == ix && jy + 1 == cy)) {
                            // Not side by side: a hold (stiffer than it
                            // is, so the correction falls short rather
                            // than overshoots).
                            hr[il] += 0.5 * cpl;
                        }
                        // (West and north: the neighbour's to count.)
                    };
                    if x + 1 < fw {
                        nb(at(fw, fhe, x + 1, y), x + 1, y, f.ce[k]);
                    }
                    if x > 0 {
                        let j = at(fw, fhe, x - 1, y);
                        nb(j, x - 1, y, f.ce[j]);
                    }
                    if y + 1 < fh {
                        nb(at(fw, fhe, x, y + 1), x, y + 1, f.cs[k]);
                    }
                    if y > 0 {
                        let j = at(fw, fhe, x, y - 1);
                        nb(j, x, y - 1, f.cs[j]);
                    }
                    hr[il] += 0.5 * rest.max(0.0);
                }
            }
        });
    }
    // What isn't coupling to coarse neighbours with equations.
    {
        let (m, mass) = (&c.m, &c.mass);
        c.rest.par_iter_mut().zip(held.par_iter()).enumerate().for_each(|(i, (r, h))| *r = if m[i] != 0.0 { mass[i] + h } else { -1.0 });
    }
    // Diagonals: mass, held, and every coupling to a coarse neighbour
    // with an equation.
    let (ce, cs, m, mass) = (&c.ce, &c.cs, &c.m, &c.mass);
    c.idg.par_chunks_mut(cw).enumerate().for_each(|(cy, ir)| {
        let row = cy * cw;
        for cx in 0..cw {
            let ck = sx(cx, che);
            let i = row + ck;
            if m[i] == 0.0 {
                ir[ck] = 0.0;
                continue;
            }
            let mut d = mass[i] + held[i];
            if cx + 1 < cw && m[row + sx(cx + 1, che)] != 0.0 {
                d += ce[i];
            }
            if cx > 0 {
                let j = row + sx(cx - 1, che);
                if m[j] != 0.0 {
                    d += ce[j];
                }
            }
            if cy + 1 < ch && m[i + cw] != 0.0 {
                d += cs[i];
            }
            if cy > 0 {
                let j = i - cw;
                if m[j] != 0.0 {
                    d += cs[j];
                }
            }
            ir[ck] = if d > 0.0 { 1.0 / d } else { 0.0 };
        }
    });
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
    // (Small grids on one thread: many short passes, each a wait for the
    // slowest thread.)
    let small = next.w * next.h < SERIAL_CELLS;
    let down = |next: &mut Level, rest: &mut [Level], b: &[f32], x: &mut [f32]| {
        if small && !in_serial() { serial().install(|| vcycle(next, rest, b, x, &crows, 1)) } else { vcycle(next, rest, b, x, &crows, 1) }
    };
    down(next, rest, &cb, &mut cx);
    // Below the finest grid, a K-cycle (Notay's): the coarse grid's
    // answer bettered by a second cycle on what it left, the two combined
    // as two steps of conjugate gradients would, each by as much as it
    // should be. (As two plain cycles — a W-cycle — on tangled walls they
    // could correct too much, and the solve went astray.) From the
    // finest, one cycle: a second costs more than the iterations it saves;
    // nor from the smallest grids, visited so many times over (twice as
    // often a grid down) that their bookkeeping was a fifth of the solve.
    if !rest.is_empty() && fine.w * fine.h < K_BELOW && next.w * next.h >= K_MIN {
        let mut cr = std::mem::take(&mut next.r);
        residual(next, &cb, &cx, &mut cr, &crows, 1);
        // c1 = cx, A·c1 = cb − cr.
        let v1: Vec<f32> = cb.iter().zip(&cr).map(|(b, r)| b - r).collect();
        next.r = cr;
        let (rho1, a1) = (dot(&cx, &cb), dot(&cx, &v1));
        if a1 > 0.0 {
            let t = (rho1 / a1) as f32;
            let rt: Vec<f32> = cb.iter().zip(&v1).map(|(b, v)| b - t * v).collect();
            let mut c2 = vec![0.0f32; cx.len()];
            down(next, rest, &rt, &mut c2);
            let mut v2 = vec![0.0f32; cx.len()];
            row_op(next, &c2, &mut v2, &crows, 1, None, -1.0);
            let (g, be, a2) = (dot(&c2, &v1), dot(&c2, &v2), dot(&c2, &rt));
            let rho2 = be - g * g / a1;
            if rho2 > 0.0 {
                let k1 = (rho1 / a1 - g * a2 / (a1 * rho2)) as f32;
                let k2 = (a2 / rho2) as f32;
                cx.iter_mut().zip(&c2).for_each(|(a, b)| *a = k1 * *a + k2 * b);
            } else {
                cx.iter_mut().for_each(|a| *a *= t);
            }
        }
    }
    prolong(fine, next, &cx, x);
    next.b = cb;
    next.x = cx;
    sweep_banded_dir(fine, b, x, active, tile, POST, SMOOTH_OMEGA, true);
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
    // Vertical neighbours and the diagonal, for every cell. (In f64: with
    // stiff gas the terms are tens of thousands of times the residual
    // they leave, and in f32 their rounding was all that was left of it:
    // the cycles stalled, and the flow the pressure drove, which goes by
    // the residual, was noise.)
    let fin = |k: usize, s: f64| -> f32 {
        let t = s + cs[k] as f64 * dn[k] as f64 + cs_up[k] as f64 * up[k] as f64 - v[k] as f64 / (idg[k].max(1e-30) as f64);
        let r = match b {
            Some(b) => b[k] as f64 + sign as f64 * t,
            None => sign as f64 * t,
        };
        (m[k] as f64 * r) as f32
    };
    // Even cells 2k: east odd k, west odd k−1.
    for k in 0..he {
        let mut s = 0.0f64;
        if k < ho {
            s += cee[k] as f64 * od[k] as f64;
        }
        if k >= 1 {
            s += ceo[k - 1] as f64 * od[k - 1] as f64;
        }
        oe[k] = fin(k, s);
    }
    // Odd cells 2k+1: east even k+1, west even k.
    for k in 0..ho {
        let mut s = cee[k] as f64 * ev[k] as f64;
        if k + 1 < he {
            s += ceo[k] as f64 * ev[k + 1] as f64;
        }
        oo[k] = fin(he + k, s);
    }
}

/// The CPU solves even with a GPU (FORGE_AIR_CPU set; or `set_cpu_only`).
static CPU_ONLY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn set_cpu_only(on: bool) {
    CPU_ONLY.store(on, std::sync::atomic::Ordering::Relaxed);
}

fn cpu_only() -> bool {
    CPU_ONLY.load(std::sync::atomic::Ordering::Relaxed)
}

/// A pool of one thread, for the small grids' work.
/// Grids smaller than this (cells) are cycled on one thread.
const SERIAL_CELLS: usize = 40000;
/// Grids smaller than this (cells), whose next coarser is at least
/// `K_MIN`, go twice to it (see `vcycle`).
const K_BELOW: usize = 100_000;
const K_MIN: usize = 4000;

fn in_serial() -> bool {
    rayon::current_thread_index().is_some() && rayon::current_num_threads() == 1
}

fn serial() -> &'static rayon::ThreadPool {
    static P: std::sync::LazyLock<rayon::ThreadPool> = std::sync::LazyLock::new(|| rayon::ThreadPoolBuilder::new().num_threads(1).build().expect("thread pool"));
    &P
}

/// The coarse grid's right-hand side: the sum of the residuals of the
/// cells that make up each coarse cell (its own, and any from next door:
/// see `Level::agg`).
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
                if f.agg[k] == OWN {
                    br[sx(fx / 2, che)] += r[k];
                }
            }
        }
    });
    for &(k, a) in &f.strays {
        if a != NONE {
            let (ax, ay) = unpack(a);
            c.b[ay * cw + sx(ax, che)] += r[k as usize];
        }
    }
}

/// Add the coarse grid's answer to each fine cell (with an equation) of
/// the coarse cell it's part of.
fn prolong(f: &Level, c: &Level, cx: &[f32], x: &mut [f32]) {
    let (fw, fhe, cw, che) = (f.w, f.he, c.w, c.he);
    x.par_chunks_mut(fw).with_min_len(min_rows(fw)).enumerate().for_each(|(fy, xr)| {
        let row = fy * fw;
        let crow = (fy / 2) * cw;
        for fx in 0..fw {
            let k = sx(fx, fhe);
            if f.agg[row + k] == OWN && f.m[row + k] != 0.0 {
                xr[k] += cx[crow + sx(fx / 2, che)];
            }
        }
    });
    for &(k, a) in &f.strays {
        if a != NONE {
            let (ax, ay) = unpack(a);
            x[k as usize] += cx[ay * cw + sx(ax, che)];
        }
    }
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

/// Add the couplings across wrapped edges to `row_op`'s answer (same
/// `sign`).
fn seams(l: &Level, v: &[f32], out: &mut [f32], sign: f32) {
    let (w, h, he) = (l.w, l.h, l.he);
    if w < 2 || h < 2 {
        return;
    }
    let mut pair = |a: usize, b: usize, c: f32| {
        if c != 0.0 && l.m[a] != 0.0 && l.m[b] != 0.0 {
            out[a] += sign * c * v[b];
            out[b] += sign * c * v[a];
        }
    };
    for (y, &c) in l.seam_x.iter().enumerate() {
        pair(at(w, he, w - 1, y), at(w, he, 0, y), c);
    }
    for (x, &c) in l.seam_y.iter().enumerate() {
        pair(at(w, he, x, h - 1), at(w, he, x, 0), c);
    }
}

fn dot(a: &[f32], b: &[f32]) -> f64 {
    a.par_chunks(4096).zip(b.par_chunks(4096)).map(|(a, b)| a.iter().zip(b).map(|(a, b)| *a as f64 * *b as f64).sum::<f64>()).sum()
}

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
    sweep_banded_dir(l, b, x, active, tile, iters, om, false)
}

/// The same, black cells before red if `back`: the smoothing after a
/// coarse correction undoing the order of that before it, so a cycle is
/// symmetric (as conjugate gradients needs its preconditioner to be: a
/// lopsided cycle, on tangled walls, went astray).
#[allow(clippy::too_many_arguments)]
fn sweep_banded_dir(l: &Level, b: &[f32], x: &mut [f32], active: &[bool], tile: usize, iters: usize, om: f32, back: bool) {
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
                for c in 0..2usize {
                    let colour = if back { 1 - c } else { c };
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
                    l.rest[k] = -1.0;
                    continue;
                }
                let nb = [(x + 1 < w && open(x + 1, y)), (x > 0 && open(x - 1, y)), (y + 1 < h && open(x, y + 1)), (y > 0 && open(x, y - 1))];
                l.ce[k] = if nb[0] { a0 } else { 0.0 };
                l.cs[k] = if nb[2] { a0 } else { 0.0 };
                let sum = nb.iter().filter(|&&b| b).count() as f32 * a0;
                l.mass[k] = 1.0;
                l.rest[k] = 1.0;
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
            // Conjugate gradients get there in a handful of iterations (on
            // the CPU; and on the GPU, if there is one, in a few more).
            for cpu in [true, false] {
                let mut mg = setup(w, h, a0, walls);
                mg.cpu = cpu;
                let (its, r2) = mg.pcg(&active, 1, 30, 1e-4 * r0);
                let most = if cpu { 10 } else { 20 };
                assert!(r2 <= 1e-4 * r0 && its <= most, "a0 {a0} (cpu: {cpu}): pcg {its} iterations, {r0:e} -> {r2:e}");
                // The answer is the solve's: its true residual is as small.
                let l = &mg.levels[0];
                let xs: Vec<f32> = l.x.iter().zip(&l.dx).map(|(a, b)| a + b).collect();
                let mut rr = vec![0.0; w * h];
                residual(l, &l.b, &xs, &mut rr, &active, 1);
                assert!(max_abs(&rr) <= 1e-3 * r0, "a0 {a0} (cpu: {cpu}): true residual {:e}", max_abs(&rr));
            }
        }
    }
}
