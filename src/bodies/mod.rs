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

mod gas;
mod solve;
mod stamp;
use gas::*;
use solve::*;
use stamp::*;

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

/// One face of a body's cell (x, y), onto the neighbouring cell j (along
/// dx, dy) that isn't the body's own.
#[derive(Clone, Copy)]
struct Face {
    x: usize,
    y: usize,
    dx: i32,
    dy: i32,
    j: usize,
}

impl Face {
    /// Its midpoint (cells).
    fn at(&self) -> V2 {
        v2(self.x as f32 + 0.5 + self.dx as f32 * 0.5, self.y as f32 + 0.5 + self.dy as f32 * 0.5)
    }

    /// Its area (m²) as a vector pointing into the body: the way gas on it
    /// pushes.
    fn inward(&self) -> V2 {
        v2(-self.dx as f32, -self.dy as f32).mul(FACE)
    }

    /// The turning moment arm of a push on it about `pos` (per unit
    /// pressure: m³).
    fn moment(&self, pos: V2) -> f32 {
        self.at().sub(pos).mul(DX).cross(self.inward())
    }
}

/// The faces of the cells a body is stamped on that face something else
/// (the cell on the other side isn't its own), cell by cell.
fn faces<'a>(w: &'a World, stamped: &'a [(u32, u32)], id: u16) -> impl Iterator<Item = Face> + 'a {
    stamped.iter().flat_map(move |&(i, _)| {
        let i = i as usize;
        let (x, y) = (i % w.w, i / w.w);
        [(1i32, 0i32), (-1, 0), (0, 1), (0, -1)].into_iter().filter_map(move |(dx, dy)| {
            let j = w.nb(x, y, dx, dy)?;
            (w.body[j] != id).then_some(Face { x, y, dx, dy, j })
        })
    })
}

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
            (l.mat[i], l.t[i], l.latent[i], l.fuel[i], l.aux[i])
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
    mark_bodies(w);
}

/// The bodies and the sealed spaces beside them kept awake (the gas
/// about a body is worked in many places).
fn mark_bodies(w: &mut World) {
    for b in &w.bodies.list {
        for &(i, _) in &b.stamped {
            w.mark(i as usize);
        }
    }
    for &i in &w.bodies.sealed_cells {
        w.mark(i as usize);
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
        w.wake_all();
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
    mark_bodies(w);
}

/// a − b as an angle in (−π, π].
fn ang_diff(a: f32, b: f32) -> f32 {
    let d = (a - b).rem_euclid(std::f32::consts::TAU);
    if d > std::f32::consts::PI { d - std::f32::consts::TAU } else { d }
}

impl Body {
    /// The line a piston slides along (a unit vector), or None: free.
    pub fn axis(&self) -> Option<V2> {
        self.upright.then(|| v2(self.slide.sin(), self.slide.cos()))
    }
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
            o.extend_from_slice(&c.mat.to_le_bytes());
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

/// `wide`: materials as two bytes (saves from version 5), else one.
pub fn read(r: &mut &[u8], wide: bool) -> Option<Bodies> {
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
            let m: mat::Mat = if wide { u16_(r)? } else { take(r, 1)?[0] as mat::Mat };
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

