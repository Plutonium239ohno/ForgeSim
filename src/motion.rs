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
    // A liquid keeps the way it was flowing (one bit in its shade), so it
    // runs smoothly instead of twitching left and right at random.
    let liquid = kind == Kind::Liquid;
    let right = if liquid { w.shade[i] & 1 == 1 } else { w.rng.coin() };
    let sides = if right { [1usize, 7] } else { [7, 1] };
    // Diagonally down.
    for s in sides {
        if let Ok(r) = try_move(w, i, cx, cy, (d + s) % 8, kind, wm) {
            if liquid && let Some(j) = r {
                set_way(w, j, s == 1);
            }
            return r;
        }
    }
    if !liquid {
        return None;
    }
    // Sideways: towards somewhere lower within reach, or out from under
    // the weight of liquid above. A drop resting on a level surface stays.
    let f = fluidity(w.mat[i], w.t[i]);
    let reach = (f * REACH as f32).round().clamp(1.0, REACH as f32) as usize;
    let speed = (1.0 + f * 3.0).round() as usize;
    let (ux, uy) = DIRS[(d + 4) % 8];
    let above = w.nb(cx, cy, ux, uy).map(|j| mat::get(w.mat[j]).kind);
    let pressed = matches!(above, Some(Kind::Liquid | Kind::Powder));
    // Open to the sky: it can also run in under a roof (a pocket under a
    // ledge or a pump fills), which a covered cell can't (no shuffling).
    let open_above = matches!(above, Some(Kind::Empty | Kind::Gas));
    let covered = |w: &World, x: usize, y: usize| w.nb(x, y, ux, uy).is_some_and(|j| matches!(mat::get(w.mat[j]).kind, Kind::Solid | Kind::Liquid | Kind::Powder));
    let (gdx, gdy) = DIRS[d];
    for first in [true, false] {
        let go_right = right == first;
        let dd = (d + if go_right { 2 } else { 6 }) % 8;
        let (dx, dy) = DIRS[dd];
        // Free cells along that way, and the first with a drop under it.
        let (mut ax, mut ay) = (cx, cy);
        let mut path: [usize; REACH] = [0; REACH];
        let mut free = 0;
        let mut drop = None;
        while free < reach {
            match w.nb(ax, ay, dx, dy) {
                Some(j) if w.mat[j] == mat::EMPTY => {
                    path[free] = j;
                    free += 1;
                    ax = j % w.w;
                    ay = j / w.w;
                    let below = w.nb(ax, ay, gdx, gdy);
                    if below.is_some_and(|b| matches!(mat::get(w.mat[b]).kind, Kind::Empty | Kind::Gas)) || (below.is_none() && w.settings.edges == Edges::Void) || (open_above && covered(w, ax, ay)) {
                        drop = Some(free);
                        break;
                    }
                }
                _ => break,
            }
        }
        let go = match drop {
            Some(k) => k.min(speed),
            None if pressed => free.min(speed),
            None => 0,
        };
        if go > 0 {
            let mut at = i;
            for &j in &path[..go] {
                swap(w, at, j);
                at = j;
            }
            set_way(w, at, go_right);
            return Some(at);
        }
    }
    // Under pressure and boxed in: liquid may be pushed through the pool to
    // a lower open spot (a leak, the other arm of a U-tube).
    if pressed && w.settings.gravity == Gravity::Vertical && w.rng.chance(0.15 * f) {
        push_through(w, i, cx, cy);
    }
    None
}

/// How far along a surface a liquid looks for somewhere lower.
const REACH: usize = 48;

/// Move the top of the liquid column above cell i to an empty cell, lower
/// than that top, found by a short random walk through the same liquid.
fn push_through(w: &mut World, i: usize, cx: usize, cy: usize) {
    let m = w.mat[i];
    // The top of the column.
    let mut top = i;
    let mut ty = cy;
    for _ in 0..96 {
        match w.nb(cx, ty, 0, -1) {
            Some(j) if w.mat[j] == m => {
                top = j;
                ty -= 1;
            }
            _ => break,
        }
    }
    if top == i || w.moved[top] == w.frame {
        return;
    }
    let (mut ax, mut ay) = (cx, cy);
    for _ in 0..40 {
        // Any empty neighbour lower than the top (by 2, so it settles)?
        for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            if let Some(e) = w.nb(ax, ay, dx, dy)
                && w.mat[e] == mat::EMPTY
                && e / w.w >= ty + 2
            {
                swap(w, top, e);
                w.moved[e] = w.frame;
                return;
            }
        }
        // Walk on through the liquid: sideways or down, rarely up.
        let r = w.rng.below(8);
        let (dx, dy) = match r {
            0..=2 => (1, 0),
            3..=5 => (-1, 0),
            6 => (0, 1),
            _ => (0, -1),
        };
        match w.nb(ax, ay, dx, dy) {
            Some(j) if w.mat[j] == m => {
                ax = j % w.w;
                ay = j / w.w;
            }
            _ => {}
        }
    }
}

fn set_way(w: &mut World, i: usize, right: bool) {
    w.shade[i] = (w.shade[i] & !1) | right as u8;
}

/// Vapours: carried along by the gas at its speed, and rising against
/// gravity (being light), with a jiggle.
fn rise(w: &mut World, i: usize, cx: usize, cy: usize, gx: f32, gy: f32) -> Option<usize> {
    // Cells per step: the gas velocity is in cells per second.
    let (u, v) = (w.u[i], w.v[i]);
    // Lighter than the air around it (hot gas is lighter): it rises;
    // heavier (CO₂, propane): it sinks. No air: no buoyancy.
    let air = w.settings.atmosphere.gas().rho;
    // In a small sealed space being squeezed and burnt in (a cylinder) the
    // gas is stirred: vapours mix through it rather than layering.
    let stirred = w.sealed[i] && !w.bodies.is_empty();
    let lift = if stirred {
        0.0
    } else if air > 0.01 {
        let own = mat::get(w.mat[i]).weight * w.settings.ambient / w.t[i].max(1.0);
        0.6 * ((air - own) / air).clamp(-0.8, 1.0)
    } else {
        0.0
    };
    let jig = if stirred { 4.0 } else { 1.2 };
    let mut ax = u / 60.0 - gx * lift + (w.rng.f32() - 0.5) * jig;
    let mut ay = v / 60.0 - gy * lift + (w.rng.f32() - 0.5) * jig;
    let len = (ax * ax + ay * ay).sqrt();
    let n = (len.floor() + if w.rng.chance(len.fract()) { 1.0 } else { 0.0 }).min(6.0) as usize;
    if n == 0 {
        return None;
    }
    ax /= len;
    ay /= len;
    let (mut at, mut x, mut y) = (i, cx, cy);
    let mut went = false;
    for _ in 0..n {
        let d = dir_index(ax, ay, w.rng.f32());
        let mut step = None;
        for s in [0, 1, 7] {
            let (dx, dy) = DIRS[(d + s) % 8];
            match w.nb(x, y, dx, dy) {
                Some(j) if w.mat[j] == mat::EMPTY => {
                    step = Some(j);
                    break;
                }
                None if w.settings.edges == Edges::Void => {
                    w.clear_cell(at);
                    w.lost += 1;
                    return None;
                }
                _ => {}
            }
        }
        let Some(j) = step else { break };
        swap(w, at, j);
        at = j;
        x = j % w.w;
        y = j / w.w;
        went = true;
    }
    if went { Some(at) } else { None }
}
