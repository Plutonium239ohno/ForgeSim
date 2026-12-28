use forge_sim::mat::*;
use forge_sim::solution;
use forge_sim::world::{Atmosphere, Edges, Pen, Settings, World};

fn world(w: usize, h: usize, atmo: Atmosphere) -> World {
    let mut s = Settings::default();
    s.edges = Edges::Solid;
    s.atmosphere = atmo;
    World::new(w, h, s, 7)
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

fn pour(w: &mut World, x0: usize, y0: usize, x1: usize, y1: usize, m: Mat, (aux, fuel): (u16, f32)) {
    for y in y0..y1 {
        for x in x0..x1 {
            let i = w.idx(x, y);
            w.set_aux(i, m, 293.0, aux);
            w.fuel[i] = fuel;
        }
    }
}

fn tank(w: &mut World, x0: usize, y0: usize, x1: usize, y1: usize) {
    fill(w, x0 - 1, y0, x0, y1 + 1, GLASS, 293.0);
    fill(w, x1, y0, x1 + 1, y1 + 1, GLASS, 293.0);
    fill(w, x0 - 1, y1, x1 + 1, y1 + 1, GLASS, 293.0);
}

fn metal(s: &str) -> usize {
    METALS.iter().position(|m| m.symbol == s).unwrap()
}

/// A box of heaters at t (walls), inside 20..40 × 20..40, sealed.
fn oven(w: &mut World, t: f32) {
    fill(w, 19, 19, 41, 41, HEATER, t);
    fill(w, 20, 20, 40, 40, EMPTY, t);
    for i in 0..w.mat.len() {
        if w.mat[i] == HEATER {
            w.aux[i] = t as u16;
        }
    }
}

/// Nitrogen and hydrogen, 1 to 3, over iron powder, at 700 K, pumped to
/// `atm`: ammonia made.
fn haber(atm: f32) -> usize {
    let mut w = world(60, 60, Atmosphere::Argon);
    oven(&mut w, 700.0);
    let fe = powdered(metal_solid(0)).unwrap();
    fill(&mut w, 20, 36, 40, 40, fe, 700.0);
    for y in 20..36 {
        for x in 20..40 {
            let i = w.idx(x, y);
            w.set(i, if (x + 2 * y) % 4 == 0 { NITROGEN } else { HYDROGEN }, 700.0);
        }
    }
    run(&mut w, 10);
    for _ in 0..60 {
        if atm > 1.0 {
            w.pressure_pen(30.0, 28.0, Pen::round(12.0), atm, 1.0 / 60.0);
        }
        w.step(1.0 / 60.0);
    }
    run(&mut w, 60 * 5);
    w.count(AMMONIA)
}

#[test]
fn haber_ammonia_only_under_pressure() {
    let low = haber(1.0);
    assert_eq!(low, 0, "at an atmosphere: none");
    let high = haber(250.0);
    // (Over the iron's surface only.)
    assert!(high > 3, "at ~250 atm: ammonia {high}");
}

#[test]
fn ostwald_ammonia_over_hot_platinum_gives_nitrogen_dioxide() {
    let mut w = world(60, 60, Atmosphere::Air);
    let pt = metal_solid(metal("Pt"));
    // A hot platinum gauze (every other cell, hung from a heater) with
    // ammonia let in under it, rising through.
    fill(&mut w, 20, 28, 40, 29, HEATER, 1150.0);
    for i in 0..w.mat.len() {
        if w.mat[i] == HEATER {
            w.aux[i] = 1150;
        }
    }
    for x in (20..40).step_by(2) {
        let i = w.idx(x, 29);
        w.set(i, pt, 1150.0);
        let i = w.idx(x + 1, 40);
        w.set(i, AMMONIA, 1000.0);
    }
    // (Gases are shares of the air: the ammonia, how much there is.)
    use forge_sim::gases::{total, s, Gas};
    run(&mut w, 1);
    let before = total(&w, Gas::S(s::NH3));
    run(&mut w, 60 * 3);
    assert!(w.count(NO2) >= 1, "nitrogen dioxide: {}", w.count(NO2));
    let left = total(&w, Gas::S(s::NH3));
    assert!(left < 0.8 * before, "ammonia burnt: {left:.2} of {before:.2} left");
}

#[test]
fn nitrogen_dioxide_dissolves_into_nitric_acid() {
    let mut w = world(60, 60, Atmosphere::Air);
    tank(&mut w, 10, 20, 50, 50);
    fill(&mut w, 10, 40, 50, 50, WATER, 293.0);
    fill(&mut w, 10, 25, 50, 40, NO2, 293.0);
    run(&mut w, 60 * 8);
    assert!(w.count(NITRIC) > 20, "nitric acid: {}", w.count(NITRIC));
}

#[test]
fn nitric_acid_takes_copper_but_not_gold_unless_with_hydrochloric() {
    let cu = metal_solid(1);
    let au = metal_solid(metal("Au"));
    let mut w = world(60, 60, Atmosphere::Air);
    tank(&mut w, 10, 20, 50, 50);
    pour(&mut w, 10, 30, 50, 50, NITRIC, solution::painted(NITRIC, 0, 0.5));
    fill(&mut w, 15, 45, 20, 50, cu, 293.0);
    fill(&mut w, 40, 45, 45, 50, au, 293.0);
    run(&mut w, 60 * 10);
    let left: f32 = (0..w.mat.len()).filter(|&i| w.mat[i] == cu).map(|i| w.fuel[i]).sum();
    assert!(left < 24.5, "copper eaten: {left:.2} of 25");
    assert!(w.count(NO2) > 2, "brown fumes: {}", w.count(NO2));
    assert_eq!(w.count(au), 25);
    let gold: f32 = (0..w.mat.len()).filter(|&i| w.mat[i] == au).map(|i| w.fuel[i]).sum();
    assert!(gold > 24.99, "gold untouched by nitric alone: {gold}");

    // Aqua regia: nitric and hydrochloric acid, mixed.
    let mut w = world(60, 60, Atmosphere::Air);
    tank(&mut w, 10, 20, 50, 50);
    for y in 30..50 {
        for x in 10..50 {
            let i = w.idx(x, y);
            if (x + y) % 2 == 0 {
                solution::paint(&mut w, i, NITRIC, 0, 0.6, 293.0);
            } else {
                solution::paint(&mut w, i, HCL, 0, 0.9, 293.0);
            }
        }
    }
    fill(&mut w, 25, 45, 35, 50, au, 293.0);
    run(&mut w, 60 * 10);
    let gold: f32 = (0..w.mat.len()).filter(|&i| w.mat[i] == au).map(|i| w.fuel[i]).sum();
    assert!(gold < 49.9, "aqua regia takes gold: {gold:.2} of 50 left");
}

#[test]
fn strong_nitric_acid_leaves_iron_alone_dilute_eats_it() {
    let fe = metal_solid(0);
    for (s, eaten) in [(1.0, false), (0.3, true)] {
        let mut w = world(60, 60, Atmosphere::Air);
        tank(&mut w, 10, 20, 50, 50);
        pour(&mut w, 10, 30, 50, 50, NITRIC, solution::painted(NITRIC, 0, s));
        fill(&mut w, 25, 45, 30, 50, fe, 293.0);
        run(&mut w, 60 * 8);
        let left: f32 = (0..w.mat.len()).filter(|&i| w.mat[i] == fe).map(|i| w.fuel[i]).sum();
        assert_eq!(left < 24.9, eaten, "at {:.0} %: {left:.2} of 25 left", s * 68.0);
    }
}

#[test]
fn nitric_acid_and_glycerol_make_nitroglycerin() {
    let mut w = world(60, 60, Atmosphere::Air);
    tank(&mut w, 10, 20, 50, 50);
    pour(&mut w, 10, 40, 50, 50, NITRIC, solution::painted(NITRIC, 0, 1.0));
    fill(&mut w, 10, 37, 50, 40, GLYCEROL, 280.0);
    // (Kept cold, in an ice bath under it.)
    for _ in 0..60 * 4 {
        for i in 0..w.mat.len() {
            if w.mat[i] == NITRIC || w.mat[i] == GLYCEROL || w.mat[i] == NITRO {
                w.t[i] = w.t[i].min(285.0);
            }
        }
        w.step(1.0 / 60.0);
    }
    assert!(w.count(NITRO) > 10, "nitroglycerin: {}", w.count(NITRO));
}

#[test]
fn sulfur_burns_to_sulfur_dioxide_which_makes_weak_acid() {
    let mut w = world(60, 60, Atmosphere::Air);
    fill(&mut w, 20, 35, 30, 40, SULFUR, 600.0);
    fill(&mut w, 15, 40, 35, 41, GLASS, 293.0);
    let i = w.idx(25, 34);
    w.set(i, FIRE, 1500.0);
    let mut most = 0;
    for _ in 0..60 * 8 {
        w.step(1.0 / 60.0);
        most = most.max(w.count(SO2));
    }
    let left: f32 = (0..w.mat.len()).filter(|&i| w.mat[i] == SULFUR).map(|i| w.fuel[i]).sum();
    assert!(left < 48.0, "burning: {left:.1} of 50 left");
    assert!(most >= 2, "sulfur dioxide: {most}");

    let mut w = world(60, 60, Atmosphere::Air);
    tank(&mut w, 10, 20, 50, 50);
    fill(&mut w, 10, 40, 50, 50, WATER, 293.0);
    fill(&mut w, 10, 25, 50, 40, SO2, 293.0);
    run(&mut w, 60 * 8);
    // Sulfur dioxide alone makes sulfurous acid (weak: up to ~3 eq/L),
    // not sulfuric.
    let sulfurous = |i: usize| solution::pair_of(w.mat[i], w.aux[i]).is_some_and(|p| forge_sim::salts::name(p) == "Sulfurous acid");
    let n = (0..w.mat.len()).filter(|&i| sulfurous(i)).count();
    assert!(n > 10, "acid rain: {n}");
    let most = (0..w.mat.len()).filter(|&i| sulfurous(i)).map(|i| w.fuel[i]).fold(0.0f32, f32::max);
    assert!(most <= 3.1, "weak: {most:.2} eq/L");
}

#[test]
fn sulfur_charcoal_and_saltpetre_lit_go_off_as_gunpowder() {
    let mut w = world(60, 60, Atmosphere::Air);
    for y in 30..40 {
        for x in 20..40 {
            let i = w.idx(x, y);
            let m = [SULFUR, CHARCOAL, SALT][(x + y) % 3];
            w.set(i, m, 293.0);
        }
    }
    fill(&mut w, 15, 40, 45, 41, GLASS, 293.0);
    run(&mut w, 20);
    assert_eq!(w.count(GUNPOWDER), 0);
    let i = w.idx(30, 30);
    w.set(i, FIRE, 1500.0);
    let i = w.idx(30, 31);
    w.t[i] = 900.0;
    run(&mut w, 60 * 2);
    assert!(w.count(SULFUR) < 30, "went off: {} sulfur left of 67", w.count(SULFUR));
}

#[test]
fn blast_furnace_carbon_monoxide_reduces_iron_ore() {
    let mut w = world(60, 60, Atmosphere::Argon);
    oven(&mut w, 1300.0);
    // Ore at the bottom, coke above, carbon dioxide over all: it becomes
    // carbon monoxide on the coke and takes the ore's oxygen.
    fill(&mut w, 20, 36, 40, 40, WUSTITE, 1300.0);
    fill(&mut w, 20, 32, 40, 36, COKE, 1300.0);
    fill(&mut w, 20, 20, 40, 32, CO2, 1300.0);
    run(&mut w, 60 * 6);
    assert!(w.count(CO) > 0 || w.count(IRON) + w.count(MOLTEN_IRON) > 0, "carbon monoxide made");
    let iron = w.count(IRON) + w.count(MOLTEN_IRON);
    let ore: f32 = (0..w.mat.len()).filter(|&i| w.mat[i] == WUSTITE).map(|i| w.fuel[i]).sum();
    assert!(iron > 0 || ore < 79.0, "ore reduced: {iron} iron, {ore:.1} of 80 ore left");
}

#[test]
fn steam_over_hot_coke_gives_water_gas() {
    let mut w = world(60, 60, Atmosphere::Argon);
    oven(&mut w, 1300.0);
    fill(&mut w, 20, 32, 40, 40, COKE, 1300.0);
    fill(&mut w, 20, 20, 40, 32, STEAM, 1300.0);
    run(&mut w, 60 * 3);
    assert!(w.count(HYDROGEN) > 5, "hydrogen: {}", w.count(HYDROGEN));
    assert!(w.count(CO) > 5, "carbon monoxide: {}", w.count(CO));
}

#[test]
fn slaked_lime_sets_back_to_limestone_in_carbon_dioxide() {
    let mut w = world(60, 60, Atmosphere::Argon);
    let ca = solution::metal_code(metal("Ca"));
    fill(&mut w, 15, 40, 45, 41, GLASS, 293.0);
    for y in 37..40 {
        for x in 20..40 {
            let i = w.idx(x, y);
            w.set_aux(i, HYDROXIDE, 293.0, ca);
        }
    }
    // A sealed box of carbon dioxide over it.
    fill(&mut w, 14, 20, 15, 41, GLASS, 293.0);
    fill(&mut w, 45, 20, 46, 41, GLASS, 293.0);
    fill(&mut w, 14, 19, 46, 20, GLASS, 293.0);
    fill(&mut w, 15, 20, 45, 37, CO2, 293.0);
    let co2 = w.count(CO2);
    run(&mut w, 60 * 15);
    // (By the mole: a box of carbon dioxide at an atmosphere sets well
    // under a cell of lime: lime mortar takes weeks in air.)
    let lime: f32 = (0..w.mat.len()).filter(|&i| w.mat[i] == HYDROXIDE).map(|i| w.fuel[i]).sum();
    assert!(lime < 59.9, "lime taking it up: {lime:.2} of 60 left");
    assert!(w.count(CO2) < co2 - 50, "carbon dioxide absorbed: {} of {co2} left", w.count(CO2));
}

#[test]
fn molten_alumina_electrolysed_gives_aluminium() {
    let mut w = world(60, 70, Atmosphere::Argon);
    fill(&mut w, 9, 20, 10, 61, HEATER, 2500.0);
    fill(&mut w, 50, 20, 51, 61, HEATER, 2500.0);
    fill(&mut w, 9, 60, 51, 61, HEATER, 2500.0);
    for i in 0..w.mat.len() {
        if w.mat[i] == HEATER {
            w.aux[i] = 2500;
        }
    }
    let melt = ALUMINA as u16;
    for y in 40..60 {
        for x in 10..50 {
            let i = w.idx(x, y);
            w.set_aux(i, MELT, 2500.0, melt);
        }
    }
    let w_ = metal_solid(metal("W"));
    // Tungsten rods carry the charge into it (the electrodes melt lower).
    fill(&mut w, 15, 30, 17, 58, w_, 2500.0);
    fill(&mut w, 43, 30, 45, 58, w_, 2500.0);
    fill(&mut w, 15, 28, 17, 30, ANODE, 2500.0);
    fill(&mut w, 43, 28, 45, 30, CATHODE, 2500.0);
    run(&mut w, 60 * 8);
    let al = metal("Al");
    let n = w.count(metal_molten(al)) + w.count(metal_vapour(al)) + w.count(metal_solid(al));
    assert!(n > 3, "aluminium: {n}");
}

#[test]
fn hot_iron_buried_in_sand_still_scales_from_the_air_in_its_gaps() {
    let mut w = world(60, 60, Atmosphere::Air);
    fill(&mut w, 10, 30, 50, 50, SAND, 1100.0);
    fill(&mut w, 25, 38, 35, 42, IRON, 1100.0);
    fill(&mut w, 9, 50, 51, 51, GLASS, 293.0);
    for _ in 0..60 * 30 {
        for i in 0..w.mat.len() {
            if w.mat[i] == IRON || w.mat[i] == SAND {
                w.t[i] = 1100.0;
            }
        }
        w.step(1.0 / 60.0);
    }
    assert!(w.count(WUSTITE) > 0, "scale under the sand: {}", w.count(WUSTITE));
}

#[test]
fn iron_powder_rusts_in_water() {
    let mut w = world(60, 60, Atmosphere::Air);
    tank(&mut w, 10, 20, 50, 50);
    let fe = powdered(IRON).unwrap();
    fill(&mut w, 10, 44, 50, 50, fe, 293.0);
    fill(&mut w, 10, 38, 50, 44, WATER, 293.0);
    run(&mut w, 60 * 20);
    assert!(w.count(HEMATITE) > 0, "rust: {}", w.count(HEMATITE));
}

/// The metal salt solutions in the world, by name.
fn salts(w: &World) -> Vec<String> {
    let mut v: Vec<String> = (0..w.mat.len()).filter(|&i| w.mat[i] == METAL_SALT_SOL).map(|i| forge_sim::salts::name(forge_sim::salts::decode(w.aux[i]))).collect();
    v.sort();
    v.dedup();
    v
}

#[test]
fn copper_in_nitric_acid_gives_copper_nitrate_not_sulfate() {
    let mut w = world(60, 60, Atmosphere::Air);
    tank(&mut w, 10, 20, 50, 50);
    pour(&mut w, 10, 30, 50, 50, NITRIC, solution::painted(NITRIC, 0, 0.5));
    fill(&mut w, 15, 45, 25, 50, metal_solid(1), 293.0);
    run(&mut w, 60 * 8);
    assert_eq!(salts(&w), vec!["Copper nitrate".to_string()]);
}

#[test]
fn each_acid_gives_its_own_salt() {
    for (acid, s, want) in [(HCL, 0.9, "Copper chloride"), (SULFURIC, 0.3, "Copper sulfate"), (NITRIC, 0.5, "Copper nitrate")] {
        let mut w = world(60, 60, Atmosphere::Air);
        tank(&mut w, 10, 20, 50, 50);
        pour(&mut w, 10, 30, 50, 50, acid, solution::painted(acid, 0, s));
        fill(&mut w, 15, 45, 25, 50, COPPER_OXIDE, 293.0);
        run(&mut w, 60 * 6);
        assert_eq!(salts(&w), vec![want.to_string()], "copper oxide in {}", get(acid).name);
    }
}

#[test]
fn sulfuric_acid_and_lye_give_sodium_sulfate_not_salt_water() {
    let mut w = world(60, 60, Atmosphere::Air);
    tank(&mut w, 10, 20, 50, 50);
    pour(&mut w, 10, 40, 50, 50, SULFURIC, solution::painted(SULFURIC, 0, 0.2));
    pour(&mut w, 10, 30, 50, 40, LYE, solution::painted(LYE, 0, 0.4));
    run(&mut w, 60 * 4);
    assert_eq!(w.count(SALT_WATER), 0, "no common salt from sulfuric acid");
    assert_eq!(salts(&w), vec!["Sodium sulfate".to_string()]);
}

#[test]
fn lye_on_copper_sulfate_leaves_sodium_sulfate() {
    let mut w = world(60, 60, Atmosphere::Air);
    tank(&mut w, 10, 20, 50, 50);
    pour(&mut w, 10, 40, 50, 50, METAL_SALT_SOL, solution::painted(METAL_SALT_SOL, 0, 1.0));
    pour(&mut w, 10, 34, 50, 40, LYE, solution::painted(LYE, 0, 0.3));
    run(&mut w, 60 * 4);
    assert!(w.count(HYDROXIDE) > 0, "copper hydroxide: {}", w.count(HYDROXIDE));
    assert_eq!(w.count(SALT_WATER), 0, "no common salt from a sulfate");
    assert!(salts(&w).contains(&"Sodium sulfate".to_string()), "{:?}", salts(&w));
}
