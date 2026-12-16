//! Devices: heaters and coolers (held at a set temperature), spawners,
//! drains, pumps. Fans and turbines act on the gas (in air.rs).

use crate::mat::{self, *};
use crate::world::World;

/// Directions for fans and pumps: right, down, left, up.
pub const DIRS: [(i32, i32); 4] = [(1, 0), (0, 1), (-1, 0), (0, -1)];

pub fn is_device(m: Mat) -> bool {
    (HEATER..=TURBINE).contains(&m)
}

/// Things a spawner can copy and a drain can take.
fn takeable(m: Mat) -> bool {
    m != EMPTY && !is_device(m)
}

/// Heaters and coolers back to their set temperature (after heat has
/// flowed: they are sources and sinks without limit).
pub fn hold(w: &mut World) {
    for i in 0..w.mat.len() {
        let m = w.mat[i];
        if m == HEATER || m == COOLER {
            w.t[i] = w.aux[i].max(1) as f32;
        }
    }
}

pub fn step(w: &mut World, _dt: f32, _dh: f32) {
    let n = w.mat.len();
    let frame = w.frame;
    for i in 0..n {
        let m = w.mat[i];
        if !is_device(m) {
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
                        }
                    }
                }
            }
            DRAIN => {
                for (dx, dy) in DIRS {
                    if let Some(j) = w.nb(x, y, dx, dy)
                        && takeable(w.mat[j])
                    {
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
