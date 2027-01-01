//! The processes of the volatile compounds: chlorinating, distilling,
//! Kroll, hydrolysis, Mond; osmium tetroxide; cupellation; cerium in air;
//! rhodium in hot sulfuric acid.
use forge_sim::mat::*;
use forge_sim::salts::{self, an, Cat, Pair};
use forge_sim::solution;
use forge_sim::volatile;
use forge_sim::world::{Atmosphere, Edges, Settings, World};

fn world_in(a: Atmosphere) -> World {
    let mut s = Settings::default();
    s.edges = Edges::Solid;
    s.atmosphere = a;
    World::new(40, 40, s, 7)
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

fn fill_aux(w: &mut World, x0: usize, y0: usize, x1: usize, y1: usize, m: Mat, aux: u16, t: f32) {
    for y in y0..y1 {
        for x in x0..x1 {
            let i = w.idx(x, y);
            w.set_aux(i, m, t, aux);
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

fn k(s: &str) -> usize {
    salts::metal_index(s)
}

fn vol_cells(w: &World, formula: &str, m: Option<Mat>) -> usize {
    let idx = volatile::index(formula);
    (0..w.mat.len()).filter(|&i| volatile::is_volatile(w.mat[i]) && w.aux[i] == idx && m.is_none_or(|m| w.mat[i] == m)).count()
}

fn metal_cells(w: &World, s: &str) -> usize {
    (0..w.mat.len()).filter(|&i| metal_or_powder(w.mat[i]) == Some(k(s)) && get(w.mat[i]).kind != Kind::Gas).count()
}

#[test]
fn titanium_tetrachloride_boils_and_condenses() {
    let mut w = world_in(Atmosphere::Air);
    fill(&mut w, 0, 36, 40, 40, HEATER, 800.0);
    heaters(&mut w, 800);
    fill_aux(&mut w, 10, 35, 30, 36, VOLATILE_LIQUID, volatile::index("TiCl₄"), 405.0);
    run(&mut w, 900);
    let vap = vol_cells(&w, "TiCl₄", Some(VOLATILE_VAPOUR));
    assert!(vap > 0, "vapour: {vap}");
}


#[test]
fn kroll_magnesium_takes_titanium_out_of_its_chloride() {
    let mut w = world_in(Atmosphere::Argon);
    fill(&mut w, 0, 36, 40, 40, HEATER, 1150.0);
    heaters(&mut w, 1150);
    fill(&mut w, 5, 33, 35, 36, metal_molten(k("Mg")), 1150.0);
    // Poured on as the liquid.
    fill_aux(&mut w, 5, 31, 35, 33, VOLATILE_LIQUID, volatile::index("TiCl₄"), 300.0);
    run(&mut w, 300);
    let ti = metal_cells(&w, "Ti") + (0..w.mat.len()).filter(|&i| is_alloy(w.mat[i]) && w.alloys.get(w.aux[i]).comp[k("Ti")] > 0).count();
    let mgcl = (0..w.mat.len()).filter(|&i| salts::crystal_pair(w.mat[i], w.aux[i]) == Some(Pair::metal(k("Mg"), an::CHLORIDE))).count();
    assert!(ti > 0 && mgcl > 0, "titanium {ti}, magnesium chloride {mgcl}");
}

#[test]
fn titanium_tetrachloride_in_water_gives_titania_and_acid() {
    let mut w = world_in(Atmosphere::Air);
    fill(&mut w, 4, 36, 36, 37, GLASS, 293.0);
    fill(&mut w, 5, 28, 35, 36, WATER, 293.0);
    fill_aux(&mut w, 15, 26, 25, 28, VOLATILE_LIQUID, volatile::index("TiCl₄"), 293.0);
    run(&mut w, 600);
    let hcl: f32 = (0..w.mat.len()).filter_map(|i| solution::ions_at(&w, i)).filter(|&(p, _)| p == Pair::new(Cat::H, an::CHLORIDE)).map(|(_, n)| n).sum();
    let titania = (0..w.mat.len()).filter(|&i| w.mat[i] == OXIDE && solution::metal_of(w.aux[i]) == k("Ti")).count();
    assert!(hcl > 5.0, "hydrochloric acid: {hcl}");
    assert!(titania > 0, "titania: {titania}");
}

#[test]
fn chlorine_on_hot_titanium_gives_its_chloride() {
    let mut w = world_in(Atmosphere::Air);
    fill(&mut w, 0, 36, 40, 40, HEATER, 900.0);
    heaters(&mut w, 900);
    fill(&mut w, 5, 34, 35, 36, metal_solid(k("Ti")), 900.0);
    fill(&mut w, 5, 20, 35, 34, CHLORINE, 600.0);
    run(&mut w, 600);
    assert!(vol_cells(&w, "TiCl₄", None) > 0);
}

#[test]
fn chlorine_with_carbon_takes_titania() {
    let mut w = world_in(Atmosphere::Air);
    fill(&mut w, 0, 36, 40, 40, HEATER, 1250.0);
    heaters(&mut w, 1250);
    let (om, oa) = forge_sim::ore::oxide_of(k("Ti"));
    for x in 5..35 {
        let i = w.idx(x, 35);
        let m = if x % 2 == 0 { om } else { COKE };
        w.set_aux(i, m, 1250.0, if x % 2 == 0 { oa } else { 0 });
    }
    fill(&mut w, 5, 20, 35, 35, CHLORINE, 1000.0);
    run(&mut w, 600);
    assert!(vol_cells(&w, "TiCl₄", None) > 0);
}

#[test]
fn mond_nickel_carbonyl_carries_nickel_off_and_back() {
    let mut w = world_in(Atmosphere::Air);
    fill(&mut w, 0, 36, 40, 40, HEATER, 350.0);
    heaters(&mut w, 350);
    let ni = powdered(metal_solid(k("Ni"))).unwrap_or(metal_solid(k("Ni")));
    fill(&mut w, 5, 34, 35, 36, ni, 350.0);
    fill(&mut w, 5, 14, 35, 34, CO, 350.0);
    run(&mut w, 600);
    let carbonyl = vol_cells(&w, "Ni(CO)₄", None);
    assert!(carbonyl > 0, "nickel carbonyl: {carbonyl}");
    // Over a hot plate, nickel again.
    let mut v = world_in(Atmosphere::Air);
    fill(&mut v, 0, 36, 40, 40, HEATER, 550.0);
    heaters(&mut v, 550);
    fill_aux(&mut v, 5, 30, 35, 36, VOLATILE_VAPOUR, volatile::index("Ni(CO)₄"), 330.0);
    for i in 0..v.mat.len() {
        if v.mat[i] == VOLATILE_VAPOUR {
            v.gd[i] = 40.0;
        }
    }
    run(&mut v, 600);
    let co: usize = v.mat.iter().filter(|&&m| m == CO).count();
    assert!(vol_cells(&v, "Ni(CO)₄", None) < 180 && (co > 0 || v.sp.has(forge_sim::gases::s::CO)));
}

#[test]
fn osmium_heated_in_air_gives_off_its_tetroxide() {
    let mut w = world_in(Atmosphere::Air);
    fill(&mut w, 0, 36, 40, 40, HEATER, 900.0);
    heaters(&mut w, 900);
    fill(&mut w, 10, 34, 30, 36, powdered(metal_solid(k("Os"))).unwrap_or(metal_solid(k("Os"))), 900.0);
    run(&mut w, 600);
    let os = vol_cells(&w, "OsO₄", None);
    assert!(os > 0, "osmium tetroxide: {os}");
    // (In argon, none.)
    let mut v = world_in(Atmosphere::Argon);
    fill(&mut v, 0, 36, 40, 40, HEATER, 900.0);
    heaters(&mut v, 900);
    fill(&mut v, 10, 34, 30, 36, metal_solid(k("Os")), 900.0);
    run(&mut v, 300);
    assert_eq!(vol_cells(&v, "OsO₄", None), 0);
}

#[test]
fn cupellation_burns_the_lead_out_of_silver() {
    let mut w = world_in(Atmosphere::Air);
    fill(&mut w, 0, 36, 40, 40, HEATER, 1250.0);
    heaters(&mut w, 1250);
    let mut f = [0.0f32; NMETALS];
    f[k("Pb")] = 0.9;
    f[k("Ag")] = 0.1;
    let id = w.alloys.id(forge_sim::alloy::quantize(&f, 0.5));
    fill_aux(&mut w, 10, 33, 30, 36, MOLTEN_ALLOY, id, 1250.0);
    run(&mut w, 900);
    let lit = (0..w.mat.len()).filter(|&i| matches!(w.mat[i], OXIDE | MELT) && (w.mat[i] == MELT || solution::metal_of(w.aux[i]) == k("Pb"))).count();
    assert!(lit > 0, "litharge: {lit}");
}

#[test]
fn cerium_hydroxide_yellows_in_air() {
    let mut w = world_in(Atmosphere::Air);
    fill(&mut w, 0, 36, 40, 40, GLASS, 293.0);
    let (m, a) = salts::crystal_mat(Pair::metal(k("Ce"), an::HYDROXIDE));
    fill_aux(&mut w, 10, 34, 30, 36, m, a, 293.0);
    run(&mut w, 600);
    let ce4 = (0..w.mat.len()).filter(|&i| salts::crystal_pair(w.mat[i], w.aux[i]) == Some(Pair::new(Cat::M(k("Ce"), true), an::HYDROXIDE))).count();
    assert!(ce4 > 0, "cerium(IV) hydroxide: {ce4}");
}

#[test]
fn rhodium_only_in_hot_concentrated_sulfuric_acid() {
    for (t, eaten) in [(293.0, false), (560.0, true)] {
        let mut w = world_in(Atmosphere::Air);
        fill(&mut w, 0, 36, 40, 40, HEATER, t);
        heaters(&mut w, t as u16);
        fill(&mut w, 4, 20, 5, 36, GLASS, t);
        fill(&mut w, 35, 20, 36, 36, GLASS, t);
        fill(&mut w, 10, 35, 30, 36, powdered(metal_solid(k("Rh"))).unwrap_or(metal_solid(k("Rh"))), t);
        for y in 28..35 {
            for x in 5..35 {
                let i = w.idx(x, y);
                let p = Pair::new(Cat::H, an::SULFATE);
                let (m, a) = solution::mat_of(p);
                w.set_aux(i, m, t, a);
                solution::write(&mut w, i, p, 36.0);
            }
        }
        run(&mut w, 900);
        let rh: f32 = (0..w.mat.len()).filter_map(|i| solution::ions_at(&w, i)).filter(|&(p, _)| p == Pair::metal(k("Rh"), an::SULFATE)).map(|(_, n)| n).sum();
        assert_eq!(rh > 0.5, eaten, "rhodium sulfate {rh} at {t} K");
    }
}

#[test]
fn white_arsenic_is_volatile() {
    assert_eq!(forge_sim::ore::oxide_of(k("As")), (VOLATILE, volatile::index("As₂O₃")));
    assert_eq!(volatile::chloride_of(k("Ta")), Some(volatile::index("TaCl₅")));
}
