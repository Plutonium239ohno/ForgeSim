//! Run a save headless and print each body's spin and position each second.
fn main() {
    let path = std::env::args().nth(1).unwrap();
    let secs: usize = std::env::args().nth(2).and_then(|s| s.parse().ok()).unwrap_or(10);
    let mut w = forge_sim::save::load(std::path::Path::new(&path), 1).unwrap();
    for s in 0..secs * 60 {
        w.step(1.0 / 60.0);
        if s % 30 == 29 {
            let mut line = format!("t={:.1}s", (s + 1) as f32 / 60.0);
            for b in &w.bodies.list {
                line += &format!(" | #{} om {:.1} y {:.1}", b.id, b.omega, b.pos.y);
            }
            let pmax = w.pr.iter().zip(&w.gd).filter(|(_, g)| **g >= 0.0).map(|(p, _)| *p).fold(0.0f32, f32::max);
            println!("{line} | pmax {pmax:.2}");
        }
    }
}
