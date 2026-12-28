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
//! capacity goes as gd. The flow is worked out on a grid of its own, its
//! cells 2×2 of the world's (see `coarse`: the gas gathered into it and
//! handed back each step), on the faces between them (a staggered grid:
//! see `flow`). Each step the faces' flow is carried along
//! (semi-Lagrangian) and pushed (buoyancy, drag, powders, fans, turbines);
//! an implicit sound-wave solve (stable at any speed of sound) finds the
//! pressure the step ends at and its push on each face; then the gas,
//! heat, oxygen and smoke cross the faces, conservatively — what a cell
//! loses its neighbour gains — the heat by just what the solve took (so
//! the pressure the step leaves is the one solved for) and the gas as an
//! implicit upwind step (sound however far it goes in a step: a blast
//! moves a hundred cells in one), with the warming or cooling of gas
//! squeezed or let expand. Sound is slowed (a setting), but kept well
//! above the flow's speeds: the gas is stiff, as air is.
//!
//! With a GPU, the work on the air grid — all between the gathering and
//! the handing back — is done there (see `gpu`), the same way.

use crate::devices::DIRS;
use crate::mat::{self, Kind, DX, FAN, TURBINE, VOL};
use crate::airmg::sx;
use crate::world::{Edges, SOUND_RANGE, World};
use rayon::prelude::*;

/// Time spent in each part of the air step (ns, summed): see `PARTS`.
pub static TIMES: [std::sync::atomic::AtomicU64; 9] = [const { std::sync::atomic::AtomicU64::new(0) }; 9];
pub const PARTS: [&str; 9] = ["refresh", "predict", "setup", "solve", "fluxes", "shares", "update", "o2", "thin"];
/// Iterations summed: of the pressure solve, and of settling the shares.
pub static COUNTS: [std::sync::atomic::AtomicU64; 2] = [const { std::sync::atomic::AtomicU64::new(0) }; 2];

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
/// Fastest gas (cells/s), and as a share of the speed of sound.
const MAX_SPEED: f32 = 20000.0;
const MAX_MACH: f32 = 1.5;
/// Hottest gas (K).
const T_MAX: f32 = 30000.0;

/// The fastest the gas may go at a speed of sound (cells/s).
fn max_speed(sound: f32) -> f32 {
    (MAX_MACH * sound).clamp(600.0, MAX_SPEED)
}
/// The speed a fan blows at in the open (cells/s), and the pressure each
/// cell of fan can push against (atm): a row of fans across a duct adds up
/// to a blower that can force air through a bed of coal or into a boiler.
const FAN_SPEED: f32 = 150.0;
const FAN_HEAD: f32 = 0.015;
/// A fan's push (cells/s² at the ambient density): FAN_HEAD of pressure
/// across a cell at the speed of sound the fans were made for (1000
/// cells/s). Kept as a push, not a pressure, whatever the speed of sound:
/// a fan pushes air as hard in stiffer air (its head, in atmospheres,
/// smaller: what it is in pascals, ~100 Pa a fan deep in the stiffest).
const FAN_ACC: f32 = FAN_HEAD * 1000.0 * 1000.0 / GAMMA;
/// Share of the flow's speed a turbine takes, per step.
const TURBINE_DRAG: f32 = 0.2;
/// Speed of sound in gas at the ambient temperature (cells/s): 34 m/s, a
/// tenth of real air's (68 000 cells/s). (The default: it's a setting,
/// `Settings::sound`.) What matters is that it's well above the gas's own
/// speeds, so moving gas is barely squeezed: a fan blowing into a closed
/// box builds a little pressure and warms it a little, not (as at 200)
/// half an atmosphere, the gas behind it drawn down to 130 K; and the gas
/// may go as fast as MAX_MACH times it. A step's solve reaches across the
/// world (see airmg), and sound crosses a hundred cells a step.
pub const SOUND: f32 = 6800.0;
/// Ratio of heat capacities (air).
pub const GAMMA: f32 = 1.4;
/// How far out (in atmospheres) any cell's pressure equation may be left
/// by the solve: what the step carries keeps to the solve's answer only so
/// far, and an error e in it is a draught of some 60·e/γ cells/s (at 0.01,
/// 2 mm/s).
const SOLVE_TOL: f32 = 1e-2;
/// The most conjugate-gradient iterations a step's solve may take: so
/// many, or in a small world as many more as come to CG_CELLS cells' worth
/// (up to CG_MOST). (Small wrapped worlds need them: the solve's guide takes
/// the wrapped edges as held, a fair guess in a wide world, not in a
/// narrow one.)
const CG_ITERS: usize = 30;
const CG_CELLS: usize = 6_000_000;
const CG_MOST: usize = 300;
/// Wrapped round, as many times more. (The solve's guide takes the wrapped
/// edges as walls: only the iterations reach across, and a wide wrapped
/// world takes twice as many as an open one, 40 to 60. Cut off at 47, the
/// seams were left out by more than the rest, step on step: fast flows
/// across them (fan jets running round the world) fed that back till the
/// corner where the seams meet swung between top and bottom, doubling each
/// time, and the air blew up to the temperature cap in a few steps.)
const WRAP_ITERS: usize = 3;
/// Rounds settling what the gas carries (see `flow::settle_shares`).
const SHARE_ITERS: usize = 12;
const SHARE_TOL: f32 = 1e-2;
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
/// A fan's way (DIRS), in the top two bits, with F_FAN.
const FAN_SHIFT: u8 = 6;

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

/// The air grid's cells to a tile side (its cells are 2×2 of the world's).
const CT: usize = TILE / 2;

/// As `spans_of`, for spans on the air grid.
#[inline]
fn cspans_of(s: &Spans, y: usize) -> &[(usize, usize)] {
    &s[y / CT]
}

/// Working buffers for the air step.
#[derive(Default, Clone)]
pub struct Bufs {
    /// What each world cell is (F_ flags).
    cf: Vec<u8>,
    /// Scratch, a value per world cell.
    nt: Vec<f32>,
    /// The air grid (cells 2×2 of the world's: see `coarse`) and what was
    /// gathered into it.
    co: coarse::Coarse,
    /// Scratch, a value per air cell; each air cell's gas, heat, oxygen
    /// and smoke as the step leaves it.
    cn: Vec<f32>,
    out: Vec<[f32; 4]>,
    /// Each air cell's gas out through its four faces this step (left,
    /// right, top, bottom: see `flow::spread`); scratch for the world
    /// cells' other gases.
    mf: Vec<[f32; 4]>,
    spt: Vec<f32>,
    /// The air's other gases after the step, per air cell, and scratch
    /// for working it out (see `flow::spread`).
    spn: Vec<f32>,
    spx: [Vec<f32>; 3],
    /// The flow across each face of the air grid (see `flow`): x-faces,
    /// w + 1 a row (the face at the left of each cell, then the right
    /// edge's), and y-faces, h + 1 rows of w (the face above each cell,
    /// then the bottom edge's). In air cells/s.
    fu: Vec<f32>,
    fv: Vec<f32>,
    /// The flow carried along and pushed, before the pressure's push; how
    /// far each face gives to the pressure (0: shut); what each carries.
    nfu: Vec<f32>,
    nfv: Vec<f32>,
    bu: Vec<f32>,
    bv: Vec<f32>,
    qx: Vec<[f32; 4]>,
    qy: Vec<[f32; 4]>,
    /// Each air cell's gas per heat, oxygen and smoke shares as the step
    /// leaves them (see `flow::shares_after`).
    sh: Vec<[f32; 3]>,
    bal: Vec<flow::Balance>,
    /// How much of what leaves each air cell leaves (see `flow::limit`).
    lam: Vec<f32>,
    /// The world cells' velocities as this step last left them: any change
    /// since is someone else's (a blast, a body), passed on to the faces.
    cu: Vec<f32>,
    cv: Vec<f32>,
    /// The pressure solve (its finest grid's x: the pressure).
    mg: crate::airmg::Mg,
    /// The step's work on the air grid on the GPU, if there is one.
    gpu: gpu::Slot,
}

impl Bufs {
    fn fit(&mut self, fw: usize, fh: usize) {
        let fnn = fw * fh;
        for v in [&mut self.nt] {
            if v.len() != fnn {
                v.clear();
                v.resize(fnn, 0.0);
            }
        }
        if self.cf.len() != fnn {
            self.cf.clear();
            self.cf.resize(fnn, 0);
        }
        self.co.fit(fw, fh);
        let (w, h) = (self.co.w, self.co.h);
        let n = w * h;
        if self.mg.levels.first().is_none_or(|l| l.w != w || l.h != h) {
            self.mg.fit(w, h);
        }
        for v in [&mut self.cn, &mut self.lam] {
            if v.len() != n {
                v.clear();
                v.resize(n, 0.0);
            }
        }
        if self.out.len() != n {
            self.out.clear();
            self.out.resize(n, [0.0; 4]);
            self.mf.clear();
            self.mf.resize(n, [0.0; 4]);
        }
        for (v, len) in [(&mut self.fu, (w + 1) * h), (&mut self.nfu, (w + 1) * h), (&mut self.bu, (w + 1) * h), (&mut self.fv, w * (h + 1)), (&mut self.nfv, w * (h + 1)), (&mut self.bv, w * (h + 1))] {
            if v.len() != len {
                v.clear();
                v.resize(len, 0.0);
                // (A new size: the cells' velocities passed on afresh.)
                self.cu.clear();
            }
        }
        for (v, len) in [(&mut self.qx, (w + 1) * h), (&mut self.qy, w * (h + 1))] {
            if v.len() != len {
                v.clear();
                v.resize(len, [0.0; 4]);
            }
        }
        if self.sh.len() != n {
            self.sh.clear();
            self.sh.resize(n, [1.0, 0.0, 0.0]);
        }
    }

    /// All the gas still (the world's velocities were all set to 0).
    pub(crate) fn still(&mut self) {
        for v in [&mut self.fu, &mut self.fv, &mut self.cu, &mut self.cv] {
            v.iter_mut().for_each(|x| *x = 0.0);
        }
    }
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
    let sp_amb = crate::world::ambient_mix(w.settings.atmosphere);
    // (Only the gases there are.)
    let sp_cols: Vec<(usize, &[f32])> = w.sp.present().into_iter().filter_map(|k| w.sp.col(k).map(|c| (k, c))).collect();
    let heat_on = w.settings.gas_heat;
    let void = w.settings.edges == Edges::Void;
    let wrap = w.settings.edges == Edges::Wrap;
    let lite = mat::lite();
    // Worked on: tiles awake, or changed so far this step, and those beside
    // them (a neighbour's change alters a cell's neighbours). The rest
    // haven't changed: as they were, the air there asleep.
    // Of those, the cells' flags are rebuilt only where the world changed
    // (or a layer's), and the tiles about them: elsewhere they stand as
    // last step's, and the air there is only looked at, to see if it's
    // still (a stirred room over an unchanged world costs little).
    let (proc, rebuild): (Vec<bool>, Vec<bool>) = if first || w.act.awake.len() != tw * th || w.air_awake.len() != tw * th {
        (vec![true; tw * th], vec![true; tw * th])
    } else {
        let mut c = w.act.changed_now();
        for (k, a) in w.act.awake.iter().enumerate() {
            c[k] |= *a;
        }
        // (And where a layer's walls may have changed.)
        for l in w.layers.iter().filter(|l| l.used > 0) {
            for (k, ch) in l.act.changed_now().into_iter().enumerate() {
                c[k] |= ch || l.act.awake[k];
            }
        }
        let rebuild = w.act.grown(&c, wrap);
        let mut a = c;
        for (k, v) in a.iter_mut().enumerate() {
            *v = rebuild[k] || w.air_awake[k];
        }
        (w.act.grown(&a, wrap), rebuild)
    };
    // The layers' fixed walls shut the air at their cells too (one air for
    // all). (Not their moving parts: a connecting rod on a layer runs over
    // the cylinder it drives.)
    let walls: Vec<(&[mat::Mat], &[u16])> = w.layers.iter().filter(|l| l.used > 0).map(|l| (&l.mat[..], &l.body[..])).collect();
    let walled = |i: usize| walls.iter().any(|(m, b)| !lite[m[i] as usize].open && b[i] == 0);
    // And their fans and turbines work the air as the world's do.
    let parts: Vec<(&[mat::Mat], &[u16], &[u16])> = w.layers.iter().filter(|l| l.used > 0).map(|l| (&l.mat[..], &l.aux[..], &l.body[..])).collect();
    let wr: &World = w;
    // Whether the air at open cell i (flags c, neighbours bits; the row
    // below's start dn) is anything but still atmosphere.
    let stirred = |i: usize, x: usize, c: u8, bits: u8, dn: Option<usize>| {
        let p = wr.pr[i];
        let t = if c & F_VAPOUR != 0 { wr.t[i] } else { wr.gt[i] };
        wr.u[i].abs() + wr.v[i].abs() > EPS_V
            || (heat_on && (t - amb).abs() > EPS_T)
            || wr.soot[i] > EPS_SOOT
            || (wr.o2[i] - o2_amb).abs() > EPS_O2
            || sp_cols.iter().any(|&(k, c)| (c[i] - sp_amb[k]).abs() > EPS_O2)
            || c & (F_FAN | F_TURBINE) != 0
            || (bits & OPEN_BIT != 0 && (wr.pr[i + if x + 1 < width { 1 } else { 0 }] - p).abs() > EPS_P)
            || (bits & (OPEN_BIT << 2) != 0 && dn.is_some_and(|d| (wr.pr[d + x] - p).abs() > EPS_P))
            || (bits & 0xf0 != 0 && (p - 1.0).abs() > EPS_P)
    };
    let rows: Vec<(Vec<bool>, Vec<usize>)> = m
        .par_chunks_mut(width * TILE)
        .zip(f.par_chunks_mut(width * TILE))
        .zip(gd.par_chunks_mut(width * TILE))
        .zip(b.cf.par_chunks_mut(width * TILE))
        .enumerate()
        .map(|(ty, (((mc, fc), gc), cc))| {
            let mut act = vec![first; tw];
            let mut opened = Vec::new();
            let base = ty * TILE * width;
            let rows_here = mc.len() / width;
            // (The stretches of tiles worked on, side by side ones joined.)
            let mut runs: Vec<(usize, usize)> = Vec::new();
            for tx in (0..tw).filter(|&tx| rebuild[ty * tw + tx]) {
                let (a, b) = (tx * TILE, ((tx + 1) * TILE).min(width));
                match runs.last_mut() {
                    Some(r) if r.1 == a => r.1 = b,
                    _ => runs.push((a, b)),
                }
            }
            for r in 0..rows_here {
                for &(xa, xb) in &runs {
                    for x in xa..xb {
                        let k = r * width + x;
                        let i = base + k;
                        let y = ty * TILE + r;
                        let mt = wr.mat[i];
                        let lt = lite[mt as usize];
                        // (Shut by a layer's wall only, the gas there
                        // keeps what it has, shut in.)
                        let o = lt.open && !walled(i);
                        let tx = x / TILE;
                        if mc[k] != o || first {
                            act[tx] |= mc[k] != o;
                            if o {
                                if gc[k] < 0.0 || first {
                                    opened.push(i);
                                }
                            } else if !lt.open {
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
                                c |= F_FAN | ((wr.aux[i] & 3) as u8) << FAN_SHIFT;
                            }
                            if mt == TURBINE {
                                c |= F_TURBINE;
                            }
                            for &(lm, la, lb) in &parts {
                                if lb[i] != 0 {
                                    continue;
                                }
                                if lm[i] == FAN && la[i] & crate::signals::OFF == 0 && c & F_FAN == 0 {
                                    c |= F_FAN | ((la[i] & 3) as u8) << FAN_SHIFT;
                                }
                                if lm[i] == TURBINE {
                                    c |= F_TURBINE;
                                }
                            }
                            if wr.sealed[i] {
                                c |= F_SEALED;
                            }
                        }
                        cc[k] = c;
                        // Neighbours (from their materials: their mask may not be
                        // refreshed yet).
                        let (up, dn) = row_nbs(y, width, h, wrap);
                        let mut bits = 0u8;
                        for (d, j) in nbs(x, y * width, width, up, dn, wrap).into_iter().enumerate() {
                            match j {
                                Some(j) if lite[wr.mat[j] as usize].open && !walled(j) => bits |= OPEN_BIT << d,
                                Some(_) => {}
                                None if void => bits |= OUT_BIT << d,
                                None => {}
                            }
                        }
                        fc[k] = bits;
                        if o && !act[tx] {
                            act[tx] = stirred(i, x, c, bits, dn);
                        }
                    }
                }
            }
            // The rest worked on: their flags as they were, only whether
            // the air there is still (to the first cell that isn't).
            for tx in (0..tw).filter(|&tx| proc[ty * tw + tx] && !rebuild[ty * tw + tx]) {
                let (xa, xb) = (tx * TILE, ((tx + 1) * TILE).min(width));
                'tile: for r in 0..rows_here {
                    let y = ty * TILE + r;
                    let (_, dn) = row_nbs(y, width, h, wrap);
                    for x in xa..xb {
                        let k = r * width + x;
                        let c = cc[k];
                        if c & F_OPEN != 0 && stirred(base + k, x, c, fc[k], dn) {
                            act[tx] = true;
                            break 'tile;
                        }
                    }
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
                // Vapour just made from a liquid: VAPOUR_GAS times the
                // pressure about it (near a vacuum, little), but no more
                // than at one atmosphere (squeezed, it compounded: tar
                // cracking in a pocket sealed under it went to 400 atm).
                p = p.min(1.0) * crate::world::VAPOUR_GAS;
            }
            (i, p)
        })
        .collect();
    let amb_mix = crate::world::ambient_mix(w.settings.atmosphere);
    for (i, p) in fresh {
        w.pr[i] = p;
        let g = (p * amb / w.t_gas_or_vapour(i).max(1.0)).max(1e-4);
        w.gd[i] = g;
        // Its gas: as the gas about it (the atmosphere's if none); a
        // vapour's, its own.
        if first {
            continue;
        }
        if lite[w.mat[i] as usize].kind == Kind::Gas {
            w.sp.put(i, &[0.0; crate::gases::NS]);
            continue;
        }
        let (x, y) = (i % width, i / width);
        let (mut o, mut sp, mut c) = (0.0f32, [0.0f32; crate::gases::NS], 0.0f32);
        for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            if let Some(j) = w.nb(x, y, dx, dy)
                && w.open_mask[j]
                && w.gd[j] > 0.0
                && lite[w.mat[j] as usize].kind != Kind::Gas
            {
                o += w.o2[j];
                for (k, v) in sp.iter_mut().enumerate() {
                    *v += w.sp.get(j, k);
                }
                c += 1.0;
            }
        }
        if c > 0.0 {
            w.o2[i] = o / c;
            w.sp.put(i, &sp.map(|v| v / c));
        } else {
            w.o2[i] = o2_amb;
            w.sp.put(i, &amb_mix);
        }
    }
    // Gas in the pores of a powder covered by a liquid (a bed under it,
    // nothing open beside it) bubbles out through the liquid: no more than
    // an atmosphere stays. (Kept, a coke bed under cracking tar took a
    // share of the gas of every bubble of vapour that came past and went
    // to 90 atm, and the gas step blew up.)
    for i in 0..w.mat.len() {
        if w.gd[i] <= 0.0 || w.pr[i] <= 1.05 || lite[w.mat[i] as usize].kind != Kind::Powder {
            continue;
        }
        let (x, y) = (i % width, i / width);
        let (mut wet, mut open) = (false, false);
        for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            if let Some(j) = w.nb(x, y, dx, dy) {
                match lite[w.mat[j] as usize].kind {
                    Kind::Liquid => wet = true,
                    Kind::Empty | Kind::Gas => open = true,
                    _ => {}
                }
            }
        }
        if wet && !open {
            w.gd[i] /= w.pr[i];
            w.pr[i] = 1.0;
        }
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
    // Tiles falling asleep: their last slight drafts stop (on their
    // faces too).
    if w.air_awake.len() == awake.len() {
        let known = b.cu.len() == n;
        for t in 0..awake.len() {
            if w.air_awake[t] && !awake[t] {
                let (tx, ty) = (t % tw, t / tw);
                let (cx0, cx1) = (tx * TILE, ((tx + 1) * TILE).min(width));
                for y in ty * TILE..((ty + 1) * TILE).min(h) {
                    let (x0, x1) = (y * width + cx0, y * width + cx1);
                    w.u[x0..x1].fill(0.0);
                    w.v[x0..x1].fill(0.0);
                    if known {
                        b.cu[x0..x1].fill(0.0);
                        b.cv[x0..x1].fill(0.0);
                    }
                }
                // (The air grid's faces: its cells 2×2 of these.)
                let (aw, ah) = (b.co.w, b.co.h);
                if b.fu.len() == (aw + 1) * ah && b.fv.len() == aw * (ah + 1) {
                    let (ax0, ax1) = (tx * CT, ((tx + 1) * CT).min(aw));
                    for y in ty * CT..((ty + 1) * CT).min(ah) {
                        b.fu[flow::xf(aw, ax0, y)..=flow::xf(aw, ax1, y)].fill(0.0);
                        b.fv[flow::yf(aw, ax0, y)..flow::yf(aw, ax1, y)].fill(0.0);
                        b.fv[flow::yf(aw, ax0, y + 1)..flow::yf(aw, ax1, y + 1)].fill(0.0);
                    }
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

mod coarse;
mod flow;
mod gpu;
pub(crate) use gpu::{KERNELS as GPU_KERNELS, header as gpu_header};
use flow::{Ctx, Push, xf, yf};

/// The awake tiles and the asleep ones bordering them, together, per row
/// of tiles.
fn merge_spans(a: &Spans, b: &Spans) -> Spans {
    a.iter()
        .zip(b)
        .map(|(ra, rb)| {
            let mut v: Vec<(usize, usize)> = ra.iter().chain(rb).copied().collect();
            v.sort_unstable();
            let mut out: Vec<(usize, usize)> = Vec::with_capacity(v.len());
            for (x0, x1) in v {
                match out.last_mut() {
                    Some(l) if x0 <= l.1 => l.1 = l.1.max(x1),
                    _ => out.push((x0, x1)),
                }
            }
            out
        })
        .collect()
}

/// Changes to the world cells' velocities since the air last set them (a
/// blast, a body stamped, a region pasted) passed on to the air grid's
/// faces: each air cell's mean change (from `coarse::gather`, in b.out),
/// half to each of its faces. (The first time: the faces from the cells.)
/// `live`: the air grid's spans.
fn sync(b: &mut Bufs, live: &Spans, first: bool) {
    let (wd, h) = (b.co.w, b.co.h);
    let out = &b.out;
    if first {
        for y in 0..h {
            for x in 0..=wd {
                let l = if x > 0 { out[y * wd + x - 1][0] } else { out[y * wd][0] };
                let r = if x < wd { out[y * wd + x][0] } else { out[y * wd + wd - 1][0] };
                b.fu[xf(wd, x, y)] = 0.5 * (l + r);
            }
        }
        for y in 0..=h {
            for x in 0..wd {
                let a = if y > 0 { out[(y - 1) * wd + x][1] } else { out[x][1] };
                let c = if y < h { out[y * wd + x][1] } else { out[(h - 1) * wd + x][1] };
                b.fv[yf(wd, x, y)] = 0.5 * (a + c);
            }
        }
        return;
    }
    b.fu.par_chunks_mut(wd + 1).enumerate().for_each(|(y, fr)| {
        for &(x0, x1) in cspans_of(live, y) {
            for x in x0..x1 {
                let d = out[y * wd + x][0];
                if d != 0.0 {
                    fr[x] += 0.5 * d;
                    fr[x + 1] += 0.5 * d;
                }
            }
        }
    });
    // (The faces above each cell, then below: a row of faces at a time.)
    for below in [false, true] {
        b.fv.par_chunks_mut(wd).enumerate().for_each(|(fy, fr)| {
            let y = if below {
                if fy == 0 {
                    return;
                }
                fy - 1
            } else {
                if fy == h {
                    return;
                }
                fy
            };
            for &(x0, x1) in cspans_of(live, y) {
                for x in x0..x1 {
                    let d = out[y * wd + x][1];
                    if d != 0.0 {
                        fr[x] += 0.5 * d;
                    }
                }
            }
        });
    }
}

/// One air step (`begin` and `finish` with nothing between).
pub fn step(w: &mut World, dt: f32) {
    if let Some(p) = begin(w, dt) {
        finish(w, p);
    }
}

/// An air step begun: the world's gas gathered into the air grid, and its
/// work there sent off to the GPU (or done on the CPU).
pub struct Pending {
    b: Bufs,
    spans: Spans,
    edge: Spans,
    live: Spans,
    clive: Spans,
    k: Push,
    snd: f32,
    most: usize,
    gpu: Option<gpu::Pending>,
    clock: std::time::Instant,
}

/// Begin an air step: gather the world's gas into the air grid and send
/// its work there off to the GPU. Till `finish`, the world's gas may change
/// (heat, fire, chemistry): what a cell of the air grid gains or loses
/// meanwhile is kept, added to what the air left it.
pub fn begin(w: &mut World, dt: f32) -> Option<Pending> {
    if w.settings.atmosphere.is_vacuum() {
        return None;
    }
    let fw = w.w;
    let fh = w.h;
    let amb = w.settings.ambient;
    let gas = w.settings.atmosphere.gas();
    let heat_on = w.settings.gas_heat;
    let wrap = w.settings.edges == Edges::Wrap;
    let void = w.settings.edges == Edges::Void;
    let mut b = std::mem::take(&mut w.airb);
    b.fit(fw, fh);
    let mut clock = std::time::Instant::now();
    let (spans, edge) = refresh_open(w, &mut b);
    let live = merge_spans(&spans, &edge);
    // (All still: nothing to do.)
    if live.iter().all(|r| r.is_empty()) {
        lap(0, &mut clock);
        w.airb = b;
        return None;
    }
    // The air grid: its cells twice the world's, so its speeds (cells/s)
    // and accelerations half.
    let (width, h) = (b.co.w, b.co.h);
    let clive = coarse::coarse_spans(&live, width);
    let snd = w.settings.sound.clamp(SOUND_RANGE.0, SOUND_RANGE.1);
    let vmax_f = max_speed(snd);
    let (snd, vmax) = (0.5 * snd, 0.5 * vmax_f);

    // ---- The state at the start, gathered into the air grid ----
    // (The first time, or at a new size: every velocity new to the air.)
    let n = w.mat.len();
    let first = b.cu.len() != n || b.cv.len() != n;
    if first {
        b.cu = vec![0.0; n];
        b.cv = vec![0.0; n];
    }
    coarse::gather(w, &b.cf, &clive, &mut b.co, &b.cu, &b.cv, &mut b.out, amb, heat_on, wrap, void);
    // (Gases no longer anywhere: their columns let go.)
    for k in std::mem::take(&mut b.co.drop) {
        w.sp.drop_col(k);
    }
    sync(&mut b, &clive, first);
    lap(0, &mut clock);

    let k = Push {
        dt,
        damp: (1.0 - DRAG * dt).max(0.0),
        porous: 1.0 / (1.0 + POROUS_DRAG * dt),
        fan_acc: 0.5 * FAN_ACC,
        fan_speed: 0.5 * FAN_SPEED,
        heat_on,
        vmax,
    };
    let most = CG_ITERS.max((CG_CELLS / (width * h).max(1)).min(CG_MOST)) * if wrap { WRAP_ITERS } else { 1 };

    // ---- On the GPU, if there is one: all of what follows to the hand-back ----
    let pending = {
        // The tiles: awake (1), worked on (2).
        let (tw_, th_) = (fw.div_ceil(TILE), fh.div_ceil(TILE));
        let mut tiles = vec![0u32; tw_ * th_];
        for (ty, row) in live.iter().enumerate() {
            for &(x0, x1) in row {
                for tx in x0 / TILE..x1.div_ceil(TILE) {
                    tiles[ty * tw_ + tx] |= 2;
                }
            }
        }
        for (t, &aw) in w.air_awake.iter().enumerate() {
            if aw {
                tiles[t] |= 1;
            }
        }
        let s = gpu::Step { tiles: &tiles, dt, push: &k, wrap, void, a0: dt * dt * snd * snd, kd: dt * snd * snd / GAMMA, o2_amb: gas.o2, most };
        gpu::begin(&mut b.gpu, &b.co, &b.fu, &b.fv, &s, heat_on)
    };
    lap(2, &mut clock);
    let mut p = Pending { b, spans, edge, live, clive, k, snd, most, gpu: pending, clock };
    if p.gpu.is_none() {
        on_cpu(w, &mut p);
    }
    Some(p)
}

/// The work on the air grid, on the CPU: the flow carried and pushed, the
/// pressure solve, what each face carries, and each air cell's gas, heat,
/// oxygen and smoke shares as left (into `out`).
fn on_cpu(w: &World, p: &mut Pending) {
    let Pending { b, spans, edge, clive, k, snd, most, clock, .. } = p;
    let (clive, k, snd, most) = (&*clive, &*k, *snd, *most);
    let dt = k.dt;
    let vmax = k.vmax;
    let (width, h) = (b.co.w, b.co.h);
    let tw = w.w.div_ceil(TILE);
    let Bufs { co, cn, out, mf, fu, fv, nfu, nfv, bu, bv, qx, qy, sh, bal, lam, mg, .. } = b;
    let c = Ctx {
        w: width,
        h,
        wrap: w.settings.edges == Edges::Wrap,
        void: w.settings.edges == Edges::Void,
        cf: &co.cf,
        awake: &w.air_awake,
        tw,
        g: &co.g,
        p: &co.p,
        tg: &co.tg,
        o2: &co.o2,
        soot: &co.soot,
        o2_amb: w.settings.atmosphere.gas().o2,
        phi: &co.phi,
        ax: &co.ax,
        ay: &co.ay,
        grav: &co.grav,
        fan: &co.fan,
    };
    // ---- The flow carried along and pushed; what each face carries ----
    flow::predict(&c, clive, fu, fv, nfu, nfv, bu, bv, k);
    flow::prep_faces(&c, clive, nfu, nfv, bu, bv, qx, qy, dt * dt * snd * snd, dt);
    lap(1, clock);

    // ---- The pressure solve: implicit sound waves (see flow::assemble) ----
    flow::assemble(&c, clive, nfu, nfv, qx, qy, &mut mg.levels[0], dt);
    lap(2, clock);
    let active: Vec<bool> = spans.iter().zip(edge.iter()).map(|(r, e)| !r.is_empty() || !e.is_empty()).collect();
    let (iters, _) = mg.pcg(&active, CT, most, SOLVE_TOL);
    COUNTS[0].fetch_add(iters as u64, std::sync::atomic::Ordering::Relaxed);
    lap(3, clock);

    // ---- The pressure's push; what the faces carry, cell by cell ----
    let he = mg.levels[0].he;
    flow::correct(&c, clive, &mg.levels[0].x, &mg.levels[0].dx, he, nfu, nfv, qx, qy, fu, fv, dt * snd * snd / GAMMA);
    flow::face_fluxes(&c, clive, fu, fv, nfu, nfv, qx, qy);
    lap(4, clock);
    flow::shares_after(&c, clive, fu, fv, sh, dt, vmax);
    let settled = flow::settle_shares(&c, clive, qx, qy, sh, bal, cn, SHARE_ITERS, SHARE_TOL, dt);
    COUNTS[1].fetch_add(settled as u64, std::sync::atomic::Ordering::Relaxed);
    lap(5, clock);
    flow::limit(&c, clive, qx, qy, sh, lam, dt);
    // Each air cell's gas, heat, oxygen and smoke shares as left.
    {
        let (qx, qy, sh, lam) = (&*qx, &*qy, &*sh, &*lam);
        out.par_chunks_mut(width).zip(mf.par_chunks_mut(width)).enumerate().for_each(|(y, (orow, mrow))| {
            for &(x0, x1) in cspans_of(clive, y) {
                for x in x0..x1 {
                    let i = y * width + x;
                    if !c.flows(i) {
                        continue;
                    }
                    let (q, mo) = flow::carry(&c, qx, qy, sh, lam, x, y, dt);
                    let g = q[0].max(1e-6);
                    orow[x] = [g, q[1].max(0.0), (q[2] / g).clamp(0.0, 1.0), (q[3] / g).clamp(0.0, 1.0)];
                    mrow[x] = mo;
                }
            }
        });
    }
}

/// Finish an air step begun: wait for the GPU, and hand the air's gas back
/// to the world's cells.
pub fn finish(w: &mut World, p: Pending) {
    let mut p = p;
    // (The solve's time: what's left of it to wait for.)
    p.clock = std::time::Instant::now();
    if let Some(g) = p.gpu.take() {
        let Bufs { fu, fv, out, mf, gpu: gslot, .. } = &mut p.b;
        match gpu::finish(gslot, g, fu, fv, out, mf) {
            Some((iters, passes)) => {
                COUNTS[0].fetch_add(iters as u64, std::sync::atomic::Ordering::Relaxed);
                COUNTS[1].fetch_add(passes as u64, std::sync::atomic::Ordering::Relaxed);
                lap(3, &mut p.clock);
            }
            None => on_cpu(w, &mut p),
        }
    }
    let Pending { mut b, spans, live, clive, k: push, mut clock, .. } = p;
    let (fw, fh) = (w.w, w.h);
    let amb = w.settings.ambient;
    let gas = w.settings.atmosphere.gas();
    let heat_on = w.settings.gas_heat;
    let wrap = w.settings.edges == Edges::Wrap;
    let dt = push.dt;
    let (vmax, vmax_f) = (push.vmax, 2.0 * push.vmax);
    let tw = fw.div_ceil(TILE);
    let Bufs { cf: fcf, nt, co, out, mf, fu, fv, cu, cv, spt, spn, spx, .. } = &mut b;
    // The air's other gases, carried as the gas was. (The gases there
    // are: as gathered, and those put in meanwhile; where they are, as
    // gathered and as they are now, after the rest of the step.)
    co.respecies(&w.sp.present(), &crate::world::ambient_mix(w.settings.atmosphere));
    {
        let now = coarse::sp_tiles(w, &co.sp_k, true);
        for (a, b) in co.spm.iter_mut().zip(&now) {
            *a |= *b;
        }
    }
    {
        let c = flow::Ctx {
            w: co.w,
            h: co.h,
            wrap,
            void: w.settings.edges == Edges::Void,
            cf: &co.cf,
            awake: &w.air_awake,
            tw: fw.div_ceil(TILE),
            g: &co.g,
            p: &co.p,
            tg: &co.tg,
            o2: &co.o2,
            soot: &co.soot,
            o2_amb: gas.o2,
            phi: &co.phi,
            ax: &co.ax,
            ay: &co.ay,
            grav: &co.grav,
            fan: &co.fan,
        };
        flow::spread(&c, &clive, &co.sp, mf, out, &crate::world::ambient_mix(w.settings.atmosphere), &co.spm, fw, &co.sp_k, spn, spx);
    }
    let spn = &*spn;
    // Back to the world's cells.
    {
        let take = |v: &mut Vec<f32>| std::mem::take(v);
        let mut o = coarse::Out { gd: take(&mut w.gd), gt: take(&mut w.gt), t: take(&mut w.t), pr: take(&mut w.pr), soot: take(&mut w.soot), u: take(&mut w.u), v: take(&mut w.v), power: take(&mut w.power), o2: take(nt), cu: take(cu), cv: take(cv), sp: std::mem::take(&mut w.sp) };
        let k = coarse::Back { amb, heat_on, dt, vmax: vmax_f, decay: 1.0 - 0.12 * dt, ke: 0.5 * gas.rho * VOL * w.gas_factor() * DX * DX, cg_unit: w.gas_capacity() };
        let cms = coarse::mask_spans(&clive, &co.spm, fw, CT);
        let tot = coarse::species_totals(w, fcf, &cms, co, out, spn, mf, &o.sp, &o.gd);
        coarse::hand_back(w, fcf, &clive, co, out, &tot, fu, fv, &mut o, &k);
        w.gd = o.gd;
        w.gt = o.gt;
        w.t = o.t;
        w.pr = o.pr;
        w.soot = o.soot;
        w.u = o.u;
        w.v = o.v;
        w.power = o.power;
        *nt = o.o2;
        *cu = o.cu;
        *cv = o.cv;
        w.sp = o.sp;
    }
    // The flow kept for next step: no faster than the gas may go (the
    // step itself carried what the solve said, to keep to it).
    for f in [&mut *fu, &mut *fv] {
        f.par_iter_mut().for_each(|u| *u = u.clamp(-vmax, vmax));
    }
    lap(6, &mut clock);
    // Oxygen also spreads by diffusion, so a still fire can breathe.
    {
        let mut o2 = std::mem::take(&mut w.o2);
        let flags = &w.nb_buf;
        let awake = &w.air_awake;
        let (cf, ot) = (&*fcf, &*nt);
        let gdo = &w.gd;
        let amb_o2 = gas.o2;
        rows_mut!(fw, [o2], |y, (or)| {
            let (up, dn) = row_nbs(y, fw, fh, wrap);
            let row = y * fw;
            for &(x0, x1) in spans_of(&live, y) {
                for x in x0..x1 {
                    let i = row + x;
                    or[x] = ot[i];
                    let ci = cf[i];
                    if ci & (F_OPEN | F_SEALED) != F_OPEN || !awake[(y / TILE) * tw + x / TILE] {
                        continue;
                    }
                    let fl = flags[i];
                    let nb = nbs(x, row, fw, up, dn, wrap);
                    let pi = perm(ci);
                    // (By amount: what one cell gives its neighbour takes,
                    // however much gas each holds — hot thin burnt gas
                    // beside cold air neither makes oxygen nor loses it.)
                    let gi = gdo[i];
                    if gi <= 1e-6 {
                        continue;
                    }
                    let mut d = 0.0;
                    for k in 0..4 {
                        if fl & (OPEN_BIT << k) != 0 {
                            let j = nb[k].unwrap();
                            if cf[j] & F_SEALED == 0 && gdo[j] > 0.0 {
                                d += pi.min(perm(cf[j])) * gi.min(gdo[j]) / gi * (ot[j] - ot[i]);
                            }
                        } else if fl & (OUT_BIT << k) != 0 {
                            d += pi * (amb_o2 - ot[i]);
                        }
                    }
                    or[x] = ot[i] + 0.25 * d;
                }
            }
        });
        w.o2 = o2;
        // The air's other gases spread the same way.
        use crate::gases::NS;
        // (Packed: only the gases there are, kn a cell; only where they
        // are, the tiles of `spm`, which are all that change. A cell beside
        // them is read from its column, as it stays.)
        let ks = &co.sp_k[..];
        let kn = ks.len();
        let amb_all = crate::world::ambient_mix(w.settings.atmosphere);
        let amb_sp: Vec<f32> = ks.iter().map(|&k| amb_all[k]).collect();
        if kn > 0 {
            spt.resize(w.sp.len() * kn, 0.0);
            let cols: Vec<&[f32]> = ks.iter().map(|&k| w.sp.col(k).unwrap_or(&[])).collect();
            let (spm, tw) = (&co.spm, fw.div_ceil(TILE));
            spt.par_chunks_mut(fw * kn).enumerate().for_each(|(y, d)| {
                for tx in (0..tw).filter(|&tx| spm[(y / TILE) * tw + tx]) {
                    for x in tx * TILE..((tx + 1) * TILE).min(fw) {
                        for q in 0..kn {
                            d[x * kn + q] = cols[q][y * fw + x];
                        }
                    }
                }
            });
        }
        let st = &*spt;
        let gdv = &w.gd;
        let (uu, vv) = (&w.u, &w.v);
        let spm = &co.spm;
        let mut sp = std::mem::take(&mut w.sp);
        // (Each row writes its own cells of the columns.)
        let pcols: Vec<coarse::PM> = ks.iter().map(|&k| coarse::PM(sp.col_mut(k).as_mut_ptr())).collect();
        let pcols = &pcols[..];
        let fms = coarse::mask_spans(&live, spm, fw, TILE);
        (0..if kn > 0 { fh } else { 0 }).into_par_iter().for_each(|y| {
            let (up, dn) = row_nbs(y, fw, fh, wrap);
            let row = y * fw;
            for &(x0, x1) in spans_of(&fms, y) {
                for x in x0..x1 {
                    let i = row + x;
                    let ci = cf[i];
                    if ci & (F_OPEN | F_SEALED) != F_OPEN || !awake[(y / TILE) * tw + x / TILE] {
                        continue;
                    }
                    let fl = flags[i];
                    let nb = nbs(x, row, fw, up, dn, wrap);
                    let pi = perm(ci);
                    let gi = gdv[i];
                    if gi <= 1e-6 || !spm[(y / TILE) * tw + x / TILE] {
                        continue;
                    }
                    let mut d = [0.0f32; NS];
                    let mut any = false;
                    let mut edge_x = [0.0f32; NS];
                    let own = &st[i * kn..i * kn + kn];
                    let si = uu[i].abs() + vv[i].abs();
                    for k in 0..4 {
                        // (By amount: what one cell gives its neighbour
                        // takes, however much gas each holds.)
                        let (wt, from) = if fl & (OPEN_BIT << k) != 0 {
                            let j = nb[k].unwrap();
                            if cf[j] & F_SEALED != 0 || gdv[j] <= 0.0 {
                                continue;
                            }
                            let wt = pi.min(perm(cf[j])) * gi.min(gdv[j]) / gi * eddy(si.max(uu[j].abs() + vv[j].abs()), dt);
                            if spm[((j / fw) / TILE) * tw + (j % fw) / TILE] {
                                (wt, &st[j * kn..j * kn + kn])
                            } else {
                                // SAFETY: outside the tiles worked on, read only.
                                for q in 0..kn {
                                    edge_x[q] = unsafe { *pcols[q].0.add(j) };
                                }
                                (wt, &edge_x[..kn])
                            }
                        } else if fl & (OUT_BIT << k) != 0 {
                            (pi * eddy(si, dt), &amb_sp[..])
                        } else {
                            continue;
                        };
                        for q in 0..kn {
                            let df = from[q] - own[q];
                            if df != 0.0 {
                                d[q] += wt * df;
                                any = true;
                            }
                        }
                    }
                    if any {
                        for q in 0..kn {
                            // SAFETY: cell i of column q, this row's alone.
                            unsafe { *pcols[q].0.add(i) = (own[q] + d[q]).clamp(0.0, 1.0) };
                        }
                    }
                }
            }
        });
        w.sp = sp;
    }
    lap(7, &mut clock);
    if heat_on {
        relax_thin(w, &mut b, &spans);
    }
    lap(8, &mut clock);
    w.airb = b;
}

/// How far the air's other gases spread by diffusion a step (as oxygen's
/// 0.25, but slower: so a pool of carbon dioxide lies in a low place for a
/// while, and a puff of chlorine drifts as a cloud).
const SP_DIFF: f32 = 0.04;

/// How far the air's other gases spread a step between two cells, still
/// air's diffusion and the stirring of the flow (eddy diffusion: a
/// mixing length of about a tenth of a cell per cell the gas moves), at
/// most what keeps the step stable. `speed` the faster cell's (cells/s).
#[inline]
fn eddy(speed: f32, dt: f32) -> f32 {
    (SP_DIFF + 0.1 * speed * dt).min(0.25)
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

