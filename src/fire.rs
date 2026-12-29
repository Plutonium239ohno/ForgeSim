//! Burning and charring. Fuel above its ignition temperature burns only
//! with oxygen from the gas cells beside it: it uses that oxygen up, so a
//! fire needs a draught (or bellows) to keep going, and in argon, CO₂ or
//! vacuum fuel just gets hot. The heat goes partly into the fuel, mostly
//! into the gas next to it (the flame). Wood heated without enough air
//! chars into charcoal.

use crate::mat::{self, Kind, Mat, EMPTY, FACE, VOL};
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
            m == mat::FIRE
                || (m == EMPTY && w.gt[j] > 900.0)
                || (w.fuel[j] < 1.0 && w.t[j] > 700.0 && mat::get(m).burn.is_some())
                // A burning pool: its flame spreads over the surface.
                || liquid_alight(w, j)
                // A glowing-hot surface (a glow plug, a red-hot wall).
                || (w.t[j] > 1000.0 && matches!(mat::get(m).kind, Kind::Solid))
        })
    })
}

/// A liquid fuel that has caught (some of it burnt) and is still past its
/// flash point: a pool fire's flame sits on the surface, fed by the vapour
/// coming off, as long as there is fuel and air (not only while the hot gas
/// it makes stays put).
fn liquid_alight(w: &World, j: usize) -> bool {
    let x = mat::get(w.mat[j]);
    x.kind == Kind::Liquid && w.fuel[j] < 1.0 && x.burn.is_some_and(|b| w.t[j] >= b.flash)
}

/// Flame within r cells (in any direction) of (cx, cy), for fuel vapour
/// mixed with air. Only flame-hot gas lights it (warm burnt gas left from
/// a last burning doesn't, not at once: it takes time to set it off).
fn flame_within(w: &World, cx: usize, cy: usize, r: i32) -> bool {
    for dy in -r..=r {
        for dx in -r..=r {
            if dx == 0 && dy == 0 {
                continue;
            }
            if let Some(j) = w.nb(cx, cy, dx, dy) {
                let m = w.mat[j];
                if m == mat::FIRE
                    || (m == EMPTY && w.gt[j] > VAPOUR_LIGHTS)
                    || (w.fuel[j] < 1.0 && w.t[j] > VAPOUR_LIGHTS && mat::get(m).burn.is_some())
                    || (dx.abs() + dy.abs() == 1 && w.t[j] > 1000.0 && matches!(mat::get(m).kind, Kind::Solid))
                {
                    return true;
                }
            }
        }
    }
    false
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
            leave_gas(w, i, t, w.gas_capacity());
        }
    }
}

/// The gas a cell leaves when what was in it is gone (call before it
/// goes). A vapour or flame cell's gas was its own, at its temperature;
/// a liquid's or powder's gas shares out the heat the cell had with it,
/// by heat capacity. (It was put at the hotter of the two: a burnt-out
/// fuel cell raised the gas about it to the flame's temperature however
/// much gas there was, heat from nowhere that the next charge of air
/// took round the engine and lit the air with.)
fn leave_gas(w: &mut World, i: usize, t: f32, cg: f32) {
    let m = w.mat[i];
    if w.slice != 0 {
        // (On a layer: its heat shared with the world's air there, if any.)
        if w.gd[i] >= 0.0 {
            let (c, cgas) = (w.cap(i), cg * w.gd[i].max(0.05));
            w.gt[i] = (c * t + cgas * w.gt[i]) / (c + cgas).max(1e-12);
        }
    } else if mat::get(m).kind == Kind::Gas || w.gd[i] < 0.0 {
        w.gt[i] = t;
    } else {
        let (c, cgas) = (w.cap(i), cg * w.gd[i].max(0.05));
        w.gt[i] = (c * t + cgas * w.gt[i]) / (c + cgas).max(1e-12);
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
    let flows = w.gas_flows();
    let ctx = Ctx { gas_on, cg, o2_cell, gas_mass, amb_o2, dt };
    w.each_awake(|w, i| {
        let m = w.mat[i];
        if m == EMPTY {
            return;
        }
        let x = mat::get(m);
        let (cx, cy) = (i % w.w, i / w.w);

        // ---- Burning ----
        // ---- Fire: lights what it touches, fades, needs oxygen ----
        if m == mat::FIRE {
            w.mark(i);
            fire_cell(w, i, cx, cy, dt);
            return;
        }

        if !vacuum && burn_here(w, i, cx, cy, &ctx) {
            return;
        }

        // ---- Charring (wood → charcoal), with or without air ----
        if let Some((t0, into)) = x.chars
            && w.t[i] > t0
        {
            w.mark(i);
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
    });
    let _ = n;
    if flows {
        burn_gases(w, &ctx);
    }
    // Flame fronts: a flame runs through a fuel-air mixture far faster
    // than a cell a step (metres a second): vapour beside fresh flame gets a
    // few more goes this step.
    if !vacuum {
        let fuel_gas = |m: Mat| {
            let x = mat::get(m);
            x.kind == Kind::Gas && x.burn.is_some()
        };
        let cells: Vec<usize> = w.awake_where(|i| fuel_gas(w.mat[i]));
        for pass in 0..FLAME_PASSES {
            let mut any = false;
            for k in 0..cells.len() {
                let i = if pass % 2 == 0 { cells[k] } else { cells[cells.len() - 1 - k] };
                if !fuel_gas(w.mat[i]) {
                    continue;
                }
                let before = w.fuel[i];
                let gone = burn_here(w, i, i % w.w, i / w.w, &ctx);
                any |= gone || w.fuel[i] < before;
            }
            if !any {
                break;
            }
        }
    }
}

/// Burn cell i if it is alight (returns true if it burnt away).
fn burn_here(w: &mut World, i: usize, cx: usize, cy: usize, k: &Ctx) -> bool {
    let x = mat::get(w.mat[i]);
    let Some(b) = x.burn else { return false };
    // Fuel vapour mixed with air catches from a flame a little way off (a
    // flame front is thicker than the gaps in a mixture).
    let near = if x.kind == Kind::Gas { flame_within(w, cx, cy, 2) } else { liquid_alight(w, i) || flame_near(w, cx, cy) };
    if !(w.t[i] >= b.ignite || (w.t[i] >= b.flash && near)) {
        return false;
    }
    // (Alight, or may light by chance: kept awake.)
    w.mark(i);
    // A vapour hot enough to light itself takes a while to (ignition
    // delay: a few tenths of a second just past its autoignition point,
    // milliseconds well beyond): a quick squeeze in a cylinder needn't
    // set the charge off before the spark does, but hold it hot and it
    // knocks.
    if x.kind == Kind::Gas && !(near && w.t[i] >= b.flash) {
        let real_dt = k.dt / w.settings.heat_speed.max(1.0);
        let delay = IGNITION_DELAY * (-(w.t[i] - b.ignite) / IGNITION_EFOLD).exp();
        if !w.rng.chance((real_dt / delay).min(1.0)) {
            return false;
        }
    }
    let Ctx { gas_on, cg, o2_cell, gas_mass, amb_o2, dt } = *k;
    // A vapour cell holds a cell of gas, not of liquid: it burns
    // like a gas, all at once where the flame meets it (a premixed
    // flame front runs through a fuel-air mixture).
    let gas = x.kind == Kind::Gas;
    let f = if gas { 1.0 } else { ((w.t[i] - b.flash) / 400.0).clamp(0.05, 1.0) };
    let mass = if gas { x.weight * VOL * w.gas_factor() } else { w.mass(i) };
    let ci = w.cap(i);
    let mut burnt_total = 0.0;
    // Oxygen from the gas beside it, and from the air in the gaps
    // of a powder (its own and its neighbours'): a coal bed burns
    // inside, not just on top.
    let mut sources = [(usize::MAX, false); 25];
    let mut ns = 0;
    if x.kind == Kind::Powder {
        sources[0] = (i, false);
        ns = 1;
    }
    // Fuel vapour is mixed through the air around it: it draws on (and
    // heats) the air up to two cells off.
    const NEAR: [(i32, i32); 4] = [(1, 0), (-1, 0), (0, 1), (0, -1)];
    const MIXED: [(i32, i32); 24] = [
        (1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (1, -1), (-1, 1), (-1, -1),
        (2, 0), (-2, 0), (0, 2), (0, -2), (2, 1), (2, -1), (-2, 1), (-2, -1),
        (1, 2), (-1, 2), (1, -2), (-1, -2), (2, 2), (2, -2), (-2, 2), (-2, -2),
    ];
    let reach: &[(i32, i32)] = if x.kind == Kind::Gas { &MIXED } else { &NEAR };
    for &(dx, dy) in reach {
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
    // A fuel gas doesn't burn in air with too little oxygen left in it
    // (the limiting oxygen concentration: some 5 % for hydrogen, 11 % for
    // hydrocarbons): a vessel full of its own vapour is too rich to burn.
    if gas {
        let loc = if w.mat[i] == mat::HYDROGEN { 0.05 } else { 0.11 };
        if !sources[..ns].iter().any(|&(j, _)| w.o2[j] >= loc) {
            return false;
        }
    }
    let product = burns_to(w.mat[i], b.ash);
    let mut any_air = false;
    for &(j, flame) in &sources[..ns] {
        if w.o2[j] <= 0.005 {
            continue;
        }
        any_air = true;
        // Gaps in a powder hold less air than an open cell.
        // (Squeezed gas holds more oxygen, hot thin gas less.)
        let room_o2 = if flame { o2_cell } else { o2_cell * PORES } * w.gas_amount(j);
        let want = b.rate * RATE_PER_FACE * f * dt * if flame { 1.0 } else { 0.5 };
        let avail = w.o2[j] * room_o2;
        // Burning stalls as the fuel nears the flame temperature
        // (the heat has to go somewhere first).
        let cap = flame_limit(amb_o2.max(w.o2[j]));
        // The gas the flame heats: open space beside it, or the
        // air in the gaps of the bed (less of it).
        let cgj = if flame { cg } else { cg * PORES } * w.gas_amount(j);
        let mut room_heat = ((cap - w.t[i]) * ci).max(0.0);
        if gas_on {
            room_heat += ((cap - w.gt[j]) * cgj).max(0.0);
        }
        let burnt = want.min(avail / b.o2).min(w.fuel[i] * mass - burnt_total).min(room_heat / b.heat).max(0.0);
        if burnt <= 0.0 {
            continue;
        }
        burnt_total += burnt;
        // The oxygen used, into what it burns to (a mole of it a mole:
        // near enough, by volume): carbon dioxide, sulfur dioxide, steam.
        let used = (burnt * b.o2 / room_o2).min(w.o2[j]);
        w.o2[j] -= used;
        if let Some(p) = product
            && w.slice == 0
            && w.gas_flows()
            && w.mat[j] != mat::FIRE
        {
            let v = (w.sp.get(j, p) + used).min(1.0);
            w.sp.set(j, p, v);
        }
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
            w.set_gt(j, w.gt[j] + g / cgj);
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
            if b.ash == EMPTY || (crate::gases::carried(b.ash) && w.gas_flows()) || !w.rng.chance(b.ash_chance) {
                if gas_on {
                    leave_gas(w, i, t.min(flame_limit(amb_o2)), k.cg);
                }
                w.mat[i] = EMPTY;
            } else if b.ash == mat::OXIDE {
                // A metal burnt: its own oxide.
                let k = mat::metal_or_powder(w.mat[i]).unwrap_or(0);
                w.set_aux(i, mat::OXIDE, t, crate::solution::metal_code(k));
            } else {
                w.set(i, b.ash, t);
            }
            return true;
        }
    }
    // A part-burnt fuel vapour with no air left about it: what remains
    // goes off as soot and smoke in the burnt gas (a rich flame), rather
    // than lingering half-lit to relight the next fresh charge.
    if gas && gas_on && !any_air && w.fuel[i] < 0.999 {
        let t = w.t[i];
        leave_gas(w, i, t.min(flame_limit(amb_o2)), k.cg);
        w.mat[i] = EMPTY;
        w.soot[i] = (w.soot[i] + 0.3).min(1.0);
        return true;
    }
    false
}

/// The gas fuel m (burning to `ash`) turns the oxygen it uses into:
/// sulfur to sulfur dioxide, hydrogen to steam, carbon fuels to carbon
/// dioxide; metals and the like take the oxygen in.
fn burns_to(m: Mat, ash: Mat) -> Option<usize> {
    use crate::gases::s;
    match ash {
        mat::SO2 => Some(s::SO2),
        mat::STEAM => Some(s::STEAM),
        mat::CO2 => Some(s::CO2),
        mat::QUICKLIME | mat::HEMATITE | mat::ALUMINA | mat::OXIDE => None,
        _ if mat::metal_or_powder(m).is_some() => None,
        _ => Some(s::CO2),
    }
}

/// Ignition delay of a fuel vapour at its autoignition temperature (s),
/// and the warming over that which cuts it e-fold (K).
const IGNITION_DELAY: f32 = 0.3;
const IGNITION_EFOLD: f32 = 80.0;

/// Gas this hot lights fuel vapour near it (a flame is ~2000 K; burnt gas
/// let out of a cylinder is well under this).
const VAPOUR_LIGHTS: f32 = 1300.0;

/// Extra goes a fuel vapour gets each step to catch from a flame beside it.
const FLAME_PASSES: usize = 6;

#[derive(Clone, Copy)]
struct Ctx {
    gas_on: bool,
    cg: f32,
    o2_cell: f32,
    gas_mass: f32,
    amb_o2: f32,
    dt: f32,
}


// ---- Fuel gases mixed in the air (see `gases`) ----

/// A fuel gas in the air: which, heat given off burning (J/mol), oxygen
/// it takes, carbon dioxide and steam it gives (mol per mol), its lower
/// flammable limit (share of the gas: leaner, a flame won't run through
/// it) and the oxygen share it needs (the limiting oxygen concentration:
/// richer in fuel than that, it won't burn).
struct Fuel {
    k: usize,
    heat: f32,
    o2: f32,
    co2: f32,
    h2o: f32,
    lean: f32,
    loc: f32,
}

const FUELS: [Fuel; 6] = {
    use crate::gases::s;
    [
        Fuel { k: s::H2, heat: 242e3, o2: 0.5, co2: 0.0, h2o: 1.0, lean: 0.04, loc: 0.05 },
        Fuel { k: s::CH4, heat: 802e3, o2: 2.0, co2: 1.0, h2o: 2.0, lean: 0.05, loc: 0.12 },
        Fuel { k: s::C3H8, heat: 2044e3, o2: 5.0, co2: 3.0, h2o: 4.0, lean: 0.021, loc: 0.115 },
        Fuel { k: s::CO, heat: 283e3, o2: 0.5, co2: 1.0, h2o: 0.0, lean: 0.125, loc: 0.055 },
        Fuel { k: s::ALCOHOL, heat: 1235e3, o2: 3.0, co2: 2.0, h2o: 3.0, lean: 0.033, loc: 0.105 },
        Fuel { k: s::ACETONE, heat: 1659e3, o2: 4.0, co2: 3.0, h2o: 3.0, lean: 0.025, loc: 0.115 },
    ]
};

/// Fuel gas k's (autoignition, flash point): from its material's burning,
/// carbon monoxide's own.
fn lights(k: usize) -> (f32, f32) {
    let m = crate::gases::mat_of(k).0;
    match mat::get(m).burn {
        Some(b) => (b.ignite, b.flash),
        None => (882.0, 20.0),
    }
}

/// How far below its autoignition temperature (K) unlit fuel gas is kept
/// watched (its tile awake), as it may be heating towards it.
const AUTOIGNITE_WATCH: f32 = 150.0;

/// Does cell i's gas hold any fuel gas?
fn fuelled(w: &World, i: usize) -> bool {
    w.mat[i] == EMPTY && w.gd[i] > 0.0 && FUELS.iter().any(|f| w.sp.has(f.k) && w.sp.get(i, f.k) > 1e-3)
}

/// Burn the fuel gases mixed into the air where alight: hot enough to
/// light by themselves (after the ignition delay), or a flame (fire, or
/// flame-hot gas) close by in a mixture that will carry one. Burning by
/// the mole — fuel and oxygen into carbon dioxide and steam — the heat
/// into the gas: a flame runs through a fuel-air mixture, a closed vessel
/// of it bursts. (Then the flame fronts: see `step`.)
fn burn_gases(w: &mut World, k: &Ctx) {
    if !FUELS.iter().any(|f| w.sp.has(f.k)) {
        return;
    }
    // (Where the air's other gases are: elsewhere there's no fuel in it.)
    let cells: Vec<usize> = w.awake_where_par_in(crate::air::gas_tiles(w), |i| fuelled(w, i));
    if cells.is_empty() {
        return;
    }
    for pass in 0..=FLAME_PASSES {
        let mut any = false;
        for q in 0..cells.len() {
            let i = if pass % 2 == 0 { cells[q] } else { cells[cells.len() - 1 - q] };
            if fuelled(w, i) && burn_gas(w, i, k, pass > 0) {
                any = true;
            }
        }
        if !any {
            break;
        }
    }
}

/// Burn the fuel in cell i's gas if alight (only from a flame beside it,
/// on the flame front's extra passes). True if it burnt.
fn burn_gas(w: &mut World, i: usize, k: &Ctx, front: bool) -> bool {
    use crate::gases::{self, Gas};
    let (cx, cy) = (i % w.w, i / w.w);
    let t = if k.gas_on { w.gt[i] } else { w.t[i] };
    let o2 = w.o2[i];
    let mut burnt_any = false;
    let mut flame: Option<bool> = None;
    // (Hot, a mixture burns leaner and with less oxygen: the limits fall
    // ~7 % a hundred degrees (Burgess–Wheeler) — a compressed charge
    // lights where a cold one wouldn't.)
    let bw = (1.0 - 0.000721 * (t - 298.0)).clamp(0.2, 1.0);
    for f in &FUELS {
        let x = w.sp.get(i, f.k);
        if x <= 1e-3 || o2 < f.loc * bw {
            continue;
        }
        let (ignite, flash) = lights(f.k);
        // (The flame looked for last: most cells are too lean to light.)
        let lit = (t >= flash && x >= f.lean * bw && *flame.get_or_insert_with(|| flame_within(w, cx, cy, 2))) || (!front && t >= ignite && {
            // (Hot enough by itself: after a delay, shorter the hotter.)
            let real_dt = k.dt / w.settings.heat_speed.max(1.0);
            let delay = IGNITION_DELAY * (-(t - ignite) / IGNITION_EFOLD).exp();
            w.rng.chance((real_dt / delay).min(1.0))
        });
        if !lit {
            // (Kept awake only near lighting by itself: a flame, a spark or
            // a hot surface that could light it wakes its own tiles, and a
            // cold unlit mixture drifting through a room needn't keep the
            // world there awake.)
            if t >= ignite - AUTOIGNITE_WATCH {
                w.mark(i);
            }
            continue;
        }
        let g = w.gd[i];
        let fuel = g * x;
        let burnt = fuel.min(g * w.o2[i] / f.o2);
        if burnt <= 1e-7 {
            continue;
        }
        gases::take(w, i, Gas::S(f.k), burnt);
        gases::take(w, i, Gas::O2, burnt * f.o2);
        let tg = w.gt[i];
        if f.co2 > 0.0 {
            gases::add(w, i, Gas::S(gases::s::CO2), burnt * f.co2, tg);
        }
        if f.h2o > 0.0 {
            gases::add(w, i, Gas::S(gases::s::STEAM), burnt * f.h2o, tg);
        }
        if k.gas_on && w.gd[i] > 0.0 {
            // (Moles: as many as the gas the cell stands for holds.)
            let mol = burnt * crate::salts::MOL_PER_GD * VOL * w.gas_factor();
            let heat = mol * f.heat;
            // (No hotter than a flame in that much oxygen gets.)
            let tn = (w.gt[i] + heat / (w.gd[i] * k.cg).max(1e-12)).min(flame_limit(o2).max(w.gt[i]));
            w.set_gt(i, tn);
        }
        burnt_any = true;
    }
    if burnt_any {
        w.mark(i);
    }
    burnt_any
}
