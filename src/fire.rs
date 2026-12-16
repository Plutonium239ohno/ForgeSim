//! Burning and charring. Fuel above its ignition temperature burns only
//! with oxygen from the gas cells beside it: it uses that oxygen up, so a
//! fire needs a draught (or bellows) to keep going, and in argon, CO₂ or
//! vacuum fuel just gets hot. The heat goes partly into the fuel, mostly
//! into the gas next to it (the flame). Wood heated without enough air
//! chars into charcoal.

use crate::mat::{self, Kind, EMPTY, FACE, VOL};
use crate::world::World;

/// Density of pure oxygen (kg/m³).
const O2_RHO: f32 = 1.43;
/// Share of the heat that goes into the flame (the gas).
const TO_FLAME: f32 = 0.6;
/// Share of a powder cell that is gaps (air).
const PORES: f32 = 0.4;
/// Smoke density per unit of soot mass fraction in the gas.
const SOOT_PER_FRACTION: f32 = 60.0;
/// Burn rates in the table are per 1 cm² face.
const RATE_PER_FACE: f32 = FACE / 1e-4;

/// The hottest a flame gets with this much oxygen (K).
fn flame_limit(o2: f32) -> f32 {
    300.0 + 1740.0 * (o2 / 0.21).sqrt().min(1.8)
}

/// A flame or fire touches the cell (piloted ignition).
fn flame_near(w: &World, cx: usize, cy: usize) -> bool {
    [(1, 0), (-1, 0), (0, 1), (0, -1)].iter().any(|&(dx, dy)| {
        w.nb(cx, cy, dx, dy).is_some_and(|j| {
            let m = w.mat[j];
            m == mat::FIRE || (m == EMPTY && w.gt[j] > 900.0) || (w.fuel[j] < 1.0 && w.t[j] > 700.0 && mat::get(m).burn.is_some())
        })
    })
}

/// A fire cell: heats fuel it touches towards burning, then dies down into
/// hot gas (quickly without oxygen).
fn fire_cell(w: &mut World, i: usize, cx: usize, cy: usize, dh: f32) {
    let o2 = w.o2[i];
    let t = w.t[i];
    // Its own gas is flame-hot (and lights what that touches).
    if w.gas_active() && o2 > 0.02 {
        w.gt[i] = w.gt[i].max(t);
    }
    for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
        let Some(j) = w.nb(cx, cy, dx, dy) else { continue };
        let mj = w.mat[j];
        if mj == EMPTY || mj == mat::FIRE {
            continue;
        }
        if let Some(b) = mat::get(mj).burn
            && w.t[j] < b.ignite + 60.0
            && o2 > 0.02
        {
            // Lit: brought up to where it burns of its own accord.
            w.t[j] += (b.ignite + 60.0 - w.t[j]) * 0.3;
        } else if mat::get(mj).device.is_none() && w.t[j] < t {
            // Anything else just warms a little.
            let c = w.cap(j);
            w.t[j] += (t - w.t[j]).min(30.0 * dh * 0.001 / c.max(1e-6)).max(0.0);
        }
    }
    // Lasts about a second with air, an instant without.
    let life = if o2 > 0.02 { 1.0 } else { 0.05 };
    if w.rng.chance((dh / w.settings.heat_speed.max(1.0) / life).min(1.0)) {
        w.mat[i] = EMPTY;
        w.aux[i] = 0;
        if w.gas_active() {
            w.gt[i] = w.gt[i].max(t);
        }
    }
}

pub fn step(w: &mut World, dt: f32) {
    let n = w.mat.len();
    let gas_on = w.gas_active();
    let cg = w.gas_capacity();
    let o2_cell = O2_RHO * VOL * w.gas_factor();
    let gas_mass = (w.settings.atmosphere.gas().rho * VOL * w.gas_factor()).max(1e-12); // kg of O2 in a cell of pure oxygen
    let amb_o2 = w.settings.atmosphere.gas().o2;
    let vacuum = w.settings.atmosphere.is_vacuum();
    for i in 0..n {
        let m = w.mat[i];
        if m == EMPTY {
            continue;
        }
        let x = mat::get(m);
        let (cx, cy) = (i % w.w, i / w.w);

        // ---- Burning ----
        // ---- Fire: lights what it touches, fades, needs oxygen ----
        if m == mat::FIRE {
            fire_cell(w, i, cx, cy, dt);
            continue;
        }

        if let Some(b) = x.burn
            && (w.t[i] >= b.ignite || (w.t[i] >= b.flash && flame_near(w, cx, cy)))
            && !vacuum
        {
            let f = ((w.t[i] - b.flash) / 400.0).clamp(0.05, 1.0);
            let mass = w.mass(i);
            let ci = w.cap(i);
            let mut burnt_total = 0.0;
            // Oxygen from the gas beside it, and from the air in the gaps
            // of a powder (its own and its neighbours'): a coal bed burns
            // inside, not just on top.
            let mut sources = [(usize::MAX, false); 5];
            let mut ns = 0;
            if x.kind == Kind::Powder {
                sources[0] = (i, false);
                ns = 1;
            }
            for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                let Some(j) = w.nb(cx, cy, dx, dy) else { continue };
                match mat::get(w.mat[j]).kind {
                    _ if w.mat[j] == mat::FIRE || w.mat[j] == mat::OXYGEN => {
                        sources[ns] = (j, true);
                        ns += 1;
                    }
                    Kind::Empty => {
                        sources[ns] = (j, true);
                        ns += 1;
                    }
                    Kind::Powder => {
                        sources[ns] = (j, false);
                        ns += 1;
                    }
                    _ => {}
                }
            }
            for &(j, flame) in &sources[..ns] {
                if w.o2[j] <= 0.005 {
                    continue;
                }
                // Gaps in a powder hold less air than an open cell.
                let room_o2 = if flame { o2_cell } else { o2_cell * PORES };
                let want = b.rate * RATE_PER_FACE * f * dt * if flame { 1.0 } else { 0.5 };
                let avail = w.o2[j] * room_o2;
                // Burning stalls as the fuel nears the flame temperature
                // (the heat has to go somewhere first).
                let cap = flame_limit(amb_o2.max(w.o2[j]));
                // The gas the flame heats: open space beside it, or the
                // air in the gaps of the bed (less of it).
                let cgj = if flame { cg } else { cg * PORES };
                let mut room_heat = ((cap - w.t[i]) * ci).max(0.0);
                if gas_on {
                    room_heat += ((cap - w.gt[j]) * cgj).max(0.0);
                }
                let burnt = want.min(avail / b.o2).min(w.fuel[i] * mass - burnt_total).min(room_heat / b.heat).max(0.0);
                if burnt <= 0.0 {
                    continue;
                }
                burnt_total += burnt;
                w.o2[j] = (w.o2[j] - burnt * b.o2 / room_o2).max(0.0);
                let heat = burnt * b.heat;
                // The flame: heat into the gas, up to the flame temperature;
                // the fuel takes the rest, also no hotter than the flame.
                let cell_room = ((cap - w.t[i]) * ci).max(0.0);
                let mut to_cell = heat;
                if gas_on {
                    let gas_room = ((cap - w.gt[j]) * cgj).max(0.0);
                    // A burning liquid gets back more of its flame's heat
                    // (radiated down onto its surface): pool fires keep going.
                    let share = if x.kind == Kind::Liquid { TO_FLAME * 0.55 } else { TO_FLAME };
                    let g = (heat * share).max(heat - cell_room).min(gas_room);
                    w.gt[j] += g / cgj;
                    to_cell -= g;
                }
                w.t[i] += to_cell.min(cell_room) / ci;
                if flame {
                    // Smoke: more when starved of oxygen.
                    // The soot is spread through all the gas the cell stands for.
                    let starved = 1.0 + 2.0 * (1.0 - w.o2[j] / amb_o2.max(0.21)).clamp(0.0, 1.0);
                    w.soot[j] = (w.soot[j] + burnt * b.soot / gas_mass * SOOT_PER_FRACTION * starved).min(1.0);
                }
            }
            if burnt_total > 0.0 {
                w.fuel[i] -= burnt_total / mass;
                if w.fuel[i] <= 0.0 {
                    let t = w.t[i];
                    if b.ash == EMPTY || !w.rng.chance(b.ash_chance) {
                        w.mat[i] = EMPTY;
                        if gas_on {
                            w.gt[i] = w.gt[i].max(t.min(flame_limit(amb_o2)));
                        }
                    } else {
                        w.set(i, b.ash, t);
                    }
                    continue;
                }
            }
        }

        // ---- Charring (wood → charcoal), with or without air ----
        if let Some((t0, into)) = x.chars
            && w.t[i] > t0
        {
            let rate = 0.004 * ((w.t[i] - t0) / 100.0).min(4.0);
            if w.rng.chance(rate * dt) {
                let t = w.t[i];
                w.set(i, into, t);
                // The volatiles leave as smoke.
                for (dx, dy) in [(0, -1), (1, 0), (-1, 0), (0, 1)] {
                    if let Some(j) = w.nb(cx, cy, dx, dy)
                        && w.mat[j] == EMPTY
                    {
                        w.soot[j] = (w.soot[j] + 0.3).min(1.0);
                        break;
                    }
                }
            }
        }
    }
}
