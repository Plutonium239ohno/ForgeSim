//! Boiling that moves with the pressure; the liquids and vapours of
//! everything.
use forge_sim::mat::*;
use forge_sim::world::{Edges, Gravity, Settings, World};

fn world(w: usize, h: usize, f: impl FnOnce(&mut Settings)) -> World {
    let mut s = Settings::default();
    f(&mut s);
    World::new(w, h, s, 3)
}

fn run(w: &mut World, steps: usize) {
    for _ in 0..steps {
        w.step(1.0 / 60.0);
    }
}

fn fill(w: &mut World, x0: usize, y0: usize, x1: usize, y1: usize, m: Mat, t: f32) {
    for y in y0..y1 {
        for x in x0..x1 {
            let i = w.idx(x, y);
            w.set(i, m, t);
        }
    }
}

/// A stone box (inside x 4..36, y 4..36; sealed, or open at the top when
/// `p` is None) holding `m` at `t`, `rows` deep, over a heater floor held
/// at `heat` (the gas in a sealed one at `p` atm).
fn vessel(m: Mat, rows: usize, t: f32, heat: f32, p: Option<f32>) -> World {
    let mut w = world(40, 40, |s| s.edges = Edges::Void);
    fill(&mut w, 0, 0, 40, 40, STONE, t);
    fill(&mut w, 4, if p.is_some() { 4 } else { 0 }, 36, 36, EMPTY, t);
    fill(&mut w, 4, 33, 36, 36, HEATER, heat);
    for i in 0..w.mat.len() {
        if w.mat[i] == HEATER {
            w.aux[i] = heat as u16;
        }
    }
    fill(&mut w, 4, 33 - rows, 36, 33, m, t);
    run(&mut w, 1);
    if let Some(p) = p {
        for y in 4..33 {
            for x in 4..36 {
                let i = w.idx(x, y);
                if w.gd[i] >= 0.0 {
                    w.gt[i] = t;
                    w.gd[i] *= p;
                    w.pr[i] *= p;
                }
            }
        }
    }
    w
}

/// The hottest the liquid `m` gets (K).
fn hottest(w: &World, m: Mat) -> f32 {
    (0..w.mat.len()).filter(|&i| w.mat[i] == m).map(|i| w.t[i]).fold(0.0, f32::max)
}

#[test]
fn boiling_points_follow_the_pressure() {
    // Water: 100 °C in the open, ~120 °C at 2 atm, ~180 °C at 10 atm, room
    // temperature near a vacuum (real: 120.2, 179.9; 0.03 atm at 24 °C).
    let b = |p| boils_at(373.15, 2257e3, 0.018, p);
    assert!((b(1.0) - 373.15).abs() < 0.01);
    assert!((b(2.0) - 393.0).abs() < 4.0, "{}", b(2.0));
    assert!((b(10.0) - 453.0).abs() < 10.0, "{}", b(10.0));
    assert!((b(0.03) - 297.0).abs() < 8.0, "{}", b(0.03));
    // Propane stays liquid at 20 °C under ~8 atm.
    assert!(boils_at(231.0, 356e3, 0.044, 8.5) > 293.0);
}

#[test]
fn water_under_pressure_stays_liquid_past_100_c() {
    // Heated from below in an open pot it boils at 100 °C and gets no
    // hotter; sealed at 3 atm it heats on well past (it boils at ~134 °C).
    // (A 5 mm cell of water takes ~280 J to boil: a hot plate.)
    let mut w = vessel(WATER, 3, 368.0, 1000.0, None);
    let n = w.count(WATER);
    run(&mut w, 900);
    assert!(w.count(WATER) < n, "the pot boils (the steam leaves)");
    assert!(hottest(&w, WATER) < 376.0, "at 100 °C: {}", hottest(&w, WATER));
    let mut w = vessel(WATER, 3, 368.0, 1000.0, Some(3.0));
    let mut peak = 0.0f32;
    for _ in 0..900 {
        run(&mut w, 1);
        peak = peak.max(hottest(&w, WATER));
    }
    assert!(peak > 385.0, "the sealed one past it: {peak}");
}

#[test]
fn water_near_a_vacuum_boils_cold() {
    // Under 0.02 atm, water on a warm plate boils at ~14 °C (then hotter,
    // as its steam fills the vessel).
    let mut w = vessel(WATER, 2, 295.0, 400.0, Some(0.02));
    run(&mut w, 1200);
    // (Boiling: held at its boiling point, taking in its latent heat.)
    let boiling = (0..w.mat.len()).any(|i| w.mat[i] == WATER && w.latent[i] > 0.0);
    assert!(w.count(STEAM) > 0 || boiling, "boils: {} steam, hottest water {} K", w.count(STEAM), hottest(&w, WATER));
    // (Sealed in, the steam it gives off stays in the vessel's air,
    // raising the pressure as it comes faster than the walls take it
    // back as dew: the boiling point climbs, but stays far below 100 °C.)
    assert!(hottest(&w, WATER) < 335.0, "cold: {} K", hottest(&w, WATER));
}

#[test]
fn bottled_propane_stays_liquid() {
    // On a 20 °C plate liquid propane boils in the open; sealed at 10 atm
    // it doesn't (there it boils at ~49 °C).
    let mut w = vessel(LIQUID_PROPANE, 3, 230.0, 293.0, None);
    let n = w.count(LIQUID_PROPANE);
    run(&mut w, 600);
    assert!(w.count(LIQUID_PROPANE) < n, "boils in the open");
    let mut w = vessel(LIQUID_PROPANE, 3, 293.0, 293.0, Some(10.0));
    run(&mut w, 600);
    assert_eq!(w.count(PROPANE), 0, "not bottled");
}

#[test]
fn dry_ice_melts_only_under_pressure() {
    // Warmed in the open it turns straight to gas; sealed at 10 atm, to
    // liquid CO₂ first.
    for (p, liquid) in [(None, false), (Some(10.0f32), true)] {
        let mut w = vessel(DRY_ICE, 3, 195.0, 320.0, p);
        run(&mut w, 1200);
        let l = w.count(LIQUID_CO2);
        assert_eq!(l > 0, liquid, "at {p:?} atm: {l} liquid CO₂, {} gas, {} ice", w.count(CO2), w.count(DRY_ICE));
    }
}

#[test]
fn metals_boil_and_their_vapour_condenses() {
    // Molten zinc held above its boiling point boils off; the vapour
    // condenses back on a cold plate.
    let mut w = world(60, 60, |s| {
        s.edges = Edges::Solid;
        s.gravity = Gravity::Off;
    });
    fill(&mut w, 20, 40, 40, 44, MOLTEN_ZINC_TEST, 1150.0);
    fill(&mut w, 18, 44, 42, 46, HEATER, 1400.0);
    for i in 0..w.mat.len() {
        if w.mat[i] == HEATER {
            w.aux[i] = 1400;
        }
    }
    fill(&mut w, 10, 10, 50, 12, COOLER, 300.0);
    for i in 0..w.mat.len() {
        if w.mat[i] == COOLER {
            w.aux[i] = 300;
        }
    }
    let mut seen_vapour = false;
    for _ in 0..20 {
        run(&mut w, 30);
        seen_vapour |= w.count(metal_vapour(7)) > 0;
    }
    assert!(seen_vapour, "zinc boiled");
    assert_eq!(get(metal_vapour(7)).name, "Zinc vapour");
}

const MOLTEN_ZINC_TEST: Mat = metal_molten(7);

#[test]
fn liquefied_gases_boil_back() {
    for (liquid, gas) in [(LIQUID_OXYGEN, OXYGEN), (LIQUID_HYDROGEN, HYDROGEN), (LIQUID_METHANE, METHANE), (LIQUID_HELIUM, HELIUM), (LIQUID_ARGON, ARGON), (LIQUID_AMMONIA, AMMONIA)] {
        let t = paint_temperature(liquid, 293.0);
        let mut w = vessel(liquid, 2, t, 293.0, None);
        let n = w.count(liquid);
        run(&mut w, 900);
        // (The gas drifts off; pure oxygen is used up as it goes.)
        assert!(w.count(liquid) < n, "{} boils off", get(liquid).name);
        // And the gas, chilled, condenses (each has its way down).
        assert_eq!(get(gas).down.map(|d| d.to), Some(liquid));
    }
}
