//! The gases mixed in the air reacting (see `gases`): each empty cell's
//! gas is a mixture, and what's in it reacts by the mole, with the
//! catalysts, solids and liquids beside it and with itself.
//!
//! - Haber: nitrogen and hydrogen over hot iron, under pressure, to
//!   ammonia (four volumes of gas to two); hot and below ~10 atm ammonia
//!   breaks back down.
//! - Ostwald: ammonia with the air's oxygen over hot platinum, to
//!   nitrogen dioxide and steam.
//! - Contact: sulfur dioxide with oxygen over hot platinum or vanadium,
//!   to trioxide.
//! - Carbon monoxide takes the oxygen from hot oxides (a blast furnace);
//!   carbon dioxide over hot carbon gives carbon monoxide, steam water
//!   gas; slaked lime takes up carbon dioxide.
//! - Chlorine and hydrogen, lit, go off to hydrogen chloride; chlorine
//!   takes metals; hydrogen chloride and ammonia meet as a white smoke of
//!   ammonium chloride.
//! - Gases that dissolve (ammonia, hydrogen chloride, the oxides of
//!   nitrogen, sulfur and carbon) go into the liquid beside them.

use crate::gases::{self, s, Gas};
use crate::mat::{self, *};
use crate::salts::MOL_PER_GD;
use crate::world::World;

const N4: [(i32, i32); 4] = [(1, 0), (-1, 0), (0, 1), (0, -1)];
const N8: [(i32, i32); 8] = [(1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (-1, 1), (1, -1), (-1, -1)];

/// Least share of a gas that reacts.
const TRACE: f32 = 2e-3;

/// Gases that react with something (cells holding none are skipped).
/// The gases that react with each other or over a catalyst (Haber,
/// ammonia, contact process, hydrogen and chlorine, ammonium chloride).
const GAS_PHASE: [usize; 5] = [s::H2, s::NH3, s::SO2, s::CL2, s::HCL];
const ACTIVE: [usize; 11] = [s::STEAM, s::CO2, s::CO, s::H2, s::NH3, s::HCL, s::CL2, s::SO2, s::SO3, s::NO2, s::BR2];

/// Does the atmosphere itself hold any gas that reacts (carbon dioxide's)?
pub fn in_atmosphere(w: &World) -> bool {
    let amb = crate::world::ambient_mix(w.settings.atmosphere);
    ACTIVE.iter().any(|&k| amb[k] > TRACE)
}

/// Does cell i's gas hold anything that may react?
#[inline]
pub fn active(w: &World, i: usize) -> bool {
    w.mat[i] == EMPTY && w.gd[i] > 0.0 && ACTIVE.iter().any(|&k| w.sp.has(k) && w.sp.get(i, k) > TRACE)
}

/// The share of nitrogen in cell i's gas.
fn n2(w: &World, i: usize) -> f32 {
    gases::share(w, i, Gas::N2)
}

/// Heat the gas of cell i by `amt` (cells' worth) of reaction giving
/// `j_mol` joules a mole (cooling if negative).
fn warm(w: &mut World, i: usize, amt: f32, j_mol: f32) {
    if w.gd[i] <= 0.0 || !w.settings.gas_heat {
        return;
    }
    let mol = amt * MOL_PER_GD * VOL * w.gas_factor();
    let c = w.gas_capacity() * w.gd[i];
    let t = (w.gt[i] + mol * j_mol / c.max(1e-12)).clamp(20.0, 3500.0);
    w.set_gt(i, t);
}

/// The hottest cell of metal `syms` (solid, molten, powdered) among the 8
/// round i: a catalyst works at its own temperature.
fn catalyst(w: &World, i: usize, syms: &[&str]) -> Option<f32> {
    let (x, y) = (i % w.w, i / w.w);
    N8.iter()
        .filter_map(|&(dx, dy)| w.nb(x, y, dx, dy))
        .filter(|&j| metal_or_powder(w.mat[j]).is_some_and(|k| mat::get(w.mat[j]).kind != Kind::Gas && syms.contains(&METALS[k].symbol)))
        .map(|j| w.t[j])
        .reduce(f32::max)
}

fn is_carbon(m: Mat) -> bool {
    matches!(m, CHARCOAL | COKE | COAL)
}

/// Moles of carbon a cell (a m³) of carbon holds.
const CARBON_MOL: f32 = 120_000.0;

/// Cell i's gas this step (an empty cell holding some). False if nothing
/// in it reacts.
pub fn step(w: &mut World, i: usize, dh: f32) -> bool {
    if !active(w, i) {
        return false;
    }
    let dt = dh / w.settings.heat_speed.max(1.0);
    let t = w.gt[i];
    // A side picked a step: what's there.
    let (cx, cy) = (i % w.w, i / w.w);
    let (dx, dy) = N4[w.rng.below(4)];
    let j = w.nb(cx, cy, dx, dy);
    // (Open air beside it, and none of the gases that react with each
    // other or a catalyst: nothing to do. Most cells, the cheap way.)
    if j.is_none_or(|j| w.mat[j] == EMPTY) && GAS_PHASE.iter().all(|&k| !w.sp.has(k) || w.sp.get(i, k) <= TRACE) {
        return false;
    }
    let x = w.sp.mix(i);
    let mut any = false;
    // ---- Into the liquid beside it ----
    if let Some(j) = j
        && mat::get(w.mat[j]).kind == Kind::Liquid
    {
        for k in [s::NH3, s::HCL, s::NO2, s::SO3, s::SO2, s::CO2, s::CL2] {
            if x[k] > TRACE && crate::acid::absorb_gas(w, i, k, j, dt * 4.0) {
                any = true;
                break;
            }
        }
    }
    // ---- With the solid beside it ----
    if let Some(j) = j {
        let n = w.mat[j];
        let tj = w.t[j];
        if x[s::CO] > TRACE && crate::volatile::mond(w, i, j, dt * 4.0) {
            any = true;
        } else if x[s::CO] > TRACE && carbon_monoxide(w, i, j, t) {
            any = true;
        } else if x[s::CO2] > TRACE && is_carbon(n) && t.max(tj) > 1000.0 {
            // C + CO₂ → 2 CO (taking heat).
            let a = w.gd[i] * x[s::CO2] * (2.0 * dt).min(1.0);
            gases::take(w, i, Gas::S(s::CO2), a);
            gases::add(w, i, Gas::S(s::CO), 2.0 * a, t);
            warm(w, i, a, -172e3);
            wear(w, j, a * MOL_PER_GD / CARBON_MOL, None);
            any = true;
        } else if x[s::STEAM] > TRACE && is_carbon(n) && t.max(tj) > 1100.0 {
            // C + H₂O → CO + H₂ (taking heat): water gas.
            let a = w.gd[i] * x[s::STEAM] * (2.0 * dt).min(1.0);
            gases::take(w, i, Gas::S(s::STEAM), a);
            gases::add(w, i, Gas::S(s::CO), a, t);
            gases::add(w, i, Gas::S(s::H2), a, t);
            warm(w, i, a, -131e3);
            wear(w, j, a * MOL_PER_GD / CARBON_MOL, None);
            any = true;
        } else if x[s::CO2] > TRACE && n == HYDROXIDE && METALS[crate::solution::metal_of(w.aux[j])].symbol == "Ca" {
            // Ca(OH)₂ + CO₂ → CaCO₃ + H₂O (~30 000 mol a m³ of lime).
            let a = w.gd[i] * x[s::CO2] * (2.0 * dt).min(1.0);
            gases::take(w, i, Gas::S(s::CO2), a);
            wear(w, j, a * MOL_PER_GD / 30_000.0, Some(LIMESTONE));
            any = true;
        } else if x[s::CL2] > TRACE && crate::volatile::chlorinate(w, i, j, dt * 4.0) {
            any = true;
        } else if x[s::CL2] > TRACE && chlorine_on_metal(w, i, j, dt) {
            any = true;
        }
    }
    // ---- Over catalysts, and with each other ----
    any |= haber(w, i, dt);
    any |= ammonia(w, i, dt);
    any |= contact(w, i, dt);
    any |= chlorine_hydrogen(w, i);
    any |= smoke(w, i);
    any
}

/// The solid j worn down by `by` (of its cell), to `to` (or nothing) when
/// it's gone.
fn wear(w: &mut World, j: usize, by: f32, to: Option<Mat>) {
    w.fuel[j] -= by;
    w.mark(j);
    if w.fuel[j] <= 0.0 {
        match to {
            Some(m) => {
                let t = w.t[j];
                w.set(j, m, t);
            }
            None => w.clear_cell(j),
        }
    }
}

/// N₂ + 3 H₂ → 2 NH₃ over iron, hot and under pressure.
fn haber(w: &mut World, i: usize, dt: f32) -> bool {
    let h2 = w.sp.get(i, s::H2);
    if h2 < TRACE {
        return false;
    }
    let p = w.pressure_at(i);
    if p < 50.0 || n2(w, i) < TRACE {
        return false;
    }
    let t = w.gt[i];
    if catalyst(w, i, &["Fe"]).is_none_or(|tc| tc.max(t) < 600.0) {
        return false;
    }
    w.mark(i);
    let g = w.gd[i];
    let a = (g * n2(w, i)).min(g * h2 / 3.0) * (0.5 * dt * (p / 200.0).min(2.0)).min(1.0);
    gases::take(w, i, Gas::N2, a);
    gases::take(w, i, Gas::S(s::H2), 3.0 * a);
    gases::add(w, i, Gas::S(s::NH3), 2.0 * a, t);
    warm(w, i, 2.0 * a, 46e3);
    true
}

/// Ammonia: burnt over hot platinum with the air's oxygen to nitrogen
/// dioxide (Ostwald); broken down hot at low pressure.
fn ammonia(w: &mut World, i: usize, dt: f32) -> bool {
    let nh3 = w.sp.get(i, s::NH3);
    if nh3 < TRACE {
        return false;
    }
    let t = w.gt[i];
    let g = w.gd[i];
    if w.o2[i] > 0.02 && catalyst(w, i, &["Pt"]).is_some_and(|tc| tc > 1000.0) {
        // 4 NH₃ + 7 O₂ → 4 NO₂ + 6 H₂O.
        w.mark(i);
        let a = (g * nh3).min(g * w.o2[i] / 1.75) * (60.0 * dt).min(1.0);
        gases::take(w, i, Gas::S(s::NH3), a);
        gases::take(w, i, Gas::O2, 1.75 * a);
        gases::add(w, i, Gas::S(s::NO2), a, t);
        gases::add(w, i, Gas::S(s::STEAM), 1.5 * a, t);
        warm(w, i, a, 280e3);
        return true;
    }
    // 2 NH₃ → N₂ + 3 H₂, hot, below ~10 atm (faster over iron).
    let over_iron = catalyst(w, i, &["Fe"]).is_some_and(|tc| tc.max(t) > 800.0);
    if (over_iron || t > 1100.0) && w.pressure_at(i) < 10.0 {
        w.mark(i);
        let a = g * nh3 * (0.5 * dt).min(1.0);
        gases::take(w, i, Gas::S(s::NH3), a);
        gases::add(w, i, Gas::N2, 0.5 * a, t);
        gases::add(w, i, Gas::S(s::H2), 1.5 * a, t);
        warm(w, i, a, -46e3);
        return true;
    }
    false
}

/// 2 SO₂ + O₂ → 2 SO₃ over hot platinum or vanadium.
fn contact(w: &mut World, i: usize, dt: f32) -> bool {
    let so2 = w.sp.get(i, s::SO2);
    if so2 < TRACE || w.o2[i] < 0.02 || !catalyst(w, i, &["Pt", "V"]).is_some_and(|tc| (700.0..=900.0).contains(&tc)) {
        return false;
    }
    w.mark(i);
    let (g, t) = (w.gd[i], w.gt[i]);
    let a = (g * so2).min(2.0 * g * w.o2[i]) * (8.0 * dt).min(1.0);
    gases::take(w, i, Gas::S(s::SO2), a);
    gases::take(w, i, Gas::O2, 0.5 * a);
    gases::add(w, i, Gas::S(s::SO3), a, t);
    warm(w, i, a, 99e3);
    true
}

/// Carbon monoxide taking the oxygen from a hot oxide j (iron ore from
/// ~780 °C, copper oxide from ~250 °C...), to carbon dioxide; the oxide
/// worn down by the moles it gave.
fn carbon_monoxide(w: &mut World, i: usize, j: usize, t: f32) -> bool {
    let Some(k) = crate::ore::oxide_metal(w, j) else { return false };
    let a = crate::ore::affinity(k);
    if a > 360.0 {
        return false;
    }
    let tj = w.t[j];
    if t.max(tj) < 400.0 + 2.4 * a {
        return false;
    }
    w.mark(i);
    let o = match w.mat[j] {
        HEMATITE => 98_000.0,
        MAGNETITE => 89_000.0,
        WUSTITE => 80_000.0,
        COPPER_OXIDE => 79_000.0,
        CASSITERITE => 92_000.0,
        _ => 80_000.0,
    };
    let co = gases::amount(w, i, Gas::S(s::CO));
    gases::take(w, i, Gas::S(s::CO), co);
    gases::add(w, i, Gas::S(s::CO2), co, t);
    w.fuel[j] -= co * MOL_PER_GD / o;
    if w.fuel[j] <= 0.0 {
        let tn = tj - 60.0;
        let metal = if tn >= METAL_BOIL[k].0 { metal_vapour(k) } else if tn >= METALS[k].melt { metal_molten(k) } else { metal_solid(k) };
        w.set(j, metal, tn);
    }
    w.mark(j);
    true
}

/// Chlorine on the metal j: alkali metals at once, others hot or
/// powdered; a cell of chlorine's worth (as a gas cell held) takes a cell
/// of metal to its chloride.
fn chlorine_on_metal(w: &mut World, i: usize, j: usize, dt: f32) -> bool {
    let Some(k) = crate::acid::metal_in(w, j) else { return false };
    let r = crate::acid::reactivity(k);
    let alkali = r.series >= 8.5;
    let fine = mat::get(w.mat[j]).kind == Kind::Powder;
    let hot = w.t[j] > 500.0 || fine;
    if !(alkali || hot && r.series > 2.5) {
        return false;
    }
    w.mark(i);
    let rate = (if alkali { 3.0 } else { 0.6 }) * dt * 4.0;
    let per = gases::unit(Gas::S(s::CL2));
    let have = gases::amount(w, i, Gas::S(s::CL2));
    let a = have.min(per * rate.min(1.0));
    let got = gases::take(w, i, Gas::S(s::CL2), a);
    if got <= 0.0 || !w.rng.chance((got / per).min(1.0)) {
        return true;
    }
    let t = w.t[j] + if alkali { 1200.0 } else { 300.0 };
    if METALS[k].symbol == "Na" {
        w.set(j, NACL, t.min(1300.0));
    } else {
        let p = crate::salts::Pair::metal(k, crate::salts::an::CHLORIDE);
        w.set_aux(j, METAL_SALT, t.min(1300.0), crate::salts::encode(p));
    }
    true
}

/// H₂ + Cl₂ → 2 HCl, lit by a flame, a spark or heat: a flame front runs
/// through the mixture (hot gas lights the next).
fn chlorine_hydrogen(w: &mut World, i: usize) -> bool {
    let (cl, h) = (w.sp.get(i, s::CL2), w.sp.get(i, s::H2));
    if cl < TRACE || h < TRACE {
        return false;
    }
    let t = w.gt[i];
    let (x, y) = (i % w.w, i / w.w);
    let lit = t > 520.0 || N4.iter().any(|&(dx, dy)| w.nb(x, y, dx, dy).is_some_and(|j| matches!(w.mat[j], FIRE | SPARK) || (w.mat[j] == EMPTY && w.gt[j] > 900.0)));
    if !lit {
        return false;
    }
    let a = w.gd[i] * cl.min(h);
    gases::take(w, i, Gas::S(s::CL2), a);
    gases::take(w, i, Gas::S(s::H2), a);
    gases::add(w, i, Gas::S(s::HCL), 2.0 * a, t);
    warm(w, i, 2.0 * a, 92e3);
    for (dx, dy) in N4 {
        if let Some(j) = w.nb(x, y, dx, dy) {
            w.mark(j);
        }
    }
    true
}

/// NH₃ + HCl → NH₄Cl: where they meet, a white smoke (a cell of it, once
/// there's a cell's worth made here).
fn smoke(w: &mut World, i: usize) -> bool {
    let (a1, a2) = (w.sp.get(i, s::NH3), w.sp.get(i, s::HCL));
    if a1 < TRACE || a2 < TRACE {
        return false;
    }
    let a = w.gd[i] * a1.min(a2);
    gases::take(w, i, Gas::S(s::NH3), a);
    gases::take(w, i, Gas::S(s::HCL), a);
    warm(w, i, a, 176e3);
    // The smoke: a cell of it, by chance as there's a cell's worth made
    // (its air pushed aside).
    // (A cell of smoke for a cell's worth of each gas, as two cells of
    // them made one.)
    let unit = 1.0;
    if w.rng.chance((a / unit).min(1.0)) && gases::evict(w, i) {
        let tn = w.gt[i].min(600.0);
        w.set(i, NH4CL, tn);
        w.gd[i] = unit;
    }
    w.mark(i);
    true
}
