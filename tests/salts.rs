use forge_sim::mat::*;
use forge_sim::salts;
use forge_sim::solution::{self, salt_code, CHLORIDE, DRY, NITRATE, SULFATE};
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

fn fill(w: &mut World, x0: usize, y0: usize, x1: usize, y1: usize, m: Mat, aux: u16, t: f32) {
    for y in y0..y1 {
        for x in x0..x1 {
            let i = w.idx(x, y);
            w.set_aux(i, m, t, aux);
        }
    }
}

fn tank(w: &mut World) {
    fill(w, 9, 20, 10, 51, GLASS, 0, 293.0);
    fill(w, 50, 20, 51, 51, GLASS, 0, 293.0);
    fill(w, 9, 50, 51, 51, GLASS, 0, 293.0);
}

/// Cells of metal salt crystals of (metal, acid), any dryness.
fn crystals(w: &World, code: u16) -> usize {
    (0..w.mat.len()).filter(|&i| w.mat[i] == METAL_SALT && w.aux[i] & 0xff00 == code).count()
}

fn salt_sols(w: &World) -> Vec<String> {
    let mut v: Vec<String> = (0..w.mat.len()).filter(|&i| w.mat[i] == METAL_SALT_SOL).map(|i| solution::metal_salt_name(w.aux[i])).collect();
    v.sort();
    v.dedup();
    v
}

#[test]
fn solubilities_follow_the_handbook() {
    let t20 = 293.0;
    let t100 = 373.0;
    // Saltpetre: a little cold, nearly eight times as much boiling.
    let kno3 = (salts::saturated(k("K"), NITRATE, t20), salts::saturated(k("K"), NITRATE, t100));
    assert!(kno3.1 > 6.0 * kno3.0, "{kno3:?}");
    // Lithium sulfate and gypsum: less hot.
    assert!(salts::saturated(k("Li"), SULFATE, t100) < salts::saturated(k("Li"), SULFATE, t20));
    assert!(salts::saturated(k("Ca"), SULFATE, t20) < 0.002);
    // Silver chloride and lead sulfate: next to nothing.
    assert!(salts::saturated(k("Ag"), CHLORIDE, t20) < 1e-5);
    assert!(salts::saturated(k("Pb"), SULFATE, t20) < 1e-4);
    // Copper sulfate as before (its pentahydrate): ~a seventh of a cell
    // cold.
    let cu = salts::saturated(1, SULFATE, t20);
    assert!((0.12..0.16).contains(&cu), "{cu}");
    // No such thing as gold nitrate or sodium "chloride salt".
    assert!(salts::info(k("Au"), NITRATE).is_none());
    assert!(salts::info(k("Na"), CHLORIDE).is_none());
    // Formulas: Al₂(SO₄)₃, AgNO₃, CuCl₂.
    assert_eq!(salts::formula(k("Al"), SULFATE), (2.0, 3.0));
    assert_eq!(salts::formula(k("Ag"), NITRATE), (1.0, 1.0));
    assert_eq!(salts::formula(1, CHLORIDE), (1.0, 2.0));
}

#[test]
fn silver_nitrate_and_salt_water_drop_silver_chloride() {
    let mut w = world();
    tank(&mut w);
    let agno3 = salt_code(k("Ag"), NITRATE);
    fill(&mut w, 10, 40, 50, 50, METAL_SALT_SOL, solution::painted_code(METAL_SALT_SOL, agno3, 0.3), 293.0);
    fill(&mut w, 10, 32, 50, 40, SALT_WATER, solution::painted(SALT_WATER, 1.0), 293.0);
    run(&mut w, 60 * 5);
    let agcl = crystals(&w, salt_code(k("Ag"), CHLORIDE));
    assert!(agcl > 5, "silver chloride: {agcl}");
    assert!(salt_sols(&w).contains(&"Sodium nitrate".to_string()), "{:?}", salt_sols(&w));
}

#[test]
fn lead_nitrate_and_sulfuric_acid_drop_lead_sulfate_leaving_nitric_acid() {
    let mut w = world();
    tank(&mut w);
    let pbno3 = salt_code(k("Pb"), NITRATE);
    fill(&mut w, 10, 40, 50, 50, METAL_SALT_SOL, solution::painted_code(METAL_SALT_SOL, pbno3, 0.5), 293.0);
    fill(&mut w, 10, 32, 50, 40, SULFURIC, solution::painted(SULFURIC, 0.2), 293.0);
    run(&mut w, 60 * 5);
    assert!(crystals(&w, salt_code(k("Pb"), SULFATE)) > 5, "lead sulfate: {}", crystals(&w, salt_code(k("Pb"), SULFATE)));
    assert!(w.count(NITRIC) > 0, "nitric acid: {}", w.count(NITRIC));
}

#[test]
fn soluble_salts_just_sit_together() {
    // Copper sulfate and salt water: nothing insoluble to make.
    let mut w = world();
    tank(&mut w);
    fill(&mut w, 10, 40, 50, 50, METAL_SALT_SOL, solution::painted(METAL_SALT_SOL, 0.5), 293.0);
    fill(&mut w, 10, 32, 50, 40, SALT_WATER, solution::painted(SALT_WATER, 0.5), 293.0);
    run(&mut w, 60 * 4);
    assert_eq!(w.count(METAL_SALT), 0);
    assert_eq!(salt_sols(&w), vec!["Copper sulfate".to_string()]);
}

/// A tray of crystals held at t for some seconds.
fn bake(code: u16, t: f32, secs: usize) -> World {
    let mut w = world();
    fill(&mut w, 15, 41, 45, 42, BRICK, 0, t);
    fill(&mut w, 20, 37, 40, 41, METAL_SALT, code, t);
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

fn mat_is_solid(m: Mat) -> bool {
    !matches!(get(m).kind, Kind::Gas | Kind::Empty)
}

#[test]
fn copper_nitrate_heated_leaves_copper_oxide_and_brown_fumes() {
    let w = bake(salt_code(1, NITRATE), 520.0, 6);
    assert!(crystals(&w, salt_code(1, NITRATE)) < 10, "broken down: {} left of 80", crystals(&w, salt_code(1, NITRATE)));
    assert!(w.count(COPPER_OXIDE) > 0, "copper oxide: {}", w.count(COPPER_OXIDE));
    assert!(w.count(NO2) > 5, "nitrogen dioxide: {}", w.count(NO2));
}

#[test]
fn silver_nitrate_heated_leaves_silver_and_gold_chloride_gold() {
    let ag = metal_solid(k("Ag"));
    let w = bake(salt_code(k("Ag"), NITRATE), 760.0, 6);
    assert!(w.count(ag) > 0, "silver: {}", w.count(ag));
    let au = metal_solid(k("Au"));
    let w = bake(salt_code(k("Au"), CHLORIDE), 560.0, 6);
    assert!(w.count(au) > 0, "gold: {}", w.count(au));
    assert!(w.count(CHLORINE) > 0, "chlorine: {}", w.count(CHLORINE));
}

#[test]
fn copper_sulfate_dries_white_and_cobalt_chloride_blue_before_breaking() {
    let w = bake(salt_code(1, SULFATE), 450.0, 5);
    let dry = (0..w.mat.len()).filter(|&i| w.mat[i] == METAL_SALT && w.aux[i] & DRY != 0).count();
    assert!(dry > 60, "dry copper sulfate: {dry} of 80");
    assert_eq!(w.count(COPPER_OXIDE), 0, "not hot enough to break down");
    let i = (0..w.mat.len()).find(|&i| w.mat[i] == METAL_SALT && w.aux[i] & DRY != 0).unwrap();
    assert!(w.name(i).contains("dry"), "{}", w.name(i));
    let w = bake(salt_code(k("Co"), CHLORIDE), 420.0, 5);
    let i = (0..w.mat.len()).find(|&i| w.mat[i] == METAL_SALT && w.aux[i] & DRY != 0).expect("dried cobalt chloride");
    let c = solution::crystal_color(w.aux[i]);
    assert!(c[2] > c[0] + 80, "blue: {c:?}");
}

#[test]
fn potassium_nitrate_makes_gunpowder_with_sulfur_and_charcoal() {
    let mut w = world();
    let kno3 = salt_code(k("K"), NITRATE);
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
fn copper_in_nitric_acid_gives_about_the_real_amount_of_copper_nitrate() {
    // A cell of copper (~141 000 mol) needs ~4 mol of HNO₃ a mole (as
    // nitrate and fumes); the nitrate made, in cells of crystal, is what
    // that much copper nitrate takes up.
    let mol = salts::metal_mol_per_cell(1, NITRATE);
    let per_cu_cell = (METALS[1].rho / METAL_BOIL[1].2) / mol;
    assert!((8.0..20.0).contains(&per_cu_cell), "copper nitrate crystal cells a copper cell: {per_cu_cell:.1}");
}
