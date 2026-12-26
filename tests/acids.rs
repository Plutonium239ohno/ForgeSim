use forge_sim::mat::*;
use forge_sim::solution;
use forge_sim::world::{Edges, Settings, World};

fn world(w: usize, h: usize) -> World {
    let mut s = Settings::default();
    s.edges = Edges::Solid;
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

/// Liquid m at full strength (or `s` of it).
fn pour(w: &mut World, x0: usize, y0: usize, x1: usize, y1: usize, m: Mat, s: f32) {
    for y in y0..y1 {
        for x in x0..x1 {
            let i = w.idx(x, y);
            w.set_aux(i, m, 293.0, solution::painted(m, s));
        }
    }
}

fn tank(w: &mut World, x0: usize, y0: usize, x1: usize, y1: usize) {
    fill(w, x0 - 1, y0, x0, y1 + 1, GLASS, 293.0);
    fill(w, x1, y0, x1 + 1, y1 + 1, GLASS, 293.0);
    fill(w, x0 - 1, y1, x1 + 1, y1 + 1, GLASS, 293.0);
}

fn tmax(w: &World, m: Mat) -> f32 {
    (0..w.mat.len()).filter(|&i| w.mat[i] == m).map(|i| w.t[i]).fold(0.0, f32::max)
}

#[test]
fn acid_eats_zinc_with_hydrogen_but_not_copper() {
    let mut w = world(60, 60);
    tank(&mut w, 10, 20, 50, 50);
    // (10 %: 37 % on zinc gets hot enough to boil.)
    pour(&mut w, 10, 30, 50, 50, HCL, 0.27);
    let zn = METALS.iter().position(|m| m.symbol == "Zn").unwrap();
    fill(&mut w, 15, 45, 20, 50, metal_solid(zn), 293.0);
    fill(&mut w, 40, 45, 45, 50, metal_solid(1), 293.0);
    run(&mut w, 60 * 20);
    let (zinc, copper) = (w.count(metal_solid(zn)), w.count(metal_solid(1)));
    let salt = (0..w.mat.len()).filter(|&i| w.mat[i] == METAL_SALT_SOL).count();
    let h2 = w.count(HYDROGEN);
    let _ = zinc;
    let left: f32 = (0..w.mat.len()).filter(|&i| w.mat[i] == metal_solid(zn)).map(|i| w.fuel[i]).sum();
    assert!(left < 24.5, "zinc eaten: {left:.2} of 25 cells left");
    assert_eq!(copper, 25, "copper untouched");
    assert!(salt > 20, "zinc chloride in solution: {salt}");
    assert!(h2 > 3, "hydrogen fizzed: {h2}");
    assert!(tmax(&w, METAL_SALT_SOL) < 373.0, "warm, not boiling");
}

#[test]
fn acid_and_lye_neutralise_hot_into_salt_water() {
    let mut w = world(60, 60);
    tank(&mut w, 10, 20, 50, 50);
    pour(&mut w, 10, 40, 50, 50, HCL, 0.5);
    pour(&mut w, 10, 30, 50, 40, LYE, 0.3);
    run(&mut w, 60 * 15);
    let brine = w.count(SALT_WATER);
    assert!(brine > 300, "salt water: {brine}");
    assert!(tmax(&w, SALT_WATER) > 310.0, "warmed: {:.0} K", tmax(&w, SALT_WATER));
}

#[test]
fn lye_drops_blue_copper_hydroxide() {
    let mut w = world(60, 60);
    tank(&mut w, 10, 20, 50, 50);
    for y in 35..50 {
        for x in 10..50 {
            let i = w.idx(x, y);
            let aux = solution::with_amount(METAL_SALT_SOL, solution::metal_code(1), 0.1);
            w.set_aux(i, METAL_SALT_SOL, 293.0, aux);
        }
    }
    pour(&mut w, 10, 30, 50, 35, LYE, 0.5);
    run(&mut w, 60 * 15);
    let n = w.count(HYDROXIDE);
    assert!(n > 20, "copper hydroxide: {n}");
    let i = (0..w.mat.len()).find(|&i| w.mat[i] == HYDROXIDE).unwrap();
    assert_eq!(w.name(i), "Copper hydroxide");
}

#[test]
fn iron_in_copper_sulfate_comes_out_coppered() {
    let mut w = world(60, 60);
    tank(&mut w, 10, 20, 50, 50);
    for y in 30..50 {
        for x in 10..50 {
            let i = w.idx(x, y);
            let aux = solution::with_amount(METAL_SALT_SOL, solution::metal_code(1), 0.12);
            w.set_aux(i, METAL_SALT_SOL, 293.0, aux);
        }
    }
    fill(&mut w, 28, 30, 31, 50, metal_solid(0), 293.0);
    run(&mut w, 60 * 20);
    let cu = w.count(metal_solid(1));
    assert!(cu > 6, "copper on the nail: {cu}");
    let iron_salt = (0..w.mat.len()).filter(|&i| w.mat[i] == METAL_SALT_SOL && solution::metal_of(w.aux[i]) == 0).count();
    assert!(iron_salt > 0, "iron's salt in solution now");
}

#[test]
fn acid_fizzes_carbon_dioxide_off_limestone() {
    let mut w = world(60, 60);
    tank(&mut w, 10, 20, 50, 50);
    pour(&mut w, 10, 35, 50, 50, HCL, 1.0);
    fill(&mut w, 25, 44, 35, 50, LIMESTONE, 293.0);
    run(&mut w, 60 * 15);
    assert!(w.count(LIMESTONE) < 60, "limestone eaten: {}", w.count(LIMESTONE));
    assert!(w.count(CO2) > 3, "carbon dioxide: {}", w.count(CO2));
}

#[test]
fn limestone_burns_to_quicklime_and_quicklime_slakes_hot() {
    let mut w = world(40, 40);
    fill(&mut w, 10, 20, 20, 25, LIMESTONE, 1350.0);
    fill(&mut w, 10, 25, 20, 26, HEATER, 1350.0);
    for x in 10..20 {
        let i = w.idx(x, 25);
        w.set_aux(i, HEATER, 1350.0, 1350);
    }
    run(&mut w, 60 * 10);
    let q = w.count(QUICKLIME);
    assert!(q > 25, "burnt to quicklime: {q} of 50");
    assert!(w.count(CO2) > 0, "giving off carbon dioxide");

    let mut w = world(60, 60);
    tank(&mut w, 10, 20, 50, 50);
    fill(&mut w, 10, 40, 50, 50, WATER, 293.0);
    fill(&mut w, 25, 34, 35, 40, QUICKLIME, 293.0);
    run(&mut w, 60 * 10);
    let lime = w.count(HYDROXIDE);
    assert!(lime > 20, "slaked: {lime}");
    let i = (0..w.mat.len()).find(|&i| w.mat[i] == HYDROXIDE).unwrap();
    assert_eq!(w.name(i), "Slaked lime");
    assert!(tmax(&w, WATER).max(w.count(STEAM) as f32 * 1000.0) > 330.0, "hot");
}

#[test]
fn strong_sulfuric_acid_chars_sugar() {
    let mut w = world(60, 60);
    tank(&mut w, 10, 20, 50, 50);
    pour(&mut w, 10, 40, 50, 50, SULFURIC, 1.0);
    fill(&mut w, 25, 36, 35, 40, SUGAR, 293.0);
    run(&mut w, 60 * 10);
    assert!(w.count(COKE) > 10, "charred: {}", w.count(COKE));
}
