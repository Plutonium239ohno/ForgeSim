//! Layers inside the world: their own physics, one shared air, heat where
//! they overlap, and ports and pump lines that carry things across.
use forge_sim::mat::*;
use forge_sim::world::{Brush, Edges, Settings, World};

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

/// Paint a box on a layer (0: the world), at a temperature.
fn put(w: &mut World, layer: u8, x0: usize, y0: usize, x1: usize, y1: usize, m: Mat, aux: u16, t: Option<f32>) {
    w.edit = layer;
    let b = Brush { mat: m, aux, replace: true, patchy: false, temp: t, fuel: 1.0, ore: 0 };
    w.paint_rect((x0 as f32, y0 as f32), (x1 as f32 - 1.0, y1 as f32 - 1.0), &b);
    w.edit = 0;
}

fn on(w: &World, layer: u8, m: Mat) -> usize {
    if layer == 0 { w.mat.iter().filter(|&&x| x == m).count() } else { w.layers[layer as usize - 1].mat.iter().filter(|&&x| x == m).count() }
}

#[test]
fn a_layer_has_its_own_falling_and_flowing() {
    let mut w = world(60, 60);
    put(&mut w, 1, 20, 5, 30, 10, SAND, 0, None);
    put(&mut w, 2, 30, 5, 40, 10, WATER, 0, None);
    run(&mut w, 200);
    let low = |l: &forge_sim::world::Layer, m: Mat| (0..60 * 60).filter(|&i| l.mat[i] == m).map(|i| i / 60).min().unwrap();
    assert!(low(&w.layers[0], SAND) > 45, "sand fell on layer 1");
    assert!(low(&w.layers[1], WATER) > 50, "water fell on layer 2");
    assert_eq!(on(&w, 1, SAND), 50);
    assert_eq!(on(&w, 0, SAND) + on(&w, 0, WATER), 0, "the world's untouched");
}

#[test]
fn heat_passes_between_layers_where_they_overlap() {
    // A crucible of copper inside a heater (the forge's coal, at its
    // hottest): it warms though nothing on its own layer touches it.
    let mut w = world(60, 60);
    // (Below copper's melting point: it stays put.)
    put(&mut w, 0, 10, 10, 50, 50, HEATER, 1100, Some(1100.0));
    put(&mut w, 1, 25, 25, 35, 35, COPPER, 0, Some(300.0));
    // And one off to the side, over nothing.
    put(&mut w, 1, 52, 25, 58, 35, COPPER, 0, Some(300.0));
    run(&mut w, 300);
    let l = &w.layers[0];
    let t_in = l.t[w.idx(30, 30)];
    let t_out = l.t[w.idx(55, 30)];
    assert!(t_in > 1000.0, "inside the heater: {t_in}");
    assert!(t_out < t_in - 200.0, "off to the side: {t_out}");
}

#[test]
fn a_layers_walls_shut_the_air() {
    let mut w = world(60, 60);
    put(&mut w, 1, 20, 20, 30, 30, STONE, 0, None);
    run(&mut w, 2);
    let i = w.idx(25, 25);
    assert_eq!(w.mat[i], EMPTY);
    assert!(!w.open_mask_at(i), "the air's shut out where layer 1 has a wall");
    assert!(w.open_mask_at(w.idx(40, 25)), "and open elsewhere");
}

#[test]
fn a_port_passes_things_to_another_layer() {
    let mut w = world(60, 60);
    // A port in a floor of brick on the world; sand poured on it falls
    // through to layer 2.
    put(&mut w, 0, 0, 40, 60, 41, BRICK, 0, None);
    put(&mut w, 0, 25, 40, 35, 41, PORT, 2, None);
    put(&mut w, 0, 26, 20, 34, 25, SAND, 0, None);
    run(&mut w, 300);
    assert!(on(&w, 2, SAND) >= 30, "through to layer 2: {}", on(&w, 2, SAND));
    assert_eq!(on(&w, 0, SAND) + on(&w, 2, SAND), 40, "none lost");
}

#[test]
fn pump_lines_that_cross_carry_on_across() {
    let mut w = world(80, 40);
    // Water in a tank on the world, a pump line out of it to the right;
    // where it crosses a line drawn on layer 1 going down, the water goes
    // on along that one and comes out on layer 1.
    put(&mut w, 0, 1, 9, 21, 32, BRICK, 0, None);
    put(&mut w, 0, 2, 10, 20, 31, WATER, 0, None);
    put(&mut w, 0, 20, 20, 40, 21, PUMP, 0, None);
    put(&mut w, 1, 39, 20, 40, 30, PUMP, 1, None);
    run(&mut w, 300);
    let l1 = on(&w, 1, WATER);
    assert!(l1 > 20, "pumped across to layer 1: {l1}");
}

#[test]
fn vapour_on_a_layer_joins_the_worlds_air() {
    let mut w = world(60, 60);
    put(&mut w, 1, 20, 30, 30, 35, STEAM, 0, Some(400.0));
    let n = on(&w, 1, STEAM);
    run(&mut w, 3);
    assert!(on(&w, 1, STEAM) < n / 4, "out of layer 1: {}", on(&w, 1, STEAM));
    // (In the world's air: as a share of it, counted in cells' worth.)
    assert!(w.count(STEAM) + on(&w, 0, WATER) > n / 2, "into the world: {} of {n}", w.count(STEAM));
}

#[test]
fn fire_on_a_layer_breathes_the_worlds_air() {
    let mut w = world(60, 60);
    put(&mut w, 1, 25, 40, 35, 50, CHARCOAL, 0, Some(1200.0));
    let o2 = |w: &World| (24..36).flat_map(|x| (38..52).map(move |y| (x, y))).map(|(x, y)| w.o2[w.idx(x, y)]).sum::<f32>();
    let before = o2(&w);
    run(&mut w, 60);
    assert!(o2(&w) < before * 0.98, "the charcoal on layer 1 took the world's oxygen: {} → {}", before, o2(&w));
}


#[test]
fn pumps_take_and_give_no_heat() {
    let mut w = world(60, 40);
    // A heater, then a wall of pumps, then stone: nothing reaches the stone.
    put(&mut w, 0, 10, 10, 20, 30, HEATER, 1500, Some(1500.0));
    put(&mut w, 0, 20, 10, 23, 30, PUMP, 3, None);
    put(&mut w, 0, 23, 10, 30, 30, STONE, 0, None);
    // And a pump on layer 1 behind the heater: it stays cold too.
    put(&mut w, 1, 12, 15, 18, 20, PUMP, 0, None);
    let amb = w.settings.ambient;
    run(&mut w, 300);
    let tp = w.t[w.idx(21, 20)];
    let ts = w.t[w.idx(24, 20)];
    let tl = w.layers[0].t[w.idx(15, 17)];
    assert!((tp - amb).abs() < 1.0, "pump: {tp}");
    assert!((tl - amb).abs() < 1.0, "pump on layer 1: {tl}");
    assert!(ts - amb < 30.0, "stone past the pumps (warmed only round them, through the air): {ts}");
}

#[test]
fn a_fan_on_a_layer_blows_the_worlds_air() {
    let mut w = world(80, 40);
    put(&mut w, 1, 30, 15, 33, 25, FAN, 0, None);
    run(&mut w, 60);
    let u: f32 = (36..46).flat_map(|x| (16..24).map(move |y| (x, y))).map(|(x, y)| w.u[w.idx(x, y)]).sum::<f32>() / 80.0;
    assert!(u > 1.0, "the air past it moves right: {u}");
}
