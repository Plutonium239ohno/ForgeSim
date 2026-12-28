//! Devices: heaters and coolers (held at a set temperature), spawners,
//! drains, pumps. Fans and turbines act on the gas (in air.rs).

use crate::mat::{self, *};
use crate::signals::OFF;
use crate::world::World;

/// Directions for fans and pumps: right, down, left, up.
pub const DIRS: [(i32, i32); 4] = [(1, 0), (0, 1), (-1, 0), (0, -1)];

pub fn is_device(m: Mat) -> bool {
    mat::get(m).device.is_some()
}

/// Things a spawner can copy and a drain can take.
fn takeable(m: Mat) -> bool {
    m != EMPTY && !is_device(m)
}

/// Spark plugs: each connected stretch of wire that a moving body touches
/// (or passes over) this step sparks along its whole length, lighting what
/// burns beside it.
fn sparks(w: &mut World) {
    let mut touched: Vec<usize> = std::mem::take(&mut w.spark_hits).into_iter().map(|i| i as usize).collect();
    if w.bodies.is_empty() && touched.is_empty() {
        return;
    }
    let wires = w.awake_where(|i| w.mat[i] == SPARK);
    for i in wires {
        // The low bits count down how long it shows lit.
        if w.aux[i] & 0xff > 0 {
            w.mark(i);
            w.aux[i] -= 1;
        }
        let (x, y) = (i % w.w, i / w.w);
        if DIRS.iter().any(|&(dx, dy)| w.nb(x, y, dx, dy).is_some_and(|j| w.body[j] != 0)) {
            touched.push(i);
        }
    }
    if touched.is_empty() {
        return;
    }
    let mut seen = std::collections::HashSet::new();
    let mut stack = Vec::new();
    for s in touched {
        if w.mat[s] != SPARK || !seen.insert(s) {
            continue;
        }
        stack.push(s);
        while let Some(i) = stack.pop() {
            w.mark(i);
            w.aux[i] = (w.aux[i] & !0xff) | 6;
            let (x, y) = (i % w.w, i / w.w);
            for (dx, dy) in DIRS {
                let Some(j) = w.nb(x, y, dx, dy) else { continue };
                let m = w.mat[j];
                if m == SPARK {
                    if seen.insert(j) {
                        stack.push(j);
                    }
                } else if m == EMPTY {
                    // A spark: a flash of hot gas at the tip (just enough
                    // to light a mixture: a real spark is millijoules).
                    w.gt[j] = w.gt[j].max(1800.0);
                    w.t[j] = w.gt[j];
                } else if let Some(b) = mat::get(m).burn
                    && mat::get(m).kind != Kind::Solid
                {
                    w.t[j] = w.t[j].max(b.ignite + 60.0);
                }
            }
        }
    }
}

/// A one-way valve opens while the gas behind it (the first open cell
/// past the valve, however thick) is at a higher pressure than in front;
/// otherwise it shuts (a reed valve).
fn check_valve(w: &mut World, i: usize, x: usize, y: usize) {
    let (dx, dy) = DIRS[(w.aux[i] & 3) as usize];
    let p = |w: &World, sx: i32, sy: i32| -> Option<f32> {
        let (mut ax, mut ay) = (x, y);
        for _ in 0..256 {
            let j = w.nb(ax, ay, sx, sy)?;
            if matches!(w.mat[j], CHECK_VALVE | CHECK_OPEN) {
                (ax, ay) = (j % w.w, j / w.w);
                continue;
            }
            return (w.gd[j] >= 0.0).then_some(w.pr[j]);
        }
        None
    };
    let (back, front) = (p(w, -dx, -dy), p(w, dx, dy));
    let open = match (back, front) {
        (Some(b), Some(f)) => b > f + 1e-3 || (w.mat[i] == CHECK_OPEN && b > f),
        _ => false,
    };
    w.mat[i] = if open { CHECK_OPEN } else { CHECK_VALVE };
}

/// Heaters and coolers back to their set temperature (after heat has
/// flowed: they are sources and sinks without limit).
pub fn hold(w: &mut World) {
    w.each_awake(|w, i| {
        let m = w.mat[i];
        if (m == HEATER || m == COOLER) && w.aux[i] & OFF == 0 {
            w.t[i] = w.aux[i].max(1) as f32;
        }
    });
}

pub fn step(w: &mut World, _dt: f32, _dh: f32) {
    let n = w.mat.len();
    let frame = w.frame;
    // (Signals, sparks and valves: once, for every layer.)
    if w.slice == 0 {
        crate::signals::step(w);
        sparks(w);
        crate::signals::valves(w);
    }
    let _ = n;
    // (A device at work keeps its tile awake.)
    let cells = w.awake_where(|i| is_device(w.mat[i]));
    for i in cells {
        let m = w.mat[i];
        // (Changed by an earlier one this step.)
        if !is_device(m) || w.aux[i] & OFF != 0 {
            continue;
        }
        w.mark(i);
        let (x, y) = (i % w.w, i / w.w);
        match m {
            HEATER | COOLER => {
                w.t[i] = w.aux[i].max(1) as f32;
            }
            SPAWNER => {
                if w.aux[i] == 0 {
                    for (dx, dy) in DIRS {
                        if let Some(j) = w.nb(x, y, dx, dy)
                            && takeable(w.mat[j])
                            && !mat::is_alloy(w.mat[j])
                        {
                            w.aux[i] = w.mat[j] as u16;
                            break;
                        }
                    }
                } else {
                    let s = w.aux[i] as Mat;
                    let t = mat::paint_temperature(s, w.settings.ambient);
                    for (dx, dy) in DIRS {
                        if let Some(j) = w.nb(x, y, dx, dy)
                            && w.mat[j] == EMPTY
                            && w.rng.chance(0.3)
                        {
                            let (g0, t0) = (w.gd[j], w.gt[j]);
                            // (One of the air's own gases: a cell's worth
                            // more of it in the air there, the air kept.)
                            if let Some(g) = crate::gases::of(s, 0)
                                && crate::gases::carried(s)
                                && g0 >= 0.0
                                && w.slice == 0
                                && !w.settings.atmosphere.is_vacuum()
                            {
                                let amb = w.settings.ambient;
                                let tg = if w.settings.gas_heat { crate::air::GAMMA * t } else { t };
                                // (Less as the air there nears all of it: in
                                // still air it fills its corner and stops, in
                                // a draught it feeds it, as a cell spawner
                                // filled only the empty cells about it.)
                                let have = crate::gases::share(w, j, g).clamp(0.0, 1.0);
                                if have < 0.999 {
                                    crate::gases::add(w, j, g, amb / t.max(1.0) * (1.0 - have), tg);
                                }
                                continue;
                            }
                            w.set(j, s, t);
                            // Gas fed in adds to what's there (a fuel
                            // injector raises a chamber's pressure), and
                            // brings the work of pushing in as well as its
                            // own heat (γ·T per amount, as gas the air step
                            // pushes into a cell does). (With its own heat
                            // alone, it cooled as it spread from its
                            // squeezed cell: a vapour spawner chilled the
                            // air about it, an engine's fuel feed laid a
                            // pool of air at −50 °C along the floor.)
                            let amb = w.settings.ambient;
                            if mat::get(s).kind == Kind::Gas && g0 >= 0.0 && w.slice == 0 {
                                let add = amb / t.max(1.0);
                                let g = g0 + add;
                                let tm = if w.settings.gas_heat { (g0 * t0 + add * crate::air::GAMMA * t) / g } else { t };
                                w.gd[j] = g;
                                w.t[j] = tm;
                                w.pr[j] = g * tm / amb;
                            }
                        }
                    }
                }
            }
            // Drains and fans act on what passes into them (motion.rs),
            // fans on the gas too (air.rs).
            CHECK_VALVE | CHECK_OPEN => check_valve(w, i, x, y),
            PUMP => {
                // Takes what's behind it and puts it out past the end of the
                // pump line in front (a line of pumps is a pipe). Where a
                // pump line crosses one drawn on another layer, it carries
                // on along that one; one that runs into a port goes through.
                let (mut dx, mut dy) = DIRS[(w.aux[i] & 3) as usize];
                let Some(src) = w.nb(x, y, -dx, -dy) else { continue };
                let k = mat::get(w.mat[src]).kind;
                // A gas in the air behind it (not just air): pumped along,
                // into the cell past the end of the line (packed in, if
                // that's shut in).
                if w.slice == 0 && w.body[src] == 0 && crate::gases::foreign(w, src) {
                    let (mut ax, mut ay) = (x, y);
                    for _ in 0..512 {
                        let Some(j) = w.nb(ax, ay, dx, dy) else { break };
                        if w.mat[j] == PUMP {
                            ax = j % w.w;
                            ay = j / w.w;
                            continue;
                        }
                        if j != src && crate::gases::holds(w, j) {
                            let g = w.gd[src];
                            crate::gases::move_gas(w, src, j, g);
                        }
                        break;
                    }
                    continue;
                }
                if !matches!(k, Kind::Liquid | Kind::Powder | Kind::Gas) || is_device(w.mat[src]) || w.body[src] != 0 {
                    continue;
                }
                let here = w.slice;
                let nl = w.layers.len() as u8;
                let mut layer = here;
                let (mut ax, mut ay) = (x, y);
                let mut dst = None;
                for _ in 0..512 {
                    let Some(j) = w.nb(ax, ay, dx, dy) else { break };
                    let mj = w.mat_in(layer, j);
                    if mj == PUMP {
                        ax = j % w.w;
                        ay = j / w.w;
                        // A crossing: on along the other layer's line.
                        if let Some(o) = (0..=nl).find(|&o| o != layer && w.mat_in(o, j) == PUMP && w.body_in(o, j) == 0) {
                            layer = o;
                            (dx, dy) = DIRS[(w.aux_in(o, j) & 3) as usize];
                        }
                        continue;
                    }
                    if mj == PORT && w.aux_in(layer, j) & crate::signals::OFF == 0 {
                        // Through, to the same place on the port's layer.
                        let to = (w.aux_in(layer, j) & 3) as u8;
                        if to != layer && to <= nl && w.mat_in(to, j) == EMPTY && w.body_in(to, j) == 0 {
                            dst = Some((to, j));
                        }
                        break;
                    }
                    // Past the end, it pushes along the same stuff already
                    // pumped out (pressure), to the first free cell.
                    // (Gas too: a pump packs gas into a closed pipe.)
                    if mj == w.mat[src] && matches!(k, Kind::Liquid | Kind::Gas) {
                        ax = j % w.w;
                        ay = j / w.w;
                        continue;
                    }
                    let kj = mat::get(mj).kind;
                    if w.body_in(layer, j) == 0 && (kj == Kind::Empty || (kj == Kind::Gas && k != Kind::Gas && layer == here)) {
                        dst = Some((layer, j));
                    }
                    break;
                }
                match dst {
                    Some((l, j)) if l != here => w.send(src, l, j),
                    Some((_, j)) => {
                        if k == Kind::Gas || w.mat[j] != EMPTY {
                            // (A gas carries its own amount with it, and a
                            // vapour pushed aside its own.)
                            w.swap_cells(src, j);
                        } else {
                            w.carry(src, j);
                        }
                        w.moved[j] = frame;
                    }
                    None => {}
                }
            }
            _ => {}
        }
    }
}

/// A device's setting, as shown.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Setting {
    /// A temperature (K): heaters, coolers, heat sensors, heat filters.
    Temp(f32),
    /// A pressure (atm).
    Atm(f32),
    /// A speed (cm/s).
    Speed(f32),
    /// A period (s).
    Period(f32),
    /// A layer (0: the world).
    Layer(u8),
}

/// Devices with a setting that can be changed where they are.
pub fn adjustable(m: Mat) -> bool {
    matches!(m, HEATER | COOLER | DETECTOR | AIR_THERMOMETER | PRESSURE_SENSOR | FLOW_SENSOR | CLOCK | HOT_FILTER | COLD_FILTER | PORT)
}

/// Devices that point a way (aux & 3) and can be turned where they are.
pub fn turnable(m: Mat) -> bool {
    matches!(m, FAN | PUMP | CHECK_VALVE | CHECK_OPEN)
}

/// The bits of aux that are the setting (the top bit is a signal's).
const VALUE: u16 = 0x7fff;

/// The setting of device cell i.
pub fn setting(w: &World, i: usize) -> Option<Setting> {
    let v = (w.aux[i] & VALUE) as f32;
    Some(match w.mat[i] {
        HEATER | COOLER | DETECTOR | AIR_THERMOMETER | HOT_FILTER | COLD_FILTER => Setting::Temp(v),
        PRESSURE_SENSOR => Setting::Atm(v / 100.0),
        FLOW_SENSOR => Setting::Speed(v),
        CLOCK => Setting::Period(v / 60.0),
        PORT => Setting::Layer((w.aux[i] & 3) as u8),
        _ => return None,
    })
}

/// The cells of the device at i: it and those of the same kind joined
/// to it (as linked: see World::stretch).
fn device_cells(w: &World, i: usize) -> Vec<usize> {
    w.stretch(crate::signals::End { layer: 0, cell: i as u32 }).into_iter().map(|e| e.cell as usize).collect()
}

/// Step the setting of the device at i (and the rest of it) up or down:
/// temperatures by 10 K (`fine`: 1 K), the rest by a tenth (or a
/// hundredth). Returns the new setting.
pub fn adjust(w: &mut World, i: usize, up: bool, fine: bool) -> Option<Setting> {
    let m = w.mat[i];
    if !adjustable(m) {
        return None;
    }
    let v = (w.aux[i] & VALUE) as f32;
    let s = if up { 1.0 } else { -1.0 };
    let (lo, hi) = match m {
        HEATER => (300.0, crate::world::T_MAX),
        COOLER => (4.0, 290.0),
        CLOCK => (6.0, 30000.0),
        PORT => (0.0, 3.0),
        PRESSURE_SENSOR | FLOW_SENSOR => (1.0, 30000.0),
        _ => (4.0, crate::world::T_MAX),
    };
    let step = match m {
        PRESSURE_SENSOR | FLOW_SENSOR | CLOCK => (v * if fine { 0.01 } else { 0.1 }).max(1.0),
        PORT => 1.0,
        _ => {
            if fine {
                1.0
            } else {
                10.0
            }
        }
    };
    let nv = (v + s * step).round().clamp(lo, hi) as u16;
    for c in device_cells(w, i) {
        w.aux[c] = (w.aux[c] & !VALUE) | nv;
        if matches!(m, HEATER | COOLER) && w.aux[c] & crate::signals::OFF == 0 {
            w.t[c] = nv as f32;
        }
    }
    setting(w, i)
}

/// Turn the device at i (and the rest of it) a quarter clockwise (`back`:
/// anticlockwise). Returns the way it points now (0 right, 1 down, 2
/// left, 3 up).
pub fn turn(w: &mut World, i: usize, back: bool) -> Option<u16> {
    if !turnable(w.mat[i]) {
        return None;
    }
    let d = (w.aux[i] + if back { 3 } else { 1 }) & 3;
    for c in device_cells(w, i) {
        w.aux[c] = (w.aux[c] & !3) | d;
    }
    Some(d)
}
