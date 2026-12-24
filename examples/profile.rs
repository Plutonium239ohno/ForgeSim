//! Time each part of a step: `profile [scene] [steps]` (scene 8 = engine;
//! SOUND=cells/s for another speed of sound).
use forge_sim::world::{Settings, World};
use forge_sim::*;
use std::time::Instant;
fn main() {
    forge_sim::threads();
    let a: Vec<String> = std::env::args().collect();
    let scene: usize = a.get(1).and_then(|s| s.parse().ok()).unwrap_or(8);
    let steps: usize = a.get(2).and_then(|s| s.parse().ok()).unwrap_or(300);
    let mut set = Settings::default();
    if let Some(c) = std::env::var("SOUND").ok().and_then(|v| v.parse().ok()) {
        set.sound = c;
    }
    let mut w = World::new(778, 450, set, 1);
    if let Ok(path) = std::env::var("SAVE") {
        w = save::load(std::path::Path::new(&path), 1).expect("load");
        if let Some(c) = std::env::var("SOUND").ok().and_then(|v| v.parse().ok()) {
            w.settings.sound = c;
        }
    } else {
        scenes::load(&mut w, scene);
    }
    for _ in 0..60 { w.step(1.0 / 60.0); }
    // (Counted from here: the first steps start the GPU, if any.)
    for t in air::TIMES.iter().chain(air::COUNTS.iter()).chain(forge_sim::airgpu::TIMES.iter()) {
        t.store(0, std::sync::atomic::Ordering::Relaxed);
    }
    let names = ["motion", "bodies", "devices", "air start", "conduct", "radiate", "fire", "chem", "phases", "air end", "hold"];
    let mut t = [0f64; 11];
    let dt = 1.0 / 60.0;
    let t0 = Instant::now();
    for _ in 0..steps {
        w.frame = w.frame.wrapping_add(1).max(1);
        w.roll();
        let dh = dt * w.settings.heat_speed;
        let mut lap = |k: usize, f: &mut dyn FnMut(&mut World), w: &mut World| { let s = Instant::now(); f(w); t[k] += s.elapsed().as_secs_f64(); };
        lap(0, &mut |w| motion::step(w), &mut w);
        lap(1, &mut |w| bodies::step(w, dt), &mut w);
        lap(2, &mut |w| devices::step(w, dt, dh), &mut w);
        // (As World::step: the air's work on the GPU while the next run.)
        let mut pending = None;
        lap(3, &mut |w| pending = air::begin(w, dt), &mut w);
        lap(4, &mut |w| heat::conduct(w, dh), &mut w);
        lap(5, &mut |w| if w.settings.radiation { heat::radiate(w, dh) }, &mut w);
        lap(6, &mut |w| fire::step(w, dh), &mut w);
        lap(7, &mut |w| chem::step(w, dh), &mut w);
        lap(8, &mut |w| heat::phases(w), &mut w);
        lap(9, &mut |w| if let Some(p) = pending.take() { air::finish(w, p) }, &mut w);
        lap(10, &mut |w| devices::hold(w), &mut w);
        w.time += dh as f64;
    }
    let total = t0.elapsed().as_secs_f64() * 1000.0 / steps as f64;
    for k in 0..11 { println!("{:9} {:6.2} ms", names[k], t[k] * 1000.0 / steps as f64); }
    println!("total     {total:6.2} ms/step");
    for (k, nme) in air::PARTS.iter().enumerate() {
        println!("  air {nme:8} {:6.2}", air::TIMES[k].load(std::sync::atomic::Ordering::Relaxed) as f64 / 1e6 / steps as f64);
    }
    let it = |k: usize| air::COUNTS[k].load(std::sync::atomic::Ordering::Relaxed) as f64 / steps as f64;
    println!("  air iterations per step: solve {:.1}, shares {:.1}", it(0), it(1));
    let solves = air_gpu_count();
    if solves > 0.0 {
        let t = |k: usize| forge_sim::airgpu::TIMES[k].load(std::sync::atomic::Ordering::Relaxed) as f64;
        let per = steps as f64;
        println!("  gpu air (ms/step): upload {:.2}, encode {:.2}, wait {:.2}, download {:.2}; rounds per step {:.2}", t(0) / 1e6 / per, t(1) / 1e6 / per, t(2) / 1e6 / per, t(3) / 1e6 / per, t(4) / solves);
    }
    let awake = w.air_awake.iter().filter(|&&a| a).count();
    println!("awake tiles {awake}/{} (air), {}/{} (world)", w.air_awake.len(), w.act.awake.iter().filter(|&&a| a).count(), w.act.awake.len());
}

fn air_gpu_count() -> f64 {
    forge_sim::airgpu::TIMES[5].load(std::sync::atomic::Ordering::Relaxed) as f64
}
