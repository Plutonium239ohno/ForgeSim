use forge_sim::mat::*;
use forge_sim::world::*;
fn show(w: &World, y0: usize, y1: usize) {
    for y in y0..y1 { let r: String = (0..120).map(|x| match w.mat[w.idx(x,y)] { 0 => ' ', WATER => '~', STONE => '#', _ => '?' }).collect(); println!("{r}"); }
}
fn main() {
    let mut s = Settings::default(); s.edges = Edges::Solid;
    let mut w = World::new(120, 60, s, 5);
    for x in 0..120 { for y in 55..60 { let i = w.idx(x, y); w.set(i, STONE, 293.0); } }
    for y in 35..55 { for x in [20, 21, 90, 91] { let i = w.idx(x, y); w.set(i, STONE, 293.0); } }
    // a hole low in the right wall
    for y in 52..54 { let i = w.idx(91, y); w.set(i, EMPTY, 293.0); let i = w.idx(90, y); w.set(i, EMPTY, 293.0); }
    let mut prev = w.mat.clone();
    for f in 0..=1500 {
        if f < 240 { for x in 28..32 { let i = w.idx(x, 21); if w.mat[i] == 0 { w.set(i, WATER, 293.0); } } }
        w.step(1.0/60.0);
        if f >= 1460 {
            // how many water cells changed place this step (twitching)
            let ch = (0..w.mat.len()).filter(|&i| (w.mat[i] == WATER) != (prev[i] == WATER)).count();
            if f % 10 == 0 { println!("f{f}: cells changed {ch}, water {}", w.count(WATER)); }
        }
        prev = w.mat.clone();
        if f == 120 || f == 1500 { println!("--- frame {f}"); show(&w, 30, 56); }
    }
}
