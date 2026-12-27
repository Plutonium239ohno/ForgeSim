use forge_sim::mat::*;
use forge_sim::solution;
use forge_sim::world::{Atmosphere, Edges, Settings, World};

fn world(w: usize, h: usize, atmo: Atmosphere) -> World {
    let mut s = Settings::default();
    s.edges = Edges::Solid;
    s.atmosphere = atmo;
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

/// Heat a block of m to `hot` on a heater, then cool it to room
/// temperature on a cooler: what's left.
fn melt_and_cool(m: Mat, hot: f32) -> World {
    let mut w = world(40, 40, Atmosphere::Argon);
    fill(&mut w, 15, 20, 25, 25, m, hot);
    for x in 13..27 {
        let i = w.idx(x, 25);
        w.set_aux(i, HEATER, hot, hot as u16);
    }
    run(&mut w, 60 * 3);
    for x in 13..27 {
        let i = w.idx(x, 25);
        w.set_aux(i, COOLER, 293.0, 293);
    }
    run(&mut w, 60 * 40);
    w
}

#[test]
fn melted_rust_freezes_back_to_rust_not_stone() {
    let mut w = world(40, 40, Atmosphere::Argon);
    fill(&mut w, 15, 20, 25, 25, HEMATITE, 2700.0);
    run(&mut w, 60);
    assert!(w.count(MELT) > 4, "melted: {}", w.count(MELT));
    let i = (0..w.mat.len()).find(|&i| w.mat[i] == MELT).unwrap();
    assert_eq!(w.name(i), "Molten rust");
    let w = melt_and_cool(HEMATITE, 2700.0);
    assert_eq!(w.count(STONE) + w.count(LAVA) + w.count(MELT), 0, "no stone, lava or melt left");
    assert_eq!(w.count(HEMATITE), 50, "all rust again");
}

#[test]
fn melted_brick_dust_fuses_into_firebrick() {
    let dust = powdered(BRICK).unwrap();
    let w = melt_and_cool(dust, 2600.0);
    assert_eq!(w.count(STONE), 0);
    assert_eq!(w.count(BRICK) + w.count(dust), 50, "firebrick: {} dust: {}", w.count(BRICK), w.count(dust));
    assert!(w.count(BRICK) > 30, "fused: {}", w.count(BRICK));
}

#[test]
fn rust_and_aluminium_powder_make_a_thermite() {
    let mut w = world(50, 50, Atmosphere::Argon);
    let al = powdered(metal_solid(metal("Al"))).unwrap();
    for y in 30..40 {
        for x in 15..35 {
            let i = w.idx(x, y);
            w.set(i, if (x + y) % 2 == 0 { HEMATITE } else { al }, 293.0);
        }
    }
    // A glass tray.
    fill(&mut w, 10, 40, 40, 41, GLASS, 293.0);
    fill(&mut w, 10, 25, 11, 40, GLASS, 293.0);
    fill(&mut w, 39, 25, 40, 40, GLASS, 293.0);
    run(&mut w, 30);
    assert_eq!(w.count(HEMATITE), 100, "cold: nothing");
    // Lit at one spot (the bottom middle of the settled pile).
    for y in 37..40 {
        for x in 24..27 {
            let i = w.idx(x, y);
            w.t[i] = 1700.0;
        }
    }
    run(&mut w, 60 * 4);
    // (Iron, or iron alloyed with molten aluminium.)
    let iron = w.count(IRON) + w.count(MOLTEN_IRON) + w.count(metal_vapour(0)) + w.count(ALLOY) + w.count(MOLTEN_ALLOY);
    let alumina = w.count(ALUMINA) + (0..w.mat.len()).filter(|&i| w.mat[i] == MELT).count();
    assert!(w.count(HEMATITE) < 10, "burnt through: {} rust left", w.count(HEMATITE));
    assert!(iron > 80, "iron: {iron}");
    // (A cell of aluminium does ~1.5 of rust: ~65 cells of it spent.)
    assert!(alumina > 45, "alumina: {alumina}");
    assert_eq!(w.count(STONE), 0);
}

#[test]
fn magnesium_cannot_be_freed_by_aluminium() {
    let mut w = world(50, 50, Atmosphere::Argon);
    let al = powdered(metal_solid(metal("Al"))).unwrap();
    for y in 30..40 {
        for x in 15..35 {
            let i = w.idx(x, y);
            if (x + y) % 2 == 0 {
                w.set_aux(i, OXIDE, 1600.0, solution::metal_code(metal("Mg")));
            } else {
                w.set(i, al, 1600.0);
            }
        }
    }
    run(&mut w, 60);
    assert_eq!(w.count(metal_solid(metal("Mg"))) + w.count(metal_molten(metal("Mg"))), 0);
}

#[test]
fn magnesium_burns_to_magnesia() {
    let mut w = world(50, 50, Atmosphere::Air);
    let mg = powdered(metal_solid(metal("Mg"))).unwrap();
    fill(&mut w, 20, 30, 30, 35, mg, 293.0);
    fill(&mut w, 15, 35, 35, 36, GLASS, 293.0);
    for i in 0..w.mat.len() {
        if w.mat[i] == mg {
            w.t[i] = 1000.0;
        }
    }
    run(&mut w, 60 * 10);
    assert_eq!(w.count(ASH), 0, "no ash");
    let n = w.count(OXIDE);
    assert!(n > 20, "magnesia: {n}");
    let i = (0..w.mat.len()).find(|&i| w.mat[i] == OXIDE).unwrap();
    assert!(w.name(i).starts_with("Magnesia"), "{}", w.name(i));
}

#[test]
fn sodium_in_water_makes_lye_not_ash() {
    let mut w = world(50, 50, Atmosphere::Air);
    fill(&mut w, 9, 20, 10, 41, GLASS, 293.0);
    fill(&mut w, 40, 20, 41, 41, GLASS, 293.0);
    fill(&mut w, 9, 40, 41, 41, GLASS, 293.0);
    fill(&mut w, 10, 30, 40, 40, WATER, 293.0);
    fill(&mut w, 24, 28, 26, 30, metal_solid(OLD_METALS), 293.0);
    run(&mut w, 60 * 15);
    assert_eq!(w.count(ASH), 0);
    assert!(w.count(LYE) > 2, "lye: {}", w.count(LYE));
}

#[test]
fn carbon_frees_zinc_from_its_oxide() {
    let mut w = world(50, 50, Atmosphere::Argon);
    for y in 20..30 {
        for x in 15..35 {
            let i = w.idx(x, y);
            if (x + y) % 2 == 0 {
                w.set_aux(i, OXIDE, 1500.0, solution::metal_code(metal("Zn")));
            } else {
                w.set(i, CHARCOAL, 1500.0);
            }
        }
    }
    for x in 13..37 {
        let i = w.idx(x, 30);
        w.set_aux(i, HEATER, 1500.0, 1500);
    }
    run(&mut w, 60 * 10);
    let zn = metal("Zn");
    let n = w.count(metal_solid(zn)) + w.count(metal_molten(zn)) + w.count(metal_vapour(zn));
    assert!(n > 10, "zinc: {n}");
}

/// A tray of oxide and metal powder, mixed, lit in the middle: what the
/// oxide left.
fn thermite_of(oxide: Mat, metal_powder: Mat) -> World {
    let mut w = world(50, 50, Atmosphere::Argon);
    for y in 30..40 {
        for x in 15..35 {
            let i = w.idx(x, y);
            w.set(i, if (x + y) % 2 == 0 { oxide } else { metal_powder }, 293.0);
        }
    }
    fill(&mut w, 10, 40, 40, 41, GLASS, 293.0);
    fill(&mut w, 10, 25, 11, 40, GLASS, 293.0);
    fill(&mut w, 39, 25, 40, 40, GLASS, 293.0);
    run(&mut w, 30);
    for y in 37..40 {
        for x in 24..27 {
            let i = w.idx(x, y);
            w.t[i] = 1700.0;
        }
    }
    run(&mut w, 60 * 4);
    w
}

#[test]
fn other_thermites_copper_oxide_and_aluminium_rust_and_magnesium() {
    let al = powdered(metal_solid(metal("Al"))).unwrap();
    let w = thermite_of(COPPER_OXIDE, al);
    // (Fiercer: hot enough to boil the copper off, scattering what's left.)
    assert!(w.count(COPPER_OXIDE) < 60, "copper oxide left: {}", w.count(COPPER_OXIDE));
    let cu = (0..w.mat.len()).filter(|&i| forge_sim::mat::metal_or_powder(w.mat[i]) == Some(1) || matches!(w.mat[i], ALLOY | MOLTEN_ALLOY)).count();
    assert!(cu > 30, "copper: {cu}");
    assert!(w.count(metal_vapour(1)) > 5, "boiled: {}", w.count(metal_vapour(1)));

    let mg = powdered(metal_solid(metal("Mg"))).unwrap();
    let w = thermite_of(HEMATITE, mg);
    // (Magnesium the short one: ~1.4 cells of it a cell of rust, so ~30 of
    // the 100 are left.)
    assert!(w.count(HEMATITE) < 40, "rust left: {}", w.count(HEMATITE));
    assert!(w.count(OXIDE) > 10, "magnesia: {}", w.count(OXIDE));
}
