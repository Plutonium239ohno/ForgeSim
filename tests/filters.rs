//! Things that let some things through: filters, drains, fans, one-way
//! valves.
use forge_sim::mat::*;
use forge_sim::world::{Edges, Settings, World};

fn world(w: usize, h: usize, f: impl FnOnce(&mut Settings)) -> World {
    let mut s = Settings::default();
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

fn fill_aux(w: &mut World, x0: usize, y0: usize, x1: usize, y1: usize, m: Mat, aux: u16) {
    for y in y0..y1 {
        for x in x0..x1 {
            let i = w.idx(x, y);
            w.set_aux(i, m, 293.0, aux);
        }
    }
}

/// How much of `m` is below row y (and above it).
fn below(w: &World, m: Mat, y: usize) -> (usize, usize) {
    let (mut lo, mut hi) = (0, 0);
    for i in 0..w.mat.len() {
        if w.mat[i] == m {
            if i / w.w > y {
                lo += 1;
            } else {
                hi += 1;
            }
        }
    }
    (lo, hi)
}

/// A cup with a floor of `floor`, `stuff` poured in on top.
fn cup(floor: Mat, aux: u16, stuff: Mat, t: f32) -> World {
    let mut w = world(60, 80, |s| s.edges = Edges::Solid);
    fill(&mut w, 10, 10, 12, 40, STONE, 293.0);
    fill(&mut w, 48, 10, 50, 40, STONE, 293.0);
    fill_aux(&mut w, 10, 40, 50, 43, floor, aux);
    fill(&mut w, 14, 20, 46, 30, stuff, t);
    w
}

#[test]
fn sieves_sort_by_kind() {
    // A powder filter lets sand through, not water; a liquid filter the
    // other way round.
    for (floor, stuff, through) in [(POWDER_FILTER, SAND, true), (POWDER_FILTER, WATER, false), (LIQUID_FILTER, WATER, true), (LIQUID_FILTER, SAND, false), (AIR_FILTER, WATER, false), (AIR_FILTER, SAND, false)] {
        let mut w = cup(floor, 0, stuff, 293.0);
        let n = w.count(stuff);
        run(&mut w, 300);
        let (lo, hi) = below(&w, stuff, 42);
        let name = |m: Mat| get(m).name;
        if through {
            assert!(lo > n * 9 / 10, "{} through {}: {lo} below, {hi} above", name(stuff), name(floor));
        } else {
            assert_eq!(lo, 0, "{} held by {}: {lo} below", name(stuff), name(floor));
        }
    }
}

#[test]
fn heat_filters_sort_by_temperature() {
    for (floor, t, through) in [(HOT_FILTER, 350.0, true), (HOT_FILTER, 300.0, false), (COLD_FILTER, 300.0, true), (COLD_FILTER, 350.0, false)] {
        let mut w = cup(floor, 325, WATER, t);
        w.settings.gas_heat = false;
        // (The filter at the water's temperature: water sitting on a cold
        // one cools through its threshold.)
        for i in 0..w.mat.len() {
            if w.mat[i] == floor {
                w.t[i] = t;
            }
        }
        run(&mut w, 200);
        let (lo, _) = below(&w, WATER, 42);
        if through {
            assert!(lo > 100, "{} water through {}: {lo}", t, get(floor).name);
        } else {
            assert_eq!(lo, 0, "{} water held by {}", t, get(floor).name);
        }
    }
}

#[test]
fn a_picky_filter_lets_only_the_first_through() {
    let mut w = cup(ONLY_FILTER, 0, SAND, 293.0);
    run(&mut w, 300);
    let (lo, _) = below(&w, SAND, 42);
    assert!(lo > 200, "sand, first, passes: {lo}");
    fill(&mut w, 14, 20, 46, 25, ASH, 293.0);
    run(&mut w, 300);
    let (lo, _) = below(&w, ASH, 42);
    assert_eq!(lo, 0, "salt after it doesn't");
}

#[test]
fn air_passes_an_air_filter_and_a_drain_but_not_a_liquid_filter() {
    for (wall, passes) in [(AIR_FILTER, true), (DRAIN, true), (GAS_FILTER, true), (LIQUID_FILTER, false)] {
        let mut w = world(120, 60, |s| s.edges = Edges::Solid);
        fill(&mut w, 59, 0, 61, 60, wall, 293.0);
        run(&mut w, 1);
        for y in 0..60 {
            for x in 0..59 {
                let i = w.idx(x, y);
                w.gd[i] *= 1.5;
                w.pr[i] *= 1.5;
            }
        }
        run(&mut w, 120);
        let (l, r) = (w.pr[w.idx(30, 30)], w.pr[w.idx(90, 30)]);
        let name = get(wall).name;
        if passes {
            assert!((l - r).abs() < 0.03, "pressure evens across {name}: {l} | {r}");
        } else {
            assert!(l - r > 0.3, "{name} holds the pressure: {l} | {r}");
        }
    }
}

#[test]
fn a_drain_takes_only_what_falls_in() {
    let mut w = world(60, 60, |s| s.edges = Edges::Solid);
    // A drain in the floor, sand poured on it, a pile of salt beside it.
    fill(&mut w, 0, 50, 60, 52, STONE, 293.0);
    fill(&mut w, 25, 49, 35, 50, DRAIN, 293.0);
    fill(&mut w, 36, 44, 46, 49, ASH, 293.0);
    let salt = w.count(ASH);
    fill(&mut w, 27, 20, 33, 30, SAND, 293.0);
    run(&mut w, 200);
    assert_eq!(w.count(SAND), 0, "the sand went down the drain");
    assert!(w.drained >= 60);
    // (Salt slumping onto the drain goes too: what sits beside it stays.)
    assert!(w.count(ASH) > salt / 2, "the salt beside it mostly stays: {} of {salt}", w.count(ASH));
}

#[test]
fn sand_falls_through_a_fan_and_is_thrown_out() {
    // A fan floor blowing down: sand falls in at the top and is thrown out
    // below.
    let mut w = world(60, 80, |s| s.edges = Edges::Solid);
    fill_aux(&mut w, 0, 40, 60, 43, FAN, 1);
    fill(&mut w, 20, 20, 40, 30, SAND, 293.0);
    let n = w.count(SAND);
    run(&mut w, 300);
    let (lo, hi) = below(&w, SAND, 42);
    assert!(lo == n && hi == 0, "all through: {lo} below, {hi} above");
    // Blowing up, it throws sand back up (it never gets through).
    let mut w = world(60, 80, |s| s.edges = Edges::Solid);
    fill_aux(&mut w, 0, 40, 60, 43, FAN, 3);
    fill(&mut w, 20, 20, 40, 30, SAND, 293.0);
    run(&mut w, 300);
    let (lo, _) = below(&w, SAND, 42);
    assert_eq!(lo, 0, "an up-blowing fan holds it up");
}

#[test]
fn a_one_way_valve_lets_gas_by_one_way() {
    for (dir, opens) in [(0u16, true), (2, false)] {
        let mut w = world(120, 60, |s| s.edges = Edges::Solid);
        fill_aux(&mut w, 59, 0, 61, 60, CHECK_VALVE, dir);
        run(&mut w, 1);
        for y in 0..60 {
            for x in 0..59 {
                let i = w.idx(x, y);
                w.gd[i] *= 1.5;
                w.pr[i] *= 1.5;
            }
        }
        run(&mut w, 120);
        let (l, r) = (w.pr[w.idx(30, 30)], w.pr[w.idx(90, 30)]);
        if opens {
            // (It may overshoot: the rush through carries on, and the valve
            // shuts on it.)
            assert!(r > 1.15 && l < 1.35, "pressure flows the way it points: {l} | {r}");
        } else {
            assert!(l - r > 0.3, "and not back: {l} | {r}");
        }
    }
    // Water poured on one pointing down falls through; on one pointing up
    // it stays.
    for (dir, through) in [(1u16, true), (3, false)] {
        let mut w = cup(CHECK_VALVE, dir, WATER, 293.0);
        run(&mut w, 300);
        let (lo, _) = below(&w, WATER, 42);
        assert_eq!(lo > 100, through, "water through a one-way valve pointing {dir}: {lo}");
    }
}
