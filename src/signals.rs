//! Signals: sensors (contacts, switches, clocks, heat sensors) switch the
//! devices linked to them (heaters, coolers, fans, pumps, spawners, drains,
//! spark plugs, valves). The links are virtual wires: nothing drawn in the
//! world, nothing in the way.
//!
//! A link joins a stretch of a sensor (all its connected cells of the same
//! kind) to a stretch of a device. A device with links runs while any of
//! them is on (a link can be flipped: on while its sensor is off); a
//! device without links runs all the time, as before. A spark plug fires
//! as its signal comes on.

use crate::mat::{self, *};
use crate::world::World;
use std::collections::HashMap;

/// Set in a linked device's aux while its signal is off (it stops).
pub const OFF: u16 = 0x8000;
/// Set in a sensor's aux while it's on (heat sensors, clocks); a switch
/// keeps its state in bit 0.
pub const LIT: u16 = 0x8000;
/// A spark plug's signal was on last step (it fires as it comes on).
const WAS: u16 = 0x4000;

/// A sensor or a device's cell (layer 0: the world).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub struct End {
    pub layer: u8,
    pub cell: u32,
}

/// A virtual wire from a sensor to a device.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Link {
    pub from: End,
    pub to: End,
    /// On while its sensor is off.
    pub flip: bool,
}

/// Sensors: what a link starts from.
pub fn is_sensor(m: Mat) -> bool {
    matches!(m, CONTACT | SWITCH | CLOCK | DETECTOR)
}

/// Devices a link can switch.
pub fn is_switched(m: Mat) -> bool {
    matches!(m, HEATER | COOLER | SPAWNER | DRAIN | FAN | PUMP | SPARK | VALVE | VALVE_OPEN)
}

/// Can go on a parts layer (needs no heat or air).
pub fn on_parts(m: Mat) -> bool {
    matches!(m, CONTACT | SWITCH | CLOCK)
}

/// Moving objects pass over it (it only feels them).
pub fn passed_over(m: Mat) -> bool {
    m == SPARK || m == CONTACT
}

/// Cells of one stretch are those of the same kind (an open valve is
/// still a valve).
fn kind(m: Mat) -> Mat {
    if m == VALVE_OPEN { VALVE } else { m }
}

/// Is this sensor cell on? (Its own state: contacts and clocks are worked
/// out each step.)
pub fn lit(m: Mat, aux: u16) -> bool {
    match m {
        SWITCH => aux & 1 != 0,
        CONTACT => aux > 0,
        CLOCK | DETECTOR => aux & LIT != 0,
        _ => false,
    }
}

impl World {
    pub fn mat_at(&self, e: End) -> Mat {
        if (e.cell as usize) >= self.mat.len() {
            return EMPTY;
        }
        self.mat_on(e.layer, e.cell as usize)
    }

    pub fn aux_of(&self, e: End) -> u16 {
        self.aux_at(e)
    }

    /// Set a cell's aux (a switch's state), redrawing its layer.
    pub fn set_aux_of(&mut self, e: End, a: u16) {
        *self.aux_mut(e) = a;
        if e.layer > 0 {
            let l = &mut self.layers[e.layer as usize - 1];
            l.rev = l.rev.wrapping_add(1);
        }
    }

    fn aux_at(&self, e: End) -> u16 {
        if e.layer == 0 { self.aux[e.cell as usize] } else { self.layers[e.layer as usize - 1].aux[e.cell as usize] }
    }

    fn aux_mut(&mut self, e: End) -> &mut u16 {
        if e.layer == 0 { &mut self.aux[e.cell as usize] } else { &mut self.layers[e.layer as usize - 1].aux[e.cell as usize] }
    }

    /// The stretch e is in: its connected cells of the same kind, on its
    /// layer (and not part of a moving object).
    pub fn stretch(&self, e: End) -> Vec<End> {
        let k = kind(self.mat_at(e));
        if k == EMPTY {
            return Vec::new();
        }
        let n = self.mat.len();
        let mut seen = std::collections::HashSet::new();
        let mut out = Vec::new();
        let mut stack = vec![e.cell as usize];
        seen.insert(e.cell as usize);
        while let Some(i) = stack.pop() {
            out.push(End { layer: e.layer, cell: i as u32 });
            let (x, y) = (i % self.w, i / self.w);
            for (dx, dy) in crate::devices::DIRS {
                let Some(j) = self.nb(x, y, dx, dy) else { continue };
                if j < n && !seen.contains(&j) && kind(self.mat_on(e.layer, j)) == k && self.body_on(e.layer, j) == 0 {
                    seen.insert(j);
                    stack.push(j);
                }
            }
            if out.len() > 20_000 {
                break;
            }
        }
        out
    }

    /// Link a sensor to a device (either way round). Err: why not.
    pub fn link(&mut self, a: End, b: End) -> Result<(), &'static str> {
        let (ma, mb) = (self.mat_at(a), self.mat_at(b));
        let (from, to) = if is_sensor(ma) && is_switched(mb) {
            (a, b)
        } else if is_sensor(mb) && is_switched(ma) {
            (b, a)
        } else if is_sensor(ma) && is_sensor(mb) {
            return Err("those are both sensors: link a sensor to a device");
        } else {
            return Err("link a sensor (contact, switch, clock, heat sensor) to a device");
        };
        let (sf, st) = (self.stretch(from), self.stretch(to));
        if self.links.iter().any(|l| sf.contains(&l.from) && st.contains(&l.to)) {
            return Err("those are linked already");
        }
        self.links.push(Link { from, to, flip: false });
        Ok(())
    }
}

/// Is any cell `f`? (A quick look: branch-free over chunks.)
fn has(mats: &[Mat], f: impl Fn(Mat) -> bool + Copy) -> bool {
    mats.chunks(4096).any(|c| c.iter().fold(false, |a, &m| a | f(m)))
}

/// Contacts touched by a moving object this step (bodies::restamp adds
/// those passed over): (layer << 24) | cell.
pub fn hit(layer: u8, cell: usize) -> u32 {
    (layer as u32) << 24 | cell as u32
}

/// One step: sensors, then the devices linked to them.
pub fn step(w: &mut World) {
    let hits: Vec<u32> = std::mem::take(&mut w.contact_hits);
    // ---- Sensors ----
    let frame = w.frame;
    let any_body = !w.bodies.is_empty();
    // Where the sensors are (looked for again after an edit, and twice a
    // second for anything else: a sensor melting, a paste).
    if w.sensors_at.is_none_or(|f| frame.wrapping_sub(f) >= 30) {
        w.sensors.clear();
        for layer in 0..crate::world::LAYERS as u8 {
            let mats: &[Mat] = if layer == 0 { &w.mat } else { &w.layers[layer as usize - 1].mat };
            if !has(mats, |m| (CONTACT..=CLOCK).contains(&m) | (m == DETECTOR)) {
                continue;
            }
            let found = mats.iter().enumerate().filter(|&(_, &m)| m == CONTACT || m == CLOCK || m == DETECTOR);
            w.sensors.extend(found.map(|(i, _)| End { layer, cell: i as u32 }));
        }
        w.sensors_at = Some(frame);
    }
    let mut redraw = [false; crate::world::LAYERS];
    let sensors = std::mem::take(&mut w.sensors);
    for &e in &sensors {
        let (layer, i) = (e.layer, e.cell as usize);
        let m = w.mat_on(layer, i);
        if !(m == CONTACT || m == CLOCK || m == DETECTOR) {
            continue;
        }
        let a = w.aux_at(e);
        let na = match m {
            CONTACT => {
                let (x, y) = (i % w.w, i / w.w);
                let touched = any_body && crate::devices::DIRS.iter().any(|&(dx, dy)| w.nb(x, y, dx, dy).is_some_and(|j| w.body_on(layer, j) != 0));
                // On for a moment after (a quick brush still counts).
                if touched { 6 } else { a.saturating_sub(1) }
            }
            CLOCK => {
                let period = (a & !LIT).max(2) as u32;
                let on = frame % period < period / 2;
                (a & !LIT) | if on { LIT } else { 0 }
            }
            _ => {
                let set = a & !LIT;
                let on = set > 0 && layer == 0 && w.t[i] >= set as f32;
                set | if on { LIT } else { 0 }
            }
        };
        if na != a {
            redraw[layer as usize] |= lit(m, na) != lit(m, a);
            *w.aux_mut(e) = na;
        }
    }
    w.sensors = sensors;
    for (k, l) in w.layers.iter_mut().enumerate() {
        if redraw[k + 1] {
            l.rev = l.rev.wrapping_add(1);
        }
    }
    for h in hits {
        let e = End { layer: (h >> 24) as u8, cell: h & 0xff_ffff };
        if w.mat_at(e) == CONTACT {
            let was = lit(CONTACT, w.aux_at(e));
            *w.aux_mut(e) = 6;
            if !was && e.layer > 0 {
                let l = &mut w.layers[e.layer as usize - 1];
                l.rev = l.rev.wrapping_add(1);
            }
        }
    }
    // ---- Links ----
    // Dead links (an end gone) go.
    let mut links = std::mem::take(&mut w.links);
    links.retain(|l| is_sensor(w.mat_at(l.from)) && is_switched(w.mat_at(l.to)));
    w.links = links;
    // Devices linked last step are free again unless still linked.
    let before = std::mem::take(&mut w.switched);
    if w.links.is_empty() {
        for e in before {
            if is_switched(w.mat_at(e)) {
                let a = w.aux_at(e);
                *w.aux_mut(e) = a & !OFF;
                if w.mat_at(e) == VALVE_OPEN {
                    // Unlinked, a valve shuts.
                    set_valve(w, e, false);
                }
            }
        }
        return;
    }
    let mut sensor_on: HashMap<End, bool> = HashMap::new();
    let mut device: HashMap<End, (Vec<End>, bool)> = HashMap::new();
    let mut stretch_of: HashMap<End, End> = HashMap::new();
    for l in w.links.clone() {
        let on = match sensor_on.get(&l.from) {
            Some(&v) => v,
            None => {
                let s = w.stretch(l.from);
                let v = s.iter().any(|&c| lit(w.mat_at(c), w.aux_at(c)));
                for c in s {
                    sensor_on.insert(c, v);
                }
                v
            }
        };
        let key = match stretch_of.get(&l.to) {
            Some(&k) => k,
            None => {
                let s = w.stretch(l.to);
                for &c in &s {
                    stretch_of.insert(c, l.to);
                }
                device.insert(l.to, (s, false));
                l.to
            }
        };
        device.get_mut(&key).unwrap().1 |= on != l.flip;
    }
    let mut now = Vec::new();
    for (cells, on) in device.into_values() {
        // A spark plug fires as its signal comes on.
        let fire = on && cells.iter().any(|&c| w.mat_at(c) == SPARK && w.aux_at(c) & WAS == 0);
        for &c in &cells {
            let m = w.mat_at(c);
            let a = w.aux_at(c);
            match m {
                SPARK => {
                    let a = if on { a | WAS } else { a & !WAS };
                    *w.aux_mut(c) = a;
                    if fire {
                        w.spark_hits.push(c.cell);
                    }
                }
                VALVE | VALVE_OPEN => set_valve(w, c, on),
                _ => *w.aux_mut(c) = if on { a & !OFF } else { a | OFF },
            }
            now.push(c);
        }
    }
    for e in before {
        if !stretch_of.contains_key(&e) && is_switched(w.mat_at(e)) {
            let a = w.aux_at(e);
            *w.aux_mut(e) = a & !(OFF | WAS);
            if w.mat_at(e) == VALVE_OPEN {
                set_valve(w, e, false);
            }
        }
    }
    w.switched = now;
}

fn set_valve(w: &mut World, e: End, open: bool) {
    if e.layer != 0 {
        return;
    }
    let i = e.cell as usize;
    let to = if open { VALVE_OPEN } else { VALVE };
    if w.mat[i] != to {
        w.mat[i] = to;
    }
}

/// Open valves let what flows through: what's on one side goes across to
/// a free cell on the other (gas the way the air moves, or now and then
/// either way; liquids and powders downhill).
pub fn valves(w: &mut World) {
    let frame = w.frame;
    if !has(&w.mat, |m| m == VALVE_OPEN) {
        return;
    }
    for i in 0..w.mat.len() {
        if w.mat[i] != VALVE_OPEN {
            continue;
        }
        let (x, y) = (i % w.w, i / w.w);
        let (gx, gy) = w.gravity_at(x, y);
        for (dx, dy) in crate::devices::DIRS {
            let Some(src) = w.nb(x, y, -dx, -dy) else { continue };
            let m = w.mat[src];
            let k = mat::get(m).kind;
            if !matches!(k, Kind::Gas | Kind::Liquid | Kind::Powder) || w.moved[src] == frame || crate::devices::is_device(m) {
                continue;
            }
            let go = match k {
                Kind::Gas => {
                    let along = w.u[i] * dx as f32 + w.v[i] * dy as f32;
                    along > 0.5 || w.rng.chance(0.15)
                }
                _ => {
                    let down = gx * dx as f32 + gy * dy as f32;
                    down > 0.1 || (k == Kind::Liquid && down > -0.1 && w.rng.chance(0.3))
                }
            };
            if !go {
                continue;
            }
            // Across the valve (however thick) to the first cell past it.
            let (mut ax, mut ay) = (x, y);
            let mut dst = None;
            for _ in 0..64 {
                let Some(j) = w.nb(ax, ay, dx, dy) else { break };
                if w.mat[j] == VALVE_OPEN {
                    ax = j % w.w;
                    ay = j / w.w;
                    continue;
                }
                if w.mat[j] == EMPTY {
                    dst = Some(j);
                }
                break;
            }
            if let Some(j) = dst {
                w.swap_cells(src, j);
                w.moved[j] = frame;
                break;
            }
        }
    }
}
