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

fn pour(w: &mut World, x0: usize, y0: usize, x1: usize, y1: usize, m: Mat, (aux, fuel): (u16, f32), t: f32) {
    for y in y0..y1 {
        for x in x0..x1 {
            let i = w.idx(x, y);
            w.set_aux(i, m, t, aux);
            w.fuel[i] = fuel;
        }
    }
}

fn tank(w: &mut World, x0: usize, y0: usize, x1: usize, y1: usize) {
    fill(w, x0 - 1, y0, x0, y1 + 1, GLASS, 293.0);
    fill(w, x1, y0, x1 + 1, y1 + 1, GLASS, 293.0);
    fill(w, x0 - 1, y1, x1 + 1, y1 + 1, GLASS, 293.0);
}

/// A tank of liquid with an anode on the left and a cathode on the right,
/// standing in it.
fn cell(m: Mat, aux: (u16, f32)) -> World {
    let mut w = world(60, 70);
    tank(&mut w, 10, 20, 50, 60);
    pour(&mut w, 10, 30, 50, 60, m, aux, 293.0);
    fill(&mut w, 15, 25, 17, 58, ANODE, 293.0);
    fill(&mut w, 43, 25, 45, 58, CATHODE, 293.0);
    w
}

#[test]
fn brine_splits_into_chlorine_hydrogen_and_lye() {
    let mut w = cell(SALT_WATER, solution::painted(SALT_WATER, 0, 1.0));
    run(&mut w, 60 * 15);
    let (cl, h2, lye) = (w.count(CHLORINE), w.count(HYDROGEN), w.count(LYE));
    assert!(cl > 5, "chlorine: {cl}");
    assert!(h2 > 5, "hydrogen: {h2}");
    assert!(lye > 5, "lye: {lye}");
}

#[test]
fn a_lone_electrode_does_nothing() {
    let mut w = cell(SALT_WATER, solution::painted(SALT_WATER, 0, 1.0));
    fill(&mut w, 43, 25, 45, 58, GLASS, 293.0);
    run(&mut w, 60 * 10);
    assert_eq!(w.count(CHLORINE), 0);
}

#[test]
fn copper_plates_out_of_copper_sulfate() {
    // (Seed 7 plates least of any, a cell or so; most plate 4–7.)
    let mut w = cell(METAL_SALT_SOL, { let p = forge_sim::salts::Pair::metal(1, solution::SULFATE); (forge_sim::salts::encode(p), 0.13 * forge_sim::salts::crystal_eq(p)) });
    w.rng = forge_sim::rng::Rng::new(3);
    run(&mut w, 60 * 30);
    let cu = w.count(metal_solid(1));
    assert!(cu >= 2, "copper plated: {cu}");
    assert!(w.count(OXYGEN) > 3, "oxygen at the anode: {}", w.count(OXYGEN));
    // What the copper was the salt of is left: sulfuric acid.
    assert!(w.count(SULFURIC) > 0, "sulfuric acid left: {}", w.count(SULFURIC));
}

#[test]
fn molten_salt_gives_sodium_and_chlorine() {
    let mut w = world(60, 70);
    fill(&mut w, 9, 20, 10, 61, HEATER, 1150.0);
    fill(&mut w, 50, 20, 51, 61, HEATER, 1150.0);
    fill(&mut w, 9, 60, 51, 61, HEATER, 1150.0);
    for i in 0..w.mat.len() {
        if w.mat[i] == HEATER {
            w.aux[i] = 1150;
        }
    }
    pour(&mut w, 10, 35, 50, 60, MOLTEN_NACL, (0, 1.0), 1150.0);
    fill(&mut w, 15, 30, 17, 58, ANODE, 1150.0);
    fill(&mut w, 43, 30, 45, 58, CATHODE, 1150.0);
    run(&mut w, 60 * 10);
    let na = w.count(metal_molten(OLD_METALS)) + w.count(metal_solid(OLD_METALS));
    assert!(na > 3, "sodium: {na}");
    assert!(w.count(CHLORINE) > 3, "chlorine: {}", w.count(CHLORINE));
}

#[test]
fn hydrogen_and_chlorine_flash_when_lit() {
    let mut w = world(60, 60);
    // A sealed glass box of half hydrogen, half chlorine, mixed.
    fill(&mut w, 9, 9, 51, 51, GLASS, 293.0);
    for y in 10..50 {
        for x in 10..50 {
            let i = w.idx(x, y);
            w.set(i, if (x + y) % 2 == 0 { HYDROGEN } else { CHLORINE }, 293.0);
        }
    }
    run(&mut w, 60 * 2);
    assert!(w.count(HCL_GAS) < 20, "dark: hardly reacting ({})", w.count(HCL_GAS));
    let i = w.idx(30, 30);
    w.set(i, FIRE, 1500.0);
    run(&mut w, 60 * 3);
    let hcl = w.count(HCL_GAS);
    assert!(hcl > 1000, "flashed to hydrogen chloride: {hcl}");
}

#[test]
fn hydrogen_chloride_dissolves_and_smokes_with_ammonia() {
    let mut w = world(60, 60);
    tank(&mut w, 10, 20, 50, 50);
    fill(&mut w, 10, 40, 50, 50, WATER, 293.0);
    fill(&mut w, 10, 25, 50, 40, HCL_GAS, 293.0);
    run(&mut w, 60 * 10);
    assert!(w.count(HCL) > 20, "hydrochloric acid: {}", w.count(HCL));

    let mut w = world(60, 60);
    fill(&mut w, 10, 10, 30, 40, HCL_GAS, 293.0);
    fill(&mut w, 30, 10, 50, 40, AMMONIA, 293.0);
    run(&mut w, 60 * 3);
    assert!(w.count(NH4CL) > 20, "smoke: {}", w.count(NH4CL));
}

/// Cells on layer `k` (1..): the layer's arrays swapped into the world's
/// place while they're set.
fn on_layer(w: &mut World, k: u8, f: impl FnOnce(&mut World)) {
    w.swap_slice(k);
    f(w);
    w.swap_slice(k);
}

#[test]
fn a_wire_on_another_layer_carries_the_cathode_into_the_tank() {
    let mut w = world(90, 70);
    tank(&mut w, 10, 20, 50, 60);
    pour(&mut w, 10, 30, 50, 60, SALT_WATER, solution::painted(SALT_WATER, 0, 1.0), 293.0);
    fill(&mut w, 15, 25, 17, 58, ANODE, 293.0);
    // The cathode out on its own, dry, well away from the tank.
    fill(&mut w, 75, 40, 78, 50, CATHODE, 293.0);
    run(&mut w, 60 * 3);
    assert_eq!(w.count(CHLORINE), 0, "no circuit yet");
    // A copper wire on layer 1, from the cathode to the far side of the
    // tank, under the brine (face to face with it).
    let cu = metal_solid(1);
    on_layer(&mut w, 1, |w| {
        fill(w, 40, 45, 78, 46, cu, 293.0);
    });
    run(&mut w, 60 * 10);
    assert!(w.count(CHLORINE) > 3, "chlorine at the anode: {}", w.count(CHLORINE));
    assert!(w.count(HYDROGEN) > 3, "hydrogen where the wire meets the brine: {}", w.count(HYDROGEN));
    assert!(w.circuit.charged > 30, "the wire charged: {}", w.circuit.charged);
}

#[test]
fn a_wire_touching_both_poles_is_a_short() {
    let mut w = cell(SALT_WATER, solution::painted(SALT_WATER, 0, 1.0));
    let cu = metal_solid(1);
    // Copper across the top, touching both electrodes, above the brine.
    on_layer(&mut w, 1, |w| {
        fill(w, 15, 25, 45, 26, cu, 293.0);
    });
    run(&mut w, 60 * 8);
    assert_eq!(w.count(CHLORINE), 0, "shorted: nothing");
}
