//! The elements added with two-byte materials: silicon, the platinum
//! metals aqua regia won't take, barium, caesium, arsenic.
use forge_sim::mat::*;
use forge_sim::salts::{self, an, Cat, Pair};
use forge_sim::solution;
use forge_sim::world::{Atmosphere, Edges, Settings, World};

fn world(w: usize, h: usize) -> World {
    let mut s = Settings::default();
    s.edges = Edges::Solid;
    s.atmosphere = Atmosphere::Air;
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

fn heaters(w: &mut World, t: u16) {
    for i in 0..w.mat.len() {
        if w.mat[i] == HEATER {
            w.aux[i] = t;
        }
    }
}

fn sol(w: &mut World, x0: usize, y0: usize, x1: usize, y1: usize, p: Pair, n: f32) {
    for y in y0..y1 {
        for x in x0..x1 {
            let i = w.idx(x, y);
            let (m, a) = solution::mat_of(p);
            w.set_aux(i, m, 293.0, a);
            solution::write(w, i, p, n);
        }
    }
}

fn k(s: &str) -> usize {
    salts::metal_index(s)
}

fn amount(w: &World, m: Mat) -> f32 {
    (0..w.mat.len()).filter(|&i| w.mat[i] == m).map(|i| w.fuel[i]).sum()
}

#[test]
fn new_metals_have_their_own_ids_past_the_old_table() {
    assert_eq!(get(metal_solid(k("Si"))).name, "Silicon");
    assert_eq!(get(metal_vapour(k("Nd"))).name, "Neodymium vapour");
    assert!(metal_solid(k("Si")) > 254);
    assert_eq!(get(ACETONE).name, "Acetone");
    assert_eq!(get(CRUSHED).name, "Crushed");
}

#[test]
fn aqua_regia_takes_gold_and_platinum_but_not_osmium_rhodium_iridium() {
    for (s, eaten) in [("Au", true), ("Pt", true), ("Os", false), ("Rh", false), ("Ir", false), ("Ru", false)] {
        let mut w = world(40, 40);
        fill(&mut w, 0, 36, 40, 40, GLASS, 293.0);
        fill(&mut w, 10, 33, 30, 36, metal_solid(k(s)), 293.0);
        sol(&mut w, 5, 20, 35, 33, Pair::new(Cat::H, an::AQUA), 10.0);
        let a0 = amount(&w, metal_solid(k(s)));
        run(&mut w, 600);
        let a1 = amount(&w, metal_solid(k(s)));
        assert_eq!(a1 < a0 - 0.2, eaten, "{s}: {a0} -> {a1}");
    }
}

#[test]
fn silica_on_carbon_arc_hot_gives_silicon() {
    let mut w = world(40, 40);
    fill(&mut w, 0, 36, 40, 40, HEATER, 2300.0);
    fill(&mut w, 0, 20, 3, 36, HEATER, 2300.0);
    fill(&mut w, 37, 20, 40, 36, HEATER, 2300.0);
    heaters(&mut w, 2300);
    fill(&mut w, 3, 30, 37, 36, MOLTEN_GLASS, 2300.0);
    fill(&mut w, 3, 26, 37, 30, COKE, 2300.0);
    run(&mut w, 600);
    let si = (0..w.mat.len()).filter(|&i| metal_or_powder(w.mat[i]) == Some(k("Si"))).count();
    assert!(si > 3, "silicon: {si}");
}

#[test]
fn barium_chloride_finds_sulfate() {
    let mut w = world(40, 40);
    fill(&mut w, 0, 36, 40, 40, GLASS, 293.0);
    sol(&mut w, 5, 30, 35, 36, Pair::metal(k("Ba"), an::CHLORIDE), 1.0);
    sol(&mut w, 5, 24, 35, 30, Pair::metal(k("Na"), an::SULFATE), 1.0);
    run(&mut w, 600);
    let baso4 = (0..w.mat.len()).filter(|&i| w.mat[i] == METAL_SALT && salts::decode(w.aux[i]) == Pair::metal(k("Ba"), an::SULFATE)).count();
    assert!(baso4 >= 2, "barium sulfate: {baso4}");
}

#[test]
fn caesium_in_water_makes_its_hydroxide_and_hydrogen() {
    let mut w = world(40, 40);
    fill(&mut w, 0, 36, 40, 40, GLASS, 293.0);
    fill(&mut w, 5, 25, 35, 36, WATER, 293.0);
    fill(&mut w, 18, 24, 22, 25, metal_solid(k("Cs")), 293.0);
    run(&mut w, 300);
    let csoh = (0..w.mat.len()).filter(|&i| solution::ions_at(&w, i).is_some_and(|(p, _)| p == Pair::metal(k("Cs"), an::HYDROXIDE))).count();
    assert!(csoh > 2, "caesium hydroxide: {csoh}");
    // (No runaway: hydrogen a mole for two of caesium, burning.)
    let hottest = w.t.iter().cloned().fold(0.0, f32::max);
    assert!(hottest < 4000.0, "hottest {hottest} K");
}

#[test]
fn arsenic_sublimes() {
    let mut w = world(40, 40);
    fill(&mut w, 0, 36, 40, 40, HEATER, 1000.0);
    heaters(&mut w, 1000);
    fill(&mut w, 15, 34, 25, 36, metal_solid(k("As")), 880.0);
    run(&mut w, 600);
    let molten = (0..w.mat.len()).filter(|&i| w.mat[i] == metal_molten(k("As"))).count();
    let vapour = (0..w.mat.len()).filter(|&i| w.mat[i] == metal_vapour(k("As"))).count();
    assert_eq!(molten, 0);
    assert!(vapour > 0, "arsenic vapour: {vapour}");
}

#[test]
fn titanium_oxide_is_the_dioxide() {
    assert_eq!(salts::formula_text(Pair::metal(k("Ti"), an::OXIDE)), "TiO₂");
    assert_eq!(salts::formula_text(Pair::metal(k("La"), an::SULFATE)), "La₂(SO₄)₃");
}
