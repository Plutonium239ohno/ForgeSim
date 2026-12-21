//! Heat: conduction between neighbouring cells (each material at its real
//! conductivity), exchange with the gas, thermal radiation across empty
//! space, and changes of phase with their latent heat.
//!
//! Cells are DX cubes: two touching cells exchange G·ΔT watts with
//! G = k·DX² / DX = k·DX (k the harmonic mean of theirs).

use crate::mat::{self, Kind, DX, EMPTY, FACE};
use crate::world::{Edges, World};
use rayon::prelude::*;

const SIGMA: f32 = 5.670_374e-8;
/// No pair may move more than this share of what would even them out in
/// one step (each cell has four pairs: their sum stays below 1, stable).
const LIMIT: f32 = 0.2;

/// Heat moved from a (temperature ta, capacity ca) to b in time dt over
/// conductance g, kept stable. Exactly antisymmetric in (a, b), so cells
/// working it out from either side agree to the bit.
#[inline]
fn flow(g: f32, dt: f32, ta: f32, tb: f32, ca: f32, cb: f32) -> f32 {
    let q = g * dt * (ta - tb);
    let even = (ta - tb) * (ca * cb / (ca + cb));
    if even > 0.0 { q.min(LIMIT * even) } else { q.max(LIMIT * even) }
}

/// Convective heat transfer coefficient between a surface and the gas
/// (W/m²K): still gas ~10, faster flow more (speed in cells/s).
#[inline]
fn h_conv(speed: f32) -> f32 {
    12.0 + 0.3 * speed
}

#[inline]
fn speed(w: &World, i: usize) -> f32 {
    (w.u[i] * w.u[i] + w.v[i] * w.v[i]).sqrt()
}

#[inline]
fn gas_amount(gd: &[f32], i: usize) -> f32 {
    gd[i].clamp(0.05, 50.0)
}

/// Materials that hold gas inside them (vapours, fans, turbines) trade
/// heat with it.
#[inline]
fn holds_gas(m: mat::Mat) -> bool {
    m != EMPTY && mat::gas_open(m)
}

pub fn conduct(w: &mut World, dt: f32) {
    let gas_on = w.gas_active();
    let cg = w.gas_capacity();
    let kg = w.settings.atmosphere.gas().k;
    let (width, h, n) = (w.w, w.h, w.mat.len());
    let wrap = w.settings.edges == Edges::Wrap;
    // Each cell's heat capacity and conductivity, worked out once.
    let mut cap = std::mem::take(&mut w.scratch);
    let mut cond = std::mem::take(&mut w.scratch2);
    cap.resize(n, 0.0);
    cond.resize(n, 0.0);
    {
        let wr: &World = w;
        cap.par_chunks_mut(width).zip(cond.par_chunks_mut(width)).enumerate().for_each(|(y, (cr, kr))| {
            for x in 0..width {
                let i = y * width + x;
                if wr.mat[i] == EMPTY {
                    cr[x] = cg * wr.gas_amount(i);
                    kr[x] = 0.0;
                } else {
                    cr[x] = wr.cap(i);
                    kr[x] = wr.cond(i);
                }
            }
        });
    }
    let mut de = std::mem::take(&mut w.de);
    let mut dg = std::mem::take(&mut w.scratch3);
    de.resize(n, 0.0);
    dg.resize(n, 0.0);
    {
        let wr: &World = w;
        let (cap, cond) = (&cap, &cond);
        de.par_chunks_mut(width).zip(dg.par_chunks_mut(width)).enumerate().for_each(|(y, (er, gr))| {
            let row = y * width;
            let up = if y > 0 { Some(row - width) } else if wrap { Some((h - 1) * width) } else { None };
            let dn = if y + 1 < h { Some(row + width) } else if wrap { Some(0) } else { None };
            for x in 0..width {
                let i = row + x;
                let (mut e, mut g) = (0.0, 0.0);
                let mi = wr.mat[i];
                let empty_i = mi == EMPTY;
                // The gas in it (or beside it): its heat capacity goes as
                // how much of it there is.
                let cgi = cg * wr.gas_amount(i);
                let (ti, ci, ki) = if empty_i { (wr.gt[i], cgi, 0.0) } else { (wr.t[i], cap[i], cond[i]) };
                if gas_on && holds_gas(mi) {
                    let q = flow(4.0 * h_conv(speed(wr, i)) * FACE, dt, ti, wr.gt[i], ci, cgi);
                    e -= q;
                    g += q;
                }
                let r = if x + 1 < width { Some(i + 1) } else if wrap { Some(row) } else { None };
                let l = if x > 0 { Some(i - 1) } else if wrap { Some(row + width - 1) } else { None };
                for j in [r, l, dn.map(|d| d + x), up.map(|u| u + x)].into_iter().flatten() {
                    let empty_j = wr.mat[j] == EMPTY;
                    match (empty_i, empty_j) {
                        (false, false) => {
                            let kj = cond[j];
                            let gk = 2.0 * (ki * kj) / (ki + kj).max(1e-9) * DX;
                            e -= flow(gk, dt, ti, wr.t[j], ci, cap[j]);
                        }
                        (true, true) => {
                            if gas_on {
                                // Gas to gas: conduction plus small-scale mixing.
                                g -= flow(kg * DX * 4.0, dt, ti, wr.gt[j], cgi, cap[j]);
                            }
                        }
                        (false, true) => {
                            if gas_on {
                                e -= flow(h_conv(speed(wr, j)) * FACE, dt, ti, wr.gt[j], ci, cap[j]);
                            }
                        }
                        (true, false) => {
                            if gas_on {
                                g -= flow(h_conv(speed(wr, i)) * FACE, dt, ti, wr.t[j], cgi, cap[j]);
                            }
                        }
                    }
                }
                er[x] = e;
                gr[x] = g;
            }
        });
    }
    // Apply (in parallel; each cell only its own).
    {
        let (mats, de, dg, cap, gd) = (&w.mat, &de, &dg, &cap, &w.gd);
        w.t.par_chunks_mut(width).zip(w.gt.par_chunks_mut(width)).enumerate().for_each(|(y, (tr, gr))| {
            for x in 0..width {
                let i = y * width + x;
                if mats[i] != EMPTY {
                    if de[i] != 0.0 {
                        tr[x] = (tr[x] + de[i] / cap[i]).max(1.0);
                    }
                    if gas_on && dg[i] != 0.0 {
                        gr[x] = (gr[x] + dg[i] / (cg * gas_amount(gd, i))).max(1.0);
                    }
                } else if gas_on && (de[i] != 0.0 || dg[i] != 0.0) {
                    // (An empty cell's temperature is its gas's.)
                    gr[x] = (gr[x] + (de[i] + dg[i]) / cap[i]).max(1.0);
                    tr[x] = gr[x];
                }
            }
        });
    }
    w.de = de;
    w.scratch3 = dg;
    w.scratch = cap;
    w.scratch2 = cond;
}

/// Radiation, by sampling: each hot cell with an open face sends its
/// radiation along one random ray each step; whatever the ray hits first
/// (or the surroundings, if it leaves the world) trades heat with it by
/// the Stefan-Boltzmann law. Gas is transparent. Averaged over steps this
/// gives the right view factors; it conserves energy exactly.
pub fn radiate(w: &mut World, dt: f32) {
    const HOT: f32 = 420.0;
    const REACH: usize = 240;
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
        let ei = w.eps(i);
        let area = nf as f32 * FACE;
        let ci = w.cap(i);
        // March the ray.
        let (mut px, mut py) = (x as f32 + 0.5, y as f32 + 0.5);
        let mut hit: Option<usize> = None;
        let (wf, hf) = (w.w as f32, w.h as f32);
        for _ in 0..REACH {
            px += dx;
            py += dy;
            if px < 0.0 || py < 0.0 || px >= wf || py >= hf {
                if w.settings.edges == Edges::Wrap {
                    px = px.rem_euclid(wf);
                    py = py.rem_euclid(hf);
                } else {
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
                let ej = w.eps(j);
                let tj = w.t[j];
                let cj = w.cap(j);
                let e = ei * ej / (ei + ej - ei * ej).max(1e-3);
                // Both ends hot: each samples the pair, so each does half.
                let half = if tj >= HOT { 0.5 } else { 1.0 };
                let q = half * e * SIGMA * (ti.powi(4) - tj.powi(4)) * area * dt;
                let even = (ti - tj) * ci * cj / (ci + cj);
                let q = if even > 0.0 { q.min(0.25 * even) } else { q.max(0.25 * even) };
                w.t[i] -= q / ci;
                if mat::get(w.mat[j]).device.is_none() {
                    w.t[j] += q / cj;
                }
            }
            None => {
                // Out to the surroundings (open sky, or the walls of a
                // solid edge, both at the ambient temperature).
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
/// Does cell i touch somewhere gas can be?
fn touches_open(w: &World, i: usize) -> bool {
    let (x, y) = (i % w.w, i / w.w);
    [(1, 0), (-1, 0), (0, 1), (0, -1)].iter().any(|&(dx, dy)| w.nb(x, y, dx, dy).is_some_and(|j| mat::gas_open(w.mat[j])))
}

pub fn phases(w: &mut World) {
    w.liquid_pressure();
    for i in 0..w.mat.len() {
        let m = w.mat[i];
        if m == EMPTY {
            continue;
        }
        let x = mat::get(m);
        if x.up.is_none() && x.down.is_none() && !mat::is_alloy(m) && m != mat::OIL_VAPOUR {
            continue;
        }
        let (up, down) = w.transitions(i);
        let c = w.cap(i);
        let mass = w.mass(i);
        if let Some(up) = up {
            if w.t[i] > up.t {
                w.latent[i] += (w.t[i] - up.t) * c;
                w.t[i] = up.t;
                // A solid turning straight to gas (dry ice) does so from
                // its surface: inside, it waits (holding the heat).
                let sublimes = x.kind != Kind::Liquid && mat::get(up.to).kind == Kind::Gas;
                if w.latent[i] >= up.latent * mass && !(sublimes && !touches_open(w, i)) {
                    let extra = w.latent[i] - up.latent * mass;
                    w.mat[i] = up.to;
                    w.latent[i] = 0.0;
                    crate::chem::changed(w, i, m);
                    w.t[i] = up.t + extra / w.cap(i);
                    continue;
                }
            } else if w.latent[i] > 0.0 {
                let give = w.latent[i].min((up.t - w.t[i]) * c);
                w.latent[i] -= give;
                w.t[i] += give / c;
            }
        }
        if let Some(down) = down {
            if w.t[i] < down.t {
                w.latent[i] -= (down.t - w.t[i]) * c;
                w.t[i] = down.t;
                if -w.latent[i] >= down.latent * mass {
                    let extra = -w.latent[i] - down.latent * mass;
                    if x.kind == Kind::Gas && !mat::gas_open(down.to) {
                        w.vapour_condensed(i);
                    }
                    w.mat[i] = down.to;
                    w.latent[i] = 0.0;
                    crate::chem::changed(w, i, m);
                    w.t[i] = down.t - extra / w.cap(i);
                }
            } else if w.latent[i] < 0.0 {
                let take = (-w.latent[i]).min((w.t[i] - down.t) * c);
                w.latent[i] += take;
                w.t[i] -= take / c;
            }
        }
    }
}
