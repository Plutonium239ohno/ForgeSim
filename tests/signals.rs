//! Signals: sensors, virtual wires, valves; pistons on any line.
use forge_sim::bodies;
use forge_sim::mat::*;
use forge_sim::signals::{End, OFF};
use forge_sim::world::{Brush, Edges, Settings, World};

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

fn fill(w: &mut World, x0: usize, y0: usize, x1: usize, y1: usize, m: Mat, aux: u16) {
    for y in y0..y1 {
        for x in x0..x1 {
            let i = w.idx(x, y);
            w.set_aux(i, m, 293.0, aux);
        }
    }
}

fn end(w: &World, layer: u8, x: usize, y: usize) -> End {
    End { layer, cell: w.idx(x, y) as u32 }
}

#[test]
fn a_switch_runs_a_heater() {
    let mut w = world(40, 40);
    fill(&mut w, 5, 5, 8, 8, SWITCH, 0);
    fill(&mut w, 20, 20, 24, 24, HEATER, 900);
    w.link(end(&w, 0, 6, 6), end(&w, 0, 21, 21)).unwrap();
    run(&mut w, 30);
    let h = w.idx(22, 22);
    assert!(w.aux[h] & OFF != 0, "switch off: the heater is off");
    assert!(w.t[h] < 600.0, "and doesn't hold its heat: {}", w.t[h]);
    let s = end(&w, 0, 5, 5);
    for c in w.stretch(s) {
        w.set_aux_of(c, 1);
    }
    run(&mut w, 2);
    assert!(w.aux[h] & OFF == 0);
    assert!((w.t[h] - 900.0).abs() < 1.0, "switch on: it holds 900 K: {}", w.t[h]);
    // A flipped wire: on while the switch is off.
    w.links[0].flip = true;
    run(&mut w, 2);
    assert!(w.aux[h] & OFF != 0);
}

#[test]
fn linking_needs_a_sensor_and_a_device_and_wires_save() {
    let mut w = world(40, 40);
    fill(&mut w, 5, 5, 8, 8, CLOCK, 20);
    fill(&mut w, 20, 5, 24, 8, FAN, 0);
    fill(&mut w, 5, 20, 8, 24, STONE, 0);
    assert!(w.link(end(&w, 0, 5, 20), end(&w, 0, 21, 6)).is_err(), "stone isn't a sensor");
    // Either way round: from the device to the sensor is the same wire.
    w.link(end(&w, 0, 21, 6), end(&w, 0, 6, 6)).unwrap();
    assert_eq!(w.links[0].from, end(&w, 0, 6, 6));
    assert!(w.link(end(&w, 0, 7, 7), end(&w, 0, 23, 7)).is_err(), "already linked");
    // A clock of 20 steps: the fan runs half the time.
    let f = w.idx(22, 6);
    let mut on = 0;
    for _ in 0..40 {
        run(&mut w, 1);
        on += (w.aux[f] & OFF == 0) as u32;
    }
    assert!((18..=22).contains(&on), "on half the time: {on}/40");
    let p = std::env::temp_dir().join(format!("forge-signals-{}.forge", std::process::id()));
    forge_sim::save::save(&w, &p).unwrap();
    let v = forge_sim::save::load(&p, 1).unwrap();
    std::fs::remove_file(&p).ok();
    assert_eq!(v.links, w.links);
    let s = w.snapshot();
    w.links.clear();
    assert!(w.restore(&s));
    assert_eq!(w.links.len(), 1);
    // Erase the clock: the wire goes, and the fan runs again.
    for c in w.stretch(end(&w, 0, 5, 5)) {
        w.clear_cell(c.cell as usize);
    }
    run(&mut w, 2);
    assert!(w.links.is_empty());
    assert!(w.aux[f] & OFF == 0);
}

#[test]
fn a_contact_on_a_parts_layer_feels_a_passing_object() {
    let mut w = world(60, 80);
    // A block on parts layer 1 falls past a contact on that layer (it
    // passes over it) to a floor.
    w.edit = 1;
    w.paint_rect((0.0, 70.0), (59.0, 79.0), &Brush::of(GLASS));
    w.paint_rect((30.0, 40.0), (30.0, 40.0), &Brush::of(CONTACT));
    w.paint_rect((26.0, 10.0), (34.0, 16.0), &Brush::of(COPPER));
    let c = bodies::piece(&w, w.idx(28, 12)).unwrap();
    bodies::make(&mut w, &c).unwrap();
    w.edit = 0;
    fill(&mut w, 2, 2, 4, 4, FAN, 0);
    w.link(end(&w, 1, 30, 40), end(&w, 0, 2, 2)).unwrap();
    let f = w.idx(3, 3);
    let mut seen_on = false;
    for _ in 0..200 {
        run(&mut w, 1);
        seen_on |= w.aux[f] & OFF == 0;
    }
    assert!(seen_on, "the contact came on as the block went by");
    assert_eq!(w.layers[0].mat[w.idx(30, 40)], CONTACT, "and is still there");
    let b = &w.bodies.list[0];
    assert!(b.pos.y > 60.0, "the block fell past it to the floor: {:?}", b.pos);
    assert!(w.aux[f] & OFF != 0, "nothing touching now: off");
}

#[test]
fn a_valve_holds_water_until_opened() {
    let mut w = world(40, 60);
    // A tank with a valve for its floor.
    fill(&mut w, 10, 10, 12, 30, STONE, 0);
    fill(&mut w, 28, 10, 30, 30, STONE, 0);
    fill(&mut w, 10, 30, 30, 32, VALVE, 0);
    fill(&mut w, 12, 20, 28, 30, WATER, 0);
    fill(&mut w, 2, 2, 4, 4, SWITCH, 0);
    w.link(end(&w, 0, 2, 2), end(&w, 0, 15, 30)).unwrap();
    let below = |w: &World| (32..60).flat_map(|y| (0..40).map(move |x| (x, y))).filter(|&(x, y)| w.mat[w.idx(x, y)] == WATER).count();
    run(&mut w, 60);
    assert_eq!(below(&w), 0, "closed: it holds");
    assert!(w.mat[w.idx(20, 31)] == VALVE);
    for c in w.stretch(end(&w, 0, 2, 2)) {
        w.set_aux_of(c, 1);
    }
    run(&mut w, 120);
    assert!(w.mat[w.idx(20, 31)] == VALVE_OPEN);
    assert!(below(&w) > 50, "open: the water drains through: {}", below(&w));
}

#[test]
fn a_piston_slides_along_its_line() {
    let mut w = world(80, 80);
    fill(&mut w, 0, 74, 80, 80, STONE, 0);
    fill(&mut w, 20, 10, 26, 16, IRON, 0);
    let id = bodies::make(&mut w, &(10..16).flat_map(|y| (20..26).map(move |x| (x, y))).map(|(x, y)| y * 80 + x).collect::<Vec<_>>()).unwrap();
    let b = w.bodies.list.iter_mut().find(|b| b.id == id).unwrap();
    b.upright = true;
    b.slide = std::f32::consts::FRAC_PI_4;
    let start = b.pos;
    run(&mut w, 40);
    let b = w.bodies.get(id).unwrap();
    let (dx, dy) = (b.pos.x - start.x, b.pos.y - start.y);
    assert!(dy > 3.0, "it fell: {dx} {dy}");
    assert!((dx - dy).abs() < 0.05 * dy, "along its 45° line: {dx} {dy}");
    assert!(b.angle.abs() < 1e-4, "without turning");
    // Saved and loaded, it keeps its line.
    let p = std::env::temp_dir().join(format!("forge-slide-{}.forge", std::process::id()));
    forge_sim::save::save(&w, &p).unwrap();
    let v = forge_sim::save::load(&p, 1).unwrap();
    std::fs::remove_file(&p).ok();
    assert!((v.bodies.list[0].slide - std::f32::consts::FRAC_PI_4).abs() < 1e-6);
}

#[test]
fn the_signals_scene_is_wired() {
    let mut w = World::new(778, 450, Settings::default(), 5);
    forge_sim::scenes::load(&mut w, 9);
    assert_eq!(w.links.len(), 4, "all four wires found their ends");
    let fan = w.links[3].to.cell as usize;
    assert_eq!(w.mat[fan], FAN);
    assert!(w.aux[fan] & OFF == 0 || w.frame <= 1);
    run(&mut w, 2);
    assert!(w.aux[fan] & OFF != 0, "the fan waits for the block");
    run(&mut w, 240);
    assert!(w.aux[fan] & OFF == 0, "the block slid down onto the contact: {:?}", w.bodies.list[0].pos);
}

#[test]
fn copies_keep_their_wires() {
    use forge_sim::clip::{self, Clip, Region};
    let mut w = world(80, 60);
    fill(&mut w, 5, 5, 7, 7, SWITCH, 0);
    fill(&mut w, 10, 5, 14, 7, HEATER, 900);
    fill(&mut w, 40, 40, 42, 42, CLOCK, 30);
    w.link(end(&w, 0, 5, 5), end(&w, 0, 10, 5)).unwrap();
    w.link(end(&w, 0, 40, 40), end(&w, 0, 11, 6)).unwrap();
    w.links[1].flip = true;
    // Copy the switch and the heater (the clock stays outside), turn it,
    // paste it lower down.
    let mut c = Clip::copy(&w, Region { x: 4, y: 4, w: 11, h: 4 });
    assert_eq!(c.links.len(), 2);
    c.rotate_cw();
    c.place(&mut w, 20, 20);
    assert_eq!(w.links.len(), 4, "the copy has its own wire, and one to the same clock");
    let copy: Vec<_> = w.links[2..].to_vec();
    let inside = |e: End| (e.cell as usize % 80) >= 20 && (e.cell as usize / 80) >= 20 && (e.cell as usize / 80) < 40;
    assert!(copy.iter().any(|l| inside(l.from) && inside(l.to) && !l.flip), "switch to heater, both in the copy");
    assert!(copy.iter().any(|l| l.from == end(&w, 0, 40, 40) && inside(l.to) && l.flip), "the copy's heater on the clock, still flipped");
    for l in &copy {
        assert_eq!(w.mat_at(l.to), HEATER);
    }
    // Cutting the original takes its wires with it.
    clip::clear(&mut w, Region { x: 4, y: 4, w: 11, h: 4 });
    assert_eq!(w.links.len(), 2);
}

/// A contact answers at once: a bar spun fast past one on its parts layer
/// works a valve on and off every time it goes by (it isn't held on), and
/// the contact's cells, touched at one end, are all on together and all
/// off together.
#[test]
fn a_fast_cam_works_a_valve_every_pass() {
    let mut w = world(80, 80);
    w.edit = 1;
    w.paint_rect((30.0, 39.0), (50.0, 41.0), &Brush::of(COPPER));
    let c = bodies::piece(&w, w.idx(40, 40)).unwrap();
    let id = bodies::make(&mut w, &c).unwrap();
    assert_eq!(bodies::add_axle(&mut w, bodies::v2(40.5, 40.5), Some(30.0)), 1);
    // A strip of contact just past the bar's right end.
    w.paint_rect((51.0, 36.0), (51.0, 44.0), &Brush::of(CONTACT));
    w.edit = 0;
    fill(&mut w, 5, 5, 8, 8, VALVE, 0);
    w.link(end(&w, 1, 51, 40), end(&w, 0, 6, 6)).unwrap();
    run(&mut w, 60);
    let om = w.bodies.get(id).unwrap().omega.abs();
    assert!(om > 20.0, "it spins up: {om} rad/s");
    let strip: Vec<usize> = (36..=44).map(|y| w.idx(51, y)).collect();
    let (mut open, mut opened, mut was) = (0, 0, false);
    for _ in 0..120 {
        run(&mut w, 1);
        let o = w.mat[w.idx(6, 6)] == VALVE_OPEN;
        open += o as usize;
        opened += (o && !was) as usize;
        was = o;
        let lit: Vec<bool> = strip.iter().map(|&i| forge_sim::signals::lit(CONTACT, w.layers[0].aux[i])).collect();
        assert!(lit.iter().all(|&l| l == lit[0]), "the strip is one switch: {lit:?}");
    }
    // A pass every half turn (the bar has two ends): 120 steps at ~30
    // rad/s is ~19 passes.
    let passes = (120.0 / 60.0 * om / std::f32::consts::PI) as usize;
    assert!(opened * 10 >= passes * 7, "the valve opens on (nearly) every pass: {opened} of {passes}");
    assert!(open < 80, "and is shut between: open {open} of 120 steps");
}

/// Is the sensor at (x, y) on?
fn on(w: &World, x: usize, y: usize) -> bool {
    let i = w.idx(x, y);
    forge_sim::signals::lit(w.mat[i], w.aux[i])
}

#[test]
fn a_pressure_sensor_reads_the_gas_through_it() {
    // A sealed box, a pressure sensor (on above 1.2 atm) in it; air
    // passes through the sensor.
    let mut w = world(80, 60);
    fill(&mut w, 10, 10, 70, 12, STONE, 0);
    fill(&mut w, 10, 48, 70, 50, STONE, 0);
    fill(&mut w, 10, 12, 12, 48, STONE, 0);
    fill(&mut w, 68, 12, 70, 48, STONE, 0);
    fill(&mut w, 38, 28, 42, 32, PRESSURE_SENSOR, 120);
    run(&mut w, 5);
    assert!(!on(&w, 40, 30), "1 atm: off");
    for y in 12..48 {
        for x in 12..68 {
            let i = w.idx(x, y);
            w.gd[i] *= 1.5;
            w.pr[i] *= 1.5;
        }
    }
    run(&mut w, 5);
    assert!(on(&w, 40, 30), "1.5 atm: on (reads {} atm)", w.pr[w.idx(40, 30)]);
}

#[test]
fn a_flow_sensor_feels_a_fan() {
    // A duct: a fan blowing along it, a flow sensor downstream, linked to
    // nothing but on while the air moves past it fast enough. (Open at its
    // ends, the air going round outside it: in a shut duct a fan across it
    // only squeezes the air, and stiff air barely.)
    let mut w = world(160, 40);
    fill(&mut w, 10, 10, 150, 12, STONE, 0);
    fill(&mut w, 10, 28, 150, 30, STONE, 0);
    fill(&mut w, 30, 12, 36, 28, FAN, 0);
    fill(&mut w, 100, 18, 102, 22, FLOW_SENSOR, 10);
    run(&mut w, 240);
    let i = w.idx(100, 20);
    assert!(on(&w, 100, 20), "on in the draught: {} cm/s", forge_sim::signals::reading(&w, FLOW_SENSOR, i).unwrap());
    // The fan switched off by a switch: it stops, and the draught dies.
    fill(&mut w, 5, 2, 7, 4, SWITCH, 0);
    w.link(end(&w, 0, 5, 2), end(&w, 0, 31, 20)).unwrap();
    run(&mut w, 400);
    assert!(!on(&w, 100, 20), "off once still: {} cm/s", forge_sim::signals::reading(&w, FLOW_SENSOR, i).unwrap());
}

#[test]
fn a_matter_sensor_feels_sand_and_runs_a_heater() {
    let mut w = world(60, 60);
    fill(&mut w, 20, 50, 40, 52, MATTER_SENSOR, 0);
    fill(&mut w, 50, 50, 54, 54, HEATER, 800);
    w.link(end(&w, 0, 21, 50), end(&w, 0, 51, 51)).unwrap();
    run(&mut w, 5);
    assert!(!on(&w, 25, 50));
    let h = w.idx(52, 52);
    assert!(w.aux[h] & OFF != 0, "nothing on it: the heater's off");
    fill(&mut w, 25, 30, 30, 35, SAND, 0);
    run(&mut w, 60);
    assert!(on(&w, 25, 50), "sand landed on it: on");
    assert!(w.aux[h] & OFF == 0, "and the heater with it");
}

#[test]
fn an_air_thermometer_reads_the_air_not_itself() {
    let mut w = world(60, 60);
    fill(&mut w, 28, 28, 32, 32, AIR_THERMOMETER, 400);
    run(&mut w, 2);
    assert!(!on(&w, 30, 30));
    // Hot air blown in round it: it reads it within a moment.
    for y in 20..40 {
        for x in 20..40 {
            let i = w.idx(x, y);
            w.gt[i] = 600.0;
            if w.mat[i] == EMPTY {
                w.t[i] = 600.0;
            }
        }
    }
    run(&mut w, 3);
    let i = w.idx(30, 30);
    assert!(on(&w, 30, 30), "the air's hot: on ({} K)", w.gt[i]);
}

#[test]
fn devices_are_set_and_turned_where_they_are() {
    use forge_sim::devices::{adjust, turn, Setting};
    let mut w = world(40, 40);
    fill(&mut w, 5, 5, 10, 8, HEATER, 900);
    fill(&mut w, 20, 5, 22, 15, FAN, 0);
    fill(&mut w, 5, 20, 8, 23, PRESSURE_SENSOR, 150);
    // The whole heater steps at once, keeping its signal bit.
    let a = w.idx(5, 5);
    let b = w.idx(9, 7);
    w.aux[b] |= OFF;
    assert_eq!(adjust(&mut w, a, true, false), Some(Setting::Temp(910.0)));
    assert_eq!(adjust(&mut w, a, false, true), Some(Setting::Temp(909.0)));
    assert_eq!(w.aux[w.idx(9, 7)], 909 | OFF);
    assert_eq!(w.aux[w.idx(6, 6)], 909);
    // A pressure sensor by a tenth.
    let p = w.idx(6, 21);
    assert_eq!(adjust(&mut w, p, true, false), Some(Setting::Atm(1.65)));
    // The fan turns, all of it.
    let f = w.idx(21, 10);
    assert_eq!(turn(&mut w, f, false), Some(1));
    assert!((5..15).all(|y| w.aux[w.idx(20, y)] & 3 == 1));
    assert_eq!(turn(&mut w, f, true), Some(0));
    // Stone has nothing to set.
    let s = w.idx(30, 30);
    assert_eq!(adjust(&mut w, s, true, false), None);
}
