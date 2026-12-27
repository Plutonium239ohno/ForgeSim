use forge_sim::mat::*;
use forge_sim::salts::{self, Pair};
use forge_sim::solution::{self, SULFATE};
use forge_sim::world::{Edges, Settings, World};

fn world(w: usize, h: usize, f: impl FnOnce(&mut Settings)) -> World {
    let mut s = Settings::default();
    s.edges = Edges::Solid;
    f(&mut s);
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

/// A glass box (inside x0..x1, y0..y1) open at the top.
fn tank(w: &mut World, x0: usize, y0: usize, x1: usize, y1: usize) {
    fill(w, x0 - 1, y0, x0, y1 + 1, GLASS, 293.0);
    fill(w, x1, y0, x1 + 1, y1 + 1, GLASS, 293.0);
    fill(w, x0 - 1, y1, x1 + 1, y1 + 1, GLASS, 293.0);
}

/// Salt dissolved in all the cells of salt water, in crystal cells.
fn dissolved(w: &World, m: Mat) -> f32 {
    (0..w.mat.len()).filter(|&i| w.mat[i] == m).map(|i| w.fuel[i]).sum::<f32>() / salt_eq()
}

/// Equivalents a litre of salt crystal.
fn salt_eq() -> f32 {
    salts::crystal_eq(Pair::metal(salts::metal_index("Na"), solution::CHLORIDE))
}

#[test]
fn salt_dissolves_until_the_water_is_saturated() {
    let mut w = world(60, 50, |_| {});
    tank(&mut w, 10, 10, 50, 45);
    fill(&mut w, 10, 25, 50, 45, WATER, 293.0);
    // 40 cells of salt into 800 of water, unstirred: it dissolves, slowly
    // (the brine round it, heavy, stays round it), and none is lost.
    fill(&mut w, 25, 20, 35, 24, NACL, 293.0);
    run(&mut w, 60 * 60);
    let crystals: f32 = (0..w.mat.len()).filter(|&i| w.mat[i] == NACL).map(|i| w.fuel[i]).sum();
    let d = dissolved(&w, SALT_WATER);
    assert!(d > 10.0, "dissolved: {d:.1} cells' worth");
    assert!((d + crystals - 40.0).abs() < 0.5, "kept: {d:.1} dissolved, {crystals:.1} not");
    // Far too much: the water saturates and the rest stays.
    let mut w = world(40, 40, |_| {});
    tank(&mut w, 10, 10, 30, 35);
    fill(&mut w, 10, 25, 30, 35, WATER, 293.0);
    fill(&mut w, 10, 15, 30, 25, NACL, 293.0);
    run(&mut w, 60 * 30);
    let sat = solution::saturated_aux(SALT_WATER, 0, 293.0);
    let most = (0..w.mat.len()).filter(|&i| w.mat[i] == SALT_WATER).map(|i| w.fuel[i]).fold(0.0f32, f32::max);
    assert!(most > sat * 0.9 && most < sat * 1.05, "saturated by the salt: {most:.3} a cell, {sat:.3} the most");
    assert!(w.count(NACL) > 150, "the rest stays: {}", w.count(NACL));
}

#[test]
fn brine_sinks_under_fresh_water() {
    let mut w = world(50, 60, |_| {});
    tank(&mut w, 10, 10, 40, 55);
    // Fresh water below, brine poured on top.
    fill(&mut w, 10, 40, 40, 55, WATER, 293.0);
    for y in 25..40 {
        for x in 10..40 {
            let i = w.idx(x, y);
            solution::paint(&mut w, i, SALT_WATER, 0, 1.0, 293.0);
        }
    }
    run(&mut w, 60 * 20);
    // Salt by depth: the bottom third saltier than the top third.
    let salt_in = |y0: usize, y1: usize| -> f32 {
        let mut s = 0.0;
        for y in y0..y1 {
            for x in 10..40 {
                let i = w.idx(x, y);
                if w.mat[i] == SALT_WATER {
                    s += w.fuel[i];
                }
            }
        }
        s
    };
    let (top, bottom) = (salt_in(25, 35), salt_in(45, 55));
    assert!(bottom > top * 1.5, "salt below {bottom:.1}, above {top:.1}");
}

#[test]
fn boiling_salt_water_dry_leaves_the_salt() {
    let mut w = world(50, 40, |_| {});
    tank(&mut w, 10, 10, 40, 30);
    for x in 9..41 {
        let i = w.idx(x, 30);
        w.set_aux(i, HEATER, 700.0, 700);
    }
    for y in 24..30 {
        for x in 10..40 {
            let i = w.idx(x, y);
            solution::paint(&mut w, i, SALT_WATER, 0, 1.0, 293.0);
        }
    }
    let salt = dissolved(&w, SALT_WATER);
    run(&mut w, 60 * 90);
    let left = w.count(NACL) as f32 + dissolved(&w, SALT_WATER);
    assert!(w.count(SALT_WATER) < 10, "boiled off: {} left", w.count(SALT_WATER));
    assert!((left - salt).abs() < salt * 0.4 + 3.0, "salt left: {left:.1} of {salt:.1}");
}

#[test]
fn salt_water_stays_liquid_below_freezing() {
    let mut w = world(40, 40, |s| s.ambient = 263.0);
    tank(&mut w, 10, 10, 30, 30);
    for y in 20..30 {
        for x in 10..20 {
            let i = w.idx(x, y);
            solution::paint(&mut w, i, SALT_WATER, 0, 1.0, 263.0);
        }
    }
    run(&mut w, 60 * 20);
    assert!(w.count(SALT_WATER) >= 85, "brine still liquid: {} of 90", w.count(SALT_WATER));
    let t = (0..w.mat.len()).filter(|&i| w.mat[i] == SALT_WATER).map(|i| w.t[i]).fold(0.0f32, f32::max);
    // (Warmed a little by the tank, painted at room temperature.)
    assert!(t < 271.0, "and below freezing: {t:.0} K");
}

#[test]
fn hot_copper_sulfate_drops_crystals_as_it_cools() {
    let mut w = world(40, 40, |_| {});
    tank(&mut w, 10, 10, 30, 30);
    // Saturated at 80 °C, in a room at 20 °C.
    let p = Pair::metal(1, SULFATE);
    for y in 18..30 {
        for x in 10..30 {
            let i = w.idx(x, y);
            w.set_aux(i, METAL_SALT_SOL, 353.0, salts::encode(p));
            w.fuel[i] = salts::saturated(p, 353.0);
        }
    }
    assert_eq!(w.count(METAL_SALT), 0);
    run(&mut w, 60 * 120);
    assert!(w.count(METAL_SALT) > 10, "crystals: {}", w.count(METAL_SALT));
    let i = (0..w.mat.len()).find(|&i| w.mat[i] == METAL_SALT).unwrap();
    assert_eq!(w.name(i), "Copper sulfate");
}
