//! A fingerprint of the world after each scene (and any saves given) has
//! run a while: every cell's every field and every body, bit for bit. A
//! change meant to keep behaviour must leave it unchanged.
//!
//!   cargo run --release --example fingerprint -- [steps] [save files...]
use forge_sim::world::{Settings, World};

fn fnv(h: &mut u64, bytes: &[u8]) {
    for &b in bytes {
        *h ^= b as u64;
        *h = h.wrapping_mul(0x100000001b3);
    }
}

fn print(name: &str, w: &World) {
    let mut h = 0xcbf29ce484222325u64;
    // (Ids under 256 as the byte they were: fingerprints from before
    // materials were two bytes still compare.)
    for &m in &w.mat {
        if m < 256 {
            fnv(&mut h, &[m as u8]);
        } else {
            fnv(&mut h, &m.to_le_bytes());
        }
    }
    for v in [&w.t, &w.gt, &w.gd, &w.pr, &w.u, &w.v, &w.o2, &w.soot, &w.fuel, &w.latent] {
        for x in v.iter() {
            fnv(&mut h, &x.to_bits().to_le_bytes());
        }
    }
    for x in &w.aux {
        fnv(&mut h, &x.to_le_bytes());
    }
    for x in &w.body {
        fnv(&mut h, &x.to_le_bytes());
    }
    for b in &w.bodies.list {
        for f in [b.pos.x, b.pos.y, b.vel.x, b.vel.y, b.angle, b.omega] {
            fnv(&mut h, &f.to_bits().to_le_bytes());
        }
    }
    let gas: f64 = w.gd.iter().filter(|&&g| g > 0.0).map(|&g| g as f64).sum();
    println!("{name:<28} {h:016x}  gas {gas:.3}");
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let steps: usize = a.get(1).and_then(|s| s.parse().ok()).unwrap_or(300);
    for k in 0..forge_sim::scenes::SCENES.len() {
        let mut w = World::new(600, 340, Settings::default(), 7);
        forge_sim::scenes::load(&mut w, k);
        for _ in 0..steps {
            w.step(1.0 / 60.0);
        }
        print(forge_sim::scenes::SCENES[k].0, &w);
    }
    for p in a.iter().skip(2) {
        let mut w = forge_sim::save::load(std::path::Path::new(p), 7).unwrap();
        for _ in 0..steps {
            w.step(1.0 / 60.0);
        }
        print(&forge_sim::save::name(std::path::Path::new(p)), &w);
    }
}
