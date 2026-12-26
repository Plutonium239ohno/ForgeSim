//! Liquids as a (much simplified) FLIP fluid. Each liquid cell is a
//! particle with a velocity. Every step:
//!
//! 1. gravity speeds the cells up, and a thick liquid in contact with
//!    something is slowed (its viscosity, at its temperature);
//! 2. the velocities go onto the faces between cells, and the pressure
//!    that keeps the liquid from being squeezed together is worked out:
//!    a few sweeps, carried on from the last step (so it is only roughly
//!    right, and catches up over a few steps);
//! 3. how that pressure changed the faces goes back to the cells (FLIP:
//!    the change, not the faces' values, so flow keeps its momentum);
//! 4. the cells move by their velocities. A cell that moves into open
//!    space leaves a gap, filled by the liquid flowing into it, and the
//!    gap that leaves is filled in turn, back along the flow to where the
//!    liquid is going down from. So a U-tube levels (however big), a full
//!    tank squirts harder than an emptying one, a column of water slumps.
//!
//! Inside a body of liquid cells don't move unless pulled along such a
//! chain; they need not: one water cell is like another.

use crate::mat::{self, Kind};
use crate::motion;
use crate::world::{Edges, Gravity, World};
use rayon::prelude::*;

/// Gravity on liquids (cells/s²): slower than true (1960 at 5 mm cells),
/// as everything falls here.
const G: f32 = 500.0;
/// Top speed (cells/s): 3 cells a step at 60 steps a second.
const VMAX: f32 = 180.0;
/// The least a liquid with open space under it falls (cells/s): a cell a
/// step.
const FALL: f32 = 61.0;
/// Pressure sweeps a step: line sweeps (columns and rows), then point
/// sweeps (red and black), over-relaxed.
const LINE_SWEEPS: usize = 2;
const SWEEPS: usize = 6;
const OMEGA: f32 = 1.7;
/// Slower than this (cells/s) a cell doesn't creep on, and lets its tile
/// sleep.
const VSTOP: f32 = 0.6;
/// A gap is filled from a neighbour flowing into it at least this fast.
const PULL: f32 = 0.3;
/// Longest chain of cells filling gaps, and all chains' cells in a step.
const CHAIN: usize = 4096;
const WORK: usize = 1_500_000;
/// Damping (per second) of a liquid in contact with something, and how
/// much more a thick one is damped.
const DAMP: f32 = 0.8;
const THICK: f32 = 6.0;
/// Slower than this (cells/s) a cell on the surface is at rest there;
/// faster than FAST it moves by its own momentum (a splash).
const SLOW: f32 = 5.0;
const FAST: f32 = 60.0;
/// Velocities kept a step in a body whose surface is level.
const SETTLE: f32 = 0.9;

/// What is beside a liquid cell, for the pressure.
const WALL: u8 = 0;
const AIR: u8 = 1;
/// Liquid being worked on this step.
const LIVE: u8 = 2;
/// Liquid asleep: its pressure is held.
const HELD: u8 = 3;

/// Left, right, up, down.
const SIDES: [(i32, i32); 4] = [(-1, 0), (1, 0), (0, -1), (0, 1)];

#[derive(Clone, Copy, Default)]
struct Cell {
    i: u32,
    /// Neighbours (u32::MAX: off the edge) and what they are.
    nb: [u32; 4],
    ty: [u8; 4],
    /// The faces' density (relative to water) and velocities.
    rho: [f32; 4],
    face: [f32; 4],
    div: f32,
    red: bool,
    /// Which body of liquid (joined cell to cell) it is in.
    body: u32,
}

#[derive(Default)]
pub struct Scratch {
    cells: Vec<Cell>,
    /// New velocities, worked out in parallel and then set.
    vel: Vec<[f32; 2]>,
    /// The cells (their places in `cells`) of each colour.
    red: Vec<u32>,
    black: Vec<u32>,
    /// Each cell's place in `cells` (stale where not liquid this step).
    slot: Vec<u32>,
    parent: Vec<u32>,
    /// Each body's surface cells, highest first, and how many are used.
    tops: std::collections::HashMap<u32, (Vec<u32>, usize)>,
    /// Each body's highest and lowest surface (rows).
    span: std::collections::HashMap<u32, (u32, u32)>,
    /// Lines of cells for the line sweeps: down the columns, along the
    /// rows (places in `cells`, run after run), each run's start, length
    /// and (even or odd) column or row.
    col: Vec<u32>,
    col_runs: [Vec<(u32, u32)>; 2],
    row: Vec<u32>,
    row_runs: [Vec<(u32, u32)>; 2],
    /// The line solve's working values, one per cell in a line.
    cp: Vec<f32>,
    dp: Vec<f32>,
}

thread_local! {
    static SCRATCH: std::cell::RefCell<Scratch> = std::cell::RefCell::new(Scratch::default());
}

fn kind_at(w: &World, j: usize) -> u8 {
    let m = w.mat[j];
    let x = mat::get(m);
    match x.kind {
        Kind::Empty | Kind::Gas if w.body[j] == 0 => {
            if bubble(w, j) {
                WALL
            } else {
                AIR
            }
        }
        Kind::Liquid if w.body[j] == 0 => {
            if w.awake_at(j) {
                LIVE
            } else {
                HELD
            }
        }
        // Somewhere it can go through: a drain, an open valve, a fan.
        Kind::Solid if motion::gate(m) && w.aux[j] & crate::signals::OFF == 0 => AIR,
        _ => WALL,
    }
}

/// Open cell j is a bubble (liquid over it, and something other than open
/// space under it): not open to the sky, so not at nothing's pressure (a
/// gap deep in a tank would suck the water in at a terrible speed). For
/// the pressure it is shut; it rises through the liquid (`bubbles`).
fn bubble(w: &World, j: usize) -> bool {
    let (x, y) = (j % w.w, j / w.w);
    let (gx, gy) = w.gravity_at(x, y);
    if gx == 0.0 && gy == 0.0 {
        return false;
    }
    let (dx, dy) = if gx.abs() > gy.abs() { (gx.signum() as i32, 0) } else { (0, gy.signum() as i32) };
    let liquid_over = w.nb(x, y, -dx, -dy).is_some_and(|u| mat::get(w.mat[u]).kind == Kind::Liquid);
    liquid_over && w.nb(x, y, dx, dy).is_some_and(|d| !matches!(mat::get(w.mat[d]).kind, Kind::Empty | Kind::Gas))
}

fn rho(w: &World, j: usize) -> f32 {
    (w.weight(j) / 1000.0).max(0.05)
}

/// Move the liquid one step (dt s).
pub fn step(w: &mut World, dt: f32) {
    let n = w.w * w.h;
    if w.fl.len() != n {
        w.fl = vec![[0.0; 4]; n];
        w.fp = vec![f32::NAN; n];
    }
    SCRATCH.with_borrow_mut(|s| {
        collect(w, &mut s.cells);
        if s.cells.is_empty() {
            return;
        }
        bodies(w, s);
        forces(w, s, dt);
        solve(w, s, dt);
        transfer(w, s, dt);
        travel(w, &s.cells, &mut s.tops, dt);
    });
}

/// The liquid cells in awake tiles, top row first, and what is round each.
/// (Each band of tiles in parallel.)
fn collect(w: &mut World, cells: &mut Vec<Cell>) {
    let spans = w.act.spans.clone();
    let tile = crate::world::TILE;
    let wr: &World = w;
    let bands: Vec<Vec<Cell>> = (0..spans.len())
        .into_par_iter()
        .map(|band| {
            let mut out = Vec::new();
            for row in band * tile..((band + 1) * tile).min(wr.h) {
                for &(x0, x1) in &spans[band] {
                    for x in x0..x1 {
                        let i = row * wr.w + x;
                        if mat::get(wr.mat[i]).kind != Kind::Liquid || wr.body[i] != 0 {
                            continue;
                        }
                        let mut c = Cell { i: i as u32, red: (x + row) & 1 == 0, ..Default::default() };
                        let own = rho(wr, i);
                        for (k, &(dx, dy)) in SIDES.iter().enumerate() {
                            match wr.nb(x, row, dx, dy) {
                                Some(j) => {
                                    let t = kind_at(wr, j);
                                    c.nb[k] = j as u32;
                                    c.ty[k] = t;
                                    c.rho[k] = if t == LIVE || t == HELD { 0.5 * (own + rho(wr, j)) } else { own };
                                }
                                None => {
                                    c.nb[k] = u32::MAX;
                                    c.ty[k] = if wr.settings.edges == Edges::Void { AIR } else { WALL };
                                    c.rho[k] = own;
                                }
                            }
                        }
                        out.push(c);
                    }
                }
            }
            out
        })
        .collect();
    cells.clear();
    for b in bands {
        cells.extend(b);
    }
    // New here: start from the weight of the liquid over it (top first),
    // not from nothing.
    for c in cells.iter() {
        let i = c.i as usize;
        if w.fp[i].is_nan() {
            let (x, y) = (i % w.w, i / w.w);
            w.fp[i] = match up_of(w, x, y) {
                Some(u) if mat::get(w.mat[u]).kind == Kind::Liquid && w.fp[u].is_finite() => w.fp[u] + rho(w, i) * G,
                _ => 0.0,
            };
        }
    }
}

/// Which body of liquid each cell is in, and each body's surface (open
/// above), highest first. (Down the screen only.)
fn bodies(w: &World, s: &mut Scratch) {
    let n = w.mat.len();
    if s.slot.len() != n {
        s.slot = vec![u32::MAX; n];
    }
    let cells = &mut s.cells;
    for (k, c) in cells.iter().enumerate() {
        s.slot[c.i as usize] = k as u32;
    }
    let parent = &mut s.parent;
    parent.clear();
    parent.extend(0..cells.len() as u32);
    fn find(p: &mut [u32], mut a: u32) -> u32 {
        while p[a as usize] != a {
            p[a as usize] = p[p[a as usize] as usize];
            a = p[a as usize];
        }
        a
    }
    for k in 0..cells.len() {
        for side in [1, 3] {
            let c = &cells[k];
            if c.ty[side] != LIVE {
                continue;
            }
            let j = c.nb[side];
            let kj = s.slot[j as usize];
            if (kj as usize) < cells.len() && cells[kj as usize].i == j {
                let (a, b) = (find(parent, k as u32), find(parent, kj));
                if a != b {
                    parent[a.max(b) as usize] = a.min(b);
                }
            }
        }
    }
    s.tops.clear();
    let vertical = w.settings.gravity == Gravity::Vertical;
    for k in 0..cells.len() {
        let b = find(parent, k as u32);
        cells[k].body = b;
        // (Cells are in rows, top first: each list comes out highest first.)
        if vertical && cells[k].ty[2] == AIR {
            s.tops.entry(b).or_default().0.push(cells[k].i);
        }
    }
    // The span of each body's surface: its top in each column (not a
    // pocket of air down in it).
    s.span.clear();
    let mut seen = std::collections::HashSet::new();
    let ww = w.w as u32;
    for (&b, (list, _)) in &s.tops {
        seen.clear();
        let (mut hi, mut lo) = (u32::MAX, 0);
        for &i in list {
            if seen.insert(i % ww) {
                hi = hi.min(i / ww);
                lo = lo.max(i / ww);
            }
        }
        s.span.insert(b, (hi, lo));
    }
}

/// The cell against gravity from (x, y).
fn up_of(w: &World, x: usize, y: usize) -> Option<usize> {
    let (gx, gy) = w.gravity_at(x, y);
    if gx == 0.0 && gy == 0.0 {
        return None;
    }
    let (dx, dy) = if gx.abs() > gy.abs() { (-gx.signum() as i32, 0) } else { (0, -gy.signum() as i32) };
    w.nb(x, y, dx, dy)
}

/// Cells to a thread at a time.
const CHUNK: usize = 2048;

/// Gravity, and thick liquids slowed; then the velocities onto the faces.
fn forces(w: &mut World, s: &mut Scratch, dt: f32) {
    let wr: &World = w;
    let span = &s.span;
    s.cells
        .par_iter()
        .with_min_len(CHUNK)
        .map(|c| {
            let i = c.i as usize;
            let (x, y) = (i % wr.w, i / wr.w);
            let (gx, gy) = wr.gravity_at(x, y);
            let f = wr.fl[i];
            let (mut u, mut v) = (f[0] + gx * G * dt, f[1] + gy * G * dt);
            // Touching something: slowed, the more the thicker it is (a
            // falling drop of honey falls as fast as one of water).
            if c.ty.iter().any(|&t| t != AIR) {
                let fl = motion::fluidity(wr, i);
                let rate = DAMP + THICK * (1.0 / fl - 1.0).powf(1.3);
                let k = 1.0 / (1.0 + dt * rate);
                u *= k;
                v *= k;
                // A body whose surface is level is at rest: what stirring
                // is left in it (a standing wave it can't act out a cell
                // at a time) dies away soon, and it sleeps.
                if span.get(&c.body).is_some_and(|&(hi, lo)| lo <= hi + 1) {
                    u *= SETTLE;
                    v *= SETTLE;
                }
            }
            let sp = (u * u + v * v).sqrt();
            if sp > VMAX {
                u *= VMAX / sp;
                v *= VMAX / sp;
            }
            [u, v]
        })
        .collect_into_vec(&mut s.vel);
    for (c, v) in s.cells.iter().zip(&s.vel) {
        let f = &mut w.fl[c.i as usize];
        f[0] = v[0];
        f[1] = v[1];
    }
    let fl = &w.fl;
    s.cells.par_iter_mut().with_min_len(CHUNK).for_each(|c| {
        let own = fl[c.i as usize];
        for k in 0..4 {
            let axis = k / 2;
            c.face[k] = match c.ty[k] {
                WALL => 0.0,
                AIR => own[axis],
                _ => 0.5 * (own[axis] + fl[c.nb[k] as usize][axis]),
            };
        }
        c.div = c.face[1] - c.face[0] + c.face[3] - c.face[2];
    });
}

/// The cells in runs down each column and along each row (each next to
/// the one before), for the line sweeps.
fn lines(s: &mut Scratch, width: usize) {
    let cells = &s.cells;
    let slot = &s.slot;
    let listed = |j: u32| -> Option<usize> {
        let k = slot[j as usize] as usize;
        (k < cells.len() && cells[k].i == j).then_some(k)
    };
    for (flat, runs, prev, next) in [(&mut s.col, &mut s.col_runs, 2, 3), (&mut s.row, &mut s.row_runs, 0, 1)] {
        flat.clear();
        runs[0].clear();
        runs[1].clear();
        for (k, c) in cells.iter().enumerate() {
            if c.ty[prev] == LIVE && listed(c.nb[prev]).is_some() {
                continue;
            }
            let start = flat.len();
            let mut at = k;
            loop {
                flat.push(at as u32);
                let cc = &cells[at];
                match (cc.ty[next] == LIVE).then(|| listed(cc.nb[next])).flatten() {
                    Some(n) if flat.len() - start < cells.len() => at = n,
                    _ => break,
                }
            }
            // (Halves: columns of even and odd x, rows of even and odd y.)
            let i = c.i as usize;
            let half = if next == 3 { i % width } else { i / width } % 2;
            runs[half].push((start as u32, (flat.len() - start) as u32));
        }
    }
}

/// Shared scratch for the line solves: each line writes only its own part.
#[derive(Clone, Copy)]
struct Shared(*mut f32);
unsafe impl Send for Shared {}
unsafe impl Sync for Shared {}

/// The pressure that undoes the squeeze. Line sweeps first (each column,
/// then each row, solved whole with its neighbours held: so a deep pool's
/// pressure from top to bottom comes right at once, which point by point
/// takes hundreds of sweeps), then red-black point sweeps, over-relaxed.
/// All from last step's. (Never below nothing: a liquid pulled apart
/// parts.) Lines or cells of one half only read the other half's, so each
/// half runs in parallel.
fn solve(w: &mut World, s: &mut Scratch, dt: f32) {
    use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
    let inv_dt = 1.0 / dt;
    s.red.clear();
    s.black.clear();
    for (k, c) in s.cells.iter().enumerate() {
        if c.red { s.red.push(k as u32) } else { s.black.push(k as u32) }
    }
    lines(s, w.w);
    // (Seen as atomics, so the sweeps may share it: an odd-width world
    // that wraps round has a seam where like halves meet.)
    let fp: &[AtomicU32] = unsafe { std::slice::from_raw_parts(w.fp.as_mut_ptr() as *const AtomicU32, w.fp.len()) };
    let get = |j: usize| {
        let p = f32::from_bits(fp[j].load(Relaxed));
        if p.is_finite() { p } else { 0.0 }
    };
    let cells = &s.cells;
    let n = s.col.len().max(s.row.len());
    s.cp.resize(n, 0.0);
    s.dp.resize(n, 0.0);
    let (cp, dp) = (Shared(s.cp.as_mut_ptr()), Shared(s.dp.as_mut_ptr()));
    // One line (cells flat[start..start + len], each the next along from
    // the one before: through sides `prev` and `next`) solved whole.
    let line = |flat: &[u32], start: usize, len: usize, prev: usize, next: usize| {
        let (cp, dp) = (cp, dp);
        let at = |t: usize| &cells[flat[start + t] as usize];
        for t in 0..len {
            let c = at(t);
            let (mut diag, mut lo, mut hi) = (0.0, 0.0, 0.0);
            let mut rhs = -c.div * inv_dt;
            for k in 0..4 {
                if c.ty[k] == WALL {
                    continue;
                }
                let g = 1.0 / c.rho[k];
                diag += g;
                if k == prev && t > 0 {
                    lo = -g;
                } else if k == next && t + 1 < len {
                    hi = -g;
                } else if c.ty[k] != AIR {
                    rhs += get(c.nb[k] as usize) * g;
                }
            }
            if diag == 0.0 {
                (diag, rhs) = (1.0, get(c.i as usize));
            }
            // Forward (Thomas).
            unsafe {
                let (cprev, dprev) = if t > 0 { (*cp.0.add(start + t - 1), *dp.0.add(start + t - 1)) } else { (0.0, 0.0) };
                let m = diag - lo * cprev;
                *cp.0.add(start + t) = hi / m;
                *dp.0.add(start + t) = (rhs - lo * dprev) / m;
            }
        }
        // Back.
        let mut after = 0.0;
        for t in (0..len).rev() {
            let p = unsafe { *dp.0.add(start + t) - *cp.0.add(start + t) * after };
            after = p;
            fp[at(t).i as usize].store(p.max(0.0).to_bits(), Relaxed);
        }
    };
    for _ in 0..LINE_SWEEPS {
        for (flat, runs, prev, next) in [(&s.col, &s.col_runs, 2, 3), (&s.row, &s.row_runs, 0, 1)] {
            for half in runs {
                half.par_iter().with_min_len(64).for_each(|&(start, len)| line(flat, start as usize, len as usize, prev, next));
            }
        }
    }
    for _ in 0..SWEEPS {
        for half in [&s.red, &s.black] {
            half.par_iter().with_min_len(CHUNK).for_each(|&k| {
                let c = &cells[k as usize];
                let mut ws = 0.0;
                let mut ps = 0.0;
                for k in 0..4 {
                    match c.ty[k] {
                        WALL => {}
                        AIR => ws += 1.0 / c.rho[k],
                        _ => {
                            ws += 1.0 / c.rho[k];
                            ps += get(c.nb[k] as usize) / c.rho[k];
                        }
                    }
                }
                if ws == 0.0 {
                    return;
                }
                let i = c.i as usize;
                let old = get(i);
                let pn = (ps - c.div * inv_dt) / ws;
                fp[i].store((old + OMEGA * (pn - old)).max(0.0).to_bits(), Relaxed);
            });
        }
    }
}

/// The faces after the pressure, and their change onto the cells.
fn transfer(w: &mut World, s: &mut Scratch, dt: f32) {
    let wr: &World = w;
    let span = &s.span;
    s.cells
        .par_iter()
        .with_min_len(CHUNK)
        .map(|c| {
            let i = c.i as usize;
            let p = wr.fp[i];
            let pn = |k: usize| match c.ty[k] {
                LIVE | HELD => wr.fp[c.nb[k] as usize].max(0.0),
                _ => 0.0,
            };
            let mut nf = c.face;
            // Left and up faces: pressure from there to here; right and
            // down: from here to there.
            for k in 0..4 {
                if c.ty[k] == WALL {
                    continue;
                }
                let dp = if k % 2 == 0 { p - pn(k) } else { pn(k) - p };
                nf[k] -= dt / c.rho[k] * dp;
            }
            let way = wr.shade[i] & 1 == 1;
            let f = wr.fl[i];
            let mut out = [0.0; 2];
            for axis in 0..2 {
                let (a, b) = (2 * axis, 2 * axis + 1);
                let new = 0.5 * (nf[a] + nf[b]);
                let old = 0.5 * (c.face[a] + c.face[b]);
                let mut v = 0.95 * (f[axis] + new - old) + 0.05 * new;
                // Pushed out of both sides (a column of water standing
                // free): it goes one way, the stronger or (even) the way it
                // last went, not nowhere as the two would average to.
                // (Sideways only: up and down, gravity decides.)
                if axis == 0 && nf[a] < -PULL && nf[b] > PULL {
                    let right = if (nf[b] + nf[a]).abs() > 0.05 * (nf[b] - nf[a]) { nf[b] + nf[a] > 0.0 } else { way };
                    v = if right { nf[b] } else { nf[a] };
                }
                // Not into a wall.
                if (c.ty[a] == WALL && v < 0.0) || (c.ty[b] == WALL && v > 0.0) {
                    v = 0.0;
                }
                // A cell at rest on the surface (open above, held up) with
                // no more than its own weight on it (pressure counts from the
                // middle of the open cell over it) stays: it can't be any
                // flatter. Pushed by more (a wave), it goes.
                if axis == 0 && c.ty[2] == AIR && c.ty[3] != AIR && f[0].abs() < SLOW && p < 1.5 * G * c.rho[2] {
                    v = 0.0;
                }
                // The surface goes up only where some of it is higher (to
                // come down), and down only where some is lower (to go
                // up): a level surface stays level, not churning in a slow
                // circle it can't act out a cell at a time.
                if axis == 1 && c.ty[2] == AIR && f[1].abs() < SLOW && let Some(&(hi, lo)) = span.get(&c.body) {
                    let row = c.i / wr.w as u32;
                    if v < 0.0 && hi + 2 > row {
                        v = 0.0;
                    }
                    if v > 0.0 && c.ty[3] != AIR && lo < row + 2 {
                        v = 0.0;
                    }
                }
                out[axis] = v.clamp(-VMAX, VMAX);
            }
            out
        })
        .collect_into_vec(&mut s.vel);
    for (c, v) in s.cells.iter().zip(&s.vel) {
        let f = &mut w.fl[c.i as usize];
        f[0] = v[0];
        f[1] = v[1];
    }
}

/// The cells move by their velocities, gaps filled along the flow.
fn travel(w: &mut World, cells: &[Cell], tops: &mut Tops, dt: f32) {
    let frame = w.frame;
    let mut work = 0usize;
    let bottom_first = w.settings.gravity == Gravity::Vertical;
    if bottom_first {
        bubbles(w, cells);
    }
    for idx in 0..cells.len() {
        let c = &cells[if bottom_first { cells.len() - 1 - idx } else { idx }];
        let mut i = c.i as usize;
        if w.moved[i] == frame || mat::get(w.mat[i]).kind != Kind::Liquid || w.body[i] != 0 {
            continue;
        }
        // At rest on something (most of a still pool): only settling.
        let f = w.fl[i];
        if bottom_first && c.i as usize == i && c.ty[3] != AIR && f[0] * f[0] + f[1] * f[1] < VSTOP * VSTOP && f[2].abs() < 1.0 && f[3].abs() < 1.0 {
            if f[2] != 0.0 || f[3] != 0.0 {
                let f = &mut w.fl[i];
                f[2] *= 0.9;
                f[3] *= 0.9;
            }
            // (A different liquid under it, or the same with a different
            // make-up: weaker brine under strong.)
            if c.ty[3] == WALL || c.ty[3] == LIVE && (w.mat[c.nb[3] as usize] != w.mat[i] || w.aux[c.nb[3] as usize] != w.aux[i]) {
                settle(w, i, &mut work);
            }
            continue;
        }
        drop_if_open(w, i);
        {
            let f = &mut w.fl[i];
            let s = (f[0] * f[0] + f[1] * f[1]).sqrt();
            if s < VSTOP {
                f[2] *= 0.9;
                f[3] *= 0.9;
            } else {
                f[2] = (f[2] + f[0] * dt).clamp(-3.0, 3.0);
                f[3] = (f[3] + f[1] * dt).clamp(-3.0, 3.0);
                w.mark(i);
            }
        }
        let mut went = false;
        for _ in 0..3 {
            let f = w.fl[i];
            let (ox, oy) = (f[2], f[3]);
            let sx = if ox >= 1.0 { 1 } else if ox <= -1.0 { -1 } else { 0 };
            let sy = if oy >= 1.0 { 1 } else if oy <= -1.0 { -1 } else { 0 };
            if sx == 0 && sy == 0 {
                break;
            }
            // Diagonally if both are due and it's clear, else the bigger.
            let mut tries = [(sx, sy), (0, 0)];
            if sx != 0 && sy != 0 {
                tries[1] = if ox.abs() > oy.abs() { (sx, 0) } else { (0, sy) };
            }
            let mut stop = true;
            for (dx, dy) in tries {
                if dx == 0 && dy == 0 {
                    continue;
                }
                match step_to(w, i, dx, dy, &mut work, tops, c.body) {
                    Moved::To(j) => {
                        i = j;
                        went = true;
                        stop = false;
                    }
                    Moved::Gone => {
                        went = true;
                    }
                    Moved::Blocked => continue,
                }
                break;
            }
            if stop {
                break;
            }
        }
        if went || mat::get(w.mat[i]).kind != Kind::Liquid {
            continue;
        }
        settle(w, i, &mut work);
    }
}

/// Liquid with gas or space under it drops into it, bottom row first: so
/// a bubble comes up through the liquid the whole way in one step (each
/// cell over it dropping into it in turn), before anything else moves.
fn bubbles(w: &mut World, cells: &[Cell]) {
    let frame = w.frame;
    for c in cells.iter().rev() {
        let i = c.i as usize;
        if w.moved[i] == frame || mat::get(w.mat[i]).kind != Kind::Liquid || w.body[i] != 0 {
            continue;
        }
        let (x, y) = (i % w.w, i / w.w);
        let Some(b) = w.nb(x, y, 0, 1) else { continue };
        if matches!(mat::get(w.mat[b]).kind, Kind::Empty | Kind::Gas) && w.body[b] == 0 {
            w.swap_cells(i, b);
            // (A cell of its way down, if it was going down.)
            let f = &mut w.fl[b];
            f[3] = (f[3] - 1.0).max(-1.0);
        }
    }
}

/// Open below: it drops at once, at least a cell a step (a bubble under
/// it comes up through it; a drop off a ledge falls).
fn drop_if_open(w: &mut World, i: usize) {
    let (x, y) = (i % w.w, i / w.w);
    let (gx, gy) = w.gravity_at(x, y);
    if gx == 0.0 && gy == 0.0 {
        return;
    }
    let (axis, dx, dy) = if gx.abs() > gy.abs() { (0, gx.signum() as i32, 0) } else { (1, 0, gy.signum() as i32) };
    let open = match w.nb(x, y, dx, dy) {
        Some(j) => matches!(mat::get(w.mat[j]).kind, Kind::Empty | Kind::Gas) && w.body[j] == 0,
        None => w.settings.edges == Edges::Void,
    };
    if !open {
        return;
    }
    let s = (dx + dy) as f32;
    let f = &mut w.fl[i];
    if f[axis] * s < FALL {
        f[axis] = FALL * s;
    }
    if f[2 + axis] * s < 0.0 {
        f[2 + axis] = 0.0;
    }
}

enum Moved {
    To(usize),
    Gone,
    Blocked,
}

/// Cell i one cell (dx, dy) along, if it can go.
type Tops = std::collections::HashMap<u32, (Vec<u32>, usize)>;

fn step_to(w: &mut World, i: usize, dx: i32, dy: i32, work: &mut usize, tops: &mut Tops, body: u32) -> Moved {
    let (x, y) = (i % w.w, i / w.w);
    let fell = {
        let (gx, gy) = w.gravity_at(x, y);
        gx * dx as f32 + gy * dy as f32 > 0.5
    };
    let Some(j) = w.nb(x, y, dx, dy) else {
        if w.settings.edges == Edges::Void {
            w.clear_cell(i);
            w.lost += 1;
            fill_gap(w, i, work, fell, None);
            return Moved::Gone;
        }
        stop_axis(w, i, dx, dy);
        return Moved::Blocked;
    };
    let mj = w.mat[j];
    let kj = mat::get(mj).kind;
    if matches!(kj, Kind::Empty | Kind::Gas) && w.body[j] == 0 {
        w.swap_cells(i, j);
        let f = &mut w.fl[j];
        f[2] -= dx as f32;
        f[3] -= dy as f32;
        // (Thrown fast, a splash or a surge's front leaves a gap behind
        // if need be: a crater, a bubble, filled soon after.)
        let fast = {
            let f = w.fl[j];
            f[0] * f[0] + f[1] * f[1] > FAST * FAST
        };
        if !fell && !fast && !fill_or_undo(w, i, j, dx, dy, work, tops, body) {
            return Moved::Blocked;
        }
        if fell || fast {
            fill_gap(w, i, work, fell, None);
        }
        w.moved[j] = w.frame;
        if dx != 0 {
            w.shade[j] = (w.shade[j] & !1) | (dx > 0) as u8;
        }
        return Moved::To(j);
    }
    if let Some(r) = motion::pass(w, i, j, dx, dy) {
        fill_gap(w, i, work, fell, None);
        return match r {
            Some(k) => {
                w.moved[k] = w.frame;
                Moved::Gone
            }
            None => Moved::Gone,
        };
    }
    if kj == Kind::Liquid {
        // Liquid ahead: it waits (it has as good as moved).
        let f = &mut w.fl[i];
        if dx != 0 {
            f[2] = f[2].clamp(-0.99, 0.99);
        }
        if dy != 0 {
            f[3] = f[3].clamp(-0.99, 0.99);
        }
    } else {
        stop_axis(w, i, dx, dy);
    }
    Moved::Blocked
}

fn stop_axis(w: &mut World, i: usize, dx: i32, dy: i32) {
    let f = &mut w.fl[i];
    if dx != 0 {
        f[0] = 0.0;
        f[2] = 0.0;
    }
    if dy != 0 {
        f[1] = 0.0;
        f[3] = 0.0;
    }
}

/// The gap at v filled by the liquid flowing fastest into it, and the gap
/// that leaves by what flows into that, and so on back along the flow.
/// Whether the last gap is open to the space round (the liquid went down
/// there): else the gap is left inside the liquid.
///
/// Left by a cell falling (down, along gravity), it isn't filled from
/// below: that would be a bubble's way, and only flow pushed up (the
/// rising arm of a U-tube) fills from below. `path` (if given) gets each
/// cell pulled, to undo.
fn fill_gap(w: &mut World, mut v: usize, work: &mut usize, fell: bool, mut path: Option<&mut Vec<(u32, u32)>>) -> Option<usize> {
    let frame = w.frame;
    for _ in 0..CHAIN {
        let (x, y) = (v % w.w, v / w.w);
        if *work >= WORK {
            return None;
        }
        let (gx, gy) = w.gravity_at(x, y);
        let mut best = None;
        let mut most = PULL;
        let mut open = false;
        // (If nothing flows in: the liquid over it, else beside it, that
        // hasn't moved yet this step: through a slow corner or along a
        // wall, on towards the surface.)
        let mut spare = None;
        let mut spare_up = -2.0f32;
        for &(dx, dy) in &SIDES {
            let Some(k) = w.nb(x, y, dx, dy) else {
                open |= w.settings.edges == Edges::Void;
                continue;
            };
            let kk = mat::get(w.mat[k]).kind;
            if matches!(kk, Kind::Empty | Kind::Gas) {
                open = true;
            }
            if kk != Kind::Liquid || w.body[k] != 0 {
                continue;
            }
            let down = gx * dx as f32 + gy * dy as f32;
            if fell && down > 0.5 {
                continue;
            }
            // Its velocity towards v (v is at -(dx, dy) from k).
            let f = w.fl[k];
            let into = -(f[0] * dx as f32 + f[1] * dy as f32);
            if into > most {
                most = into;
                best = Some((k, dx, dy));
            }
            if path.is_some() && down < 0.5 && w.moved[k] != frame && -down + 0.01 * into > spare_up {
                spare_up = -down + 0.01 * into;
                spare = Some((k, dx, dy));
            }
        }
        if open && best.is_none() {
            return Some(v);
        }
        let Some((k, dx, dy)) = best.or(spare) else { return None };
        w.swap_cells(k, v);
        let f = &mut w.fl[v];
        f[2] += dx as f32;
        f[3] += dy as f32;
        w.moved[v] = w.frame;
        *work += 1;
        if let Some(p) = path.as_deref_mut() {
            p.push((k as u32, v as u32));
        }
        v = k;
    }
    None
}

thread_local! {
    static PATH: std::cell::RefCell<Vec<(u32, u32)>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Cell i has moved (dx, dy) into the open cell j, not falling: the liquid
/// can't be squeezed, so the gap it leaves must be filled from somewhere
/// open, a surface higher than j (the liquid goes down from there, so
/// water finds its level and no higher). If the chain filling it can't
/// reach one, it all goes back (the cell didn't move).
fn fill_or_undo(w: &mut World, i: usize, j: usize, dx: i32, dy: i32, work: &mut usize, tops: &mut Tops, body: u32) -> bool {
    PATH.with_borrow_mut(|path| {
        path.clear();
        let end = fill_gap(w, i, work, false, Some(path));
        let height = |c: usize| {
            let (gx, gy) = w.gravity_at(j % w.w, j / w.w);
            -(gx * (c % w.w) as f32 + gy * (c / w.w) as f32)
        };
        if end.is_some_and(|e| height(e) > height(j) + 0.5) {
            return true;
        }
        // The chain lost its way (slow flow in a wide body): the gap it got
        // to is filled from the body's highest surface, if that's higher.
        let gap = path.last().map_or(i, |&(k, _)| k as usize);
        if let Some((list, used)) = tops.get_mut(&body) {
            while *used < list.len() {
                let s = list[*used] as usize;
                let (sx, sy) = (s % w.w, s / w.w);
                let still = mat::get(w.mat[s]).kind == Kind::Liquid
                    && w.body[s] == 0
                    && w.moved[s] != w.frame
                    && w.nb(sx, sy, 0, -1).is_some_and(|u| matches!(mat::get(w.mat[u]).kind, Kind::Empty | Kind::Gas));
                if !still {
                    *used += 1;
                    continue;
                }
                if height(s) > height(j) + 0.5 {
                    w.swap_cells(s, gap);
                    w.moved[gap] = w.frame;
                    *used += 1;
                    return true;
                }
                break;
            }
        }
        for &(k, v) in path.iter().rev() {
            let (k, v) = (k as usize, v as usize);
            w.swap_cells(k, v);
            let (ex, ey) = ((k % w.w) as i32 - (v % w.w) as i32, (k / w.w) as i32 - (v / w.w) as i32);
            let f = &mut w.fl[k];
            f[2] -= ex.signum() as f32;
            f[3] -= ey.signum() as f32;
        }
        w.swap_cells(j, i);
        // (It can't go that way: stopped.)
        let f = &mut w.fl[i];
        if dx != 0 {
            f[0] = 0.0;
            f[2] = 0.0;
        }
        if dy != 0 {
            f[1] = 0.0;
            f[3] = 0.0;
        }
        false
    })
}

/// A cell at rest: a heavier liquid sinks through a lighter one under it,
/// and a lone film on a slope runs down it.
fn settle(w: &mut World, i: usize, work: &mut usize) {
    let (x, y) = (i % w.w, i / w.w);
    let (gx, gy) = w.gravity_at(x, y);
    if gx == 0.0 && gy == 0.0 {
        return;
    }
    let d = if w.settings.gravity == Gravity::Vertical { 2 } else { motion::dir_index(gx, gy, w.rng.f32()) };
    let (dx, dy) = motion::DIRS[d];
    let Some(b) = w.nb(x, y, dx, dy) else { return };
    let kb = mat::get(w.mat[b]).kind;
    if kb == Kind::Liquid {
        if w.body[b] == 0 && w.weight(i) > w.weight(b) * 1.02 {
            // (Kept awake till it has sunk.)
            w.mark(i);
            if w.rng.chance(0.5 * motion::fluidity(w, i)) {
                w.swap_cells(i, b);
                w.moved[b] = w.frame;
            }
        }
        return;
    }
    if matches!(kb, Kind::Empty | Kind::Gas) {
        return;
    }
    // On something solid: down a slope, if one side is open below.
    let right = w.rng.coin();
    for s in if right { [1usize, 7] } else { [7, 1] } {
        let (sx, sy) = motion::DIRS[(d + s) % 8];
        if let Some(j) = w.nb(x, y, sx, sy)
            && matches!(mat::get(w.mat[j]).kind, Kind::Empty | Kind::Gas)
            && w.body[j] == 0
            && w.rng.chance(0.5 * motion::fluidity(w, i))
        {
            w.swap_cells(i, j);
            w.moved[j] = w.frame;
            fill_gap(w, i, work, true, None);
            return;
        }
    }
}
