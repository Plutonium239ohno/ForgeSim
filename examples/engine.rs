//! Run the engine scene headless and print how it goes.
use forge_sim::scenes;
use forge_sim::world::{Settings, World};
fn main() {
    let secs: usize = std::env::args()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(10);
    let mut w = World::new(778, 450, Settings::default(), 1);
    scenes::load(&mut w, 0);
    w.clear();
    let floor = 6;
    for y in 450 - floor..450 {
        for x in 0..778 {
            let i = w.idx(x, y);
            w.set(i, forge_sim::mat::STONE, 293.0);
        }
    }
    let e = scenes::engine(&mut w, 389, 450 - floor as i32).expect("engine");
    if let Ok(n) = std::env::var("STEPS") {
        for k in 0..n.parse::<usize>().unwrap() {
            w.step(1.0 / 60.0);
            let f = w.bodies.get(e.flywheel).unwrap();
            let pi = w.bodies.get(e.piston).map(|b| b.pos.y).unwrap_or(-1.0);
            let (mut pm, mut at) = (0.0f32, 0);
            for j in 0..w.mat.len() { if w.open_mask_at(j) && !w.sealed[j] && w.pr[j] > pm { pm = w.pr[j]; at = j; } }
            let (cx, cy) = (e.chamber % w.w, e.chamber / w.w);
            let (mut vmax, mut nv, mut nf, mut gmax) = (0.0f32, 0, 0, 0.0f32);
            for y in cy.saturating_sub(12)..cy + 30 { for x in cx - 10..cx + 10 { let j = w.idx(x, y); if w.body[j] != 0 { continue; } if w.mat[j] == forge_sim::mat::ALCOHOL_VAPOUR { nv += 1; vmax = vmax.max(w.t[j]); } if w.mat[j] == forge_sim::mat::FIRE { nf += 1; } if w.open_mask_at(j) { gmax = gmax.max(w.gt[j]); } } }
            print!("vap {nv} fire {nf} gTmax {gmax:.0} ");
            if std::env::var("MAP").is_ok() && k % 10 == 9 {
                for y in (cy - 14..cy + 44).step_by(3) { let mut l = String::new(); for x in (cx - 60..cx + 40).step_by(2) { let j = w.idx(x, y); l += &if w.body[j] != 0 { "B".to_string() } else if !w.open_mask_at(j) { "#".to_string() } else { format!("{}", ((w.pr[j] - 1.0) * 5.0).clamp(0.0, 9.0) as u8) }; } eprintln!("{l}"); }
                eprintln!("room p far: {:.3} {:.3}", w.pr[w.idx(100, 100)], w.pr[w.idx(700, 300)]);
            }
            println!("k={k} rpm={:6.1} piston_y={pi:6.1} chamber p={:.2} gd={:.2} T={:.0} sealed={} | open pmax {pm:.2} at ({},{}) {}", f.rpm(), w.pr[e.chamber], w.gd[e.chamber], w.t_gas_or_vapour(e.chamber), w.sealed[e.chamber], at % w.w, at / w.w, forge_sim::mat::get(w.mat[at]).name);
        }
        return;
    }
    let t0 = std::time::Instant::now();
    for s in 0..secs * 4 {
        let (mut pmax, mut pmin) = (0.0f32, 99.0f32);
        for _ in 0..15 {
            w.step(1.0 / 60.0);
            let p = w.pr[e.chamber];
            pmax = pmax.max(p);
            pmin = pmin.min(p);
        }
        let f = w.bodies.get(e.flywheel).unwrap();
        let pi = w.bodies.get(e.piston).map(|b| b.pos.y).unwrap_or(-1.0);
        let vap = w
            .mat
            .iter()
            .filter(|&&m| m == forge_sim::mat::ALCOHOL_VAPOUR)
            .count();
        let jd: f32 = w
            .bodies
            .joints
            .iter()
            .filter_map(|j| w.bodies.joint_points(j))
            .map(|(a, b)| a.sub(b).len())
            .fold(0.0, f32::max);
        println!(
            "t={:.2}s rpm={:6.1} ang={:6.2} piston_y={:6.1} p={:.2}..{:.2} gt={:5.0} vap={vap} sealed={} joint_err={jd:.2} bodies={}",
            (s + 1) as f32 / 4.0,
            f.rpm(),
            f.angle,
            pi,
            pmin,
            pmax,
            w.gt[e.chamber],
            w.sealed[e.chamber],
            w.bodies.list.len()
        );
    }
    eprintln!(
        "{:.1} ms/step",
        t0.elapsed().as_secs_f64() * 1000.0 / (secs * 60) as f64
    );
}
