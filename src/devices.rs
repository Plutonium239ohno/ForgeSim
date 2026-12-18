//! Devices: heaters and coolers (held at a set temperature), spawners,
//! drains, pumps. Fans and turbines act on the gas (in air.rs).

use crate::mat::{self, *};
use crate::signals::OFF;
use crate::world::World;

/// Directions for fans and pumps: right, down, left, up.
pub const DIRS: [(i32, i32); 4] = [(1, 0), (0, 1), (-1, 0), (0, -1)];

pub fn is_device(m: Mat) -> bool {
    (HEATER..=TURBINE).contains(&m) || (SPARK..=VALVE_OPEN).contains(&m)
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
    for i in 0..w.mat.len() {
        if w.mat[i] != SPARK {
            continue;
        }
        // The low bits count down how long it shows lit.
        if w.aux[i] & 0xff > 0 {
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

/// Heaters and coolers back to their set temperature (after heat has
/// flowed: they are sources and sinks without limit).
pub fn hold(w: &mut World) {
    for i in 0..w.mat.len() {
        let m = w.mat[i];
        if (m == HEATER || m == COOLER) && w.aux[i] & OFF == 0 {
            w.t[i] = w.aux[i].max(1) as f32;
        }
    }
}

pub fn step(w: &mut World, _dt: f32, _dh: f32) {
    let n = w.mat.len();
    let frame = w.frame;
    crate::signals::step(w);
    sparks(w);
    crate::signals::valves(w);
    for i in 0..n {
        let m = w.mat[i];
        // Switched off by a signal: idle.
        if !is_device(m) || w.aux[i] & OFF != 0 {
            continue;
        }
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
                            w.set(j, s, t);
                            // Gas fed in adds to what's there (a fuel
                            // injector raises a chamber's pressure).
                            if mat::get(s).kind == Kind::Gas && w.gd[j] >= 0.0 {
                                w.gd[j] += w.settings.ambient / t.max(1.0);
                                w.pr[j] += 1.0;
                            }
                        }
                    }
                }
            }
            DRAIN => {
                for (dx, dy) in DIRS {
                    if let Some(j) = w.nb(x, y, dx, dy)
                        && takeable(w.mat[j])
                    {
                        if mat::get(w.mat[j]).kind == Kind::Gas && w.gd[j] > 0.0 {
                            // Gas taken in: it's gone (the air around
                            // flows into the space).
                            w.gd[j] = 0.0;
                            w.pr[j] = 0.0;
                        }
                        w.clear_cell(j);
                        w.soot[j] = 0.0;
                    }
                }
            }
            FAN => {
                // Vapours (steam, smoke-laden gas, fuel vapour) drawn in
                // behind the fan are blown through it and out the front.
                let (dx, dy) = DIRS[(w.aux[i] & 3) as usize];
                let Some(src) = w.nb(x, y, -dx, -dy) else { continue };
                if mat::get(w.mat[src]).kind != Kind::Gas || w.moved[src] == frame {
                    continue;
                }
                let (mut ax, mut ay) = (x, y);
                let mut dst = None;
                for _ in 0..64 {
                    let Some(j) = w.nb(ax, ay, dx, dy) else { break };
                    if w.mat[j] == FAN {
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
                }
            }
            PUMP => {
                // Takes what's behind it and puts it out past the end of the
                // pump line in front (a line of pumps is a pipe).
                let (dx, dy) = DIRS[(w.aux[i] & 3) as usize];
                let Some(src) = w.nb(x, y, -dx, -dy) else { continue };
                let k = mat::get(w.mat[src]).kind;
                if !matches!(k, Kind::Liquid | Kind::Powder | Kind::Gas) || is_device(w.mat[src]) {
                    continue;
                }
                let (mut ax, mut ay) = (x, y);
                let mut dst = None;
                for _ in 0..512 {
                    let Some(j) = w.nb(ax, ay, dx, dy) else { break };
                    if w.mat[j] == PUMP {
                        ax = j % w.w;
                        ay = j / w.w;
                        continue;
                    }
                    // Past the end, it pushes along the same stuff already
                    // pumped out (pressure), to the first free cell.
                    // (Gas too: a pump packs gas into a closed pipe.)
                    if w.mat[j] == w.mat[src] && matches!(k, Kind::Liquid | Kind::Gas) {
                        ax = j % w.w;
                        ay = j / w.w;
                        continue;
                    }
                    let kj = mat::get(w.mat[j]).kind;
                    if kj == Kind::Empty || (kj == Kind::Gas && k != Kind::Gas) {
                        dst = Some(j);
                    }
                    break;
                }
                if let Some(j) = dst {
                    w.swap_cells(src, j);
                    w.moved[j] = frame;
                }
            }
            _ => {}
        }
    }
}
