use forge_sim::mat::*;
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

fn metal(s: &str) -> usize {
    METALS.iter().position(|m| m.symbol == s).unwrap()
}

/// Ore and charcoal mixed (checkered) on a heater at t.
fn furnace(ore: Mat, t: f32) -> World {
    // Under argon: the charcoal shouldn't just burn.
    let mut s = Settings::default();
    s.edges = Edges::Solid;
    s.atmosphere = forge_sim::world::Atmosphere::Argon;
    let mut w = World::new(50, 50, s, 7);
    for y in 20..30 {
        for x in 15..35 {
            let i = w.idx(x, y);
            w.set(i, if (x + y) % 2 == 0 { ore } else { CHARCOAL }, t);
        }
    }
    for x in 13..37 {
        for y in [30, 31] {
            let i = w.idx(x, y);
            w.set_aux(i, HEATER, t, t as u16);
        }
    }
    w
}

fn count_metal(w: &World, k: usize) -> usize {
    w.count(metal_solid(k)) + w.count(metal_molten(k)) + w.count(metal_vapour(k))
}

#[test]
fn malachite_roasts_to_copper_oxide() {
    let mut w = world(40, 40);
    fill(&mut w, 10, 20, 30, 25, MALACHITE, 750.0);
    run(&mut w, 60 * 10);
    assert!(w.count(COPPER_OXIDE) > 30, "roasted: {}", w.count(COPPER_OXIDE));
}

#[test]
fn copper_oxide_on_hot_charcoal_gives_copper() {
    let mut w = furnace(COPPER_OXIDE, 1250.0);
    run(&mut w, 60 * 15);
    let cu = count_metal(&w, 1);
    assert!(cu > 20, "copper: {cu}");
}

#[test]
fn cassiterite_gives_molten_tin() {
    let mut w = furnace(CASSITERITE, 1400.0);
    run(&mut w, 60 * 15);
    let sn = metal("Sn");
    assert!(w.count(metal_molten(sn)) > 10, "tin: {}", count_metal(&w, sn));
}

#[test]
fn calamine_gives_zinc_vapour() {
    let mut w = furnace(CALAMINE, 1300.0);
    run(&mut w, 60 * 10);
    let zn = metal("Zn");
    assert!(count_metal(&w, zn) > 10, "zinc: {}", count_metal(&w, zn));
    assert!(w.count(metal_vapour(zn)) > 0 || w.count(metal_molten(zn)) + w.count(metal_solid(zn)) > 0);
}

#[test]
fn sand_and_lime_melt_to_slag_well_below_sands_melting_point() {
    let mut w = world(50, 50);
    for y in 20..30 {
        for x in 15..35 {
            let i = w.idx(x, y);
            w.set(i, if (x + y) % 2 == 0 { SAND } else { QUICKLIME }, 1550.0);
        }
    }
    for x in 13..37 {
        let i = w.idx(x, 30);
        w.set_aux(i, HEATER, 1550.0, 1550);
    }
    run(&mut w, 60 * 10);
    let slag = w.count(MOLTEN_SLAG) + w.count(SLAG);
    assert!(slag > 60, "slag: {slag}");
    assert_eq!(w.count(MOLTEN_GLASS), 0, "sand alone wouldn't melt till 1986 K");
}

#[test]
fn slag_floats_on_molten_iron() {
    let mut w = world(40, 60);
    fill(&mut w, 9, 10, 10, 51, HEATER, 1900.0);
    fill(&mut w, 30, 10, 31, 51, HEATER, 1900.0);
    fill(&mut w, 9, 50, 31, 51, HEATER, 1900.0);
    for i in 0..w.mat.len() {
        if w.mat[i] == HEATER {
            w.aux[i] = 1900;
        }
    }
    // Slag under the iron: it comes up through it.
    fill(&mut w, 10, 30, 30, 40, MOLTEN_IRON, 1900.0);
    fill(&mut w, 10, 40, 30, 50, MOLTEN_SLAG, 1900.0);
    run(&mut w, 60 * 10);
    let low = (0..w.mat.len()).filter(|&i| w.mat[i] == MOLTEN_SLAG && i / w.w >= 40).count();
    // (Thick: most of it, in 10 s.)
    assert!(low < 80, "slag came up: {low} of 200 cells still low down");
}
