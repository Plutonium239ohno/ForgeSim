//! Falling, pouring and rising: powders fall and pile, liquids fall and
//! spread, vapours rise (or drift with the gas). "Down" is wherever
//! gravity points at that cell: down the screen, towards the middle, or
//! nowhere.

use crate::mat::{self, Flow, Kind};
use crate::world::{Edges, Gravity, World};

/// The 8 neighbour directions, going round.
const DIRS: [(i32, i32); 8] = [(1, 0), (1, 1), (0, 1), (-1, 1), (-1, 0), (-1, -1), (0, -1), (1, -1)];

/// Direction index (0..8) closest to (gx, gy), rounding at random between
/// the two nearest so radial gravity pulls smoothly.
fn dir_index(gx: f32, gy: f32, r: f32) -> usize {
    let a = gy.atan2(gx); // 0 = +x, π/2 = +y (down the screen)
    let s = a / std::f32::consts::FRAC_PI_4;
    let lo = s.floor();
    let k = if r < s - lo { lo + 1.0 } else { lo };
    (k as i32).rem_euclid(8) as usize
}

/// How readily a liquid moves this step.
fn fluidity(m: mat::Mat, t: f32) -> f32 {
    match mat::get(m).flow {
        Flow::Fluid(f) => f,
        // Glass: ~0 at its softening point (1000 K), runny by ~1800 K.
        Flow::Glass => (((t - 1000.0) / 800.0).clamp(0.0, 1.0)).powi(3) * 0.6 + 0.002,
    }
}

fn swap(w: &mut World, a: usize, b: usize) {
    w.swap_cells(a, b);
}

/// Can `m` (weight `wm`) move into cell j? Empty or vapour: yes; a lighter
/// liquid or powder it sinks through: sometimes.
fn can_enter(w: &mut World, m_kind: Kind, wm: f32, j: usize) -> bool {
    let tj = w.mat[j];
    let kj = mat::get(tj).kind;
    match kj {
        Kind::Empty => true,
        Kind::Gas => m_kind != Kind::Gas,
        Kind::Liquid if matches!(m_kind, Kind::Powder | Kind::Liquid) => {
            let wj = w.weight(j);
            wm > wj * 1.02 && w.rng.chance(0.5)
        }
        _ => false,
    }
}

pub fn step(w: &mut World) {
    let (width, height) = (w.w, w.h);
    let n = width * height;
    let frame = w.frame;
    let vertical = w.settings.gravity == Gravity::Vertical;
    let flip = w.rng.coin();
    // Visiting order: bottom row first for vertical gravity (so a column
    // falls together); otherwise a fresh pseudo-random order each frame.
    const PRIMES: [usize; 6] = [7919, 104729, 1299709, 15485863, 32452843, 49979687];
    let stride = PRIMES.iter().copied().find(|p| n % p != 0).unwrap_or(1);
    let start = w.rng.below(n.max(1));
    for k in 0..n {
        let i = if vertical {
            let row = height - 1 - k / width;
            let col = k % width;
            row * width + if flip { width - 1 - col } else { col }
        } else {
            (start + k * stride) % n
        };
        let m = w.mat[i];
        if m == mat::EMPTY || w.moved[i] == frame {
            continue;
        }
        let x = mat::get(m);
        if x.kind == Kind::Solid {
            continue;
        }
        let (cx, cy) = (i % width, i / width);
        let (gx, gy) = w.gravity_at(cx, cy);
        let r = w.rng.f32();
        let moved_to = match x.kind {
            Kind::Powder | Kind::Liquid => {
                if gx == 0.0 && gy == 0.0 {
                    continue;
                }
                // A liquid falls freely; how runny it is only decides how
                // readily it spreads once it lands.
                let runny = x.kind != Kind::Liquid || w.rng.chance(fluidity(m, w.t[i]));
                let wm = w.weight(i);
                fall(w, i, cx, cy, dir_index(gx, gy, r), x.kind, wm, runny)
            }
            // Fire clings to what it's burning: it drifts up slowly.
            Kind::Gas if m == mat::FIRE && !w.rng.chance(0.2) => None,
            Kind::Gas => rise(w, i, cx, cy, gx, gy),
            _ => None,
        };
        if let Some(j) = moved_to {
            w.moved[j] = frame;
        }
    }
}

/// Try to move cell i one step in direction `d` (index). Returns where it
/// went (or None: blocked, or gone out of a void edge).
fn try_move(w: &mut World, i: usize, cx: usize, cy: usize, d: usize, kind: Kind, wm: f32) -> Result<Option<usize>, ()> {
    let (dx, dy) = DIRS[d];
    match w.nb(cx, cy, dx, dy) {
        Some(j) => {
            if can_enter(w, kind, wm, j) {
                swap(w, i, j);
                Ok(Some(j))
            } else {
                Err(())
            }
        }
        None => {
            if w.settings.edges == Edges::Void {
                // Fell out of the world.
                w.clear_cell(i);
                w.lost += 1;
                Ok(None)
            } else {
                Err(())
            }
        }
    }
}

/// Cells a falling grain or drop can drop in one step (free fall).
const FALL: usize = 3;

fn fall(w: &mut World, i: usize, cx: usize, cy: usize, d: usize, kind: Kind, wm: f32, runny: bool) -> Option<usize> {
    // Straight down, several cells while the way is clear.
    if let Ok(r) = try_move(w, i, cx, cy, d, kind, wm) {
        let Some(mut at) = r else { return None };
        for _ in 1..FALL {
            let (ax, ay) = (at % w.w, at / w.w);
            let (dx, dy) = DIRS[d];
            match w.nb(ax, ay, dx, dy) {
                Some(j) if w.mat[j] == mat::EMPTY => {
                    swap(w, at, j);
                    at = j;
                }
                None if w.settings.edges == Edges::Void => {
                    w.clear_cell(at);
                    w.lost += 1;
                    return None;
                }
                _ => break,
            }
        }
        return Some(at);
    }
    if !runny {
        return None;
    }
    // Diagonally down.
    let side = if w.rng.coin() { 1 } else { 7 };
    for s in [side, 8 - side] {
        if let Ok(r) = try_move(w, i, cx, cy, (d + s) % 8, kind, wm) {
            return r;
        }
    }
    if kind != Kind::Liquid {
        return None;
    }
    // Liquids spread sideways, runny ones further.
    let reach = (fluidity(w.mat[i], w.t[i]) * 10.0).round().clamp(1.0, 10.0) as usize;
    let s = if w.rng.coin() { 2 } else { 6 };
    for s in [s, 8 - s] {
        let dd = (d + s) % 8;
        let (dx, dy) = DIRS[dd];
        let mut at = i;
        let (mut ax, mut ay) = (cx, cy);
        let mut went = false;
        for _ in 0..reach {
            match w.nb(ax, ay, dx, dy) {
                Some(j) if mat::get(w.mat[j]).kind == Kind::Empty => {
                    swap(w, at, j);
                    at = j;
                    ax = j % w.w;
                    ay = j / w.w;
                    went = true;
                }
                _ => break,
            }
        }
        if went {
            return Some(at);
        }
    }
    None
}

/// Vapours: carried by the gas, and rising against gravity (being light).
fn rise(w: &mut World, i: usize, cx: usize, cy: usize, gx: f32, gy: f32) -> Option<usize> {
    // Drift with the gas plus buoyancy, plus a jiggle.
    let (u, v) = (w.u[i], w.v[i]);
    let (mut ax, mut ay) = (u * 0.05 - gx * 1.0, v * 0.05 - gy * 1.0);
    ax += (w.rng.f32() - 0.5) * 1.6;
    ay += (w.rng.f32() - 0.5) * 1.6;
    if ax.abs() + ay.abs() < 0.3 {
        return None;
    }
    let r = w.rng.f32();
    let d = dir_index(ax, ay, r);
    for s in [0, 1, 7] {
        let dd = (d + s) % 8;
        let (dx, dy) = DIRS[dd];
        match w.nb(cx, cy, dx, dy) {
            Some(j) if w.mat[j] == mat::EMPTY => {
                swap(w, i, j);
                return Some(j);
            }
            None if w.settings.edges == Edges::Void => {
                w.clear_cell(i);
                w.lost += 1;
                return None;
            }
            _ => {}
        }
    }
    None
}
