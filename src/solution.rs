//! Solutions: an acid, a base or a salt (a pair of ions, see `salts`), or
//! sugar, dissolved in water.
//!
//! A solution cell's extra (`aux`) says what's dissolved (its cation and
//! anion; hydrochloric acid, sulfuric and nitric acid, lye and salt water
//! are their own materials, the rest METAL_SALT_SOL, "Solution"), its `fuel`
//! how much: equivalents (moles of charge) a litre, so that 12 is
//! concentrated hydrochloric acid and a cell of it neutralises a cell of
//! lye at 12. Sugar water's `fuel` is cells of sugar a cell.
//!
//! - Crystals touching water (or the same solution with room) dissolve
//!   into it, up to what it holds at its temperature (saltpetre nearly
//!   eight times as much boiling as cold).
//! - Solutions even out with the water and the same solution beside them;
//!   different ones trade places now and then (mixing), when their ions
//!   don't react (see `acid`).
//! - Too strong for its temperature (cooled), a solution drops crystals;
//!   ammonia water and carbonic acid give off their gas instead.
//! - Boiled or frozen off, the water leaves what was in it behind: in the
//!   solution beside it, or as crystals.
//! - Strong solutions are denser (brine sinks under fresh water), freeze
//!   colder and boil hotter (by how many particles are dissolved); syrup is
//!   thick.

use crate::mat::{self, Mat, Transition, HCL, ICE, LYE, METAL_SALT_SOL, NACL, NITRIC, STEAM, SUGAR, SUGAR_WATER, SALT_WATER, SULFURIC, WATER};
use crate::salts::{self, Cat, Kind, Pair};
use crate::world::World;

pub use crate::salts::an::{ALUMINATE, CARBONATE, CHLORIDE, HYDROXIDE, NITRATE, NITRITE, SULFATE, SULFITE, ZINCATE};
pub use crate::salts::DRY;

/// In nitric acid's extra: mixed with hydrochloric (aqua regia).
pub const AQUA: u16 = 1 << 15;

/// Less than this (eq/L) is plain water.
pub const LEAST: f32 = 0.002;

pub fn is_solution(m: Mat) -> bool {
    matches!(m, SALT_WATER | SUGAR_WATER | METAL_SALT_SOL | HCL | SULFURIC | LYE | NITRIC)
}

/// Acids and lye (named: the strength slider reads their percent).
pub fn is_acid_or_base(m: Mat) -> bool {
    matches!(m, HCL | SULFURIC | LYE | NITRIC)
}

pub fn is_crystal(m: Mat) -> bool {
    matches!(m, NACL | SUGAR | mat::METAL_SALT | mat::HYDROXIDE)
}

/// A metal's code in an extra (bits 10-15, copper 0): an oxide's metal, as
/// a salt's cation.
pub fn metal_code(k: usize) -> u16 {
    salts::encode(Pair::metal(k, 0)) & 0xfc00
}

pub fn metal_of(aux: u16) -> usize {
    match salts::decode(aux & 0xfc00).c {
        Cat::M(k, _) => k,
        _ => 0,
    }
}

fn na() -> usize {
    salts::metal_index("Na")
}

/// The ions in a solution cell (None: sugar water, or not a solution).
pub fn pair_of(m: Mat, aux: u16) -> Option<Pair> {
    Some(match m {
        HCL => Pair::new(Cat::H, CHLORIDE),
        SULFURIC => Pair::new(Cat::H, SULFATE),
        NITRIC if aux & AQUA != 0 => Pair::new(Cat::H, salts::an::AQUA),
        NITRIC => Pair::new(Cat::H, NITRATE),
        LYE => Pair::metal(na(), HYDROXIDE),
        SALT_WATER => Pair::metal(na(), CHLORIDE),
        METAL_SALT_SOL => salts::decode(aux),
        _ => return None,
    })
}

/// The material and extra a solution of pair p is.
pub fn mat_of(p: Pair) -> (Mat, u16) {
    let p = salts::with_metal(p);
    match (p.c, p.a) {
        (Cat::H, CHLORIDE) => (HCL, 0),
        (Cat::H, SULFATE) => (SULFURIC, 0),
        (Cat::H, NITRATE) => (NITRIC, 0),
        (Cat::H, salts::an::AQUA) => (NITRIC, AQUA),
        (Cat::M(k, _), HYDROXIDE) if k == na() => (LYE, 0),
        (Cat::M(k, _), CHLORIDE) if k == na() => (SALT_WATER, 0),
        _ => (METAL_SALT_SOL, salts::encode(p)),
    }
}

/// The ions in cell i, and how much (eq/L), if it's an ionic solution.
pub fn ions_at(w: &World, i: usize) -> Option<(Pair, f32)> {
    pair_of(w.mat[i], w.aux[i]).map(|p| (p, w.fuel[i].max(0.0)))
}

/// Cell i becomes a solution of p at n (eq/L), keeping its temperature:
/// water, if that's what p is or there's next to none.
pub fn write(w: &mut World, i: usize, p: Pair, n: f32) {
    w.mark(i);
    if n < LEAST || matches!(salts::kind(p), Some(Kind::Water)) {
        w.mat[i] = WATER;
        w.aux[i] = 0;
        w.fuel[i] = 1.0;
        return;
    }
    let (m, aux) = mat_of(p);
    w.mat[i] = m;
    w.aux[i] = aux;
    w.fuel[i] = n;
}

/// The most a cell of solution m (extra aux) holds at t: eq/L, or for
/// sugar cells of it.
pub fn saturated_aux(m: Mat, aux: u16, t: f32) -> f32 {
    match pair_of(m, aux) {
        Some(p) => salts::saturated(p, t),
        // Sugar: twice its weight cold, nearly five times hot.
        None => 0.65 + 0.35 * ((t - 293.0) / 80.0).clamp(0.0, 1.0),
    }
}

/// What a solution is painted with, at `strength` of saturated at room
/// temperature (of concentrated, for an acid): (extra, amount).
pub fn painted(m: Mat, aux: u16, strength: f32) -> (u16, f32) {
    let aux = if m == METAL_SALT_SOL { aux & salts::IDENT } else { aux };
    (aux, strength.clamp(0.0, 1.0) * saturated_aux(m, aux, 293.0))
}

// ---- What a solution looks and behaves like ----

/// Sugar water: how strong (of the strongest syrup).
fn sugar(n: f32) -> f32 {
    n.clamp(0.0, 1.0)
}

/// Colour of a solution cell: water tinted by what's in it.
pub fn color(m: Mat, aux: u16, n: f32) -> [u8; 3] {
    let base = mat::get(WATER).color;
    let (tint, f) = match pair_of(m, aux) {
        None => ([205, 165, 85], (sugar(n) / 0.9).clamp(0.0, 1.0)),
        Some(p) => {
            let tint = match m {
                NITRIC if aux & AQUA != 0 => [232, 150, 60],
                HCL | SULFURIC | LYE | NITRIC => mat::get(m).color,
                SALT_WATER => [95, 125, 190],
                _ => salts::sol_color(p),
            };
            // (Full colour at the strength of concentrated acid, or at
            // half saturated for a salt.)
            let full = match salts::kind(p) {
                Some(Kind::Acid { cap }) => cap,
                _ => (0.5 * salts::saturated(p, 293.0)).max(0.05),
            };
            (tint, (n / full).clamp(0.0, 1.0))
        }
    };
    let f = f.sqrt();
    std::array::from_fn(|c| (base[c] as f32 + (tint[c] as f32 - base[c] as f32) * f) as u8)
}

/// Density (kg/m³) of a solution cell.
pub fn weight(m: Mat, aux: u16, n: f32) -> f32 {
    match m {
        // (Concentrated: 1180, 1840, 1410 kg/m³; 50 % lye 1525.)
        HCL => 1000.0 + 15.0 * n,
        SULFURIC => 1000.0 + 22.8 * n,
        NITRIC => 1000.0 + 27.0 * n,
        LYE => 1000.0 + 27.6 * n,
        SUGAR_WATER => 1000.0 + 450.0 * sugar(n),
        _ => match pair_of(m, aux) {
            // The salt in it, less the water it puts out of the way.
            Some(p) => {
                let kg = salts::kg_per_l(p, n) * 1000.0;
                let rho = salts::info(p).map_or(2.5, |x| x.rho) * 1000.0;
                1000.0 + kg * (1.0 - 1000.0 / rho).max(0.1)
            }
            None => 1000.0,
        },
    }
}

/// Viscosity multiplier (syrup: hundreds of times water's when strong).
pub fn thickness(m: Mat, aux: u16, n: f32) -> f32 {
    let x = match m {
        SUGAR_WATER => 6.5 * sugar(n),
        // Strong sulfuric acid is oily (~25 times water), strong lye
        // thicker still (~80).
        SULFURIC => 3.2 * n / 36.8,
        LYE => 4.4 * n / 19.0,
        _ => match pair_of(m, aux) {
            // (Strong salt solutions a little: a few times water's.)
            Some(p) if matches!(salts::kind(p), Some(Kind::Salt(_))) => 1.2 * (n / salts::saturated(p, 293.0).max(0.1)).min(2.0),
            _ => 0.0,
        },
    };
    x.exp()
}

/// The Strength slider's reading: of saturated, or an acid's percent.
pub fn strength_label(m: Mat, v: f32) -> String {
    let conc = match m {
        HCL => 37.0,
        SULFURIC => 98.0,
        NITRIC => 68.0,
        // (Saturated lye is half sodium hydroxide.)
        LYE => 52.0,
        _ => 0.0,
    };
    if conc > 0.0 { format!("{:.0} %", v * conc) } else { format!("{:.0} % saturated", v * 100.0) }
}

/// A metal salt crystal's name ("Copper sulfate").
pub fn metal_salt_name(aux: u16) -> String {
    salts::name(salts::decode(aux))
}

/// A metal salt crystal's colour.
pub fn crystal_color(aux: u16) -> [u8; 3] {
    salts::crystal_color(salts::decode(aux), aux & DRY != 0)
}

/// Name of a solution cell ("Salt water, 40 % saturated").
pub fn name(m: Mat, aux: u16, n: f32, t: f32) -> String {
    let Some(p) = pair_of(m, aux) else {
        let what = if sugar(n) > 0.4 { "Syrup" } else { "Sugar water" };
        return format!("{what}, {:.0} % saturated", (n / saturated_aux(m, aux, t) * 100.0).min(999.0));
    };
    match salts::kind(p) {
        Some(Kind::Acid { cap }) => {
            let conc = match m {
                HCL => 37.0,
                SULFURIC => 98.0,
                _ => 68.0,
            };
            format!("{}, {:.0} %", salts::name(p), n / cap * conc)
        }
        Some(Kind::Volatile { .. }) => format!("{}, {:.1} mol/L", salts::name(p), n),
        _ => {
            let what = match m {
                LYE => "Lye".to_string(),
                SALT_WATER => "Salt water".to_string(),
                _ => format!("{} solution", salts::name(p)),
            };
            let s = n / salts::saturated(p, t).max(1e-6);
            format!("{what}, {:.0} % saturated", (s * 100.0).min(999.0))
        }
    }
}

/// Boiling (with the pressure, as water, hotter by what's dissolved) and
/// freezing (colder) for a solution cell.
pub fn transitions(m: Mat, aux: u16, n: f32, p: f32) -> (Option<Transition>, Option<Transition>) {
    let (up, down) = match m {
        // (Acids and lye as measured: 68 % nitric acid boils at 121 °C,
        // 98 % sulfuric at 337 °C.)
        HCL => (10.0 * n / 12.0, 30.0 * n / 12.0),
        NITRIC => (48.0 * n / 15.0, 40.0 * n / 15.0),
        SULFURIC => (240.0 * n / 36.8, 20.0 * n / 36.8),
        LYE => (45.0 * n / 19.0, 15.0 * n / 19.0),
        SUGAR_WATER => (10.0 * sugar(n), 15.0 * sugar(n)),
        // Salts: by the particles dissolved (saturated brine boils at
        // ~108 °C and freezes at ~-21).
        _ => {
            let osm = pair_of(m, aux).map_or(0.0, |q| salts::particles(q, n));
            ((0.51 * osm).min(60.0), (1.86 * osm).min(60.0))
        }
    };
    let boil = mat::boils_at(373.15, 2257e3, 0.018, p) + up;
    (Some(Transition { t: boil, to: STEAM, latent: 2257e3 }), Some(Transition { t: 273.15 - down, to: ICE, latent: 334e3 }))
}

const N4: [(i32, i32); 4] = [(1, 0), (-1, 0), (0, 1), (0, -1)];

/// A solution or crystal cell's step: dissolving, evening out, dropping
/// crystals.
pub fn step(w: &mut World, i: usize, dh: f32) {
    // (Dissolving and mixing in real time: `dh` runs heat_speed times
    // faster, for heating and cooling.)
    let dt = dh / w.settings.heat_speed.max(1.0);
    let m = w.mat[i];
    if m == SUGAR || m == SUGAR_WATER {
        sugar_step(w, i, dt);
        return;
    }
    if salts::heat(w, i, dh) {
        return;
    }
    let (x, y) = (i % w.w, i / w.w);
    let (dx, dy) = N4[w.rng.below(4)];
    if let Some(p) = salts::crystal_pair(m, w.aux[i]) {
        // ---- Dissolving into water beside it ----
        let Some(j) = w.nb(x, y, dx, dy) else { return };
        if !w.rng.chance((2.0 * dt).min(1.0)) {
            return;
        }
        let same = ions_at(w, j).is_some_and(|(q, _)| q == salts::with_metal(p));
        if !(w.mat[j] == WATER || same) {
            return;
        }
        let have = if same { w.fuel[j] } else { 0.0 };
        let per = salts::crystal_eq(p);
        let take = (salts::saturated(p, w.t[j]) - have).max(0.0).min(0.05 * per).min(w.fuel[i] * per);
        if take < LEAST {
            return;
        }
        write(w, j, p, have + take);
        w.fuel[i] -= take / per;
        w.mark(i);
        if w.fuel[i] <= 1e-3 {
            w.clear_cell(i);
        }
        return;
    }
    let Some((p, n)) = ions_at(w, i) else { return };
    // ---- An ammine complex, hot: the ammonia goes off, the hydroxide
    // (silver's oxide) comes back down ----
    if p.a == salts::an::AMMINE && w.t[i] > 330.0 {
        w.mark(i);
        let rate = 0.5 * ((w.t[i] - 330.0) / 30.0).min(3.0);
        if !w.rng.chance((rate * dh).min(1.0)) {
            return;
        }
        let salts::Cat::M(k, _) = p.c else { return };
        let l = crate::acid::ammines(k).unwrap_or(2.0);
        let t = w.t[i];
        if !salts::put_gas(w, i, false, mat::AMMONIA, l * n * 1000.0, t) {
            return;
        }
        let hp = salts::Pair::metal(k, salts::an::HYDROXIDE);
        let cells_of = n * 1000.0 / salts::charge(hp.c) as f32 / salts::cat_mol_per_cell(hp);
        if w.rng.chance(cells_of.min(1.0)) {
            let (cm, ca) = salts::crystal_mat(hp);
            w.set_aux(i, cm, t, ca);
        } else {
            write(w, i, hp, 0.0);
        }
        return;
    }
    // ---- Too strong for its temperature: crystals (or gas) come out ----
    let sat = salts::saturated(p, w.t[i]);
    if n > sat * 1.02 + LEAST {
        match salts::kind(p) {
            Some(Kind::Salt(_)) => {
                w.mark(i);
                if w.rng.chance((0.5 * dh).min(1.0)) {
                    // (As many cells as the excess, on average, become
                    // crystals; the rest give theirs up to them.)
                    let per = salts::crystal_eq(p);
                    let t = w.t[i];
                    // (The crystal cell's own saturated share goes into
                    // it too: by the mole on average.)
                    if w.rng.chance(((n - sat) / (per - sat).max(1e-6)).min(1.0)) {
                        let (cm, ca) = salts::crystal_mat(p);
                        w.set_aux(i, cm, t, ca);
                    } else {
                        w.fuel[i] = sat;
                    }
                }
                return;
            }
            Some(Kind::Volatile { gas, per_eq, .. }) => {
                w.mark(i);
                // The excess fizzes off (into the open beside it; with no
                // room, it waits).
                let t = w.t[i];
                if w.rng.chance((1.0 * dt).min(1.0)) && salts::put_gas(w, i, false, gas, (n - sat) * per_eq * 1000.0, t) {
                    write(w, i, p, sat);
                }
                return;
            }
            _ => {}
        }
    }
    // ---- Evening out with the water or solution beside it ----
    // (Slowly: diffusion is, over a cell. Stirring, flow, mixes faster.)
    let Some(j) = w.nb(x, y, dx, dy) else { return };
    let same = ions_at(w, j).is_some_and(|(q, _)| q == p);
    if !(w.mat[j] == WATER || same) || !w.rng.chance((1.5 * dt).min(1.0)) {
        return;
    }
    let nj = if same { w.fuel[j] } else { 0.0 };
    let d = (n - nj) * 0.5;
    if d.abs() < LEAST {
        return;
    }
    // Strong sulfuric acid diluted gets hot (~800 MJ a m³ of it
    // concentrated, the stronger it is the more), shared by the two.
    if m == SULFURIC {
        let (hi, lo) = (n.max(nj) / 36.8, n.min(nj) / 36.8);
        let dd = d.abs() / 36.8;
        let q = 800e6 * mat::VOL * ((hi * hi - (hi - dd).powi(2)) - ((lo + dd).powi(2) - lo * lo)).max(0.0);
        let c = w.cap(i) + w.cap(j);
        w.t[i] += q / c;
        w.t[j] += q / c;
    }
    write(w, i, p, n - d);
    write(w, j, p, nj + d);
}

/// Sugar and sugar water: as solutions, amounts in cells of sugar.
fn sugar_step(w: &mut World, i: usize, dt: f32) {
    let m = w.mat[i];
    let (x, y) = (i % w.w, i / w.w);
    let (dx, dy) = N4[w.rng.below(4)];
    let Some(j) = w.nb(x, y, dx, dy) else { return };
    let sat = |w: &World, c: usize| saturated_aux(SUGAR_WATER, 0, w.t[c]);
    if m == SUGAR {
        if !(w.mat[j] == WATER || w.mat[j] == SUGAR_WATER) || !w.rng.chance((2.0 * dt).min(1.0)) {
            return;
        }
        let have = if w.mat[j] == SUGAR_WATER { w.fuel[j] } else { 0.0 };
        let take = (sat(w, j) - have).max(0.0).min(0.05).min(w.fuel[i]);
        if take <= 1e-3 {
            return;
        }
        w.mat[j] = SUGAR_WATER;
        w.aux[j] = 0;
        w.fuel[j] = have + take;
        w.mark(j);
        w.fuel[i] -= take;
        w.mark(i);
        if w.fuel[i] <= 1e-3 {
            w.clear_cell(i);
        }
        return;
    }
    let n = w.fuel[i];
    let s = sat(w, i);
    if n > s * 1.02 {
        w.mark(i);
        if w.rng.chance((0.5 * dt).min(1.0)) {
            let t = w.t[i];
            if w.rng.chance(((n - s) / (1.0 - s).max(0.05)).min(1.0)) {
                w.set(i, SUGAR, t);
            } else {
                w.fuel[i] = s;
            }
        }
        return;
    }
    if !(w.mat[j] == WATER || w.mat[j] == SUGAR_WATER) || !w.rng.chance((1.5 * dt).min(1.0)) {
        return;
    }
    let nj = if w.mat[j] == SUGAR_WATER { w.fuel[j] } else { 0.0 };
    let d = (n - nj) * 0.5;
    if d.abs() < 0.002 {
        return;
    }
    for (c, a) in [(i, n - d), (j, nj + d)] {
        if a < 0.001 {
            w.mat[c] = WATER;
            w.fuel[c] = 1.0;
        } else {
            w.mat[c] = SUGAR_WATER;
            w.fuel[c] = a;
        }
        w.aux[c] = 0;
        w.mark(c);
    }
}

/// Moves all that's dissolved in solution cell i into the water or the
/// same solution beside it (up to a third over saturated), if it all fits:
/// true if it did (cell i is left water).
pub fn spill(w: &mut World, i: usize) -> bool {
    let Some((p, n)) = ions_at(w, i) else { return w.mat[i] == WATER };
    let (x, y) = (i % w.w, i / w.w);
    let mut plan: Vec<(usize, f32, f32)> = Vec::new();
    let mut left = n;
    for (dx, dy) in N4 {
        if left <= 0.0 {
            break;
        }
        let Some(j) = w.nb(x, y, dx, dy) else { continue };
        let have = match ions_at(w, j) {
            Some((q, hn)) if q == p => hn,
            None if w.mat[j] == WATER => 0.0,
            _ => continue,
        };
        let give = left.min((salts::saturated(p, w.t[j]) * 1.3 - have).max(0.0));
        if give > 0.0 {
            plan.push((j, have, give));
            left -= give;
        }
    }
    if left > LEAST {
        return false;
    }
    for (j, have, give) in plan {
        write(w, j, p, have + give);
    }
    write(w, i, p, 0.0);
    true
}

/// Solution cell i has just boiled or frozen off (it was `from`, with its
/// extra and amount still in `aux` and `fuel`): what was dissolved in it
/// goes into the solution (or water) beside it as far as there is room,
/// and what's left (on average) stays as crystals in its place (acids, and
/// ammonia, go off with the steam).
pub fn dried(w: &mut World, i: usize, from: Mat) {
    let aux = w.aux[i];
    let mut left = w.fuel[i].max(0.0);
    let pair = pair_of(from, aux);
    let (x, y) = (i % w.w, i / w.w);
    let start = w.rng.below(4);
    for k in 0..4 {
        if left <= 0.0 {
            break;
        }
        let (dx, dy) = N4[(start + k) % 4];
        let Some(j) = w.nb(x, y, dx, dy) else { continue };
        let same = match pair {
            Some(p) => ions_at(w, j).is_some_and(|(q, _)| q == p),
            None => w.mat[j] == SUGAR_WATER,
        };
        if !(w.mat[j] == WATER || same) {
            continue;
        }
        let have = if same { w.fuel[j] } else { 0.0 };
        let sat = match pair {
            Some(p) => salts::saturated(p, w.t[j]),
            None => saturated_aux(SUGAR_WATER, 0, w.t[j]),
        };
        // (Up to a third over saturated: it drops the excess itself.)
        let give = left.min((sat * 1.3 - have).max(0.0));
        if give <= 0.0 {
            continue;
        }
        match pair {
            Some(p) => write(w, j, p, have + give),
            None => {
                w.mat[j] = SUGAR_WATER;
                w.aux[j] = 0;
                w.fuel[j] = have + give;
                w.mark(j);
            }
        }
        left -= give;
    }
    let crystal = match pair {
        Some(p) => matches!(salts::kind(p), Some(Kind::Salt(_))).then(|| (salts::crystal_mat(p), left / salts::crystal_eq(p))),
        None => Some(((SUGAR, 0), left)),
    };
    w.aux[i] = 0;
    w.fuel[i] = 1.0;
    if let Some(((cm, ca), cells)) = crystal
        && cells > 0.0
        && w.rng.chance(cells.min(1.0))
    {
        w.mat[i] = cm;
        w.aux[i] = ca;
    }
}

/// A cell from an older save (`version` 1-3, when amounts were in the
/// extra's low bits): its extra and amount today (None: unchanged; amount
/// None: kept).
pub fn upgrade(m: Mat, aux: u16, version: u32) -> Option<(u16, Option<f32>)> {
    // Old anions: sulfate, chloride, nitrate, or "ate" (from lye).
    let old_pair = |code: u16| -> Pair {
        let k = metal_of(code);
        match (code >> 8) & 3 {
            1 => Pair::metal(k, CHLORIDE),
            2 => Pair::metal(k, NITRATE),
            3 => Pair::metal(na(), if salts::metal_index("Zn") == k { ZINCATE } else { ALUMINATE }),
            _ => Pair::metal(k, SULFATE),
        }
    };
    let frac = |a: u16| (a & 0x3ff).min(1000) as f32 / 1000.0;
    Some(match m {
        METAL_SALT_SOL => {
            // (Before version 3: no acid, amount in 1000ths.)
            let (code, cells) = if version < 3 { (aux & 0xfc00, frac(aux) * 0.9) } else { (aux & 0xff00, (aux & 0xff).min(250) as f32 / 250.0 * 0.9) };
            let p = old_pair(code);
            (salts::encode(p), Some(cells * salts::crystal_eq(p)))
        }
        mat::METAL_SALT => {
            let code = if version < 3 { aux & 0xfc00 } else { aux & 0xff00 };
            (salts::encode(old_pair(code)) | (aux & DRY), None)
        }
        HCL => (0, Some(frac(aux) * 12.0)),
        SULFURIC => (0, Some(frac(aux) * 36.8)),
        NITRIC => (aux & AQUA, Some(frac(aux) * if aux & AQUA != 0 { 13.0 } else { 15.0 })),
        LYE => (0, Some(frac(aux) * 19.0)),
        // (Crystal cells of salt: 37 eq/L of it.)
        SALT_WATER => (0, Some(frac(aux) * 0.19 * 37.0)),
        SUGAR_WATER => (0, Some(frac(aux))),
        _ => return None,
    })
}

/// Paints cell i as solution m (extra aux: which salt, for a metal salt
/// solution) at `strength` of saturated at room temperature (of
/// concentrated, for an acid), at temperature t.
pub fn paint(w: &mut World, i: usize, m: Mat, aux: u16, strength: f32, t: f32) {
    let (a, f) = painted(m, aux, strength);
    w.set_aux(i, m, t, a);
    w.fuel[i] = f;
}

/// What's dissolved in cell i (eq/L; sugar, cells), 0 if it's not a
/// solution.
pub fn amount(w: &World, i: usize) -> f32 {
    if is_solution(w.mat[i]) { w.fuel[i] } else { 0.0 }
}
