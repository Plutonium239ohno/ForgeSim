//! Moving solid objects: rigid bodies made of cells, with axles.
//!
//! A body is a set of cells (each its own material and temperature) with a
//! position, an angle and their rates of change. Every step it is lifted
//! out of the grid, moved, and stamped back in at its new pose (sampled
//! from its own layout, so its shape never wears away). While it sits in
//! the grid its cells are ordinary cells: they conduct heat, melt, burn or
//! shatter, and a cell that does is no longer part of the body.
//!
//! Forces: gravity, and the pressure of the gas on its faces. The gas in a
//! sealed space has a real pressure (ideal gas: the amount of gas in it,
//! its temperature, the room it has), so a fire in a closed cylinder drives
//! a piston; a body moving into gas squeezes it (and warms it), moving out
//! lets it expand (and cool).
//!
//! Motion is solved with position-based dynamics (XPBD) in substeps:
//! contacts with the world and other bodies, and axles (pin joints, to the
//! world or between two bodies; a motor axle drives a turning speed).

use crate::mat::{self, DX, EMPTY, FACE, Kind, Mat, VOL};
use crate::world::{Edges, World};

/// One atmosphere (Pa).
pub const ATM: f32 = 101_325.0;
/// Substeps per step: as many as keep every point of every body moving
/// less than MAX_STEP cells in each (within these limits).
const MIN_SUBSTEPS: usize = 8;
const MAX_SUBSTEPS: usize = 48;
/// Fastest a point of a body may move in one substep (cells): beyond this
/// contacts would be missed.
const MAX_STEP: f32 = 0.45;
/// Sliding friction at contacts.
const FRICTION: f32 = 0.5;
/// A piston's seal rubbing on its cylinder: a drag that slows it by
/// SEAL_GRIP (cells/s², about a tenth of g) whichever way it slides, and
/// holds it if nothing pushes harder; and a little that grows with speed
/// (1/s). So a piston settles on a cushion of gas instead of bouncing on it
/// for ever, without costing an engine much.
const SEAL_GRIP: f32 = 0.1 * 9.81 / DX;
const SEAL: f32 = 1.0;
/// An axle's friction: as from a pin a cell across, pressed by the weight
/// it carries, with this much friction (μ).
const AXLE_GRIP: f32 = 0.2;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct V2 {
    pub x: f32,
    pub y: f32,
}

pub const fn v2(x: f32, y: f32) -> V2 {
    V2 { x, y }
}

impl V2 {
    pub fn add(self, o: V2) -> V2 {
        v2(self.x + o.x, self.y + o.y)
    }
    pub fn sub(self, o: V2) -> V2 {
        v2(self.x - o.x, self.y - o.y)
    }
    pub fn mul(self, k: f32) -> V2 {
        v2(self.x * k, self.y * k)
    }
    pub fn dot(self, o: V2) -> f32 {
        self.x * o.x + self.y * o.y
    }
    pub fn cross(self, o: V2) -> f32 {
        self.x * o.y - self.y * o.x
    }
    pub fn len(self) -> f32 {
        self.dot(self).sqrt()
    }
    pub fn rot(self, a: f32) -> V2 {
        let (s, c) = a.sin_cos();
        v2(self.x * c - self.y * s, self.x * s + self.y * c)
    }
}

/// One cell of a body, at (ix, iy) in its own layout.
#[derive(Clone, Debug)]
pub struct BCell {
    pub ix: i32,
    pub iy: i32,
    pub mat: Mat,
    pub t: f32,
    pub latent: f32,
    pub fuel: f32,
    pub aux: u16,
}

#[derive(Clone, Debug)]
pub struct Body {
    pub id: u16,
    pub cells: Vec<BCell>,
    lw: i32,
    lh: i32,
    /// Layout: index into `cells` (−1: none).
    grid: Vec<i32>,
    /// Centre of mass in layout coordinates.
    pub com: V2,
    /// kg, and kg·cell² about the centre of mass.
    pub mass: f32,
    pub inertia: f32,
    /// Where the centre of mass is (cells), the angle (rad, clockwise on
    /// screen), and their rates (cells/s, rad/s).
    pub pos: V2,
    pub angle: f32,
    pub vel: V2,
    pub omega: f32,
    prev_pos: V2,
    prev_angle: f32,
    /// Cells with an open side (where contacts are looked for).
    boundary: Vec<u32>,
    /// Grid cells it covers now, and which of its cells is in each.
    pub stamped: Vec<(u32, u32)>,
    force: V2,
    torque: f32,
    drag: f32,
    /// Slides but never turns (a piston, a slide)...
    pub upright: bool,
    /// ...along this line (radians from straight down: 0 up and down,
    /// π/2 across).
    pub slide: f32,
    /// The layer it's on (0: the world): it meets only what's on it.
    pub layer: u8,
    /// Sealed gas spaces it borders: (space, push per pascal (m², summed
    /// over its faces), turning per pascal (m³)).
    gas: Vec<(u32, V2, f32)>,
}

/// An axle: a pin through body `a` at layout point `la`, holding it to the
/// world point `lb` (b = 0) or to body b's layout point `lb`.
#[derive(Clone, Debug)]
pub struct Joint {
    pub a: u16,
    pub b: u16,
    pub la: V2,
    pub lb: V2,
    /// A motor: turns `a` (relative to b) at this speed (rad/s).
    pub motor: Option<f32>,
}

#[derive(Clone, Debug, Default)]
pub struct Bodies {
    pub list: Vec<Body>,
    pub joints: Vec<Joint>,
    next: u16,
    /// Sealed gas spaces this step, by label: pressure (atm) and volume
    /// (m³); volume 0 for open ones.
    pub regions: Vec<(f32, f32)>,
    /// Held with the mouse. Not saved.
    pub grab: Option<Grab>,
    /// Some cells were marked sealed last step.
    pub had_sealed: bool,
    /// This step's gas shoved aside into the open air by bodies: the cell
    /// it went into, how much, and the cell's temperature before.
    shoved: Vec<(u32, f32, f32)>,
    /// Scratch for `even_out`: marks (at `even_tick`: in reach; +1: in a
    /// pocket done; +2: room left behind) and the step count from the
    /// body.
    even_mark: Vec<u32>,
    even_depth: Vec<u16>,
    even_tick: u32,
    /// The open air's push given each body at the end of the last go
    /// (`open_push`), and the gas it came from: paid for by that gas as
    /// the body moves on it (`pay_open`).
    pushed: Vec<(u16, V2, f32, Vec<u32>)>,
    /// Cells `pressure` labelled last time, cells it sealed, and cells
    /// sealed since (room a body left in a sealed space): what it clears
    /// next time, rather than the whole world (it runs several times a
    /// step for a fast engine).
    labelled: Vec<u32>,
    sealed_cells: Vec<u32>,
    stray_sealed: Vec<u32>,
    /// By label: a closed pocket too small to hold sealed (the gap beside
    /// a piston). It keeps the gas it has: room a body leaves in it isn't
    /// filled from the air around.
    pockets: Vec<bool>,
}

/// A body held with the mouse: its layout point `at` is carried to world
/// point `to` (cells), the body turned to `angle`; one on an axle only
/// has `at` pulled towards `to` (so it turns on the axle).
#[derive(Clone, Copy, Debug)]
pub struct Grab {
    pub id: u16,
    pub at: V2,
    pub to: V2,
    pub angle: f32,
}

impl Body {
    /// Layout point → world (cells).
    pub fn to_world(&self, q: V2) -> V2 {
        self.pos.add(q.sub(self.com).rot(self.angle))
    }

    /// World point (cells) → layout.
    pub fn to_local(&self, p: V2) -> V2 {
        p.sub(self.pos).rot(-self.angle).add(self.com)
    }

    fn to_world_at(&self, q: V2, pos: V2, angle: f32) -> V2 {
        pos.add(q.sub(self.com).rot(angle))
    }

    fn cell_at(&self, ix: i32, iy: i32) -> Option<usize> {
        if ix < 0 || iy < 0 || ix >= self.lw || iy >= self.lh {
            return None;
        }
        let k = self.grid[(iy * self.lw + ix) as usize];
        (k >= 0).then_some(k as usize)
    }

    /// Recompute the layout, mass, centre of mass, inertia and outline
    /// (after cells were added or lost), keeping it where it is.
    fn rebuild(&mut self) {
        self.lw = self.cells.iter().map(|c| c.ix + 1).max().unwrap_or(1);
        self.lh = self.cells.iter().map(|c| c.iy + 1).max().unwrap_or(1);
        self.grid = vec![-1; (self.lw * self.lh) as usize];
        for (k, c) in self.cells.iter().enumerate() {
            self.grid[(c.iy * self.lw + c.ix) as usize] = k as i32;
        }
        let mut m = 0.0;
        let mut s = v2(0.0, 0.0);
        for c in &self.cells {
            let mk = mat::mass(c.mat);
            m += mk;
            s = s.add(v2(c.ix as f32 + 0.5, c.iy as f32 + 0.5).mul(mk));
        }
        let com = if m > 0.0 { s.mul(1.0 / m) } else { self.com };
        // Keep the body where it is while its centre of mass shifts.
        if self.mass > 0.0 {
            self.pos = self.to_world(com);
        }
        self.com = com;
        self.mass = m.max(1e-9);
        let mut i = 0.0;
        for c in &self.cells {
            let r = v2(c.ix as f32 + 0.5, c.iy as f32 + 0.5).sub(com);
            i += mat::mass(c.mat) * (r.dot(r) + 1.0 / 6.0);
        }
        self.inertia = i.max(1e-9);
        self.boundary = (0..self.cells.len() as u32)
            .filter(|&k| {
                let c = &self.cells[k as usize];
                [(1, 0), (-1, 0), (0, 1), (0, -1)]
                    .iter()
                    .any(|&(dx, dy)| self.cell_at(c.ix + dx, c.iy + dy).is_none())
            })
            .collect();
    }

    /// How far it is from where its cells were stamped on the grid (cells):
    /// a body not turned lands on whole cells, up to half a cell from
    /// where it really is. (Turned, its cells land every which way: none.)
    fn stamp_offset(&self) -> V2 {
        if self.angle.abs() > 1e-3 {
            return v2(0.0, 0.0);
        }
        let s = self.pos.sub(self.com);
        v2(s.x - s.x.round(), s.y - s.y.round())
    }

    /// The farthest a cell centre is from the centre of mass (cells).
    fn reach(&self) -> f32 {
        self.cells
            .iter()
            .map(|c| v2(c.ix as f32 + 0.5, c.iy as f32 + 0.5).sub(self.com).len())
            .fold(0.0, f32::max)
            + 0.71
    }

    /// Its layout's size (cells): `cells` sit in 0..w × 0..h.
    pub fn size(&self) -> (i32, i32) {
        (self.lw, self.lh)
    }

    /// Turning speed in revolutions per minute.
    pub fn rpm(&self) -> f32 {
        self.omega * 60.0 / std::f32::consts::TAU
    }
}

impl Bodies {
    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }

    pub fn get(&self, id: u16) -> Option<&Body> {
        self.list.iter().find(|b| b.id == id)
    }

    /// World position of a joint's pin on body a and where it should be.
    pub fn joint_points(&self, j: &Joint) -> Option<(V2, V2)> {
        let a = self.get(j.a)?;
        let pa = a.to_world(j.la);
        let pb = if j.b == 0 {
            j.lb
        } else {
            self.get(j.b)?.to_world(j.lb)
        };
        Some((pa, pb))
    }
}

/// Can a body's cell go here? Solid cells that aren't parts of bodies.
fn is_solid_static(w: &World, i: usize) -> bool {
    w.body[i] == 0 && w.mat[i] != EMPTY && matches!(mat::get(w.mat[i]).kind, Kind::Solid)
}

/// A fixed solid cell on a layer.
fn static_on(w: &World, layer: u8, i: usize) -> bool {
    if layer == 0 {
        is_solid_static(w, i)
    } else {
        let l = &w.layers[layer as usize - 1];
        l.body[i] == 0 && l.mat[i] != EMPTY
    }
}

fn set_body(w: &mut World, layer: u8, i: usize, id: u16) {
    if layer == 0 {
        w.body[i] = id;
    } else {
        w.layers[layer as usize - 1].body[i] = id;
    }
}

fn gas_open(m: Mat) -> bool {
    mat::gas_open(m)
}

/// How far (cells) the gas beyond a liquid or a powder lying on a body
/// is looked for.
const THROUGH: i32 = 24;

/// The gas a body's face at cell j (outward along dx, dy) meets: j itself
/// if it's gas, or the gas beyond a layer of liquid or powder lying on the
/// face (it can't be squeezed: it passes the push on, and the room the
/// body makes or takes). (Seen past only as gas, fuel poured onto a
/// piston's crown hid the cylinder from it: the charge was taken for open
/// air, squeezed without warming and let out cooling, colder every turn.)
fn gas_beyond(w: &World, j: usize, dx: i32, dy: i32) -> Option<usize> {
    let mut k = j;
    for _ in 0..THROUGH {
        if w.body[k] != 0 {
            return None;
        }
        let m = w.mat[k];
        if gas_open(m) {
            return Some(k);
        }
        if !matches!(mat::get(m).kind, Kind::Liquid | Kind::Powder) {
            return None;
        }
        k = w.nb(k % w.w, k / w.w, dx, dy)?;
    }
    None
}

/// Gas spaces smaller than this (cells) aren't held sealed.
const SEALED_MIN: usize = 40;

/// The biggest gas space that can be sealed (cells): any bigger is the
/// room around.
const SEALED_MAX: usize = 15_000;

pub use crate::world::VAPOUR_GAS;

/// Make a body of these grid cells (the solid ones that aren't in a body
/// yet). Returns its id.
pub fn make(w: &mut World, cells: &[usize]) -> Option<u16> {
    let layer = w.edit;
    let cells: Vec<usize> = cells
        .iter()
        .copied()
        .filter(|&i| static_on(w, layer, i) && mat::get(w.mat_on(layer, i)).device.is_none())
        .collect();
    if cells.is_empty() {
        return None;
    }
    let x0 = cells.iter().map(|&i| i % w.w).min().unwrap();
    let y0 = cells.iter().map(|&i| i / w.w).min().unwrap();
    let bodies = &mut w.bodies;
    bodies.next = bodies.next.wrapping_add(1).max(1);
    while bodies.list.iter().any(|b| b.id == bodies.next) {
        bodies.next = bodies.next.wrapping_add(1).max(1);
    }
    let id = bodies.next;
    let mut b = Body {
        id,
        cells: Vec::with_capacity(cells.len()),
        lw: 1,
        lh: 1,
        grid: Vec::new(),
        com: v2(0.0, 0.0),
        mass: 0.0,
        inertia: 0.0,
        pos: v2(0.0, 0.0),
        angle: 0.0,
        vel: v2(0.0, 0.0),
        omega: 0.0,
        prev_pos: v2(0.0, 0.0),
        prev_angle: 0.0,
        boundary: Vec::new(),
        stamped: Vec::new(),
        force: v2(0.0, 0.0),
        torque: 0.0,
        drag: 0.0,
        upright: false,
        slide: 0.0,
        layer,
        gas: Vec::new(),
    };
    for &i in &cells {
        let (m, t, latent, fuel, aux) = if layer == 0 {
            (w.mat[i], w.t[i], w.latent[i], w.fuel[i], w.aux[i])
        } else {
            let l = &w.layers[layer as usize - 1];
            (l.mat[i], l.t[i], 0.0, 1.0, l.aux[i])
        };
        b.cells.push(BCell {
            ix: (i % w.w - x0) as i32,
            iy: (i / w.w - y0) as i32,
            mat: m,
            t,
            latent,
            fuel,
            aux,
        });
    }
    b.rebuild();
    b.pos = v2(x0 as f32 + b.com.x, y0 as f32 + b.com.y);
    b.prev_pos = b.pos;
    for (k, &i) in cells.iter().enumerate() {
        set_body(w, layer, i, id);
        b.stamped.push((i as u32, k as u32));
    }
    w.bodies.list.push(b);
    Some(id)
}

/// The biggest piece `piece` will pick up (cells).
pub const PIECE_MAX: usize = 8000;

/// The solid piece at cell i that could be made to move: the fixed solid
/// cells of the same material joined to it. Err: why it can't (not a
/// solid, or joined to the edge or to too much).
pub fn piece(w: &World, i: usize) -> Result<Vec<usize>, &'static str> {
    let l = w.edit;
    let m = w.mat_on(l, i);
    if !static_on(w, l, i) || mat::get(m).device.is_some() {
        return Err(if w.body_on(l, i) != 0 { "already moving" } else { "not a solid" });
    }
    let mut seen = vec![i];
    let mut stack = vec![i];
    let mut mark = std::collections::HashSet::from([i]);
    while let Some(c) = stack.pop() {
        let (x, y) = (c % w.w, c / w.w);
        if x == 0 || y == 0 || x + 1 == w.w || y + 1 == w.h {
            return Err("joined to the edge");
        }
        for (dx, dy) in [(1i32, 0i32), (-1, 0), (0, 1), (0, -1)] {
            let Some(j) = w.nb(x, y, dx, dy) else { continue };
            if w.mat_on(l, j) == m && w.body_on(l, j) == 0 && mark.insert(j) {
                if seen.len() >= PIECE_MAX {
                    return Err("too big");
                }
                seen.push(j);
                stack.push(j);
            }
        }
    }
    Ok(seen)
}

/// The motor axle nearest world point p, within r cells (index into
/// `joints`).
pub fn motor_near(w: &World, p: V2, r: f32) -> Option<usize> {
    near(w, p, r, true)
}

/// The axle (or motor) nearest world point p, within r cells.
pub fn axle_near(w: &World, p: V2, r: f32) -> Option<usize> {
    near(w, p, r, false)
}

fn near(w: &World, p: V2, r: f32, motors: bool) -> Option<usize> {
    w.bodies
        .joints
        .iter()
        .enumerate()
        .filter(|(_, j)| !motors || j.motor.is_some())
        .filter_map(|(k, j)| Some((k, w.bodies.joint_points(j)?.0.sub(p).len())))
        .filter(|&(_, d)| d <= r)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(k, _)| k)
}

/// Put an axle at world point p (cells): through the one or two bodies
/// there. One: held to the world there; two: pinned together. Returns how
/// many bodies it went through.
pub fn add_axle(w: &mut World, p: V2, motor: Option<f32>) -> usize {
    // Bodies with a cell within 1.5 cells of p.
    let mut found: Vec<u16> = Vec::new();
    let r = 2i32;
    let (cx, cy) = (p.x.floor() as i32, p.y.floor() as i32);
    for dy in -r..=r {
        for dx in -r..=r {
            let (x, y) = (cx + dx, cy + dy);
            if x < 0 || y < 0 || x >= w.w as i32 || y >= w.h as i32 {
                continue;
            }
            let c = v2(x as f32 + 0.5, y as f32 + 0.5).sub(p);
            if c.len() > 1.6 {
                continue;
            }
            for l in 0..crate::world::LAYERS as u8 {
                let b = w.body_on(l, w.idx(x as usize, y as usize));
                if b != 0 && !found.contains(&b) {
                    found.push(b);
                }
            }
        }
    }
    // On the layer being edited first, then nearest first.
    found.sort_by(|&a, &b| {
        let d = |id: u16| w.bodies.get(id).map_or((true, f32::MAX), |x| (x.layer != w.edit, x.pos.sub(p).len()));
        let (da, db) = (d(a), d(b));
        da.0.cmp(&db.0).then(da.1.total_cmp(&db.1))
    });
    match found.len() {
        0 => 0,
        1 => {
            let a = w.bodies.get(found[0]).unwrap();
            let la = a.to_local(p);
            w.bodies.joints.push(Joint {
                a: found[0],
                b: 0,
                la,
                lb: p,
                motor,
            });
            1
        }
        _ => {
            let (a, b) = (
                w.bodies.get(found[0]).unwrap(),
                w.bodies.get(found[1]).unwrap(),
            );
            let (la, lb) = (a.to_local(p), b.to_local(p));
            w.bodies.joints.push(Joint {
                a: found[0],
                b: found[1],
                la,
                lb,
                motor,
            });
            2
        }
    }
}

/// Remove axles within r cells of p. Returns how many.
pub fn remove_axles(w: &mut World, p: V2, r: f32) -> usize {
    let before = w.bodies.joints.len();
    let keep: Vec<Joint> = w
        .bodies
        .joints
        .iter()
        .filter(|j| {
            w.bodies
                .joint_points(j)
                .is_none_or(|(pa, _)| pa.sub(p).len() > r)
        })
        .cloned()
        .collect();
    w.bodies.joints = keep;
    before - w.bodies.joints.len()
}

/// Turn a body back into ordinary cells where it is.
pub fn release(w: &mut World, id: u16) {
    for i in 0..w.body.len() {
        if w.body[i] == id {
            w.body[i] = 0;
        }
    }
    for l in w.layers.iter_mut() {
        for b in l.body.iter_mut() {
            if *b == id {
                *b = 0;
            }
        }
        l.rev = l.rev.wrapping_add(1);
    }
    w.bodies.list.retain(|b| b.id != id);
    w.bodies.joints.retain(|j| j.a != id && j.b != id);
    if w.bodies.grab.is_some_and(|g| g.id == id) {
        w.bodies.grab = None;
    }
}

// ---------------------------------------------------------------- the step

pub fn step(w: &mut World, dt: f32) {
    if w.bodies.is_empty() {
        unseal(w);
        return;
    }
    sync(w);
    if w.bodies.is_empty() {
        unseal(w);
        return;
    }
    // The gas pushes on a body as it stands at the start of each go;
    // a body that moves a good part of a cylinder in a step (an engine at
    // speed: a whole stroke in a step or two) would feel a push always a
    // stroke behind its motion, squeezing the charge without paying for
    // it and getting it back on the way out (an engine wound itself up to
    // one speed on that, no fuel needed). So it goes in as many shorter
    // goes as keep each to a few cells.
    let n = substeps(w, dt);
    let h = dt / n as f32;
    for k in 0..n {
        if k > 0 {
            sync(w);
            if w.bodies.is_empty() {
                unseal(w);
                return;
            }
        }
        pressure(w);
        forces(w);
        let (dv, from) = solve(w, h, false, MIN_SUBSTEPS.div_ceil(n));
        pay_open(w, &from);
        adiabatic(w, &dv);
        restamp(w, &from);
        crate::signals::go(w);
        open_push(w, h);
    }
}

/// How far (cells) a body's motion may run on the gas's push as it
/// stood: a step is split to keep each go to this.
const GAS_STRIDE: f32 = 4.0;

/// How many goes a step takes (see `step`).
fn substeps(w: &World, dt: f32) -> usize {
    let mut most = 0.0f32;
    // (Only bodies the gas meets: a flywheel on a parts layer may turn as
    // fast as it likes.)
    for b in w.bodies.list.iter().filter(|b| b.layer == 0) {
        let r = 0.5 * ((b.lw * b.lw + b.lh * b.lh) as f32).sqrt();
        most = most.max((b.vel.len() + b.omega.abs() * r) * dt);
    }
    ((most / GAS_STRIDE).ceil() as usize).clamp(1, 48)
}

/// No bodies: no sealed spaces (the gas in them goes on as the rest).
fn unseal(w: &mut World) {
    if w.bodies.had_sealed {
        w.sealed.fill(false);
        w.bodies.had_sealed = false;
    }
}

/// While paused: only the held body moves (to the mouse, kept out of
/// things); everything else stays as it is.
pub fn step_held(w: &mut World, dt: f32) {
    let Some(g) = w.bodies.grab else { return };
    sync(w);
    if w.bodies.get(g.id).is_none() {
        return;
    }
    forces(w);
    let (_, from) = solve(w, dt, true, MIN_SUBSTEPS);
    restamp(w, &from);
    for b in w.bodies.list.iter_mut() {
        b.vel = v2(0.0, 0.0);
        b.omega = 0.0;
    }
}

/// a − b as an angle in (−π, π].
fn ang_diff(a: f32, b: f32) -> f32 {
    let d = (a - b).rem_euclid(std::f32::consts::TAU);
    if d > std::f32::consts::PI { d - std::f32::consts::TAU } else { d }
}

/// The gas in each sealed space warms as bodies squeeze it and cools as
/// they let it out (T·V^0.4 stays the same): the same law the push on the
/// bodies followed, so the heat the gas loses is the work it did.
fn adiabatic(w: &mut World, dv: &[f32]) {
    if dv.iter().all(|&d| d == 0.0) || w.label.len() != w.mat.len() {
        return;
    }
    let cells = std::mem::take(&mut w.bodies.sealed_cells);
    // How much gas each space has (a space with next to none, a vacuum
    // drawn behind a piston, isn't warmed by being squeezed: there's
    // nothing in it to warm).
    let nr = w.bodies.regions.len();
    let mut gas = vec![(0.0f32, 0.0f32); nr];
    for &i in &cells {
        let i = i as usize;
        if let Some(g) = gas.get_mut(w.label[i] as usize) {
            g.0 += w.gd[i].max(0.0);
            g.1 += 1.0;
        }
    }
    let f: Vec<f32> = w
        .bodies
        .regions
        .iter()
        .zip(dv)
        .zip(&gas)
        .map(|((&(p0, v0), &d), &(g, n))| {
            if v0 <= 0.0 || n <= 0.0 || g < 0.02 * n {
                return 1.0;
            }
            // (Still sealed at the end of the step, it expanded all the
            // way: a port that opens is seen to next step, by `pressure`.)
            let _ = p0;
            // (Squeezed to less than half in one go, it's a sliver the
            // body is crushing: its gas is pushed aside as the body covers
            // it, `squeeze`. Taken as squeezed to a tenth, 2.5 times as
            // hot each go, a one-cell sliver beside a fast piston came to
            // millions of K over a step's goes and set off everything
            // about it.)
            (v0 / (v0 + d).max(0.5 * v0)).powf(0.4)
        })
        .collect();
    for &i in &cells {
        let i = i as usize;
        if !w.sealed[i] {
            continue;
        }
        let Some(&k) = f.get(w.label[i] as usize) else { continue };
        if k == 1.0 {
            continue;
        }
        // Its pressure now (so a port opening next step lets it down from
        // here, not from where it started this step).
        w.pr[i] *= k.powf(1.4 / 0.4);
        if mat::get(w.mat[i]).kind == Kind::Gas {
            w.t[i] *= k;
        } else {
            w.gt[i] *= k;
            if w.mat[i] == EMPTY {
                w.t[i] = w.gt[i];
            }
        }
    }
    w.bodies.sealed_cells = cells;
}

/// Read each body's cells back from the grid (temperatures, burning...);
/// a cell that has melted, burnt, shattered or been painted over leaves
/// the body.
fn sync(w: &mut World) {
    let mut gone: Vec<u16> = Vec::new();
    let mut list = std::mem::take(&mut w.bodies.list);
    for b in list.iter_mut() {
        let mut dead = vec![false; b.cells.len()];
        let mut seen = vec![false; b.cells.len()];
        let mut any_dead = false;
        for &(i, k) in &b.stamped {
            let (i, k) = (i as usize, k as usize);
            if b.layer > 0 {
                // A parts layer: only erasing changes it.
                if w.layers[b.layer as usize - 1].body[i] != b.id {
                    dead[k] = true;
                    any_dead = true;
                }
                continue;
            }
            if w.body[i] != b.id {
                // Painted over or erased.
                dead[k] = true;
                any_dead = true;
                continue;
            }
            let m = w.mat[i];
            if m != b.cells[k].mat && mat::get(m).kind != Kind::Solid {
                // Melted, burnt, shattered: it stays in the world, free.
                w.body[i] = 0;
                dead[k] = true;
                any_dead = true;
                continue;
            }
            let c = &mut b.cells[k];
            if !seen[k] {
                seen[k] = true;
                c.mat = m;
                c.t = w.t[i];
                c.latent = w.latent[i];
                c.fuel = w.fuel[i];
                c.aux = w.aux[i];
            } else {
                // Stamped twice (turned): average the temperature.
                c.t = 0.5 * (c.t + w.t[i]);
            }
        }
        if any_dead {
            // Cells that were hidden (not stamped) stay alive.
            let stamped_alive: Vec<(u32, u32)> = b
                .stamped
                .iter()
                .copied()
                .filter(|&(_, k)| !dead[k as usize])
                .collect();
            let mut remap = vec![u32::MAX; b.cells.len()];
            let mut cells = Vec::with_capacity(b.cells.len());
            for (k, c) in b.cells.drain(..).enumerate() {
                if !dead[k] {
                    remap[k] = cells.len() as u32;
                    cells.push(c);
                }
            }
            b.cells = cells;
            b.stamped = stamped_alive
                .into_iter()
                .map(|(i, k)| (i, remap[k as usize]))
                .collect();
            if b.cells.is_empty() {
                gone.push(b.id);
            } else {
                b.rebuild();
            }
        }
    }
    list.retain(|b| !gone.contains(&b.id));
    w.bodies.list = list;
    w.bodies
        .joints
        .retain(|j| !gone.contains(&j.a) && !gone.contains(&j.b));
}

/// Gas pressure: every connected gas space that is sealed off (not open to
/// a void edge, and not the bulk of the world) has the pressure of an ideal
/// gas, from how much gas is in it, how hot it is and how much room it has.
/// Within it the pressure is even (the gas denser where colder). Open
/// spaces stay at one atmosphere.
///
/// The air in a sealed space is kept track of (a body moving in squeezes
/// it, moving out leaves room); each vapour cell (steam, fuel vapour)
/// counts as VAPOUR_GAS cells' worth of gas, so boiling in a closed vessel
/// raises the pressure and condensing lets it fall. Cells newly opened
/// (burnt, melted, a liquid moved off) start at the space's pressure.
pub fn pressure(w: &mut World) {
    let n = w.mat.len();
    if w.settings.atmosphere.is_vacuum() {
        w.pr.fill(0.0);
        w.bodies.regions.clear();
        return;
    }
    let amb = w.settings.ambient;
    let void = w.settings.edges == Edges::Void;
    let mut label = std::mem::take(&mut w.label);
    if label.len() != n {
        label.clear();
        label.resize(n, 0);
        w.bodies.labelled.clear();
    } else {
        for &i in &w.bodies.labelled {
            label[i as usize] = 0;
        }
    }
    let old_labelled = std::mem::take(&mut w.bodies.labelled);
    let old_sealed = std::mem::take(&mut w.bodies.sealed_cells);
    let stray = std::mem::take(&mut w.bodies.stray_sealed);
    let mut labelled: Vec<u32> = Vec::with_capacity(old_labelled.len());
    let mut sealed_cells: Vec<u32> = Vec::new();
    let mut stack: Vec<u32> = Vec::new();
    let mut region: Vec<u32> = Vec::new();
    let mut next = 0u32;
    let mut regions: Vec<(f32, f32)> = vec![(1.0, 0.0)];
    let mut pockets: Vec<bool> = vec![false];
    let mut any_sealed = false;
    let mut opened: Vec<(u32, f32, f32)> = Vec::new();
    // Only the gas spaces that touch a body matter (and a space bigger
    // than SEALED_MAX is the room: open).
    let mut seeds: Vec<usize> = Vec::new();
    for b in w.bodies.list.iter().filter(|b| b.layer == 0) {
        for &(i, _) in &b.stamped {
            let i = i as usize;
            let (x, y) = (i % w.w, i / w.w);
            for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                if let Some(j) = w.nb(x, y, dx, dy)
                    && let Some(g) = gas_beyond(w, j, dx, dy)
                {
                    seeds.push(g);
                }
            }
        }
    }
    for s in seeds {
        if label[s] != 0 {
            continue;
        }
        next += 1;
        regions.push((1.0, 0.0));
        pockets.push(false);
        region.clear();
        stack.clear();
        stack.push(s as u32);
        label[s] = next;
        labelled.push(s as u32);
        let mut escapes = false;
        while let Some(i) = stack.pop() {
            let i = i as usize;
            region.push(i as u32);
            if region.len() >= SEALED_MAX {
                escapes = true;
                region.extend(stack.drain(..));
                break;
            }
            let (x, y) = (i % w.w, i / w.w);
            for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                match w.nb(x, y, dx, dy) {
                    Some(j) => {
                        if mat::gas_open(w.mat[j]) {
                            // Once it's found to be open, only gas that was
                            // sealed in last step still needs seeing to (let
                            // down to one atmosphere); the rest of the room is
                            // open anyway.
                            if label[j] == 0 && (!escapes || w.sealed[j]) {
                                label[j] = next;
                                labelled.push(j as u32);
                                stack.push(j as u32);
                            } else if label[j] != next && label[j] != 0 {
                                // Joins a space already found to be the room.
                                escapes = true;
                            }
                        }
                    }
                    None => escapes |= void,
                }
            }
        }
        // A pocket only a few cells big (air caught under a puddle, in a
        // crack beside a wheel) leaks (to the air step's). A
        // space open to the room keeps the gas it has: the air step lets it
        // out (a puff from an opened port) or draws air in.
        // (A space already sealed stays so however small it's squeezed:
        // an engine's charge at the top of its stroke. Let go as a pocket
        // that kept its heat as it opened out, it pushed the piston back
        // down harder than it had held it up: an engine with nothing in
        // it wound itself up.)
        let was_sealed = 2 * region.iter().filter(|&&i| w.sealed[i as usize]).count() >= region.len();
        if !escapes && region.len() < SEALED_MIN && !was_sealed {
            // A closed pocket too small to hold sealed: not sealed (the
            // air step's), but no gas comes into it from nowhere. Room in
            // it is empty till its gas spreads in (as in a sealed space).
            // (Room beside a piston, filled at the pocket's pressure as
            // the piston slid, was carried up into the cylinder by the
            // notches in its wall: a cylinder drawn down filled up, and
            // its gas warmed as it was squeezed again.)
            pockets[next as usize] = true;
            let cells: Vec<usize> = region.iter().map(|&i| i as usize).collect();
            let (mut moles, mut heat) = (0.0f64, 0.0f64);
            for &i in &cells {
                if w.gd[i] < 0.0 {
                    w.gd[i] = 0.0;
                }
                moles += w.gd[i] as f64;
                heat += w.gd[i] as f64 * w.t_gas_or_vapour(i).max(1.0) as f64;
                w.sealed[i] = false;
            }
            if moles > 0.0 {
                settle(w, &cells, moles, heat / (cells.len() as f64 * amb as f64));
            }
            continue;
        }
        if escapes {
            for &i in &region {
                let i = i as usize;
                if escapes && w.sealed[i] {
                    // Sealed until now and just opened (a port uncovered):
                    // it evens out with the air it opens onto at once (see
                    // below), gas and heat kept: drawn down below one
                    // atmosphere, it draws that air in; under pressure, it
                    // blows down into it. (Through a real port that takes a
                    // millisecond or so; the air step's slowed sound would
                    // choke the port and leave it for a good part of a
                    // turn.) Room in it with no gas yet stays empty.
                    if w.gd[i] < 0.0 {
                        w.gd[i] = 0.0;
                    }
                    opened.push((i as u32, 0.0, 0.0));
                } else if w.gd[i] < 0.0 {
                    // Newly open onto the room: the air around fills it.
                    w.gd[i] = w.pr[i].max(0.0) * amb / w.t_gas_or_vapour(i).max(1.0);
                }
                w.sealed[i] = false;
            }
            continue;
        }
        // Sealed: the gas in it is kept track of. Cells newly opened (with
        // no gas yet) are room, except vapour just boiled off a liquid:
        // VAPOUR_GAS times the space's pressure's worth (boiling in a
        // closed vessel builds pressure).
        let (mut moles, mut heat) = (0.0f64, 0.0f64);
        let (mut p_old, mut n_old) = (0.0f64, 0.0f64);
        for &i in &region {
            let i = i as usize;
            if w.gd[i] >= 0.0 {
                moles += w.gd[i] as f64;
                heat += w.gd[i] as f64 * w.t_gas_or_vapour(i).max(1.0) as f64;
                p_old += w.pr[i] as f64;
                n_old += 1.0;
            }
        }
        let p_was = if n_old > 0.0 { p_old / n_old } else { 1.0 };
        for &i in &region {
            let i = i as usize;
            if w.gd[i] < 0.0 {
                if mat::get(w.mat[i]).kind == Kind::Gas {
                    // Vapour just boiled off a liquid: its gas comes from the
                    // liquid. (Anything else newly open, a valve opened onto
                    // the space, a cell burnt away, is room with no gas in it:
                    // the space's pressure falls. Given the space's pressure, a
                    // valve opening onto a squeezed charge made gas from
                    // nothing, every turn.)
                    let t = w.t_gas_or_vapour(i).max(1.0) as f64;
                    let born = p_was * amb as f64 / t * VAPOUR_GAS as f64;
                    w.gd[i] = born as f32;
                    moles += born;
                    heat += born * t;
                } else {
                    w.gd[i] = 0.0;
                }
            }
        }
        // Its gas and heat even through it: one pressure, P·V the heat
        // (see `settle`).
        let cells: Vec<usize> = region.iter().map(|&i| i as usize).collect();
        let p = (heat / (cells.len() as f64 * amb as f64)) as f32;
        regions[next as usize] = (p, region.len() as f32 * VOL);
        if moles > 0.0 {
            settle(w, &cells, moles, p as f64);
        } else {
            for &i in &cells {
                w.gd[i] = 0.0;
                w.pr[i] = 0.0;
            }
        }
        for &i in &cells {
            w.sealed[i] = true;
            sealed_cells.push(i as u32);
        }
        any_sealed = true;
    }
    // Everywhere else: not sealed (the air step's). (Only cells sealed
    // before can be.)
    for &i in old_sealed.iter().chain(&stray).chain(&old_labelled) {
        if label[i as usize] == 0 {
            w.sealed[i as usize] = false;
        }
    }
    w.bodies.labelled = labelled;
    w.bodies.sealed_cells = sealed_cells;
    w.bodies.had_sealed = any_sealed;
    let _ = n;
    w.label = label;
    w.bodies.regions = regions;
    w.bodies.pockets = pockets;
    if !opened.is_empty() {
        even_out(w, &opened, &[]);
    }
}

/// Gravity and gas pressure on each body (and drag in liquids).
/// The open air's push on a body is felt above or below one atmosphere by
/// more than this (atm): a body's own wake (the gas it shoves aside, not
/// yet spread) is no push on it.
fn open_band() -> f32 {
    0.05
}

/// The open air's pressure against a body's face at gas cell j: the mean
/// over j and the open gas cells around it (a jet or blast is broad; a
/// one-cell spike of gas a body just shoved aside is its own wake).
fn open_p(w: &World, j: usize) -> f32 {
    let (x, y) = ((j % w.w) as i32, (j / w.w) as i32);
    let (mut s, mut n) = (0.0f32, 0.0f32);
    for dy in -1..=1 {
        for dx in -1..=1 {
            let (xx, yy) = (x + dx, y + dy);
            if xx < 0 || yy < 0 || xx >= w.w as i32 || yy >= w.h as i32 {
                continue;
            }
            let k = yy as usize * w.w + xx as usize;
            if w.body[k] == 0 && !w.sealed[k] && w.gd[k] >= 0.0 && mat::gas_open(w.mat[k]) {
                s += w.pr[k];
                n += 1.0;
            }
        }
    }
    if n > 0.0 { s / n } else { w.pr[j] }
}

fn forces(w: &mut World) {
    let mut list = std::mem::take(&mut w.bodies.list);
    for b in list.iter_mut() {
        let (gx, gy) = w.gravity_at(
            b.pos.x.clamp(0.0, w.w as f32 - 1.0) as usize,
            b.pos.y.clamp(0.0, w.h as f32 - 1.0) as usize,
        );
        b.force = v2(gx, gy).mul(9.81 * b.mass);
        b.torque = 0.0;
        b.gas.clear();
        if b.layer > 0 {
            // A parts layer: no air or liquids.
            b.drag = 0.0;
            continue;
        }
        let mut wet = 0.0;
        let mut faces = 0.0;
        for &(i, _) in &b.stamped {
            let i = i as usize;
            let (x, y) = (i % w.w, i / w.w);
            for (dx, dy) in [(1i32, 0i32), (-1, 0), (0, 1), (0, -1)] {
                let Some(j) = w.nb(x, y, dx, dy) else {
                    continue;
                };
                if w.body[j] == b.id {
                    continue;
                }
                faces += 1.0;
                let m = w.mat[j];
                let k = mat::get(m).kind;
                if k == Kind::Liquid {
                    wet += 1.0;
                }
                // (Through a liquid or powder lying on it: see
                // `gas_beyond`.)
                let Some(j) = gas_beyond(w, j, dx, dy) else {
                    continue;
                };
                // The gas pushes on this face, into the body: a sealed
                // space's push is worked out as the body moves (solve);
                // the open air's (a jet's, a blast's) from its pressure
                // now (above or below the atmosphere's all round).
                let a = v2(-dx as f32, -dy as f32).mul(FACE);
                let at = v2(
                    x as f32 + 0.5 + dx as f32 * 0.5,
                    y as f32 + 0.5 + dy as f32 * 0.5,
                );
                let m = at.sub(b.pos).mul(DX).cross(a);
                if !w.sealed[j] || w.label.len() != w.mat.len() {
                    // (The open air's push: `open_push`, after the body
                    // has moved.)
                    continue;
                }
                let lab = w.label[j];
                match b.gas.iter_mut().find(|g| g.0 == lab) {
                    Some(g) => {
                        g.1 = g.1.add(a);
                        g.2 += m;
                    }
                    None => b.gas.push((lab, a, m)),
                }
            }
        }
        b.drag = if faces > 0.0 { wet / faces } else { 0.0 };
        // Buoyancy, roughly: the liquid it's in holds up as much of its
        // volume as its faces are wet.
        if wet > 0.0 {
            b.force = b
                .force
                .sub(v2(gx, gy).mul(9.81 * 1000.0 * VOL * b.cells.len() as f32 * b.drag));
        }
    }
    w.bodies.list = list;
}

/// The open air's push on each body (a jet's, a blast's: its pressure
/// above or below the atmosphere's all round), given as the go ends, from
/// the air as the body has left it. (Taken from the air as the go began,
/// the push a body built up ahead of itself in one go was felt in the
/// next, when it might be going the other way: a piston turning about at
/// the end of its stroke was pushed back by its own wake, every stroke,
/// and an engine with nothing in it wound itself up.)
fn open_push(w: &mut World, h: f32) {
    if w.label.len() != w.mat.len() || w.settings.atmosphere.is_vacuum() {
        return;
    }
    let band = open_band();
    let mut list = std::mem::take(&mut w.bodies.list);
    let mut faces: Vec<(usize, f32)> = Vec::new();
    let mut pushed = Vec::new();
    for b in list.iter_mut().filter(|b| b.layer == 0) {
        let (mut f, mut t) = (v2(0.0, 0.0), 0.0f32);
        faces.clear();
        for &(i, _) in &b.stamped {
            let i = i as usize;
            let (x, y) = (i % w.w, i / w.w);
            for (dx, dy) in [(1i32, 0i32), (-1, 0), (0, 1), (0, -1)] {
                let Some(j) = w.nb(x, y, dx, dy) else { continue };
                if w.body[j] != 0 || w.sealed[j] || !gas_open(w.mat[j]) {
                    continue;
                }
                let d = (open_p(w, j) - 1.0).clamp(-1.0, 50.0);
                let g = (d.abs() - band).max(0.0).copysign(d) * ATM;
                if g == 0.0 {
                    continue;
                }
                let a = v2(-dx as f32, -dy as f32).mul(FACE);
                let at = v2(x as f32 + 0.5 + dx as f32 * 0.5, y as f32 + 0.5 + dy as f32 * 0.5);
                f = f.add(a.mul(g));
                t += at.sub(b.pos).mul(DX).cross(a) * g;
                faces.push((j, g.abs()));
            }
        }
        if faces.is_empty() {
            continue;
        }
        let dv = f.mul(h / (b.mass * DX));
        b.vel = b.vel.add(along(b.axis(), dv));
        let turns = !b.upright && b.axis().is_none();
        if turns {
            b.omega += h * t / (b.inertia * DX * DX);
        }
        let f = along(b.axis(), f);
        pushed.push((b.id, f, if turns { t } else { 0.0 }, faces.iter().map(|x| x.0 as u32).collect()));
    }
    w.bodies.list = list;
    w.bodies.pushed = pushed;
}

/// The work the open air's push did on each body as it moved this go
/// comes out of the gas that pushed (put into it, if the body pushed the
/// air back): the air can move a body only by spending its own heat, as a
/// jet does. (Given free, the push a piston met on the way up and on the
/// way down didn't come out even: an engine with nothing in it wound
/// itself up. Charged by the speed it gave, not the distance it moved
/// the body, a body pushed against a wall drained the air beside it every
/// go.)
fn pay_open(w: &mut World, from: &[(V2, f32)]) {
    let pushed = std::mem::take(&mut w.bodies.pushed);
    if !w.settings.gas_heat || w.settings.atmosphere.is_vacuum() {
        return;
    }
    let amb = w.settings.ambient;
    for (id, f, t, seeds) in pushed {
        let Some(k) = w.bodies.list.iter().position(|b| b.id == id) else { continue };
        let Some(&(p0, a0)) = from.get(k) else { continue };
        let b = &w.bodies.list[k];
        let d = b.pos.sub(p0).mul(DX);
        let work = f.x * d.x + f.y * d.y + t * (b.angle - a0);
        if work == 0.0 {
            continue;
        }
        // In the gas's units (amount × K): heat = p·V/(γ−1).
        let de = -work * 0.4 * amb / (ATM * VOL);
        let seeds: Vec<usize> = seeds.into_iter().map(|i| i as usize).collect();
        spread_heat(w, &seeds, de);
    }
    pay_ambient(w, from);
}

/// The atmosphere's share of the work a body's faces do on the open air:
/// one atmosphere times the room each face swept into it (taken back
/// where a face drew away from it). A body feels only the pressure above
/// or below one atmosphere, while a sealed space behind it spends its
/// whole P·dV as it expands; the rest, pushing back the air ahead, went
/// nowhere. The air the body pushed out of a vent then cooled by the
/// expansion it does as it leaves, without the work that pushed it out:
/// the open side of a piston chilled tens of K a stroke, and the air
/// blown out of a tube was well below freezing.
fn pay_ambient(w: &mut World, from: &[(V2, f32)]) {
    let amb = w.settings.ambient;
    let mut warm: Vec<usize> = Vec::new();
    let mut cool: Vec<usize> = Vec::new();
    for k in 0..w.bodies.list.len() {
        let b = &w.bodies.list[k];
        if b.layer != 0 {
            continue;
        }
        let Some(&(p0, a0)) = from.get(k) else { continue };
        let moved = b.pos.sub(p0);
        let turned = b.angle - a0;
        if moved.len() < 1e-4 && turned.abs() < 1e-6 {
            continue;
        }
        let (pos, angle, id) = (b.pos, b.angle, b.id);
        let (mut up, mut down) = (0.0f32, 0.0f32);
        warm.clear();
        cool.clear();
        for &(i, _) in &w.bodies.list[k].stamped {
            let i = i as usize;
            let (x, y) = (i % w.w, i / w.w);
            for (dx, dy) in [(1i32, 0i32), (-1, 0), (0, 1), (0, -1)] {
                let Some(j) = w.nb(x, y, dx, dy) else { continue };
                if w.body[j] == id {
                    continue;
                }
                let Some(g) = gas_beyond(w, j, dx, dy) else { continue };
                if w.sealed[g] {
                    continue;
                }
                // The face's own sweep (cells, along its outward normal).
                let at = v2(x as f32 + 0.5 + dx as f32 * 0.5, y as f32 + 0.5 + dy as f32 * 0.5);
                let was = p0.add(at.sub(pos).rot(a0 - angle));
                let s = at.sub(was).dot(v2(dx as f32, dy as f32));
                if s > 0.0 {
                    up += s;
                    warm.push(g);
                } else if s < 0.0 {
                    down -= s;
                    cool.push(g);
                }
            }
        }
        // In the gas's units (amount × K): P·V/(γ−1) is the heat, so one
        // atmosphere over a cell's room is 0.4·amb.
        if up > 0.0 {
            let seeds = std::mem::take(&mut warm);
            spread_heat(w, &seeds, 0.4 * amb * up);
            warm = seeds;
        }
        if down > 0.0 {
            let seeds = std::mem::take(&mut cool);
            spread_heat(w, &seeds, -0.4 * amb * down);
            cool = seeds;
        }
    }
}

/// How many cells of gas the heat a body gives the open air (or takes
/// from it) is shared through.
const SPREAD: usize = 400;

/// Heat de (gas amount × K) given to (or, negative, taken from) the open
/// gas about `seeds`: the nearest SPREAD cells of it, each warmed alike.
/// (Into the cells touching a piston alone, the work it does pumping air
/// through a vent made them thousands of K: a cell of air holds next to
/// no heat.)
fn spread_heat(w: &mut World, seeds: &[usize], de: f32) {
    let open = |w: &World, j: usize| w.body[j] == 0 && !w.sealed[j] && w.gd[j] >= 0.0 && gas_open(w.mat[j]);
    w.seen_tick = w.seen_tick.wrapping_add(1).max(1);
    if w.seen_tick == 1 {
        w.seen.fill(0);
    }
    let st = w.seen_tick;
    let mut cells: Vec<usize> = Vec::with_capacity(SPREAD);
    for &j in seeds {
        if w.seen[j] != st && open(w, j) {
            w.seen[j] = st;
            cells.push(j);
        }
    }
    let mut k = 0;
    while k < cells.len() && cells.len() < SPREAD {
        let i = cells[k];
        k += 1;
        let (x, y) = (i % w.w, i / w.w);
        for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            if let Some(j) = w.nb(x, y, dx, dy)
                && w.seen[j] != st
                && open(w, j)
            {
                w.seen[j] = st;
                cells.push(j);
            }
        }
    }
    let g: f32 = cells.iter().map(|&j| w.gd[j]).sum();
    // (Next to no gas: a vacuum drawn behind a piston. The push on the
    // body is reckoned against a whole atmosphere, the other side's; paid
    // to the wisps of gas here, they came to tens of thousands of K.)
    if g <= 1e-6 || g < 0.05 * cells.len() as f32 {
        return;
    }
    let dt = de / g;
    let amb = w.settings.ambient;
    for &j in &cells {
        if w.gd[j] <= 0.0 {
            continue;
        }
        let t0 = w.t_gas_or_vapour(j).max(1.0);
        // (No more than a squeeze to half could do in one go.)
        let t1 = (t0 + dt).clamp(0.5 * t0, 1.32 * t0);
        set_gas_t(w, j, t1);
        w.pr[j] = w.gd[j] * t1 / amb;
    }
}

/// Pose and mass of a body while solving.
#[derive(Clone, Copy)]
struct St {
    pos: V2,
    angle: f32,
    /// Inverse mass, and the line a piston slides along (it can't move
    /// any other way).
    im: f32,
    axis: Option<V2>,
    ii: f32,
}

fn apply(s: &mut St, r: V2, p: V2, sign: f32) {
    s.pos = s.pos.add(along(s.axis, p).mul(s.im * sign));
    s.angle += sign * r.cross(p) * s.ii;
}

fn weight(s: &St, r: V2, n: V2) -> f32 {
    let c = r.cross(n);
    lin_weight(s.axis, n) * s.im + c * c * s.ii
}

impl Body {
    /// The line a piston slides along (a unit vector), or None: free.
    pub fn axis(&self) -> Option<V2> {
        self.upright.then(|| v2(self.slide.sin(), self.slide.cos()))
    }
}

/// The part of a push `p` along a piston's line (all of it if free).
#[inline]
fn along(axis: Option<V2>, p: V2) -> V2 {
    match axis {
        Some(a) => a.mul(a.dot(p)),
        None => p,
    }
}

/// How much of a push along unit `n` moves a body (as a share of a free
/// one's).
#[inline]
fn lin_weight(axis: Option<V2>, n: V2) -> f32 {
    match axis {
        Some(a) => a.dot(n).powi(2),
        None => 1.0,
    }
}

/// The push of the sealed gas on each body, with the bodies where they are
/// now (each space squeezed or let out adiabatically since the step began,
/// so the work the gas does on a body over a stroke is right however big
/// the steps).
fn gas_push(list: &[Body], start: &[(V2, f32)], regions: &[(f32, f32)], amb: f32) -> Vec<(V2, f32)> {
    let dv = volume_change(list, start, regions.len());
    let p: Vec<f32> = regions
        .iter()
        .zip(&dv)
        .map(|(&(p0, v0), &d)| if v0 > 0.0 { p0 * (v0 / (v0 + d).max(0.1 * v0)).powf(1.4) } else { amb })
        .collect();
    list.iter()
        .map(|b| {
            let (mut f, mut t) = (v2(0.0, 0.0), 0.0);
            for &(lab, a, m) in &b.gas {
                let g = (p.get(lab as usize).copied().unwrap_or(amb) - amb) * ATM;
                f = f.add(a.mul(g));
                t += m * g;
            }
            (f, t)
        })
        .collect()
}

/// Move the bodies through one step; returns how much each sealed gas space
/// grew (m³; negative: squeezed), and where each body was when it began.
/// (At least `min_sub` substeps: MIN_SUBSTEPS over a whole step.)
fn solve(w: &mut World, dt: f32, frozen: bool, min_sub: usize) -> (Vec<f32>, Vec<(V2, f32)>) {
    let mut list = std::mem::take(&mut w.bodies.list);
    // Frozen (paused, one body held): no gas pushes.
    let regions = if frozen { Vec::new() } else { std::mem::take(&mut w.bodies.regions) };
    let grab = w.bodies.grab;
    let still = |id: u16| frozen && grab.is_none_or(|g| g.id != id);
    let amb = if w.settings.atmosphere.is_vacuum() { 0.0 } else { 1.0 };
    // Keep angles small (a wheel turning for minutes would otherwise lose
    // the precision to tell one substep's turn from the next).
    for b in list.iter_mut() {
        let wrap = (b.angle / std::f32::consts::TAU).round() * std::f32::consts::TAU;
        b.angle -= wrap;
        b.prev_angle -= wrap;
    }
    let start: Vec<(V2, f32)> = list.iter().map(|b| (b.pos, b.angle)).collect();
    // A sealed space's room counted in whole cells goes up and down in
    // steps as a body slides a fraction of a cell; its gas would push in
    // steps too (and a piston on it never settle: the steps put energy in).
    // Its true room: the body's faces are where the body is, not where its
    // cells were drawn.
    let mut regions = regions;
    if !regions.is_empty() {
        let mut extra = vec![0.0f32; regions.len()];
        for b in &list {
            let d = b.stamp_offset().mul(DX);
            if d.x == 0.0 && d.y == 0.0 {
                continue;
            }
            for &(lab, a, _) in &b.gas {
                if let Some(e) = extra.get_mut(lab as usize) {
                    *e += a.dot(d);
                }
            }
        }
        for (r, e) in regions.iter_mut().zip(extra) {
            if r.1 > 0.0 && e != 0.0 {
                let v = (r.1 + e).max(0.5 * r.1);
                *r = (r.0 * r.1 / v, v);
            }
        }
    }
    let push0 = gas_push(&list, &start, &regions, amb);
    // How fast the fastest point goes (this step's forces included).
    let fastest = list
        .iter()
        .zip(&push0)
        .map(|(b, &(f, t))| {
            let v = b.vel.len() + b.force.add(f).len() / (b.mass * DX) * dt;
            let om = b.omega.abs() + ((b.torque + t) / (b.inertia * DX * DX)).abs() * dt;
            v + om * b.reach()
        })
        .fold(0.0, f32::max);
    // A held body may be carried fast.
    let fastest = match grab.and_then(|g| Some((g, list.iter().find(|b| b.id == g.id)?))) {
        Some((g, b)) => fastest.max(b.to_world(g.at).sub(g.to).len() / dt + ang_diff(g.angle, b.angle).abs() * b.reach() / dt),
        None => fastest,
    };
    let substeps = ((fastest * dt / MAX_STEP).ceil() as usize).clamp(min_sub.max(1), MAX_SUBSTEPS);
    let h = dt / substeps as f32;
    let joints = w.bodies.joints.clone();
    let idx = |id: u16, list: &[Body]| list.iter().position(|b| b.id == id);
    let ji: Vec<(usize, Option<usize>)> = joints
        .iter()
        .filter_map(|j| {
            Some((
                idx(j.a, &list)?,
                if j.b == 0 {
                    None
                } else {
                    Some(idx(j.b, &list)?)
                },
            ))
        })
        .collect();
    let pairs: Vec<(u16, u16)> = joints.iter().map(|j| (j.a, j.b)).collect();
    let joined = |a: u16, b: u16| {
        pairs
            .iter()
            .any(|&(x, y)| (x == a && y == b) || (x == b && y == a))
    };
    let reach: Vec<f32> = list.iter().map(|b| b.reach()).collect();
    // Only the corners that could meet something this step are checked:
    // what's in the way within reach of each body (its reach plus how far
    // anything near it can move this step), and of its corners those at a
    // distance from its centre that could get there.
    let margin: Vec<(f32, f32)> = list
        .iter()
        .zip(&push0)
        .map(|(b, &(f, t))| {
            let v = b.vel.len() + b.force.add(f).len() / (b.mass * DX) * dt;
            let om = b.omega.abs() + ((b.torque + t) / (b.inertia * DX * DX)).abs() * dt;
            let held = grab.is_some_and(|g| g.id == b.id);
            // How far its centre can move, and its farthest point.
            let lin = if held { (v * dt).max(MAX_STEP * substeps as f32) } else { v * dt };
            (lin, lin + om * b.reach() * dt)
        })
        .collect();
    let corners: Vec<Vec<V2>> = list
        .iter()
        .enumerate()
        .map(|(k, b)| {
            // (Turning doesn't change how far a corner is from the centre.)
            let others = list.iter().zip(&margin).filter(|(o, _)| o.id != b.id && o.layer == b.layer).map(|(_, m)| m.1).fold(0.0, f32::max);
            let m = margin[k].0 + others + 2.0;
            let r = reach[k] + m;
            let (mut dmin, mut dmax) = (f32::MAX, f32::MIN);
            let (x0, x1) = (((b.pos.x - r).floor() as i32).max(-1), ((b.pos.x + r).ceil() as i32).min(w.w as i32));
            let (y0, y1) = (((b.pos.y - r).floor() as i32).max(-1), ((b.pos.y + r).ceil() as i32).min(w.h as i32));
            for y in y0..=y1 {
                for x in x0..=x1 {
                    let d = v2(x as f32 + 0.5, y as f32 + 0.5).sub(b.pos).len();
                    if d <= r && obstacle(w, x, y, b.id, &joined, b.layer).is_some() {
                        dmin = dmin.min(d);
                        dmax = dmax.max(d);
                    }
                }
            }
            if dmin > dmax {
                return Vec::new();
            }
            let (lo, hi) = (dmin - m - 1.5, dmax + m + 1.5);
            open_corners(b).into_iter().filter(|c| (lo..=hi).contains(&c.len())).collect()
        })
        .collect();
    let bands: Vec<Option<(f32, f32)>> = list.iter().map(|b| b.axis().map(|ax| band(b, ax))).collect();
    // The energy the bodies may have at the end: what they had, and the
    // work of what pushed them (the gas, gravity, motors). Axles and
    // contacts only take energy away; worked through in substeps, with the
    // gas pushing hard on a piston on a crank, they gave it, a little each
    // substep (an engine with nothing in it wound itself up).
    let ke_start = kinetic(&list);
    let mut work = 0.0f64;
    for _ in 0..substeps {
        let push = gas_push(&list, &start, &regions, amb);
        // ---- Integrate ----
        for (k, b) in list.iter_mut().enumerate() {
            b.prev_pos = b.pos;
            b.prev_angle = b.angle;
            if still(b.id) {
                b.vel = v2(0.0, 0.0);
                b.omega = 0.0;
                continue;
            }
            let (gf, gt) = push[k];
            b.vel = b.vel.add(b.force.add(gf).mul(h / (b.mass * DX)));
            if let Some(a) = b.axis() {
                b.vel = along(Some(a), b.vel);
            } else {
                b.omega += h * (b.torque + gt) / (b.inertia * DX * DX);
            }
            // Air drag (slight), liquids (more); a piston's seal.
            let damp = 1.0 - h * (0.05 + 8.0 * b.drag + if b.upright { SEAL } else { 0.0 });
            b.vel = b.vel.mul(damp.max(0.0));
            if b.upright {
                let (v, slow) = (b.vel.len(), SEAL_GRIP * h);
                b.vel = if v <= slow { v2(0.0, 0.0) } else { b.vel.mul((v - slow) / v) };
            }
            b.omega *= (1.0 - h * (0.05 + 8.0 * b.drag)).max(0.0);
            // Hard speed limits, only against runaway (the substeps are
            // chosen so nothing comes near them).
            let vmax = 2.5 * MAX_STEP / h;
            let l = b.vel.len();
            if l > vmax {
                b.vel = b.vel.mul(vmax / l);
            }
            let wmax = vmax / reach[k].max(1.0);
            b.omega = b.omega.clamp(-wmax, wmax);
            b.pos = b.pos.add(b.vel.mul(h));
            b.angle += b.omega * h;
        }
        let mut st: Vec<St> = list
            .iter()
            .map(|b| St {
                pos: b.pos,
                angle: b.angle,
                im: if still(b.id) { 0.0 } else { 1.0 / b.mass },
                axis: b.axis(),
                ii: if b.upright || still(b.id) { 0.0 } else { 1.0 / b.inertia },
            })
            .collect();
        // Axles and contacts, in turns (each pass undoes a little of the
        // other's work, so a few rounds settle both).
        // Held with the mouse: carried (at most MAX_STEP a substep, so it
        // can't jump through a wall; the contacts after have the last word).
        if let Some(g) = grab
            && let Some(k) = idx(g.id, &list)
        {
            let b = &list[k];
            let pinned = joints.iter().any(|j| j.a == g.id || j.b == g.id);
            if pinned || b.upright {
                // Pull the held point towards the mouse.
                let p = b.to_world_at(g.at, st[k].pos, st[k].angle);
                let d = g.to.sub(p);
                let c = d.len();
                if c > 1e-4 {
                    let n = d.mul(1.0 / c);
                    let r = p.sub(st[k].pos);
                    let wsum = weight(&st[k], r, n);
                    apply(&mut st[k], r, n.mul(c.min(MAX_STEP) / wsum.max(1e-12)), 1.0);
                }
            } else {
                let turn = ang_diff(g.angle, b.prev_angle);
                let reach = reach[k].max(1.0);
                let angle = b.prev_angle + turn.clamp(-MAX_STEP / reach, MAX_STEP / reach);
                // Where the centre goes for the held point to be at `to`.
                let pos = g.to.sub(g.at.sub(b.com).rot(angle));
                let d = pos.sub(b.prev_pos);
                let l = d.len();
                st[k].pos = b.prev_pos.add(if l > MAX_STEP { d.mul(MAX_STEP / l) } else { d });
                st[k].angle = angle;
            }
        }
        let mut touching: Vec<Touch> = Vec::new();
        for round in 0..4 {
            solve_joints(&list, &joints, &ji, &mut st, 2);
            // Nothing touching in the first round: the axles' small
            // corrections after it won't bring anything into contact
            // before the next substep looks again.
            if round > 0 && touching.is_empty() {
                continue;
            }
            touching.clear();
            solve_contacts(w, &list, &corners, &bands, &mut st, &joined, &mut touching);
        }
        solve_joints(&list, &joints, &ji, &mut st, 3);
        // ---- Back to speeds ----
        for (k, b) in list.iter_mut().enumerate() {
            b.pos = st[k].pos;
            b.angle = st[k].angle;
            b.vel = b.pos.sub(b.prev_pos).mul(1.0 / h);
            b.omega = if b.upright { 0.0 } else { (b.angle - b.prev_angle) / h };
            // Held on an axle: it doesn't swing about.
            if grab.is_some_and(|g| g.id == b.id) && joints.iter().any(|j| j.a == b.id || j.b == b.id) {
                b.vel = b.vel.mul(1.0 - (6.0 * h).min(0.5));
                b.omega *= 1.0 - (6.0 * h).min(0.5);
            }
        }
        for (k, b) in list.iter().enumerate() {
            if still(b.id) {
                continue;
            }
            let (gf, gt) = push[k];
            let f = b.force.add(gf);
            let d = b.pos.sub(b.prev_pos).mul(DX);
            work += (f.x * d.x + f.y * d.y) as f64;
            if !b.upright && b.axis().is_none() {
                work += ((b.torque + gt) * (b.angle - b.prev_angle)) as f64;
            }
        }
        // No bounce: pushing a body out of what it ran into mustn't send
        // it flying away (that would make energy).
        for t in &touching {
            let vel_at = |k: usize, r: V2| list[k].vel.add(v2(-r.y, r.x).mul(list[k].omega));
            let vn = vel_at(t.a, t.ra).sub(t.b.map_or(v2(0.0, 0.0), |k| vel_at(k, t.rb))).dot(t.n);
            if vn <= 0.0 {
                continue;
            }
            let ii = |k: usize| if list[k].upright { 0.0 } else { 1.0 / list[k].inertia };
            let lin = |k: usize| lin_weight(list[k].axis(), t.n) / list[k].mass;
            let wa = lin(t.a) + t.ra.cross(t.n).powi(2) * ii(t.a);
            let wb = t.b.map_or(0.0, |k| lin(k) + t.rb.cross(t.n).powi(2) * ii(k));
            let (iia, iib) = (ii(t.a), t.b.map_or(0.0, ii));
            let j = vn / (wa + wb);
            let (ra, rb) = (t.ra, t.rb);
            let ba = &mut list[t.a];
            ba.vel = ba.vel.sub(along(ba.axis(), t.n).mul(j / ba.mass));
            ba.omega -= ra.cross(t.n) * j * iia;
            if let Some(k) = t.b {
                let bb = &mut list[k];
                bb.vel = bb.vel.add(along(bb.axis(), t.n).mul(j / bb.mass));
                bb.omega += rb.cross(t.n) * j * iib;
            }
        }
        // ---- Axles rub a little (a bearing's friction, AXLE_GRIP):
        // a wheel let go coasts to a stop rather than rocking for ever ----
        for (j, &(ia, ib)) in joints.iter().zip(&ji) {
            if j.motor.is_some() {
                continue;
            }
            let ii = |k: usize| if list[k].upright || still(list[k].id) { 0.0 } else { 1.0 / list[k].inertia };
            let (iia, iib) = (ii(ia), ib.map_or(0.0, ii));
            if iia + iib == 0.0 {
                continue;
            }
            let rel = list[ia].omega - ib.map_or(0.0, |k| list[k].omega);
            // (The more it carries, the harder its pin is pressed.)
            let load = list[ia].mass + ib.map_or(0.0, |k| list[k].mass);
            let max = AXLE_GRIP * load * 9.81 * DX * h / (DX * DX);
            let imp = (rel / (iia + iib)).clamp(-max, max);
            list[ia].omega -= imp * iia;
            if let Some(k) = ib {
                list[k].omega += imp * iib;
            }
        }
        // ---- Motors: drive the turning speed (with limited torque) ----
        let ke_m = kinetic(&list);
        for (j, &(ia, ib)) in joints.iter().zip(&ji) {
            let Some(target) = j.motor else { continue };
            let rel = list[ia].omega - ib.map_or(0.0, |k| list[k].omega);
            let err = target - rel;
            let (iia, iib) = (
                1.0 / list[ia].inertia,
                ib.map_or(0.0, |k| 1.0 / list[k].inertia),
            );
            // Up to ~2 N·m of torque.
            let max = 2.0 * h / (DX * DX);
            let imp = (err / (iia + iib)).clamp(-max, max);
            list[ia].omega += imp * iia;
            if let Some(k) = ib {
                list[k].omega -= imp * iib;
            }
        }
        work += kinetic(&list) - ke_m;
    }
    let ke_end = kinetic(&list);
    let allowed = (ke_start + work).max(0.0);
    if grab.is_none() && ke_end > allowed + 1e-9 {
        let k = (allowed / ke_end).sqrt() as f32;
        for b in list.iter_mut() {
            b.vel = b.vel.mul(k);
            b.omega *= k;
        }
    }
    let dv = volume_change(&list, &start, regions.len());
    w.bodies.list = list;
    if !frozen {
        w.bodies.regions = regions;
    }
    (dv, start)
}

/// The bodies' energy of motion (J).
fn kinetic(list: &[Body]) -> f64 {
    list.iter()
        .map(|b| {
            let v = b.vel.mul(DX);
            0.5 * b.mass as f64 * (v.x as f64 * v.x as f64 + v.y as f64 * v.y as f64) + 0.5 * (b.inertia * DX * DX) as f64 * (b.omega as f64).powi(2)
        })
        .sum()
}

/// How much each sealed gas space has grown since `start` (m³).
fn volume_change(list: &[Body], start: &[(V2, f32)], n: usize) -> Vec<f32> {
    let mut dv = vec![0.0f32; n];
    for (b, &(p0, a0)) in list.iter().zip(start) {
        let (d, da) = (b.pos.sub(p0).mul(DX), b.angle - a0);
        for &(lab, a, m) in &b.gas {
            if let Some(x) = dv.get_mut(lab as usize) {
                *x += a.dot(d) + m * da;
            }
        }
    }
    dv
}

/// A contact found this substep: body a (index) against b (index, or the
/// world), at offsets ra / rb from their centres, pushed out along n.
struct Touch {
    a: usize,
    b: Option<usize>,
    ra: V2,
    rb: V2,
    n: V2,
}

/// Push bodies' corners out of what they've run into (the world, powders a
/// little, other bodies not on the same axle), with friction.
/// The corners of a body's cells that can touch things (those on an open
/// side), in its own layout, less its centre of mass.
fn open_corners(a: &Body) -> Vec<V2> {
    let mut v = Vec::new();
    for &bk in &a.boundary {
        let c = &a.cells[bk as usize];
        let cc = v2(c.ix as f32 + 0.5, c.iy as f32 + 0.5);
        for (ox, oy) in [(-0.45, -0.45), (0.45, -0.45), (-0.45, 0.45), (0.45, 0.45)] {
            let side_x = if ox < 0.0 { -1 } else { 1 };
            let side_y = if oy < 0.0 { -1 } else { 1 };
            if a.cell_at(c.ix + side_x, c.iy).is_some() && a.cell_at(c.ix, c.iy + side_y).is_some() {
                continue;
            }
            v.push(v2(cc.x + ox, cc.y + oy).sub(a.com));
        }
    }
    v
}

fn solve_contacts(w: &World, list: &[Body], corners: &[Vec<V2>], bands: &[Option<(f32, f32)>], st: &mut [St], joined: &dyn Fn(u16, u16) -> bool, touching: &mut Vec<Touch>) {
    let nb = list.len();
        for ka in 0..nb {
            let a = &list[ka];
            // The pose turns every corner the same way (worked out again
            // only when a contact has turned the body).
            let (mut ang, (mut sn, mut cs)) = (st[ka].angle, st[ka].angle.sin_cos());
            for &d in &corners[ka] {
                if st[ka].angle != ang {
                    ang = st[ka].angle;
                    (sn, cs) = ang.sin_cos();
                }
                let q = d.add(a.com);
                let p = st[ka].pos.add(v2(d.x * cs - d.y * sn, d.x * sn + d.y * cs));
                    let (cx, cy) = (p.x.floor() as i32, p.y.floor() as i32);
                    let Some((other, soft)) = obstacle(w, cx, cy, a.id, joined, a.layer) else {
                        continue;
                    };
                    // A piston only meets what's in the band it sweeps: the
                    // rest is its cylinder's wall, its rail keeps it off that
                    // (so a piston drawn to fit its cylinder slides in it,
                    // even on a slant, where the wall is a staircase whose
                    // steps its corners would catch on).
                    if let (Some(ax), Some((lo, hi))) = (st[ka].axis, bands[ka]) {
                        let d = v2(cx as f32 + 0.5, cy as f32 + 0.5).sub(st[ka].pos).dot(v2(-ax.y, ax.x));
                        if d < lo - 0.35 || d > hi + 0.35 {
                            continue;
                        }
                    }
                    // Out of the obstacle cell by its nearest open side.
                    let p_was = a.to_world_at(q, a.prev_pos, a.prev_angle);
                    let (n, out) = way_out(w, cx, cy, p, p_was, other, a.id, joined, st[ka].pos.sub(p), a.layer);
                    let depth = (out.min(1.0) + 0.002) * if soft { 0.3 } else { 1.0 };
                    let ra = p.sub(st[ka].pos);
                    let ob = if other != 0 {
                        list.iter().position(|b| b.id == other)
                    } else {
                        None
                    };
                    let rb = ob.map(|k| p.sub(st[k].pos)).unwrap_or_default();
                    let wsum = weight(&st[ka], ra, n) + ob.map_or(0.0, |k| weight(&st[k], rb, n));
                    let imp = n.mul(depth / wsum.max(1e-12));
                    apply(&mut st[ka], ra, imp, 1.0);
                    if let Some(k) = ob {
                        apply(&mut st[k], rb, imp, -1.0);
                    }
                    touching.push(Touch { a: ka, b: ob, ra, rb, n });
                    // Friction: hold back sliding along the contact.
                    let pa_new = a.to_world_at(q, st[ka].pos, st[ka].angle);
                    let pa_old = a.to_world_at(q, a.prev_pos, a.prev_angle);
                    let mut slide = pa_new.sub(pa_old);
                    if let Some(k) = ob {
                        let bq = list[k].to_local(p);
                        let pb_new = list[k].to_world_at(bq, st[k].pos, st[k].angle);
                        let pb_old = list[k].to_world_at(bq, list[k].prev_pos, list[k].prev_angle);
                        slide = slide.sub(pb_new.sub(pb_old));
                    }
                    let tang = slide.sub(n.mul(slide.dot(n)));
                    let tl = tang.len();
                    if tl > 1e-6 {
                        let t = tang.mul(1.0 / tl);
                        let ra = pa_new.sub(st[ka].pos);
                        let wsum = weight(&st[ka], ra, t)
                            + ob.map_or(0.0, |k| weight(&st[k], pa_new.sub(st[k].pos), t));
                        let imp = t.mul(-(tl * FRICTION).min(depth * 2.0) / wsum.max(1e-12));
                        apply(&mut st[ka], ra, imp, 1.0);
                        if let Some(k) = ob {
                            let rb = pa_new.sub(st[k].pos);
                            apply(&mut st[k], rb, imp, -1.0);
                        }
                    }
                }
            }
}

/// The band a piston sweeps along its line: how far its cells' centres
/// reach to either side of its centre, across the line (cells).
fn band(b: &Body, ax: V2) -> (f32, f32) {
    let across = v2(-ax.y, ax.x);
    let (mut lo, mut hi) = (f32::MAX, f32::MIN);
    for c in &b.cells {
        let r = v2(c.ix as f32 + 0.5, c.iy as f32 + 0.5).sub(b.com).rot(b.angle);
        let d = r.dot(across);
        lo = lo.min(d);
        hi = hi.max(d);
    }
    (lo, hi)
}

/// Pull axle pins together (a few passes).
fn solve_joints(
    list: &[Body],
    joints: &[Joint],
    ji: &[(usize, Option<usize>)],
    st: &mut [St],
    passes: usize,
) {
    for _ in 0..passes {
        for (j, &(ia, ib)) in joints.iter().zip(ji.iter()) {
            let a = &list[ia];
            let pa = a.to_world_at(j.la, st[ia].pos, st[ia].angle);
            let (pb, sb) = match ib {
                Some(ib) => (
                    list[ib].to_world_at(j.lb, st[ib].pos, st[ib].angle),
                    Some(st[ib]),
                ),
                None => (j.lb, None),
            };
            let d = pa.sub(pb);
            let c = d.len();
            if c < 1e-6 {
                continue;
            }
            let n = d.mul(1.0 / c);
            let ra = pa.sub(st[ia].pos);
            let rb = sb.map(|s| pb.sub(s.pos)).unwrap_or_default();
            let wsum = weight(&st[ia], ra, n) + sb.map_or(0.0, |s| weight(&s, rb, n));
            let p = n.mul(-c / wsum.max(1e-12));
            apply(&mut st[ia], ra, p, 1.0);
            if let Some(ib) = ib {
                apply(&mut st[ib], rb, p, -1.0);
            }
        }
    }
}

/// What's in grid cell (x, y) for a body `me`: None (free), or an
/// obstacle (0 = the world, else another body) and whether it gives
/// (a powder).
fn obstacle(
    w: &World,
    x: i32,
    y: i32,
    me: u16,
    joined: &dyn Fn(u16, u16) -> bool,
    layer: u8,
) -> Option<(u16, bool)> {
    if x < 0 || y < 0 || x >= w.w as i32 || y >= w.h as i32 {
        return if w.settings.edges == Edges::Wrap {
            None
        } else {
            Some((0, false))
        };
    }
    let i = w.idx(x as usize, y as usize);
    if layer > 0 {
        let l = &w.layers[layer as usize - 1];
        let b = l.body[i];
        return match b {
            _ if b == me => None,
            0 if crate::signals::passed_over(l.mat[i]) => None,
            0 if l.mat[i] != EMPTY => Some((0, false)),
            0 => None,
            _ if joined(me, b) => None,
            _ => Some((b, false)),
        };
    }
    let b = w.body[i];
    if b == me {
        return None;
    }
    if b != 0 {
        return if joined(me, b) {
            None
        } else {
            Some((b, false))
        };
    }
    match mat::get(w.mat[i]).kind {
        // Bodies pass over spark plug wire and contacts (a cam brushing
        // them).
        _ if crate::signals::passed_over(w.mat[i]) => None,
        Kind::Solid => Some((0, false)),
        Kind::Powder => Some((0, true)),
        _ => None,
    }
}

/// The shortest way out of obstacle cell (x, y) for point p: through the
/// nearest of its sides that has free space beyond (a direction, and how
/// far). Failing that, towards the free corners, or back into the body.
#[allow(clippy::too_many_arguments)]
fn way_out(w: &World, x: i32, y: i32, p: V2, p_was: V2, other: u16, me: u16, joined: &dyn Fn(u16, u16) -> bool, inward: V2, layer: u8) -> (V2, f32) {
    let free = |dx: i32, dy: i32| match obstacle(w, x + dx, y + dy, me, joined, layer) {
        Some((o, _)) => !(o == other || other == 0),
        None => true,
    };
    let (fx, fy) = (p.x - x as f32, p.y - y as f32);
    let (ox, oy) = (p_was.x - x as f32, p_was.y - y as f32);
    // Back out the way it came in: through a side it crossed this substep
    // (so a corner sliding past a ledge isn't flipped onto the ledge).
    let mut best: Option<(V2, f32)> = None;
    for (dx, dy, d, came) in [(1, 0, 1.0 - fx, ox >= 1.0), (-1, 0, fx, ox <= 0.0), (0, 1, 1.0 - fy, oy >= 1.0), (0, -1, fy, oy <= 0.0)] {
        if came && free(dx, dy) && best.is_none_or(|(_, bd)| d < bd) {
            best = Some((v2(dx as f32, dy as f32), d));
        }
    }
    if let Some(b) = best {
        return b;
    }
    for (dx, dy, d) in [(1, 0, 1.0 - fx), (-1, 0, fx), (0, 1, 1.0 - fy), (0, -1, fy)] {
        if free(dx, dy) && best.is_none_or(|(_, bd)| d < bd) {
            best = Some((v2(dx as f32, dy as f32), d));
        }
    }
    if let Some(b) = best {
        return b;
    }
    let n = open_dir(w, x, y, other, me, joined, inward, layer);
    (n, 1.0)
}

/// The way out of an obstacle cell: towards its free neighbours.
fn open_dir(
    w: &World,
    x: i32,
    y: i32,
    other: u16,
    me: u16,
    joined: &dyn Fn(u16, u16) -> bool,
    inward: V2,
    layer: u8,
) -> V2 {
    let mut n = v2(0.0, 0.0);
    for (dx, dy) in [
        (1, 0),
        (-1, 0),
        (0, 1),
        (0, -1),
        (1, 1),
        (1, -1),
        (-1, 1),
        (-1, -1),
    ] {
        let blocked = match obstacle(w, x + dx, y + dy, me, joined, layer) {
            Some((o, _)) => o == other || other == 0,
            None => false,
        };
        if !blocked {
            let d = v2(dx as f32, dy as f32);
            n = n.add(d.mul(1.0 / d.len()));
        }
    }
    let l = n.len();
    if l > 1e-3 {
        // Snap near-axis normals to the axis (flat floors stay flat).
        let n = n.mul(1.0 / l);
        if n.x.abs() < 0.3 {
            return v2(0.0, n.y.signum());
        }
        if n.y.abs() < 0.3 {
            return v2(n.x.signum(), 0.0);
        }
        n
    } else {
        let l = inward.len();
        if l > 1e-3 {
            inward.mul(1.0 / l)
        } else {
            v2(0.0, -1.0)
        }
    }
}

/// Lift every body out of the grid and stamp it back at its new pose:
/// loose matter in the way is pushed aside, gas squeezed into its
/// neighbours (and warmed by the work), room left behind filled with gas
/// (cooled by the expansion).
///
/// A body on the world goes from where it was (`from`: its pose when the
/// step began) to where it is a cell at a time, clearing its way at each:
/// nothing it passes over is left behind it. What it pushes aside goes to
/// the nearest room it can get to round the body, never through it; with
/// no such room (water shut in under a piston) the body stops where it
/// last had room.
fn restamp(w: &mut World, from: &[(V2, f32)]) {
    w.bodies.shoved.clear();
    // Lift.
    let mut vacated: Vec<usize> = Vec::new();
    let list = std::mem::take(&mut w.bodies.list);
    for b in &list {
        if b.layer > 0 {
            let l = &mut w.layers[b.layer as usize - 1];
            for &(i, _) in &b.stamped {
                let i = i as usize;
                if l.body[i] == b.id {
                    l.body[i] = 0;
                    l.mat[i] = EMPTY;
                    l.aux[i] = 0;
                }
            }
            continue;
        }
        for &(i, _) in &b.stamped {
            let i = i as usize;
            if w.body[i] == b.id {
                w.body[i] = 0;
                w.mat[i] = EMPTY;
                w.latent[i] = 0.0;
                w.fuel[i] = 1.0;
                w.aux[i] = 0;
                w.u[i] = 0.0;
                w.v[i] = 0.0;
                w.gd[i] = 0.0;
                vacated.push(i);
            }
        }
    }
    let mut list = list;
    for (bi, b) in list.iter_mut().enumerate() {
        b.stamped.clear();
        if b.layer > 0 {
            swept_contacts(w, b, from.get(bi).copied());
            let tick = next_tick(w);
            let cand = cover(w, b, tick);
            let l = &mut w.layers[b.layer as usize - 1];
            for (i, k) in cand {
                if l.mat[i] != EMPTY {
                    if l.mat[i] == mat::CONTACT && l.body[i] == 0 {
                        w.contact_hits.push(crate::signals::hit(b.layer, i));
                    }
                    continue;
                }
                let c = &b.cells[k];
                l.mat[i] = c.mat;
                l.aux[i] = c.aux;
                l.t[i] = c.t;
                l.body[i] = b.id;
                b.stamped.push((i as u32, k as u32));
            }
            continue;
        }
        // The way from where it was to where it is, a cell at a time.
        let (p1, a1) = (b.pos, b.angle);
        let (p0, a0) = from.get(bi).copied().unwrap_or((p1, a1));
        let travel = p1.sub(p0).len() + (a1 - a0).abs() * b.reach();
        let n = ((travel / 0.8).ceil() as usize).clamp(1, 32);
        let mut ok = (p0, a0);
        let mut blocked = false;
        for s in 1..=n {
            let t = s as f32 / n as f32;
            b.pos = p0.add(p1.sub(p0).mul(t));
            b.angle = a0 + (a1 - a0) * t;
            let tick = next_tick(w);
            let cand = cover(w, b, tick);
            if !make_room(w, &cand, tick) {
                blocked = true;
                break;
            }
            for &(i, _) in &cand {
                if w.mat[i] == mat::SPARK {
                    w.spark_hits.push(i as u32);
                }
                if w.mat[i] == mat::CONTACT {
                    w.contact_hits.push(crate::signals::hit(0, i));
                }
                if w.body[i] != 0 || is_solid_static(w, i) || !gas_open(w.mat[i]) {
                    continue;
                }
                // The gas here is squeezed into a neighbour (warming as
                // it's squeezed: see `adiabatic`).
                if w.gd[i] > 0.0
                    && let Some(j) = gas_dest(w, i, tick)
                {
                    squeeze(w, i, j);
                }
                w.gd[i] = 0.0;
                if s < n {
                    // Passed over: filled in again behind it below.
                    vacated.push(i);
                }
            }
            ok = (b.pos, b.angle);
        }
        (b.pos, b.angle) = ok;
        if blocked {
            // Up against what can't give: it stops.
            b.vel = v2(0.0, 0.0);
            b.omega = 0.0;
        }
        let tick = next_tick(w);
        let cand = cover(w, b, tick);
        for (i, k) in cand {
            if w.body[i] != 0 || is_solid_static(w, i) {
                // Another body, or the world: it's in the way (the contacts
                // push it out by next step).
                continue;
            }
            let m = w.mat[i];
            if m != EMPTY {
                // (Only if something landed here since its way was cleared:
                // another body's push.)
                match free_near(w, i, tick) {
                    Some(j) => w.swap_cells(i, j),
                    None => w.clear_cell(i),
                }
            }
            if w.gd[i] > 0.0
                && gas_open(w.mat[i])
                && let Some(j) = gas_dest(w, i, tick)
            {
                squeeze(w, i, j);
            }
            let c = &b.cells[k];
            w.mat[i] = c.mat;
            w.t[i] = c.t;
            w.latent[i] = c.latent;
            w.fuel[i] = c.fuel;
            w.aux[i] = c.aux;
            w.gd[i] = -1.0;
            w.body[i] = b.id;
            b.stamped.push((i as u32, k as u32));
        }
    }

    // Room left behind: open, with no gas of its own yet (the space's
    // pressure falls, and the gas cools as it spreads: see `adiabatic`).
    // (In from the gas beside it, row by row: a body that moved several
    // cells leaves a band, all of it part of the space it opened onto.)
    // (A cell passed over in several of the sweep's sub-poses is listed
    // once per pose: once each here.)
    let mut todo: Vec<usize> = vacated.into_iter().filter(|&i| w.body[i] == 0 && mat::gas_open(w.mat[i])).collect();
    {
        let mut once = std::collections::HashSet::new();
        todo.retain(|&i| once.insert(i));
    }
    // (Marked until filled in.)
    w.seen_tick = w.seen_tick.wrapping_add(1).max(1);
    if w.seen_tick == 1 {
        w.seen.fill(0);
    }
    let vt = w.seen_tick;
    for &i in &todo {
        w.seen[i] = vt;
    }
    let vac_mark = |w: &World, j: usize| w.seen[j] == vt;
    let mut refilled: Vec<usize> = Vec::new();
    // (Row by row until none is left that touches gas: a body can move
    // further in a step than any fixed number of rows, and a band left
    // unfilled would count as newly opened, and be given gas from nowhere
    // at the space's pressure.)
    loop {
        let before = todo.len();
        let mut later = Vec::new();
        for &i in &todo {
            let (x, y) = (i % w.w, i / w.w);
            // It joins the space it opens onto: a sealed one if it
            // touches one, else the room, else a small pocket. (Taken from
            // whichever neighbour came first, a row left by a piston beside
            // a notch in its cylinder's wall came out as the notch's, not
            // sealed, and was filled from the air around: a cylinder drawn
            // down filled up with gas from nowhere.)
            let pocket = |w: &World, j: usize| w.label.get(j).is_some_and(|&l| w.bodies.pockets.get(l as usize).copied().unwrap_or(false));
            let rank = |w: &World, j: usize| if w.sealed[j] { 0 } else if !pocket(w, j) { 1 } else { 2 };
            let (mut s, mut n, mut from) = (0.0, 0.0, None::<usize>);
            for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                if let Some(j) = w.nb(x, y, dx, dy)
                    && w.body[j] == 0
                    && w.gd[j] >= 0.0
                    && !vac_mark(w, j)
                    && mat::gas_open(w.mat[j])
                {
                    s += w.gt[j];
                    n += 1.0;
                    if from.is_none_or(|f| rank(w, j) < rank(w, f)) {
                        from = Some(j);
                    }
                }
            }
            let Some(j) = from else {
                later.push(i);
                continue;
            };
            w.gt[i] = s / n;
            if w.mat[i] == EMPTY {
                w.t[i] = w.gt[i];
            }
            w.seen[i] = 0;
            w.sealed[i] = w.sealed[j];
            if w.sealed[i] {
                w.bodies.stray_sealed.push(i as u32);
            }
            w.pr[i] = w.pr[j];
            if pocket(w, j) {
                // A small closed pocket: empty till its gas spreads in.
                w.gd[i] = 0.0;
            } else if !w.sealed[j] {
                // Open to the room: the air around fills it at once.
                w.gd[i] = w.pr[j] * w.settings.ambient / w.t_gas_or_vapour(i).max(1.0);
                refilled.push(i);
            }
        }
        todo = later;
        if todo.is_empty() || todo.len() == before {
            break;
        }
    }
    // Whatever is left touches no gas: an ordinary new opening.
    for i in todo {
        w.gt[i] = w.settings.ambient;
        if w.mat[i] == EMPTY {
            w.t[i] = w.gt[i];
        }
        w.gd[i] = -1.0;
    }
    // The gas a body pushed aside, and the room it left, even out
    // through the space about it (see `even_out`).
    let shoved = std::mem::take(&mut w.bodies.shoved);
    even_out(w, &shoved, &refilled);
    w.bodies.shoved = shoved;
    w.bodies.list = list;
}

/// The gas in cell i pushed into cell j, mixed with j's. (Outside a
/// sealed space, `even_out` then spreads it through the space about; in a
/// sealed space `pressure` does.)
fn squeeze(w: &mut World, i: usize, j: usize) {
    let (gi, gj) = (w.gd[i].max(0.0), w.gd[j].max(0.0));
    let g = gi + gj;
    if !w.sealed[j] && gi > 0.0 {
        w.bodies.shoved.push((j as u32, gi, w.t_gas_or_vapour(i)));
    }
    // (Mixed by amount, sealed space or not: its heat is the sum of
    // theirs. Added to a sealed space at that space's temperature, cold
    // gas swept into a hot space came out hot: heat from nowhere.)
    if g > 0.0 && w.settings.gas_heat {
        let ti = w.t_gas_or_vapour(i).max(1.0);
        let tj = w.t_gas_or_vapour(j).max(1.0);
        set_gas_t(w, j, (gi * ti + gj * tj) / g);
    }
    w.gd[j] = g;
    w.pr[j] = g * w.t_gas_or_vapour(j).max(1.0) / w.settings.ambient;
}

/// How far (cells) the push or pull of a moving body on the open gas
/// evens out within one go, and at most how many cells.
const EVEN_REACH: u16 = 40;
const EVEN_MAX: usize = 40_000;

/// Sound is far faster than anything here moves (the slowed sound of the
/// air step isn't, so it can't be left to that): the gas a body pushed
/// aside this step, and the room it left, even out at once through the
/// open space about it, out to EVEN_REACH. Each connected pocket of that
/// space comes to one pressure, its gas and its heat kept (`settle`); the
/// room left behind fills from the pocket it opens onto, if any (not from
/// across the body). A piston a whole stroke a step spreads its cylinder's
/// charge evenly, as a real one does, instead of packing the gas it sweeps
/// into one hot thin layer against its crown. A sealed space just opened (a
/// port uncovered) evens out with the air it opens onto the same way.
fn even_out(w: &mut World, shoved: &[(u32, f32, f32)], refilled: &[usize]) {
    let amb = w.settings.ambient;
    // The room left behind: nothing in it yet.
    for &i in refilled {
        w.gd[i] = 0.0;
    }
    let open = |w: &World, j: usize| w.body[j] == 0 && w.gd[j] >= 0.0 && !w.sealed[j] && mat::gas_open(w.mat[j]);
    let mut seeds: Vec<usize> = shoved.iter().map(|s| s.0 as usize).chain(refilled.iter().copied()).filter(|&j| open(w, j)).collect();
    if seeds.is_empty() {
        return;
    }
    let n = w.mat.len();
    let mut mark = std::mem::take(&mut w.bodies.even_mark);
    let mut depth = std::mem::take(&mut w.bodies.even_depth);
    if mark.len() != n {
        mark = vec![0; n];
        depth = vec![0; n];
        w.bodies.even_tick = 0;
    }
    if w.bodies.even_tick > u32::MAX - 8 {
        mark.fill(0);
        w.bodies.even_tick = 0;
    }
    let reach = w.bodies.even_tick + 3;
    let done = reach + 1;
    let room = reach + 2;
    w.bodies.even_tick = room;
    // (Marks: reach / done for cells in reach, `room` kept apart in a
    // list: the room left behind.)
    let is_room = |i: usize, rooms: &[usize]| rooms.binary_search(&i).is_ok();
    let mut rooms: Vec<usize> = refilled.to_vec();
    rooms.sort_unstable();
    rooms.dedup();
    let _ = room;
    seeds.sort_unstable();
    seeds.dedup();
    // The space within reach (by steps through open gas from where the
    // body touched it), then its connected pockets.
    let mut q: std::collections::VecDeque<usize> = std::collections::VecDeque::new();
    let mut count = 0usize;
    for &j in &seeds {
        mark[j] = reach;
        depth[j] = 0;
        q.push_back(j);
        count += 1;
    }
    while let Some(i) = q.pop_front() {
        let d = depth[i];
        if d >= EVEN_REACH || count >= EVEN_MAX {
            continue;
        }
        let (x, y) = (i % w.w, i / w.w);
        for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            if let Some(j) = w.nb(x, y, dx, dy)
                && mark[j] != reach
                && open(w, j)
            {
                mark[j] = reach;
                depth[j] = d + 1;
                q.push_back(j);
                count += 1;
            }
        }
    }
    let mut pocket: Vec<usize> = Vec::new();
    for &s0 in &seeds {
        if mark[s0] != reach {
            continue;
        }
        pocket.clear();
        mark[s0] = done;
        pocket.push(s0);
        let mut k = 0;
        while k < pocket.len() {
            let i = pocket[k];
            k += 1;
            let (x, y) = (i % w.w, i / w.w);
            for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                if let Some(j) = w.nb(x, y, dx, dy)
                    && mark[j] == reach
                {
                    mark[j] = done;
                    pocket.push(j);
                }
            }
        }
        let (mut m, mut e) = (0.0f64, 0.0f64);
        for &i in &pocket {
            if is_room(i, &rooms) {
                continue;
            }
            let a = w.gd[i].max(0.0) as f64;
            m += a;
            e += a * w.t_gas_or_vapour(i).max(1.0) as f64;
        }
        if m <= 1e-9 {
            continue;
        }
        // Its gas and heat spread through the room it has now: P·V, the
        // heat, kept. (The work a body does on the open air, or it on the
        // body, is the air's push on it: `open_push`. Given to the gas
        // here as well, as P·dV, it came back over a turn as more than it
        // cost: an engine with nothing in it wound itself up.)
        let p1 = e / (pocket.len() as f64 * amb as f64);
        settle(w, &pocket, m, p1);
    }
    w.bodies.even_mark = mark;
    w.bodies.even_depth = depth;
}

/// Gas amount m spread through `cells` at one pressure p (atm): each
/// cell's gas keeps its warmth relative to the rest (a cell with next to
/// no gas, or none, takes the mean), all scaled together so the amount
/// comes to m. The heat is then p·amb per cell, whatever the
/// temperatures were: a space evens out keeping both its gas and its heat. (Shared out by 1/T alone, a nearly
/// empty cell drawn down to a few kelvin took most of a space's gas when
/// it joined it, and the space's heat with it; or, refilled, made gas.)
fn settle(w: &mut World, cells: &[usize], m: f64, p: f64) {
    if cells.is_empty() || m <= 0.0 {
        return;
    }
    let amb = w.settings.ambient as f64;
    let n = cells.len() as f64;
    // Each cell's own temperature counts by how much gas it has: a cell
    // with next to none (or none) takes the mean of the rest. (Not warmed
    // by how far it's squeezed either: kept warm, or warmed, a wisp beside
    // a piston ratcheted up to thousands of K, a little every stroke.)
    let (mut e, mut mm) = (0.0f64, 0.0f64);
    for &i in cells {
        let a = (w.gd[i] as f64).max(0.0);
        e += a * w.t_gas_or_vapour(i).max(1.0) as f64;
        mm += a;
    }
    let t_mean = if mm > 0.0 { e / mm } else { p * amb * n / m };
    let c = 0.25 * m / n;
    let mut inv = 0.0f64;
    let rel: Vec<f64> = cells
        .iter()
        .map(|&i| {
            let a = (w.gd[i] as f64).max(0.0);
            let t = w.t_gas_or_vapour(i).max(1.0) as f64;
            let r = (a * t + c * t_mean) / (a + c);
            inv += 1.0 / r;
            r
        })
        .collect();
    // Σ p·amb/(s·rel) = m.
    let s = p * amb * inv / m;
    for (&i, &r) in cells.iter().zip(&rel) {
        let t = (r * s).max(1.0);
        set_gas_t(w, i, t as f32);
        w.gd[i] = (p * amb / t) as f32;
        w.pr[i] = p as f32;
    }
}

/// A cell's gas temperature (a vapour's is its own; empty space's matter
/// is its gas).
fn set_gas_t(w: &mut World, i: usize, t: f32) {
    if mat::get(w.mat[i]).kind == Kind::Gas {
        w.t[i] = t;
    } else {
        w.gt[i] = t;
        if w.mat[i] == EMPTY {
            w.t[i] = t;
        }
    }
}

/// A fresh mark for the cells a body is about to cover.
fn next_tick(w: &mut World) -> u32 {
    w.claim_tick = w.claim_tick.wrapping_add(1).max(1);
    if w.claim_tick == 1 {
        w.claim.fill(0);
    }
    w.claim_tick
}

/// The grid cells body b covers where it is now (each with the cell of
/// the body there), marked with `tick`.
/// Contacts on a parts layer that a body brushed on its way from where it
/// was (a cam at speed can sweep past a contact between one go and the
/// next): it touched one if, at some point along the way, it covered a
/// cell beside it.
fn swept_contacts(w: &mut World, b: &Body, from: Option<(V2, f32)>) {
    let Some((p0, a0)) = from else { return };
    let (p1, a1) = (b.pos, b.angle);
    let reach = b.reach();
    let travel = p1.sub(p0).len() + (a1 - a0).abs() * reach;
    if travel < 0.5 {
        return;
    }
    let near: Vec<usize> = w
        .sensors
        .iter()
        .filter(|e| e.layer == b.layer && w.mat_at(**e) == mat::CONTACT)
        .map(|e| e.cell as usize)
        .filter(|&i| {
            let c = v2((i % w.w) as f32 + 0.5, (i / w.w) as f32 + 0.5);
            c.sub(p0).len().min(c.sub(p1).len()) < reach + travel + 2.0
        })
        .collect();
    if near.is_empty() {
        return;
    }
    let n = ((travel / 0.8).ceil() as usize).clamp(1, 256);
    for &i in &near {
        let c = v2((i % w.w) as f32 + 0.5, (i / w.w) as f32 + 0.5);
        for s in 1..n {
            let t = s as f32 / n as f32;
            let pos = p0.add(p1.sub(p0).mul(t));
            let angle = a0 + (a1 - a0) * t;
            let hit = crate::devices::DIRS.iter().any(|&(dx, dy)| {
                let q = c.add(v2(dx as f32, dy as f32)).sub(pos).rot(-angle).add(b.com);
                b.cell_at(q.x.floor() as i32, q.y.floor() as i32).is_some()
            });
            if hit {
                w.contact_hits.push(crate::signals::hit(b.layer, i));
                break;
            }
        }
    }
}

fn cover(w: &mut World, b: &Body, tick: u32) -> Vec<(usize, usize)> {
    // Where its layout lands, by sampling back from the grid.
    let corners = [v2(0.0, 0.0), v2(b.lw as f32, 0.0), v2(0.0, b.lh as f32), v2(b.lw as f32, b.lh as f32)].map(|q| b.to_world(q));
    let lo = |f: fn(&V2) -> f32| corners.iter().map(f).fold(f32::MAX, f32::min).floor().max(0.0) as i32;
    let x0 = lo(|p| p.x);
    let y0 = lo(|p| p.y);
    let x1 = corners.iter().map(|p| p.x).fold(f32::MIN, f32::max).ceil().min(w.w as f32) as i32;
    let y1 = corners.iter().map(|p| p.y).fold(f32::MIN, f32::max).ceil().min(w.h as f32) as i32;
    let mut cand = Vec::new();
    for y in y0..y1 {
        for x in x0..x1 {
            let q = b.to_local(v2(x as f32 + 0.5, y as f32 + 0.5));
            if let Some(k) = b.cell_at(q.x.floor() as i32, q.y.floor() as i32) {
                let i = w.idx(x as usize, y as usize);
                cand.push((i, k));
                w.claim[i] = tick;
            }
        }
    }
    cand
}

/// How many cells a search for room may look through.
const ROOM_SEARCH: usize = 6000;

/// Clear the loose matter out of the cells a body is about to cover
/// (marked `tick`): each to the nearest empty cell it could get to round
/// the body (through empty space, liquids, powders: never through the
/// body, walls or other bodies). False, moving nothing, if there isn't
/// room for the liquids and powders (they can't be squeezed); a vapour
/// with nowhere to go is squeezed into the gas (lost).
fn make_room(w: &mut World, cand: &[(usize, usize)], tick: u32) -> bool {
    let mut solid: Vec<usize> = Vec::new();
    let mut vapour: Vec<usize> = Vec::new();
    for &(i, _) in cand {
        let m = w.mat[i];
        if m == EMPTY || w.body[i] != 0 || is_solid_static(w, i) {
            continue;
        }
        if mat::get(m).kind == Kind::Gas {
            vapour.push(i);
        } else {
            solid.push(i);
        }
    }
    if solid.is_empty() && vapour.is_empty() {
        return true;
    }
    // A vapour in a known gas space is scattered through it (a gas
    // squeezed stays mixed, not shovelled up against a wall).
    let lab_known = w.label.len() == w.mat.len();
    let mut rest = Vec::new();
    for i in vapour {
        if lab_known && w.label[i] != 0 {
            if let Some(j) = scatter(w, i, tick) {
                w.swap_cells(i, j);
                continue;
            }
        }
        rest.push(i);
    }
    let vapour = rest;
    let need = solid.len() + vapour.len();
    if need == 0 {
        return true;
    }
    // Out from all of them at once, nearest room first.
    w.seen_tick = w.seen_tick.wrapping_add(1).max(1);
    if w.seen_tick == 1 {
        w.seen.fill(0);
    }
    let st = w.seen_tick;
    let mut queue: Vec<u32> = Vec::with_capacity(256);
    for &i in solid.iter().chain(&vapour) {
        w.seen[i] = st;
        queue.push(i as u32);
    }
    let mut room: Vec<usize> = Vec::new();
    let mut head = 0;
    while head < queue.len() && room.len() < need && queue.len() < ROOM_SEARCH {
        let i = queue[head] as usize;
        head += 1;
        let (x, y) = (i % w.w, i / w.w);
        for (dx, dy) in [(0, -1), (1, 0), (-1, 0), (0, 1)] {
            let Some(j) = w.nb(x, y, dx, dy) else { continue };
            if w.seen[j] == st {
                continue;
            }
            w.seen[j] = st;
            if w.claim[j] == tick || w.body[j] != 0 || is_solid_static(w, j) {
                continue;
            }
            if w.mat[j] == EMPTY {
                room.push(j);
            }
            queue.push(j as u32);
        }
    }
    if room.len() < solid.len() {
        return false;
    }
    let mut room = room.into_iter();
    for i in solid.into_iter().chain(vapour) {
        match room.next() {
            Some(j) => w.swap_cells(i, j),
            None => w.clear_cell(i),
        }
    }
    true
}

/// Where gas squeezed out of cell i by a body goes: the nearest open cell
/// (within 8) that isn't being covered.
fn gas_dest(w: &World, i: usize, tick: u32) -> Option<usize> {
    let (x, y) = ((i % w.w) as i32, (i / w.w) as i32);
    for r in 1..=8i32 {
        let mut best: Option<(usize, i32)> = None;
        for dy in -r..=r {
            for dx in -r..=r {
                if dx.abs() != r && dy.abs() != r {
                    continue;
                }
                let Some(j) = w.nb(x as usize, y as usize, dx, dy) else {
                    continue;
                };
                // Into the same gas space only (not through a wall): the
                // same sealed space, or the open air. (An open space is
                // only partly labelled, `pressure`; by label alone, gas
                // ahead of a body could go nowhere, and was lost: the body
                // drew itself on into the hole it left.)
                let same = w.label.len() != w.mat.len() || w.label[j] == w.label[i] || (!w.sealed[i] && !w.sealed[j]);
                if same
                    && w.body[j] == 0
                    && w.claim[j] != tick
                    && w.gd[j] >= 0.0
                    && gas_open(w.mat[j])
                {
                    let d = dx * dx + dy * dy;
                    if best.is_none_or(|(_, bd)| d < bd) {
                        best = Some((j, d));
                    }
                }
            }
        }
        if let Some((j, _)) = best {
            return Some(j);
        }
    }
    None
}

/// A random empty cell in the same gas space as i, within 16 cells.
fn scatter(w: &mut World, i: usize, tick: u32) -> Option<usize> {
    let lab = if w.label.len() == w.mat.len() { w.label[i] } else { 0 };
    let (x, y) = (i % w.w, i / w.w);
    for _ in 0..24 {
        let dx = (w.rng.f32() * 33.0) as i32 - 16;
        let dy = (w.rng.f32() * 33.0) as i32 - 16;
        let Some(j) = w.nb(x, y, dx, dy) else { continue };
        if w.mat[j] == EMPTY && w.body[j] == 0 && w.claim[j] != tick && (lab == 0 || w.label[j] == lab) {
            return Some(j);
        }
    }
    None
}

/// The nearest empty cell to i (within 4 cells) not taken by the body
/// being stamped.
fn free_near(w: &World, i: usize, tick: u32) -> Option<usize> {
    let (x, y) = ((i % w.w) as i32, (i / w.w) as i32);
    for r in 1..=4i32 {
        for dy in -r..=r {
            for dx in -r..=r {
                if dx.abs() != r && dy.abs() != r {
                    continue;
                }
                let Some(j) = w.nb(x as usize, y as usize, dx, dy) else {
                    continue;
                };
                if w.mat[j] == EMPTY && w.body[j] == 0 && w.claim[j] != tick {
                    return Some(j);
                }
            }
        }
    }
    None
}

/// After a resize or load: rebuild which grid cells each body covers from
/// the grid's markers.
pub fn reindex(w: &mut World) {
    let mut list = std::mem::take(&mut w.bodies.list);
    for b in list.iter_mut() {
        b.stamped.clear();
    }
    let ww = w.w;
    for layer in 0..crate::world::LAYERS {
        let grid = if layer == 0 { &mut w.body } else { &mut w.layers[layer - 1].body };
        for i in 0..grid.len() {
            let id = grid[i];
            if id == 0 {
                continue;
            }
            let Some(b) = list.iter_mut().find(|b| b.id == id && b.layer as usize == layer) else {
                grid[i] = 0;
                continue;
            };
            let q = b.to_local(v2((i % ww) as f32 + 0.5, (i / ww) as f32 + 0.5));
            match b.cell_at(q.x.floor() as i32, q.y.floor() as i32) {
                Some(k) => b.stamped.push((i as u32, k as u32)),
                None => grid[i] = 0,
            }
        }
    }
    w.bodies.list = list;
}

/// Move every body by (dx, dy) cells (the world was resized).
pub fn shift(b: &mut Bodies, dx: f32, dy: f32) {
    for x in b.list.iter_mut() {
        x.pos = x.pos.add(v2(dx, dy));
        x.prev_pos = x.pos;
    }
    for j in b.joints.iter_mut() {
        if j.b == 0 {
            j.lb = j.lb.add(v2(dx, dy));
        }
    }
}

// ---------------------------------------------------------------- saving

pub fn write(b: &Bodies, o: &mut Vec<u8>) {
    let f = |o: &mut Vec<u8>, x: f32| o.extend_from_slice(&x.to_le_bytes());
    o.extend_from_slice(&(b.list.len() as u32).to_le_bytes());
    for x in &b.list {
        o.extend_from_slice(&x.id.to_le_bytes());
        for v in [
            x.pos.x, x.pos.y, x.angle, x.vel.x, x.vel.y, x.omega, x.com.x, x.com.y,
        ] {
            f(o, v);
        }
        let tilted = x.upright && x.slide != 0.0;
        o.push(x.upright as u8 | (x.layer << 1) | (tilted as u8) << 4);
        if tilted {
            f(o, x.slide);
        }
        o.extend_from_slice(&(x.cells.len() as u32).to_le_bytes());
        for c in &x.cells {
            o.extend_from_slice(&(c.ix as i16).to_le_bytes());
            o.extend_from_slice(&(c.iy as i16).to_le_bytes());
            o.push(c.mat);
            for v in [c.t, c.latent, c.fuel] {
                f(o, v);
            }
            o.extend_from_slice(&c.aux.to_le_bytes());
        }
    }
    o.extend_from_slice(&(b.joints.len() as u32).to_le_bytes());
    for j in &b.joints {
        o.extend_from_slice(&j.a.to_le_bytes());
        o.extend_from_slice(&j.b.to_le_bytes());
        for v in [j.la.x, j.la.y, j.lb.x, j.lb.y, j.motor.unwrap_or(f32::NAN)] {
            f(o, v);
        }
    }
}

pub fn read(r: &mut &[u8]) -> Option<Bodies> {
    fn take<'a>(r: &mut &'a [u8], n: usize) -> Option<&'a [u8]> {
        if r.len() < n {
            return None;
        }
        let (a, b) = r.split_at(n);
        *r = b;
        Some(a)
    }
    let u32_ = |r: &mut &[u8]| take(r, 4).map(|b| u32::from_le_bytes(b.try_into().unwrap()));
    let u16_ = |r: &mut &[u8]| take(r, 2).map(|b| u16::from_le_bytes(b.try_into().unwrap()));
    let f32_ = |r: &mut &[u8]| take(r, 4).map(|b| f32::from_le_bytes(b.try_into().unwrap()));
    let mut out = Bodies::default();
    let nb = u32_(r)? as usize;
    for _ in 0..nb.min(10_000) {
        let id = u16_(r)?;
        let mut v = [0.0f32; 8];
        for x in v.iter_mut() {
            *x = f32_(r)?;
        }
        let flags = take(r, 1)?[0];
        let (up, layer) = (flags & 1 != 0, (((flags >> 1) & 7) as usize).min(crate::world::LAYERS - 1) as u8);
        let slide = if flags & 16 != 0 { f32_(r)? } else { 0.0 };
        let nc = u32_(r)? as usize;
        let mut cells = Vec::with_capacity(nc.min(1 << 20));
        for _ in 0..nc {
            let ix = i16::from_le_bytes(take(r, 2)?.try_into().unwrap()) as i32;
            let iy = i16::from_le_bytes(take(r, 2)?.try_into().unwrap()) as i32;
            let m = take(r, 1)?[0];
            let (t, latent, fuel) = (f32_(r)?, f32_(r)?, f32_(r)?);
            let aux = u16_(r)?;
            if m as usize >= mat::count() || ix < 0 || iy < 0 {
                continue;
            }
            cells.push(BCell {
                ix,
                iy,
                mat: m,
                t,
                latent,
                fuel,
                aux,
            });
        }
        if cells.is_empty() {
            continue;
        }
        let mut b = Body {
            id,
            cells,
            lw: 1,
            lh: 1,
            grid: Vec::new(),
            com: v2(v[6], v[7]),
            mass: 0.0,
            inertia: 0.0,
            pos: v2(v[0], v[1]),
            angle: v[2],
            vel: v2(v[3], v[4]),
            omega: v[5],
            prev_pos: v2(v[0], v[1]),
            prev_angle: v[2],
            boundary: Vec::new(),
            stamped: Vec::new(),
            force: v2(0.0, 0.0),
            torque: 0.0,
            drag: 0.0,
            upright: up,
            slide,
            layer,
            gas: Vec::new(),
        };
        b.rebuild();
        out.next = out.next.max(id);
        out.list.push(b);
    }
    let nj = u32_(r)? as usize;
    for _ in 0..nj.min(100_000) {
        let (a, b) = (u16_(r)?, u16_(r)?);
        let (lax, lay, lbx, lby, m) = (f32_(r)?, f32_(r)?, f32_(r)?, f32_(r)?, f32_(r)?);
        out.joints.push(Joint {
            a,
            b,
            la: v2(lax, lay),
            lb: v2(lbx, lby),
            motor: (!m.is_nan()).then_some(m),
        });
    }
    Some(out)
}

