//! The gas: a compressible ideal gas on the cell grid. It flows around
//! solids, rises where hot (against gravity), carries its heat, oxygen and
//! smoke, and has a pressure: heat it in a closed vessel and the pressure
//! climbs; open a valve and it rushes out; burn fuel in a chamber with a
//! nozzle and it leaves as a jet. A fire draws air in under itself and
//! sends hot gas up a chimney; in weightlessness nothing rises.
//!
//! Each open cell holds an amount of gas (`gd`, in cells' worth at ambient
//! temperature and one atmosphere), which travels with it when matter
//! moves; its pressure is P = gd·T/T_ambient (atmospheres), and its heat
//! capacity goes as gd. Each step: semi-Lagrangian advection of velocity,
//! gas, temperature, oxygen and smoke (with buoyancy, drag and fans),
//! then an implicit sound-wave solve for the new pressure (stable at any
//! speed), the push of its gradient on the flow, and the warming or
//! cooling of the gas as it is squeezed or let expand. Sound is slowed
//! (a setting), but kept well above the flow's speeds: the gas is stiff, as
//! air is.

use crate::devices::DIRS;
use crate::mat::{self, Kind, DX, FAN, TURBINE, VOL};
use crate::airmg::sx;
use crate::world::{Edges, SOUND_RANGE, World};
use rayon::prelude::*;

/// Time spent in each part of the air step (ns, summed): refresh,
/// advect, set up, solve, apply.
pub static TIMES: [std::sync::atomic::AtomicU64; 6] = [const { std::sync::atomic::AtomicU64::new(0) }; 6];

fn lap(k: usize, t: &mut std::time::Instant) {
    let now = std::time::Instant::now();
    TIMES[k].fetch_add((now - *t).as_nanos() as u64, std::sync::atomic::Ordering::Relaxed);
    *t = now;
}

/// Upward push on gas at twice the ambient temperature... (cells/s²).
const BUOYANCY: f32 = 520.0;
/// Velocity damping (1/s).
const DRAG: f32 = 0.6;
/// Drag on gas pushing through the gaps of a powder (1/s): a coal bed lets
/// a draught or a fan's blast through, slowly.
const POROUS_DRAG: f32 = 60.0;
/// Fastest gas (cells/s).
const MAX_SPEED: f32 = 600.0;
/// The speed a fan blows at in the open (cells/s), and the pressure each
/// cell of fan can push against (atm): a row of fans across a duct adds up
/// to a blower that can force air through a bed of coal or into a boiler.
const FAN_SPEED: f32 = 150.0;
const FAN_HEAD: f32 = 0.015;
/// Share of the flow's speed a turbine takes, per step.
const TURBINE_DRAG: f32 = 0.2;
/// Speed of sound in gas at the ambient temperature (cells/s): 5 m/s. (The
/// default: it's a setting, `Settings::sound`.)
/// The real one (340 m/s) is 68 000 cells/s; what matters is that it's
/// well above the gas's own speeds (a fan's 150, a jet's 600 at most), so
/// moving gas is barely squeezed: a fan blowing into a closed box builds a
/// hundredth of an atmosphere and warms it a kelvin, not (as at 200) half
/// an atmosphere, the gas behind it drawn down to 130 K. A step's solve
/// reaches across the world (see airmg).
pub const SOUND: f32 = 1000.0;
/// Ratio of heat capacities (air).
pub const GAMMA: f32 = 1.4;
/// The pressure solve: sweeps of the full grid first and after each round
/// of coarse correction, and the rounds (see airmg::Mg::solve).
const FIRST_SWEEPS: usize = 6;
const SWEEPS: usize = 8;
const ROUNDS: usize = 2;
/// Pressure limits (atm).
const P_MIN: f32 = 0.01;
const P_MAX: f32 = 400.0;
/// Lightest gas the flow solve divides by (relative density).
const RHO_MIN: f32 = 0.02;

// Neighbour flags, one byte per cell: bit k (k = 0 +x, 1 −x, 2 +y, 3 −y)
// set when that neighbour is open gas, bit 4 + k when it is outside a void
// edge (one atmosphere, fresh gas). Neither: a wall.
const OPEN_BIT: u8 = 1;
const OUT_BIT: u8 = 16;

// What each cell is, for the gas (one byte per cell, from `refresh_open`).
const F_OPEN: u8 = 1;
const F_POWDER: u8 = 2;
/// A vapour (steam, fuel vapour...): the gas is the cell's own matter.
const F_VAPOUR: u8 = 4;
/// A running fan.
const F_FAN: u8 = 8;
const F_TURBINE: u8 = 16;
/// In a sealed space beside a moving body (its pressure is the space's).
const F_SEALED: u8 = 32;

/// The neighbours of the cells in row y (+x, −x, +y, −y): None across an
/// edge that doesn't wrap.
#[inline]
fn row_nbs(y: usize, width: usize, h: usize, wrap: bool) -> (Option<usize>, Option<usize>) {
    let row = y * width;
    let up = if y > 0 { Some(row - width) } else if wrap { Some((h - 1) * width) } else { None };
    let dn = if y + 1 < h { Some(row + width) } else if wrap { Some(0) } else { None };
    (up, dn)
}

#[inline]
fn nbs(x: usize, row: usize, width: usize, up: Option<usize>, dn: Option<usize>, wrap: bool) -> [Option<usize>; 4] {
    let i = row + x;
    let r = if x + 1 < width { Some(i + 1) } else if wrap { Some(row) } else { None };
    let l = if x > 0 { Some(i - 1) } else if wrap { Some(row + width - 1) } else { None };
    [r, l, dn.map(|d| d + x), up.map(|u| u + x)]
}

/// Unit vectors of the four neighbour directions.
const EX: [f32; 4] = [1.0, -1.0, 0.0, 0.0];
const EY: [f32; 4] = [0.0, 0.0, 1.0, -1.0];

/// ρ^(γ−1), for a gas amount (fast: a squeeze's warming needn't be exact
/// to the last digit, but this runs for every cell).
#[inline]
pub fn pow_k(g: f32) -> f32 {
    let g = g.clamp(0.01, 1000.0);
    // 2^(0.4·log2 g), log2 and exp2 from the bit pattern (within 1%).
    let bits = g.to_bits();
    let m = f32::from_bits((bits & 0x007f_ffff) | 0x3f80_0000) - 1.0;
    let l2 = ((bits >> 23) as i32 - 127) as f32 + m * (1.3466 - 0.3466 * m);
    let e = (GAMMA - 1.0) * l2;
    let ei = e.floor();
    let f = e - ei;
    let p = 1.0 + f * (0.6565 + f * 0.3435);
    f32::from_bits(((ei as i32 + 127) as u32) << 23) * p
}

/// r^(γ−1), the warming of gas squeezed by r (or cooling, r < 1). Exact
/// enough that squeezing and letting out again cancel: the bit-pattern
/// `pow_k` taken as a ratio was a few per cent off in its slope, more or
/// less by where the amount fell between powers of two, so a sound wave
/// through thin hot gas and dense cool gas warmed one more than it
/// cooled the other: heat from nowhere, every step.
#[inline]
pub fn squeeze_k(r: f32) -> f32 {
    let x = r - 1.0;
    if x.abs() < 0.25 {
        // (1 + x)^0.4, to x⁵ (better than 1e-5 here).
        1.0 + x * (0.4 + x * (-0.12 + x * (0.064 + x * (-0.0416 + x * 0.029_952))))
    } else {
        r.max(1e-6).powf(GAMMA - 1.0)
    }
}

/// Side of the tiles the air sleeps in.
const TILE: usize = 32;

/// Still enough to sleep: speeds (cells/s), temperature (K), smoke and
/// oxygen away from the atmosphere's, pressure differences (atm).
const EPS_V: f32 = 0.2;
const EPS_T: f32 = 0.05;
const EPS_SOOT: f32 = 1e-4;
const EPS_O2: f32 = 1e-4;
const EPS_P: f32 = 2e-4;

/// For each row of tiles, the stretches of cells (x0..x1) awake.
type Spans = Vec<Vec<(usize, usize)>>;

#[inline]
fn spans_of(s: &Spans, y: usize) -> &[(usize, usize)] {
    &s[y / TILE]
}

/// Working buffers for the air step.
#[derive(Default, Clone)]
pub struct Bufs {
    /// What each cell is (F_ flags).
    cf: Vec<u8>,
    /// The advected fields.
    nu: Vec<f32>,
    nv: Vec<f32>,
    p0: Vec<f32>,
    /// The gas each cell holds after advection, and before the step.
    ga: Vec<f32>,
    g_old: Vec<f32>,
    /// The gas's heat, its amount times its temperature, carried along by
    /// the flow: where gas mixes, the heat of each part adds up (mixing
    /// makes no heat; squeezing and expanding are the pressure step's).
    th: Vec<f32>,
    nt: Vec<f32>,
    no: Vec<f32>,
    ns: Vec<f32>,
    /// The gas temperature after advection, over the ambient.
    tg: Vec<f32>,
    /// The pressure solve (its finest grid's x: the pressure).
    mg: crate::airmg::Mg,
}

impl Bufs {
    fn fit(&mut self, w: usize, h: usize) {
        let n = w * h;
        if self.mg.levels.first().is_none_or(|l| l.w != w || l.h != h) {
            self.mg.fit(w, h);
        }
        for v in [
            &mut self.nu,
            &mut self.nv,
            &mut self.p0,
            &mut self.ga,
            &mut self.g_old,
            &mut self.th,
            &mut self.nt,
            &mut self.no,
            &mut self.ns,
            &mut self.tg,
        ] {
            if v.len() != n {
                v.clear();
                v.resize(n, 0.0);
            }
        }
        if self.cf.len() != n {
            self.cf.clear();
            self.cf.resize(n, 0);
        }
    }
}

/// How freely a cell's gas answers a pressure difference: 1 in open
/// space, little in a powder (Darcy flow through a bed).
#[inline]
fn give(cf: u8, porous: f32) -> f32 {
    if cf & F_POWDER != 0 {
        porous
    } else if cf & F_FAN != 0 {
        fan_give()
    } else {
        1.0
    }
}
/// How far a fan's gas gives to the pressure across it: its blades hold
/// it to their speed, all but this much (a blower: it builds a head of
/// pressure, but not without limit, as a pump would).
fn fan_give() -> f32 {
    1.0
}

/// How readily oxygen diffuses through an open cell (gas: freely; a
/// powder's gaps: less).
#[inline]
fn perm(cf: u8) -> f32 {
    if cf & F_POWDER != 0 { 0.75 } else { 1.0 }
}

/// Which cells the gas can be in, what each is and how its neighbours
/// stand (refreshed once per step); gas for cells newly opened (from the
/// pressure around them; vapour just boiled off a liquid is VAPOUR_GAS
/// times as much). Returns where the air is awake: tiles where it moves,
/// or differs from the still atmosphere, or has pressure differences, or
/// whose open cells changed, and the tiles around them; and the asleep
/// tiles bordering those (their values are read, not changed). The rest is
/// left as it is (still air stays so).
fn refresh_open(w: &mut World, b: &mut Bufs) -> (Spans, Spans) {
    let (width, h, n) = (w.w, w.h, w.mat.len());
    let (tw, th) = (width.div_ceil(TILE), h.div_ceil(TILE));
    let first = w.open_mask.len() != n;
    let mut m = std::mem::take(&mut w.open_mask);
    m.resize(n, true);
    let mut f = std::mem::take(&mut w.nb_buf);
    f.resize(n, 0);
    let mut gd = std::mem::take(&mut w.gd);
    gd.resize(n, 1.0);
    let amb = w.settings.ambient;
    let o2_amb = w.settings.atmosphere.gas().o2;
    let heat_on = w.settings.gas_heat;
    let void = w.settings.edges == Edges::Void;
    let wrap = w.settings.edges == Edges::Wrap;
    let lite = mat::lite();
    let wr: &World = w;
    let rows: Vec<(Vec<bool>, Vec<usize>)> = m
        .par_chunks_mut(width * TILE)
        .zip(f.par_chunks_mut(width * TILE))
        .zip(gd.par_chunks_mut(width * TILE))
        .zip(b.cf.par_chunks_mut(width * TILE))
        .zip(b.th.par_chunks_mut(width * TILE))
        .enumerate()
        .map(|(ty, ((((mc, fc), gc), cc), thc))| {
            let mut act = vec![first; tw];
            let mut opened = Vec::new();
            let base = ty * TILE * width;
            for k in 0..mc.len() {
                let i = base + k;
                let (x, y) = (k % width, ty * TILE + k / width);
                let mt = wr.mat[i];
                let lt = lite[mt as usize];
                let o = lt.open;
                let tx = x / TILE;
                if mc[k] != o || first {
                    act[tx] |= mc[k] != o;
                    if o {
                        if gc[k] < 0.0 || first {
                            opened.push(i);
                        }
                    } else {
                        gc[k] = -1.0;
                    }
                }
                mc[k] = o;
                let mut c = 0u8;
                if o {
                    c |= F_OPEN;
                    match lt.kind {
                        Kind::Powder => c |= F_POWDER,
                        Kind::Gas => c |= F_VAPOUR,
                        _ => {}
                    }
                    if mt == FAN && wr.aux[i] & crate::signals::OFF == 0 {
                        c |= F_FAN;
                    }
                    if mt == TURBINE {
                        c |= F_TURBINE;
                    }
                    if wr.sealed[i] {
                        c |= F_SEALED;
                    }
                }
                cc[k] = c;
                // The gas's heat (see `Bufs::th`).
                thc[k] = if o { wr.gt[i] * gc[k].max(1e-4) } else { amb };
                // Neighbours (from their materials: their mask may not be
                // refreshed yet).
                let (up, dn) = row_nbs(y, width, h, wrap);
                let mut bits = 0u8;
                for (d, j) in nbs(x, y * width, width, up, dn, wrap).into_iter().enumerate() {
                    match j {
                        Some(j) if lite[wr.mat[j] as usize].open => bits |= OPEN_BIT << d,
                        Some(_) => {}
                        None if void => bits |= OUT_BIT << d,
                        None => {}
                    }
                }
                fc[k] = bits;
                if o && !act[tx] {
                    let p = wr.pr[i];
                    let t = if c & F_VAPOUR != 0 { wr.t[i] } else { wr.gt[i] };
                    act[tx] = wr.u[i].abs() + wr.v[i].abs() > EPS_V
                        || (heat_on && (t - amb).abs() > EPS_T)
                        || wr.soot[i] > EPS_SOOT
                        || (wr.o2[i] - o2_amb).abs() > EPS_O2
                        || c & (F_FAN | F_TURBINE) != 0
                        || (bits & OPEN_BIT != 0 && (wr.pr[i + if x + 1 < width { 1 } else { 0 }] - p).abs() > EPS_P)
                        || (bits & (OPEN_BIT << 2) != 0 && dn.is_some_and(|d| (wr.pr[d + x] - p).abs() > EPS_P))
                        || (bits & 0xf0 != 0 && (p - 1.0).abs() > EPS_P);
                }
            }
            (act, opened)
        })
        .collect();
    w.open_mask = m;
    w.nb_buf = f;
    w.gd = gd;
    // Gas for cells newly opened: at the pressure around them (one
    // atmosphere if none), VAPOUR_GAS times that for vapour just boiled.
    // (All worked out first, then set: a cell opened beside another this
    // same step must not take its pressure, VAPOUR_GAS times over, or a
    // row of liquid boiling at once compounds it cell by cell.)
    let fresh: Vec<(usize, f32)> = rows
        .iter()
        .flat_map(|(_, opened)| opened.iter().copied())
        .map(|i| {
            let (x, y) = (i % width, i / width);
            let (mut s, mut c) = (0.0f32, 0.0f32);
            if !first {
                for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                    if let Some(j) = w.nb(x, y, dx, dy)
                        && w.open_mask[j]
                        && w.gd[j] >= 0.0
                    {
                        s += w.pr[j];
                        c += 1.0;
                    }
                }
            }
            let mut p = if c > 0.0 { s / c } else { 1.0 };
            if !first && lite[w.mat[i] as usize].kind == Kind::Gas {
                p *= crate::world::VAPOUR_GAS;
            }
            (i, p)
        })
        .collect();
    for (i, p) in fresh {
        w.pr[i] = p;
        let g = (p * amb / w.t_gas_or_vapour(i).max(1.0)).max(1e-4);
        w.gd[i] = g;
        b.th[i] = w.gt[i] * g;
    }
    // Awake: active, or next to an active tile.
    let mut awake = vec![false; tw * th];
    for ty in 0..th {
        for tx in 0..tw {
            if !rows[ty].0[tx] {
                continue;
            }
            for dy in -1i32..=1 {
                for dx in -1i32..=1 {
                    let (mut x, mut y) = (tx as i32 + dx, ty as i32 + dy);
                    if wrap {
                        x = x.rem_euclid(tw as i32);
                        y = y.rem_euclid(th as i32);
                    }
                    if x >= 0 && y >= 0 && (x as usize) < tw && (y as usize) < th {
                        awake[y as usize * tw + x as usize] = true;
                    }
                }
            }
        }
    }
    // Tiles falling asleep: their last slight drafts stop.
    if w.air_awake.len() == awake.len() {
        for t in 0..awake.len() {
            if w.air_awake[t] && !awake[t] {
                let (tx, ty) = (t % tw, t / tw);
                for y in ty * TILE..((ty + 1) * TILE).min(h) {
                    let (x0, x1) = (y * width + tx * TILE, y * width + ((tx + 1) * TILE).min(width));
                    w.u[x0..x1].fill(0.0);
                    w.v[x0..x1].fill(0.0);
                }
            }
        }
    }
    // Asleep tiles bordering awake ones (across a side or a corner).
    let mut ring = vec![false; tw * th];
    for ty in 0..th {
        for tx in 0..tw {
            if awake[ty * tw + tx] {
                continue;
            }
            'look: for dy in -1i32..=1 {
                for dx in -1i32..=1 {
                    let (mut x, mut y) = (tx as i32 + dx, ty as i32 + dy);
                    if wrap {
                        x = x.rem_euclid(tw as i32);
                        y = y.rem_euclid(th as i32);
                    }
                    if x >= 0 && y >= 0 && (x as usize) < tw && (y as usize) < th && awake[y as usize * tw + x as usize] {
                        ring[ty * tw + tx] = true;
                        break 'look;
                    }
                }
            }
        }
    }
    let to_spans = |set: &[bool]| -> Spans {
        (0..th)
            .map(|ty| {
                let mut v: Vec<(usize, usize)> = Vec::new();
                for tx in 0..tw {
                    if !set[ty * tw + tx] {
                        continue;
                    }
                    let (x0, x1) = (tx * TILE, ((tx + 1) * TILE).min(width));
                    match v.last_mut() {
                        Some(l) if l.1 == x0 => l.1 = x1,
                        _ => v.push((x0, x1)),
                    }
                }
                v
            })
            .collect()
    };
    let spans = to_spans(&awake);
    let edge = to_spans(&ring);
    w.air_awake = awake;
    (spans, edge)
}

/// Field value at a real position (bilinear), for gas: closed cells and
/// (unless wrapping) points outside the world give `fallback` / `outside`.
#[inline]
fn sample(w: &World, f: &[f32], px: f32, py: f32, fallback: f32, outside: f32) -> f32 {
    sample_by(w, |j| f[j], px, py, fallback, outside)
}

/// `sample`, of a value worked out per cell.
fn sample_by(w: &World, f: impl Fn(usize) -> f32, px: f32, py: f32, fallback: f32, outside: f32) -> f32 {
    let (x, y) = (px - 0.5, py - 0.5);
    let (x0, y0) = (x.floor(), y.floor());
    let (fx, fy) = (x - x0, y - y0);
    let (wf, hf) = (w.w as f32, w.h as f32);
    let wrap = w.settings.edges == Edges::Wrap;
    let mut acc = 0.0;
    for (ox, oy, wt) in [(0.0, 0.0, (1.0 - fx) * (1.0 - fy)), (1.0, 0.0, fx * (1.0 - fy)), (0.0, 1.0, (1.0 - fx) * fy), (1.0, 1.0, fx * fy)] {
        let (mut cx, mut cy) = (x0 + ox, y0 + oy);
        let val = if cx < 0.0 || cy < 0.0 || cx >= wf || cy >= hf {
            if wrap {
                cx = cx.rem_euclid(wf);
                cy = cy.rem_euclid(hf);
                let j = cy as usize * w.w + cx as usize;
                if w.open_mask[j] { f(j) } else { fallback }
            } else if w.settings.edges == Edges::Void {
                outside
            } else {
                fallback
            }
        } else {
            let j = cy as usize * w.w + cx as usize;
            if w.open_mask[j] { f(j) } else { fallback }
        };
        acc += wt * val;
    }
    acc
}

/// Where a bilinear sample at (px, py) comes from: four cells and their
/// weights, when all four are inside and open (None: use `sample`).
#[inline]
fn corners(w: &World, px: f32, py: f32) -> Option<([usize; 4], [f32; 4])> {
    let (x, y) = (px - 0.5, py - 0.5);
    let (x0, y0) = (x.floor(), y.floor());
    if x0 >= 0.0 && y0 >= 0.0 && x0 + 1.0 < w.w as f32 && y0 + 1.0 < w.h as f32 {
        let (fx, fy) = (x - x0, y - y0);
        let j = y0 as usize * w.w + x0 as usize;
        let c = [j, j + 1, j + w.w, j + w.w + 1];
        let om = &w.open_mask;
        if om[c[0]] && om[c[1]] && om[c[2]] && om[c[3]] {
            return Some((c, [(1.0 - fx) * (1.0 - fy), fx * (1.0 - fy), (1.0 - fx) * fy, fx * fy]));
        }
    }
    None
}

#[inline]
fn mix(f: &[f32], c: &[usize; 4], k: &[f32; 4]) -> f32 {
    f[c[0]] * k[0] + f[c[1]] * k[1] + f[c[2]] * k[2] + f[c[3]] * k[3]
}

/// Barely moving: advection leaves it as it is.
#[inline]
fn still(u: f32, v: f32, dt: f32) -> bool {
    (u.abs() + v.abs()) * dt < 1e-3
}

/// Run a body over the rows of several buffers at once, in parallel.
macro_rules! rows_mut {
    ($width:expr, [$($buf:expr),+], |$y:ident, ($($r:ident),+)| $body:block) => {{
        let width = $width;
        rows_mut!(@zip width, [$($buf),+]).enumerate().for_each(|($y, rows_mut!(@pat $($r),+))| $body);
    }};
    (@zip $w:ident, [$a:expr]) => { $a.par_chunks_mut($w) };
    (@zip $w:ident, [$a:expr, $($rest:expr),+]) => { $a.par_chunks_mut($w).zip(rows_mut!(@zip $w, [$($rest),+])) };
    (@pat $a:ident) => { $a };
    (@pat $a:ident, $($rest:ident),+) => { ($a, rows_mut!(@pat $($rest),+)) };
}

pub fn step(w: &mut World, dt: f32) {
    if w.settings.atmosphere.is_vacuum() {
        return;
    }
    let width = w.w;
    let h = w.h;
    let amb = w.settings.ambient;
    let gas = w.settings.atmosphere.gas();
    let heat_on = w.settings.gas_heat;
    // Heat capacity of one unit of gas amount (J/K).
    let cg_unit = w.gas_capacity();
    let wrap = w.settings.edges == Edges::Wrap;
    let mut b = std::mem::take(&mut w.airb);
    b.fit(width, h);
    let mut clock = std::time::Instant::now();
    let (spans, edge) = refresh_open(w, &mut b);
    // The gas's heat (Σ amount × temperature) in the awake air before the
    // step: what `fix_energy` holds it to.
    let rg = Regions::find(&b.cf, &spans, width, h, wrap);
    let e0 = if w.settings.gas_heat { gas_heat(w, &b.cf, &rg) } else { Vec::new() };
    lap(0, &mut clock);
    let sp = &spans;
    let porous = 1.0 / (1.0 + POROUS_DRAG * dt);
    // A fan's push (cells/s² at ambient density) that FAN_HEAD of
    // pressure across a cell balances.
    let snd = w.settings.sound.clamp(SOUND_RANGE.0, SOUND_RANGE.1);
    let fan_acc = FAN_HEAD * snd * snd / GAMMA;
    // Smoke thins out as it mixes into the air.
    let decay = 1.0 - 0.12 * dt;

    // ---- Advect everything along the flow; buoyancy, drag, fans ----
    {
        let damp = (1.0 - DRAG * dt).max(0.0);
        let wr: &World = w;
        let Bufs { cf, ga, g_old, th, nu, nv, p0, nt, no, ns, tg, mg, .. } = &mut b;
        let he = mg.levels[0].he;
        let ps = &mut mg.levels[0].x;
        let (cf, th) = (&*cf, &**th);
        rows_mut!(width, [nu, nv, p0, ps, nt, no, ns, tg, ga, g_old], |y, (ur, vr, pr0, psr, tr, or, sr, rr, gar, gor)| {
            // The asleep border: copied as it is (read, not changed).
            for &(x0, x1) in spans_of(&edge, y) {
                for x in x0..x1 {
                    let i = y * width + x;
                    ur[x] = 0.0;
                    vr[x] = 0.0;
                    let open = cf[i] & F_OPEN != 0;
                    pr0[x] = if open { wr.pr[i] } else { 1.0 };
                    psr[sx(x, he)] = pr0[x] - 1.0;
                    tr[x] = wr.gt[i];
                    or[x] = wr.o2[i];
                    sr[x] = wr.soot[i];
                    rr[x] = if open { wr.t_gas_or_vapour(i).max(1.0) / amb } else { 1.0 };
                }
            }
            for &(x0, x1) in spans_of(sp, y) {
                for x in x0..x1 {
                    let i = y * width + x;
                    let c = cf[i];
                    if c & F_OPEN == 0 {
                        ur[x] = 0.0;
                        vr[x] = 0.0;
                        pr0[x] = 1.0;
                        psr[sx(x, he)] = 0.0;
                        tr[x] = wr.gt[i];
                        or[x] = wr.o2[i];
                        sr[x] = wr.soot[i];
                        rr[x] = 1.0;
                        continue;
                    }
                    let vapour = c & F_VAPOUR != 0;
                    let sealed = c & F_SEALED != 0;
                    let (u, v) = (wr.u[i], wr.v[i]);
                    // (gh: the gas the heat is spread through, counted as
                    // `th` counts it: no less than a wisp in each cell, so
                    // the temperature is a mean of theirs; a cell just
                    // opened, its gas not yet put in, is no vacuum to
                    // divide by.)
                    let (mut su, mut sv, g, gh, sth, so, ss);
                    if still(u, v, dt) {
                        (su, sv, g, sth, so, ss) = (u, v, wr.gd[i], th[i], wr.o2[i], wr.soot[i]);
                        gh = wr.gd[i].max(1e-4);
                    } else {
                        let (bx, by) = (x as f32 + 0.5 - u * dt, y as f32 + 0.5 - v * dt);
                        if let Some((cn, k)) = corners(wr, bx, by) {
                            su = mix(&wr.u, &cn, &k);
                            sv = mix(&wr.v, &cn, &k);
                            g = mix(&wr.gd, &cn, &k);
                            gh = (0..4).map(|n| wr.gd[cn[n]].max(1e-4) * k[n]).sum::<f32>();
                            sth = mix(th, &cn, &k);
                            so = mix(&wr.o2, &cn, &k);
                            ss = mix(&wr.soot, &cn, &k);
                        } else {
                            su = sample(wr, &wr.u, bx, by, 0.0, 0.0);
                            sv = sample(wr, &wr.v, bx, by, 0.0, 0.0);
                            g = sample(wr, &wr.gd, bx, by, wr.gd[i], 1.0);
                            gh = sample_by(wr, |j| wr.gd[j].max(1e-4), bx, by, wr.gd[i].max(1e-4), 1.0);
                            sth = sample(wr, th, bx, by, th[i], amb);
                            so = sample(wr, &wr.o2, bx, by, wr.o2[i], gas.o2);
                            ss = sample(wr, &wr.soot, bx, by, wr.soot[i], 0.0);
                        }
                    }
                    // The gas carried here, at the temperature its warmth
                    // and how tightly it is packed give it. A sealed
                    // space's pressure is even (bodies::pressure).
                    let g = g.max(0.0);
                    gar[x] = g;
                    gor[x] = wr.gd[i];
                    let st = if heat_on { (sth / gh.max(1e-4)).max(1.0) } else { amb };
                    let t_gas = if vapour { wr.t[i] } else { st }.max(1.0);
                    let p = if sealed { wr.pr[i] } else { (g * t_gas / amb).clamp(P_MIN, P_MAX) };
                    let (gx, gy) = wr.gravity_at(x, y);
                    if heat_on && (gx != 0.0 || gy != 0.0) {
                        // Hot gas is lighter (density ∝ 1/T): it rises, cold sinks.
                        let bu = BUOYANCY * (t_gas - amb) / t_gas;
                        su -= gx * bu * dt;
                        sv -= gy * bu * dt;
                    }
                    su *= damp;
                    sv *= damp;
                    if c & F_POWDER != 0 {
                        su *= porous;
                        sv *= porous;
                    }
                    // A fan pushes its gas along as a fan does: hardest
                    // when the gas stands still (FAN_HEAD of pressure per
                    // cell of fan, what it can blow against: a row of
                    // fans adds up), less as it speeds up, nothing at its
                    // free speed; and straightens it. Its gas is like any
                    // other: it gives to pressure, so a fan blowing into a
                    // closed box stalls at its head instead of packing it
                    // without end (squeezed hot ahead, drawn freezing
                    // behind).
                    //
                    // (The push is spread over the fan and the cells just
                    // before and after it, ¼ ½ ¼: the jump of pressure it
                    // makes is felt by all three, the grid's pressure and
                    // flow sharing their points; pushed only in the fan,
                    // its neighbours ran backwards and little got
                    // through.)
                    let rho = (p / (t_gas / amb)).max(RHO_MIN);
                    let push = |su: f32, sv: f32, dx: f32, dy: f32| fan_acc / rho * (1.0 - (su * dx + sv * dy) / FAN_SPEED).clamp(0.0, 2.0) * dt;
                    let mut fx = 0.0;
                    let mut fy = 0.0;
                    for &(ox, oy) in DIRS.iter() {
                        let (nx, ny) = (x as i32 + ox, y as i32 + oy);
                        if nx < 0 || ny < 0 || nx >= width as i32 || ny >= h as i32 {
                            continue;
                        }
                        let j = ny as usize * width + nx as usize;
                        if cf[j] & F_FAN != 0 {
                            let (dx, dy) = DIRS[(wr.aux[j] & 3) as usize];
                            // On its axis: just before or after it.
                            if (dx, dy) == (ox, oy) || (dx, dy) == (-ox, -oy) {
                                let (dx, dy) = (dx as f32, dy as f32);
                                let a = 0.25 * push(su, sv, dx, dy);
                                fx += a * dx;
                                fy += a * dy;
                            }
                        }
                    }
                    if c & F_FAN != 0 {
                        let (dx, dy) = DIRS[(wr.aux[i] & 3) as usize];
                        let (dx, dy) = (dx as f32, dy as f32);
                        let along = su * dx + sv * dy + 0.5 * push(su, sv, dx, dy);
                        let across = (-su * dy + sv * dx) * 0.5;
                        su = dx * along - dy * across;
                        sv = dy * along + dx * across;
                    }
                    su += fx;
                    sv += fy;
                    ur[x] = su;
                    vr[x] = sv;
                    pr0[x] = p;
                    psr[sx(x, he)] = p - 1.0;
                    tr[x] = st;
                    or[x] = so;
                    sr[x] = ss;
                    rr[x] = t_gas / amb;
                }
            }
        });
    }
    lap(1, &mut clock);

    // ---- The pressure solve: implicit sound waves ----
    // For each cell, with the new face velocities u_f = ũ_f − dt·K·β/ρ_f·ΔP′
    // (K = c²/γ, c the speed of sound (a setting), ρ = the gas amount):
    //   P′ = P̂·(1 − dt·γ·∇·ũ) + dt²·γ·K·t·Σ β (P′_j − P′)
    // (t = T/T_ambient; the coupling, the speed of sound, doesn't vanish
    // where the gas is thin, and the gas, P/t, a face passes is the same
    // both sides). Divided through by t, the couplings are the same both
    // ways (a0·β), which the multigrid solve wants.
    let k_push = snd * snd / GAMMA;
    {
        let a0 = dt * dt * snd * snd;
        let flags = &w.nb_buf;
        let Bufs { cf, nu, nv, p0, tg, mg, .. } = &mut b;
        let (cf, nu, nv, p0, tg) = (&*cf, &*nu, &*nv, &*p0, &*tg);
        let l0 = &mut mg.levels[0];
        let edge = &edge;
        let he = l0.he;
        rows_mut!(width, [l0.ce, l0.cs, l0.idg, l0.m, l0.b, l0.mass], |y, (er, sr, ir, mr, br, msr)| {
            let (up, dn) = row_nbs(y, width, h, wrap);
            let row = y * width;
            // Not solved (asleep, closed, sealed): held as it is.
            ir.fill(0.0);
            mr.fill(0.0);
            // Couplings: where awake, and the asleep border (its cells are
            // held, but their faces with awake cells count).
            for s in [spans_of(sp, y), spans_of(edge, y)] {
                for &(x0, x1) in s {
                    for x in x0..x1 {
                        let i = row + x;
                        let c = cf[i];
                        let fl = flags[i];
                        let (mut e, mut so) = (0.0, 0.0);
                        if c & F_OPEN != 0 {
                            let bi = give(c, porous);
                            if fl & OPEN_BIT != 0 && x + 1 < width {
                                e = a0 * bi.min(give(cf[i + 1], porous));
                            }
                            if fl & (OPEN_BIT << 2) != 0 && y + 1 < h {
                                so = a0 * bi.min(give(cf[i + width], porous));
                            }
                        }
                        er[sx(x, he)] = e;
                        sr[sx(x, he)] = so;
                    }
                }
            }
            for &(x0, x1) in spans_of(sp, y) {
                for x in x0..x1 {
                    let i = row + x;
                    let c = cf[i];
                    if c & F_OPEN == 0 || c & F_SEALED != 0 {
                        continue;
                    }
                    let fl = flags[i];
                    let nb = nbs(x, row, width, up, dn, wrap);
                    let bi = give(c, porous);
                    let ti = tg[i];
                    let (ui, vi) = (nu[i], nv[i]);
                    let (mut sum, mut out, mut div) = (0.0f32, 0.0f32, 0.0f32);
                    for k in 0..4 {
                        if fl & (OPEN_BIT << k) != 0 {
                            let j = nb[k].unwrap();
                            // (Across a wrapped edge the solve doesn't
                            // reach: a wall to it.)
                            if (k == 0 && x + 1 < width) || (k == 1 && x > 0) || (k == 2 && y + 1 < h) || (k == 3 && y > 0) {
                                sum += a0 * bi.min(give(cf[j], porous));
                            }
                            div += 0.5 * ((ui + nu[j]) * EX[k] + (vi + nv[j]) * EY[k]);
                        } else if fl & (OUT_BIT << k) != 0 {
                            out += a0 * bi;
                            div += ui * EX[k] + vi * EY[k];
                        }
                    }
                    // Squeezed or let expand by the flow as it stands.
                    let e = dt * GAMMA * div;
                    let k = sx(x, he);
                    // (Solved for the pressure less one atmosphere, the outside's:
                    // pressures near 1 times couplings in the thousands
                    // would leave nothing of f32's digits for the change.)
                    br[k] = (p0[i] * (1.0 - e).clamp(0.25, 2.0) - 1.0) / ti;
                    ir[k] = 1.0 / (1.0 / ti + sum + out);
                    mr[k] = 1.0;
                    msr[k] = 1.0 / ti;
                }
            }
        });
    }
    lap(2, &mut clock);
    let active: Vec<bool> = sp.iter().map(|r| !r.is_empty()).collect();
    b.mg.solve(&active, TILE, FIRST_SWEEPS, SWEEPS, ROUNDS, 1);
    lap(3, &mut clock);
    let ps = &b.mg.levels[0].x;
    let he = b.mg.levels[0].he;

    // ---- The push of the pressure on the flow; squeezed gas warms ----
    {
        // Kinetic energy of one cell's gas per (cell/s)² of speed.
        let ke = 0.5 * gas.rho * VOL * w.gas_factor() * DX * DX;
        let Bufs { cf, ga, nu, nv, p0, nt, no, ns, tg, .. } = &b;
        let mut u = std::mem::take(&mut w.u);
        let mut v = std::mem::take(&mut w.v);
        let mut pr = std::mem::take(&mut w.pr);
        let mut gt = std::mem::take(&mut w.gt);
        let mut tt = std::mem::take(&mut w.t);
        let mut gd = std::mem::take(&mut w.gd);
        let mut o2 = std::mem::take(&mut w.o2);
        let mut soot = std::mem::take(&mut w.soot);
        let mut pw = std::mem::take(&mut w.power);
        let flags = &w.nb_buf;
        let amb_o2 = gas.o2;
        rows_mut!(width, [u, v, pr, gt, tt, gd, o2, soot, pw], |y, (ur, vr, prr, gtr, ttr, gdr, or, sr, pwr)| {
            let (up, dn) = row_nbs(y, width, h, wrap);
            let row = y * width;
            for &(x0, x1) in spans_of(sp, y) {
                for x in x0..x1 {
                    let i = row + x;
                    let c = cf[i];
                    if c & F_OPEN == 0 {
                        ur[x] = 0.0;
                        vr[x] = 0.0;
                        continue;
                    }
                    let fl = flags[i];
                    let nb = nbs(x, row, width, up, dn, wrap);
                    let p = (1.0 + ps[row + sx(x, he)]).clamp(P_MIN, P_MAX);
                    // The pressure solved for at neighbour k (where the
                    // solve keeps it: rows split even / odd).
                    let pv = |k: usize| {
                        if fl & (OPEN_BIT << k) != 0 {
                            let j = match k {
                                0 => row + sx(if x + 1 < width { x + 1 } else { 0 }, he),
                                1 => row + sx(if x > 0 { x - 1 } else { width - 1 }, he),
                                2 => dn.unwrap_or(0) + sx(x, he),
                                _ => up.unwrap_or(0) + sx(x, he),
                            };
                            (1.0 + ps[j]).clamp(P_MIN, P_MAX)
                        } else if fl & (OUT_BIT << k) != 0 {
                            1.0
                        } else {
                            p
                        }
                    };
                    let (mut su, mut sv) = (nu[i], nv[i]);
                    let bi = give(c, porous);
                    if bi > 0.0 {
                        let rho = (p / tg[i]).max(RHO_MIN);
                        let f = dt * k_push * bi / rho;
                        su -= f * 0.5 * (pv(0) - pv(1));
                        sv -= f * 0.5 * (pv(2) - pv(3));
                    }
                    // The speed limit; turbines take energy out.
                    let s2 = su * su + sv * sv;
                    if s2 > MAX_SPEED * MAX_SPEED {
                        let f = MAX_SPEED / s2.sqrt();
                        su *= f;
                        sv *= f;
                    }
                    if c & F_TURBINE != 0 {
                        let k = 1.0 - TURBINE_DRAG;
                        su *= k;
                        sv *= k;
                        let got = ke * s2.min(MAX_SPEED * MAX_SPEED) * (1.0 - k * k) / dt;
                        pwr[x] = pwr[x] * 0.9 + got * 0.1;
                    }
                    ur[x] = su;
                    vr[x] = sv;
                    // The gas the pressure pushed in or out (what one face
                    // passes, the next receives); squeezed, it warms, let
                    // expand, it cools (T ∝ ρ^(γ−1)).
                    if c & F_SEALED != 0 {
                        // (Its gas and warmth as they are: a sealed space's
                        // gas is held where it is, evened out by
                        // bodies::pressure; carried with the flow, warmth
                        // moved without the gas made or lost heat.)
                    } else {
                        let g0 = ga[i];
                        let g = (g0 + (p - p0[i]) / (GAMMA * tg[i])).max(0.05 * g0).max(1e-4);
                        // Let expand, the gas cools as it does (T ∝ ρ^(γ−1)).
                        // Pushed in, the gas that comes brings its own
                        // warmth, and the work of pushing it (its enthalpy,
                        // γ·T per amount), mixed with what was here: to first
                        // order the same as squeezing what was here, and
                        // right where there was next to none (a vacuum
                        // filled ends up γ times as warm as what filled it,
                        // not as if a wisp of gas were squeezed a
                        // thousandfold).
                        let tb = if c & F_VAPOUR != 0 { ttr[x] } else { nt[i] };
                        // (Only where there was next to none: squeezing what
                        // was here is adiabatic. Given the warmth of the
                        // neighbours pushing in for every squeeze, a cool
                        // cell beside hot gas took T_hot/T_cool times the
                        // heat the hot gas gave up, each time a sound wave
                        // went by: a hot plume heated the air around it
                        // from nowhere, wisps to thousands of K.)
                        let f = if !heat_on {
                            1.0
                        } else if g > 2.0 * g0 {
                            // (From the neighbours pushing it in: those
                            // at higher pressure, by how much higher.)
                            let (mut sw, mut st) = (0.0f32, 0.0f32);
                            for k in 0..4 {
                                if fl & (OPEN_BIT << k) != 0 {
                                    let j = nb[k].unwrap();
                                    let gj = ga[j].max(0.0) * (pv(k) - p).max(0.0);
                                    sw += gj;
                                    st += gj * nt[j];
                                }
                            }
                            let t_in = if sw > 1e-6 { st / sw } else { tb };
                            if c & F_VAPOUR != 0 {
                                // A vapour: what comes in mixes with the
                                // vapour's own matter, by heat capacity
                                // (given the γ-fold of filling a near-empty
                                // cell, a wisp pushed into a steam cell in a
                                // near-vacuum heated the whole of its steam:
                                // steam far hotter than what boiled it).
                                let (cv, cg) = (w.cap(i), cg_unit * (g - g0));
                                ((cv * tb + cg * GAMMA * t_in) / (cv + cg)) / tb.max(1.0)
                            } else {
                                ((g0 * tb + (g - g0) * GAMMA * t_in) / g) / tb.max(1.0)
                            }
                        } else {
                            squeeze_k(g / g0.max(1e-6))
                        };
                        let t_gas = if c & F_VAPOUR != 0 {
                            ttr[x] *= f;
                            gtr[x] = nt[i];
                            ttr[x]
                        } else {
                            let t = if heat_on { nt[i] * f } else { amb };
                            gtr[x] = t;
                            if w.mat[i] == mat::EMPTY {
                                ttr[x] = t;
                            }
                            t
                        };
                        gdr[x] = g;
                        prr[x] = (g * t_gas.max(1.0) / amb).clamp(P_MIN, P_MAX);
                    }
                    sr[x] = ns[i] * decay;
                    // Oxygen also spreads by diffusion, so a still fire can
                    // breathe.
                    let pi = perm(c);
                    let mut d = 0.0;
                    for k in 0..4 {
                        if fl & (OPEN_BIT << k) != 0 {
                            let j = nb[k].unwrap();
                            d += pi.min(perm(cf[j])) * (no[j] - no[i]);
                        } else if fl & (OUT_BIT << k) != 0 {
                            d += pi * (amb_o2 - no[i]);
                        }
                    }
                    or[x] = no[i] + 0.25 * d;
                }
            }
        });
        w.u = u;
        w.v = v;
        w.pr = pr;
        w.gt = gt;
        w.t = tt;
        w.gd = gd;
        w.o2 = o2;
        w.soot = soot;
        w.power = pw;
    }
    if heat_on {
        relax_thin(w, &mut b, sp);
    }
    lap(4, &mut clock);
    fix_mass(w, &b, &rg, dt);
    if heat_on {
        fix_energy(w, &b, &rg, &e0);
    }
    lap(5, &mut clock);
    w.airb = b;
}

/// Below this much gas (cells' worth) a cell's temperature is mostly its
/// neighbours'.
const THIN: f32 = 0.1;

/// Next to no gas has next to no heat, and no temperature of its own
/// worth keeping: a wisp's temperature is mostly that of the gas about it
/// (all the more the thinner it is). Without this a nearly empty cell,
/// drained and refilled over and over (the pores of a burning coal bed,
/// the wake of a blast), can ratchet up to any temperature, a little each
/// time, and let it out when it opens: one coal setting the world alight.
fn relax_thin(w: &mut World, b: &mut Bufs, sp: &Spans) {
    let (width, h) = (w.w, w.h);
    let wrap = w.settings.edges == Edges::Wrap;
    // The temperatures as they stand (the advected ones aren't needed
    // any more).
    {
        let gt = &w.gt;
        let mut nt = std::mem::take(&mut b.nt);
        rows_mut!(width, [nt], |y, (ntr)| {
            for &(x0, x1) in spans_of(sp, y) {
                ntr[x0..x1].copy_from_slice(&gt[y * width + x0..y * width + x1]);
            }
        });
        b.nt = nt;
    }
    let Bufs { cf, nt, .. } = &*b;
    let amb = w.settings.ambient;
    let mut gt = std::mem::take(&mut w.gt);
    let mut tt = std::mem::take(&mut w.t);
    let mut pr = std::mem::take(&mut w.pr);
    let wr: &World = w;
    rows_mut!(width, [gt, tt, pr], |y, (gtr, ttr, prr)| {
        let (up, dn) = row_nbs(y, width, h, wrap);
        let row = y * width;
        for &(x0, x1) in spans_of(sp, y) {
            for x in x0..x1 {
                let i = row + x;
                let c = cf[i];
                let g = wr.gd[i];
                if c & (F_OPEN | F_SEALED | F_VAPOUR) != F_OPEN || g >= THIN {
                    continue;
                }
                let fl = wr.nb_buf[i];
                let nb = nbs(x, row, width, up, dn, wrap);
                let (mut sw, mut st) = (0.0f32, 0.0f32);
                for k in 0..4 {
                    if fl & (OPEN_BIT << k) != 0 {
                        let j = nb[k].unwrap();
                        if cf[j] & F_VAPOUR == 0 {
                            let gj = wr.gd[j].max(0.0);
                            sw += gj;
                            st += gj * nt[j];
                        }
                    }
                }
                if sw <= 1e-6 {
                    continue;
                }
                let k = 1.0 - g.max(0.0) / THIN;
                let t = nt[i] + (st / sw - nt[i]) * k;
                gtr[x] = t;
                if wr.mat[i] == mat::EMPTY {
                    ttr[x] = t;
                }
                prr[x] = (g * t.max(1.0) / amb).clamp(P_MIN, P_MAX);
            }
        }
    });
    w.gt = gt;
    w.t = tt;
    w.pr = pr;
}

/// Keep the amount of gas: advection that looks back along the flow, and
/// the step's linearised squeezing, gain or lose a little where the flow
/// is fierce (a blast, a jet). What the awake air gained or lost, beyond
/// what came in or went out across void edges, is taken back from (or
/// given to) its cells in proportion to how much each changed this step:
/// where the error was made. (A proportional mass fixer, as weather models
/// use with this kind of advection.)
fn fix_mass(w: &mut World, b: &Bufs, rg: &Regions, dt: f32) {
    let width = w.w;
    let amb = w.settings.ambient;
    let (cf, g_old) = (&b.cf, &b.g_old);
    let wr: &World = w;
    // Per run: gas before, after, weight, and what crossed void edges.
    let sums: Vec<[f64; 4]> = rg.per_run(|y, x0, x1| {
        let mut acc = [0.0f64; 4];
        for x in x0..x1 {
            let i = y * width + x;
            let (go, g) = (g_old[i], wr.gd[i]);
            acc[0] += go as f64;
            acc[1] += g as f64;
            acc[2] += ((g - go).abs() + 1e-3 * g) as f64;
            let fl = wr.nb_buf[i];
            if fl & 0xf0 != 0 {
                for d in 0..4 {
                    if fl & (OUT_BIT << d) != 0 {
                        let inflow = -(wr.u[i] * EX[d] + wr.v[i] * EY[d]);
                        acc[3] += (dt * inflow * if inflow > 0.0 { 1.0 } else { g }) as f64;
                    }
                }
            }
        }
        acc
    });
    let reg = rg.sum_regions(&sums);
    let k: Vec<f32> = reg
        .iter()
        .map(|a| {
            let err = (a[0] + a[3] - a[1]) as f32;
            if a[2] <= 0.0 || err.abs() < 1e-5 * a[0] as f32 { 0.0 } else { err / a[2] as f32 }
        })
        .collect();
    if k.iter().all(|&k| k == 0.0) {
        return;
    }
    let heat_on = w.settings.gas_heat;
    let mut gd = std::mem::take(&mut w.gd);
    let mut pr = std::mem::take(&mut w.pr);
    let mut gt = std::mem::take(&mut w.gt);
    let mut tt = std::mem::take(&mut w.t);
    let wr: &World = w;
    rows_mut!(width, [gd, pr, gt, tt], |y, (gdr, prr, gtr, ttr)| {
        for (j, &(x0, x1)) in rg.rows[y].iter().enumerate() {
            let k = k[rg.reg[rg.start[y] + j] as usize];
            if k == 0.0 {
                continue;
            }
            for x in x0..x1 {
                let i = y * width + x;
                let g = gdr[x];
                let ng = (g + k * ((g - g_old[i]).abs() + 1e-3 * g)).max(0.1 * g);
                gdr[x] = ng;
                let vapour = cf[i] & F_VAPOUR != 0;
                if heat_on && !vapour && g > 1e-6 {
                    // Gas put back or taken is a squeeze or a letting out:
                    // warm or cool it so. (Taken with its warmth kept, a
                    // near-empty pocket refilled each step warmed γ-fold
                    // each time and kept it: wisps at thousands of K.)
                    let t = gtr[x] * squeeze_k(ng / g);
                    gtr[x] = t;
                    if wr.mat[i] == mat::EMPTY {
                        ttr[x] = t;
                    }
                }
                let t = if vapour { ttr[x] } else { gtr[x] };
                prr[x] = (ng * t.max(1.0) / amb).clamp(P_MIN, P_MAX);
            }
        }
    });
    w.gd = gd;
    w.pr = pr;
    w.gt = gt;
    w.t = tt;
}

/// The awake open gas (not sealed spaces), as the stretches of each row
/// it fills (runs) and the connected bodies of gas they make up (regions).
/// Gas and heat put right are put right in the body of gas they went
/// astray in: taken back from the whole world, gas stirred in a closed box
/// leaked out through its walls, a little each step.
pub struct Regions {
    /// Each row's runs (x0..x1).
    rows: Vec<Vec<(usize, usize)>>,
    /// Index of each row's first run.
    start: Vec<usize>,
    /// Each run's region.
    reg: Vec<u32>,
    n: usize,
}

impl Regions {
    fn find(cf: &[u8], sp: &Spans, width: usize, h: usize, wrap: bool) -> Regions {
        let ok = |i: usize| cf[i] & (F_OPEN | F_SEALED) == F_OPEN;
        let rows: Vec<Vec<(usize, usize)>> = (0..h)
            .into_par_iter()
            .map(|y| {
                let mut v: Vec<(usize, usize)> = Vec::new();
                for &(x0, x1) in spans_of(sp, y) {
                    let mut x = x0;
                    while x < x1 {
                        if ok(y * width + x) {
                            let s = x;
                            while x < x1 && ok(y * width + x) {
                                x += 1;
                            }
                            // (Spans that meet: one run.)
                            match v.last_mut() {
                                Some(l) if l.1 == s => l.1 = x,
                                _ => v.push((s, x)),
                            }
                        } else {
                            x += 1;
                        }
                    }
                }
                v
            })
            .collect();
        let mut start = Vec::with_capacity(h + 1);
        let mut n = 0;
        for r in &rows {
            start.push(n);
            n += r.len();
        }
        start.push(n);
        let mut parent: Vec<u32> = (0..n as u32).collect();
        fn root(p: &mut [u32], mut a: u32) -> u32 {
            while p[a as usize] != a {
                p[a as usize] = p[p[a as usize] as usize];
                a = p[a as usize];
            }
            a
        }
        let mut join = |p: &mut Vec<u32>, a: usize, b: usize| {
            let (ra, rb) = (root(p, a as u32), root(p, b as u32));
            if ra != rb {
                p[ra.max(rb) as usize] = ra.min(rb);
            }
        };
        let link_rows = |p: &mut Vec<u32>, ya: usize, yb: usize, join: &mut dyn FnMut(&mut Vec<u32>, usize, usize)| {
            let (ra, rb) = (&rows[ya], &rows[yb]);
            let (mut i, mut j) = (0, 0);
            while i < ra.len() && j < rb.len() {
                let (a, b) = (ra[i], rb[j]);
                if a.0 < b.1 && b.0 < a.1 {
                    join(p, start[ya] + i, start[yb] + j);
                }
                if a.1 < b.1 { i += 1 } else { j += 1 }
            }
        };
        for y in 0..h {
            let r = &rows[y];
            if wrap && r.len() > 1 && r[0].0 == 0 && r[r.len() - 1].1 == width {
                join(&mut parent, start[y], start[y] + r.len() - 1);
            }
            if y > 0 {
                link_rows(&mut parent, y - 1, y, &mut join);
            }
        }
        if wrap && h > 1 {
            link_rows(&mut parent, h - 1, 0, &mut join);
        }
        let mut id = vec![u32::MAX; n];
        let mut reg = vec![0u32; n];
        let mut regions = 0u32;
        for r in 0..n {
            let t = root(&mut parent, r as u32) as usize;
            if id[t] == u32::MAX {
                id[t] = regions;
                regions += 1;
            }
            reg[r] = id[t];
        }
        Regions { rows, start, reg, n: regions as usize }
    }

    /// A sum for each run, in run order.
    fn per_run<const K: usize>(&self, f: impl Fn(usize, usize, usize) -> [f64; K] + Sync) -> Vec<[f64; K]> {
        let per_row: Vec<Vec<[f64; K]>> = self.rows.par_iter().enumerate().map(|(y, r)| r.iter().map(|&(x0, x1)| f(y, x0, x1)).collect()).collect();
        per_row.into_iter().flatten().collect()
    }

    /// The runs' sums added up by region.
    fn sum_regions<const K: usize>(&self, runs: &[[f64; K]]) -> Vec<[f64; K]> {
        let mut out = vec![[0.0f64; K]; self.n];
        for (r, a) in runs.iter().enumerate() {
            let o = &mut out[self.reg[r] as usize];
            for k in 0..K {
                o[k] += a[k];
            }
        }
        out
    }
}

/// Σ amount × temperature over each awake body of open air (vapour cells,
/// which keep their own, left out), by region.
fn gas_heat(w: &World, cf: &[u8], rg: &Regions) -> Vec<f64> {
    let width = w.w;
    let runs = rg.per_run(|y, x0, x1| {
        let mut e = 0.0f64;
        for x in x0..x1 {
            let i = y * width + x;
            // (A vapour's own heat too: its gas mixes into the air's.)
            let t = if cf[i] & F_VAPOUR == 0 { w.gt[i] } else { w.t[i] };
            e += (w.gd[i].max(0.0) * t) as f64;
        }
        [e]
    });
    rg.sum_regions(&runs).into_iter().map(|a| a[0]).collect()
}

/// Keep the gas's heat. The step works out each cell's squeezing from
/// its own change of pressure, not from gas passed between cells, so its
/// warming and cooling don't quite pair up (`fix_mass` puts the gas back,
/// but not the heat): in a hot plume shaken by sound, heat came from
/// nowhere, a little each step, until wisps of gas were at thousands of
/// K and a closed world full of air glowed for ever. What each body of
/// awake air gained or lost, beyond what crossed void edges, is given back
/// (or taken) through all of it, in proportion to each cell's heat (handed
/// to the cells that changed most, it went into the flames, the hottest of
/// all). (Its motion's energy, a tiny part, is let be.)
/// How much of the air step's error in a body of gas's heat each cell is
/// given back (by its share of the heat, times this). The error is made
/// where gas moves across a difference in temperature (gas and heat
/// carried by the flow apart, not quite together; gas pushed by the
/// pressure from a hot cell into a cool one taken as the cool one's own,
/// squeezed), so it goes back there: by the cell's speed and the
/// difference from its neighbours, little to still or evenly warm air.
/// (Put right evenly through the whole body of gas, the heat an engine's
/// hot exhaust made or lost was taken from or given to all the air in the
/// room, tens of K a minute; the cool air drawn into it came out colder,
/// and pooled along the floor at −50 °C.)
fn stir_weights(w: &World) -> Vec<f32> {
    let width = w.w;
    let mut out = vec![0.0f32; w.mat.len()];
    out.par_chunks_mut(width).enumerate().for_each(|(y, row)| {
        for (x, o) in row.iter_mut().enumerate() {
            let i = y * width + x;
            if w.gd[i] <= 0.0 {
                continue;
            }
            let (u, v) = (w.u[i], w.v[i]);
            let s = (u * u + v * v).sqrt();
            let t = w.gt[i].max(1.0);
            let mut c = 0.0f32;
            let fl = w.nb_buf[i];
            for (d, (dx, dy)) in [(1i32, 0i32), (-1, 0), (0, 1), (0, -1)].into_iter().enumerate() {
                if fl & (OPEN_BIT << d) != 0
                    && let Some(j) = w.nb(x, y, dx, dy)
                    && w.gd[j] > 0.0
                {
                    c = c.max((w.gt[j] - t).abs() / t);
                }
            }
            *o = (0.02 + s / (s + 30.0)) * (0.02 + c.min(1.0));
        }
    });
    out
}

fn fix_energy(w: &mut World, b: &Bufs, rg: &Regions, e0: &[f64]) {
    let width = w.w;
    let amb = w.settings.ambient;
    let cf = &b.cf;
    let wt = stir_weights(w);
    let wr: &World = w;
    // (Vapour counted too: the gas it gives the air around brings its heat
    // along. Left out, that heat looked like heat from nowhere, and was
    // taken back out of the air: a vapour spawner chilled the air about
    // it by tens of K.) Per region: [the heat, the air's heat weighted as
    // it's put right (`stir_weights`), whether it reaches a void edge].
    // Only the air is put right.
    let sums: Vec<[f64; 3]> = rg.per_run(|y, x0, x1| {
        let mut acc = [0.0f64; 3];
        for x in x0..x1 {
            let i = y * width + x;
            let vapour = cf[i] & F_VAPOUR != 0;
            let e = wr.gd[i].max(0.0) * if vapour { wr.t[i] } else { wr.gt[i] };
            acc[0] += e as f64;
            if !vapour {
                acc[1] += (e * wt[i]) as f64;
            }
            if wr.nb_buf[i] & 0xf0 != 0 {
                acc[2] = 1.0;
            }
        }
        acc
    });
    let reg = rg.sum_regions(&sums);
    let k: Vec<f32> = reg
        .iter()
        .zip(e0)
        .map(|(a, &e0)| {
            // Only a body of gas shut in (in a box, a room with solid
            // edges) is held to its heat. One open to the world's void
            // edges trades gas and heat with the outside, and what it
            // traded can't be told well enough from the flow at the edge:
            // a hot plume leaving by the top was taken to carry off more
            // heat than it did, the rest taken for heat made from nothing
            // and taken back out of the room's air (a heater left alone a
            // minute made its room 2 K colder, a running engine its room
            // 40 K colder). Any slip there leaves with the air anyway.
            let err = (e0 - a[0]) as f32;
            if a[2] > 0.0 || a[1] <= 0.0 || err.abs() < 1e-6 * e0 as f32 { 0.0 } else { (err / a[1] as f32).clamp(-0.05, 0.05) }
        })
        .collect();
    if k.iter().all(|&k| k == 0.0) {
        return;
    }
    let mut gt = std::mem::take(&mut w.gt);
    let mut tt = std::mem::take(&mut w.t);
    let mut pr = std::mem::take(&mut w.pr);
    let wr: &World = w;
    rows_mut!(width, [gt, tt, pr], |y, (gtr, ttr, prr)| {
        for (j, &(x0, x1)) in rg.rows[y].iter().enumerate() {
            let k = k[rg.reg[rg.start[y] + j] as usize];
            if k == 0.0 {
                continue;
            }
            for x in x0..x1 {
                let i = y * width + x;
                if cf[i] & F_VAPOUR != 0 {
                    continue;
                }
                let g = wr.gd[i].max(0.0);
                if g <= 1e-6 {
                    continue;
                }
                let t = (gtr[x] * (1.0 + k * wt[i])).max(1.0);
                gtr[x] = t;
                if wr.mat[i] == mat::EMPTY {
                    ttr[x] = t;
                }
                prr[x] = (g * t / amb).clamp(P_MIN, P_MAX);
            }
        }
    });
    w.gt = gt;
    w.t = tt;
    w.pr = pr;
}

impl World {
    /// The gas temperature, or a vapour cell's own temperature.
    #[inline]
    pub fn t_gas_or_vapour(&self, i: usize) -> f32 {
        let m = self.mat[i];
        let l = mat::lite()[m as usize];
        if m == mat::EMPTY || (l.open && l.kind != Kind::Gas) { self.gt[i] } else { self.t[i] }
    }

    /// Set the gas temperature of cell i (an empty cell's own temperature
    /// is its gas's, and follows). (Set alone, an empty cell showed its
    /// old temperature in the heat view and to sensors, for good in a
    /// sealed space, where the air step doesn't bring it up to date.)
    #[inline]
    pub fn set_gt(&mut self, i: usize, t: f32) {
        self.gt[i] = t;
        if self.mat[i] == mat::EMPTY {
            self.t[i] = t;
        }
    }
}

