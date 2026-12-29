//! Drawing tools: brush shapes and copying on layers.
use forge_sim::clip::{self, Clip, Region};
use forge_sim::mat::*;
use forge_sim::world::{Brush, Pen, Settings, Tip, World};

fn count(w: &World, m: Mat) -> usize {
    w.mat.iter().filter(|&&x| x == m).count()
}

#[test]
fn brush_shapes_and_radii() {
    let mut w = World::new(100, 100, Settings::default(), 1);
    let b = Brush::of(STONE);
    w.paint_pen(50.0, 50.0, Pen { tip: Tip::Square, rx: 10.0, ry: 4.0 }, &b);
    assert_eq!(count(&w, STONE), 20 * 8, "a 20 × 8 box");
    w.clear();
    w.paint_pen(50.0, 50.0, Pen { tip: Tip::Circle, rx: 10.0, ry: 10.0 }, &b);
    let n = count(&w, STONE) as f32;
    assert!((n - 314.0).abs() < 20.0, "a disc: {n}");
    w.clear();
    w.paint_pen(50.0, 50.0, Pen { tip: Tip::Triangle, rx: 10.0, ry: 10.0 }, &b);
    let n = count(&w, STONE) as f32;
    assert!((n - 200.0).abs() < 25.0, "a triangle, half its box: {n}");
    // Point up: narrow at the top, wide at the bottom.
    let row = |y: usize| (0..100).filter(|&x| w.mat[w.idx(x, y)] == STONE).count();
    assert!(row(42) < 5 && row(58) > 15, "{} {}", row(42), row(58));
}

#[test]
fn copy_and_paste_on_a_layer() {
    let mut w = World::new(60, 60, Settings::default(), 1);
    // Liquids go on layers too (on layer 1 here, out of the way).
    w.edit = 1;
    w.paint_rect((30.0, 30.0), (35.0, 35.0), &Brush::of(WATER));
    assert_eq!(w.layers[0].mat.iter().filter(|&&m| m == WATER).count(), 36);
    assert_eq!(count(&w, WATER), 0, "nothing in the world");
    w.edit = 2;
    w.paint_rect((10.0, 10.0), (19.0, 14.0), &Brush::of(COPPER));
    let r = clip::hug(&w, Region { x: 0, y: 0, w: 60, h: 60 }).unwrap();
    assert_eq!((r.w, r.h), (10, 5));
    let c = Clip::copy(&w, r);
    c.place(&mut w, 30, 40);
    assert_eq!(w.layers[1].mat.iter().filter(|&&m| m == COPPER).count(), 100);
    assert_eq!(count(&w, COPPER), 0, "nothing in the world");
    clip::clear(&mut w, r);
    assert_eq!(w.layers[1].mat.iter().filter(|&&m| m == COPPER).count(), 50);
    // Fill on the layer fills its empty space, not the world's.
    w.edit = 1;
    w.paint_rect((0.0, 0.0), (59.0, 0.0), &Brush::of(GLASS));
    w.fill(5, 5, &Brush::of(STONE));
    assert_eq!(w.layers[0].mat.iter().filter(|&&m| m == STONE).count(), 60 * 59 - 36, "round the water");
    assert_eq!(count(&w, STONE), 0);
}

#[test]
fn a_saves_start_reads_back_and_names_are_made_safe() {
    use forge_sim::save;
    use forge_sim::world::{Settings, World};
    let mut w = World::new(40, 30, Settings::default(), 1);
    let i = w.idx(5, 7);
    w.mat[i] = forge_sim::mat::SAND;
    w.t[i] = 1234.0;
    w.time = 61.5;
    let p = std::env::temp_dir().join(format!("forge-peek-{}.forge", std::process::id()));
    save::save(&w, &p).unwrap();
    assert!(!p.with_extension("part").exists(), "the file written aside is moved over");
    let k = save::peek(&p).unwrap();
    std::fs::remove_file(&p).ok();
    assert_eq!((k.w, k.h), (40, 30));
    assert_eq!(k.time, 61.5);
    assert_eq!(k.mat[i], forge_sim::mat::SAND);
    assert_eq!(k.t[i], 1234.0);
    assert_eq!(save::clean("  ../my/forge\n "), "-my-forge-");
    assert_eq!(save::clean(".hidden"), "hidden");
}

/// CO₂ (gases as flows) in a sealed glass box: the box's air.
fn box_of_co2() -> World {
    use forge_sim::gases::{self, s, Gas};
    let mut st = Settings::default();
    st.edges = forge_sim::world::Edges::Solid;
    let mut w = World::new(200, 120, st, 3);
    for y in 60..90 {
        for x in 20..50 {
            if x == 20 || x == 49 || y == 60 || y == 89 {
                let i = w.idx(x, y);
                w.set(i, GLASS, 293.0);
            }
        }
    }
    for _ in 0..30 {
        w.step(1.0 / 60.0);
    }
    for y in 61..89 {
        for x in 21..49 {
            let i = w.idx(x, y);
            gases::add(&mut w, i, Gas::S(s::CO2), 0.6, 293.0);
        }
    }
    for _ in 0..30 {
        w.step(1.0 / 60.0);
    }
    w
}

fn co2_in(w: &World, x0: usize, y0: usize, x1: usize, y1: usize) -> f32 {
    let mut a = 0.0;
    for y in y0..y1 {
        for x in x0..x1 {
            let i = w.idx(x, y);
            if w.gd[i] > 0.0 {
                a += w.gd[i] * w.sp.get(i, forge_sim::gases::s::CO2);
            }
        }
    }
    a
}

#[test]
fn moving_a_box_takes_the_gas_in_it_along() {
    use forge_sim::gases::{self, s, Gas};
    let mut w = box_of_co2();
    let before = gases::total(&w, Gas::S(s::CO2));
    assert!(before > 100.0, "CO₂ in the box: {before}");
    let r = Region { x: 20, y: 60, w: 30, h: 30 };
    let c = Clip::copy(&w, r);
    clip::clear(&mut w, r);
    c.place(&mut w, 120, 60);
    for _ in 0..60 {
        w.step(1.0 / 60.0);
    }
    let (old, new) = (co2_in(&w, 20, 60, 50, 90), co2_in(&w, 121, 61, 149, 89));
    assert!(old < 1e-3 * before, "none left behind: {old}");
    assert!((new - before).abs() < 1e-3 * before, "all in the box where it went: {new} of {before}");
}

#[test]
fn gases_as_particles_stay_cells_and_switching_back_folds_them() {
    use forge_sim::gases::{self, s, Gas};
    let mut w = box_of_co2();
    // To particles: the gases in the air go.
    w.set_gas_flow(false);
    assert_eq!(gases::total(&w, Gas::S(s::CO2)), 0.0);
    for y in 20..30 {
        for x in 60..80 {
            let i = w.idx(x, y);
            w.set(i, CO2, 293.0);
        }
    }
    for _ in 0..30 {
        w.step(1.0 / 60.0);
    }
    assert_eq!(count(&w, CO2), 200, "gas cells stay cells");
    assert_eq!(gases::total(&w, Gas::S(s::CO2)), 0.0, "and none in the air");
    // To flows: the cells into the air, as made.
    w.set_gas_flow(true);
    w.step(1.0 / 60.0);
    assert_eq!(count(&w, CO2), 0);
    assert!((gases::total(&w, Gas::S(s::CO2)) - 200.0).abs() < 1.0);
}

#[test]
fn the_gas_setting_is_saved() {
    let mut w = World::new(40, 30, Settings::default(), 1);
    w.set_gas_flow(false);
    let dir = std::env::temp_dir().join(format!("forge-gasflow-{}", std::process::id()));
    let p = dir.join("t.forge");
    forge_sim::save::save(&w, &p).unwrap();
    let back = forge_sim::save::load(&p, 1).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(!back.settings.gas_flow);
}
