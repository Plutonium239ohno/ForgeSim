use forge_sim::mat::*;
use forge_sim::world::*;
fn main() {
    let mut s = Settings::default(); s.edges = Edges::Solid;
    let mut w = World::new(40, 40, s, 11);
    for y in 30..40 { for x in 0..40 { let i = w.idx(x, y); w.set(i, GASOLINE, 293.0); } }
    for _ in 0..30 { w.step(1.0/60.0); }
    for y in 27..29 { for x in 18..22 { let i = w.idx(x, y); w.set(i, FIRE, 1400.0); } }
    for f in 0..60 {
        let i = w.idx(20, 30);
        if f % 6 == 0 { println!("f{f}: fire {} gas {} vap {} surf t {:.0} fuel {:.3} o2 above {:.3} lat {:.4} above mat {}", w.count(FIRE), w.count(GASOLINE), w.count(OIL_VAPOUR), w.t[i], w.fuel[i], w.o2[w.idx(20,29)], w.latent[i], w.mat[w.idx(20,29)]); }
        w.step(1.0/60.0);
    }
}
