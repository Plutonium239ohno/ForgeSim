//! Times each part of a step and prints how a scene is going.
//! args: [scene] [frames]
use forge_sim::{air, chem, devices, fire, heat, mat, motion, scenes, world::*};
use std::time::Instant;

fn main() {
    let k: usize = std::env::args().nth(1).and_then(|s| s.parse().ok()).unwrap_or(1);
    let frames: usize = std::env::args().nth(2).and_then(|s| s.parse().ok()).unwrap_or(600);
    let mut s = Settings::default();
    if std::env::args().nth(3).as_deref() == Some("oxygen") { s.atmosphere = Atmosphere::Oxygen; }
    let mut w = World::new(686, 450, s, 3);
    scenes::load(&mut w, k);
    let mut t = [0.0f64; 6];
    for f in 0..frames {
        let dt = 1.0 / 60.0;
        let dh = dt * w.settings.heat_speed;
        w.frame += 1;
        let c = Instant::now(); motion::step(&mut w); devices::step(&mut w, dt, dh); t[0] += c.elapsed().as_secs_f64();
        let c = Instant::now(); air::step(&mut w, dt); t[1] += c.elapsed().as_secs_f64();
        let c = Instant::now(); heat::conduct(&mut w, dh); t[2] += c.elapsed().as_secs_f64();
        let c = Instant::now(); heat::radiate(&mut w, dh); t[3] += c.elapsed().as_secs_f64();
        let c = Instant::now(); fire::step(&mut w, dh); t[4] += c.elapsed().as_secs_f64();
        let c = Instant::now(); chem::step(&mut w, dh); heat::phases(&mut w); devices::hold(&mut w); t[5] += c.elapsed().as_secs_f64();
        w.time += dh as f64;
        if (f + 1) % 120 == 0 {
            let fuel: Vec<usize> = (0..w.mat.len()).filter(|&i| matches!(w.mat[i], mat::COAL | mat::CHARCOAL)).collect();
            let burning = fuel.iter().filter(|&&i| w.fuel[i] < 1.0).count();
            let tmax = fuel.iter().map(|&i| w.t[i]).fold(0.0, f32::max);
            let gmax = (0..w.mat.len()).filter(|&i| w.mat[i] == 0).map(|i| w.gt[i]).fold(0.0, f32::max);
            let iron = (0..w.mat.len()).filter(|&i| w.mat[i] == mat::IRON).map(|i| w.t[i]).fold(0.0, f32::max);
            let cu = (0..w.mat.len()).filter(|&i| matches!(w.mat[i], mat::COPPER | mat::MOLTEN_COPPER)).map(|i| w.t[i]).fold(0.0, f32::max);
            let mut o2s = Vec::new();
            let mut sp = Vec::new();
            for &i in &fuel {
                if w.fuel[i] < 1.0 {
                    let (x, y) = (i % w.w, i / w.w);
                    for (dx, dy) in [(1i32, 0i32), (-1, 0), (0, 1), (0, -1)] {
                        if let Some(j) = w.nb(x, y, dx, dy) { if w.mat[j] == 0 { o2s.push(w.o2[j]); sp.push((w.u[j]*w.u[j]+w.v[j]*w.v[j]).sqrt()); } }
                    }
                }
            }
            let mo = o2s.iter().sum::<f32>() / o2s.len().max(1) as f32;
            let ms = sp.iter().sum::<f32>() / sp.len().max(1) as f32;
            let chim = { let x = w.w/2 + 50; (0..w.h).map(|y| w.v[w.idx(x, y)]).fold(0.0f32, f32::min) };
            println!("   o2 next to burning {:.3}  gas speed there {:.1}  chimney up-speed {:.1}", mo, ms, -chim);
            println!("f{:4} heat {:5.0}s fuel {} burning {} hottest fuel {:.0}K gas {:.0}K iron {:.0}K copper {:.0}K molten cu {} ash {}",
                f + 1, w.time, fuel.len(), burning, tmax, gmax, iron, cu, w.count(mat::MOLTEN_COPPER) + w.count(mat::MOLTEN_ALLOY) + w.count(mat::ALLOY), w.count(mat::ASH));
        }
    }
    let n = frames as f64 / 1000.0;
    println!("ms/frame: motion {:.2} air {:.2} conduct {:.2} radiate {:.2} fire {:.2} phases {:.2}", t[0]/n, t[1]/n, t[2]/n, t[3]/n, t[4]/n, t[5]/n);
}
