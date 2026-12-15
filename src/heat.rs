//! Heat: conduction between neighbouring cells (each material at its real
//! conductivity), exchange with the gas, thermal radiation across empty
//! space, and changes of phase with their latent heat.
//!
//! Cells are 1 cm cubes: two touching cells exchange G·ΔT watts with
//! G = k·(1 cm²)/(1 cm) = k × 0.01 W/K (k the harmonic mean of theirs).

use crate::mat::{self, Kind, EMPTY};
use crate::world::{Edges, World};

const SIGMA: f32 = 5.670_374e-8;
/// One face: 1 cm².
const FACE: f32 = 1e-4;
/// No pair may move more than this share of what would even them out in
/// one step (each cell has four pairs: their sum stays below 1, stable).
const LIMIT: f32 = 0.2;

/// Heat moved from a (temperature ta, capacity ca) to b in time dt over
/// conductance g, kept stable.
#[inline]
fn flow(g: f32, dt: f32, ta: f32, tb: f32, ca: f32, cb: f32) -> f32 {
    let q = g * dt * (ta - tb);
    let even = (ta - tb) * ca * cb / (ca + cb);
    if even > 0.0 { q.min(LIMIT * even) } else { q.max(LIMIT * even) }
}

/// Convective heat transfer coefficient between a surface and the gas
/// (W/m²K): still gas ~10, faster flow more.
#[inline]
fn h_conv(speed: f32) -> f32 {
    12.0 + 0.6 * speed
}

pub fn conduct(w: &mut World, dt: f32) {
    let n = w.mat.len();
    let gas_on = w.gas_active();
    let cg = w.gas_capacity();
    let kg = w.settings.atmosphere.gas().k;
    w.de.iter_mut().for_each(|x| *x = 0.0);
    // Gas energy changes (J).
    w.scratch3.iter_mut().for_each(|x| *x = 0.0);
    for i in 0..n {
        let (x, y) = (i % w.w, i / w.w);
        let mi = w.mat[i];
        // A vapour cell also trades heat with the gas it sits in.
        if gas_on && mat::get(mi).kind == Kind::Gas {
            let ci = mat::capacity(mi);
            let s = (w.u[i] * w.u[i] + w.v[i] * w.v[i]).sqrt();
            let q = flow(4.0 * h_conv(s) * FACE, dt, w.t[i], w.gt[i], ci, cg);
            w.de[i] -= q;
            w.scratch3[i] += q;
        }
        for (dx, dy) in [(1, 0), (0, 1)] {
            let Some(j) = w.nb(x, y, dx, dy) else { continue };
            let mj = w.mat[j];
            match (mi == EMPTY, mj == EMPTY) {
                (false, false) => {
                    let (a, b) = (mat::get(mi), mat::get(mj));
                    let g = 2.0 * a.k * b.k / (a.k + b.k).max(1e-9) * 0.01;
                    let q = flow(g, dt, w.t[i], w.t[j], mat::capacity(mi), mat::capacity(mj));
                    w.de[i] -= q;
                    w.de[j] += q;
                }
                (true, true) => {
                    if gas_on {
                        // Gas to gas: conduction plus small-scale mixing.
                        let q = flow(kg * 0.01 * 4.0, dt, w.gt[i], w.gt[j], cg, cg);
                        w.scratch3[i] -= q;
                        w.scratch3[j] += q;
                    }
                }
                (false, true) | (true, false) => {
                    if !gas_on {
                        continue;
                    }
                    let (m, g) = if mi != EMPTY { (i, j) } else { (j, i) };
                    let s = (w.u[g] * w.u[g] + w.v[g] * w.v[g]).sqrt();
                    let q = flow(h_conv(s) * FACE, dt, w.t[m], w.gt[g], mat::capacity(w.mat[m]), cg);
                    w.de[m] -= q;
                    w.scratch3[g] += q;
                }
            }
        }
    }
    for i in 0..n {
        let m = w.mat[i];
        if m != EMPTY && w.de[i] != 0.0 {
            w.t[i] = (w.t[i] + w.de[i] / mat::capacity(m)).max(1.0);
        }
        if gas_on && w.scratch3[i] != 0.0 {
            w.gt[i] = (w.gt[i] + w.scratch3[i] / cg).max(1.0);
        }
    }
}

/// Radiation, by sampling: each hot cell with an open face sends its
/// radiation along one random ray each step; whatever the ray hits first
/// (or the surroundings, if it leaves the world) trades heat with it by
/// the Stefan-Boltzmann law. Gas is transparent. Averaged over steps this
/// gives the right view factors; it conserves energy exactly.
pub fn radiate(w: &mut World, dt: f32) {
    const HOT: f32 = 420.0;
    const REACH: usize = 120;
    let n = w.mat.len();
    let amb = w.settings.ambient;
    let amb4 = amb.powi(4);
    let open = |w: &World, i: usize| matches!(mat::get(w.mat[i]).kind, Kind::Empty | Kind::Gas);
    for i in 0..n {
        let mi = w.mat[i];
        if mi == EMPTY || w.t[i] < HOT || mat::get(mi).kind == Kind::Gas {
            continue;
        }
        let (x, y) = (i % w.w, i / w.w);
        // Open faces.
        let mut faces = [(0i32, 0i32); 4];
        let mut nf = 0;
        for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            let o = match w.nb(x, y, dx, dy) {
                Some(j) => open(w, j),
                None => true, // facing out of the world
            };
            if o {
                faces[nf] = (dx, dy);
                nf += 1;
            }
        }
        if nf == 0 {
            continue;
        }
        // A ray out of one open face (cosine-weighted about its normal).
        let (nx, ny) = faces[w.rng.below(nf)];
        let s = w.rng.f32() * 2.0 - 1.0; // sin of the angle off the normal
        let c = (1.0 - s * s).sqrt();
        let (dx, dy) = (nx as f32 * c - ny as f32 * s, ny as f32 * c + nx as f32 * s);
        let ti = w.t[i];
        let ei = mat::get(mi).eps;
        let area = nf as f32 * FACE;
        let ci = mat::capacity(mi);
        // March the ray.
        let (mut px, mut py) = (x as f32 + 0.5, y as f32 + 0.5);
        let mut hit: Option<usize> = None;
        let mut out = false;
        let (wf, hf) = (w.w as f32, w.h as f32);
        for _ in 0..REACH {
            px += dx;
            py += dy;
            if px < 0.0 || py < 0.0 || px >= wf || py >= hf {
                if w.settings.edges == Edges::Wrap {
                    px = px.rem_euclid(wf);
                    py = py.rem_euclid(hf);
                } else {
                    out = true;
                    break;
                }
            }
            let j = py as usize * w.w + px as usize;
            if j == i {
                continue;
            }
            if !open(w, j) {
                hit = Some(j);
                break;
            }
        }
        match hit {
            Some(j) => {
                let mj = w.mat[j];
                let ej = mat::get(mj).eps;
                let tj = w.t[j];
                let e = ei * ej / (ei + ej - ei * ej).max(1e-3);
                // Both ends hot: each samples the pair, so each does half.
                let half = if tj >= HOT { 0.5 } else { 1.0 };
                let q = half * e * SIGMA * (ti.powi(4) - tj.powi(4)) * area * dt;
                let q = {
                    let cj = mat::capacity(mj);
                    let even = (ti - tj) * ci * cj / (ci + cj);
                    if even > 0.0 { q.min(0.25 * even) } else { q.max(0.25 * even) }
                };
                w.t[i] -= q / ci;
                w.t[j] += q / mat::capacity(mj);
            }
            None => {
                // Out to the surroundings (open sky, or the walls of a
                // solid edge, both at the ambient temperature). A ray
                // that ran out of reach is lost to the far surroundings
                // too.
                let _ = out;
                let q = ei * SIGMA * (ti.powi(4) - amb4) * area * dt;
                let q = if ti > amb { q.min(0.25 * (ti - amb) * ci) } else { q.max(0.25 * (ti - amb) * ci) };
                w.t[i] -= q / ci;
                w.energy_out += q as f64;
            }
        }
    }
}

/// Melting, boiling, freezing and condensing. Past its transition
/// temperature a cell stops warming (or cooling) and stores the heat
/// towards the change; when it has the latent heat, it changes.
pub fn phases(w: &mut World) {
    for i in 0..w.mat.len() {
        let m = w.mat[i];
        if m == EMPTY {
            continue;
        }
        let x = mat::get(m);
        let c = mat::capacity(m);
        let mass = mat::mass(m);
        if let Some(up) = x.up {
            if w.t[i] > up.t {
                w.latent[i] += (w.t[i] - up.t) * c;
                w.t[i] = up.t;
                if w.latent[i] >= up.latent * mass {
                    let extra = w.latent[i] - up.latent * mass;
                    w.mat[i] = up.to;
                    w.latent[i] = 0.0;
                    w.t[i] = up.t + extra / mat::capacity(up.to);
                    continue;
                }
            } else if w.latent[i] > 0.0 {
                let give = w.latent[i].min((up.t - w.t[i]) * c);
                w.latent[i] -= give;
                w.t[i] += give / c;
            }
        }
        if let Some(down) = x.down {
            if w.t[i] < down.t {
                w.latent[i] -= (down.t - w.t[i]) * c;
                w.t[i] = down.t;
                if -w.latent[i] >= down.latent * mass {
                    let extra = -w.latent[i] - down.latent * mass;
                    w.mat[i] = down.to;
                    w.latent[i] = 0.0;
                    w.t[i] = down.t - extra / mat::capacity(down.to);
                }
            } else if w.latent[i] < 0.0 {
                let take = (-w.latent[i]).min((w.t[i] - down.t) * c);
                w.latent[i] += take;
                w.t[i] -= take / c;
            }
        }
    }
}
