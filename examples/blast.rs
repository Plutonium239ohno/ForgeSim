//! A blast in a closed box (args: pressure atm, temperature K): the gas
//! must stay put, and the energy near it.
use forge_sim::world::{Settings, World};
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let p0: f32 = a.get(1).and_then(|s| s.parse().ok()).unwrap_or(20.0);
    let hot: f32 = a.get(2).and_then(|s| s.parse().ok()).unwrap_or(293.15);
    let mut st = Settings::default();
    st.gravity = forge_sim::world::Gravity::Off;
    if std::env::var("VOID").is_err() { st.edges = forge_sim::world::Edges::Solid; }
    let mut w = World::new(300, 200, st, 1);
    w.clear();
    forge_sim::air::step(&mut w, 1.0 / 60.0);
    let amb = w.settings.ambient;
    for y in 90..110 { for x in 140..160 { let i = w.idx(x, y); w.gt[i] = hot; w.t[i] = hot; w.gd[i] = p0 * amb / hot; w.pr[i] = p0; } }
    let tot = |w: &World| { let (mut g, mut pm, mut vm) = (0.0f64, 0.0f32, 0.0f32); for j in 0..w.mat.len() { if w.gd[j] > 0.0 { g += w.gd[j] as f64; pm = pm.max(w.pr[j]); vm = vm.max(w.u[j].hypot(w.v[j])); } } (g, pm, vm) };
    for s in 0..120 {
        forge_sim::air::step(&mut w, 1.0 / 60.0);
        w.frame += 1;
        if s == 119 { let mut hi = 0; let mut sp = 0.0f64; let mut et = 0.0f64; for j in 0..w.mat.len() { if w.pr[j] > 1.5 { hi += 1; } sp += w.pr[j] as f64; et += (w.gd[j] * w.gt[j]) as f64; } println!("cells P>1.5: {hi}, mean P {:.4}, energy {et:.0}", sp / w.mat.len() as f64); for y in (0..200).step_by(10) { let mut l = String::new(); for x in (0..300).step_by(6) { let j = w.idx(x, y); l += &format!("{}", ((w.pr[j] - 0.5) * 4.0).clamp(0.0, 9.0) as u8); } println!("{l}"); } }
        if s % 10 == 0 || s < 16 { let mut m = 0; for j in 0..w.mat.len() { if w.pr[j] > w.pr[m] { m = j; } } let mut tm = 0; for j in 0..w.mat.len() { if w.gt[j] > w.gt[tm] { tm = j; } } println!("   pmax at ({},{}) g {:.3} T {:.0}; Tmax {:.0} at ({},{}) g {:.4} p {:.2}", m % w.w, m / w.w, w.gd[m], w.gt[m], w.gt[tm], tm % w.w, tm / w.w, w.gd[tm], w.pr[tm]); let (g, pm, vm) = tot(&w); let et: f64 = (0..w.mat.len()).map(|j| (w.gd[j].max(0.0) * w.gt[j]) as f64).sum(); println!("s={s} gas {g:.1} pmax {pm:.2} vmax {vm:.0} energy {:.0}k", et / 1000.0); }
    }
}
