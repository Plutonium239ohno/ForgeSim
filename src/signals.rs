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
    matches!(m, CONTACT | SWITCH | CLOCK | DETECTOR) || (PRESSURE_SENSOR..=MATTER_SENSOR).contains(&m)
}

/// Sensors that read their cell each step (on at or above a setting).
fn reads(m: Mat) -> bool {
    m == CLOCK || m == DETECTOR || (PRESSURE_SENSOR..=MATTER_SENSOR).contains(&m)
}

/// Devices a link can switch.
pub fn is_switched(m: Mat) -> bool {
    matches!(m, HEATER | COOLER | SPAWNER | DRAIN | FAN | PUMP | SPARK | VALVE | VALVE_OPEN | ANODE | CATHODE)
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
/// still a valve, an open one-way valve a one-way valve).
fn kind(m: Mat) -> Mat {
    match m {
        VALVE_OPEN => VALVE,
        CHECK_OPEN => CHECK_VALVE,
        _ => m,
    }
}

/// Is this sensor cell on? (Its own state: contacts and clocks are worked
/// out each step.)
pub fn lit(m: Mat, aux: u16) -> bool {
    match m {
        SWITCH => aux & 1 != 0,
        CONTACT => aux & (NOW | SEEN) != 0,
        m if reads(m) => aux & LIT != 0,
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
        self.mark(e.cell as usize);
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
            return Err("link a sensor (from the Sensors list) to a device");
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

/// A contact is touched now (bit 0) / was at some moment this step
/// (bit 1: what shows, and what a heater or fan goes by).
const NOW: u16 = 1;
const SEEN: u16 = 2;

/// Stretches of linked cells (and of contacts), found once and kept till
/// the sensors are looked for again.
#[derive(Default)]
pub struct Groups {
    of: HashMap<End, usize>,
    list: Vec<Vec<End>>,
    /// Each stretch of contacts.
    contacts: Vec<usize>,
    /// How many links there were when last looked (one made or cut: the
    /// stretches are found again).
    links_seen: usize,
}

/// The stretch e is in (worked out once).
fn group(w: &mut World, e: End) -> usize {
    if let Some(&g) = w.groups.of.get(&e) {
        return g;
    }
    let s = w.stretch(e);
    let g = w.groups.list.len();
    for &c in &s {
        w.groups.of.insert(c, g);
    }
    w.groups.of.insert(e, g);
    w.groups.list.push(s);
    g
}

/// Look for the sensors again (after an edit, and twice a second for
/// anything else: a sensor melting, a paste).
fn find_sensors(w: &mut World) {
    let frame = w.frame;
    if w.sensors_at.is_some_and(|f| frame.wrapping_sub(f) < 30) {
        return;
    }
    w.sensors.clear();
    w.groups = Groups::default();
    for layer in 0..crate::world::LAYERS as u8 {
        let mats: &[Mat] = if layer == 0 { &w.mat } else { &w.layers[layer as usize - 1].mat };
        if !has(mats, |m| (CONTACT..=CLOCK).contains(&m) | (m == DETECTOR) | (PRESSURE_SENSOR..=MATTER_SENSOR).contains(&m)) {
            continue;
        }
        let found = mats.iter().enumerate().filter(|&(_, &m)| m == CONTACT || reads(m));
        w.sensors.extend(found.map(|(i, _)| End { layer, cell: i as u32 }));
    }
    let contacts: Vec<End> = w.sensors.iter().copied().filter(|&e| w.mat_at(e) == CONTACT).collect();
    let mut gs = Vec::new();
    for e in contacts {
        let known = w.groups.of.contains_key(&e);
        let g = group(w, e);
        if !known {
            gs.push(g);
        }
    }
    w.groups.contacts = gs;
    w.groups.links_seen = w.links.len();
    w.sensors_at = Some(frame);
}

/// The start of a step: what the contacts felt last step is forgotten.
pub fn begin(w: &mut World) {
    find_sensors(w);
    for k in 0..w.groups.contacts.len() {
        let g = w.groups.contacts[k];
        for c in 0..w.groups.list[g].len() {
            let e = w.groups.list[g][c];
            if w.mat_at(e) == CONTACT {
                let a = w.aux_at(e) & NOW;
                *w.aux_mut(e) = a | a << 1;
            }
        }
    }
}

/// Contacts as the bodies stand now (and those passed over since last
/// asked). A stretch of contacts is one switch: touched anywhere, it's
/// all on; let go, it's all off, at once.
fn contacts(w: &mut World) {
    let hits: std::collections::HashSet<u32> = std::mem::take(&mut w.contact_hits).into_iter().collect();
    let any_body = !w.bodies.is_empty();
    let mut redraw = [false; crate::world::LAYERS];
    for k in 0..w.groups.contacts.len() {
        let g = w.groups.contacts[k];
        let cells = std::mem::take(&mut w.groups.list[g]);
        let touched = any_body
            && cells.iter().any(|&e| {
                let (layer, i) = (e.layer, e.cell as usize);
                let (x, y) = (i % w.w, i / w.w);
                hits.contains(&hit(layer, i)) || crate::devices::DIRS.iter().any(|&(dx, dy)| w.nb(x, y, dx, dy).is_some_and(|j| w.body_on(layer, j) != 0))
            });
        for &e in &cells {
            if w.mat_at(e) != CONTACT {
                continue;
            }
            let a = w.aux_at(e);
            let na = if touched { NOW | SEEN } else { a & SEEN };
            if na != a {
                redraw[e.layer as usize] |= lit(CONTACT, na) != lit(CONTACT, a);
                *w.aux_mut(e) = na;
            }
        }
        w.groups.list[g] = cells;
    }
    for (k, l) in w.layers.iter_mut().enumerate() {
        if redraw[k + 1] {
            l.rev = l.rev.wrapping_add(1);
        }
    }
}

/// Is this sensor cell on this moment? (A contact: touched now, not just
/// at some time this step.)
fn on_now(m: Mat, aux: u16) -> bool {
    if m == CONTACT { aux & NOW != 0 } else { lit(m, aux) }
}

/// Valves and spark plugs answer at once (an engine's cam can pass its
/// contact many times a second): they're set again after every go of the
/// bodies' step. Everything else goes by the whole step.
fn instant(m: Mat) -> bool {
    matches!(m, SPARK | VALVE | VALVE_OPEN)
}

/// Mid-step, after a go of the bodies: contacts as they stand, and the
/// valves and spark plugs linked to them.
pub fn go(w: &mut World) {
    if w.links.is_empty() || w.groups.contacts.is_empty() {
        w.contact_hits.clear();
        return;
    }
    contacts(w);
    drive(w, true);
}

/// Set the devices from their links. `only_instant`: just valves and
/// spark plugs (mid-step). Returns the device cells switched.
fn drive(w: &mut World, only_instant: bool) -> Vec<End> {
    // (on now, on at some moment this step) per device stretch.
    let mut device: Vec<(usize, bool, bool)> = Vec::new();
    for li in 0..w.links.len() {
        let l = w.links[li];
        if only_instant && !instant(w.mat_at(l.to)) {
            continue;
        }
        let gs = group(w, l.from);
        let gd = group(w, l.to);
        let cells = &w.groups.list[gs];
        let now = cells.iter().any(|&c| on_now(w.mat_at(c), w.aux_at(c)));
        let seen = now || cells.iter().any(|&c| lit(w.mat_at(c), w.aux_at(c)));
        let (now, seen) = if l.flip { (!now, !seen) } else { (now, seen) };
        match device.iter_mut().find(|d| d.0 == gd) {
            Some(d) => {
                d.1 |= now;
                d.2 |= seen;
            }
            None => device.push((gd, now, seen)),
        }
    }
    let mut out = Vec::new();
    for (gd, now, seen) in device {
        let cells = std::mem::take(&mut w.groups.list[gd]);
        // A spark plug fires as its signal comes on.
        let fire = now && cells.iter().any(|&c| w.mat_at(c) == SPARK && w.aux_at(c) & WAS == 0);
        for &c in &cells {
            let m = w.mat_at(c);
            let a = w.aux_at(c);
            match m {
                SPARK => {
                    *w.aux_mut(c) = if now { a | WAS } else { a & !WAS };
                    if fire {
                        w.spark_hits.push(c.cell);
                    }
                }
                VALVE | VALVE_OPEN => set_valve(w, c, now),
                m if is_switched(m) => *w.aux_mut(c) = if seen { a & !OFF } else { a | OFF },
                _ => continue,
            }
            out.push(c);
        }
        w.groups.list[gd] = cells;
    }
    out
}

/// What a sensor reads, in the units its setting is in: heat sensors
/// their own temperature, the air thermometer the gas's (K); pressure
/// sensors hundredths of an atmosphere; flow sensors cm/s; matter sensors
/// 1 while touched, else 0. None: nothing to read (no gas).
pub fn reading(w: &World, m: Mat, i: usize) -> Option<f32> {
    match m {
        DETECTOR => Some(w.t[i]),
        AIR_THERMOMETER => (w.gd[i] >= 0.0).then(|| w.gt[i]),
        PRESSURE_SENSOR => (w.gd[i] >= 0.0).then(|| w.pr[i] * w.settings.pressure * 100.0),
        FLOW_SENSOR => (w.gd[i] >= 0.0).then(|| (w.u[i] * w.u[i] + w.v[i] * w.v[i]).sqrt() * DX * 100.0),
        MATTER_SENSOR => {
            let (x, y) = (i % w.w, i / w.w);
            let touched = crate::devices::DIRS.iter().any(|&(dx, dy)| {
                w.nb(x, y, dx, dy).is_some_and(|j| w.body[j] != 0 || (matches!(mat::get(w.mat[j]).kind, Kind::Powder | Kind::Liquid | Kind::Gas) && !crate::devices::is_device(w.mat[j])))
            });
            Some(if touched { 1.0 } else { 0.0 })
        }
        _ => None,
    }
}

/// One step: sensors, then the devices linked to them.
pub fn step(w: &mut World) {
    find_sensors(w);
    // ---- Sensors ----
    let frame = w.frame;
    let mut redraw = [false; crate::world::LAYERS];
    let sensors = std::mem::take(&mut w.sensors);
    for &e in &sensors {
        let (layer, i) = (e.layer, e.cell as usize);
        let m = w.mat_on(layer, i);
        if !reads(m) {
            continue;
        }
        let a = w.aux_at(e);
        let na = if m == CLOCK {
            let period = (a & !LIT).max(2) as u32;
            let on = frame % period < period / 2;
            (a & !LIT) | if on { LIT } else { 0 }
        } else {
            let set = a & !LIT;
            let on = layer == 0
                && match (m, reading(w, m, i)) {
                    (MATTER_SENSOR, Some(r)) => r > 0.5,
                    (_, Some(r)) => set > 0 && r >= set as f32,
                    _ => false,
                };
            set | if on { LIT } else { 0 }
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
    contacts(w);
    // ---- Links ----
    // Dead links (an end gone) go.
    let mut links = std::mem::take(&mut w.links);
    links.retain(|l| is_sensor(w.mat_at(l.from)) && is_switched(w.mat_at(l.to)));
    w.links = links;
    if w.links.len() != w.groups.links_seen {
        // A link made or cut: stretches worked out afresh.
        w.groups.links_seen = w.links.len();
        w.sensors_at = None;
    }
    // Devices linked last step are free again unless still linked.
    let before = std::mem::take(&mut w.switched);
    let now = if w.links.is_empty() { Vec::new() } else { drive(w, false) };
    let still: std::collections::HashSet<End> = now.iter().copied().collect();
    for e in before {
        if !still.contains(&e) && is_switched(w.mat_at(e)) {
            let a = w.aux_at(e);
            *w.aux_mut(e) = a & !(OFF | WAS);
            if w.mat_at(e) == VALVE_OPEN {
                // Unlinked, a valve shuts.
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
        w.mark(i);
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
    // (An open valve keeps its tile awake.)
    for i in w.awake_where(|i| w.mat[i] == VALVE_OPEN) {
        if w.mat[i] != VALVE_OPEN {
            continue;
        }
        w.mark(i);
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
