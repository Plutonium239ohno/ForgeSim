//! Solutions: salt, sugar or a metal's salt dissolved in water.
//!
//! A solution cell's extra (`aux`) holds how much is dissolved in it (the
//! low 10 bits: thousandths of the most it can hold, `most`) and, for a
//! metal's salt, which metal (the top 6 bits) and which acid it's the salt
//! of (the 2 below: sulfate, chloride, nitrate, or from lye an aluminate
//! or zincate), leaving the low 8 for the amount (in 250ths). Amounts are in crystal
//! cells: a liquid cell holding 0.17 has a sixth of a cell of salt in it
//! (saturated, about as much as water holds).
//!
//! - Crystals touching water (or a solution with room) dissolve into it,
//!   up to what it holds at its temperature (sugar and copper sulfate far
//!   more hot than cold).
//! - Solutions even out with the water and solution beside them.
//! - Too strong for its temperature (cooled), a solution drops crystals.
//! - Boiled or frozen off, the water leaves what was in it behind: in the
//!   solution beside it, or as crystals.
//! - Strong solutions are denser (brine sinks under fresh water), freeze
//!   colder and boil hotter; syrup is thick.

use crate::mat::{self, Mat, Transition, HCL, NITRIC, ICE, LYE, METAL_SALT, METAL_SALT_SOL, METALS, NACL, NMETALS, STEAM, SUGAR, SUGAR_WATER, SALT_WATER, SULFURIC, WATER};
use crate::world::World;

const AMOUNT: u16 = 0x3ff;
const SCALE: f32 = 1000.0;
/// A metal's salt: amount in the low 8 bits.
const SALT_AMOUNT: u16 = 0xff;
const SALT_SCALE: f32 = 250.0;
/// Which acid a metal's salt is of (bits 8-9).
pub const SULFATE: u16 = 0;
pub const CHLORIDE: u16 = 1;
pub const NITRATE: u16 = 2;
/// From lye: sodium aluminate, zincate.
pub const ATE: u16 = 3;

/// The bits of a solution's extra that hold its amount.
fn amask(m: Mat) -> u16 {
    if m == METAL_SALT_SOL { SALT_AMOUNT } else { AMOUNT }
}

fn scale(m: Mat) -> f32 {
    if m == METAL_SALT_SOL { SALT_SCALE } else { SCALE }
}

/// What a solution is, without how much: its extra less the amount.
pub fn code(m: Mat, aux: u16) -> u16 {
    aux & !amask(m)
}

/// A metal's salt of an acid (the extra, before the amount).
pub fn salt_code(k: usize, anion: u16) -> u16 {
    metal_code(k) | (anion & 3) << 8
}

pub fn anion_of(aux: u16) -> u16 {
    (aux >> 8) & 3
}

/// The salt an acid cell makes (its anion).
pub fn anion_from(m: Mat, aux: u16) -> u16 {
    match m {
        HCL => CHLORIDE,
        NITRIC if aux & AQUA != 0 => CHLORIDE,
        NITRIC => NITRATE,
        LYE => ATE,
        _ => SULFATE,
    }
}

/// The acid a metal's salt leaves when its metal is taken out of it (by
/// electrolysis): sulfate sulfuric acid, nitrate nitric...
pub fn acid_of(anion: u16) -> Mat {
    match anion {
        CHLORIDE => HCL,
        NITRATE => NITRIC,
        ATE => LYE,
        _ => SULFURIC,
    }
}

/// An old save's metal salt solution's extra (amount in 1000ths, no acid
/// bits) in today's layout (as a sulfate).
pub fn upgrade_salt_aux(aux: u16) -> u16 {
    let a = (aux & AMOUNT).min(SCALE as u16) as f32 / SCALE;
    (aux & 0xfc00) | (a * SALT_SCALE).round() as u16
}

pub fn is_solution(m: Mat) -> bool {
    matches!(m, SALT_WATER | SUGAR_WATER | METAL_SALT_SOL | HCL | SULFURIC | LYE | NITRIC)
}

/// Acids and lye: solutions that never crystallise here (their amount is
/// of the strongest, "concentrated").
/// In nitric acid's extra: mixed with hydrochloric (aqua regia).
pub const AQUA: u16 = 1 << 15;

pub fn is_acid_or_base(m: Mat) -> bool {
    matches!(m, HCL | SULFURIC | LYE | NITRIC)
}

/// Weight percent of the concentrated: 37 % hydrochloric, 98 % sulfuric,
/// 50 % lye.
fn concentrated(m: Mat) -> f32 {
    match m {
        HCL => 37.0,
        SULFURIC => 98.0,
        NITRIC => 68.0,
        _ => 50.0,
    }
}

pub fn is_crystal(m: Mat) -> bool {
    matches!(m, NACL | SUGAR | METAL_SALT)
}

/// The solution a crystal dissolves into, and back.
pub fn solution_of(crystal: Mat) -> Mat {
    match crystal {
        NACL => SALT_WATER,
        SUGAR => SUGAR_WATER,
        _ => METAL_SALT_SOL,
    }
}

pub fn crystal_of(solution: Mat) -> Mat {
    match solution {
        SALT_WATER => NACL,
        SUGAR_WATER => SUGAR,
        _ => METAL_SALT,
    }
}

/// The most a solution can ever hold (crystal cells a liquid cell: at
/// boiling).
fn most(m: Mat) -> f32 {
    match m {
        HCL | SULFURIC | LYE | NITRIC => 1.0,
        SALT_WATER => 0.19,
        SUGAR_WATER => 1.0,
        _ => 0.9,
    }
}

/// What it holds at temperature t (saturated): of copper sulfate, for a
/// metal's salt (see `saturated_aux`).
pub fn saturated(m: Mat, t: f32) -> f32 {
    saturated_aux(m, 0, t)
}

/// What solution m (with extra aux: which salt) holds at temperature t.
pub fn saturated_aux(m: Mat, aux: u16, t: f32) -> f32 {
    if m == METAL_SALT_SOL {
        // (Up to the most a cell is stored holding.)
        return crate::salts::saturated(metal_of(aux), anion_of(aux), t).min(most(m));
    }
    let hot = ((t - 293.0) / 80.0).clamp(0.0, 1.0);
    match m {
        HCL | SULFURIC | LYE | NITRIC => 1.0,
        // Salt: much the same hot or cold.
        SALT_WATER => 0.17 + 0.02 * hot,
        // Sugar: twice its weight cold, nearly five times hot.
        SUGAR_WATER => 0.65 + 0.35 * hot,
        // Copper sulfate: a seventh of a cell cold, most of one boiling.
        _ => 0.14 + 0.76 * hot * hot,
    }
}

/// Amount dissolved (crystal cells) in a cell of solution m.
pub fn amount(m: Mat, aux: u16) -> f32 {
    (aux & amask(m)).min(scale(m) as u16) as f32 / scale(m) * most(m)
}

pub fn with_amount(m: Mat, aux: u16, a: f32) -> u16 {
    (aux & !amask(m)) | ((a / most(m)).clamp(0.0, 1.0) * scale(m)).round() as u16
}

/// A metal's code (the bits above the amount): copper 0, as painted.
pub fn metal_code(k: usize) -> u16 {
    let c = match k {
        0 => 1,
        1 => 0,
        k => k,
    };
    (c as u16) << 10
}

pub fn metal_of(aux: u16) -> usize {
    (match (aux >> 10) as usize {
        0 => 1,
        1 => 0,
        c => c,
    })
    .min(NMETALS - 1)
}

/// The extra a solution is painted with: `strength` of saturated at room
/// temperature (copper's, for a metal's salt).
pub fn painted(m: Mat, strength: f32) -> u16 {
    painted_code(m, 0, strength)
}

/// The same for a particular metal's salt (`salt_code`).
pub fn painted_code(m: Mat, code: u16, strength: f32) -> u16 {
    with_amount(m, code, strength.clamp(0.0, 1.0) * saturated_aux(m, code, 293.0))
}

/// A cell of solution holding `mol` moles (a m³) of metal k as its salt
/// of an acid: sodium's chloride is salt water.
pub fn salt_solution(k: usize, anion: u16, mol: f32) -> (Mat, u16) {
    if METALS[k].symbol == "Na" && anion == CHLORIDE {
        // (Salt: 2160 kg/m³ of 58.4 g/mol.)
        return (SALT_WATER, with_amount(SALT_WATER, 0, mol * 0.0584 / 2160.0));
    }
    (METAL_SALT_SOL, with_amount(METAL_SALT_SOL, salt_code(k, anion), mol / crate::salts::metal_mol_per_cell(k, anion)))
}

/// Moles of metal in a cell of metal salt solution.
pub fn salt_mol(aux: u16) -> f32 {
    amount(METAL_SALT_SOL, aux) * crate::salts::metal_mol_per_cell(metal_of(aux), anion_of(aux))
}

/// In a metal salt crystal's extra: it has lost its water (copper sulfate
/// white, cobalt chloride blue).
pub const DRY: u16 = 1;

/// A metal's salt's colour, dissolved (crystals: a little paler).
fn salt_color(k: usize, anion: u16) -> [u8; 3] {
    match (METALS[k].symbol, anion) {
        // Copper chloride is green; iron(III) chloride yellow-brown.
        ("Cu", CHLORIDE) => return [40, 160, 140],
        ("Fe", CHLORIDE) => return [200, 150, 50],
        _ => {}
    }
    match METALS[k].symbol {
        "Cu" => [30, 105, 240],
        "Fe" => [150, 170, 80],
        "Ni" => [70, 180, 110],
        "Co" => [215, 90, 135],
        "Cr" => [70, 140, 90],
        "Mn" => [230, 170, 180],
        "V" => [60, 90, 200],
        "Au" => [230, 190, 60],
        "Pd" | "Pt" | "Ir" => [200, 150, 70],
        _ => [205, 210, 215],
    }
}

/// Colour of a solution cell: water tinted by what's in it.
pub fn color(m: Mat, aux: u16) -> [u8; 3] {
    let base = mat::get(WATER).color;
    let (tint, full) = match m {
        NITRIC if aux & AQUA != 0 => ([232, 150, 60], 1.0),
        HCL | SULFURIC | LYE | NITRIC => (mat::get(m).color, 1.0),
        SALT_WATER => ([95, 125, 190], 0.17),
        SUGAR_WATER => ([205, 165, 85], 0.9),
        _ => (crate::salts::info(metal_of(aux), anion_of(aux)).map_or_else(|| salt_color(metal_of(aux), anion_of(aux)), |x| x.sol), 0.12),
    };
    let f = (amount(m, aux) / full).clamp(0.0, 1.0).sqrt();
    std::array::from_fn(|c| (base[c] as f32 + (tint[c] as f32 - base[c] as f32) * f) as u8)
}

/// Colour of a metal's salt crystals.
pub fn crystal_color(aux: u16) -> [u8; 3] {
    if let Some(x) = crate::salts::info(metal_of(aux), anion_of(aux)) {
        return match x.dries {
            Some((_, c)) if aux & DRY != 0 => c,
            _ => x.crystal,
        };
    }
    salt_color(metal_of(aux), anion_of(aux)).map(|c| (c as f32 * 0.85 + 30.0).min(255.0) as u8)
}

/// Density (kg/m³) of a solution cell.
pub fn weight(m: Mat, aux: u16) -> f32 {
    let per = match m {
        HCL => 180.0,
        NITRIC => 410.0,
        SULFURIC => 840.0,
        LYE => 520.0,
        SALT_WATER => 1200.0,
        SUGAR_WATER => 450.0,
        _ => 1100.0,
    };
    1000.0 + per * amount(m, aux)
}

/// Viscosity multiplier (syrup: hundreds of times water's when strong).
pub fn thickness(m: Mat, aux: u16) -> f32 {
    let k = match m {
        SUGAR_WATER => 6.5,
        // Strong sulfuric acid is oily (~25 times water), strong lye
        // thicker still (~80).
        SULFURIC => 3.2,
        LYE => 4.4,
        _ => 0.0,
    };
    (k * amount(m, aux)).exp()
}

/// The Strength slider's reading: of saturated, or an acid's percent.
pub fn strength_label(m: Mat, v: f32) -> String {
    if is_acid_or_base(m) { format!("{:.0} %", v * concentrated(m)) } else { format!("{:.0} % saturated", v * 100.0) }
}

pub fn metal_salt_name(aux: u16) -> String {
    let k = metal_of(aux);
    let name = METALS[k].name;
    match anion_of(aux) {
        CHLORIDE => format!("{name} chloride"),
        NITRATE => format!("{name} nitrate"),
        ATE => format!("Sodium {}ate", name.to_lowercase().trim_end_matches("ium")),
        _ => format!("{name} sulfate"),
    }
}

/// Name of a solution cell ("Salt water, 40 % saturated").
pub fn name(m: Mat, aux: u16, t: f32) -> String {
    if m == NITRIC && aux & AQUA != 0 {
        return format!("Aqua regia, {:.0} %", amount(m, aux) * concentrated(m));
    }
    if is_acid_or_base(m) {
        return format!("{}, {:.0} %", mat::get(m).name, amount(m, aux) * concentrated(m));
    }
    let what = match m {
        SALT_WATER => "Salt water".to_string(),
        SUGAR_WATER if amount(m, aux) > 0.4 => "Syrup".to_string(),
        SUGAR_WATER => "Sugar water".to_string(),
        _ => format!("{} solution", metal_salt_name(aux)),
    };
    let s = amount(m, aux) / saturated_aux(m, aux, t);
    format!("{what}, {:.0} % saturated", (s * 100.0).min(999.0))
}

/// Boiling (with the pressure, as water, a little hotter) and freezing
/// (colder) for a solution cell.
pub fn transitions(m: Mat, aux: u16, p: f32) -> (Option<Transition>, Option<Transition>) {
    let a = amount(m, aux);
    let (up_k, down_k) = match m {
        HCL => (10.0, 30.0),
        // (68 % nitric acid boils at 121 °C.)
        NITRIC => (48.0, 40.0),
        // (98 % sulfuric acid boils at 337 °C.)
        SULFURIC => (240.0, 20.0),
        LYE => (45.0, 15.0),
        SALT_WATER => (50.0, 125.0),
        SUGAR_WATER => (10.0, 15.0),
        _ => (12.0, 20.0),
    };
    let boil = mat::boils_at(373.15, 2257e3, 0.018, p) + up_k * a;
    (Some(Transition { t: boil, to: STEAM, latent: 2257e3 }), Some(Transition { t: 273.15 - down_k * a, to: ICE, latent: 334e3 }))
}

const N4: [(i32, i32); 4] = [(1, 0), (-1, 0), (0, 1), (0, -1)];

/// Room for more in solution cell j at its temperature (crystal cells).
fn room(w: &World, j: usize) -> f32 {
    (saturated_aux(w.mat[j], w.aux[j], w.t[j]) - amount(w.mat[j], w.aux[j])).max(0.0)
}

pub fn set_amount(w: &mut World, j: usize, a: f32) {
    let m = w.mat[j];
    if a < 0.5 / SCALE * most(m) {
        w.mat[j] = WATER;
        w.aux[j] = 0;
    } else {
        w.aux[j] = with_amount(m, w.aux[j], a);
    }
    w.mark(j);
}

/// Water or a solution of the same thing (the same metal's) at j, as a
/// solution of m: water is turned into one, holding nothing yet.
pub fn same_or_water(w: &mut World, j: usize, m: Mat, aux: u16) -> bool {
    if w.mat[j] == WATER {
        w.mat[j] = m;
        w.aux[j] = code(m, aux);
        return true;
    }
    w.mat[j] == m && (m != METAL_SALT_SOL || code(m, w.aux[j]) == code(m, aux))
}

/// A solution or crystal cell's step: dissolving, evening out, dropping
/// crystals.
pub fn step(w: &mut World, i: usize, dh: f32) {
    // (Dissolving and mixing in real time: `dh` runs heat_speed times
    // faster, for heating and cooling.)
    let dt = dh / w.settings.heat_speed.max(1.0);
    let m = w.mat[i];
    if m == METAL_SALT && crate::salts::heat(w, i, dh) {
        return;
    }
    let (x, y) = (i % w.w, i / w.w);
    let (dx, dy) = N4[w.rng.below(4)];
    let Some(j) = w.nb(x, y, dx, dy) else { return };
    if is_crystal(m) {
        // ---- Dissolving into water beside it ----
        let sol = solution_of(m);
        let code = if m == METAL_SALT { w.aux[i] & 0xff00 } else { 0 };
        if !(w.mat[j] == WATER || w.mat[j] == sol) || !w.rng.chance((2.0 * dt).min(1.0)) {
            return;
        }
        let was = (w.mat[j], w.aux[j]);
        if !same_or_water(w, j, sol, code) {
            return;
        }
        let take = room(w, j).min(0.05).min(w.fuel[i]);
        let before = amount(sol, w.aux[j]);
        set_amount(w, j, before + take);
        // (What it holds is stored in steps: the crystal gives exactly
        // what went in.)
        let took = if w.mat[j] == sol { amount(sol, w.aux[j]) - before } else { 0.0 };
        if took <= 0.0 {
            (w.mat[j], w.aux[j]) = was;
            return;
        }
        w.fuel[i] -= took;
        w.mark(i);
        if w.fuel[i] <= 1e-3 {
            w.clear_cell(i);
        }
        return;
    }
    let a = amount(m, w.aux[i]);
    // ---- Too strong for its temperature: crystals come out ----
    let sat = saturated_aux(m, w.aux[i], w.t[i]);
    if a > sat * 1.02 && !is_acid_or_base(m) {
        w.mark(i);
        if w.rng.chance((0.5 * dh).min(1.0)) {
            // (As many cells as the excess, on average, become crystals;
            // the rest give theirs up to them.)
            let t = w.t[i];
            let code = code(m, w.aux[i]);
            if w.rng.chance(a - sat) {
                w.set_aux(i, crystal_of(m), t, if m == METAL_SALT_SOL { code } else { 0 });
            } else {
                set_amount(w, i, sat);
            }
        }
        return;
    }
    // ---- Evening out with the water or solution beside it ----
    // (Slowly: diffusion is, over a cell. Stirring, flow, mixes faster.)
    if !(w.mat[j] == WATER || w.mat[j] == m) || !w.rng.chance((1.5 * dt).min(1.0)) {
        return;
    }
    let was = (w.mat[j], w.aux[j]);
    if !same_or_water(w, j, m, w.aux[i]) {
        return;
    }
    // In whole steps of what's stored (halves rounded both up made salt).
    let am = amask(m);
    let (ui, uj) = ((w.aux[i] & am) as i32, (w.aux[j] & am) as i32);
    let d = (ui - uj) / 2;
    if d.abs() < 2 {
        (w.mat[j], w.aux[j]) = was;
        return;
    }
    w.aux[i] = (w.aux[i] & !am) | (ui - d) as u16;
    w.aux[j] = (w.aux[j] & !am) | (uj + d) as u16;
    // Strong sulfuric acid diluted gets hot (~800 MJ a m³ of it, the
    // stronger it is the more), shared by the two.
    if m == SULFURIC {
        let (hi, lo) = (ui.max(uj) as f32 / SCALE, ui.min(uj) as f32 / SCALE);
        let q = 800e6 * mat::VOL * ((hi * hi - (hi - d.abs() as f32 / SCALE).powi(2)) - ((lo + d.abs() as f32 / SCALE).powi(2) - lo * lo)).max(0.0);
        let c = w.cap(i) + w.cap(j);
        w.t[i] += q / c;
        w.t[j] += q / c;
    }
    for c in [i, j] {
        if w.aux[c] & am == 0 {
            w.mat[c] = WATER;
            w.aux[c] = 0;
        }
        w.mark(c);
    }
}

/// Solution cell i has just boiled or frozen off (it was `from`, with its
/// extra still in `aux`): what was dissolved in it goes into the solution
/// (or water) beside it as far as there is room, and what's left (on
/// average) stays as crystals in its place.
pub fn dried(w: &mut World, i: usize, from: Mat) {
    let aux = w.aux[i];
    let mut left = amount(from, aux);
    let (x, y) = (i % w.w, i / w.w);
    let start = w.rng.below(4);
    for k in 0..4 {
        if left <= 0.0 {
            break;
        }
        let (dx, dy) = N4[(start + k) % 4];
        let Some(j) = w.nb(x, y, dx, dy) else { continue };
        if !(w.mat[j] == WATER || w.mat[j] == from) {
            continue;
        }
        let was = (w.mat[j], w.aux[j]);
        if !same_or_water(w, j, from, aux) {
            continue;
        }
        let give = left.min(room(w, j).max(0.0) + 0.3 * saturated_aux(from, aux, w.t[j]));
        let give = give.min(most(from) - amount(from, w.aux[j]));
        if give <= 0.0 {
            (w.mat[j], w.aux[j]) = was;
            continue;
        }
        let b = amount(from, w.aux[j]);
        set_amount(w, j, b + give);
        left -= give;
    }
    if left > 0.0 && !is_acid_or_base(from) && w.rng.chance(left.min(1.0)) {
        w.mat[i] = crystal_of(from);
        w.aux[i] = if from == METAL_SALT_SOL { code(from, aux) } else { 0 };
        w.fuel[i] = 1.0;
    } else {
        w.aux[i] = 0;
    }
}
