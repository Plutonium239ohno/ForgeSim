//! A save's bodies, joints and what's around them.
fn main() {
    let path = std::env::args().nth(1).unwrap();
    let w = forge_sim::save::load(std::path::Path::new(&path), 1).unwrap();
    println!("world {}x{} gravity {:?} edges {:?}", w.w, w.h, w.settings.gravity.name(), w.settings.edges as u8);
    for b in &w.bodies.list {
        let mut mats = std::collections::BTreeMap::new();
        for c in &b.cells { *mats.entry(forge_sim::mat::get(c.mat).name).or_insert(0) += 1; }
        println!("body #{} layer {} upright {} slide {:.2} pos {:.1},{:.1} vel {:.1},{:.1} om {:.2} mass {:.3} {:?}", b.id, b.layer, b.upright, b.slide, b.pos.x, b.pos.y, b.vel.x, b.vel.y, b.omega, b.mass, mats);
    }
    for j in &w.bodies.joints { println!("joint {} - {} motor {:?}", j.a, j.b, j.motor); }
    let mut mats = std::collections::BTreeMap::new();
    for i in 0..w.mat.len() { *mats.entry(forge_sim::mat::get(w.mat[i]).name).or_insert(0) += 1; }
    println!("{mats:?}");
}
