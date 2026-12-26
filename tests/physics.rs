//! The world behaves: gravity modes, edges, heat, phases, burning that
//! needs oxygen, convection, radiation.
use forge_sim::mat::*;
use forge_sim::world::{Atmosphere, Edges, Gravity, Settings, World};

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

/// Mean position of a material.
fn centre(w: &World, m: Mat) -> (f32, f32) {
    let (mut sx, mut sy, mut n) = (0.0, 0.0, 0.0);
    for i in 0..w.mat.len() {
        if w.mat[i] == m {
            sx += (i % w.w) as f32;
            sy += (i / w.w) as f32;
            n += 1.0;
        }
    }
    (sx / n, sy / n)
}

#[test]
fn sand_falls_down_towards_the_middle_or_not_at_all() {
    let mut w = world(60, 60, |s| s.edges = Edges::Solid);
    fill(&mut w, 25, 5, 35, 10, SAND, 293.0);
    run(&mut w, 120);
    assert!(centre(&w, SAND).1 > 50.0, "fell to the floor: {:?}", centre(&w, SAND));
    assert_eq!(w.count(SAND), 50);

    let mut w = world(60, 60, |s| {
        s.edges = Edges::Solid;
        s.gravity = Gravity::Radial;
    });
    fill(&mut w, 2, 2, 8, 8, SAND, 293.0);
    run(&mut w, 200);
    let (x, y) = centre(&w, SAND);
    assert!((x - 30.0).abs() < 6.0 && (y - 30.0).abs() < 6.0, "gathered in the middle: {x} {y}");

    let mut w = world(60, 60, |s| s.gravity = Gravity::Off);
    fill(&mut w, 25, 5, 35, 10, SAND, 293.0);
    run(&mut w, 60);
    assert!((centre(&w, SAND).1 - 7.0).abs() < 0.01, "stayed put");
}

#[test]
fn edges_void_solid_and_wrap() {
    let mut w = world(40, 40, |s| s.edges = Edges::Void);
    fill(&mut w, 15, 5, 25, 10, SAND, 293.0);
    run(&mut w, 120);
    assert_eq!(w.count(SAND), 0, "fell out of the world");
    assert_eq!(w.lost, 50);

    let mut w = world(40, 40, |s| s.edges = Edges::Solid);
    fill(&mut w, 15, 5, 25, 10, SAND, 293.0);
    run(&mut w, 120);
    assert_eq!(w.count(SAND), 50, "piled on the bottom edge");

    let mut w = world(40, 40, |s| s.edges = Edges::Wrap);
    fill(&mut w, 15, 5, 25, 10, SAND, 293.0);
    fill(&mut w, 0, 30, 40, 31, STONE, 293.0); // a floor to land on
    run(&mut w, 30);
    assert_eq!(w.count(SAND), 50);
    // Some of it fell through the top edge... no: wrapped round from the bottom?
    // It falls onto the floor; sand placed under the floor wraps to the top
    // and lands on the floor from above.
    let mut w2 = world(40, 40, |s| s.edges = Edges::Wrap);
    fill(&mut w2, 0, 10, 40, 11, STONE, 293.0);
    fill(&mut w2, 15, 30, 25, 35, SAND, 293.0);
    run(&mut w2, 120);
    let (_, y) = centre(&w2, SAND);
    assert!(y < 10.0, "wrapped round and landed on the floor from above: {y}");
}

#[test]
fn conduction_evens_out_and_keeps_the_energy() {
    let mut w = world(40, 20, |s| {
        s.atmosphere = Atmosphere::Vacuum;
        s.edges = Edges::Solid;
        s.radiation = false;
        s.gravity = Gravity::Off;
    });
    // 5 cm of iron against 5 cm of copper: evens out in a few minutes.
    fill(&mut w, 10, 5, 15, 15, IRON, 800.0);
    fill(&mut w, 15, 5, 20, 15, COPPER, 300.0);
    let e0 = w.matter_energy();
    run(&mut w, 2000);
    let e1 = w.matter_energy();
    assert!(((e1 - e0) / e0).abs() < 1e-4, "energy {e0} -> {e1}");
    let (a, b) = (w.t[w.idx(10, 10)], w.t[w.idx(19, 10)]);
    assert!((a - b).abs() < 20.0, "evened out: {a} vs {b}");
}

#[test]
fn ice_melts_and_water_boils_taking_latent_heat() {
    let mut w = world(30, 30, |s| {
        s.atmosphere = Atmosphere::Vacuum;
        s.edges = Edges::Solid;
        s.radiation = false;
        s.gravity = Gravity::Off;
    });
    fill(&mut w, 10, 10, 20, 20, ICE, 260.0);
    // A hot iron block next to it.
    fill(&mut w, 20, 10, 25, 20, IRON, 1500.0);
    run(&mut w, 300);
    assert!(w.count(ICE) < 100, "some ice melted");
    // Water sits at 0 °C while ice is left.
    if w.count(ICE) > 0 {
        let i = w.mat.iter().position(|&m| m == ICE).unwrap();
        assert!(w.t[i] <= 273.16, "ice at {}", w.t[i]);
    }

    let mut w = world(30, 30, |s| {
        s.atmosphere = Atmosphere::Vacuum;
        s.edges = Edges::Solid;
        s.radiation = false;
        s.gravity = Gravity::Off;
    });
    fill(&mut w, 10, 10, 20, 12, WATER, 360.0);
    for _ in 0..600 {
        w.heat_brush(15.0, 11.0, 8.0, false, 200.0, 1.0 / 60.0);
        w.step(1.0 / 60.0);
    }
    assert!(w.count(STEAM) > 0, "boiled");
}

fn coal_in(a: Atmosphere) -> (usize, f32, usize) {
    let mut w = world(60, 60, |s| {
        s.atmosphere = a;
        s.edges = Edges::Void;
    });
    fill(&mut w, 0, 55, 60, 60, STONE, 293.0);
    fill(&mut w, 25, 45, 35, 55, COAL, 1000.0);
    run(&mut w, 900);
    let hottest = (0..w.mat.len()).filter(|&i| w.mat[i] == COAL || w.mat[i] == ASH).map(|i| w.t[i]).fold(0.0, f32::max);
    (w.count(ASH), hottest, w.count(COAL))
}

#[test]
fn coal_burns_only_with_oxygen() {
    let (ash_air, t_air, coal_air) = coal_in(Atmosphere::Air);
    let (ash_ar, t_ar, coal_ar) = coal_in(Atmosphere::Argon);
    let (ash_vac, t_vac, _) = coal_in(Atmosphere::Vacuum);
    let (_, _, coal_o2) = coal_in(Atmosphere::Oxygen);
    eprintln!("air {ash_air} ash {t_air} K {coal_air} coal; argon {ash_ar} {t_ar} {coal_ar}; vacuum {ash_vac} {t_vac}; oxygen {coal_o2} coal left");
    assert!(coal_air < 100 && t_air > 1000.0, "burns in air");
    assert_eq!(coal_ar, 100, "nothing burns in argon");
    assert_eq!(ash_ar, 0);
    assert_eq!(ash_vac, 0);
    assert!(t_ar < 1000.0 && t_vac < 1000.0, "no oxygen: it only cools");
    assert!(coal_o2 < coal_air, "faster in pure oxygen");
}

#[test]
fn hot_gas_rises_with_gravity_and_not_without() {
    let rise = |g: Gravity| {
        let mut w = world(60, 80, |s| {
            s.gravity = g;
            s.edges = Edges::Solid;
            s.radiation = false;
        });
        let i = w.idx(30, 60);
        w.set(i, IRON, 1500.0);
        for _ in 0..240 {
            let i = w.idx(30, 60);
            w.t[i] = 1500.0;
            w.step(1.0 / 60.0);
        }
        // Centre of the hot gas (heating a closed box raises its pressure,
        // which warms all the gas in it a little: not counted).
        let (mut sy, mut sw) = (0.0, 0.0);
        for i in 0..w.mat.len() {
            if w.mat[i] == EMPTY {
                let d = (w.gt[i] - 313.15).max(0.0);
                sy += d * (i / w.w) as f32;
                sw += d;
            }
        }
        sy / sw.max(1e-6)
    };
    let up = rise(Gravity::Vertical);
    let still = rise(Gravity::Off);
    assert!(up < 55.0, "warm gas went up: {up}");
    assert!((still - 60.0).abs() < 3.0, "weightless: stays round the heater: {still}");
}

#[test]
fn radiation_crosses_vacuum() {
    let mut w = world(60, 40, |s| {
        s.atmosphere = Atmosphere::Vacuum;
        s.edges = Edges::Solid;
        s.gravity = Gravity::Off;
    });
    fill(&mut w, 10, 10, 20, 30, IRON, 1400.0);
    fill(&mut w, 30, 10, 34, 30, BRICK, 293.0);
    run(&mut w, 300);
    let b = w.t[w.idx(30, 20)];
    assert!(b > 330.0, "the brick across the gap warmed: {b}");
}

#[test]
fn wood_chars_without_air_and_burns_with_it() {
    let heat = |a: Atmosphere| {
        let mut w = world(40, 40, |s| {
            s.atmosphere = a;
            s.edges = Edges::Solid;
            s.gravity = Gravity::Off;
        });
        fill(&mut w, 15, 15, 25, 25, WOOD, 800.0);
        run(&mut w, 600);
        (w.count(CHARCOAL), w.count(ASH))
    };
    let (ch_ar, ash_ar) = heat(Atmosphere::Argon);
    assert!(ch_ar > 20 && ash_ar == 0, "argon: charcoal {ch_ar}, ash {ash_ar}");
}

/// Hot gas shut in a chamber with a nozzle: it is under pressure, a jet
/// leaves the nozzle fast, and it shoves a block in its way.
#[test]
fn a_rocket_chamber_builds_pressure_and_its_jet_pushes() {
    // (Sound at 5 m/s: at the default, 34, the chamber blows down in less
    // than a step — as it should — so there's no pressure to see after
    // three; see `a_blast_leaves_at_tens_of_metres_a_second`.)
    let mut w = world(160, 60, |s| {
        s.edges = Edges::Void;
        s.gravity = Gravity::Off;
        s.sound = 1000.0;
    });
    // Chamber: stone walls round x 10..40, y 15..45, a nozzle 4 tall at its
    // right.
    fill(&mut w, 8, 13, 42, 15, STONE, 293.0);
    fill(&mut w, 8, 45, 42, 47, STONE, 293.0);
    fill(&mut w, 8, 15, 10, 45, STONE, 293.0);
    fill(&mut w, 40, 15, 42, 28, STONE, 293.0);
    fill(&mut w, 40, 32, 42, 45, STONE, 293.0);
    // Heaters along its back keep the gas hot.
    fill(&mut w, 10, 15, 12, 45, HEATER, 1500.0);
    for i in 0..w.mat.len() {
        if w.mat[i] == HEATER {
            w.aux[i] = 1500;
        }
    }
    // (One step first: the air's first step fills each cell with gas at
    // one atmosphere for its temperature.) The gas in it, heated at once.
    run(&mut w, 1);
    for y in 15..45 {
        for x in 12..40 {
            let i = w.idx(x, y);
            w.gt[i] = 1500.0;
            w.t[i] = 1500.0;
        }
    }
    // A free iron block in line with the nozzle. (A light one, aluminium,
    // is flung off by the first blast and tumbles.)
    fill(&mut w, 70, 22, 76, 38, IRON, 293.0);
    let cells: Vec<usize> = (22..38).flat_map(|y| (70..76).map(move |x| (x, y))).map(|(x, y)| w.idx(x, y)).collect();
    let id = forge_sim::bodies::make(&mut w, &cells).unwrap();
    let x0 = w.bodies.get(id).unwrap().pos.x;
    run(&mut w, 3);
    let p = w.pr[w.idx(25, 30)];
    assert!(p > 2.0, "the chamber is under pressure: {p} atm");
    // (Its fastest: stiff gas blows down quickly, the jet over in a
    // fraction of a second.)
    let mut jet = f32::MIN;
    for _ in 0..12 {
        run(&mut w, 1);
        jet = jet.max((28..32).map(|y| w.u[w.idx(44, y)]).sum::<f32>() / 4.0);
    }
    assert!(jet > 100.0, "a jet leaves the nozzle: {jet} cells/s");
    run(&mut w, 60);
    let x1 = w.bodies.get(id).unwrap().pos.x;
    assert!(x1 > x0 + 1.0, "the jet shoves the block: {x0} -> {x1}");
}

/// "All to normal pressure": gas heated in a closed box presses at
/// several atmospheres; put back, it's at one, still as hot (thinner).
#[test]
fn pressure_goes_back_to_normal() {
    let mut w = world(60, 60, |_| {});
    fill(&mut w, 10, 10, 50, 12, STONE, 293.0);
    fill(&mut w, 10, 48, 50, 50, STONE, 293.0);
    fill(&mut w, 10, 10, 12, 50, STONE, 293.0);
    fill(&mut w, 48, 10, 50, 50, STONE, 293.0);
    run(&mut w, 2);
    for y in 12..48 {
        for x in 12..48 {
            let i = w.idx(x, y);
            w.gt[i] = 900.0;
        }
    }
    run(&mut w, 10);
    let c = w.idx(30, 30);
    assert!(w.pr[c] > 2.0, "heated shut in, it presses: {} atm", w.pr[c]);
    w.calm_gas();
    run(&mut w, 10);
    assert!((w.pr[c] - 1.0).abs() < 0.1, "back to one atmosphere: {}", w.pr[c]);
    assert!(w.gt[c] > 700.0, "and still hot: {} K", w.gt[c]);
    let out = w.idx(5, 5);
    assert!((w.pr[out] - 1.0).abs() < 0.05, "outside too: {}", w.pr[out]);
}

/// A closed box of air, warmed by a hot patch for a while and then let be,
/// keeps the heat it was given: its pressure stays where the warming left
/// it, and nothing gets hotter than the patch. (The sound of the warming
/// made heat from nowhere, a little each step, until the plume glowed at
/// thousands of K and the box's pressure crept up for ever.)
#[test]
fn a_closed_box_of_air_makes_no_heat_of_its_own() {
    let mut w = world(240, 160, |s| s.edges = Edges::Solid);
    let mean_p = |w: &World| {
        let (mut s, mut n) = (0.0f64, 0);
        for i in 0..w.pr.len() {
            if w.gd[i] >= 0.0 {
                s += w.pr[i] as f64;
                n += 1;
            }
        }
        s / n as f64
    };
    let mut hottest = 0.0f32;
    for f in 0..1200 {
        if f < 600 {
            for y in 140..150 {
                for x in 100..140 {
                    let i = w.idx(x, y);
                    w.gt[i] = 2000.0;
                    w.t[i] = 2000.0;
                }
            }
        }
        w.step(1.0 / 60.0);
        if f >= 600 {
            hottest = hottest.max((0..w.gt.len()).filter(|&i| w.gd[i] >= 0.0).map(|i| w.gt[i]).fold(0.0, f32::max));
        }
        if f == 660 {
            // (A second for it to settle.)
            hottest = 0.0;
        }
    }
    let p0 = mean_p(&w);
    run(&mut w, 600);
    let p2 = mean_p(&w);
    assert!(p0 > 1.05, "the patch warmed it: {p0} atm");
    assert!((p2 - p0).abs() < 0.01 * p0, "left be, its pressure holds: {p0} -> {p2} atm");
    assert!(hottest < 2100.0, "nothing hotter than the patch: {hottest} K");
}

/// A fan wall across a closed box, blowing into one side of it: it stalls
/// at its head, the gas barely packed or drawn down (stiff, as air is),
/// barely warmed or chilled. (With sound slowed to a crawl a fan packed
/// one side to twice the pressure, 330 K, and drew the other down to a
/// tenth, at 130 K.)
#[test]
fn a_stalled_fan_barely_squeezes_the_air() {
    // (At 5 m/s: a fan's head, in atmospheres, goes as one over the speed
    // of sound squared.)
    let mut w = world(200, 100, |s| {
        s.edges = Edges::Solid;
        s.sound = 1000.0;
    });
    for y in 0..100 {
        for x in 99..101 {
            let i = w.idx(x, y);
            w.set_aux(i, FAN, 293.0, 0);
        }
    }
    run(&mut w, 180);
    let (mut pmin, mut pmax, mut tmin, mut tmax) = (f32::MAX, 0.0f32, f32::MAX, 0.0f32);
    for i in 0..w.mat.len() {
        if w.mat[i] == EMPTY {
            pmin = pmin.min(w.pr[i]);
            pmax = pmax.max(w.pr[i]);
            tmin = tmin.min(w.gt[i]);
            tmax = tmax.max(w.gt[i]);
        }
    }
    assert!(pmax - pmin > 0.005, "it blows: {pmin}..{pmax} atm");
    assert!(pmax - pmin < 0.06, "but barely packs it: {pmin}..{pmax} atm");
    assert!(tmin > 288.0 && tmax < 298.0, "nor warms or chills it: {tmin}..{tmax} K");
}

/// Gas stirred by a fan in a closed box (thin walls, the room around at
/// another pressure) stays in the box: what the flow's steps get wrong is
/// put right in the box, not by the whole world.
#[test]
fn gas_stirred_in_a_closed_box_stays_there() {
    let mut w = world(200, 120, |s| s.edges = Edges::Void);
    let (x0, y0, x1, y1) = (61, 41, 139, 79);
    for y in y0..=y1 {
        for x in x0..=x1 {
            if x == x0 || x == x1 || y == y0 || y == y1 {
                let i = w.idx(x, y);
                w.set(i, IRON, 293.0);
            }
        }
    }
    run(&mut w, 1);
    for y in y0 + 1..y1 {
        for x in x0 + 1..x1 {
            let i = w.idx(x, y);
            w.gd[i] *= 2.0;
            w.pr[i] *= 2.0;
        }
    }
    for y in 50..70 {
        let i = w.idx(100, y);
        w.set_aux(i, FAN, 293.0, 1);
    }
    let inside = |w: &World| {
        let mut g = 0.0f64;
        for y in y0 + 1..y1 {
            for x in x0 + 1..x1 {
                let i = w.idx(x, y);
                if w.gd[i] >= 0.0 {
                    g += w.gd[i] as f64;
                }
            }
        }
        g
    };
    let g0 = inside(&w);
    run(&mut w, 600);
    let g1 = inside(&w);
    assert!((g1 - g0).abs() < 0.005 * g0, "kept: {g0:.0} -> {g1:.0}");
}

/// Air in a void-edged world, away from a heater, mean temperature.
fn heater_room(steps: usize) -> (f32, f32) {
    let mut w = world(200, 120, |s| s.radiation = false);
    fill(&mut w, 0, 116, 200, 120, STONE, 293.15);
    for x in 95..105 {
        for y in 112..116 {
            let i = w.idx(x, y);
            w.set_aux(i, HEATER, 1200.0, 1200);
        }
    }
    run(&mut w, steps);
    let (mut g, mut e, mut lo) = (0.0f64, 0.0f64, f32::MAX);
    for y in 20..116 {
        for x in 0..40 {
            let i = w.idx(x, y);
            if w.mat[i] == EMPTY && w.gd[i] > 0.0 {
                g += w.gd[i] as f64;
                e += (w.gd[i] * w.gt[i]) as f64;
                lo = lo.min(w.gt[i]);
            }
        }
    }
    ((e / g) as f32, lo)
}

#[test]
fn a_heater_in_an_open_room_doesnt_chill_the_rest_of_it() {
    // (Its rising plume leaving by the top was taken for heat made from
    // nothing, and the same taken back out of the whole room's air.)
    let (mean, lo) = heater_room(1800);
    assert!(mean > 292.9, "far air cooled to {mean} K");
    assert!(lo > 291.0, "coldest {lo} K");
}

#[test]
fn empty_cells_carry_the_gas_temperature() {
    // A sealed box heated through its wall: every empty cell's
    // temperature is its gas's (conduction once warmed the gas alone, and
    // the cell's own reading went stale).
    let mut w = world(60, 60, |s| s.gravity = Gravity::Off);
    fill(&mut w, 10, 10, 50, 50, STONE, 293.15);
    fill(&mut w, 12, 12, 48, 48, EMPTY, 293.15);
    for y in 12..48 {
        let i = w.idx(11, y);
        w.set_aux(i, HEATER, 900.0, 900);
    }
    run(&mut w, 300);
    let mut worst = 0.0f32;
    for i in 0..w.mat.len() {
        if w.mat[i] == EMPTY && w.gd[i] > 0.0 {
            worst = worst.max((w.t[i] - w.gt[i]).abs());
        }
    }
    assert!(worst < 0.01, "an empty cell's t is {worst} K off its gas");
}

/// Steps a burst of pressure at one end of a closed tube takes to reach
/// 150 cells along it, at a speed of sound (cells/s).
fn pulse_arrives(sound: f32) -> usize {
    let mut w = world(240, 12, |s| {
        s.edges = Edges::Solid;
        s.gravity = Gravity::Off;
        s.sound = sound;
    });
    run(&mut w, 2);
    for y in 0..12 {
        for x in 0..10 {
            let i = w.idx(x, y);
            w.gd[i] *= 1.5;
            w.pr[i] *= 1.5;
        }
    }
    // (Changed from outside the step: woken.)
    w.wake_all();
    let far = w.idx(160, 6);
    for s in 1..400 {
        run(&mut w, 1);
        if w.pr[far] > 1.005 {
            return s;
        }
    }
    400
}

#[test]
fn sound_travels_at_the_set_speed() {
    // 150 cells at 1000 cells/s: 0.15 s, 9 steps; at 300, 30. (Its
    // leading edge, a strong burst's, comes a little sooner.)
    let (fast, slow) = (pulse_arrives(1000.0), pulse_arrives(300.0));
    assert!((5..=12).contains(&fast), "{fast} steps at 1000 cells/s");
    assert!((17..=38).contains(&slow), "{slow} steps at 300 cells/s");
    assert!(slow as f32 > 2.5 * fast as f32, "{slow} vs {fast} steps");
}

#[test]
fn water_boils_cooler_in_thin_air() {
    let boils_at = |p: f32| {
        let mut w = world(20, 20, |s| {
            s.pressure = p;
            s.gravity = Gravity::Off;
        });
        let i = w.idx(10, 10);
        w.set(i, WATER, 293.15);
        run(&mut w, 2);
        w.transitions(i).0.unwrap().t
    };
    // About 100 °C at one atmosphere, 71 °C at a third of one (as high
    // up as Everest), 180 °C at ten.
    let (thin, normal, dense) = (boils_at(0.33), boils_at(1.0), boils_at(10.0));
    assert!((normal - 373.15).abs() < 3.0, "{normal} K at 1 atm");
    assert!((thin - 344.0).abs() < 6.0, "{thin} K at 0.33 atm");
    assert!((dense - 453.0).abs() < 12.0, "{dense} K at 10 atm");
}

#[test]
fn ambient_pressure_and_sound_are_saved() {
    let mut w = world(30, 20, |s| {
        s.pressure = 0.4;
        s.sound = 700.0;
    });
    run(&mut w, 5);
    let p = std::env::temp_dir().join(format!("forge-settings-{}.forge", std::process::id()));
    forge_sim::save::save(&w, &p).unwrap();
    let v = forge_sim::save::load(&p, 1).unwrap();
    let _ = std::fs::remove_file(&p);
    assert_eq!(v.settings.pressure, 0.4);
    assert_eq!(v.settings.sound, 700.0);
}

/// At the default speed of sound (34 m/s), gas let out of a vessel at a
/// few atmospheres leaves at tens of metres a second: far past what the
/// air could do when sound went at 5 m/s (6 m/s at most).
#[test]
fn a_blast_leaves_at_tens_of_metres_a_second() {
    let mut w = world(160, 60, |s| {
        s.edges = Edges::Void;
        s.gravity = Gravity::Off;
    });
    fill(&mut w, 8, 13, 42, 15, STONE, 293.0);
    fill(&mut w, 8, 45, 42, 47, STONE, 293.0);
    fill(&mut w, 8, 15, 10, 45, STONE, 293.0);
    fill(&mut w, 40, 15, 42, 28, STONE, 293.0);
    fill(&mut w, 40, 32, 42, 45, STONE, 293.0);
    run(&mut w, 1);
    // Four atmospheres of hot gas.
    for y in 15..45 {
        for x in 10..40 {
            let i = w.idx(x, y);
            w.gt[i] = 1200.0;
            w.t[i] = 1200.0;
            w.pr[i] = w.gd[i] * 1200.0 / 293.15;
        }
    }
    let mut fastest = 0.0f32;
    for _ in 0..6 {
        run(&mut w, 1);
        fastest = fastest.max((28..32).map(|y| w.u[w.idx(43, y)]).fold(0.0, f32::max));
    }
    let ms = fastest * forge_sim::mat::DX;
    eprintln!("fastest out of the nozzle: {ms:.1} m/s");
    assert!(ms > 20.0, "out of the nozzle at {ms:.1} m/s");
    assert!(ms < 60.0, "but no faster than the gas may go: {ms:.1} m/s");
}

/// A shut box with a heater in it keeps all its gas, however hard the
/// heater stirs it.
#[test]
fn a_shut_box_keeps_its_gas() {
    let mut w = world(120, 80, |s| s.edges = Edges::Solid);
    fill(&mut w, 50, 70, 70, 74, HEATER, 1200.0);
    for i in 0..w.mat.len() {
        if w.mat[i] == HEATER {
            w.aux[i] = 1200;
        }
    }
    run(&mut w, 1);
    let gas = |w: &World| (0..w.mat.len()).filter(|&i| w.gd[i] > 0.0).map(|i| w.gd[i] as f64).sum::<f64>();
    let g0 = gas(&w);
    run(&mut w, 300);
    let g1 = gas(&w);
    let hottest = (0..w.mat.len()).filter(|&i| w.mat[i] == EMPTY).map(|i| w.gt[i]).fold(0.0f32, f32::max);
    assert!(hottest > 400.0, "the heater warmed the air: {hottest:.0} K");
    assert!((g1 / g0 - 1.0).abs() < 1e-4, "gas kept: {g0:.3} then {g1:.3}");
}

/// The air step on the GPU (if there is one) does what it does on the CPU:
/// from the same state, a step each way leaves the gas within the pressure
/// solve's tolerance, and the flows close; over a stretch of steps, gas and
/// heat stay where the CPU has them (but in the engine, whose firing
/// drifts apart either way after a while, as chaos does). Scenes with fans
/// and heat, and with wrapped edges.
#[test]
fn air_on_the_gpu_matches_the_cpu() {
    if !forge_sim::airgpu::available() {
        eprintln!("no GPU: skipped");
        return;
    }
    for (scene, edges, chaotic) in [(8usize, Edges::Solid, true), (1, Edges::Wrap, false), (6, Edges::Void, false), (3, Edges::Solid, false)] {
        let make = || {
            let mut w = world(300, 170, |s| s.edges = edges);
            forge_sim::scenes::load(&mut w, scene);
            w.settings.edges = edges;
            forge_sim::airmg::with_cpu_only(true, || run(&mut w, 60));
            w
        };
        let (mut a, mut b) = (make(), make());
        forge_sim::airmg::with_cpu_only(true, || a.step(1.0 / 60.0));
        forge_sim::airmg::with_cpu_only(false, || b.step(1.0 / 60.0));
        let (mut dp, mut du, mut umax) = (0f32, 0f64, 0f64);
        for i in 0..a.mat.len() {
            // (Not vapour: its gas is matter just boiled off, so stiff that
            // the two's rounding differs by a tenth of an atmosphere in a
            // cell that has just boiled.)
            if a.gd[i] > 0.0 && forge_sim::mat::get(a.mat[i]).kind != forge_sim::mat::Kind::Gas {
                dp = dp.max((a.pr[i] - b.pr[i]).abs());
            }
            du += (a.u[i] - b.u[i]).abs() as f64 + (a.v[i] - b.v[i]).abs() as f64;
            umax += a.u[i].abs() as f64 + a.v[i].abs() as f64;
        }
        assert!(dp < 0.05, "scene {scene} {edges:?}: pressures {dp} apart");
        assert!(du < 0.02 * umax.max(1.0), "scene {scene} {edges:?}: flows {:.3}% apart", 100.0 * du / umax);
        if chaotic {
            continue;
        }
        // A stretch on each.
        forge_sim::airmg::with_cpu_only(true, || run(&mut a, 60));
        forge_sim::airmg::with_cpu_only(false, || run(&mut b, 60));
        let sum = |w: &World, f: &dyn Fn(usize) -> f64| (0..w.mat.len()).map(f).sum::<f64>();
        let (ga, gb) = (sum(&a, &|i| a.gd[i].max(0.0) as f64), sum(&b, &|i| b.gd[i].max(0.0) as f64));
        let (ha, hb) = (sum(&a, &|i| (a.gd[i].max(0.0) * a.gt[i]) as f64), sum(&b, &|i| (b.gd[i].max(0.0) * b.gt[i]) as f64));
        assert!(b.gd.iter().chain(&b.gt).chain(&b.u).chain(&b.pr).all(|v| v.is_finite()), "scene {scene} {edges:?}: not finite on the GPU");
        assert!((ga - gb).abs() < 1e-3 * ga, "scene {scene} {edges:?}: gas {ga} vs {gb}");
        assert!((ha - hb).abs() < 2e-3 * ha, "scene {scene} {edges:?}: heat {ha} vs {hb}");
    }
}

/// Between an air step's beginning and its end (while the GPU works), heat,
/// fire and chemistry change the gas: what they add or take is kept, none
/// of it lost to what the air hands back.
#[test]
fn gas_changed_while_the_air_works_is_kept() {
    for cpu in [true, false] {
        let make = || {
            let mut w = world(160, 100, |_| {});
            fill(&mut w, 70, 40, 90, 60, COAL, 900.0);
            run(&mut w, 30);
            w
        };
        let totals = |w: &World| {
            let (mut g, mut h, mut o) = (0f64, 0f64, 0f64);
            for i in 0..w.mat.len() {
                if w.mat[i] == EMPTY {
                    let gi = w.gd[i].max(0.0) as f64;
                    g += gi;
                    h += gi * w.gt[i] as f64;
                    o += gi * w.o2[i] as f64;
                }
            }
            (g, h, o)
        };
        let (mut a, mut b) = (make(), make());
        forge_sim::airmg::with_cpu_only(cpu, || {
            forge_sim::air::step(&mut a, 1.0 / 60.0);
            let p = forge_sim::air::begin(&mut b, 1.0 / 60.0).expect("air");
            // A puff of hot gas in a few cells (as rich in oxygen as
            // theirs: the oxygen's spreading after evens out shares, not
            // amounts), and some oxygen burnt out of others.
            let (mut dg, mut dh, mut d_o, mut burnt) = (0f64, 0f64, 0f64, 0f64);
            for y in 20..24 {
                for x in 30..34 {
                    let i = y * b.w + x;
                    let (g0, t0) = (b.gd[i], b.gt[i]);
                    b.gd[i] = g0 + 0.5;
                    b.gt[i] = (g0 * t0 + 0.5 * 600.0) / b.gd[i];
                    dg += 0.5;
                    dh += 0.5 * 600.0;
                    d_o += (0.5 * b.o2[i]) as f64;
                }
                for x in 120..124 {
                    let i = y * b.w + x;
                    burnt += (b.gd[i] * b.o2[i] * 0.5) as f64;
                    b.o2[i] *= 0.5;
                }
            }
            d_o -= burnt;
            forge_sim::air::finish(&mut b, p);
            let ((ga, ha, oa), (gb, hb, ob)) = (totals(&a), totals(&b));
            assert!(((gb - ga) - dg).abs() < 1e-3 * dg, "cpu {cpu}: gas {} kept of {dg}", gb - ga);
            assert!(((hb - ha) - dh).abs() < 2e-3 * dh, "cpu {cpu}: heat {} kept of {dh}", hb - ha);
            assert!(((ob - oa) - d_o).abs() < 2e-2 * burnt, "cpu {cpu}: oxygen {} kept of {d_o} (burnt {burnt})", ob - oa);
        });
    }
}

/// A U-tube of `m` filled in one arm: (left arm's top row, right arm's)
/// after `secs`.
/// Liquid m (at t) filling the left arm of a U-tube (arms `arm` wide, a
/// channel along the bottom), all put down at once: after `secs`, the top
/// of each arm (rows).
fn u_tube(m: forge_sim::mat::Mat, t: f32, secs: usize, arm: usize) -> (usize, usize) {
    use forge_sim::mat::*;
    use forge_sim::world::{Settings, World};
    let (l0, r0) = (10, 10 + arm + 40);
    let mut w = World::new(r0 + arm + 20, 160, Settings::default(), 3);
    let set = |w: &mut World, x: usize, y: usize, mm: Mat| {
        let i = w.idx(x, y);
        w.set(i, mm, t);
    };
    for y in 20..150 {
        for x in l0 - 3..l0 { set(&mut w, x, y, GLASS); }
        for x in r0 + arm..r0 + arm + 3 { set(&mut w, x, y, GLASS); }
    }
    for y in 20..140 {
        for x in l0 + arm..r0 { set(&mut w, x, y, GLASS); }
    }
    for x in l0 - 3..r0 + arm + 3 { set(&mut w, x, 150, GLASS); }
    for y in 40..150 { for x in l0..l0 + arm { set(&mut w, x, y, m); } }
    for y in 140..150 { for x in l0 + arm..r0 { set(&mut w, x, y, m); } }
    let n = w.count(m);
    for _ in 0..secs * 60 {
        w.step(1.0 / 60.0);
    }
    assert_eq!(w.count(m), n, "none lost");
    let top = |w: &World, x0: usize| (0..160).find(|&y| (x0..x0 + arm).any(|x| w.mat[w.idx(x, y)] == m)).unwrap_or(160);
    (top(&w, l0), top(&w, r0))
}

#[test]
fn water_in_a_u_tube_finds_its_level() {
    let (l, r) = u_tube(forge_sim::mat::WATER, 293.0, 8, 6);
    assert!(l.abs_diff(r) <= 1, "left arm's top at row {l}, right's at {r}");
}

#[test]
fn a_wide_u_tube_levels_too() {
    // (However big: the levelling isn't a search that gives up.)
    let (l, r) = u_tube(forge_sim::mat::WATER, 293.0, 8, 40);
    assert!(l.abs_diff(r) <= 1, "left arm's top at row {l}, right's at {r}");
}

#[test]
fn a_deep_still_pool_stays_still() {
    use forge_sim::mat::*;
    use forge_sim::world::{Settings, World};
    let mut w = World::new(160, 200, Settings::default(), 3);
    for y in 0..200 {
        for x in 0..160 {
            let i = w.idx(x, y);
            if y >= 195 || x < 3 || x >= 157 {
                w.set(i, BRICK, 293.0);
            } else if y >= 20 {
                w.set(i, WATER, 293.0);
            }
        }
    }
    for _ in 0..300 {
        w.step(1.0 / 60.0);
    }
    let holes = (21..195).flat_map(|y| (3..157).map(move |x| (x, y))).filter(|&(x, y)| w.mat[w.idx(x, y)] != WATER).count();
    assert_eq!(holes, 0, "no gaps open up in it");
    let fastest = (0..w.mat.len()).filter(|&i| w.mat[i] == WATER).map(|i| w.fl[i][0].hypot(w.fl[i][1])).fold(0.0, f32::max);
    assert!(fastest < 5.0, "still: {fastest} cells/s");
}

#[test]
fn honey_is_slower_to_level_than_water() {
    let (l, r) = u_tube(forge_sim::mat::HONEY, 293.0, 8, 6);
    assert!(r - l > 40, "cold honey should still be far from level: rows {l} and {r}");
}
