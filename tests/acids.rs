use forge_sim::mat::*;
use forge_sim::salts::{self, Pair};
use forge_sim::solution::{self, SULFATE};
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
            solution::paint(w, i, m, 0, s, 293.0);
        }
    }
}

/// Copper sulfate solution holding `cells` cells of its crystals a cell.
fn cuso4(w: &mut World, i: usize, cells: f32) {
    let p = Pair::metal(1, SULFATE);
    w.set_aux(i, METAL_SALT_SOL, 293.0, salts::encode(p));
    w.fuel[i] = cells * salts::crystal_eq(p);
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
    // (Warm, the warmest at the zinc; nothing boils off.)
    let sol: Vec<usize> = (0..w.mat.len()).filter(|&i| matches!(w.mat[i], METAL_SALT_SOL | HCL)).collect();
    let mean = sol.iter().map(|&i| w.t[i]).sum::<f32>() / sol.len() as f32;
    assert!(mean > 296.0 && mean < 340.0, "warm: {mean:.0} K");
    assert_eq!(w.count(STEAM), 0, "not boiling");
    assert!(tmax(&w, METAL_SALT_SOL) < 410.0, "not much hotter at the zinc");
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
            cuso4(&mut w, i, 0.1);
        }
    }
    pour(&mut w, 10, 30, 50, 35, LYE, 0.5);
    run(&mut w, 60 * 15);
    // By the mole: the copper in 600 cells of the sulfate (~1100 eq) is
    // ~16 cells of the hydroxide.
    let n = w.count(HYDROXIDE);
    assert!((8..=24).contains(&n), "copper hydroxide: {n}");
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
            cuso4(&mut w, i, 0.12);
        }
    }
    fill(&mut w, 28, 30, 31, 50, metal_solid(0), 293.0);
    let cu_eq = |w: &World| -> f32 { (0..w.mat.len()).filter(|&i| solution::pair_of(w.mat[i], w.aux[i]).is_some_and(|p| p.c == salts::Cat::M(1, false))).map(|i| w.fuel[i]).sum() };
    let fe: f32 = 60.0;
    let before = cu_eq(&w);
    run(&mut w, 60 * 60);
    // Copper comes out as iron goes in, charge for charge: a thin coat
    // (a cell of iron is ~130 cells of this solution's copper).
    let iron_eq: f32 = (0..w.mat.len()).filter(|&i| solution::pair_of(w.mat[i], w.aux[i]).is_some_and(|p| matches!(p.c, salts::Cat::M(0, _)))).map(|i| w.fuel[i]).sum();
    let gone = before - cu_eq(&w);
    let fe_left: f32 = (0..w.mat.len()).filter(|&i| w.mat[i] == metal_solid(0)).map(|i| w.fuel[i]).sum();
    assert!(gone > 300.0, "copper out of solution: {gone:.0} eq");
    assert!((iron_eq - gone).abs() < gone * 0.15, "iron's salt {iron_eq:.0} eq for {gone:.0} of copper");
    let fe_eq = (fe - fe_left) * 7874.0 / 0.05585 * 2.0 / 1000.0;
    assert!((fe_eq - gone).abs() < gone * 0.15, "iron eaten {fe_eq:.0} eq");
    let cu = w.count(metal_solid(1));
    assert!(cu >= 1, "copper on the nail: {cu}");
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

/// Liquid in the bottom rows of a bed of `powder` (40 × 12) with 30 %
/// `liq` poured over it, after 6 s.
fn soaked(powder: Mat, liq: Mat) -> usize {
    let mut w = world(60, 60);
    tank(&mut w, 10, 10, 50, 50);
    fill(&mut w, 10, 38, 50, 50, powder, 293.0);
    pour(&mut w, 10, 26, 50, 36, liq, 0.3);
    run(&mut w, 60 * 6);
    (0..w.mat.len()).filter(|&i| i / 60 >= 42 && i / 60 < 50 && get(w.mat[i]).kind == Kind::Liquid).count()
}

#[test]
fn acid_soaks_into_a_powder_it_eats_but_not_into_sand() {
    let zn = METALS.iter().position(|m| m.symbol == "Zn").unwrap();
    let wet = soaked(powdered(metal_solid(zn)).unwrap(), SULFURIC);
    assert!((10..=160).contains(&wet), "acid in the zinc bed's bottom rows: {wet} of 320 (no more than its gaps hold)");
    assert_eq!(soaked(SAND, SULFURIC), 0, "sand isn't soaked");
}

#[test]
fn acid_takes_the_zinc_out_of_brass_and_leaves_the_copper() {
    let mut w = world(60, 60);
    tank(&mut w, 10, 20, 50, 50);
    let brass = forge_sim::alloy::PRESETS.iter().position(|p| p.0 == "Brass").unwrap();
    let id = w.alloys.id(forge_sim::alloy::preset(brass));
    for y in 44..50 {
        for x in 10..50 {
            let i = w.idx(x, y);
            w.set_aux(i, ALLOY, 293.0, id);
        }
    }
    pour(&mut w, 10, 25, 50, 44, HCL, 0.8);
    let (cu, zn) = (1, METALS.iter().position(|m| m.symbol == "Zn").unwrap());
    // Moles (a m³ of cell, summed) of metal k: in the metal, in solution.
    let count = |w: &World, k: usize| {
        let (mut metal, mut sol) = (0.0f64, 0.0f64);
        for i in 0..w.mat.len() {
            let m = w.mat[i];
            if is_alloy(m) {
                let a = w.alloys.get(w.aux[i]);
                metal += (w.fuel[i] * a.rho * a.comp[k] as f32 / forge_sim::alloy::UNITS as f32 / METAL_BOIL[k].2) as f64;
            } else if get(m).metal == Some(k) && get(m).kind != Kind::Gas {
                metal += (w.fuel[i] * METALS[k].rho / METAL_BOIL[k].2) as f64;
            }
            if let Some((p, n)) = solution::ions_at(w, i)
                && let salts::Cat::M(q, _) = p.c
                && q == k
            {
                sol += (n * 1000.0 / salts::charge(p.c) as f32) as f64;
            }
        }
        (metal, sol)
    };
    let (z0, c0) = (count(&w, zn), count(&w, cu));
    run(&mut w, 1200);
    let (z1, c1) = (count(&w, zn), count(&w, cu));
    assert!(z1.1 > 0.03 * z0.0, "zinc dissolved: {:.0} of {:.0}", z1.1, z0.0);
    assert!(c1.1 == 0.0, "copper left alone by hydrochloric acid: {:.0}", c1.1);
    // Nothing made or lost (the make-up kept in half-percent steps,
    // rounded at random).
    let (zt0, zt1) = (z0.0 + z0.1, z1.0 + z1.1);
    assert!((zt1 - zt0).abs() < 0.005 * zt0, "zinc kept: {zt0:.0} -> {zt1:.0}");
    assert!((c1.0 - c0.0).abs() < 0.005 * c0.0, "copper kept: {:.0} -> {:.0}", c0.0, c1.0);
}
