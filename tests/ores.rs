//! Ores: crushing frees the mineral by the grade; the grains then give
//! up their metal by the chemistry already there (roasting in air,
//! charcoal, acid, lye, water). And crushing and pressing back.

use forge_sim::mat::*;
use forge_sim::minerals::{self, MINERALS};
use forge_sim::salts::{self, an, Cat, Pair};
use forge_sim::solution;
use forge_sim::world::{Atmosphere, Edges, Settings, World};

fn world() -> World {
    let mut s = Settings::default();
    s.edges = Edges::Solid;
    s.atmosphere = Atmosphere::Air;
    World::new(60, 60, s, 7)
}

fn k(s: &str) -> usize {
    METALS.iter().position(|m| m.symbol == s).unwrap()
}

fn mineral(name: &str) -> usize {
    MINERALS.iter().position(|m| m.name == name).unwrap()
}

fn fill(w: &mut World, x0: usize, y0: usize, x1: usize, y1: usize, m: Mat, aux: u16, t: f32) {
    for y in y0..y1 {
        for x in x0..x1 {
            let i = w.idx(x, y);
            w.set_aux(i, m, t, aux);
            w.fuel[i] = 1.0;
        }
    }
}

/// Ore of mineral `name` at grade g, crushed: the cells it gave.
fn crushed(name: &str, g: f32) -> World {
    let mut w = world();
    let aux = minerals::ore_aux(mineral(name), g, 0);
    fill(&mut w, 10, 10, 30, 30, ORE, aux, 293.0);
    for y in 10..30 {
        for x in 10..30 {
            let i = w.idx(x, y);
            assert!(minerals::crush(&mut w, i));
        }
    }
    w
}

/// Solids held at t for `secs`, the air about them free to move.
fn bake(w: &mut World, t: f32, secs: usize) {
    for _ in 0..60 * secs {
        for i in 0..w.mat.len() {
            if !matches!(get(w.mat[i]).kind, Kind::Gas | Kind::Empty | Kind::Liquid) {
                w.t[i] = t;
            }
        }
        w.step(1.0 / 60.0);
    }
}

fn crystal_cells(w: &World, p: Pair) -> Vec<usize> {
    (0..w.mat.len()).filter(|&i| salts::crystal_pair(w.mat[i], w.aux[i]) == Some(p)).collect()
}

#[test]
fn crushing_ore_frees_its_mineral_by_the_grade() {
    let w = crushed("Galena", 0.25);
    let galena = crystal_cells(&w, Pair::metal(k("Pb"), an::SULFIDE)).len();
    let gravel = w.count(powdered(STONE).unwrap());
    assert_eq!(galena + gravel, 400, "every cell one or the other");
    assert!((70..=130).contains(&galena), "a quarter galena: {galena}");
    assert_eq!(w.name(crystal_cells(&w, Pair::metal(k("Pb"), an::SULFIDE))[0]), "Lead sulfide (galena)");
    // Native gold: gold dust; bauxite: aluminium hydroxide.
    assert!(crushed("Native gold", 0.5).count(powdered(metal_solid(k("Au"))).unwrap()) > 150);
    let w = crushed("Bauxite", 0.5);
    assert!((0..w.mat.len()).any(|i| w.mat[i] == HYDROXIDE && w.name(i) == "Aluminium hydroxide"));
}

#[test]
fn ore_is_named_and_speckled_by_what_is_in_it() {
    let mut w = world();
    let aux = minerals::ore_aux(mineral("Cinnabar"), 0.5, 7);
    fill(&mut w, 10, 10, 11, 11, ORE, aux, 293.0);
    let i = w.idx(10, 10);
    assert_eq!(w.name(i), "Mercury ore: cinnabar (HgS), 50 %");
    assert!(w.weight(i) > 4000.0, "heavier than rock: {}", w.weight(i));
}

#[test]
fn galena_roasts_in_air_to_lead_oxide_and_sulfur_dioxide() {
    let mut w = world();
    let p = Pair::metal(k("Pb"), an::SULFIDE);
    let (m, a) = salts::crystal_mat(p);
    fill(&mut w, 15, 41, 45, 42, BRICK, 0, 950.0);
    fill(&mut w, 20, 40, 40, 41, m, a, 950.0);
    // (Nearly roasted through already: it finishes in the test's time.)
    for x in 20..40 {
        let i = w.idx(x, 40);
        w.fuel[i] = 0.01;
    }
    bake(&mut w, 950.0, 10);
    let left = crystal_cells(&w, p).len();
    let oxide = (0..w.mat.len()).filter(|&i| w.mat[i] == OXIDE && solution::metal_of(w.aux[i]) == k("Pb")).count();
    assert!(left < 5, "roasted: {left} left");
    assert!(oxide >= 12, "lead oxide: {oxide}");
    assert!(w.count(SO2) > 0, "sulfur dioxide off it");
}

#[test]
fn galena_needs_air_to_roast() {
    let mut s = Settings::default();
    s.edges = Edges::Solid;
    s.atmosphere = Atmosphere::Vacuum;
    let mut w = World::new(60, 60, s, 7);
    let p = Pair::metal(k("Pb"), an::SULFIDE);
    let (m, a) = salts::crystal_mat(p);
    fill(&mut w, 20, 40, 40, 41, m, a, 950.0);
    for x in 20..40 {
        let i = w.idx(x, 40);
        w.fuel[i] = 0.01;
    }
    bake(&mut w, 950.0, 5);
    assert_eq!(crystal_cells(&w, p).len(), 20, "no oxygen, no roasting");
}

#[test]
fn lead_oxide_on_hot_charcoal_gives_lead() {
    let mut w = world();
    let (m, a) = salts::crystal_mat(Pair::metal(k("Pb"), an::OXIDE));
    fill(&mut w, 15, 41, 45, 44, CHARCOAL, 0, 1150.0);
    fill(&mut w, 15, 38, 45, 41, m, a, 1150.0);
    bake(&mut w, 1150.0, 15);
    let lead = w.count(metal_molten(k("Pb"))) + w.count(metal_solid(k("Pb")));
    assert!(lead > 5, "lead: {lead}");
}

#[test]
fn cinnabar_roasts_to_mercury() {
    let mut w = world();
    let p = Pair::metal(k("Hg"), an::SULFIDE);
    let (m, a) = salts::crystal_mat(p);
    fill(&mut w, 15, 41, 45, 42, BRICK, 0, 680.0);
    fill(&mut w, 20, 40, 40, 41, m, a, 680.0);
    for x in 20..40 {
        let i = w.idx(x, 40);
        w.fuel[i] = 0.01;
    }
    bake(&mut w, 680.0, 10);
    // (A cell of cinnabar holds about half a cell of mercury's worth.)
    let hg = w.count(metal_molten(k("Hg"))) + w.count(metal_vapour(k("Hg")));
    assert!((4..=16).contains(&hg), "mercury: {hg}");
    assert!(crystal_cells(&w, p).len() < 3, "roasted");
}

#[test]
fn gold_dust_dissolves_in_aqua_regia() {
    let mut w = world();
    fill(&mut w, 9, 20, 10, 51, GLASS, 0, 293.0);
    fill(&mut w, 50, 20, 51, 51, GLASS, 0, 293.0);
    fill(&mut w, 9, 50, 51, 51, GLASS, 0, 293.0);
    let (am, aa) = solution::mat_of(Pair::new(Cat::H, an::AQUA));
    for y in 35..50 {
        for x in 10..50 {
            let i = w.idx(x, y);
            w.set_aux(i, am, 293.0, aa);
            w.fuel[i] = 13.0;
        }
    }
    fill(&mut w, 25, 47, 35, 50, powdered(metal_solid(k("Au"))).unwrap(), 0, 293.0);
    let before: f32 = (0..w.mat.len()).filter(|&i| w.mat[i] == powdered(metal_solid(k("Au"))).unwrap()).map(|i| w.fuel[i]).sum();
    for _ in 0..60 * 20 {
        w.step(1.0 / 60.0);
    }
    let after: f32 = (0..w.mat.len()).filter(|&i| w.mat[i] == powdered(metal_solid(k("Au"))).unwrap()).map(|i| w.fuel[i]).sum();
    let gold_salt = (0..w.mat.len()).any(|i| solution::pair_of(w.mat[i], w.aux[i]).is_some_and(|p| p.c == Cat::M(k("Au"), false)));
    assert!(after < before - 0.05, "gold eaten: {before:.2} -> {after:.2}");
    assert!(gold_salt, "gold chloride in solution");
}

#[test]
fn halite_ore_crushed_dissolves_into_brine() {
    let mut w = crushed("Halite", 1.0);
    assert_eq!(w.count(NACL), 400);
    fill(&mut w, 30, 10, 40, 30, WATER, 0, 293.0);
    for _ in 0..60 * 10 {
        w.step(1.0 / 60.0);
    }
    assert!(w.count(SALT_WATER) > 20, "brine: {}", w.count(SALT_WATER));
}

#[test]
fn crushing_and_pressing_go_back_and_forth() {
    let mut w = world();
    fill(&mut w, 10, 10, 12, 11, metal_solid(1), 0, 293.0);
    fill(&mut w, 12, 10, 14, 11, metal_solid(k("W")), 0, 293.0);
    fill(&mut w, 14, 10, 16, 11, metal_solid(k("Bi")), 0, 293.0);
    for x in 10..16 {
        let i = w.idx(x, 10);
        assert!(minerals::crush(&mut w, i));
    }
    let (cu, wf, bi) = (w.idx(10, 10), w.idx(12, 10), w.idx(14, 10));
    assert_eq!(w.mat[cu], powdered(metal_solid(1)).unwrap());
    assert_eq!(w.mat[wf], CRUSHED);
    assert_eq!(w.name(wf), "Tungsten powder");
    assert_eq!(get(w.mat[wf]).kind, Kind::Powder);
    for i in [cu, wf] {
        assert!(minerals::press(&mut w, i));
    }
    assert_eq!(w.mat[cu], metal_solid(1));
    assert_eq!(w.mat[wf], metal_solid(k("W")));
    // A crushed metal melts as the metal does.
    assert_eq!(w.transitions(bi).0.map(|t| t.to), Some(metal_molten(k("Bi"))));
}
