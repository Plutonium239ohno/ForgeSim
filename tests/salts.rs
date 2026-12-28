use forge_sim::mat::*;
use forge_sim::salts::{self, an, Cat, Pair};
use forge_sim::solution::{self, DRY};
use forge_sim::world::{Atmosphere, Edges, Settings, World};

fn world() -> World {
    let mut s = Settings::default();
    s.edges = Edges::Solid;
    s.atmosphere = Atmosphere::Air;
    World::new(60, 60, s, 7)
}

fn run(w: &mut World, steps: usize) {
    for _ in 0..steps {
        w.step(1.0 / 60.0);
    }
}

fn k(s: &str) -> usize {
    METALS.iter().position(|m| m.symbol == s).unwrap()
}

fn m(s: &str, a: u16) -> Pair {
    Pair::metal(k(s), a)
}

fn fill(w: &mut World, x0: usize, y0: usize, x1: usize, y1: usize, m: Mat, aux: u16, t: f32) {
    for y in y0..y1 {
        for x in x0..x1 {
            let i = w.idx(x, y);
            w.set_aux(i, m, t, aux);
        }
    }
}

/// A solution of pair p at `s` of saturated (at room temperature).
fn pour(w: &mut World, x0: usize, y0: usize, x1: usize, y1: usize, p: Pair, s: f32) {
    let (mm, aux) = solution::mat_of(p);
    let n = s * salts::saturated(p, 293.0);
    for y in y0..y1 {
        for x in x0..x1 {
            let i = w.idx(x, y);
            w.set_aux(i, mm, 293.0, aux);
            w.fuel[i] = n;
        }
    }
}

fn tank(w: &mut World) {
    fill(w, 9, 20, 10, 51, GLASS, 0, 293.0);
    fill(w, 50, 20, 51, 51, GLASS, 0, 293.0);
    fill(w, 9, 50, 51, 51, GLASS, 0, 293.0);
}

/// Cells of crystals (of any material) of pair p.
fn crystals(w: &World, p: Pair) -> usize {
    (0..w.mat.len()).filter(|&i| salts::crystal_pair(w.mat[i], w.aux[i]).is_some_and(|q| q == p)).count()
}

/// Names of the solutions about.
fn sols(w: &World) -> Vec<String> {
    let mut v: Vec<String> = (0..w.mat.len()).filter_map(|i| solution::pair_of(w.mat[i], w.aux[i])).map(salts::name).collect();
    v.sort();
    v.dedup();
    v
}

/// Equivalents of pair p dissolved, all told (a litre a cell).
fn eq_of(w: &World, p: Pair) -> f32 {
    (0..w.mat.len()).filter(|&i| solution::pair_of(w.mat[i], w.aux[i]) == Some(p)).map(|i| w.fuel[i]).sum()
}

/// Moles of gas g about (a m³ a cell).
fn gas(w: &World, g: Mat) -> f32 {
    let cells: f32 = (0..w.mat.len()).filter(|&i| w.mat[i] == g).map(|i| w.gd[i].max(0.0)).sum();
    (cells + forge_sim::gases::made(w, g)) * salts::MOL_PER_GD
}

#[test]
fn solubilities_follow_the_handbook() {
    let (t20, t100) = (293.0, 373.0);
    // Saltpetre: a little cold, nearly eight times as much boiling.
    let p = m("K", an::NITRATE);
    assert!(salts::saturated(p, t100) > 4.0 * salts::saturated(p, t20));
    // Lithium sulfate, gypsum, slaked lime: less hot.
    assert!(salts::saturated(m("Li", an::SULFATE), t100) < salts::saturated(m("Li", an::SULFATE), t20));
    assert!(salts::saturated(m("Ca", an::HYDROXIDE), t100) < salts::saturated(m("Ca", an::HYDROXIDE), t20));
    assert!(salts::saturated(m("Ca", an::SULFATE), t20) < 0.05);
    // Silver chloride and lead sulfate: next to nothing.
    assert!(salts::saturated(m("Ag", an::CHLORIDE), t20) < 1e-4);
    assert!(salts::saturated(m("Pb", an::SULFATE), t20) < 1e-3);
    // Zinc chloride: far more than a cell's worth of crystal could hold
    // before (~2 kg a litre): no cap now.
    let zn = m("Zn", an::CHLORIDE);
    let kg = salts::kg_per_l(zn, salts::saturated(zn, t20));
    assert!((1.5..2.5).contains(&kg), "zinc chloride: {kg:.2} kg a litre");
    // Salt: ~26 % brine, ~5.4 mol a litre.
    let nacl = salts::saturated(m("Na", an::CHLORIDE), t20);
    assert!((5.0..5.8).contains(&nacl), "brine: {nacl:.2} eq/L");
    // Iron(II) and iron(III) are different salts.
    assert_ne!(salts::name(m("Fe", an::CHLORIDE)), salts::name(Pair::new(Cat::M(0, true), an::CHLORIDE)));
    assert!(salts::saturated(Pair::new(Cat::M(0, true), an::CHLORIDE), t100) > salts::saturated(m("Fe", an::CHLORIDE), t100));
    // No such thing as gold nitrate, or a crystal of aluminium carbonate.
    assert!(salts::kind(m("Au", an::NITRATE)).is_none());
    assert!(salts::info(m("Al", an::CARBONATE)).is_none());
    // Formulas: Al₂(SO₄)₃, AgNO₃, CuCl₂, Fe₂(SO₄)₃.
    assert_eq!(salts::formula(m("Al", an::SULFATE)), (2.0, 3.0, 6.0));
    assert_eq!(salts::formula(m("Ag", an::NITRATE)), (1.0, 1.0, 1.0));
    assert_eq!(salts::formula(m("Cu", an::CHLORIDE)), (1.0, 2.0, 2.0));
    assert_eq!(salts::formula(Pair::new(Cat::M(0, true), an::SULFATE)), (2.0, 3.0, 6.0));
    // Encoding round trips.
    for p in [m("Cu", an::SULFATE), Pair::new(Cat::M(0, true), an::NITRATE), Pair::new(Cat::Nh4, an::CHLORIDE), Pair::new(Cat::H, an::CARBONATE)] {
        assert_eq!(salts::decode(salts::encode(p)), p);
    }
}

#[test]
fn silver_nitrate_and_salt_water_drop_silver_chloride() {
    let mut w = world();
    tank(&mut w);
    pour(&mut w, 10, 40, 50, 50, m("Ag", an::NITRATE), 0.1);
    pour(&mut w, 10, 32, 50, 40, m("Na", an::CHLORIDE), 1.0);
    run(&mut w, 60 * 5);
    let agcl = crystals(&w, m("Ag", an::CHLORIDE));
    assert!(agcl > 5, "silver chloride: {agcl}");
    assert!(sols(&w).contains(&"Sodium nitrate".to_string()), "{:?}", sols(&w));
}

#[test]
fn lead_nitrate_and_sulfuric_acid_drop_lead_sulfate_leaving_nitric_acid() {
    let mut w = world();
    tank(&mut w);
    pour(&mut w, 10, 40, 50, 50, m("Pb", an::NITRATE), 0.5);
    pour(&mut w, 10, 32, 50, 40, Pair::new(Cat::H, an::SULFATE), 0.1);
    run(&mut w, 60 * 5);
    let n = crystals(&w, m("Pb", an::SULFATE));
    assert!(n > 5, "lead sulfate: {n}");
    assert!(w.count(NITRIC) > 0, "nitric acid: {}", w.count(NITRIC));
}

#[test]
fn soluble_salts_just_sit_together() {
    // Copper sulfate and salt water: nothing insoluble to make.
    let mut w = world();
    tank(&mut w);
    pour(&mut w, 10, 40, 50, 50, m("Cu", an::SULFATE), 0.5);
    pour(&mut w, 10, 32, 50, 40, m("Na", an::CHLORIDE), 0.5);
    run(&mut w, 60 * 4);
    assert_eq!(w.count(METAL_SALT), 0);
    assert_eq!(sols(&w), vec!["Copper sulfate".to_string(), "Salt".to_string()]);
}

#[test]
fn neutralising_conserves_the_salt_by_the_mole() {
    let mut w = world();
    tank(&mut w);
    // 10 % hydrochloric acid on 10 % lye, the same charge of each.
    let hcl = Pair::new(Cat::H, an::CHLORIDE);
    let lye = m("Na", an::HYDROXIDE);
    pour(&mut w, 10, 40, 50, 50, hcl, 2.7 / 12.0);
    let n = 2.7;
    let (mm, aux) = solution::mat_of(lye);
    for y in 30..40 {
        for x in 10..50 {
            let i = w.idx(x, y);
            w.set_aux(i, mm, 293.0, aux);
            w.fuel[i] = n;
        }
    }
    let want = 400.0 * n;
    run(&mut w, 60 * 20);
    let salt = eq_of(&w, m("Na", an::CHLORIDE)) + crystals(&w, m("Na", an::CHLORIDE)) as f32 * salts::crystal_eq(m("Na", an::CHLORIDE));
    let rest = eq_of(&w, hcl) + eq_of(&w, lye);
    assert!((salt - want).abs() < want * 0.1, "salt: {salt:.0} eq of {want:.0} ({rest:.0} unreacted)");
}

/// A tray of crystals held at t for some seconds.
fn bake(mm: Mat, aux: u16, t: f32, secs: usize) -> World {
    let mut w = world();
    fill(&mut w, 15, 41, 45, 42, BRICK, 0, t);
    fill(&mut w, 20, 37, 40, 41, mm, aux, t);
    for _ in 0..60 * secs {
        for i in 0..w.mat.len() {
            if w.mat[i] != EMPTY && mat_is_solid(w.mat[i]) {
                w.t[i] = t;
            }
        }
        w.step(1.0 / 60.0);
    }
    w
}

fn bake_salt(p: Pair, t: f32, secs: usize) -> World {
    let (mm, aux) = salts::crystal_mat(p);
    bake(mm, aux, t, secs)
}

fn mat_is_solid(m: Mat) -> bool {
    !matches!(get(m).kind, Kind::Gas | Kind::Empty)
}

#[test]
fn copper_nitrate_heated_leaves_copper_oxide_and_brown_fumes() {
    let p = m("Cu", an::NITRATE);
    let w = bake_salt(p, 520.0, 8);
    assert!(crystals(&w, p) < 10, "broken down: {} left of 80", crystals(&w, p));
    assert!(w.count(COPPER_OXIDE) > 0, "copper oxide: {}", w.count(COPPER_OXIDE));
    assert!(gas(&w, NO2) > 1000.0, "nitrogen dioxide: {:.0} mol", gas(&w, NO2));
}

#[test]
fn silver_nitrate_heated_leaves_silver_and_gold_chloride_gold() {
    let ag = metal_solid(k("Ag"));
    let w = bake_salt(m("Ag", an::NITRATE), 760.0, 8);
    assert!(w.count(ag) > 0, "silver: {}", w.count(ag));
    let au = metal_solid(k("Au"));
    let w = bake_salt(m("Au", an::CHLORIDE), 560.0, 8);
    assert!(w.count(au) > 0, "gold: {}", w.count(au));
    assert!(w.count(CHLORINE) > 0, "chlorine: {}", w.count(CHLORINE));
}

#[test]
fn saltpetre_heated_gives_off_oxygen_leaving_the_nitrite() {
    let w = bake_salt(m("K", an::NITRATE), 760.0, 8);
    let nitrite = crystals(&w, m("K", an::NITRITE));
    assert!(nitrite > 30, "potassium nitrite: {nitrite}");
    assert!(gas(&w, OXYGEN) > 100.0, "oxygen: {:.0} mol", gas(&w, OXYGEN));
    assert_eq!(w.count(NO2), 0, "no brown fumes");
}

#[test]
fn copper_hydroxide_warmed_goes_black() {
    let w = bake_salt(m("Cu", an::HYDROXIDE), 380.0, 6);
    // (28–45 of the 80 by then, by seed.)
    assert!(w.count(COPPER_OXIDE) > 20, "copper oxide: {}", w.count(COPPER_OXIDE));
}

#[test]
fn copper_sulfate_dries_white_and_cobalt_chloride_blue_before_breaking() {
    let w = bake_salt(m("Cu", an::SULFATE), 450.0, 5);
    let dry = (0..w.mat.len()).filter(|&i| w.mat[i] == METAL_SALT && w.aux[i] & DRY != 0).count();
    assert!(dry > 60, "dry copper sulfate: {dry} of 80");
    assert_eq!(w.count(COPPER_OXIDE), 0, "not hot enough to break down");
    let i = (0..w.mat.len()).find(|&i| w.mat[i] == METAL_SALT && w.aux[i] & DRY != 0).unwrap();
    assert!(w.name(i).contains("dry"), "{}", w.name(i));
    let w = bake_salt(m("Co", an::CHLORIDE), 420.0, 5);
    let i = (0..w.mat.len()).find(|&i| w.mat[i] == METAL_SALT && w.aux[i] & DRY != 0).expect("dried cobalt chloride");
    let c = solution::crystal_color(w.aux[i]);
    assert!(c[2] > c[0] + 80, "blue: {c:?}");
}

#[test]
fn potassium_nitrate_makes_gunpowder_with_sulfur_and_charcoal() {
    let mut w = world();
    let kno3 = salts::encode(m("K", an::NITRATE));
    for y in 30..40 {
        for x in 20..40 {
            let i = w.idx(x, y);
            match (x + y) % 3 {
                0 => w.set(i, SULFUR, 293.0),
                1 => w.set(i, CHARCOAL, 293.0),
                _ => w.set_aux(i, METAL_SALT, 293.0, kno3),
            }
        }
    }
    fill(&mut w, 15, 40, 45, 41, GLASS, 0, 293.0);
    let i = w.idx(30, 30);
    w.set(i, FIRE, 1500.0);
    let i = w.idx(30, 31);
    w.t[i] = 900.0;
    run(&mut w, 60 * 2);
    assert!(w.count(SULFUR) < 30, "went off: {} sulfur left of 67", w.count(SULFUR));
}

#[test]
fn iron_in_hydrochloric_acid_gives_iron_two_which_air_turns_to_iron_three() {
    let mut w = world();
    tank(&mut w);
    pour(&mut w, 10, 35, 50, 50, Pair::new(Cat::H, an::CHLORIDE), 0.25);
    let fe = metal_solid(0);
    fill(&mut w, 25, 47, 35, 50, fe, 0, 293.0);
    run(&mut w, 60 * 10);
    let fe2 = eq_of(&w, m("Fe", an::CHLORIDE));
    let fe3 = Pair::new(Cat::M(0, true), an::CHLORIDE);
    assert!(fe2 > 10.0, "iron(II) chloride: {fe2:.1} eq");
    assert!(eq_of(&w, fe3) < fe2 * 0.2, "little iron(III) yet: {:.1}", eq_of(&w, fe3));
    // A shallow dish of iron(II) chloride open to the air: browning at
    // the top as the air brings oxygen.
    let mut w = world();
    tank(&mut w);
    pour(&mut w, 10, 46, 50, 50, m("Fe", an::CHLORIDE), 0.05);
    run(&mut w, 60 * 40);
    assert!(eq_of(&w, fe3) > 0.5, "iron(III) chloride: {:.2} eq", eq_of(&w, fe3));
}

#[test]
fn iron_three_chloride_etches_copper() {
    let mut w = world();
    tank(&mut w);
    let fe3 = Pair::new(Cat::M(0, true), an::CHLORIDE);
    pour(&mut w, 10, 35, 50, 50, fe3, 0.3);
    fill(&mut w, 25, 47, 35, 50, metal_solid(1), 0, 293.0);
    let before: f32 = (0..w.mat.len()).filter(|&i| w.mat[i] == metal_solid(1)).map(|i| w.fuel[i]).sum();
    run(&mut w, 60 * 10);
    let after: f32 = (0..w.mat.len()).filter(|&i| w.mat[i] == metal_solid(1)).map(|i| w.fuel[i]).sum();
    assert!(after < before - 0.05, "copper eaten: {after:.2} of {before:.0}");
    assert!(eq_of(&w, m("Cu", an::CHLORIDE)) > 1.0, "copper chloride: {:.1}", eq_of(&w, m("Cu", an::CHLORIDE)));
    assert!(eq_of(&w, m("Fe", an::CHLORIDE)) > 1.0, "iron(II) chloride: {:.1}", eq_of(&w, m("Fe", an::CHLORIDE)));
}

#[test]
fn carbon_dioxide_turns_lime_water_milky() {
    let mut w = world();
    tank(&mut w);
    pour(&mut w, 10, 40, 50, 50, m("Ca", an::HYDROXIDE), 1.0);
    for x in 10..50 {
        for y in 30..40 {
            let i = w.idx(x, y);
            w.set(i, CO2, 293.0);
        }
    }
    run(&mut w, 60 * 10);
    // (Chalk: out as crystals, or in the cells about to give them up.)
    let chalk = crystals(&w, m("Ca", an::CARBONATE));
    let cloudy = (0..w.mat.len()).filter(|&i| solution::pair_of(w.mat[i], w.aux[i]) == Some(m("Ca", an::CARBONATE))).count();
    assert!(chalk > 0 || cloudy > 100, "chalk: {chalk}, cloudy cells {cloudy}");
}

#[test]
fn acid_on_soda_fizzes_carbon_dioxide() {
    let mut w = world();
    tank(&mut w);
    pour(&mut w, 10, 40, 50, 50, m("Na", an::CARBONATE), 1.0);
    pour(&mut w, 10, 34, 50, 40, Pair::new(Cat::H, an::CHLORIDE), 0.2);
    run(&mut w, 60 * 8);
    assert!(gas(&w, CO2) > 500.0, "carbon dioxide: {:.0} mol", gas(&w, CO2));
    assert!(eq_of(&w, m("Na", an::CHLORIDE)) > 50.0, "salt water: {:.0}", eq_of(&w, m("Na", an::CHLORIDE)));
}

#[test]
fn lye_on_ammonium_chloride_gives_off_ammonia_hot() {
    let mut w = world();
    tank(&mut w);
    pour(&mut w, 10, 40, 50, 50, Pair::new(Cat::Nh4, an::CHLORIDE), 1.0);
    pour(&mut w, 10, 32, 50, 40, m("Na", an::HYDROXIDE), 0.5);
    run(&mut w, 60 * 5);
    let water = eq_of(&w, Pair::new(Cat::Nh4, an::HYDROXIDE));
    assert!(water > 100.0, "ammonia water: {water:.0}");
    // Heated, it comes off.
    for i in 0..w.mat.len() {
        if solution::is_solution(w.mat[i]) {
            w.t[i] = 368.0;
        }
    }
    run(&mut w, 60 * 3);
    assert!(gas(&w, AMMONIA) > 100.0, "ammonia: {:.0} mol", gas(&w, AMMONIA));
}

#[test]
fn aluminium_hydroxide_dissolves_in_more_lye() {
    let mut w = world();
    tank(&mut w);
    fill(&mut w, 20, 46, 40, 50, HYDROXIDE, salts::encode(m("Al", an::HYDROXIDE)), 293.0);
    pour(&mut w, 10, 30, 50, 46, m("Na", an::HYDROXIDE), 0.5);
    run(&mut w, 60 * 10);
    assert!(eq_of(&w, m("Na", an::ALUMINATE)) > 20.0, "sodium aluminate: {:.0}", eq_of(&w, m("Na", an::ALUMINATE)));
}

#[test]
fn potassium_in_water_makes_potash_lye_not_soda_lye() {
    let mut w = world();
    tank(&mut w);
    fill(&mut w, 10, 40, 50, 50, WATER, 0, 293.0);
    let i = w.idx(30, 39);
    w.set(i, metal_solid(k("K")), 293.0);
    run(&mut w, 60 * 3);
    assert!(eq_of(&w, m("K", an::HYDROXIDE)) > 0.5, "potassium hydroxide: {:.2}", eq_of(&w, m("K", an::HYDROXIDE)));
    assert_eq!(w.count(LYE), 0, "no sodium from potassium");
}
