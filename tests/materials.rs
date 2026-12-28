//! Powders, iron oxides, gases, refrigerant, explosives, fans, selections.
use forge_sim::clip::{self, Clip, Region};
use forge_sim::mat::*;
use forge_sim::world::{Atmosphere, Edges, Settings, World};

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

fn mean_t(w: &World, m: Mat) -> f32 {
    let v: Vec<f32> = (0..w.mat.len()).filter(|&i| w.mat[i] == m).map(|i| w.t[i]).collect();
    v.iter().sum::<f32>() / v.len().max(1) as f32
}

#[test]
fn powders_fall_and_melt_like_their_solid() {
    let mut w = world(30, 30, |s| s.atmosphere = Atmosphere::Argon);
    let gravel = powdered(STONE).unwrap();
    fill(&mut w, 10, 2, 20, 8, gravel, 293.0);
    run(&mut w, 120);
    let low = (0..w.mat.len()).filter(|&i| w.mat[i] == gravel && i / w.w > 20).count();
    assert!(low > 40, "gravel fell: {low}");
    // Copper powder melts into molten copper.
    let cu = powdered(COPPER).unwrap();
    let mut w = world(20, 20, |s| s.atmosphere = Atmosphere::Argon);
    fill(&mut w, 5, 5, 10, 10, cu, 2000.0);
    run(&mut w, 30);
    assert!(w.count(MOLTEN_COPPER) > 0);
}

#[test]
fn iron_ore_on_hot_charcoal_gives_iron() {
    let mut w = world(30, 30, |s| s.atmosphere = Atmosphere::Argon);
    fill(&mut w, 0, 25, 30, 30, BRICK, 1400.0);
    for x in 5..25 {
        for y in 15..25 {
            let i = w.idx(x, y);
            w.set(i, if (x + y) % 2 == 0 { HEMATITE } else { CHARCOAL }, 1400.0);
        }
    }
    run(&mut w, 600);
    assert!(w.count(IRON) + w.count(MOLTEN_IRON) > 10, "iron: {}", w.count(IRON));
}

#[test]
fn iron_rusts_in_wet_air() {
    let mut w = world(40, 30, |_| {});
    fill(&mut w, 0, 20, 40, 30, IRON, 293.0);
    fill(&mut w, 10, 18, 30, 20, WATER, 293.0);
    run(&mut w, 2000);
    assert!(w.count(HEMATITE) > 0, "rust: {}", w.count(HEMATITE));
}

#[test]
fn thermite_burns_to_molten_iron_without_air() {
    let mut w = world(30, 30, |s| s.atmosphere = Atmosphere::Argon);
    fill(&mut w, 0, 25, 30, 30, BRICK, 293.0);
    fill(&mut w, 10, 18, 20, 25, THERMITE, 293.0);
    let i = w.idx(15, 18);
    w.t[i] = 1600.0;
    run(&mut w, 300);
    assert_eq!(w.count(THERMITE), 0, "all burnt");
    assert!(w.count(IRON) + w.count(MOLTEN_IRON) > 10);
    assert!(w.count(ALUMINA) > 10);
}

#[test]
fn tnt_throws_sand_and_shatters_stone() {
    let mut w = world(80, 60, |_| {});
    fill(&mut w, 0, 50, 80, 60, STONE, 293.0);
    fill(&mut w, 37, 44, 43, 50, TNT, 293.0);
    fill(&mut w, 20, 40, 30, 50, SAND, 293.0);
    let sand_before: Vec<usize> = (0..w.mat.len()).filter(|&i| w.mat[i] == SAND).collect();
    let i = w.idx(40, 46);
    w.t[i] = 700.0;
    run(&mut w, 10);
    assert_eq!(w.count(TNT), 0, "the whole charge went off");
    assert!(w.count(powdered(STONE).unwrap()) > 5, "stone shattered: {}", w.count(powdered(STONE).unwrap()));
    let moved = sand_before.iter().filter(|&&i| w.mat[i] != SAND).count();
    assert!(moved > 10, "sand thrown: {moved}");
}

#[test]
fn a_fuse_carries_fire_to_gunpowder() {
    let mut w = world(60, 20, |_| {});
    fill(&mut w, 0, 15, 60, 20, STONE, 293.0);
    fill(&mut w, 5, 14, 45, 15, FUSE, 293.0);
    fill(&mut w, 45, 10, 52, 15, GUNPOWDER, 293.0);
    let i = w.idx(5, 14);
    w.set(i, FIRE, 1400.0);
    let j = w.idx(6, 14);
    w.t[j] = 600.0;
    run(&mut w, 30);
    assert!(w.count(GUNPOWDER) > 30, "not there yet");
    run(&mut w, 900);
    assert_eq!(w.count(FUSE), 0, "fuse burnt down");
    assert!(w.count(GUNPOWDER) < 5, "powder went off: {}", w.count(GUNPOWDER));
}

#[test]
fn carbon_dioxide_sinks_and_helium_rises() {
    let mut w = world(40, 60, |_| {});
    fill(&mut w, 5, 25, 35, 35, CO2, 293.0);
    run(&mut w, 400);
    // (Gases are shares of the air: how much of it is where.)
    use forge_sim::gases::{amount, s, Gas};
    let of = |w: &World, k: usize, rows: &dyn Fn(usize) -> bool| -> f32 { (0..w.mat.len()).filter(|&i| rows(i / w.w)).map(|i| amount(w, i, Gas::S(k))).sum() };
    let (low, all) = (of(&w, s::CO2, &|y| y > 40), of(&w, s::CO2, &|_| true));
    assert!(low * 2.0 > all, "CO₂ low: {low:.0} of {all:.0}");
    let mut w = world(40, 60, |_| {});
    fill(&mut w, 5, 25, 35, 35, HELIUM, 293.0);
    run(&mut w, 400);
    let (high, all) = (of(&w, s::HE, &|y| y < 20), of(&w, s::HE, &|_| true));
    assert!(high * 2.0 > all, "helium high: {high:.0} of {all:.0}");
}

#[test]
fn liquid_nitrogen_boils_and_chills() {
    let mut w = world(30, 30, |_| {});
    fill(&mut w, 0, 25, 30, 30, COPPER, 293.0);
    fill(&mut w, 5, 20, 25, 25, LIQUID_NITROGEN, 77.0);
    run(&mut w, 300);
    assert!(w.count(NITROGEN) > 0, "boils");
    assert!(mean_t(&w, COPPER) < 280.0, "chills the copper: {}", mean_t(&w, COPPER));
}

#[test]
fn refrigerant_boils_cold_in_the_open_and_condenses_when_packed() {
    // An open puddle at room temperature boils, and holds itself (and the
    // copper under it) well below room temperature.
    let mut w = world(40, 30, |_| {});
    fill(&mut w, 0, 25, 40, 30, COPPER, 293.0);
    fill(&mut w, 5, 22, 35, 25, REFRIGERANT, 293.0);
    run(&mut w, 1500);
    assert!(w.count(REFRIGERANT_GAS) > 0, "boils");
    assert!(mean_t(&w, REFRIGERANT) < 275.0, "liquid cold: {}", mean_t(&w, REFRIGERANT));
    assert!(mean_t(&w, COPPER) < 290.0, "copper chilled: {}", mean_t(&w, COPPER));
    // In a sealed box at 30 °C (walls at 20 °C), at 3 atm it stays gas (it condenses at
    // ~2 °C there); packed to 12 atm it condenses (there it boils only at
    // ~48 °C). (Real R-134a: 7.7 bar at 30 °C.)
    for (pack, condenses) in [(3.0f32, false), (12.0, true)] {
        let mut w = world(20, 20, |_| {});
        fill(&mut w, 0, 0, 20, 20, STONE, 293.0);
        fill(&mut w, 4, 4, 16, 16, REFRIGERANT_GAS, 303.0);
        run(&mut w, 1);
        for i in 0..w.mat.len() {
            if w.gd[i] >= 0.0 {
                w.gd[i] *= pack;
                w.pr[i] *= pack;
            }
        }
        // (It condenses on the 20 °C walls, as fast as they take its heat.)
        run(&mut w, 1200);
        let n = w.count(REFRIGERANT);
        assert_eq!(n > 10, condenses, "packed ×{pack}: condensed {n}");
    }
}

#[test]
fn a_fan_blows_vapour_through_a_duct() {
    let mut s = Settings::default();
    s.edges = Edges::Void;
    let mut w = World::new(120, 40, s, 5);
    for x in 0..120 {
        for y in [10usize, 30] {
            let i = w.idx(x, y);
            w.set(i, STONE, 293.0);
        }
    }
    for y in 11..30 {
        let i = w.idx(60, y);
        w.set_aux(i, FAN, 293.0, 0);
    }
    fill(&mut w, 30, 12, 58, 29, HYDROGEN, 293.0);
    let before = w.count(HYDROGEN);
    run(&mut w, 300);
    let right = (0..w.mat.len()).filter(|&i| w.mat[i] == HYDROGEN && i % w.w > 60).count();
    let left = (0..w.mat.len()).filter(|&i| w.mat[i] == HYDROGEN && i % w.w < 60).count();
    assert!(left < before / 4, "drawn through: {left} of {before} left behind ({right} past the fan)");
}

#[test]
fn selections_turn_and_mirror() {
    let mut w = world(30, 30, |_| {});
    // An L of stone and a fan blowing right.
    fill(&mut w, 2, 2, 3, 6, STONE, 293.0);
    fill(&mut w, 2, 5, 5, 6, STONE, 293.0);
    let f = w.idx(4, 2);
    w.set_aux(f, FAN, 293.0, 0);
    let r = clip::hug(&w, Region { x: 0, y: 0, w: 10, h: 10 }).unwrap();
    assert_eq!(r, Region { x: 2, y: 2, w: 3, h: 4 });
    let c = Clip::copy(&w, r);
    let mut t = c.clone();
    t.rotate_cw();
    assert_eq!((t.w, t.h), (4, 3));
    // The fan (top right) is now bottom right, blowing down.
    let k = t.mat.iter().position(|&m| m == FAN).unwrap();
    assert_eq!((k % t.w, k / t.w), (3, 2));
    assert_eq!(t.aux[k], 1);
    for _ in 0..3 {
        t.rotate_cw();
    }
    assert_eq!(t.mat, c.mat);
    let mut m = c.clone();
    m.flip_x();
    let k = m.mat.iter().position(|&x| x == FAN).unwrap();
    assert_eq!(m.aux[k], 2, "mirrored fan blows left");
    m.place(&mut w, 20, 20);
    assert_eq!(w.count(STONE), 12);
}
