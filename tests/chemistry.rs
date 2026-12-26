//! Alloys, oil, lithium, devices, undo.
use forge_sim::mat::*;
use forge_sim::world::{Atmosphere, Brush, Edges, Gravity, Settings, World};

fn world(w: usize, h: usize, f: impl FnOnce(&mut Settings)) -> World {
    let mut s = Settings::default();
    s.edges = Edges::Solid;
    f(&mut s);
    World::new(w, h, s, 11)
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

#[test]
fn molten_copper_and_tin_make_bronze() {
    let mut w = world(40, 40, |s| {
        s.atmosphere = Atmosphere::Argon;
        s.radiation = false;
    });
    fill(&mut w, 0, 35, 40, 40, BRICK, 1500.0);
    fill(&mut w, 10, 20, 30, 33, MOLTEN_COPPER, 1500.0);
    fill(&mut w, 10, 33, 30, 35, MOLTEN_TIN, 1500.0);
    run(&mut w, 120);
    let alloys: Vec<usize> = (0..w.mat.len()).filter(|&i| w.mat[i] == MOLTEN_ALLOY || w.mat[i] == ALLOY).collect();
    assert!(alloys.len() > 100, "mixed: {}", alloys.len());
    let names: std::collections::HashSet<String> = alloys.iter().map(|&i| w.name(i)).collect();
    assert!(names.iter().any(|n| n.contains("bronze")), "{names:?}");
}

#[test]
fn heater_holds_its_temperature_and_warms_its_neighbours() {
    let mut w = world(30, 30, |s| s.atmosphere = Atmosphere::Vacuum);
    let i = w.idx(15, 15);
    w.set_aux(i, HEATER, 1000.0, 1000);
    let j = w.idx(16, 15);
    w.set(j, IRON, 293.0);
    run(&mut w, 120);
    assert_eq!(w.t[i], 1000.0);
    assert!(w.t[j] > 400.0, "{}", w.t[j]);
}

#[test]
fn spawner_drain_and_pump() {
    // Spawner copies the water touching it.
    let mut w = world(30, 30, |s| s.gravity = Gravity::Off);
    let s = w.idx(15, 15);
    w.set(s, SPAWNER, 293.0);
    let j = w.idx(16, 15);
    w.set(j, WATER, 293.0);
    run(&mut w, 30);
    assert!(w.count(WATER) > 2);

    // Drain eats what touches it.
    let mut w = world(30, 30, |_| {});
    fill(&mut w, 0, 29, 30, 30, DRAIN, 293.0);
    fill(&mut w, 10, 10, 20, 20, SAND, 293.0);
    run(&mut w, 200);
    assert_eq!(w.count(SAND), 0);

    // A pump line lifts water up out of a pool.
    let mut w = world(30, 40, |_| {});
    fill(&mut w, 0, 35, 30, 40, WATER, 293.0);
    for y in 10..36 {
        let i = w.idx(5, y);
        w.set_aux(i, PUMP, 293.0, 3); // up
    }
    fill(&mut w, 6, 0, 7, 12, STONE, 293.0); // a basin to hold what comes out
    fill(&mut w, 0, 11, 5, 12, STONE, 293.0);
    run(&mut w, 120);
    let above = (0..w.mat.len()).filter(|&i| w.mat[i] == WATER && i / w.w < 30).count();
    assert!(above > 20, "pumped up: {above}");
}

#[test]
fn crude_boils_to_fractions_and_leaves_tar() {
    let mut w = world(30, 30, |s| {
        s.atmosphere = Atmosphere::Nitrogen;
        s.gravity = Gravity::Off;
    });
    fill(&mut w, 10, 10, 20, 20, CRUDE, 460.0);
    for x in 8..22 {
        for y in [9, 20] {
            let i = w.idx(x, y);
            w.set_aux(i, HEATER, 700.0, 700);
        }
    }
    run(&mut w, 600);
    assert!(w.count(OIL_VAPOUR) + w.count(GASOLINE) + w.count(KEROSENE) + w.count(DIESEL) > 10, "boiled");
    // (A quarter of what boils leaves tar: some, by chance.)
    assert!(w.count(TAR) > 0, "tar left: {} (crude {})", w.count(TAR), w.count(CRUDE));
    let grades: std::collections::HashSet<u16> = (0..w.mat.len()).filter(|&i| w.mat[i] == OIL_VAPOUR).map(|i| w.aux[i]).collect();
    assert!(!grades.is_empty(), "{grades:?}");
}

#[test]
fn vapour_condenses_by_its_grade() {
    let mut w = world(10, 10, |s| {
        s.atmosphere = Atmosphere::Nitrogen;
        s.gravity = Gravity::Off;
    });
    for (x, g) in [(2, 0u16), (5, 2)] {
        let i = w.idx(x, 5);
        w.set_aux(i, OIL_VAPOUR, 300.0, g);
    }
    run(&mut w, 200);
    assert_eq!(w.count(GASOLINE), 1);
    assert_eq!(w.count(DIESEL), 1);
}

#[test]
fn lithium_fizzes_in_water() {
    let mut w = world(30, 30, |s| s.atmosphere = Atmosphere::Nitrogen);
    fill(&mut w, 0, 20, 30, 30, WATER, 293.0);
    fill(&mut w, 12, 18, 16, 22, LITHIUM, 293.0);
    run(&mut w, 300);
    assert!(w.count(HYDROGEN) > 0 || w.count(STEAM) > 0, "made hydrogen");
}

#[test]
fn undo_restores() {
    let mut w = world(20, 20, |_| {});
    let snap = w.snapshot();
    w.paint(10.0, 10.0, 3.0, false, &Brush::of(STONE));
    assert!(w.count(STONE) > 0);
    assert!(w.restore(&snap));
    assert_eq!(w.count(STONE), 0);
}

#[test]
fn fill_and_rect() {
    let mut w = world(20, 20, |_| {});
    w.paint_rect((2.0, 2.0), (5.0, 5.0), &Brush::of(STONE));
    assert_eq!(w.count(STONE), 16);
    w.fill(3, 3, &Brush::of(BRICK));
    assert_eq!(w.count(BRICK), 16);
    assert_eq!(w.count(STONE), 0);
}

#[test]
fn fire_lights_wood_in_air_not_in_argon() {
    let lit = |a: Atmosphere| {
        let mut w = world(40, 40, |s| s.atmosphere = a);
        fill(&mut w, 0, 35, 40, 40, STONE, 293.0);
        fill(&mut w, 15, 25, 25, 35, WOOD, 293.0);
        fill(&mut w, 14, 22, 26, 25, FIRE, 1400.0);
        run(&mut w, 300);
        (0..w.mat.len()).filter(|&i| w.mat[i] == WOOD && w.fuel[i] < 1.0).count() + w.count(CHARCOAL) + w.count(ASH)
    };
    let air = lit(Atmosphere::Air);
    let argon = lit(Atmosphere::Argon);
    assert!(air > 5, "lit in air: {air}");
    assert_eq!(argon, 0, "not in argon");
}

#[test]
fn gasoline_lights_from_a_flame_at_room_temperature() {
    let mut w = world(40, 40, |_| {});
    fill(&mut w, 0, 30, 40, 40, GASOLINE, 293.0);
    run(&mut w, 30);
    assert_eq!(w.count(GASOLINE), 400, "doesn't light by itself");
    fill(&mut w, 18, 28, 22, 30, FIRE, 1400.0);
    run(&mut w, 600);
    assert!(w.count(GASOLINE) < 380, "burnt: {}", w.count(GASOLINE));
}

#[test]
fn save_and_load_round_trip() {
    let mut w = world(50, 40, |s| s.atmosphere = Atmosphere::Argon);
    fill(&mut w, 0, 35, 50, 40, STONE, 293.0);
    fill(&mut w, 10, 20, 20, 30, metal_molten(1), 1500.0); // copper
    fill(&mut w, 20, 20, 30, 30, metal_molten(5), 1500.0); // tin
    run(&mut w, 200);
    let p = std::env::temp_dir().join(format!("forge-test-{}.forge", std::process::id()));
    forge_sim::save::save(&w, &p).unwrap();
    let v = forge_sim::save::load(&p, 1).unwrap();
    std::fs::remove_file(&p).ok();
    assert_eq!((v.w, v.h), (w.w, w.h));
    assert_eq!(v.mat, w.mat);
    assert_eq!(v.t, w.t);
    assert_eq!(v.aux, w.aux);
    assert_eq!(v.settings.atmosphere, Atmosphere::Argon);
    assert_eq!(v.alloys.list.len(), w.alloys.list.len());
    for i in 0..w.mat.len() {
        if is_alloy(w.mat[i]) {
            assert_eq!(v.alloys.get(v.aux[i]).comp, w.alloys.get(w.aux[i]).comp);
        }
    }
}

/// A pool fire burns its fuel down, and nothing gets hotter than a flame:
/// gasoline boiling off beside the flame, the hot thin gas it makes, the
/// gaps in what chars: none of it runs away (one lit puddle setting the
/// whole world at a million K).
#[test]
fn a_pool_fire_burns_down_and_never_runs_away() {
    let mut w = world(200, 120, |_| {});
    fill(&mut w, 0, 110, 200, 120, STONE, 293.0);
    fill(&mut w, 60, 106, 140, 110, GASOLINE, 293.0);
    fill(&mut w, 40, 96, 55, 110, WOOD, 293.0);
    fill(&mut w, 95, 103, 105, 106, FIRE, 1300.0);
    let start = w.count(GASOLINE);
    let mut hottest = 0.0f32;
    for _ in 0..900 {
        run(&mut w, 1);
        for i in 0..w.mat.len() {
            let t = if w.gd[i] >= 0.0 { w.gt[i].max(w.t[i]) } else { w.t[i] };
            hottest = hottest.max(t);
        }
    }
    assert!(hottest < 2600.0, "nothing hotter than a flame: {hottest} K");
    assert!(w.count(GASOLINE) < start / 4, "burnt down: {} of {start} left", w.count(GASOLINE));
}

/// A pump carries what it pumps, not the gas where it puts it: water
/// pumped up into a box of hot air leaves that air in the box (swapped
/// whole, a cell of it came back down to the pump's inlet with every drop:
/// the air there grew hot, the box's charge leaked away).
#[test]
fn a_pump_leaves_the_gas_where_it_is() {
    let mut w = world(40, 60, |_| {});
    fill(&mut w, 0, 50, 40, 60, WATER, 293.0);
    // A shut box above, its air at 600 K.
    fill(&mut w, 10, 5, 31, 6, STONE, 293.0);
    fill(&mut w, 10, 19, 31, 20, STONE, 293.0);
    fill(&mut w, 10, 5, 11, 20, STONE, 293.0);
    fill(&mut w, 30, 5, 31, 20, STONE, 293.0);
    for y in 6..19 {
        for x in 11..30 {
            let i = w.idx(x, y);
            w.gt[i] = 600.0;
            w.t[i] = 600.0;
            w.gd[i] = 293.15 / 600.0;
            w.pr[i] = 1.0;
        }
    }
    for y in 19..51 {
        let i = w.idx(20, y);
        w.set_aux(i, PUMP, 293.0, 3); // up
    }
    run(&mut w, 120);
    let pumped = (0..w.mat.len()).filter(|&i| w.mat[i] == WATER && i / w.w < 19).count();
    assert!(pumped > 10, "pumped up into the box: {pumped}");
    // (The mean: with stiff gas, a cell or two by the churning surface
    // warms some, the heat drawn from round about; the box's hot air
    // brought down would warm the lot.)
    let (mut heat, mut gas) = (0.0f32, 0.0f32);
    for y in 30..50 {
        for x in 15..26 {
            let i = w.idx(x, y);
            if w.mat[i] == EMPTY {
                heat += w.gd[i] * w.gt[i];
                gas += w.gd[i];
            }
        }
    }
    let mean = heat / gas;
    assert!(mean < 305.0, "the air by the inlet stays cool: {mean:.0} K");
}

/// The jet engine scene lights: its combustor runs hot and the jet out
/// of its nozzle is hot and fast.
#[test]
fn the_jet_engine_runs() {
    let mut w = World::new(777, 450, Settings::default(), 1);
    forge_sim::scenes::load(&mut w, 10);
    let find = |w: &World, m| (0..w.mat.len()).find(|&i| w.mat[i] == m).unwrap();
    let (flow, therm) = (find(&w, FLOW_SENSOR), find(&w, AIR_THERMOMETER));
    let (mut fast, mut hot) = (0.0f32, 0.0f32);
    for _ in 0..360 {
        w.step(1.0 / 60.0);
        fast = fast.max((w.u[flow].powi(2) + w.v[flow].powi(2)).sqrt() * DX);
        hot = hot.max(w.gt[therm]);
    }
    assert!(fast > 1.5, "a jet out of the nozzle: {fast:.2} m/s");
    assert!(hot > 393.0, "and hot: {:.0} °C", hot - 273.15);
}

#[test]
fn hot_brass_boils_its_zinc_away() {
    // Brass held above zinc's boiling point (907 °C) but below copper's:
    // the zinc boils out of it (as zinc vapour, which condenses back to
    // zinc where it cools) and copper is left.
    use forge_sim::alloy;
    let mut w = world(60, 60, |s| {
        s.atmosphere = Atmosphere::Argon;
        s.radiation = false;
    });
    for x in 0..60 {
        for y in 55..60 {
            let i = w.idx(x, y);
            w.set_aux(i, HEATER, 1700.0, 1700);
        }
    }
    let brass = alloy::PRESETS.iter().position(|p| p.0 == "Brass").unwrap();
    let id = w.alloys.id(alloy::preset(brass));
    for y in 45..55 {
        for x in 10..50 {
            let i = w.idx(x, y);
            w.set_aux(i, MOLTEN_ALLOY, 1700.0, id);
        }
    }
    let zn = 7;
    let share = |w: &World| {
        let (mut z, mut n) = (0.0f32, 0.0f32);
        for i in 0..w.mat.len() {
            if w.mat[i] == MOLTEN_ALLOY || w.mat[i] == ALLOY {
                z += w.alloys.get(w.aux[i]).comp[zn] as f32 / alloy::UNITS as f32;
                n += 1.0;
            } else if w.mat[i] == metal_molten(1) || w.mat[i] == metal_solid(1) {
                n += 1.0;
            }
        }
        z / n.max(1.0)
    };
    assert!((share(&w) - 0.3).abs() < 0.01);
    run(&mut w, 900);
    let zinc = (0..w.mat.len()).filter(|&i| [metal_vapour(zn), metal_molten(zn), metal_solid(zn)].contains(&w.mat[i])).count();
    let copper = (0..w.mat.len()).filter(|&i| w.mat[i] == metal_molten(1) || w.mat[i] == metal_solid(1)).count();
    assert!(zinc > 20, "zinc boiled off: {zinc} cells");
    assert!(copper > 20, "copper left: {copper} cells");
    assert!(share(&w) < 0.2, "the melt has less zinc: {:.2}", share(&w));
}

#[test]
fn boiling_brass_never_gets_hotter_than_its_heater() {
    // (Molten copper mixing back into molten brass used to heat it: the
    // alloy took its metals' solid specific heats. Hot brass ran away,
    // its copper shooting past 2000 K.)
    use forge_sim::alloy;
    let mut w = world(60, 60, |s| s.atmosphere = Atmosphere::Argon);
    for x in 0..60 {
        for y in 55..60 {
            let i = w.idx(x, y);
            w.set_aux(i, HEATER, 1300.0, 1300);
        }
    }
    let brass = alloy::PRESETS.iter().position(|p| p.0 == "Brass").unwrap();
    let id = w.alloys.id(alloy::preset(brass));
    for y in 45..55 {
        for x in 10..50 {
            let i = w.idx(x, y);
            w.set_aux(i, ALLOY, 293.0, id);
        }
    }
    let mut hottest = 0.0f32;
    for _ in 0..60 * 50 {
        w.step(1.0 / 60.0);
        hottest = (0..w.mat.len()).filter(|&i| w.mat[i] != HEATER && w.mat[i] != EMPTY).map(|i| w.t[i]).fold(hottest, f32::max);
    }
    // (A little over at most: supercooled copper freezing gives off its
    // latent heat at 1358 K, and a cell boiling overshoots by a step.)
    assert!(hottest < 1450.0, "got to {hottest:.0} K on a 1300 K heater");
    let zinc = (0..w.mat.len()).filter(|&i| w.mat[i] == metal_vapour(7)).count();
    assert!(zinc > 10, "zinc boiled off: {zinc}");
}

#[test]
fn tar_cracked_in_a_sealed_flask_keeps_its_gases() {
    // Heavy oil cracks into lighter and into gas (propane, methane,
    // hydrogen). Once the flask's air is used up, the vapour is too rich
    // to burn, so the gases stay. (And the gas in the coke bed under the
    // tar bubbles out: kept, it compounded to 400 atm and the gas step
    // blew up.)
    let mut w = world(80, 80, |_| {});
    for y in 20..61 {
        fill(&mut w, 9, y, 10, y + 1, GLASS, 293.0);
        fill(&mut w, 70, y, 71, y + 1, GLASS, 293.0);
    }
    fill(&mut w, 9, 20, 71, 21, GLASS, 293.0);
    fill(&mut w, 9, 61, 71, 62, GLASS, 293.0);
    for x in 9..71 {
        let i = w.idx(x, 62);
        w.set_aux(i, HEATER, 900.0, 900);
    }
    fill(&mut w, 10, 48, 70, 61, TAR, 293.0);
    let glass = w.count(GLASS);
    let mut pmax = 0.0f32;
    for _ in 0..60 * 40 {
        w.step(1.0 / 60.0);
        pmax = (0..w.mat.len()).filter(|&i| w.gd[i] >= 0.0).map(|i| w.pr[i]).fold(pmax, f32::max);
    }
    let gases = w.count(PROPANE) + w.count(METHANE) + w.count(HYDROGEN);
    assert!(w.count(TAR) < 780 - 60, "cracked: {} of 780 tar left", w.count(TAR));
    assert!(gases >= 5, "cracked gas kept: {gases}");
    assert!(pmax < 30.0, "pressure: {pmax:.1} atm");
    assert_eq!(w.count(GLASS), glass, "the flask held");
}
