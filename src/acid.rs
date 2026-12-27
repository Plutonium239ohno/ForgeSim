//! Acids and bases (and lime): hydrochloric and sulfuric acid, lye.
//!
//! Amounts go by moles: a cell of concentrated acid holds IONS of H⁺ (or
//! OH⁻) per m³, and what it reacts with is used up by the mole (a cell of
//! iron takes some 23 cells of strong hydrochloric acid to dissolve).
//!
//! - Acid eats a metal above hydrogen in the reactivity series (not
//!   copper, silver, gold, platinum...), fizzing hydrogen, giving the
//!   metal's salt in solution and heat (magnesium a lot, iron a little).
//! - Lye eats aluminium and zinc the same way.
//! - Acid and lye neutralise into salt water, hot.
//! - Lye drops a metal's hydroxide out of its salt's solution (copper's
//!   blue, iron's rust brown, nickel's green); acid dissolves it back.
//! - Acid fizzes carbon dioxide off limestone, and dissolves rust, lime.
//! - Strong sulfuric acid chars sugar, wood and sawdust.
//! - A metal more reactive than the one in a salt's solution takes its
//!   place: the less reactive one comes out (an iron nail in copper
//!   sulfate comes out coppered).
//! - Limestone above ~830 °C gives off carbon dioxide, leaving quicklime;
//!   quicklime and water slake into slaked lime, hot enough to boil it.

use crate::mat::{self, *};
use crate::solution::{self, amount, anion_of, metal_code, metal_of, salt_code};
use crate::world::World;

/// H⁺ (or OH⁻) a m³ of the concentrated holds (mol).
pub(crate) fn ions(m: Mat) -> f32 {
    match m {
        HCL => 12_000.0,
        SULFURIC => 36_000.0,
        NITRIC => 15_000.0,
        _ => 19_000.0,
    }
}

/// Neutralisation: heat per mole of H⁺ (J).
const NEUTRAL_HEAT: f32 = 57e3;

/// A metal and acid: its place in the reactivity series (hydrogen 4),
/// how fast strong acid takes it (a contact a second), heat a mole (J),
/// ions a mole takes (its valence).
pub struct Reactivity {
    pub series: f32,
    pub rate: f32,
    pub heat: f32,
    pub valence: f32,
}

pub fn reactivity(k: usize) -> Reactivity {
    let (series, rate, heat, valence) = match METALS[k].symbol {
        "K" => (10.0, 20.0, 250e3, 1.0),
        "Na" => (9.0, 10.0, 240e3, 1.0),
        "Li" => (9.5, 6.0, 280e3, 1.0),
        "Ca" => (8.5, 4.0, 540e3, 2.0),
        "Mg" => (8.0, 3.0, 467e3, 2.0),
        "Be" => (7.5, 0.6, 380e3, 2.0),
        "Al" => (7.0, 0.5, 530e3, 3.0),
        "Mn" => (6.5, 1.5, 220e3, 2.0),
        "Zn" => (6.0, 1.0, 153e3, 2.0),
        "Cr" => (5.8, 0.2, 140e3, 3.0),
        "Ga" => (5.7, 0.2, 200e3, 3.0),
        "Fe" => (5.5, 0.3, 89e3, 2.0),
        "Cd" => (5.2, 0.2, 75e3, 2.0),
        "In" => (5.1, 0.1, 100e3, 3.0),
        "Co" => (5.0, 0.15, 60e3, 2.0),
        "Ni" => (4.8, 0.1, 64e3, 2.0),
        "Sn" => (4.5, 0.1, 10e3, 2.0),
        "Pb" => (4.4, 0.03, 2e3, 2.0),
        "Bi" => (3.5, 0.0, 0.0, 3.0),
        "Sb" => (3.6, 0.0, 0.0, 3.0),
        "Cu" => (3.0, 0.0, 0.0, 2.0),
        "Hg" => (2.2, 0.0, 0.0, 2.0),
        "Ag" => (2.0, 0.0, 0.0, 1.0),
        "Pd" => (1.5, 0.0, 0.0, 2.0),
        "Pt" => (1.2, 0.0, 0.0, 2.0),
        "Au" => (1.0, 0.0, 0.0, 3.0),
        // (Passivated, or barely: titanium, tungsten, tantalum...)
        _ => (3.8, 0.0, 0.0, 2.0),
    };
    Reactivity { series, rate, heat, valence }
}

/// The metal in cell j, if it's a metal (solid, powder or molten).
pub fn metal_in(w: &World, j: usize) -> Option<usize> {
    let x = mat::get(w.mat[j]);
    if x.kind == Kind::Gas { None } else { mat::metal_or_powder(w.mat[j]) }
}

/// Cells that react here (acids, lye, salts' solutions, lime).
pub fn reacts(m: Mat) -> bool {
    matches!(m, HCL | SULFURIC | NITRIC | LYE | METAL_SALT_SOL | QUICKLIME | LIMESTONE | COKE | CHARCOAL)
}

fn charrable(w: &World, j: usize) -> bool {
    let n = w.mat[j];
    n == SUGAR || n == WOOD || Some(n) == powdered(WOOD)
}

/// How deep acid soaks into sugar it's charring: char made by it holds
/// acid (its extra, this many cells' more), and chars on.
const SOAK: u16 = 16;

const N4: [(i32, i32); 4] = [(1, 0), (-1, 0), (0, 1), (0, -1)];

/// Cell i's reactions this step (with a neighbour picked at random).
/// False if nothing reacts (it gets on with dissolving and mixing).
pub fn react(w: &mut World, i: usize, dh: f32) -> bool {
    // (Reactions in real time, as dissolving; heating and cooling in
    // heat time.)
    let dt = dh / w.settings.heat_speed.max(1.0);
    let m = w.mat[i];
    let (x, y) = (i % w.w, i / w.w);
    // (Contacts a second, of the four sides: one picked a step.)
    let dt = dt * 4.0;
    if m == LIMESTONE {
        burn_lime(w, i, x, y, dh);
        return true;
    }
    if m == COKE || m == CHARCOAL {
        // Char wet with sulfuric acid chars the sugar beside it.
        if w.aux[i] == 0 {
            return true;
        }
        let (dx, dy) = N4[w.rng.below(4)];
        if let Some(j) = w.nb(x, y, dx, dy)
            && charrable(w, j)
        {
            w.mark(i);
            if w.rng.chance((5.0 * dt).min(1.0)) {
                let left = w.aux[i] - 1;
                char_cell(w, j, left);
                // (Keeping some: the front branches.)
                w.aux[i] = left / 2;
            }
        } else if !N4.iter().any(|&(dx, dy)| w.nb(x, y, dx, dy).is_some_and(|j| charrable(w, j))) {
            // Nothing left to char: dry.
            w.aux[i] = 0;
        } else {
            w.mark(i);
        }
        return true;
    }
    let (dx, dy) = N4[w.rng.below(4)];
    let Some(j) = w.nb(x, y, dx, dy) else { return false };
    let n = w.mat[j];
    let acid = matches!(m, HCL | SULFURIC | NITRIC);
    let s = if solution::is_solution(m) { amount(m, w.aux[i]) } else { 0.0 };
    match (m, n) {
        (QUICKLIME, WATER) => slake(w, i, j, dt),
        (HCL | SULFURIC | NITRIC, LYE) => neutralise(w, i, j, dt),
        (LYE, HCL | SULFURIC | NITRIC) => neutralise(w, j, i, dt),
        // Nitric and hydrochloric acid mix into aqua regia.
        (NITRIC, HCL) => aqua_regia(w, i, j, dt),
        (HCL, NITRIC) => aqua_regia(w, j, i, dt),
        // Nitric acid and glycerol: nitroglycerin, and heat: warm, it
        // goes off.
        (NITRIC, GLYCEROL) if s > 0.5 => nitrate(w, i, j, dt),
        (HCL | SULFURIC | NITRIC, LIMESTONE) => dissolve(w, i, j, s, 1.0 * s * dt, 2.0, 27_000.0, CALCIUM_K, 15e3, Some(CO2)),
        (HCL | SULFURIC | NITRIC, HEMATITE | MAGNETITE | WUSTITE) => dissolve(w, i, j, s, 0.3 * s * dt, 3.0, 33_000.0, 0, 30e3, None),
        // Malachite fizzes (Cu₂CO₃(OH)₂, two coppers a formula); copper
        // oxide goes quietly; calamine (ZnCO₃) fizzes.
        (HCL | SULFURIC | NITRIC, MALACHITE) => dissolve(w, i, j, s, 1.0 * s * dt, 2.0, 36_000.0, 1, 30e3, Some(CO2)),
        (HCL | SULFURIC | NITRIC, COPPER_OXIDE) => dissolve(w, i, j, s, 0.6 * s * dt, 2.0, 79_000.0, 1, 60e3, None),
        (HCL | SULFURIC | NITRIC, CALAMINE) => dissolve(w, i, j, s, 1.0 * s * dt, 2.0, 35_000.0, zinc(), 20e3, Some(CO2)),
        (HCL | SULFURIC | NITRIC, QUICKLIME) => dissolve(w, i, j, s, 3.0 * s * dt, 2.0, 59_600.0, CALCIUM_K, 190e3, None),
        (HCL | SULFURIC | NITRIC, HYDROXIDE) => {
            let k = metal_of(w.aux[j]);
            dissolve(w, i, j, s, 2.0 * s * dt, 2.0, 30_000.0, k, 60e3, None)
        }
        (SULFURIC, SUGAR | WOOD) if s > 0.7 => char(w, i, j, dt),
        (SULFURIC, _) if s > 0.7 && Some(n) == powdered(WOOD) => char(w, i, j, dt),
        (LYE, METAL_SALT_SOL) => precipitate(w, i, j, dt),
        (METAL_SALT_SOL, SALT_WATER | METAL_SALT_SOL | HCL | SULFURIC | NITRIC) if exchange(w, i, j, dt) => true,
        (METAL_SALT_SOL, _) if metal_in(w, j).is_some() => displace(w, i, j, dt),
        _ if (acid || m == LYE) && metal_in(w, j).is_some() => {
            let k = metal_in(w, j).unwrap_or(0);
            let r = reactivity(k);
            let by_lye = matches!(METALS[k].symbol, "Al" | "Zn");
            let sym = METALS[k].symbol;
            // Nitric acid oxidises: it takes copper, silver, mercury too
            // (giving off brown nitrogen dioxide, not hydrogen); strong,
            // it leaves iron, aluminium and chromium alone (a skin of
            // oxide); with hydrochloric acid beside it (aqua regia), gold
            // and the platinum metals.
            let aqua = m == NITRIC && matches!(sym, "Au" | "Pt" | "Pd" | "Ir") && w.aux[i] & solution::AQUA != 0;
            let passive = m == NITRIC && s > 0.6 && matches!(sym, "Fe" | "Al" | "Cr");
            let nitric_takes = m == NITRIC && !passive && (r.series > 1.9 || aqua);
            let rate = if m == NITRIC { r.rate.max(if aqua { 0.15 } else { 0.5 }) } else { r.rate };
            if nitric_takes || (acid && m != NITRIC && r.series > 4.0 && r.rate > 0.0) || (m == LYE && by_lye) {
                // (A powder, all surface, goes faster; a cell of metal,
                // 20-odd cells of acid's work, goes in some seconds.)
                let fine = if mat::get(n).kind == Kind::Powder { 4.0 } else { 1.0 } * 3.0;
                let molar = METAL_BOIL[k].2;
                let per_cell = METALS[k].rho / molar;
                // (Nitric acid's nitrate takes some of the acid as gas:
                // half again as much acid a mole of metal.)
                let (valence, gas) = if m == NITRIC { (r.valence * 2.0, NO2) } else { (r.valence, HYDROGEN) };
                let heat = if m == NITRIC { r.heat.max(60e3) } else { r.heat };
                dissolve(w, i, j, s, rate * fine * s * dt, valence, per_cell, k, heat, Some(gas))
            } else {
                false
            }
        }
        // Acid in other water (a metal's salt in it, or plain) mixes in,
        // by trading places now and then: so the salt solution an acid
        // makes doesn't wall it off from what it's eating.
        _ if solution::is_solution(m) && m != n && (n == WATER || solution::is_solution(n)) && w.body[j] == 0 => {
            w.mark(i);
            if w.rng.chance((3.0 * dt).min(1.0)) {
                w.swap_cells(i, j);
                w.mark(j);
            }
            true
        }
        _ => false,
    }
}

fn zinc() -> usize {
    METALS.iter().position(|m| m.symbol == "Zn").unwrap_or(0)
}

/// Nitric acid cell n and hydrochloric h, mixing: both aqua regia (nitric
/// acid with hydrochloric in it), their strength shared.
fn aqua_regia(w: &mut World, n: usize, h: usize, dt: f32) -> bool {
    w.mark(n);
    if !w.rng.chance((3.0 * dt).min(1.0)) {
        return true;
    }
    let a = (amount(NITRIC, w.aux[n]) + amount(HCL, w.aux[h])) * 0.5;
    let aux = solution::with_amount(NITRIC, solution::AQUA, a);
    w.aux[n] = aux;
    w.mat[h] = NITRIC;
    w.aux[h] = aux;
    w.mark(h);
    true
}

/// Nitric acid cell i and glycerol j: the glycerol nitrated, to
/// nitroglycerin, and heat (its own nitrating; kept cool it's safe, warm
/// past ~200 °C it goes off).
fn nitrate(w: &mut World, i: usize, j: usize, dt: f32) -> bool {
    w.mark(i);
    if !w.rng.chance((1.5 * dt).min(1.0)) {
        return true;
    }
    let t = w.t[j] + 30.0;
    w.set(j, NITRO, t);
    let s = amount(NITRIC, w.aux[i]);
    solution::set_amount(w, i, s - 0.3);
    w.t[i] += 30.0;
    true
}

/// Calcium's index in METALS.
const CALCIUM_K: usize = mat::OLD_METALS + 2;

/// Acid (or lye) cell i takes what's in cell j: `valence` ions a mole of
/// it, `per_cell` moles of it a m³ of the cell, giving metal k's salt in
/// solution, `heat` a mole of it, and gas (a bubble now and then, and when
/// j is used up). Happens at chance `p`; true if it could (kept awake).
#[allow(clippy::too_many_arguments)]
fn dissolve(w: &mut World, i: usize, j: usize, s: f32, p: f32, valence: f32, per_cell: f32, k: usize, heat: f32, gas: Option<Mat>) -> bool {
    w.mark(i);
    if s <= 0.0 || !w.rng.chance(p.min(1.0)) {
        return true;
    }
    let m = w.mat[i];
    // The moles of j this cell's acid takes (a m³).
    let took = ions(m) * s / valence;
    w.fuel[j] -= took / per_cell;
    let q = heat * took * VOL;
    let t = w.t[i] + q / w.cap(i).max(1e-9);
    // The acid becomes the salt's solution (too much for it to hold comes
    // out as crystals).
    // The salt of the acid that made it: hydrochloric acid's a chloride,
    // sulfuric's a sulfate, nitric's a nitrate (aqua regia's, a chloride);
    // lye's an aluminate or zincate. (A metal's oxide or hydroxide of a
    // higher valence than its ions here takes more acid a mole: the
    // metal's share of it is what's counted.)
    let anion = solution::anion_from(m, w.aux[i]);
    let mol = if valence > reactivity(k).valence && gas.is_none() { took * reactivity(k).valence / valence } else { took };
    let (sm, sa) = solution::salt_solution(k, anion, mol);
    w.mat[i] = sm;
    w.aux[i] = sa;
    w.t[i] = t;
    w.mark(j);
    let (tj, used_up) = (w.t[j], w.fuel[j] <= 1e-3);
    if let Some(g) = gas {
        if used_up {
            // Its room goes to the gas: a bubble.
            w.set(j, g, t.max(tj));
            return true;
        }
        if w.rng.chance(0.5) {
            // A bubble from the acid's cell: what it held goes to the
            // liquid beside it.
            let sm = w.mat[i];
            solution::dried(w, i, sm);
            w.set(i, g, t);
            return true;
        }
    } else if used_up {
        w.clear_cell(j);
    }
    true
}

/// Acid cell a and lye cell b neutralise as far as they can, into the
/// sodium salt of the acid (hydrochloric: common salt, salt water;
/// sulfuric: sodium sulfate; nitric: sodium nitrate) and heat.
fn neutralise(w: &mut World, a: usize, b: usize, dt: f32) -> bool {
    w.mark(a);
    if !w.rng.chance((8.0 * dt).min(1.0)) {
        return true;
    }
    let (ma, mb) = (w.mat[a], w.mat[b]);
    let (ha, hb) = (ions(ma) * amount(ma, w.aux[a]), ions(mb) * amount(mb, w.aux[b]));
    let n = ha.min(hb);
    let q = NEUTRAL_HEAT * n * VOL;
    let c = w.cap(a) + w.cap(b);
    let (ta, tb) = (w.t[a] + q / c, w.t[b] + q / c);
    let (used, left) = if ha <= hb { (a, b) } else { (b, a) };
    let lm = w.mat[left];
    let rest = (ha.max(hb) - n) / ions(lm);
    let acid = if ma == LYE { mb } else { ma };
    let acid_aux = if ma == LYE { w.aux[b] } else { w.aux[a] };
    let anion = solution::anion_from(acid, acid_aux);
    // (n moles of sodium: Na₂SO₄, NaNO₃, NaCl.)
    (w.mat[used], w.aux[used]) = solution::salt_solution(OLD_METALS, anion, n);
    solution::set_amount(w, left, rest);
    w.t[a] = ta;
    w.t[b] = tb;
    w.mark(b);
    true
}

/// Lye cell l and metal salt solution cell c: the metal's hydroxide comes
/// out (as far as the lye goes), leaving the sodium salt of its acid
/// (copper sulfate: sodium sulfate; copper chloride: salt water).
fn precipitate(w: &mut World, l: usize, c: usize, dt: f32) -> bool {
    let k = metal_of(w.aux[c]);
    let anion = anion_of(w.aux[c]);
    // Sodium, potassium and lithium hydroxides are lye themselves; an
    // aluminate or zincate is what lye makes, and stays in it.
    if matches!(METALS[k].symbol, "Na" | "K" | "Li") || anion == solution::ATE {
        return false;
    }
    w.mark(l);
    if !w.rng.chance((6.0 * dt).min(1.0)) {
        return true;
    }
    let have = solution::salt_mol(w.aux[c]);
    let v = reactivity(k).valence;
    let oh = ions(LYE) * amount(LYE, w.aux[l]);
    let n = have.min(oh / v);
    if n <= 0.0 {
        return true;
    }
    let t = w.t[c];
    if w.rng.chance(n / have) {
        w.set_aux(c, HYDROXIDE, t, metal_code(k));
    } else {
        let a = amount(METAL_SALT_SOL, w.aux[c]);
        solution::set_amount(w, c, a * (1.0 - n / have));
    }
    let rest = (oh - v * n) / ions(LYE);
    if rest < 0.01 {
        // v·n sodium ions, as the sodium salt of the same acid.
        (w.mat[l], w.aux[l]) = solution::salt_solution(OLD_METALS, anion, v * n);
    } else {
        solution::set_amount(w, l, rest);
    }
    w.mark(c);
    true
}

/// The acid part of solution cell j, what it's paired with (a metal, or
/// hydrogen: None), and its charge (equivalents, a m³).
fn anion_in(w: &World, j: usize) -> Option<(u16, Option<usize>, f32)> {
    let (m, aux) = (w.mat[j], w.aux[j]);
    Some(match m {
        SALT_WATER => (solution::CHLORIDE, Some(OLD_METALS), amount(m, aux) * 2160.0 / 0.0584),
        METAL_SALT_SOL => {
            let k = metal_of(aux);
            (anion_of(aux), Some(k), solution::salt_mol(aux) * reactivity(k).valence)
        }
        NITRIC if aux & solution::AQUA != 0 => return None,
        HCL | SULFURIC | NITRIC => (solution::anion_from(m, aux), None, ions(m) * amount(m, aux)),
        _ => return None,
    })
}

/// Metal salt solution c beside solution j with another acid part, whose
/// salt with c's metal won't stay dissolved (silver and chloride, lead and
/// sulfate, calcium and sulfate...): it comes out as crystals, and j is
/// left with c's acid part (salt water and silver nitrate: silver
/// chloride, and sodium nitrate). By chance, by the mole.
fn exchange(w: &mut World, c: usize, j: usize, dt: f32) -> bool {
    let (k, a) = (metal_of(w.aux[c]), anion_of(w.aux[c]));
    let Some((b, with, eq_b)) = anion_in(w, j) else { return false };
    if b == a || with == Some(k) {
        return false;
    }
    if crate::salts::info(k, b).is_none() {
        return false;
    }
    let v = reactivity(k).valence;
    let mol = solution::salt_mol(w.aux[c]);
    let eq_m = mol * v;
    // As cells of the new salt's crystals, and what water holds of them.
    let as_cells = mol / crate::salts::metal_mol_per_cell(k, b);
    let t = w.t[c];
    if crate::salts::saturated(k, b, t) > 0.5 * as_cells || eq_m <= 0.0 || eq_b <= 0.0 {
        return false;
    }
    w.mark(c);
    if !w.rng.chance((4.0 * dt).min(1.0)) {
        return true;
    }
    let n = eq_m.min(eq_b);
    let tj = w.t[j];
    // j's acid part swapped for c's (all of it, by chance).
    if w.rng.chance(n / eq_b) {
        match with {
            Some(kw) => {
                let (m2, a2) = solution::salt_solution(kw, a, eq_b / reactivity(kw).valence);
                w.set_aux(j, m2, tj, a2);
            }
            None => {
                let acid = solution::acid_of(a);
                w.set_aux(j, acid, tj, solution::with_amount(acid, 0, eq_b / ions(acid)));
            }
        }
    }
    // c's metal comes out with it (all of it, by chance).
    if w.rng.chance(n / eq_m) {
        w.set_aux(c, METAL_SALT, t, salt_code(k, b));
        w.fuel[c] = as_cells.min(1.0);
    }
    w.mark(j);
    true
}

/// A metal in cell j more reactive than the one in salt solution c takes
/// its place: j becomes the less reactive metal (come out of solution),
/// the solution now of j's.
fn displace(w: &mut World, c: usize, j: usize, dt: f32) -> bool {
    let (kc, kj) = (metal_of(w.aux[c]), metal_in(w, j).unwrap_or(0));
    if kc == kj || reactivity(kj).series < reactivity(kc).series + 0.3 {
        return false;
    }
    w.mark(c);
    let a = amount(METAL_SALT_SOL, w.aux[c]);
    if !w.rng.chance((0.5 * dt * (a / 0.1).min(1.0)).min(1.0)) {
        return true;
    }
    // The same charge of the new metal goes in as came out.
    let eq = solution::salt_mol(w.aux[c]) * reactivity(kc).valence;
    let anion = anion_of(w.aux[c]);
    if crate::salts::info(kj, anion).is_none() && !(METALS[kj].symbol == "Na" && anion == solution::CHLORIDE) {
        return true;
    }
    let molten = mat::get(w.mat[j]).kind == Kind::Liquid;
    let out = if molten { metal_molten(kc) } else { metal_solid(kc) };
    let t = w.t[j];
    w.set(j, out, t);
    (w.mat[c], w.aux[c]) = solution::salt_solution(kj, anion, eq / reactivity(kj).valence);
    true
}

/// Strong sulfuric acid takes the water out of sugar or wood: carbon is
/// left, steam comes off, and it gets hot.
fn char(w: &mut World, i: usize, j: usize, dt: f32) -> bool {
    w.mark(i);
    if !w.rng.chance((5.0 * dt).min(1.0)) {
        return true;
    }
    // (Hot: some 150 °C, enough that the sugar beside it chars by the
    // heat, and on: a black column comes up out of it.)
    let ti = w.t[i];
    char_cell(w, j, SOAK);
    w.t[j] = w.t[j].max(ti + 150.0);
    let s = amount(SULFURIC, w.aux[i]);
    solution::set_amount(w, i, s - 0.15);
    w.t[i] += 40.0;
    true
}

/// Cell j (sugar, wood) charred by acid: carbon, hot, wet with `soak`
/// more cells' acid, giving off steam.
fn char_cell(w: &mut World, j: usize, soak: u16) {
    let t = (w.t[j] + 150.0).max(450.0);
    let into = if w.mat[j] == SUGAR { COKE } else { CHARCOAL };
    w.set_aux(j, into, t, soak);
    w.mark(j);
    let (x, y) = (j % w.w, j / w.w);
    for (dx, dy) in N4 {
        if let Some(k) = w.nb(x, y, dx, dy)
            && w.mat[k] == EMPTY
        {
            w.set(k, STEAM, t.max(380.0));
            break;
        }
    }
}

/// Quicklime and water: slaked lime, and a great deal of heat (65 kJ a
/// mole: enough to boil the water).
fn slake(w: &mut World, i: usize, j: usize, dt: f32) -> bool {
    w.mark(i);
    if !w.rng.chance((2.0 * dt).min(1.0)) {
        return true;
    }
    let q = 65e3 * 59_600.0 * VOL;
    let (ci, cj) = (w.cap(i), w.cap(j));
    let t = w.t[i] + 0.4 * q / ci;
    w.set_aux(i, HYDROXIDE, t, metal_code(CALCIUM_K));
    // Some of the water goes into it.
    if w.rng.chance(0.3) {
        w.clear_cell(j);
    } else {
        w.t[j] += 0.6 * q / cj;
        w.mark(j);
    }
    true
}

/// Limestone hot enough (above ~830 °C) gives off carbon dioxide, leaving
/// quicklime (taking heat to).
fn burn_lime(w: &mut World, i: usize, x: usize, y: usize, dh: f32) {
    let t = w.t[i];
    if t < 1100.0 {
        return;
    }
    w.mark(i);
    let rate = 0.02 * ((t - 1100.0) / 100.0).min(4.0);
    if !w.rng.chance((rate * dh).min(1.0)) {
        return;
    }
    let q = 178e3 * 27_000.0 * VOL;
    let tn = t - (q / w.cap(i)).min(150.0);
    w.set(i, QUICKLIME, tn);
    for (dx, dy) in N4 {
        if let Some(k) = w.nb(x, y, dx, dy)
            && w.mat[k] == EMPTY
        {
            w.set(k, CO2, t);
            break;
        }
    }
}

/// A hydroxide's colour (copper's blue, iron's rust brown...).
pub fn hydroxide_color(aux: u16) -> [u8; 3] {
    match METALS[metal_of(aux)].symbol {
        "Cu" => [90, 150, 230],
        "Fe" => [165, 85, 40],
        "Ni" => [120, 200, 120],
        "Co" => [230, 140, 170],
        "Cr" => [110, 150, 110],
        "Mn" => [200, 170, 140],
        _ => [236, 236, 230],
    }
}

pub fn hydroxide_name(aux: u16) -> String {
    let k = metal_of(aux);
    if k == CALCIUM_K { "Slaked lime".into() } else { format!("{} hydroxide", METALS[k].name) }
}
