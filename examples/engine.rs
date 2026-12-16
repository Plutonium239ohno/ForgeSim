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
