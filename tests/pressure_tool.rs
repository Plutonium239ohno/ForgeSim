use forge_sim::mat::*;
use forge_sim::world::{Edges, Pen, Settings, World};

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

/// A sealed glass box, inside 20..40 × 20..40.
fn sealed(w: &mut World) {
    fill(w, 19, 19, 41, 41, GLASS, 293.0);
    fill(w, 20, 20, 40, 40, EMPTY, 293.0);
}

fn mean_p(w: &World, x0: usize, y0: usize, x1: usize, y1: usize) -> f32 {
    let mut s = 0.0;
    let mut n = 0.0;
    for y in y0..y1 {
        for x in x0..x1 {
            let i = w.idx(x, y);
            if w.gd[i] >= 0.0 {
                s += w.pr[i];
                n += 1.0;
            }
        }
    }
    s / n
}

/// Pump for `secs` at (x, y), `rate` atm/s.
fn pump(w: &mut World, x: f32, y: f32, rate: f32, secs: f32) {
    for _ in 0..(secs * 60.0) as usize {
        w.pressure_pen(x, y, Pen::round(4.0), rate, 1.0 / 60.0);
        w.step(1.0 / 60.0);
    }
}

#[test]
fn pumped_into_a_sealed_box_the_pressure_stays() {
    let mut w = world(60, 60);
    sealed(&mut w);
    run(&mut w, 30);
    pump(&mut w, 30.0, 30.0, 20.0, 1.0);
    run(&mut w, 60 * 3);
    let p = mean_p(&w, 20, 20, 40, 40);
    assert!(p > 1.5, "pressurised: {p:.2} atm");
    let before = p;
    run(&mut w, 60 * 3);
    let p = mean_p(&w, 20, 20, 40, 40);
    assert!((p - before).abs() < 0.1 * before, "holds: {before:.2} → {p:.2}");
    // And out again: below an atmosphere.
    pump(&mut w, 30.0, 30.0, -20.0, 2.0);
    run(&mut w, 60);
    let p = mean_p(&w, 20, 20, 40, 40);
    assert!(p < 0.9, "pumped down: {p:.2} atm");
}

#[test]
fn pumped_into_the_open_it_spreads_away() {
    let mut w = world(80, 80);
    pump(&mut w, 40.0, 40.0, 20.0, 0.5);
    run(&mut w, 60 * 3);
    let p = mean_p(&w, 35, 35, 45, 45);
    assert!(p < 1.1, "spread off: {p:.2} atm");
}

#[test]
fn water_under_pressure_stays_liquid_past_100_c() {
    let mut w = world(60, 60);
    sealed(&mut w);
    fill(&mut w, 20, 34, 40, 40, WATER, 293.0);
    run(&mut w, 30);
    pump(&mut w, 30.0, 25.0, 20.0, 1.0);
    // Heated to 120 °C: at ~2 atm or more, water boils above ~120 °C.
    for y in 34..40 {
        for x in 20..40 {
            let i = w.idx(x, y);
            w.t[i] = 393.0;
        }
    }
    run(&mut w, 30);
    let p = mean_p(&w, 20, 20, 40, 33);
    assert!(p > 2.0, "pressurised: {p:.2} atm");
    assert!(w.count(WATER) > 110, "still liquid: {} of 120", w.count(WATER));
}

#[test]
fn pumping_a_sealed_box_doesnt_freeze_its_gas() {
    // Gas was let in at the cell's own temperature, which the pumped gas
    // spreading out had cooled: a few seconds' pumping took it to ~70 K
    // mean, some cells to a few kelvin.
    let mut w = world(60, 60);
    w.settings.radiation = false;
    sealed(&mut w);
    run(&mut w, 10);
    pump(&mut w, 30.0, 30.0, 300.0, 2.0);
    run(&mut w, 30);
    let (mut g, mut h, mut lo) = (0.0f64, 0.0f64, f32::MAX);
    for y in 20..40 {
        for x in 20..40 {
            let i = w.idx(x, y);
            g += w.gd[i] as f64;
            h += (w.gd[i] * w.gt[i]) as f64;
            lo = lo.min(w.gt[i]);
        }
    }
    let mean = (h / g) as f32;
    assert!(mean > 270.0, "mean gas temperature {mean} K");
    assert!(lo > 150.0, "coldest cell {lo} K");
    assert!(mean_p(&w, 20, 20, 40, 40) > 10.0);
}
