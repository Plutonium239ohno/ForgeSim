//! More reactions: industrial gas chemistry, furnace gases, sulfur.
//!
//! - Haber: nitrogen and hydrogen over hot iron (~330 °C up), under
//!   pressure (from ~50 atm, faster the higher: plants run at ~200), give
//!   ammonia: four volumes of gas to two, so the pressure drops as it
//!   goes. Hot (from ~530 °C over iron, ~830 °C bare) and below ~10 atm,
//!   ammonia breaks back down.
//! - Ostwald: ammonia with air over hot platinum (~730 °C up) burns to
//!   nitrogen oxide, nitrogen dioxide in the air (and steam); nitrogen
//!   dioxide dissolves in water as nitric acid.
//! - Contact: sulfur dioxide with air over hot platinum or vanadium
//!   (~430-630 °C) turns to trioxide, which water takes up as strong
//!   sulfuric acid; dioxide alone makes a weak one.
//! - Carbon dioxide over hot carbon (~730 °C up) gives carbon monoxide,
//!   twice the gas; steam over it (~830 °C up), hydrogen and carbon
//!   monoxide (water gas). Carbon monoxide takes the oxygen from hot iron
//!   ore (~780 °C), copper oxide (~250 °C) and the like as it flows
//!   through, going to carbon dioxide: a blast furnace.
//! - Slaked lime takes up carbon dioxide, setting back to limestone (lime
//!   mortar).
//! - Sulfur, charcoal and saltpetre (solar salt) together, lit, go off as
//!   gunpowder.
//!
//! Gas goes by the mole: a cell of gas holds ~42 mol a m³ at an atmosphere
//! (`gd` of it), a solid tens of thousands, so a solid is worn down a
//! little by each cell of gas that reacts with it.

use crate::mat::{self, *};
use crate::ore::{affinity, oxide_metal};
use crate::world::World;

const N4: [(i32, i32); 4] = [(1, 0), (-1, 0), (0, 1), (0, -1)];
const N8: [(i32, i32); 8] = [(1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (-1, 1), (1, -1), (-1, -1)];

/// Moles of gas a m³ at an atmosphere and the ambient temperature (what
/// `gd` counts in).
const MOL_PER_GD: f32 = 101_325.0 / (8.314 * 293.0);

/// Cells handled here.
pub fn reacts(m: Mat) -> bool {
    matches!(m, NITROGEN | AMMONIA | NO2 | SO2 | CO | CO2 | STEAM | SULFUR)
}

fn is_carbon(m: Mat) -> bool {
    matches!(m, CHARCOAL | COKE | COAL)
}

/// Moles of carbon a cell (a m³) of carbon holds.
const CARBON_MOL: f32 = 120_000.0;

/// The hottest cell of metal `syms` (solid, molten, powdered) among the 8
/// round i: a catalyst works at its own temperature, whatever the gas
/// passing over it.
fn catalyst(w: &World, i: usize, syms: &[&str]) -> Option<f32> {
    let (x, y) = (i % w.w, i / w.w);
    N8.iter()
        .filter_map(|&(dx, dy)| w.nb(x, y, dx, dy))
        .filter(|&j| metal_or_powder(w.mat[j]).is_some_and(|k| mat::get(w.mat[j]).kind != Kind::Gas && syms.contains(&METALS[k].symbol)))
        .map(|j| w.t[j])
        .reduce(f32::max)
}

/// The 8 cells round i that hold m.
fn around(w: &World, i: usize, m: Mat) -> Vec<usize> {
    let (x, y) = (i % w.w, i / w.w);
    N8.iter().filter_map(|&(dx, dy)| w.nb(x, y, dx, dy)).filter(|&j| w.mat[j] == m).collect()
}

/// A gas cell's moles (a m³).
fn gas_mol(w: &World, i: usize) -> f32 {
    w.gd[i].max(0.0) * MOL_PER_GD
}

/// Cell i this step; false if nothing here reacts.
pub fn react(w: &mut World, i: usize, dh: f32) -> bool {
    let dt = dh / w.settings.heat_speed.max(1.0);
    let m = w.mat[i];
    let t = w.t[i];
    match m {
        NITROGEN => haber(w, i, t, dt),
        AMMONIA => ammonia(w, i, t, dt),
        NO2 | SO2 => dissolves(w, i, m, dt) || (m == SO2 && contact(w, i)),
        CO => carbon_monoxide(w, i, t),
        CO2 => carbon_dioxide(w, i, t),
        STEAM => water_gas(w, i, t),
        SULFUR => gunpowder(w, i, t),
        _ => false,
    }
}

/// N₂ + 3 H₂ → 2 NH₃ over iron, hot and under pressure.
fn haber(w: &mut World, i: usize, t: f32, dt: f32) -> bool {
    let p = w.pressure_at(i);
    if p < 50.0 {
        return false;
    }
    if catalyst(w, i, &["Fe"]).is_none_or(|tc| tc.max(t) < 600.0) {
        return false;
    }
    let h = around(w, i, HYDROGEN);
    if h.len() < 3 {
        return false;
    }
    w.mark(i);
    if !w.rng.chance((0.5 * dt * (p / 200.0).min(2.0)).min(1.0)) {
        return true;
    }
    // Four cells' gas to two (and 46 kJ a mole of ammonia out).
    let q = 46e3 * 2.0 * gas_mol(w, i) * VOL;
    let tn = t + q / (2.0 * w.cap(i)).max(1e-9);
    w.set(i, AMMONIA, tn);
    w.set(h[0], AMMONIA, tn);
    w.clear_cell(h[1]);
    w.clear_cell(h[2]);
    true
}

/// Ammonia: broken down hot at low pressure; burnt over hot platinum with
/// air to nitrogen dioxide (the Ostwald process).
fn ammonia(w: &mut World, i: usize, t: f32, dt: f32) -> bool {
    let (x, y) = (i % w.w, i / w.w);
    // Over hot platinum, with air beside it.
    if catalyst(w, i, &["Pt"]).is_some_and(|tc| tc > 1000.0) {
        let air = N4.iter().filter_map(|&(dx, dy)| w.nb(x, y, dx, dy)).find(|&j| w.mat[j] == OXYGEN || w.air_o2(j) > 0.08);
        if let Some(j) = air {
            w.mark(i);
            if w.rng.chance((20.0 * dt).min(1.0)) {
                // 4 NH₃ + 7 O₂ → 4 NO₂ + 6 H₂O: as much nitrogen dioxide
                // as steam, near enough.
                let g = if w.rng.chance(0.4) { NO2 } else { STEAM };
                w.set(i, g, t + 300.0);
                if w.mat[j] == OXYGEN {
                    w.clear_cell(j);
                } else {
                    w.o2[j] = (w.o2[j] - 0.15).max(0.0);
                }
            }
            return true;
        }
    }
    // 2 NH₃ → N₂ + 3 H₂, hot, below ~10 atm (faster over iron).
    let over_iron = catalyst(w, i, &["Fe"]).is_some_and(|tc| tc.max(t) > 800.0);
    if (over_iron || t > 1100.0) && w.pressure_at(i) < 10.0 {
        w.mark(i);
        if w.rng.chance((0.5 * dt).min(1.0)) {
            // Each cell of ammonia two of gas: a quarter nitrogen.
            let g = if w.rng.chance(0.25) { NITROGEN } else { HYDROGEN };
            w.set(i, g, t - 40.0);
            w.gd[i] *= 2.0;
        }
        return true;
    }
    false
}

/// Nitrogen dioxide or sulfur dioxide (or trioxide) into water beside it:
/// acid (nitric; weak sulfurous, near enough sulfuric; trioxide, strong).
fn dissolves(w: &mut World, i: usize, m: Mat, dt: f32) -> bool {
    let (x, y) = (i % w.w, i / w.w);
    let (dx, dy) = N4[w.rng.below(4)];
    let Some(j) = w.nb(x, y, dx, dy) else { return false };
    let n = w.mat[j];
    let (acid, ions) = if m == NO2 { (NITRIC, 15_000.0) } else { (SULFURIC, 36_000.0) };
    if !(n == WATER || n == acid) {
        return false;
    }
    w.mark(i);
    if !w.rng.chance((4.0 * dt).min(1.0)) {
        return true;
    }
    let trioxide = m == SO2 && w.aux[i] == 1;
    // Acid made, as a share of the concentrated: (3 NO₂ + H₂O → 2 HNO₃ +
    // NO; SO₃ + H₂O → H₂SO₄, two H⁺ a mole.) Sulfur dioxide alone makes a
    // weak acid only (up to ~6 %).
    let per = if m == NO2 { 2.0 / 3.0 } else { 2.0 };
    let add = gas_mol(w, i) * per / ions;
    let a = if n == acid { crate::solution::amount(acid, w.aux[j]) } else { 0.0 };
    let most = if m == SO2 && !trioxide { 0.06 } else { 1.0 };
    if a + add > most {
        return true;
    }
    let tj = w.t[j];
    w.set_aux(j, acid, tj + 2.0, crate::solution::with_amount(acid, 0, a + add));
    w.clear_cell(i);
    true
}

/// 2 SO₂ + O₂ → 2 SO₃ over hot platinum or vanadium, with air.
fn contact(w: &mut World, i: usize) -> bool {
    if w.aux[i] == 1 || !catalyst(w, i, &["Pt", "V"]).is_some_and(|tc| (700.0..=900.0).contains(&tc)) {
        return false;
    }
    let (x, y) = (i % w.w, i / w.w);
    let air = N4.iter().filter_map(|&(dx, dy)| w.nb(x, y, dx, dy)).find(|&j| w.mat[j] == OXYGEN || w.air_o2(j) > 0.05);
    let Some(j) = air else { return false };
    w.mark(i);
    w.aux[i] = 1;
    w.t[i] += 60.0;
    if w.mat[j] == OXYGEN {
        if w.rng.chance(0.5) {
            w.clear_cell(j);
        }
    } else {
        w.o2[j] = (w.o2[j] - 0.1).max(0.0);
    }
    true
}

/// Carbon monoxide: takes the oxygen from a hot oxide it touches (iron
/// ore from ~780 °C, copper oxide from ~250 °C...), going to carbon
/// dioxide; the oxide is worn down by the moles it gave.
fn carbon_monoxide(w: &mut World, i: usize, t: f32) -> bool {
    let (x, y) = (i % w.w, i / w.w);
    let (dx, dy) = N4[w.rng.below(4)];
    let Some(j) = w.nb(x, y, dx, dy) else { return false };
    let Some(k) = oxide_metal(w, j) else { return false };
    let a = affinity(k);
    // (Carbon monoxide holds its oxygen at ~280 kJ a mole, more so hot:
    // the hotter, the tighter-held the oxygen it can take.)
    if a > 360.0 {
        return false;
    }
    let from = 400.0 + 2.4 * a;
    let tj = w.t[j];
    if t.max(tj) < from {
        return false;
    }
    w.mark(i);
    // The oxide's oxygen (a m³).
    let o = match w.mat[j] {
        HEMATITE => 98_000.0,
        MAGNETITE => 89_000.0,
        WUSTITE => 80_000.0,
        COPPER_OXIDE => 79_000.0,
        CASSITERITE => 92_000.0,
        _ => 80_000.0,
    };
    w.fuel[j] -= gas_mol(w, i) / o;
    let gd = w.gd[i];
    w.set(i, CO2, t);
    w.gd[i] = gd;
    if w.fuel[j] <= 0.0 {
        let tn = tj - 60.0;
        let metal = if tn >= METAL_BOIL[k].0 { metal_vapour(k) } else if tn >= METALS[k].melt { metal_molten(k) } else { metal_solid(k) };
        w.set(j, metal, tn);
    }
    w.mark(j);
    true
}

/// Carbon dioxide: over hot carbon, carbon monoxide (C + CO₂ → 2 CO: the
/// gas doubles, and it takes heat); into slaked lime, limestone.
fn carbon_dioxide(w: &mut World, i: usize, t: f32) -> bool {
    let (x, y) = (i % w.w, i / w.w);
    let (dx, dy) = N4[w.rng.below(4)];
    let Some(j) = w.nb(x, y, dx, dy) else { return false };
    let n = w.mat[j];
    if is_carbon(n) && t.max(w.t[j]) > 1000.0 {
        w.mark(i);
        w.fuel[j] -= gas_mol(w, i) / CARBON_MOL;
        let gd = w.gd[i];
        w.set(i, CO, t - 60.0);
        w.gd[i] = gd * 2.0;
        if w.fuel[j] <= 0.0 {
            w.clear_cell(j);
        }
        return true;
    }
    if n == HYDROXIDE && METALS[crate::solution::metal_of(w.aux[j])].symbol == "Ca" {
        // Ca(OH)₂ + CO₂ → CaCO₃ + H₂O (~30 000 mol a m³ of lime).
        w.mark(i);
        w.fuel[j] -= gas_mol(w, i) / 30_000.0;
        w.clear_cell(i);
        if w.fuel[j] <= 0.0 {
            let tj = w.t[j];
            w.set(j, LIMESTONE, tj);
        }
        w.mark(j);
        return true;
    }
    false
}

/// Steam over hot carbon: water gas (C + H₂O → CO + H₂: two moles of gas
/// from one, taking heat).
fn water_gas(w: &mut World, i: usize, t: f32) -> bool {
    let (x, y) = (i % w.w, i / w.w);
    let (dx, dy) = N4[w.rng.below(4)];
    let Some(j) = w.nb(x, y, dx, dy) else { return false };
    if !is_carbon(w.mat[j]) || t.max(w.t[j]) < 1100.0 {
        return false;
    }
    w.mark(i);
    w.fuel[j] -= gas_mol(w, i) / CARBON_MOL;
    let gd = w.gd[i];
    let g = if w.rng.chance(0.5) { CO } else { HYDROGEN };
    w.set(i, g, t - 80.0);
    w.gd[i] = gd * 2.0;
    if w.fuel[j] <= 0.0 {
        w.clear_cell(j);
    }
    true
}

/// Sulfur lit beside charcoal and saltpetre (solar salt): the three go off
/// together, as gunpowder.
fn gunpowder(w: &mut World, i: usize, t: f32) -> bool {
    let (x, y) = (i % w.w, i / w.w);
    let lit = t > 520.0 || N8.iter().any(|&(dx, dy)| w.nb(x, y, dx, dy).is_some_and(|j| w.mat[j] == FIRE));
    if !lit {
        return false;
    }
    let c = around(w, i, CHARCOAL);
    // Saltpetre: solar salt, or sodium or potassium nitrate crystals.
    let s: Vec<usize> = N8
        .iter()
        .filter_map(|&(dx, dy)| w.nb(x, y, dx, dy))
        .filter(|&j| w.mat[j] == SALT || (w.mat[j] == METAL_SALT && crate::solution::anion_of(w.aux[j]) == crate::solution::NITRATE && matches!(METALS[crate::solution::metal_of(w.aux[j])].symbol, "Na" | "K")))
        .collect();
    if c.is_empty() || s.is_empty() {
        return false;
    }
    let t = t.max(700.0);
    for k in [i, c[0], s[0]] {
        w.set(k, GUNPOWDER, t);
        w.mark(k);
    }
    true
}
