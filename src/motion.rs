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

/// How readily a liquid moves this step (1: as water, or thinner), from
/// its viscosity at its temperature.
fn fluidity(w: &World, i: usize) -> f32 {
    let (m, t) = (w.mat[i], w.t[i]);
    match mat::get(m).flow {
        Flow::Fluid(f) => f,
        // Glass: ~0 at its softening point (1000 K), runny by ~1800 K.
        Flow::Glass => (((t - 1000.0) / 800.0).clamp(0.0, 1.0)).powi(3) * 0.6 + 0.002,
        Flow::Visc { mu, tref, b } => from_viscosity(mu * (b * (1.0 / t.max(1.0) - 1.0 / tref)).clamp(-30.0, 30.0).exp()),
        Flow::Metal => {
            let (melt, mu) = if m == mat::MOLTEN_ALLOY {
                let a = w.alloys.get(w.aux[i]);
                (a.melt, a.visc)
            } else {
                let x = &mat::METALS[mat::get(m).metal.unwrap_or(0)];
                (x.melt, x.visc)
            };
            // Just above its melting point a metal is a sludge (crystals
            // already forming in it); it thins out over the 15 % of its
            // melting point above that, to its own (water-like) viscosity.
            let s = ((t - melt) / (0.15 * melt)).clamp(0.0, 1.0);
            from_viscosity(mu) * (0.02 + 0.98 * s * s * (3.0 - 2.0 * s))
        }
    }
}

/// Viscosity (mPa·s) to how readily it moves: water (1 mPa·s) and
/// thinner 1, crude oil (10) ~0.45, honey (10 000) ~0.04, tar ~0.02.
fn from_viscosity(mu: f32) -> f32 {
    mu.max(1e-3).powf(-0.35).clamp(0.004, 1.0)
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
            // (May sink through by chance: kept awake.)
            wm > wj * 1.02 && {
                w.mark(j);
                w.rng.chance(0.5)
            }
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
    // Only the awake tiles: bottom row first, each row's awake stretches
    // (or for other gravity, the cells in the fresh order that are awake).
    let spans = w.act.spans.clone();
    // (Walked without listing them: a list of every cell cost more than
    // the walk saved when all was awake.)
    let mut k = 0usize;
    let (mut row, mut si, mut x) = (height, 0usize, 0usize);
    let (mut x0, mut x1) = (0usize, 0usize);
    loop {
        let i = if vertical {
            // The next awake cell: bottom row first, its stretches in order
            // (backwards when flipped).
            if x >= x1 - x0 {
                let mut found = false;
                while !found {
                    let sp = if row < height { &spans[row / crate::world::TILE] } else { &spans[0] };
                    if row < height && si < sp.len() {
                        let s = if flip { sp[sp.len() - 1 - si] } else { sp[si] };
                        x0 = s.0;
                        x1 = s.1;
                        si += 1;
                        x = 0;
                        found = x1 > x0;
                    } else {
                        if row == 0 {
                            break;
                        }
                        row -= 1;
                        si = 0;
                    }
                }
                if !found {
                    break;
                }
            }
            let col = if flip { x1 - 1 - x } else { x0 + x };
            x += 1;
            row * width + col
        } else {
            if k >= n {
                break;
            }
            let i = (start + k * stride) % n;
            k += 1;
            if !w.awake_at(i) {
                continue;
            }
            i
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
                let runny = x.kind != Kind::Liquid || {
                    let f = fluidity(w, i);
                    w.rng.chance(f)
                };
                let wm = w.weight(i);
                fall(w, i, cx, cy, dir_index(gx, gy, r), x.kind, wm, runny)
            }
            // Fire clings to what it's burning: it drifts up slowly.
            // (A vapour drifts and jiggles: always awake.)
            Kind::Gas if m == mat::FIRE && !w.rng.chance(0.2) => {
                w.mark(i);
                None
            }
            Kind::Gas => {
                w.mark(i);
                rise(w, i, cx, cy, gx, gy)
            }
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
            } else if let Some(r) = pass(w, i, j, dx, dy) {
                Ok(r)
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
        // (It may yet run this way next step, if there's room.)
        if [1usize, 7, 2, 6].iter().any(|&s| {
            let (dx, dy) = DIRS[(d + s) % 8];
            w.nb(cx, cy, dx, dy).is_some_and(|j| matches!(mat::get(w.mat[j]).kind, Kind::Empty | Kind::Gas))
        }) {
            w.mark(i);
        }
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
    let f = fluidity(w, i);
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
                // Right beside it, something it can pass through (a
                // filter, a drain, a fan).
                Some(j) if free == 0 && gate(w.mat[j]) => {
                    if let Some(r) = pass(w, i, j, dx, dy) {
                        if let Some(k) = r {
                            set_way(w, k, go_right);
                        }
                        return r;
                    }
                    break;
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
    // A surface with nowhere to run: if the liquid under it reaches an open
    // spot lower down (the other arm of a U-tube, a lower tank through a
    // pipe), the pressure pushes it up there: water finds its level.
    if open_above && w.settings.gravity == Gravity::Vertical && w.rng.chance(0.5 * f) {
        return find_level(w, i, cx, cy);
    }
    None
}

/// Cells one search may look through, and all searches in a step.
const LEVEL_LOOK: usize = 3000;
const LEVEL_STEP: usize = 40_000;

struct Level {
    /// The search each cell was last seen in.
    seen: Vec<u32>,
    search: u32,
    queue: Vec<u32>,
    frame: u64,
    used: usize,
    /// Searches that failed this step (their number, and the row they
    /// started from): from the same pool, no lower start can do better.
    failed: Vec<(u32, usize)>,
}

thread_local! {
    static LEVEL: std::cell::RefCell<Level> = const { std::cell::RefCell::new(Level { seen: Vec::new(), search: 0, queue: Vec::new(), frame: u64::MAX, used: 0, failed: Vec::new() }) };
}

/// The surface cell i goes to the nearest open spot at least two rows
/// lower that the same liquid touches, found by a breadth-first search
/// through it (cut short in a big pool: a level one has no such spot).
fn find_level(w: &mut World, i: usize, cx: usize, cy: usize) -> Option<usize> {
    let _ = cx;
    let m = w.mat[i];
    let n = w.mat.len();
    let found = LEVEL.with_borrow_mut(|l| {
        if l.frame != w.frame as u64 {
            l.frame = w.frame as u64;
            l.used = 0;
            l.failed.clear();
        }
        if l.used >= LEVEL_STEP {
            return None;
        }
        if l.seen.len() != n {
            l.seen = vec![0; n];
            l.search = 0;
            l.failed.clear();
        }
        if l.failed.iter().any(|&(f, row)| l.seen[i] == f && cy >= row) {
            return None;
        }
        l.search = l.search.wrapping_add(1);
        if l.search == 0 {
            l.seen.fill(0);
            l.search = 1;
            l.failed.clear();
        }
        let s = l.search;
        l.queue.clear();
        l.queue.push(i as u32);
        l.seen[i] = s;
        let mut head = 0;
        while head < l.queue.len() && head < LEVEL_LOOK {
            let c = l.queue[head] as usize;
            head += 1;
            let (x, y) = (c % w.w, c / w.w);
            for (dx, dy) in [(0, 1), (1, 0), (-1, 0), (0, -1)] {
                let Some(j) = w.nb(x, y, dx, dy) else { continue };
                if l.seen[j] == s {
                    continue;
                }
                l.seen[j] = s;
                let mj = w.mat[j];
                if mj == m {
                    l.queue.push(j as u32);
                } else if mj == mat::EMPTY && j / w.w >= cy + 2 {
                    l.used += head;
                    return Some(j);
                }
            }
        }
        l.used += head;
        l.failed.push((s, cy));
        None
    })?;
    swap(w, i, found);
    w.mark(i);
    w.mark(found);
    Some(found)
}

/// How far along a surface a liquid looks for somewhere lower.
const REACH: usize = 48;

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
        let mut through = None;
        for s in [0, 1, 7] {
            let (dx, dy) = DIRS[(d + s) % 8];
            match w.nb(x, y, dx, dy) {
                Some(j) if w.mat[j] == mat::EMPTY => {
                    step = Some(j);
                    break;
                }
                Some(j) if s == 0 && gate(w.mat[j]) => through = Some((j, dx, dy)),
                None if w.settings.edges == Edges::Void => {
                    w.clear_cell(at);
                    w.lost += 1;
                    return None;
                }
                _ => {}
            }
        }
        let Some(j) = step else {
            // Nowhere free: through a filter, drain or fan ahead?
            if let Some((j, dx, dy)) = through
                && let Some(r) = pass(w, at, j, dx, dy)
            {
                return r;
            }
            break;
        };
        swap(w, at, j);
        at = j;
        x = j % w.w;
        y = j / w.w;
        went = true;
    }
    if went { Some(at) } else { None }
}

/// Things a moving grain, drop or vapour may pass through (some of them,
/// some of the time: see `pass`).
fn gate(m: mat::Mat) -> bool {
    matches!(m, mat::DRAIN | mat::PORT | mat::FAN | mat::TURBINE | mat::VALVE_OPEN | mat::CHECK_VALVE | mat::CHECK_OPEN) || mat::is_filter(m)
}

/// How far past a fan what it throws can fly, per fan cell it crossed.
const THROW: usize = 2;

/// Cell i's grain, drop or vapour, moving (dx, dy) into cell j: does it
/// pass through? A drain deletes it; a fan throws it out of its front
/// (further the deeper the fan); a filter that lets it through, an open
/// valve, a turbine (vapour and drops) or a one-way valve the way it
/// points puts it in the first free cell past (however thick). None: it doesn't (j is a wall to it).
/// Some(None): it's gone. Some(Some(k)): it's now at k.
pub fn pass(w: &mut World, i: usize, j: usize, dx: i32, dy: i32) -> Option<Option<usize>> {
    let g = w.mat[j];
    let m = w.mat[i];
    if !gate(g) || m == mat::FIRE || crate::devices::is_device(m) {
        return None;
    }
    let off = w.aux[j] & crate::signals::OFF != 0;
    let kind = mat::get(m).kind;
    match g {
        mat::DRAIN if !off => {
            w.clear_cell(i);
            // The space it leaves: empty (the gas around flows in).
            if w.slice == 0 {
                w.gd[i] = 0.0;
                w.pr[i] = 0.0;
                w.soot[i] = 0.0;
            }
            w.drained += 1;
            Some(None)
        }
        mat::DRAIN => None,
        mat::PORT if !off => {
            // Through to the same place on another layer, if there's room.
            let to = (w.aux[j] & 3) as u8;
            if to == w.slice || to as usize > w.layers.len() || w.mat_in(to, j) != mat::EMPTY || w.body_in(to, j) != 0 {
                return None;
            }
            w.send(i, to, j);
            Some(None)
        }
        mat::PORT => None,
        mat::FAN if !off => {
            let (fx, fy) = crate::devices::DIRS[(w.aux[j] & 3) as usize];
            let (mut x, mut y) = (j % w.w, j / w.w);
            let mut depth = 1;
            // Through the fan, the way it blows.
            loop {
                let k = w.nb(x, y, fx, fy)?;
                if w.mat[k] != mat::FAN {
                    break;
                }
                (x, y) = (k % w.w, k / w.w);
                depth += 1;
                if depth > 256 {
                    return None;
                }
            }
            // Out and on, as far as it flies.
            let mut to = None;
            for _ in 0..(depth * THROW).clamp(1, 16) {
                match w.nb(x, y, fx, fy) {
                    Some(k) if w.mat[k] == mat::EMPTY && k != i => {
                        to = Some(k);
                        (x, y) = (k % w.w, k / w.w);
                    }
                    _ => break,
                }
            }
            let k = to?;
            swap(w, i, k);
            Some(Some(k))
        }
        mat::FAN => None,
        _ => {
            let ok = match g {
                mat::VALVE_OPEN => true,
                // (Vapour and drops go through a turbine as its gas does;
                // stopped, fuel and steam piled up against it.)
                mat::TURBINE => matches!(kind, Kind::Gas | Kind::Liquid),
                mat::CHECK_VALVE | mat::CHECK_OPEN => {
                    let (cx, cy) = crate::devices::DIRS[(w.aux[j] & 3) as usize];
                    dx * cx + dy * cy > 0
                }
                f => {
                    if f == mat::ONLY_FILTER && w.aux[j] == 0 && matches!(kind, Kind::Liquid | Kind::Powder | Kind::Gas) {
                        learn(w, j, m);
                    }
                    mat::filter_passes(f, w.aux[j], m, w.t[i])
                }
            };
            if !ok {
                return None;
            }
            let same = |a: mat::Mat| a == g || (matches!(g, mat::CHECK_VALVE | mat::CHECK_OPEN) && matches!(a, mat::CHECK_VALVE | mat::CHECK_OPEN));
            let (mut x, mut y) = (j % w.w, j / w.w);
            for _ in 0..256 {
                let k = w.nb(x, y, dx, dy)?;
                if same(w.mat[k]) {
                    (x, y) = (k % w.w, k / w.w);
                    continue;
                }
                let kk = mat::get(w.mat[k]).kind;
                if w.mat[k] == mat::EMPTY || (kk == Kind::Gas && kind != Kind::Gas && w.mat[k] != mat::FIRE) {
                    swap(w, i, k);
                    return Some(Some(k));
                }
                return None;
            }
            None
        }
    }
}

/// A picky filter that hasn't picked yet takes `m`: it and every picky
/// filter cell joined to it that hasn't picked either.
fn learn(w: &mut World, j: usize, m: mat::Mat) {
    let mut stack = vec![j];
    w.aux[j] = m as u16;
    let mut n = 0;
    while let Some(c) = stack.pop() {
        n += 1;
        if n > 1 << 16 {
            break;
        }
        let (x, y) = (c % w.w, c / w.w);
        for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            if let Some(k) = w.nb(x, y, dx, dy)
                && w.mat[k] == mat::ONLY_FILTER
                && w.aux[k] == 0
            {
                w.aux[k] = m as u16;
                stack.push(k);
            }
        }
    }
}

