//! Moving solid objects: falling, resting, axles, gas pressure, engines.
use forge_sim::bodies::{self, v2};
use forge_sim::mat::*;
use forge_sim::world::{Edges, Settings, World};

fn world(w: usize, h: usize) -> World {
    let mut s = Settings::default();
    s.edges = Edges::Solid;
    World::new(w, h, s, 5)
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

fn cells(w: &World, x0: usize, y0: usize, x1: usize, y1: usize) -> Vec<usize> {
    let mut v = Vec::new();
    for y in y0..y1 {
        for x in x0..x1 {
            v.push(w.idx(x, y));
        }
    }
    v
}

fn count(w: &World, m: Mat) -> usize {
    w.mat.iter().filter(|&&x| x == m).count()
}

#[test]
fn a_block_falls_and_rests_on_the_floor_whole() {
    let mut w = world(80, 80);
    fill(&mut w, 0, 70, 80, 80, STONE, 293.0);
    fill(&mut w, 30, 10, 42, 18, IRON, 293.0);
    let id = {
        let c = cells(&w, 30, 10, 42, 18);
        bodies::make(&mut w, &c)
    }
    .unwrap();
    run(&mut w, 120);
    let b = w.bodies.get(id).unwrap();
    // Bottom of the block (8 high) on the floor top at y = 70.
    assert!(
        (b.pos.y - 66.0).abs() < 0.8,
        "rests on the floor: {:?}",
        b.pos
    );
    assert!(
        b.vel.len() < 1.0 && b.angle.abs() < 0.05,
        "at rest: {:?} {}",
        b.vel,
        b.angle
    );
    assert_eq!(count(&w, IRON), 96, "no cells lost or doubled");
    // Below it is still stone, above it still air.
    assert_eq!(w.mat[w.idx(36, 70)], STONE);
    assert_eq!(w.mat[w.idx(36, 60)], EMPTY);
}

#[test]
fn a_block_slides_off_an_edge_and_tips() {
    let mut w = world(80, 80);
    fill(&mut w, 0, 70, 80, 80, STONE, 293.0);
    fill(&mut w, 0, 40, 36, 44, STONE, 293.0);
    // Overhanging the ledge by two thirds: it tips off.
    fill(&mut w, 30, 30, 48, 40, WOOD, 293.0);
    let id = {
        let c = cells(&w, 30, 30, 48, 40);
        bodies::make(&mut w, &c)
    }
    .unwrap();
    // (How far it turned on the way: it may land flat again, a half turn
    // round.)
    let mut turned = 0.0f32;
    for _ in 0..240 {
        run(&mut w, 1);
        turned = turned.max(w.bodies.get(id).unwrap().angle.abs());
    }
    let b = w.bodies.get(id).unwrap();
    assert!(b.pos.y > 55.0, "fell past the ledge: {:?}", b.pos);
    assert!(turned > 0.3, "tipped over: {turned}");
}

#[test]
fn a_pendulum_swings_on_its_axle() {
    let mut w = world(80, 80);
    // A bar from (40, 10) out to the right, pinned at its left end.
    fill(&mut w, 40, 10, 70, 13, IRON, 293.0);
    let id = {
        let c = cells(&w, 40, 10, 70, 13);
        bodies::make(&mut w, &c)
    }
    .unwrap();
    assert_eq!(bodies::add_axle(&mut w, v2(41.5, 11.5), None), 1);
    let mut lowest: f32 = 0.0;
    let mut leftmost: f32 = 99.0;
    let mut max_dev: f32 = 0.0;
    for _ in 0..90 {
        run(&mut w, 1);
        let b = w.bodies.get(id).unwrap();
        lowest = lowest.max(b.pos.y);
        leftmost = leftmost.min(b.pos.x);
        let (pa, pb) = w.bodies.joint_points(&w.bodies.joints[0]).unwrap();
        max_dev = max_dev.max(pa.sub(pb).len());
    }
    // Its centre of mass hangs 13.5 cells below the pin at the bottom.
    assert!(lowest > 24.0, "swung down: {lowest}");
    assert!(leftmost < 34.0, "and up the other side: {leftmost}");
    assert!(max_dev < 0.5, "stayed on its axle: {max_dev}");
}

#[test]
fn hot_gas_in_a_sealed_cylinder_pushes_the_piston() {
    let mut w = world(60, 90);
    // A cylinder: walls x 20..22 and 38..40, closed at the bottom (y 80).
    fill(&mut w, 20, 30, 22, 82, IRON, 293.0);
    fill(&mut w, 38, 30, 40, 82, IRON, 293.0);
    fill(&mut w, 20, 80, 40, 82, IRON, 293.0);
    // Piston (16 wide) at y 50..56.
    fill(&mut w, 22, 50, 38, 56, IRON, 293.0);
    let id = {
        let c = cells(&w, 22, 50, 38, 56);
        bodies::make(&mut w, &c)
    }
    .unwrap();
    run(&mut w, 20);
    // Settled a little (it compresses the air under it by its weight; it
    // bobs on it, so on average).
    let i = w.idx(30, 70);
    let mut p0 = 0.0;
    for _ in 0..10 {
        run(&mut w, 1);
        assert!(w.sealed[i]);
        p0 += w.pr[i] / 10.0;
    }
    let y0 = w.bodies.get(id).unwrap().pos.y;
    assert!(p0 > 1.0 && p0 < 1.2, "sealed, slightly squeezed: {p0}");
    // Heat the gas under it.
    for y in 57..80 {
        for x in 22..38 {
            let i = w.idx(x, y);
            if w.mat[i] == EMPTY {
                w.gt[i] = 900.0;
                w.t[i] = 900.0;
            }
        }
    }
    // (Gas at 900 K is at three atmospheres: it fires the piston clean out
    // of the cylinder; how high it went.)
    let mut y1 = y0;
    for _ in 0..30 {
        run(&mut w, 1);
        y1 = y1.min(w.bodies.get(id).unwrap().pos.y);
    }
    assert!(y1 < y0 - 8.0, "piston driven up: {y0} -> {y1}");
}

#[test]
fn bodies_survive_undo_and_resize() {
    let mut w = world(60, 60);
    fill(&mut w, 0, 50, 60, 60, STONE, 293.0);
    fill(&mut w, 20, 10, 30, 20, IRON, 293.0);
    let id = {
        let c = cells(&w, 20, 10, 30, 20);
        bodies::make(&mut w, &c)
    }
    .unwrap();
    let snap = w.snapshot();
    run(&mut w, 60);
    assert!(w.restore(&snap));
    assert!((w.bodies.get(id).unwrap().pos.y - 15.0).abs() < 0.01);
    let mut w2 = w.resized(70, 80);
    run(&mut w2, 120);
    let b = w2.bodies.get(id).unwrap();
    assert!(
        (b.pos.y - 65.0).abs() < 1.0,
        "fell to the floor of the bigger world: {:?}",
        b.pos
    );
    assert_eq!(count(&w2, IRON), 100);
}

#[test]
fn alcohol_boils_and_its_vapour_burns() {
    let mut w = world(40, 40);
    fill(&mut w, 0, 36, 40, 40, STONE, 293.0);
    fill(&mut w, 10, 33, 30, 36, HEATER, 293.0);
    for i in 0..w.mat.len() {
        if w.mat[i] == HEATER {
            w.aux[i] = 500;
        }
    }
    // (A pan: walls either side, so it stays on the heater.)
    fill(&mut w, 9, 28, 10, 36, STONE, 293.0);
    fill(&mut w, 30, 28, 31, 36, STONE, 293.0);
    fill(&mut w, 10, 30, 30, 33, ALCOHOL, 348.0);
    let mut vap = 0;
    for _ in 0..600 {
        run(&mut w, 1);
        vap = vap.max(count(&w, ALCOHOL_VAPOUR));
    }
    assert!(vap > 5, "boiled: {vap}");
    let mut w = world(40, 40);
    // A mixture with air (one cell in six is vapour), lit in the middle.
    for y in 20..30 {
        for x in 5..35 {
            if x % 3 == 0 && y % 2 == 0 {
                let i = w.idx(x, y);
                w.set(i, ALCOHOL_VAPOUR, 293.0);
            }
        }
    }
    let before = count(&w, ALCOHOL_VAPOUR);
    fill(&mut w, 18, 25, 21, 28, FIRE, 1200.0);
    run(&mut w, 180);
    let after = count(&w, ALCOHOL_VAPOUR);
    assert!(after * 3 < before, "burnt: {before} -> {after}");
}

/// The engine scene runs on its own (fuel, spark, fan); without fuel or
/// its blower it only coasts down.
#[test]
fn engine_runs_on_fuel_and_stalls_without() {
    use forge_sim::scenes;
    let run = |fuel: bool| {
        // (Seed 2. Combustion is chaotic: over seeds 2 to 6 it runs at
        // 18 to 28 rad/s, 23 on average, misfiring now and then on the
        // burnt gas left in the cylinder.)
        let mut w = World::new(778, 450, Settings::default(), 2);
        w.clear();
        for y in 444..450 {
            for x in 0..778 {
                let i = w.idx(x, y);
                w.set(i, STONE, 293.0);
            }
        }
        let e = scenes::engine(&mut w, 389, 444).unwrap();
        if !fuel {
            for i in 0..w.mat.len() {
                if w.mat[i] == ALCOHOL_VAPOUR {
                    w.clear_cell(i);
                } else if w.mat[i] == SPAWNER {
                    w.set(i, IRON, 293.0);
                } else if w.mat[i] == FAN {
                    // No blower either: nothing to drive it.
                    w.clear_cell(i);
                }
            }
        }
        let mut speeds = Vec::new();
        let mut coldest = f32::MAX;
        for s in 0..600 {
            w.step(1.0 / 60.0);
            if s >= 480 {
                speeds.push(w.bodies.get(e.flywheel).unwrap().omega);
            }
            coldest = coldest.min(w.gt[e.chamber]);
        }
        (speeds.iter().sum::<f32>() / speeds.len() as f32, coldest)
    };
    let (fuelled, _) = run(true);
    let (dry, coldest) = run(false);
    // The air it pumps in and out cools as it expands, but no colder than
    // it was warmed squeezing it and pushing it out: it stays about room
    // temperature. (Pushed out without the atmosphere's share of the
    // piston's work, it came to 265 K.)
    assert!(coldest > 285.0, "the cylinder stays warm without fuel: {coldest} K");
    // It starts at 25 rad/s, and runs on at about that.
    assert!(fuelled > 20.0, "with fuel it keeps going: {fuelled} rad/s");
    // Without, it only coasts down from its start (25 rad/s): no power
    // from nowhere.
    assert!(dry < 23.5, "without, it slows: {dry} rad/s");
    // (Combustion is chaotic: the margin varies from run to run with the
    // least change anywhere.)
    assert!(fuelled > dry + 4.0, "fuel makes the difference: {fuelled} vs {dry}");
}

/// Moving objects and axles are saved and loaded, and go on moving.
#[test]
fn bodies_save_and_load() {
    use forge_sim::scenes;
    let mut w = World::new(778, 450, Settings::default(), 1);
    w.clear();
    for y in 444..450 {
        for x in 0..778 {
            let i = w.idx(x, y);
            w.set(i, STONE, 293.0);
        }
    }
    let e = scenes::engine(&mut w, 389, 444).unwrap();
    run(&mut w, 30);
    let p = std::env::temp_dir().join(format!("forge-bodies-{}.forge", std::process::id()));
    forge_sim::save::save(&w, &p).unwrap();
    let mut v = forge_sim::save::load(&p, 1).unwrap();
    std::fs::remove_file(&p).ok();
    assert_eq!(v.bodies.list.len(), 3);
    assert_eq!(v.bodies.joints.len(), 3);
    assert_eq!(v.body, w.body);
    assert!(v.bodies.get(e.piston).unwrap().upright);
    let spin = v.bodies.get(e.flywheel).unwrap().omega;
    assert!((spin - w.bodies.get(e.flywheel).unwrap().omega).abs() < 1e-3);
    // (It keeps turning, from where it was: the save kept its state.)
    run(&mut v, 60);
    assert!(v.bodies.get(e.flywheel).unwrap().omega > 5.0, "still turning: {}", v.bodies.get(e.flywheel).unwrap().omega);
}

#[test]
fn a_click_picks_up_the_piece_and_dragging_pulls_it() {
    let mut w = world(80, 80);
    fill(&mut w, 0, 70, 80, 80, STONE, 293.0);
    // An iron block sitting on the stone floor: the piece is the iron only.
    fill(&mut w, 30, 60, 40, 70, IRON, 293.0);
    let c = bodies::piece(&w, w.idx(35, 65)).unwrap();
    assert_eq!(c.len(), 100);
    // The floor runs to the edge: it can't be picked up.
    assert!(bodies::piece(&w, w.idx(5, 75)).is_err());
    let id = bodies::make(&mut w, &c).unwrap();
    assert!(bodies::piece(&w, w.idx(35, 65)).is_err(), "already moving");
    // Hold its top corner and carry it up and across, turned a quarter.
    let b = w.bodies.get(id).unwrap();
    let at = b.to_local(v2(30.5, 60.5));
    let to = v2(20.0, 30.0);
    w.bodies.grab = Some(bodies::Grab { id, at, to, angle: std::f32::consts::FRAC_PI_2 });
    run(&mut w, 60);
    let b = w.bodies.get(id).unwrap();
    assert!(b.to_world(at).sub(to).len() < 0.3, "held point is at the mouse: {:?}", b.to_world(at));
    assert!((b.angle - std::f32::consts::FRAC_PI_2).abs() < 0.02, "turned: {}", b.angle);
    assert_eq!(count(&w, IRON), 100, "carried whole");
    // Carried into the floor: it stays on top of it.
    w.bodies.grab.as_mut().unwrap().to = v2(20.0, 75.0);
    run(&mut w, 60);
    let b = w.bodies.get(id).unwrap();
    assert!(b.stamped.iter().all(|&(i, _)| (i as usize) / 80 < 70), "kept out of the floor");
    // Paused: only the held body moves.
    w.bodies.grab.as_mut().unwrap().to = v2(50.0, 30.0);
    for _ in 0..60 {
        bodies::step_held(&mut w, 1.0 / 60.0);
    }
    let b = w.bodies.get(id).unwrap();
    assert!(b.to_world(at).sub(v2(50.0, 30.0)).len() < 0.3, "carried while paused: {:?}", b.to_world(at));
    // Let go: it falls back down.
    w.bodies.grab = None;
    run(&mut w, 180);
    let b = w.bodies.get(id).unwrap();
    assert!(b.pos.y > 55.0, "fell when let go: {:?}", b.pos);
}

#[test]
fn dragging_a_pinned_bar_turns_it_on_its_axle() {
    let mut w = world(80, 80);
    fill(&mut w, 40, 10, 70, 13, IRON, 293.0);
    let id = {
        let c = cells(&w, 40, 10, 70, 13);
        bodies::make(&mut w, &c)
    }
    .unwrap();
    assert_eq!(bodies::add_axle(&mut w, v2(41.5, 11.5), None), 1);
    // Hold its far end and pull it straight down below the pin.
    let b = w.bodies.get(id).unwrap();
    let at = b.to_local(v2(68.5, 11.5));
    w.bodies.grab = Some(bodies::Grab { id, at, to: v2(41.5, 50.0), angle: 0.0 });
    run(&mut w, 120);
    let b = w.bodies.get(id).unwrap();
    let q = b.to_world(at);
    let (pa, pb) = w.bodies.joint_points(&w.bodies.joints[0]).unwrap();
    assert!(pa.sub(pb).len() < 0.5, "stayed on its axle");
    assert!((q.x - 41.5).abs() < 1.5 && q.y > 36.0, "hangs towards the mouse: {q:?}");
}

/// Paint a box on a layer (through the brush, as the user would).
fn fill_on(w: &mut World, layer: u8, x0: usize, y0: usize, x1: usize, y1: usize, m: Mat) {
    let e = w.edit;
    w.edit = layer;
    let b = forge_sim::world::Brush::of(m);
    w.paint_rect((x0 as f32, y0 as f32), ((x1 - 1) as f32, (y1 - 1) as f32), &b);
    w.edit = e;
}

#[test]
fn layers_dont_touch() {
    let mut w = world(80, 80);
    // A world floor half way down, and a layer-1 floor at the bottom.
    fill(&mut w, 0, 40, 80, 44, STONE, 293.0);
    fill_on(&mut w, 1, 0, 70, 80, 80, GLASS);
    assert_eq!(count(&w, GLASS), 0, "the layer's cells aren't in the world");
    // A block on layer 1 above the world floor falls through it.
    fill_on(&mut w, 1, 30, 10, 42, 18, IRON);
    w.edit = 1;
    let c = bodies::piece(&w, w.idx(35, 12)).unwrap();
    let id = bodies::make(&mut w, &c).unwrap();
    w.edit = 0;
    assert_eq!(w.bodies.get(id).unwrap().layer, 1);
    run(&mut w, 200);
    let b = w.bodies.get(id).unwrap();
    assert!((b.pos.y - 66.0).abs() < 0.8, "fell through the world floor onto its own: {:?}", b.pos);
    assert_eq!(count(&w, STONE), 320, "world floor untouched");
    assert_eq!(count(&w, IRON), 0, "nothing of it in the world");
}

#[test]
fn a_rod_on_one_layer_turns_with_a_wheel_on_another() {
    let mut w = world(120, 120);
    // A steel wheel on layer 2, centre (60, 60), radius 20, motor driven.
    let e = w.edit;
    w.edit = 2;
    let b = forge_sim::world::Brush::of(GLASS);
    w.paint(60.0, 60.0, 20.0, false, &b);
    let c = bodies::piece(&w, w.idx(60, 60)).unwrap();
    let wheel = bodies::make(&mut w, &c).unwrap();
    assert_eq!(bodies::add_axle(&mut w, v2(60.0, 60.0), Some(6.0)), 1);
    // A rod on layer 1 lying right across it, pinned to it near its rim.
    w.edit = 1;
    fill_on(&mut w, 1, 74, 58, 110, 62, ALUMINIUM);
    let c = bodies::piece(&w, w.idx(80, 60)).unwrap();
    let rod = bodies::make(&mut w, &c).unwrap();
    assert_eq!(bodies::add_axle(&mut w, v2(76.0, 60.0), None), 2, "joins the rod to the wheel");
    w.edit = e;
    let mut worst: f32 = 0.0;
    for _ in 0..240 {
        run(&mut w, 1);
        for j in &w.bodies.joints {
            let (pa, pb) = w.bodies.joint_points(j).unwrap();
            worst = worst.max(pa.sub(pb).len());
        }
    }
    let wb = w.bodies.get(wheel).unwrap();
    assert!(wb.omega > 4.0, "the wheel turns freely: {}", wb.omega);
    assert!(worst < 0.3, "pins hold: {worst}");
    assert!(w.bodies.get(rod).is_some());
}

#[test]
fn layers_save_and_undo() {
    let mut w = world(60, 60);
    fill_on(&mut w, 3, 10, 10, 20, 20, COPPER);
    w.edit = 3;
    let c = bodies::piece(&w, w.idx(15, 15)).unwrap();
    bodies::make(&mut w, &c).unwrap();
    w.edit = 0;
    let p = std::env::temp_dir().join(format!("forge-layers-{}.forge", std::process::id()));
    forge_sim::save::save(&w, &p).unwrap();
    let v = forge_sim::save::load(&p, 1).unwrap();
    std::fs::remove_file(&p).ok();
    assert_eq!(v.layers[2].mat.iter().filter(|&&m| m == COPPER).count(), 100);
    assert_eq!(v.bodies.list[0].layer, 3);
    assert_eq!(v.bodies.list[0].stamped.len(), 100);
    let s = w.snapshot();
    w.clear();
    assert!(w.restore(&s));
    assert_eq!(w.layers[2].mat.iter().filter(|&&m| m == COPPER).count(), 100);
    assert_eq!(w.bodies.list[0].stamped.len(), 100);
}

/// A piston in a tube, fitting it: (case) water shut in under it, a
/// cushion of air under it, or on a 45° line in a staircase channel.
fn tube_piston(w: &mut World, x0: usize, x1: usize, y0: usize, th: usize) -> u16 {
    fill(w, x0, y0, x1, y0 + th, IRON, 293.0);
    let id = bodies::make(w, &cells(w, x0, y0, x1, y0 + th)).unwrap();
    w.bodies.list.iter_mut().find(|b| b.id == id).unwrap().upright = true;
    id
}

#[test]
fn a_piston_settles_on_air_and_rests_on_water() {
    // On air shut in under it: it sinks a little, bobs, and is still.
    let mut w = world(120, 120);
    fill(&mut w, 0, 110, 120, 120, STONE, 293.0);
    fill(&mut w, 38, 20, 40, 110, STONE, 293.0);
    fill(&mut w, 60, 20, 62, 110, STONE, 293.0);
    let id = tube_piston(&mut w, 40, 60, 50, 5);
    run(&mut w, 120);
    let b = w.bodies.get(id).unwrap();
    assert!(b.vel.len() < 0.5, "settled: {:?}", b.vel);
    assert!(b.pos.y > 52.6 && b.pos.y < 54.0, "on its cushion: {}", b.pos.y);
    // On water shut in under it: it can't push through it.
    let mut w = world(120, 120);
    fill(&mut w, 0, 110, 120, 120, STONE, 293.0);
    fill(&mut w, 38, 10, 40, 110, STONE, 293.0);
    fill(&mut w, 60, 10, 62, 110, STONE, 293.0);
    fill(&mut w, 40, 14, 60, 110, WATER, 293.0);
    let id = tube_piston(&mut w, 40, 60, 12, 2);
    let water = count(&w, WATER);
    run(&mut w, 120);
    let b = w.bodies.get(id).unwrap();
    assert!(b.pos.y < 14.0, "it rests on the water: {}", b.pos.y);
    let below = (0..w.mat.len()).filter(|&i| i / 120 >= 14 && w.mat[i] == WATER).count();
    assert_eq!(below, water, "and none of it got past");
}

#[test]
fn a_piston_slides_in_a_slanted_channel_it_fits() {
    let mut w = world(120, 120);
    fill(&mut w, 0, 110, 120, 120, STONE, 293.0);
    // Walls along y = x ± 5, ± 6: a staircase each side.
    for x in 10..90usize {
        for d in [-6i32, -5, 5, 6] {
            let y = x as i32 + d;
            if (0..110).contains(&y) {
                let i = w.idx(x, y as usize);
                w.set(i, STONE, 293.0);
            }
        }
    }
    let mut c = Vec::new();
    for y in 20..30usize {
        for x in 20..30usize {
            if (y as i32 - x as i32).abs() <= 4 {
                let i = w.idx(x, y);
                w.set(i, IRON, 293.0);
                c.push(i);
            }
        }
    }
    let id = bodies::make(&mut w, &c).unwrap();
    let b = w.bodies.list.iter_mut().find(|b| b.id == id).unwrap();
    b.upright = true;
    b.slide = std::f32::consts::FRAC_PI_4;
    run(&mut w, 60);
    let b = w.bodies.get(id).unwrap();
    assert!(b.pos.y > 100.0, "slid all the way down without catching on the steps: {:?}", b.pos);
}

/// No energy from nowhere, ported: the demo engine with nothing to drive
/// it, in a closed box, its ports opening and closing and its charge
/// squeezed small at the top of each stroke, set turning fast, only ever
/// slows down.
#[test]
fn a_ported_engine_with_nothing_in_it_only_slows_down() {
    use forge_sim::scenes;
    let mut w = World::new(778, 450, Settings { edges: Edges::Solid, ..Settings::default() }, 1);
    w.clear();
    for y in 444..450 {
        for x in 0..778 {
            let i = w.idx(x, y);
            w.set(i, STONE, 293.0);
        }
    }
    let e = scenes::engine(&mut w, 389, 444).unwrap();
    for i in 0..w.mat.len() {
        match w.mat[i] {
            ALCOHOL_VAPOUR | FAN => w.clear_cell(i),
            SPAWNER | SPARK => w.set(i, IRON, 293.0),
            _ => {}
        }
    }
    w.bodies.list.iter_mut().find(|b| b.id == e.flywheel).unwrap().omega = 200.0;
    w.step(1.0 / 60.0);
    let ke = |w: &World| -> f32 {
        w.bodies.list.iter().map(|b| 0.5 * b.mass * (b.vel.len() * 0.005).powi(2) + 0.5 * b.inertia * (0.005f32 * b.omega).powi(2)).sum()
    };
    let start = ke(&w);
    let mut most = start;
    for _ in 0..360 {
        w.step(1.0 / 60.0);
        most = most.max(ke(&w));
    }
    let end = ke(&w);
    assert!(most < start * 1.05, "energy from nowhere: {start} J -> at most {most} J");
    assert!(end < start * 0.8, "it slows down: {start} J -> {end} J");
}

/// No energy from nowhere: an engine with nothing to drive it (no fuel,
/// fan or spark) and a vent in its head, set turning, only ever slows
/// down; and the air round its piston doesn't heat up as it moves.
#[test]
fn an_unfuelled_engine_only_slows_down() {
    use forge_sim::scenes;
    let mut w = World::new(778, 450, Settings::default(), 1);
    w.clear();
    for y in 444..450 {
        for x in 0..778 {
            let i = w.idx(x, y);
            w.set(i, STONE, 293.0);
        }
    }
    let e = scenes::engine(&mut w, 389, 444).unwrap();
    for i in 0..w.mat.len() {
        match w.mat[i] {
            ALCOHOL_VAPOUR | FAN => w.clear_cell(i),
            SPAWNER | SPARK => w.set(i, IRON, 293.0),
            _ => {}
        }
    }
    // A vent 5 wide through the head: never sealed, the piston pumps the
    // open air.
    let (cx, cy) = (e.chamber % w.w, e.chamber / w.w);
    for y in cy - 20..cy {
        for x in cx - 2..cx + 3 {
            let i = w.idx(x, y);
            if w.body[i] == 0 && w.mat[i] != EMPTY {
                w.clear_cell(i);
            }
        }
    }
    // Fast (its piston near 1000 cells/s, far past the slowed sound).
    w.bodies.list.iter_mut().find(|b| b.id == e.flywheel).unwrap().omega = 80.0;
    w.step(1.0 / 60.0);
    let ke = |w: &World| -> f32 {
        w.bodies.list.iter().map(|b| 0.5 * b.mass * (b.vel.len() * 0.005).powi(2) + 0.5 * b.inertia * (0.005f32 * b.omega).powi(2)).sum()
    };
    let start = ke(&w);
    let (mut most, mut hottest) = (start, 0.0f32);
    for _ in 0..300 {
        w.step(1.0 / 60.0);
        most = most.max(ke(&w));
        for i in 0..w.mat.len() {
            if w.mat[i] == EMPTY && w.body[i] == 0 {
                hottest = hottest.max(w.gt[i]);
            }
        }
    }
    assert!(most < start * 1.05, "energy from nowhere: {start} J -> at most {most} J");
    // (Squeezed under the vent, some of it warms a few hundred K.)
    assert!(hottest < 900.0, "the gas it pumps doesn't overheat: {hottest} K");
}

/// A cylinder closed at the top, notches in its walls, a piston narrower
/// than the bore but for its top and bottom rows (a gap down each side):
/// drawn down hard and let spring back, the gas shut in above it neither
/// grows (no gas from nowhere as the piston passes the notches) nor comes
/// back hotter than it went (it cools drawn down, warms squeezed again).
#[test]
fn a_cylinder_drawn_down_keeps_its_gas() {
    let mut w = world(100, 150);
    fill(&mut w, 30, 20, 33, 140, IRON, 293.0);
    fill(&mut w, 64, 20, 67, 140, IRON, 293.0);
    fill(&mut w, 30, 17, 67, 20, IRON, 293.0);
    for y in (22..140).step_by(3) {
        for x in [32, 64] {
            let i = w.idx(x, y);
            w.clear_cell(i);
        }
    }
    fill(&mut w, 33, 50, 64, 54, IRON, 293.0);
    fill(&mut w, 34, 54, 63, 74, IRON, 293.0);
    fill(&mut w, 33, 74, 64, 78, IRON, 293.0);
    let mut piece = cells(&w, 33, 50, 64, 54);
    piece.extend(cells(&w, 34, 54, 63, 74));
    piece.extend(cells(&w, 33, 74, 64, 78));
    let id = bodies::make(&mut w, &piece).unwrap();
    w.bodies.list.iter_mut().find(|b| b.id == id).unwrap().upright = true;
    // The gas above the piston: down to its top (where the middle column
    // stops being gas), the notches in the walls counted.
    let above = |w: &World| -> (f64, f64, f32) {
        let top = (20..140).find(|&y| w.gd[w.idx(48, y)] < 0.0).unwrap_or(140) as f32;
        let (mut m, mut e) = (0.0f64, 0.0f64);
        for y in 20..top as usize {
            for x in 32..65 {
                let i = w.idx(x, y);
                if w.gd[i] > 0.0 {
                    m += w.gd[i] as f64;
                    e += (w.gd[i] * w.gt[i]) as f64;
                }
            }
        }
        (m, e / m.max(1e-9), top)
    };
    run(&mut w, 30);
    // Let it hang, then yank it down.
    let (m0, t0, top0) = above(&w);
    w.bodies.list.iter_mut().find(|b| b.id == id).unwrap().vel.y = 450.0;
    let (mut most, mut coldest, mut back) = (m0, t0, None);
    for k in 0..180 {
        run(&mut w, 1);
        let (m, t, top) = above(&w);
        most = most.max(m);
        coldest = coldest.min(t);
        if k > 5 && back.is_none() && top <= top0 + 0.5 {
            back = Some(t);
        }
    }
    assert!(most < m0 * 1.05, "gas from nowhere: {m0:.0} -> up to {most:.0}");
    assert!(coldest < t0 - 15.0, "drawn down, it cools: {t0:.0} K -> {coldest:.0} K");
    let back = back.expect("it springs back up");
    assert!(back < t0 + 8.0, "back where it was, no hotter: {t0:.0} K -> {back:.0} K");
}

/// A piston with liquid lying on its crown (fuel poured on it) still
/// squeezes the gas above as a sealed charge, warming it as much as a bare
/// one does: not taken for open air (squeezed without warming, let out
/// cooling: colder every stroke). And no wisp of gas comes out wildly hot.
#[test]
fn a_piston_under_a_puddle_still_squeezes_its_charge() {
    let squeeze = |puddle: bool| -> (f32, f32, usize) {
        let mut w = world(100, 150);
        fill(&mut w, 30, 70, 33, 140, IRON, 293.0);
        fill(&mut w, 64, 70, 67, 140, IRON, 293.0);
        fill(&mut w, 30, 67, 67, 70, IRON, 293.0);
        fill(&mut w, 33, 100, 64, 130, IRON, 293.0);
        let piece = cells(&w, 33, 100, 64, 130);
        let id = bodies::make(&mut w, &piece).unwrap();
        w.bodies.list.iter_mut().find(|b| b.id == id).unwrap().upright = true;
        if puddle {
            fill(&mut w, 33, 96, 64, 100, DIESEL, 293.0);
        }
        run(&mut w, 5);
        w.bodies.list.iter_mut().find(|b| b.id == id).unwrap().vel.y = -400.0;
        let charge = |w: &World| -> (f32, f32, usize) {
            let (mut m, mut e, mut hottest, mut sealed) = (0.0f64, 0.0f64, 0.0f32, 0);
            for y in 70..140 {
                for x in 33..64 {
                    let i = w.idx(x, y);
                    if w.mat[i] == EMPTY && w.gd[i] > 0.0 {
                        m += w.gd[i] as f64;
                        e += (w.gd[i] * w.gt[i]) as f64;
                        hottest = hottest.max(w.gt[i]);
                        sealed += w.sealed[i] as usize;
                    }
                }
            }
            ((e / m.max(1e-9)) as f32, hottest, sealed)
        };
        let (t0, _, _) = charge(&w);
        let (mut warmest, mut hottest, mut sealed) = (t0, 0.0f32, 0);
        for _ in 0..40 {
            run(&mut w, 1);
            let (t, h, s) = charge(&w);
            warmest = warmest.max(t);
            hottest = hottest.max(h);
            sealed = sealed.max(s);
        }
        (warmest - t0, hottest, sealed)
    };
    let (dry, _, _) = squeeze(false);
    let (wet, hottest, sealed) = squeeze(true);
    assert!(dry > 10.0, "a bare piston warms its charge: +{dry:.0} K");
    assert!(sealed > 0, "the charge above the puddle is shut in");
    assert!(wet > 0.6 * dry, "under a puddle as well: +{wet:.0} K (bare: +{dry:.0} K)");
    assert!(hottest < 2000.0, "no cell of it wildly hot: {hottest:.0} K");
}

/// A horizontal piston in a tube shut at both ends, the charge on one side
/// squeezed to twice the other's pressure: saved and loaded, the charge
/// keeps its pressure (rebuilt at one atmosphere, the piston leapt).
#[test]
fn a_squeezed_charge_keeps_its_pressure_through_a_save() {
    let mut w = world(120, 60);
    fill(&mut w, 5, 17, 115, 20, IRON, 293.0);
    fill(&mut w, 5, 40, 115, 43, IRON, 293.0);
    fill(&mut w, 5, 20, 8, 40, IRON, 293.0);
    fill(&mut w, 112, 20, 115, 40, IRON, 293.0);
    fill(&mut w, 55, 20, 62, 40, IRON, 293.0);
    let piece = cells(&w, 55, 20, 62, 40);
    let id = bodies::make(&mut w, &piece).unwrap();
    {
        let b = w.bodies.list.iter_mut().find(|b| b.id == id).unwrap();
        b.upright = true;
        b.slide = std::f32::consts::FRAC_PI_2;
    }
    run(&mut w, 5);
    for y in 20..40 {
        for x in 8..55 {
            let i = w.idx(x, y);
            w.gd[i] *= 2.0;
            w.pr[i] *= 2.0;
        }
    }
    run(&mut w, 1);
    let p_left = |w: &World| -> f32 {
        let px = w.bodies.list[0].pos.x as usize;
        let (mut s, mut n) = (0.0, 0.0);
        for y in 21..39 {
            for x in 9..px - 5 {
                let i = w.idx(x, y);
                if w.body[i] == 0 && w.mat[i] == EMPTY {
                    s += w.pr[i];
                    n += 1.0;
                }
            }
        }
        s / n
    };
    let before = p_left(&w);
    assert!(before > 1.2, "the left charge is squeezed: {before:.2} atm");
    let path = std::env::temp_dir().join(format!("forge-charge-{}.forge", std::process::id()));
    forge_sim::save::save(&w, &path).unwrap();
    let mut v = forge_sim::save::load(&path, 1).unwrap();
    std::fs::remove_file(&path).ok();
    // (Both a step on: the piston is still giving way.)
    for _ in 0..3 {
        run(&mut w, 1);
        run(&mut v, 1);
        let (kept, after) = (p_left(&w), p_left(&v));
        assert!((after - kept).abs() < 0.03 * kept, "{kept:.2} atm unsaved, {after:.2} saved and loaded");
    }
}

/// A piston in a tube open at one end, pushed along by the charge behind it
/// as a heater warms that: the air it drives out of the open end keeps the
/// room's warmth (or a little more, squeezed as it goes). Without the
/// atmosphere's share of the piston's work it cooled as it left, the air
/// ahead of the piston down to near freezing.
#[test]
fn air_a_piston_drives_out_of_a_tube_is_not_chilled() {
    let mut w = world(220, 120);
    fill(&mut w, 7, 57, 193, 60, IRON, 293.0);
    fill(&mut w, 7, 90, 193, 93, IRON, 293.0);
    fill(&mut w, 7, 60, 10, 90, IRON, 293.0);
    fill(&mut w, 95, 60, 105, 90, IRON, 293.0);
    let piece = cells(&w, 95, 60, 105, 90);
    let id = bodies::make(&mut w, &piece).unwrap();
    {
        let b = w.bodies.list.iter_mut().find(|b| b.id == id).unwrap();
        b.upright = true;
        b.slide = std::f32::consts::FRAC_PI_2;
    }
    run(&mut w, 30);
    for y in 60..90 {
        for x in 10..12 {
            let i = w.idx(x, y);
            w.set(i, HEATER, 1200.0);
            w.aux[i] = 1200;
        }
    }
    let x0 = w.bodies.list[0].pos.x;
    let (mut coldest, mut sum, mut n) = (1e9f32, 0.0f32, 0.0f32);
    for s in 0..600 {
        run(&mut w, 1);
        if s % 30 == 29 && s > 200 {
            let px = w.bodies.list[0].pos.x as usize;
            let (mut g, mut e) = (0.0f64, 0.0f64);
            for y in 60..90 {
                for x in px + 5..190 {
                    let i = w.idx(x, y);
                    if w.body[i] == 0 && w.mat[i] == EMPTY && w.gd[i] > 0.0 {
                        g += w.gd[i] as f64;
                        e += (w.gd[i] * w.gt[i]) as f64;
                    }
                }
            }
            let t = (e / g) as f32;
            coldest = coldest.min(t);
            sum += t;
            n += 1.0;
        }
    }
    let moved = w.bodies.list[0].pos.x - x0;
    assert!(moved > 10.0, "the piston was driven along: {moved:.0} cells");
    assert!(coldest > 288.0, "the air ahead of it: {:.0} °C at coldest (mean {:.0} °C)", coldest - 273.15, sum / n - 273.15);
}
