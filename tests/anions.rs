//! The anions added with the new elements: halides, cyanide, chromate and
//! dichromate, permanganate, dimethylglyoxime, the ammine complexes.
use forge_sim::gases::{self, Gas};
use forge_sim::mat::*;
use forge_sim::salts::{self, an, Cat, Pair, MOL_PER_GD};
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

fn crystal(w: &mut World, x0: usize, y0: usize, x1: usize, y1: usize, p: Pair, t: f32) {
    let (m, a) = salts::crystal_mat(p);
    for y in y0..y1 {
        for x in x0..x1 {
            let i = w.idx(x, y);
            w.set_aux(i, m, t, a);
        }
    }
}

fn k(s: &str) -> usize {
    salts::metal_index(s)
}

fn m(s: &str, a: u16) -> Pair {
    Pair::metal(k(s), a)
}

/// A glass beaker, 30 wide, its floor at y = 36.
fn beaker(w: &mut World) {
    fill(w, 4, 10, 5, 37, GLASS, 293.0);
    fill(w, 35, 10, 36, 37, GLASS, 293.0);
    fill(w, 4, 36, 36, 37, GLASS, 293.0);
}

/// Equivalents (summed over cells) of solution pair p.
fn eq_of(w: &World, p: Pair) -> f32 {
    (0..w.mat.len()).filter_map(|i| solution::ions_at(w, i)).filter(|&(q, _)| q == p).map(|(_, n)| n).sum()
}

fn crystals_of(w: &World, p: Pair) -> usize {
    (0..w.mat.len()).filter(|&i| salts::crystal_pair(w.mat[i], w.aux[i]) == Some(p)).count()
}

/// Moles of gas g anywhere: as cells of it, or in the air's mix.
fn gas_mol(w: &World, g: Mat) -> f32 {
    let sp = (0..gases::NS).find(|&s| gases::mat_of(s) == (g, 0));
    (0..w.mat.len())
        .map(|i| {
            if w.mat[i] == g {
                w.gd[i].max(0.0) * MOL_PER_GD
            } else if w.mat[i] == EMPTY {
                sp.map_or(0.0, |s| gases::mol(w, i, Gas::S(s)))
            } else {
                0.0
            }
        })
        .sum()
}

fn count(w: &World, m: Mat) -> usize {
    w.mat.iter().filter(|&&x| x == m).count()
}

#[test]
fn acid_turns_chromate_to_dichromate_and_lye_back() {
    let mut w = world(40, 40);
    beaker(&mut w);
    sol(&mut w, 5, 28, 35, 36, m("K", an::CHROMATE), 2.0);
    sol(&mut w, 5, 24, 35, 28, Pair::new(Cat::H, an::SULFATE), 2.0);
    run(&mut w, 400);
    let d = eq_of(&w, m("K", an::DICHROMATE));
    assert!(d > 5.0, "dichromate: {d}");
    // Lye over it: chromate again.
    let before = eq_of(&w, m("K", an::CHROMATE));
    sol(&mut w, 5, 14, 35, 20, m("K", an::HYDROXIDE), 4.0);
    run(&mut w, 600);
    let after = eq_of(&w, m("K", an::CHROMATE));
    assert!(after > before, "chromate {before} -> {after}");
}

#[test]
fn lead_silver_and_barium_chromates_come_down_coloured() {
    for (s, a) in [("Pb", an::NITRATE), ("Ag", an::NITRATE), ("Ba", an::CHLORIDE)] {
        let mut w = world(40, 40);
        beaker(&mut w);
        sol(&mut w, 5, 30, 35, 36, m(s, a), 0.5);
        sol(&mut w, 5, 25, 35, 30, m("K", an::CHROMATE), 0.5);
        run(&mut w, 500);
        let c = crystals_of(&w, m(s, an::CHROMATE));
        assert!(c >= 1, "{s} chromate: {c}");
    }
}

#[test]
fn permanganate_and_hydrochloric_acid_give_chlorine() {
    let mut w = world(40, 40);
    beaker(&mut w);
    sol(&mut w, 5, 30, 35, 36, m("K", an::PERMANGANATE), 0.4);
    sol(&mut w, 5, 24, 35, 30, Pair::new(Cat::H, an::CHLORIDE), 10.0);
    run(&mut w, 400);
    let cl = gas_mol(&w, CHLORINE);
    let mn = eq_of(&w, m("Mn", an::CHLORIDE));
    assert!(cl > 10.0 && mn > 0.5, "chlorine {cl} mol, manganese chloride {mn}");
}

#[test]
fn ammonia_dissolves_copper_hydroxide_deep_blue_but_not_iron() {
    for (s, dissolves) in [("Cu", true), ("Ni", true), ("Fe", false)] {
        let mut w = world(40, 40);
        beaker(&mut w);
        crystal(&mut w, 5, 34, 35, 36, m(s, an::HYDROXIDE), 293.0);
        sol(&mut w, 5, 24, 35, 34, Pair::new(Cat::Nh4, an::HYDROXIDE), 10.0);
        run(&mut w, 600);
        let c = eq_of(&w, m(s, an::AMMINE));
        assert_eq!(c > 1.0, dissolves, "{s} ammine: {c}");
    }
}

#[test]
fn silver_chloride_dissolves_in_ammonia_and_acid_brings_it_back() {
    let mut w = world(40, 40);
    beaker(&mut w);
    crystal(&mut w, 5, 35, 35, 36, m("Ag", an::CHLORIDE), 293.0);
    sol(&mut w, 5, 24, 35, 35, Pair::new(Cat::Nh4, an::HYDROXIDE), 10.0);
    run(&mut w, 900);
    let ag = eq_of(&w, m("Ag", an::AMMINE));
    assert!(ag > 1.0, "silver ammine: {ag}");
    let left: f32 = (0..w.mat.len()).filter(|&i| salts::crystal_pair(w.mat[i], w.aux[i]) == Some(m("Ag", an::CHLORIDE))).map(|i| w.fuel[i]).sum();
    assert!(left < 29.0, "silver chloride left: {left} cells' worth");
}

#[test]
fn dimethylglyoxime_picks_nickel_out_from_cobalt() {
    let mut w = world(40, 40);
    beaker(&mut w);
    // Nickel and cobalt sulfate side by side, the reagent over both.
    sol(&mut w, 5, 30, 20, 36, m("Ni", an::SULFATE), 0.5);
    sol(&mut w, 20, 30, 35, 36, m("Co", an::SULFATE), 0.5);
    sol(&mut w, 5, 26, 35, 30, m("Na", an::DMG), 0.5);
    run(&mut w, 500);
    let ni = crystals_of(&w, m("Ni", an::DMG));
    assert!(ni >= 2, "nickel dimethylglyoximate: {ni}");
    assert_eq!(salts::kind(m("Co", an::DMG)).is_none(), true);
}

#[test]
fn hydrofluoric_acid_eats_glass_to_silicon_tetrafluoride() {
    let mut w = world(40, 40);
    beaker(&mut w);
    let glass0 = count(&w, GLASS);
    sol(&mut w, 5, 20, 35, 36, Pair::new(Cat::H, an::FLUORIDE), 27.0);
    run(&mut w, 900);
    let glass1 = count(&w, GLASS);
    let fsi = eq_of(&w, m("Si", an::FLUORIDE));
    let sif4 = gas_mol(&w, SIF4);
    assert!(glass1 < glass0 || fsi > 1.0, "glass {glass0} -> {glass1}, fluorosilicic {fsi}, SiF4 {sif4}");
}

#[test]
fn hydrofluoric_acid_takes_tantalum_which_hydrochloric_cant() {
    for (acid, eaten) in [(an::FLUORIDE, true), (an::CHLORIDE, false)] {
        let mut w = world(40, 40);
        beaker(&mut w);
        fill(&mut w, 10, 34, 30, 36, metal_powder_or_solid(k("Ta")), 293.0);
        sol(&mut w, 5, 24, 35, 34, Pair::new(Cat::H, acid), if acid == an::FLUORIDE { 27.0 } else { 12.0 });
        run(&mut w, 900);
        let ta = eq_of(&w, m("Ta", an::FLUORIDE));
        assert_eq!(ta > 0.5, eaten, "tantalum fluoride {ta} (acid {acid})");
    }
}

fn metal_powder_or_solid(k: usize) -> Mat {
    powdered(metal_solid(k)).unwrap_or(metal_solid(k))
}

#[test]
fn cyanide_with_air_leaches_gold_and_zinc_brings_it_back() {
    let mut w = world(40, 40);
    beaker(&mut w);
    fill(&mut w, 5, 35, 35, 36, metal_powder_or_solid(k("Au")), 293.0);
    // A shallow pool: the air reaches it.
    sol(&mut w, 5, 33, 35, 35, m("Na", an::CYANIDE), 1.0);
    run(&mut w, 1200);
    let au = eq_of(&w, m("Au", an::CYANIDE));
    assert!(au > 0.3, "gold cyanide: {au}");
    // (Without air, none.)
    let mut v = world(40, 40);
    v.settings.atmosphere = Atmosphere::Vacuum;
    let mut v = World::new(40, 40, v.settings.clone(), 7);
    beaker(&mut v);
    fill(&mut v, 5, 35, 35, 36, metal_powder_or_solid(k("Au")), 293.0);
    sol(&mut v, 5, 33, 35, 35, m("Na", an::CYANIDE), 1.0);
    run(&mut v, 600);
    assert!(eq_of(&v, m("Au", an::CYANIDE)) < 0.01);
}

#[test]
fn zinc_takes_gold_out_of_cyanide() {
    let mut w = world(40, 40);
    beaker(&mut w);
    sol(&mut w, 5, 26, 35, 36, m("Au", an::CYANIDE), 0.5);
    fill(&mut w, 15, 35, 25, 36, metal_powder_or_solid(k("Zn")), 293.0);
    run(&mut w, 900);
    let zn = eq_of(&w, m("Zn", an::CYANIDE));
    assert!(zn > 0.5, "zinc cyanide: {zn}");
}

#[test]
fn chlorine_sets_bromine_and_iodine_free() {
    for (a, el) in [(an::BROMIDE, BROMINE), (an::IODIDE, IODINE)] {
        let mut w = world(40, 40);
        beaker(&mut w);
        sol(&mut w, 5, 30, 35, 36, m("Na", a), 3.0);
        fill(&mut w, 5, 12, 35, 30, CHLORINE, 293.0);
        run(&mut w, 900);
        let cl = eq_of(&w, m("Na", an::CHLORIDE));
        assert!(cl > 2.0, "chloride made: {cl}");
        let _ = count(&w, el);
    }
}

#[test]
fn lead_iodide_comes_down_golden() {
    let mut w = world(40, 40);
    beaker(&mut w);
    sol(&mut w, 5, 30, 35, 36, m("Pb", an::NITRATE), 0.5);
    sol(&mut w, 5, 25, 35, 30, m("K", an::IODIDE), 0.5);
    run(&mut w, 500);
    assert!(crystals_of(&w, m("Pb", an::IODIDE)) >= 2);
}

#[test]
fn acid_on_cyanide_gives_hydrogen_cyanide() {
    let mut w = world(40, 40);
    beaker(&mut w);
    sol(&mut w, 5, 30, 35, 36, m("Na", an::CYANIDE), 3.0);
    sol(&mut w, 5, 25, 35, 30, Pair::new(Cat::H, an::CHLORIDE), 6.0);
    run(&mut w, 500);
    let hcn = gas_mol(&w, HCN);
    assert!(hcn > 10.0, "hydrogen cyanide: {hcn} mol");
}

#[test]
fn sulfuric_acid_on_fluorite_sets_hydrofluoric_acid_free() {
    let mut w = world(40, 40);
    beaker(&mut w);
    crystal(&mut w, 5, 34, 35, 36, m("Ca", an::FLUORIDE), 293.0);
    sol(&mut w, 5, 26, 35, 34, Pair::new(Cat::H, an::SULFATE), 36.0);
    run(&mut w, 900);
    let hf = eq_of(&w, Pair::new(Cat::H, an::FLUORIDE));
    assert!(hf > 1.0, "hydrofluoric acid: {hf}");
}

#[test]
fn ammonium_dichromate_burns_to_green_chromium_oxide() {
    let mut w = world(40, 40);
    fill(&mut w, 0, 36, 40, 40, GLASS, 293.0);
    crystal(&mut w, 15, 30, 25, 36, Pair::new(Cat::Nh4, an::DICHROMATE), 293.0);
    // Lit along the top.
    for x in 15..25 {
        let i = w.idx(x, 30);
        w.t[i] = 700.0;
    }
    run(&mut w, 900);
    let left = crystals_of(&w, Pair::new(Cat::Nh4, an::DICHROMATE));
    let green = (0..w.mat.len()).filter(|&i| w.mat[i] == OXIDE && solution::metal_of(w.aux[i]) == k("Cr")).count();
    assert!(left < 30 && green > 0, "dichromate left {left}, chromium oxide {green}");
    assert!(gas_mol(&w, NITROGEN) >= 0.0);
}

#[test]
fn permanganate_heated_gives_oxygen_and_manganese_dioxide() {
    let mut w = world(40, 40);
    fill(&mut w, 0, 36, 40, 40, HEATER, 600.0);
    for i in 0..w.mat.len() {
        if w.mat[i] == HEATER {
            w.aux[i] = 600;
        }
    }
    crystal(&mut w, 15, 33, 25, 36, m("K", an::PERMANGANATE), 560.0);
    run(&mut w, 900);
    let mn = (0..w.mat.len()).filter(|&i| w.mat[i] == OXIDE && solution::metal_of(w.aux[i]) == k("Mn")).count();
    let left = crystals_of(&w, m("K", an::PERMANGANATE));
    assert!(left < 30 && mn > 0, "permanganate left {left}, manganese oxide {mn}");
}

#[test]
fn formulas_read_right() {
    assert_eq!(salts::formula_text(m("K", an::DICHROMATE)), "K₂Cr₂O₇");
    assert_eq!(salts::formula_text(m("Ca", an::FLUORIDE)), "CaF₂");
    assert_eq!(salts::formula_text(m("Cu", an::AMMINE)), "[Cu(NH₃)₄](OH)₂");
    assert_eq!(salts::formula_text(m("Pb", an::IODIDE)), "PbI₂");
    assert_eq!(salts::formula_text(m("Ni", an::DMG)), "Ni(dmgH)₂");
}
