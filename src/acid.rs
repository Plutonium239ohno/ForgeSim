//! Acids, bases and salts reacting (and lime), by their ions.
//!
//! Every solution is a pair of ions (see `salts`) and an amount in
//! equivalents a litre, so reactions go by the mole: a cell of iron takes
//! some 23 cells of strong hydrochloric acid to dissolve, a cell of acid
//! neutralises as much lye as holds the same charge.
//!
//! - Two solutions meeting swap partners where one of the new pairs can't
//!   stay as it is in water: H⁺ and OH⁻ make water (neutralising, hot); an
//!   insoluble pair comes out as crystals (silver chloride from silver
//!   nitrate and salt water, blue copper hydroxide from copper sulfate and
//!   lye, chalk from lime water and soda); a weak, volatile one gives off
//!   its gas (carbon dioxide from acid on soda, ammonia from lye on
//!   ammonium salts). What's left over (the spectator ions, as their own
//!   salt; the reactant there was more of) stays in solution.
//! - Acid eats a metal above hydrogen in the reactivity series, fizzing
//!   hydrogen, giving its salt (iron(II), from iron); nitric acid takes
//!   copper and silver too, giving off nitrogen dioxide (and iron(III));
//!   aqua regia gold and platinum. Lye eats aluminium and zinc the same
//!   way, to aluminate and zincate.
//! - A metal more reactive than the one in a salt's solution takes its
//!   place: the less reactive one comes out (an iron nail in copper
//!   sulfate comes out coppered). Iron(III) eats copper (etching).
//! - Acid dissolves oxides, hydroxides and carbonates (fizzing), lye
//!   aluminium and zinc hydroxide (to aluminate, zincate).
//! - Iron(II) and chromium(II) solutions (and sulfites) take oxygen from
//!   the air at their surface, going to iron(III) (yellow-brown, some rust
//!   coming out), chromium(III), sulfate: as fast as the air brings it.
//! - Strong sulfuric acid chars sugar, wood and sawdust.
//! - Limestone above ~830 °C gives off carbon dioxide, leaving quicklime;
//!   quicklime and water slake into slaked lime, hot enough to boil it.

use crate::mat::{self, *};
use crate::salts::{self, an, Cat, Kind, Pair, MOL_PER_GD};
use crate::solution::{self, ions_at, write, LEAST};
use crate::world::World;

/// Neutralisation: heat per mole of H⁺ (J).
const NEUTRAL_HEAT: f32 = 57e3;

/// A metal and acid: its place in the reactivity series (hydrogen 4),
/// how fast strong acid takes it (a contact a second), heat a mole (J),
/// ions a mole takes (its usual valence).
#[derive(Clone, Copy, Debug)]
pub struct Reactivity {
    pub series: f32,
    pub rate: f32,
    pub heat: f32,
    pub valence: f32,
}

pub fn reactivity(k: usize) -> Reactivity {
    static T: std::sync::LazyLock<[Reactivity; NMETALS]> = std::sync::LazyLock::new(|| std::array::from_fn(reactivity_of));
    T[k]
}

fn reactivity_of(k: usize) -> Reactivity {
    let (series, rate, heat, valence) = match METALS[k].symbol {
        "Cs" => (10.5, 30.0, 260e3, 1.0),
        "K" => (10.0, 20.0, 250e3, 1.0),
        "Na" => (9.0, 10.0, 240e3, 1.0),
        "Li" => (9.5, 6.0, 280e3, 1.0),
        "Ba" => (8.8, 5.0, 537e3, 2.0),
        "Sr" => (8.7, 4.5, 546e3, 2.0),
        "Ca" => (8.5, 4.0, 540e3, 2.0),
        // The rare earths: as reactive as magnesium, nearly.
        "La" => (7.8, 1.0, 707e3, 3.0),
        "Ce" => (7.7, 1.0, 696e3, 3.0),
        "Nd" => (7.6, 1.0, 696e3, 3.0),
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
        "Ge" => (3.7, 0.0, 0.0, 4.0),
        "Bi" => (3.5, 0.0, 0.0, 3.0),
        "As" => (3.3, 0.0, 0.0, 3.0),
        "Se" => (2.6, 0.0, 0.0, 4.0),
        "Te" => (2.5, 0.0, 0.0, 4.0),
        "Sb" => (3.6, 0.0, 0.0, 3.0),
        "Cu" => (3.0, 0.0, 0.0, 2.0),
        "Hg" => (2.2, 0.0, 0.0, 2.0),
        "Ag" => (2.0, 0.0, 0.0, 1.0),
        "Pd" => (1.5, 0.0, 0.0, 2.0),
        "Pt" => (1.2, 0.0, 0.0, 4.0),
        "Ru" => (1.35, 0.0, 0.0, 3.0),
        "Rh" => (1.3, 0.0, 0.0, 3.0),
        "Os" => (1.25, 0.0, 0.0, 4.0),
        "Ir" => (1.1, 0.0, 0.0, 4.0),
        "Au" => (1.0, 0.0, 0.0, 3.0),
        // (Passivated, or barely: titanium, tungsten, tantalum... at the
        // state of their oxides: TiO₂, V₂O₅, WO₃.)
        "Ti" | "Zr" | "Hf" | "Si" => (3.8, 0.0, 0.0, 4.0),
        "V" | "Nb" | "Ta" => (3.8, 0.0, 0.0, 5.0),
        "Mo" | "W" => (3.8, 0.0, 0.0, 6.0),
        _ => (3.8, 0.0, 0.0, 2.0),
    };
    Reactivity { series, rate, heat, valence }
}

/// The metal in cell j, if it's a metal (solid, powder or molten).
pub fn metal_in(w: &World, j: usize) -> Option<usize> {
    let x = mat::get(w.mat[j]);
    if x.kind == Kind_::Gas { None } else { mat::metal_or_powder(w.mat[j]) }
}

use crate::mat::Kind as Kind_;

/// Cells that react here (solutions, lime, hydroxides in air).
pub fn reacts(m: Mat) -> bool {
    matches!(m, HCL | SULFURIC | NITRIC | LYE | METAL_SALT_SOL | SALT_WATER | QUICKLIME | LIMESTONE | COKE | CHARCOAL | HYDROXIDE | OXIDE)
}

/// Metal k's oxide dissolves in water to its hydroxide (the alkali
/// metals', barium's, strontium's: Na₂O + H₂O → 2 NaOH).
fn dissolves_in_water(k: usize) -> bool {
    matches!(sym(k), "Li" | "Na" | "K" | "Cs" | "Ba" | "Sr")
}

/// Oxide i (of such a metal) in water j: its hydroxide in the water, hot.
/// By the mole: a cell of the oxide holds ~80 000 moles of oxygen, two
/// equivalents each; the water takes 20 eq/L of it at a time.
fn oxide_slakes(w: &mut World, i: usize, j: usize, k: usize, dt: f32) -> bool {
    let p = Pair::metal(k, an::HYDROXIDE);
    let had = match ions_at(w, j) {
        Some((q, n)) if q == p => n,
        _ if w.mat[j] == WATER => 0.0,
        _ => return false,
    };
    let room = (salts::saturated(p, w.t[j].max(293.0)) - had).min(20.0);
    if room < 0.5 {
        return false;
    }
    w.mark(i);
    if !w.rng.chance((2.0 * dt).min(1.0)) {
        return true;
    }
    let eq = room;
    // (~150 kJ a mole of the oxide, into the water.)
    w.t[j] += 150e3 * eq * 500.0 * VOL / w.cap(j).max(1e-9);
    write(w, j, p, had + eq);
    if w.rng.chance(eq / 160.0) {
        w.clear_cell(i);
    }
    w.mark(j);
    true
}

fn charrable(w: &World, j: usize) -> bool {
    let n = w.mat[j];
    n == SUGAR || n == WOOD || Some(n) == powdered(WOOD)
}

/// How deep acid soaks into sugar it's charring: char made by it holds
/// acid (its extra, this many cells' more), and chars on.
const SOAK: u16 = 16;

const N4: [(i32, i32); 4] = [(1, 0), (-1, 0), (0, 1), (0, -1)];

fn sym(k: usize) -> &'static str {
    METALS[k].symbol
}

/// Cell i's reactions this step (with a neighbour picked at random).
/// False if nothing reacts (it gets on with dissolving and mixing).
pub fn react(w: &mut World, i: usize, dh: f32) -> bool {
    // (Reactions in real time, as dissolving; heating and cooling in
    // heat time. Contacts a second, of the four sides: one picked a step.)
    let dt = dh / w.settings.heat_speed.max(1.0) * 4.0;
    let m = w.mat[i];
    let (x, y) = (i % w.w, i / w.w);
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
    let n_m = w.mat[j];
    if m == HYDROXIDE {
        return rust_hydroxide(w, i, j, dt);
    }
    if m == QUICKLIME {
        return n_m == WATER && slake(w, i, j, dt);
    }
    if m == OXIDE {
        let k = solution::metal_of(w.aux[i]);
        return dissolves_in_water(k) && oxide_slakes(w, i, j, k, dt);
    }
    let Some((p, n)) = ions_at(w, i) else { return false };
    if let Some((q, nq)) = ions_at(w, j)
        && q != p
        && meet(w, i, j, (p, n), (q, nq), dt)
    {
        return true;
    }
    // Nitric acid and glycerol: nitroglycerin, and heat: warm, it goes
    // off.
    if p == Pair::new(Cat::H, an::NITRATE) && n_m == GLYCEROL && n > 7.5 {
        return nitrate(w, i, j, dt);
    }
    // Strong sulfuric acid chars sugar and wood.
    if p == Pair::new(Cat::H, an::SULFATE) && n > 0.7 * 36.8 && charrable(w, j) {
        return char(w, i, j, dt);
    }
    if let Some((sp, e, rate)) = solid_pair(w, j)
        && eat(w, i, j, (p, n), (sp, e, rate), dt)
    {
        return true;
    }
    if let Some(k) = metal_in(w, j).or_else(|| alloy_pick(w, j))
        && on_metal(w, i, j, k, (p, n), dt)
    {
        return true;
    }
    if oxidise(w, i, j, (p, n), dt) {
        return true;
    }
    // A solution beside water or another solution mixes in, by trading
    // places now and then: so the salt solution an acid makes doesn't
    // wall it off from what it's eating.
    if (n_m == WATER || ions_at(w, j).is_some_and(|(q, _)| q != p)) && w.body[j] == 0 {
        w.mark(i);
        if w.rng.chance((3.0 * dt).min(1.0)) {
            w.swap_cells(i, j);
            w.mark(j);
        }
        return true;
    }
    false
}

/// Can't stay as it is: water, a weak (volatile) acid or base, an
/// insoluble salt at these amounts, or a pair that falls apart.
fn sink(k: Kind, p: Pair, n: f32, t: f32) -> bool {
    match k {
        Kind::Water | Kind::Hydrolyses { .. } | Kind::Volatile { .. } => true,
        Kind::Salt(_) => salts::saturated(p, t) < 0.25 * n,
        Kind::Acid { .. } => false,
    }
}

/// Solutions i (ions p, n eq/L) and j (q, nq) meeting: their ions swap
/// partners if one of the new pairs is a sink. True if they do (or will).
fn meet(w: &mut World, i: usize, j: usize, (p, n1): (Pair, f32), (q, n2): (Pair, f32), dt: f32) -> bool {
    if p.c == Cat::H && q.c == Cat::H {
        // Nitric and hydrochloric acid mix into aqua regia.
        let pair = [p.a, q.a];
        if pair.contains(&an::NITRATE) && pair.contains(&an::CHLORIDE) {
            return aqua_regia(w, i, j, n1, n2, dt);
        }
        return false;
    }
    if let Some(done) = special_meet(w, i, j, (p, n1), (q, n2), dt) {
        return done;
    }
    if p.c == q.c || p.a == q.a {
        return false;
    }
    let pa = salts::with_metal(Pair::new(p.c, q.a));
    let pb = salts::with_metal(Pair::new(q.c, p.a));
    let (Some(ka), Some(kb)) = (salts::kind(pa), salts::kind(pb)) else { return false };
    let n = n1.min(n2);
    let t = 0.5 * (w.t[i] + w.t[j]);
    if !(sink(ka, pa, n, t) || sink(kb, pb, n, t)) {
        return false;
    }
    w.mark(i);
    let water = matches!(ka, Kind::Water) || matches!(kb, Kind::Water);
    if !w.rng.chance(((if water { 8.0 } else { 4.0 }) * dt).min(1.0)) {
        return true;
    }
    let mut sols: Vec<(Pair, f32)> = Vec::new();
    let mut crystals: Vec<(Mat, u16, f32)> = Vec::new();
    let mut gases: Vec<(Mat, f32)> = Vec::new();
    let mut heat = 0.0;
    // What's left of the one there was more of stays where it was.
    let left = if n1 > n2 + LEAST {
        Some((p, n1 - n))
    } else if n2 > n1 + LEAST {
        Some((q, n2 - n))
    } else {
        None
    };
    for (pp, kk) in [(pa, ka), (pb, kb)] {
        match kk {
            Kind::Water => heat += NEUTRAL_HEAT * n * 1000.0 * VOL,
            Kind::Hydrolyses { c, per_eq, gas } => {
                let hp = Pair::new(c, an::HYDROXIDE);
                let (hm, ha) = salts::crystal_mat(hp);
                crystals.push((hm, ha, n * per_eq * 1000.0 / salts::cat_mol_per_cell(hp)));
                if let Some((g, pe)) = gas {
                    gases.push((g, n * pe * 1000.0));
                }
            }
            _ => sols.push((pp, n)),
        }
    }
    if let Some(l) = left {
        // (First: it keeps its own cell if it can.)
        sols.insert(0, l);
    }
    let first = if left.is_some_and(|(lp, _)| lp == q) { j } else { i };
    let second = if first == i { j } else { i };
    if !place(w, &[first, second], &sols, &crystals) {
        return true;
    }
    if heat > 0.0 {
        let c = w.cap(i) + w.cap(j);
        w.t[i] += heat / c;
        w.t[j] += heat / c;
    }
    let tg = w.t[i];
    for (g, mol) in gases {
        if !salts::put_gas(w, i, false, g, mol, tg) {
            salts::put_gas(w, j, false, g, mol, tg);
        }
    }
    true
}

/// Ammonias an equivalent of metal k's ammine complex holds (Cu(NH₃)₄²⁺:
/// two; Ni(NH₃)₆²⁺: three; Ag(NH₃)₂⁺: two). None: it forms none here.
pub fn ammines(k: usize) -> Option<f32> {
    match sym(k) {
        "Cu" | "Zn" | "Cd" | "Ag" => Some(2.0),
        "Ni" | "Co" => Some(3.0),
        _ => None,
    }
}

/// Is p a strong acid (hydrochloric, sulfuric, nitric...)?
fn strong_acid(p: Pair) -> bool {
    p.c == Cat::H && matches!(salts::kind(p), Some(Kind::Acid { .. })) && p.a != an::FLUORIDE
}

/// Solutions meeting that do more than swap partners: chromate and acid
/// (dichromate), dichromate and lye (chromate), permanganate and
/// hydrochloric acid (chlorine), an ammine complex and acid (the metal's
/// salt and the ammonium's). None: not one of these.
fn special_meet(w: &mut World, i: usize, j: usize, (p, n1): (Pair, f32), (q, n2): (Pair, f32), dt: f32) -> Option<bool> {
    for ((a, na, ia), (b, nb, ib)) in [((p, n1, i), (q, n2, j)), ((q, n2, j), (p, n1, i))] {
        // (Products: solutions, and chlorine moles a m³.)
        let (sols, cl2, heat): (Vec<(Pair, f32)>, f32, f32) = if a.a == an::CHROMATE && strong_acid(b) {
            // 2 CrO₄²⁻ + 2 H⁺ → Cr₂O₇²⁻ + H₂O: yellow to orange.
            let x = nb.min(0.5 * na);
            let (d, s2) = (Pair::new(a.c, an::DICHROMATE), salts::with_metal(Pair::new(a.c, b.a)));
            if salts::kind(d).is_none() || salts::kind(s2).is_none() {
                return Some(false);
            }
            (vec![(d, x), (s2, x), (a, na - 2.0 * x), (b, nb - x)], 0.0, 0.0)
        } else if a.a == an::DICHROMATE && b.a == an::HYDROXIDE && b.c != Cat::H {
            // Cr₂O₇²⁻ + 2 OH⁻ → 2 CrO₄²⁻ + H₂O: orange to yellow.
            let x = nb.min(na);
            let (c1, c2) = (Pair::new(a.c, an::CHROMATE), Pair::new(b.c, an::CHROMATE));
            if salts::kind(c1).is_none() || salts::kind(c2).is_none() {
                return Some(false);
            }
            let made = if c1 == c2 { vec![(c1, 2.0 * x)] } else { vec![(c1, x), (c2, x)] };
            (made.into_iter().chain([(a, na - x), (b, nb - x)]).collect(), 0.0, NEUTRAL_HEAT * x * 1000.0 * VOL)
        } else if a.a == an::PERMANGANATE && b == Pair::new(Cat::H, an::CHLORIDE) {
            // 2 MnO₄⁻ + 16 HCl → 2 Cl⁻ + 2 Mn²⁺ + 5 Cl₂ + 8 H₂O: an
            // equivalent of permanganate takes eight of the acid.
            let x = na.min(nb / 8.0);
            let (kcl, mn) = (Pair::new(a.c, an::CHLORIDE), Pair::metal(salts::metal_index("Mn"), an::CHLORIDE));
            if salts::kind(kcl).is_none() {
                return Some(false);
            }
            (vec![(mn, 2.0 * x), (kcl, x), (a, na - x), (b, nb - 8.0 * x)], 2.5 * x * 1000.0, 0.0)
        } else if a.a == an::AMMINE && strong_acid(b) {
            // [Cu(NH₃)₄](OH)₂ + 6 H⁺ → Cu²⁺ + 4 NH₄⁺ + 2 H₂O.
            let Cat::M(k, _) = a.c else { return Some(false) };
            let l = ammines(k).unwrap_or(2.0);
            let x = na.min(nb / (1.0 + l));
            let (ms, nh) = (salts::with_metal(Pair::new(a.c, b.a)), salts::with_metal(Pair::new(Cat::Nh4, b.a)));
            if salts::kind(ms).is_none() || salts::kind(nh).is_none() {
                return Some(false);
            }
            (vec![(ms, x), (nh, l * x), (a, na - x), (b, nb - (1.0 + l) * x)], 0.0, NEUTRAL_HEAT * (1.0 + l) * x * 1000.0 * VOL)
        } else {
            continue;
        };
        w.mark(i);
        if !w.rng.chance((4.0 * dt).min(1.0)) {
            return Some(true);
        }
        let sols: Vec<(Pair, f32)> = sols.into_iter().filter(|&(_, n)| n > LEAST).collect();
        place_or_lump(w, &[ia, ib], &sols);
        if heat > 0.0 {
            let c = w.cap(ia) + w.cap(ib);
            w.t[ia] += heat / c;
            w.t[ib] += heat / c;
        }
        if cl2 > 0.0 {
            let t = w.t[ia];
            bubble(w, ia, CHLORINE, cl2, t);
        }
        return Some(true);
    }
    None
}

/// Ammonia water i (n eq/L) on solid j (metal hydroxide, oxide,
/// carbonate; silver chloride, bromide): the metal's ammine complex, deep
/// blue for copper. The solid's anion, if not hydroxide or oxide, goes
/// with ammonium.
fn ammine_dissolve(w: &mut World, i: usize, j: usize, n: f32, (sp, e, rate): (Pair, f32, f32), dt: f32) -> bool {
    let Cat::M(k, _) = sp.c else { return false };
    let Some(l) = ammines(k) else { return false };
    let silver = sym(k) == "Ag";
    let ok = match sp.a {
        an::HYDROXIDE | an::OXIDE | an::CARBONATE => true,
        an::CHLORIDE => silver,
        // (Silver bromide only in strong ammonia; iodide not at all.)
        an::BROMIDE => silver && n > 5.0,
        _ => false,
    };
    let to = Pair::new(Cat::M(k, false), an::AMMINE);
    if !ok || salts::kind(to).is_none() {
        return false;
    }
    let extra = if matches!(sp.a, an::HYDROXIDE | an::OXIDE) { 0.0 } else { 1.0 };
    let nh = Pair::new(Cat::Nh4, sp.a);
    if extra > 0.0 && salts::kind(nh).is_none() {
        return false;
    }
    w.mark(i);
    let slow = if sp.a == an::OXIDE { 0.2 } else { 1.0 };
    if !w.rng.chance((rate * slow * (n / 5.0).min(1.5) * dt).min(1.0)) {
        return true;
    }
    let room = salts::saturated(to, w.t[i]);
    let have = w.fuel[j].max(0.0) * e;
    let x = (n / (l + extra)).min(have).min(room);
    if x < LEAST {
        return true;
    }
    let mut sols = vec![(to, x), (nh, extra * x), (Pair::new(Cat::Nh4, an::HYDROXIDE), n - (l + extra) * x)];
    sols.retain(|&(_, a)| a > LEAST);
    w.fuel[j] -= x / e;
    let gone = w.fuel[j] <= 1e-3;
    let cells: Vec<usize> = if gone { vec![i, j] } else { vec![i] };
    if gone {
        let t = w.t[j];
        w.set(j, WATER, t);
    }
    place_or_lump(w, &cells, &sols);
    true
}

/// Concentrated sulfuric acid i on a solid salt j of a volatile acid
/// (salt, fluorite, saltpetre, a bromide): sets that acid free (2 NaCl +
/// H₂SO₄ → Na₂SO₄ + 2 HCl: hydrogen chloride fumes off; hydrofluoric,
/// nitric, hydrobromic acid go into the water beside it).
fn frees_acid(w: &mut World, i: usize, j: usize, n: f32, (sp, e, rate): (Pair, f32, f32), dt: f32) -> bool {
    if n < 0.7 * 36.8 || sp.c == Cat::H || !matches!(sp.a, an::CHLORIDE | an::FLUORIDE | an::NITRATE | an::BROMIDE) {
        return false;
    }
    let sulf = salts::with_metal(Pair::new(sp.c, an::SULFATE));
    let freed = Pair::new(Cat::H, sp.a);
    if salts::kind(sulf).is_none() {
        return false;
    }
    w.mark(i);
    if !w.rng.chance((rate * 0.5 * dt).min(1.0)) {
        return true;
    }
    let have = w.fuel[j].max(0.0) * e;
    let x = (0.2 * n).min(have);
    if x < LEAST {
        return true;
    }
    let left = Pair::new(Cat::H, an::SULFATE);
    let mut sols = vec![(left, n - x), (sulf, x)];
    let gas = sp.a == an::CHLORIDE;
    if !gas {
        sols.push((freed, x));
    }
    sols.retain(|&(_, a)| a > LEAST);
    w.fuel[j] -= x / e;
    let gone = w.fuel[j] <= 1e-3;
    if gone {
        let t = w.t[j];
        w.set(j, WATER, t);
    }
    let cells: Vec<usize> = if gone { vec![i, j] } else { vec![i] };
    place_or_lump(w, &cells, &sols);
    if gas {
        let t = w.t[i];
        bubble(w, i, HCL_GAS, x * 1000.0, t);
    }
    true
}

/// As `place` (solutions only); with nowhere beside them for all, each
/// cell takes one of them, by chance as much as there is of it, at the
/// strength of them all: by the mole on average.
fn place_or_lump(w: &mut World, cells: &[usize], sols: &[(Pair, f32)]) {
    if place(w, cells, sols, &[]) {
        return;
    }
    let total: f32 = sols.iter().map(|s| s.1).sum();
    let each = total / cells.len() as f32;
    for &c in cells {
        let mut r = w.rng.f32() * total;
        let mut pick = sols[sols.len() - 1].0;
        for &(sp, sn) in sols {
            if r < sn {
                pick = sp;
                break;
            }
            r -= sn;
        }
        write(w, c, pick, each);
    }
}

/// Puts solutions and crystals (cells of them: by chance) into cells i
/// and j, and (if there are more than two things) into the water or the
/// same solution beside them. False (and nothing done) if there's nowhere
/// for them all.
fn place(w: &mut World, cells: &[usize], sols: &[(Pair, f32)], crystals: &[(Mat, u16, f32)]) -> bool {
    let mut cr: Vec<(Mat, u16)> = Vec::new();
    for &(m, a, cells_of) in crystals {
        if w.rng.chance(cells_of.min(1.0)) {
            cr.push((m, a));
        }
    }
    let mut sols: Vec<(Pair, f32)> = sols.to_vec();
    // Homes beside them for what doesn't fit.
    let mut homes: Vec<(usize, Pair, f32)> = Vec::new();
    while sols.len() + cr.len() > cells.len() {
        // Something beside them to take one: the same solution (the
        // leftover's own, most likely) or water, the weakest first.
        let mut order: Vec<usize> = (0..sols.len()).collect();
        order.sort_by(|&a, &b| sols[a].1.total_cmp(&sols[b].1));
        let mut found = None;
        'look: for &k in &order {
            let sp = salts::with_metal(sols[k].0);
            for &c in cells {
                let (x, y) = (c % w.w, c / w.w);
                for (dx, dy) in N4 {
                    let Some(h) = w.nb(x, y, dx, dy) else { continue };
                    if cells.contains(&h) || homes.iter().any(|x| x.0 == h) || w.body[h] != 0 {
                        continue;
                    }
                    if w.mat[h] == WATER {
                        found = Some((k, h, 0.0));
                        break 'look;
                    }
                    if let Some((hp, hn)) = ions_at(w, h)
                        && hp == sp
                    {
                        found = Some((k, h, hn));
                        break 'look;
                    }
                }
            }
        }
        let Some((k, h, hn)) = found else { return false };
        homes.push((h, sols[k].0, hn + sols[k].1));
        sols.remove(k);
    }
    for (h, hp, hn) in homes {
        write(w, h, hp, hn);
    }
    let mut it = cells.iter();
    for (sp, sn) in sols {
        if let Some(&c) = it.next() {
            write(w, c, sp, sn);
        }
    }
    for (m, a) in cr {
        if let Some(&c) = it.next() {
            let t = w.t[c];
            w.set_aux(c, m, t, a);
        }
    }
    for &c in it {
        write(w, c, Pair::new(Cat::H, an::HYDROXIDE), 0.0);
    }
    true
}

/// Nitric acid cell and hydrochloric, mixing: both aqua regia, their
/// strengths (and amounts) shared.
fn aqua_regia(w: &mut World, i: usize, j: usize, n1: f32, n2: f32, dt: f32) -> bool {
    w.mark(i);
    if !w.rng.chance((3.0 * dt).min(1.0)) {
        return true;
    }
    let a = 0.5 * (n1 + n2);
    let p = Pair::new(Cat::H, an::AQUA);
    write(w, i, p, a);
    write(w, j, p, a);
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
    // (Three nitric acids a glycerol: ~4.5 eq/L of a cell's worth.)
    let n = w.fuel[i];
    write(w, i, Pair::new(Cat::H, an::NITRATE), n - 4.5);
    w.t[i] += 30.0;
    true
}

/// A solid that acid (or lye) takes apart by its ions: what pair it is,
/// equivalents a litre of it, how fast.
fn solid_pair(w: &mut World, j: usize) -> Option<(Pair, f32, f32)> {
    let m = w.mat[j];
    let ca = Cat::M(salts::metal_index("Ca"), false);
    let fe = salts::metal_index("Fe");
    Some(match m {
        LIMESTONE => (Pair::new(ca, an::CARBONATE), 54.0, 1.0),
        CALAMINE => (Pair::metal(salts::metal_index("Zn"), an::CARBONATE), 70.0, 1.0),
        // (Cu₂CO₃(OH)₂: half carbonate, half hydroxide.)
        MALACHITE => (Pair::metal(1, if w.rng.chance(0.5) { an::CARBONATE } else { an::HYDROXIDE }), 144.0, 1.0),
        COPPER_OXIDE => (Pair::metal(1, an::OXIDE), 158.0, 0.6),
        QUICKLIME => (Pair::new(ca, an::OXIDE), 119.0, 3.0),
        HEMATITE => (Pair::new(Cat::M(fe, true), an::OXIDE), 196.0, 0.3),
        // (Fe₃O₄: one iron(II) to two iron(III).)
        MAGNETITE => (Pair::new(Cat::M(fe, w.rng.chance(2.0 / 3.0)), an::OXIDE), 178.0, 0.3),
        WUSTITE => (Pair::new(Cat::M(fe, false), an::OXIDE), 160.0, 0.3),
        // Silica: only hydrofluoric acid takes it (4 HF + SiO₂ → SiF₄ +
        // 2 H₂O), glass faster than sand.
        GLASS => (Pair::metal(salts::metal_index("Si"), an::OXIDE), 167.0, 0.4),
        SAND => (Pair::metal(salts::metal_index("Si"), an::OXIDE), 100.0, 0.25),
        OXIDE => {
            let k = solution::metal_of(w.aux[j]);
            // (Chromium's green oxide shrugs acid off.)
            if sym(k) == "Cr" {
                return None;
            }
            (Pair::new(Cat::M(k, salts::has_high(k)), an::OXIDE), 160.0, 0.3)
        }
        _ => {
            let p = salts::crystal_pair(m, w.aux[j])?;
            (p, salts::crystal_eq(p), 2.0)
        }
    })
}

/// Solution i (p at n) on solid j (pair sp, e eq/L): acid on an oxide,
/// hydroxide or carbonate (water, or a fizz of gas, and the metal's
/// salt); lye on aluminium or zinc hydroxide (aluminate, zincate).
fn eat(w: &mut World, i: usize, j: usize, (p, n): (Pair, f32), (sp, e, rate): (Pair, f32, f32), dt: f32) -> bool {
    if p.c == sp.c || n < LEAST {
        return false;
    }
    if p == Pair::new(Cat::Nh4, an::HYDROXIDE) {
        return ammine_dissolve(w, i, j, n, (sp, e, rate), dt);
    }
    if p == Pair::new(Cat::H, an::SULFATE) && frees_acid(w, i, j, n, (sp, e, rate), dt) {
        return true;
    }
    // What the solution becomes, and what goes off (water, gas).
    let (to, ka, eq_per) = if p.a == an::HYDROXIDE && sp.a == an::HYDROXIDE {
        // Amphoteric: Al(OH)₃ + OH⁻ → Al(OH)₄⁻, Zn(OH)₂ + 2 OH⁻ → Zn(OH)₄²⁻.
        let Cat::M(k, _) = sp.c else { return false };
        let a = match sym(k) {
            "Al" => an::ALUMINATE,
            "Zn" => an::ZINCATE,
            _ => return false,
        };
        let to = Pair::new(p.c, a);
        if salts::kind(to).is_none() {
            return false;
        }
        (to, None, 1.0)
    } else {
        let pa = Pair::new(p.c, sp.a);
        let pb = salts::with_metal(Pair::new(sp.c, p.a));
        let (Some(ka), Some(_)) = (salts::kind(pa), salts::kind(pb)) else { return false };
        if !matches!(ka, Kind::Water | Kind::Volatile { .. }) {
            return false;
        }
        (pb, Some(ka), 1.0)
    };
    w.mark(i);
    let strength = (n / 12.0).min(1.5);
    if !w.rng.chance((rate * strength * dt).min(1.0)) {
        return true;
    }
    let have = w.fuel[j].max(0.0) * e;
    let used = n.min(have) * eq_per;
    w.fuel[j] -= used / e;
    let gone = w.fuel[j] <= 1e-3;
    let mut gas = None;
    match ka {
        Some(Kind::Water) => {
            let q = NEUTRAL_HEAT * used * 1000.0 * VOL;
            w.t[i] += q / w.cap(i).max(1e-9);
        }
        Some(Kind::Volatile { gas: g, per_eq, .. }) => gas = Some((g, used * per_eq * 1000.0)),
        _ => {}
    }
    write(w, i, to, used);
    let t = w.t[i];
    if gone {
        // Its room goes to what's left of the solution, or the gas.
        if n - used > LEAST {
            let tj = w.t[j];
            w.set(j, WATER, tj);
            write(w, j, p, n - used);
        } else if let Some((g, mol)) = gas.take() {
            w.clear_cell(j);
            salts::put_gas(w, j, true, g, mol, t);
        } else {
            w.clear_cell(j);
        }
    }
    if let Some((g, mol)) = gas {
        bubble(w, i, g, mol, t);
    }
    true
}

/// Gas made in liquid cell i: into the open beside it, or up through the
/// liquid to the surface (the liquid stays: a bubble only passes through).
fn bubble(w: &mut World, i: usize, g: Mat, mol: f32, t: f32) {
    salts::put_gas(w, i, false, g, mol, t);
}

/// Solution i (p at n) on metal j: acid dissolving it; nitric acid, aqua
/// regia; lye on aluminium and zinc; a more reactive metal taking another's
/// place; iron(III) eating metals.
/// (k: the metal, the cell's own or, in an alloy, one of its metals.)
fn on_metal(w: &mut World, i: usize, j: usize, k: usize, (p, n): (Pair, f32), dt: f32) -> bool {
    let r = reactivity(k);
    let s = sym(k);
    let fine = if mat::get(w.mat[j]).kind == Kind_::Powder { 4.0 } else { 1.0 } * 3.0;
    let consume = |w: &mut World, mol: f32| take_metal(w, j, k, mol);
    match p.c {
        Cat::H => {
            let Some(Kind::Acid { cap }) = salts::kind(p) else { return false };
            let strength = n / cap;
            let nitric = p.a == an::NITRATE || p.a == an::AQUA;
            if nitric {
                // Nitric acid oxidises: it takes copper, silver, mercury
                // too (giving off brown nitrogen dioxide, not hydrogen);
                // strong, it leaves iron, aluminium and chromium alone (a
                // skin of oxide); aqua regia takes gold and the platinum
                // metals (not rhodium, ruthenium, osmium, iridium).
                let noble = matches!(s, "Au" | "Pt" | "Pd");
                let aqua = p.a == an::AQUA;
                let passive = p.a == an::NITRATE && strength > 0.6 && matches!(s, "Fe" | "Al" | "Cr");
                if passive || (noble && !aqua) || (!noble && r.series <= 1.9) {
                    return false;
                }
                let prod = salts::with_metal(Pair::new(Cat::M(k, salts::has_high(k)), p.a));
                if salts::kind(prod).is_none() {
                    return false;
                }
                let rate = r.rate.max(if noble { 0.15 } else { 0.5 });
                w.mark(i);
                if !w.rng.chance((rate * fine * strength * dt).min(1.0)) {
                    return true;
                }
                // Half the acid makes the salt, half goes off as NO₂ (Cu
                // + 4 HNO₃ → Cu(NO₃)₂ + 2 NO₂ + 2 H₂O).
                let salt = 0.5 * n;
                let mol = salt * 1000.0 / salts::charge(prod.c) as f32;
                if !enough(w, j, k, mol) {
                    return true;
                }
                consume(w, mol);
                let q = r.heat.max(60e3) * mol * VOL;
                w.t[i] += q / w.cap(i).max(1e-9);
                write(w, i, prod, salt);
                let t = w.t[i];
                metal_gone(w, j, t);
                bubble(w, i, NO2, salt * 1000.0, t);
                return true;
            }
            // Rhodium: only hot concentrated sulfuric acid takes it (to
            // its sulfate and sulfur dioxide).
            if p.a == an::SULFATE && s == "Rh" {
                if strength < 0.8 || w.t[i] < 500.0 {
                    return false;
                }
                let prod = Pair::metal(k, an::SULFATE);
                w.mark(i);
                if !w.rng.chance((0.1 * fine * dt).min(1.0)) {
                    return true;
                }
                let salt = 0.5 * n;
                let mol = salt * 1000.0 / salts::charge(prod.c) as f32;
                if !enough(w, j, k, mol) {
                    return true;
                }
                consume(w, mol);
                write(w, i, prod, salt);
                let t = w.t[i];
                metal_gone(w, j, t);
                bubble(w, i, SO2, salt * 500.0, t);
                return true;
            }
            // Hydrofluoric acid takes titanium, zirconium, hafnium,
            // niobium, tantalum through their skin of oxide.
            let hf = p.a == an::FLUORIDE && matches!(s, "Ti" | "Zr" | "Hf" | "Nb" | "Ta");
            if !hf && (r.series <= 4.0 || r.rate <= 0.0) {
                return false;
            }
            let r = if hf { crate::acid::Reactivity { rate: r.rate.max(0.4), heat: r.heat.max(150e3), ..r } } else { r };
            let prod = Pair::new(Cat::M(k, false), p.a);
            if salts::kind(prod).is_none() {
                return false;
            }
            w.mark(i);
            if !w.rng.chance((r.rate * fine * strength * dt).min(1.0)) {
                return true;
            }
            // M + 2 H⁺ → M²⁺ + H₂.
            let mol = n * 1000.0 / salts::charge(prod.c) as f32;
            if !enough(w, j, k, mol) {
                return true;
            }
            consume(w, mol);
            w.t[i] += r.heat * mol * VOL / w.cap(i).max(1e-9);
            write(w, i, prod, n);
            let t = w.t[i];
            metal_gone(w, j, t);
            bubble(w, i, HYDROGEN, n * 500.0, t);
            true
        }
        Cat::M(kc, high) => {
            // Lye (or potash) on aluminium and zinc: aluminate, zincate,
            // and hydrogen.
            if p.a == an::HYDROXIDE && matches!(s, "Al" | "Zn") {
                let (a, metal_per_eq, h2_per_eq) = if s == "Al" { (an::ALUMINATE, 1.0, 1.5) } else { (an::ZINCATE, 0.5, 0.5) };
                let prod = Pair::new(p.c, a);
                if salts::kind(prod).is_none() {
                    return false;
                }
                w.mark(i);
                if !w.rng.chance((r.rate * fine * (n / 19.0).min(1.0) * dt).min(1.0)) {
                    return true;
                }
                let mol = n * metal_per_eq * 1000.0;
                if !enough(w, j, k, mol) {
                    return true;
                }
                consume(w, mol);
                w.t[i] += r.heat * 0.5 * mol * VOL / w.cap(i).max(1e-9);
                write(w, i, prod, n);
                let t = w.t[i];
                metal_gone(w, j, t);
                bubble(w, i, HYDROGEN, n * h2_per_eq * 1000.0, t);
                return true;
            }
            // Cyanide with air dissolves gold and silver (4 Au + 8 CN⁻ + O₂
            // + 2 H₂O → 4 Au(CN)₂⁻ + 4 OH⁻): the metal's cyanide complex,
            // and the cation's hydroxide into the water beside it.
            if p.a == an::CYANIDE && matches!(s, "Au" | "Ag" | "Cu") && kc != k {
                return leach(w, i, j, k, (p, n), fine, dt);
            }
            // Iron(III) eats copper and the like (etching circuit boards
            // with ferric chloride), going to iron(II): 2 Fe³⁺ + Cu → 2
            // Fe²⁺ + Cu²⁺; on iron, 2 Fe³⁺ + Fe → 3 Fe²⁺.
            if sym(kc) == "Fe" && high && r.series > 2.5 {
                let fe2 = Pair::new(Cat::M(kc, false), p.a);
                let other = Pair::new(Cat::M(k, false), p.a);
                if k != kc && salts::kind(other).is_none() {
                    return false;
                }
                w.mark(i);
                if !w.rng.chance((1.0 * fine * (n / 2.0).min(1.0) * dt).min(1.0)) {
                    return true;
                }
                // n/3 moles of iron(III) a litre take n/3 electrons.
                let mol = n / 3.0 * 1000.0 / salts::charge(Cat::M(k, false)) as f32;
                if !enough(w, j, k, mol) {
                    return true;
                }
                consume(w, mol);
                let into = if k == kc || w.rng.chance(2.0 / 3.0) { fe2 } else { other };
                write(w, i, into, n);
                let t = w.t[i];
                metal_gone(w, j, t);
                return true;
            }
            // A more reactive metal takes the place of the one in the
            // solution, by the charge: that one comes out where it was.
            if r.series < reactivity(kc).series + 0.3 || k == kc {
                return false;
            }
            let prod = salts::with_metal(Pair::new(Cat::M(k, false), p.a));
            if salts::kind(prod).is_none() {
                return false;
            }
            w.mark(i);
            if !w.rng.chance((0.5 * dt * (n / 0.5).min(1.0)).min(1.0)) {
                return true;
            }
            // The metal that comes out, as cells of it (by chance) where
            // the solution was, beside the one going in.
            let mol = n * 1000.0 / salts::charge(prod.c) as f32;
            if !enough(w, j, k, mol) {
                return true;
            }
            let out_mol = n * 1000.0 / salts::charge(p.c) as f32;
            let jm = w.mat[j];
            let out = if mat::get(jm).kind == Kind_::Liquid {
                metal_molten(kc)
            } else if mat::get(jm).kind == Kind_::Powder {
                powdered(metal_solid(kc)).unwrap_or(metal_solid(kc))
            } else {
                metal_solid(kc)
            };
            let cells = out_mol / (METALS[kc].rho / METAL_BOIL[kc].2);
            if !place(w, &[i], &[(prod, n)], &[(out, 0, cells)]) {
                return true;
            }
            consume(w, mol);
            let t = w.t[j];
            metal_gone(w, j, t);
            true
        }
        Cat::Nh4 => false,
    }
}

/// One of alloy cell j's metals, picked at random by how many atoms of
/// each it holds (what a solution touching it meets at its surface).
fn alloy_pick(w: &mut World, j: usize) -> Option<usize> {
    if !mat::is_alloy(w.mat[j]) {
        return None;
    }
    let f = crate::chem::fractions(w, j);
    let atoms: Vec<f32> = (0..NMETALS).map(|k| f[k] / METAL_BOIL[k].2).collect();
    let mut r = w.rng.f32() * atoms.iter().sum::<f32>();
    for (k, &a) in atoms.iter().enumerate() {
        if a > 0.0 {
            if r < a {
                return Some(k);
            }
            r -= a;
        }
    }
    (0..NMETALS).rev().find(|&k| atoms[k] > 0.0)
}

/// Moles (a m³ of cell) of metal k in cell j.
fn metal_mol(w: &World, j: usize, k: usize) -> f32 {
    let f = crate::chem::fractions(w, j)[k];
    w.fuel[j].max(0.0) * w.mass(j) / VOL * f / METAL_BOIL[k].2
}

/// Does cell j hold `mol` of metal k to give? An alloy holding less of
/// it: by chance, as far as it goes (and then all of it goes), so that
/// on average no metal is made. (A pure metal cell: as it always has.)
pub(crate) fn enough(w: &mut World, j: usize, k: usize, mol: f32) -> bool {
    if !mat::is_alloy(w.mat[j]) {
        return true;
    }
    let have = metal_mol(w, j, k);
    have >= mol || w.rng.chance(have / mol.max(1e-9))
}

/// `mol` (a m³ of cell) of metal k taken out of cell j: a pure metal's
/// cell eaten away by as much; an alloy's make-up without it (by mass),
/// the cell as much smaller.
pub(crate) fn take_metal(w: &mut World, j: usize, k: usize, mol: f32) {
    w.mark(j);
    let m = w.mat[j];
    if !mat::is_alloy(m) {
        w.fuel[j] -= mol / (METALS[k].rho / METAL_BOIL[k].2);
        return;
    }
    // Each metal's mass (kg a m³ of cell), less what went.
    let f = crate::chem::fractions(w, j);
    let total = w.fuel[j].max(0.0) * w.mass(j) / VOL;
    let mut kg: [f32; NMETALS] = std::array::from_fn(|q| total * f[q]);
    kg[k] = (kg[k] - mol * METAL_BOIL[k].2).max(0.0);
    let left: f32 = kg.iter().sum();
    if left <= 1e-6 * total.max(1e-9) {
        w.fuel[j] = 0.0;
        return;
    }
    let comp = crate::alloy::quantize(&kg, w.rng.f32());
    // (As much of the cell as the metal left fills, at its density now.)
    let rho = match crate::alloy::pure(&comp) {
        Some(q) => {
            w.mat[j] = if m == MOLTEN_ALLOY { metal_molten(q) } else { metal_solid(q) };
            w.aux[j] = 0;
            METALS[q].rho
        }
        None => {
            let id = w.alloys.id(comp);
            w.aux[j] = id;
            w.alloys.get(id).rho
        }
    };
    w.fuel[j] = left / rho;
}

/// A metal cell eaten away: gone if nothing's left of it.
fn metal_gone(w: &mut World, j: usize, _t: f32) {
    if w.fuel[j] <= 1e-3 {
        w.clear_cell(j);
    }
}

/// Oxygen (moles, a m³ of the cell) in air or oxygen cell j.
pub fn oxygen_at(w: &World, j: usize) -> f32 {
    match w.mat[j] {
        OXYGEN => w.gd[j].max(0.0) * MOL_PER_GD,
        EMPTY => w.air_o2(j) * w.gd[j].max(0.0) * MOL_PER_GD,
        _ => 0.0,
    }
}

/// Takes `mol` of oxygen from cell j.
pub(crate) fn take_oxygen(w: &mut World, j: usize, mol: f32) {
    let gd = w.gd[j].max(1e-6);
    if w.mat[j] == OXYGEN {
        w.gd[j] = (gd - mol / MOL_PER_GD).max(0.0);
        if w.gd[j] < 0.02 {
            w.clear_cell(j);
        }
    } else {
        w.o2[j] = (w.o2[j] - mol / (gd * MOL_PER_GD)).max(0.0);
    }
    w.mark(j);
}

/// Solution i (p at n) at air j: iron(II), chromium(II), tin(II) and
/// sulfites taking oxygen from it (all the cell's at once, by chance as far
/// as the air holds enough), the metal going up a state; what its acid
/// part can't hold comes out (rust brown iron(III) hydroxide, tin oxide).
fn oxidise(w: &mut World, i: usize, j: usize, (p, n): (Pair, f32), dt: f32) -> bool {
    let air = oxygen_at(w, j);
    if air <= 0.0 {
        return false;
    }
    // (Rate a contact a second; O₂ a litre an equivalent; what comes out.)
    let (rate, to, o2_per_eq) = match p.c {
        Cat::M(k, false) if p.a != an::SULFITE && matches!(sym(k), "Fe" | "Cr" | "Sn") => {
            let r = match sym(k) {
                "Cr" => 2.0,
                _ => 0.2,
            };
            let o2 = if sym(k) == "Sn" { 0.25 } else { 0.125 };
            (r, Pair::new(Cat::M(k, true), p.a), o2)
        }
        _ if p.a == an::SULFITE => (0.1, Pair::new(p.c, an::SULFATE), 0.25),
        _ => return false,
    };
    if salts::kind(to).is_none() {
        return false;
    }
    w.mark(i);
    if !w.rng.chance((rate * dt).min(1.0)) {
        return true;
    }
    let need = n * o2_per_eq * 1000.0;
    let got = need.min(air);
    take_oxygen(w, j, got);
    if !w.rng.chance(got / need.max(1e-9)) {
        return true;
    }
    let t = w.t[i];
    write(w, i, to, n);
    // The metal the acid part no longer holds (Fe²⁺ n/2 a litre to Fe³⁺
    // n/3: n/6 of it; Sn²⁺ n/2 to Sn⁴⁺ n/4).
    if let (Cat::M(k, false), true) = (p.c, w.mat[j] == EMPTY) {
        let (extra, m, aux, per) = match sym(k) {
            "Sn" => (n / 4.0, CASSITERITE, 0, 46_000.0),
            _ => {
                let hp = Pair::new(Cat::M(k, true), an::HYDROXIDE);
                let (m, a) = salts::crystal_mat(hp);
                (n / 6.0, m, a, salts::cat_mol_per_cell(hp))
            }
        };
        if w.rng.chance((extra * 1000.0 / per).min(1.0)) {
            w.set_aux(j, m, t, aux);
        }
    }
    true
}

/// Cyanide solution i (p, n eq/L) on gold (silver, copper) cell j, with
/// air beside it: see `on_metal`.
fn leach(w: &mut World, i: usize, j: usize, k: usize, (p, n): (Pair, f32), fine: f32, dt: f32) -> bool {
    let prod = Pair::metal(k, an::CYANIDE);
    let oh = Pair::new(p.c, an::HYDROXIDE);
    if salts::kind(oh).is_none() {
        return false;
    }
    let (x, y) = (i % w.w, i / w.w);
    let Some(a) = N4.iter().filter_map(|&(dx, dy)| w.nb(x, y, dx, dy)).find(|&c| oxygen_at(w, c) > 0.0) else { return false };
    w.mark(i);
    if !w.rng.chance((0.3 * fine * (n / 2.0).min(1.0) * dt).min(1.0)) {
        return true;
    }
    // (A bite: a fifth of the cyanide a time, as the air brings oxygen.)
    let x = 0.2 * n;
    let o2 = x / 4.0 * 1000.0;
    let got = oxygen_at(w, a).min(o2);
    if !w.rng.chance(got / o2.max(1e-9)) {
        take_oxygen(w, a, got);
        return true;
    }
    let mol = x * 1000.0 / salts::charge(prod.c) as f32;
    if !enough(w, j, k, mol) {
        return true;
    }
    let sols: Vec<(Pair, f32)> = [(prod, x), (p, n - x), (oh, x)].into_iter().filter(|&(_, a)| a > LEAST).collect();
    place_or_lump(w, &[i], &sols);
    take_oxygen(w, a, got);
    take_metal(w, j, k, mol);
    let t = w.t[i];
    metal_gone(w, j, t);
    true
}

/// Iron(II) (and chromium(II)) hydroxide in air: going to iron(III)'s,
/// rust brown, as the air brings oxygen.
fn rust_hydroxide(w: &mut World, i: usize, j: usize, dt: f32) -> bool {
    let p = Pair { a: an::HYDROXIDE, ..salts::decode(w.aux[i]) };
    let Cat::M(k, false) = p.c else { return false };
    // (Cerium(III)'s white hydroxide goes yellow too, to cerium(IV)'s:
    // how cerium is parted from the other rare earths.)
    if !matches!(sym(k), "Fe" | "Cr" | "Ce") {
        return false;
    }
    let air = oxygen_at(w, j);
    if air <= 0.0 {
        return false;
    }
    w.mark(i);
    if !w.rng.chance((5.0 * dt).min(1.0)) {
        return true;
    }
    // 4 Fe(OH)₂ + O₂ + 2 H₂O → 4 Fe(OH)₃.
    let mol = w.fuel[i].max(0.0) * salts::cat_mol_per_cell(p);
    let need = mol / 4.0;
    let got = need.min(air);
    take_oxygen(w, j, got);
    if w.rng.chance(got / need.max(1e-9)) {
        let hp = Pair::new(Cat::M(k, true), an::HYDROXIDE);
        w.aux[i] = salts::encode(hp);
        w.fuel[i] = mol / salts::cat_mol_per_cell(hp);
    }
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
    // (The water it took up dilutes it.)
    let n = w.fuel[i];
    write(w, i, Pair::new(Cat::H, an::SULFATE), n - 0.15 * 36.8);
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

/// Calcium's index in METALS.
const CALCIUM_K: usize = mat::OLD_METALS + 2;

/// Slaked lime's extra.
pub fn slaked_lime() -> u16 {
    salts::encode(Pair::metal(CALCIUM_K, an::HYDROXIDE))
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
    w.set_aux(i, HYDROXIDE, t, slaked_lime());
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
    salts::crystal_color(Pair { a: an::HYDROXIDE, ..salts::decode(aux) }, false)
}

pub fn hydroxide_name(aux: u16) -> String {
    salts::name(Pair { a: an::HYDROXIDE, ..salts::decode(aux) })
}

// ---- Gases into solutions ----

/// Gas cell gi meeting liquid j: dissolving (nitrogen dioxide into water
/// as nitric acid, sulfur trioxide as sulfuric, the dioxide sulfurous;
/// ammonia as ammonia water, hydrogen chloride as hydrochloric acid) or
/// reacting (carbon dioxide or sulfur dioxide with a hydroxide's solution:
/// carbonate, sulfite, lime water going milky; ammonia with an acid: its
/// ammonium salt). By the mole. True if it did (or will).
pub fn absorb(w: &mut World, gi: usize, j: usize, dt: f32) -> bool {
    absorb_as(w, gi, None, j, dt)
}

/// The same for gas `k` (see `gases`) mixed in cell gi's air.
pub fn absorb_gas(w: &mut World, gi: usize, k: usize, j: usize, dt: f32) -> bool {
    absorb_as(w, gi, Some(k), j, dt)
}

fn absorb_as(w: &mut World, gi: usize, sp: Option<usize>, j: usize, dt: f32) -> bool {
    let (g, gmol) = match sp {
        Some(k) => (crate::gases::mat_of(k).0, crate::gases::mol(w, gi, crate::gases::Gas::S(k))),
        None => (w.mat[gi], w.gd[gi].max(0.0) * MOL_PER_GD),
    };
    let use_gas = |w: &mut World, gi: usize, mol: f32| match sp {
        Some(k) => {
            crate::gases::take(w, gi, crate::gases::Gas::S(k), mol / MOL_PER_GD);
        }
        None => use_gas(w, gi, mol),
    };
    // Equivalents a litre the gas makes: what it dissolves as, and with
    // what it reacts.
    let liq = ions_at(w, j);
    // Chlorine sets bromine and iodine free from their salts (Cl₂ + 2 Br⁻
    // → 2 Cl⁻ + Br₂): the solution goes to the chloride, the halogen comes
    // out where the gas was.
    if g == CHLORINE {
        let Some((q, n)) = liq else { return false };
        let el = match q.a {
            an::BROMIDE => BROMINE,
            an::IODIDE => IODINE,
            _ => return false,
        };
        let to = Pair::new(q.c, an::CHLORIDE);
        if salts::kind(to).is_none() || n < LEAST {
            return false;
        }
        w.mark(gi);
        if !w.rng.chance((4.0 * dt).min(1.0)) {
            return true;
        }
        // (Moles of chlorine a m³ the cell's halide takes; a cell of
        // bromine or iodine holds ~19 400 moles.)
        let need = n * 500.0;
        let got = gmol.min(need);
        use_gas(w, gi, got);
        if !w.rng.chance(got / need.max(1e-9)) {
            return true;
        }
        write(w, j, to, n);
        if w.rng.chance((need / 19_400.0).min(1.0)) {
            let t = w.t[j];
            w.set(gi, el, t);
        }
        return true;
    }
    let water = w.mat[j] == WATER;
    let trioxide = g == SO2 && match sp {
        Some(k) => k == crate::gases::s::SO3,
        None => w.aux[gi] == 1,
    };
    // (Dissolving as: pair, eq a mole of gas.)
    let dissolve: Option<(Pair, f32)> = match g {
        // 3 NO₂ + H₂O → 2 HNO₃ + NO.
        NO2 => Some((Pair::new(Cat::H, an::NITRATE), 2.0 / 3.0)),
        SO2 if trioxide => Some((Pair::new(Cat::H, an::SULFATE), 2.0)),
        SO2 => Some((Pair::new(Cat::H, an::SULFITE), 2.0)),
        HCL_GAS => Some((Pair::new(Cat::H, an::CHLORIDE), 1.0)),
        AMMONIA => Some((Pair::new(Cat::Nh4, an::HYDROXIDE), 1.0)),
        CO2 => Some((Pair::new(Cat::H, an::CARBONATE), 2.0)),
        _ => None,
    };
    let Some((dp, per)) = dissolve else { return false };
    let t = w.t[j];
    // Into water, or the same solution with room.
    if water || liq.is_some_and(|(q, _)| q == dp) {
        let have = liq.map_or(0.0, |(_, n)| n);
        let room = salts::saturated(dp, t) - have;
        if room <= LEAST {
            return false;
        }
        w.mark(gi);
        if !w.rng.chance((4.0 * dt).min(1.0)) {
            return true;
        }
        let eq = (gmol * per / 1000.0).min(room);
        if water {
            let tj = w.t[j];
            w.set(j, WATER, tj);
        }
        write(w, j, dp, have + eq);
        // (Dissolving lets out heat: ~30-75 kJ a mole; sulfur trioxide
        // far more.)
        let heat = if trioxide { 130e3 } else { 40e3 };
        w.t[j] += heat * eq / per * 1000.0 * VOL / w.cap(j).max(1e-9);
        use_gas(w, gi, eq / per * 1000.0);
        return true;
    }
    // Reacting: the gas's acid part with a base's OH⁻ (CO₂, SO₂, NO₂, HCl),
    // or ammonia with an acid's H⁺.
    let Some((q, n)) = liq else { return false };
    let to = if g == AMMONIA {
        (q.c == Cat::H).then(|| Pair::new(Cat::Nh4, q.a))
    } else {
        (q.a == an::HYDROXIDE && q.c != Cat::H).then(|| Pair::new(q.c, dp.a))
    };
    let Some(to) = to else { return false };
    if salts::kind(to).is_none() || n < LEAST {
        return false;
    }
    w.mark(gi);
    if !w.rng.chance((4.0 * dt).min(1.0)) {
        return true;
    }
    // The whole cell's worth (by chance, as far as the gas goes).
    let eq_gas = gmol * per / 1000.0;
    let used = n.min(eq_gas);
    let mol = used / per * 1000.0;
    use_gas(w, gi, mol);
    if w.rng.chance(used / n) {
        write(w, j, to, n);
        w.t[j] += NEUTRAL_HEAT * 0.8 * n * 1000.0 * VOL / w.cap(j).max(1e-9);
    }
    true
}

/// Takes `mol` (a m³) of gas cell gi's gas.
fn use_gas(w: &mut World, gi: usize, mol: f32) {
    w.gd[gi] -= mol / MOL_PER_GD;
    w.mark(gi);
    if w.gd[gi] < 0.02 {
        w.clear_cell(gi);
    }
}

// ---- Soaking in: a liquid seeps into a powder it reacts with ----

/// Most of a powder's neighbours (of 8) that may be liquid: about a third
/// of a pile is gaps, and a soaked one holds no more.
const SOAK_FULL: usize = 2;
/// How fast a liquid seeps into a powder (swaps a second, downwards; a
/// third of it sideways).
const SEEP: f32 = 6.0;

/// Does liquid i soak into powder j (react with it, so wet it through)?
/// Water: salts that dissolve, sugar, quicklime. Acids, bases and salt
/// solutions: metal powders, oxides, hydroxides, carbonates, salts.
pub fn soaks(w: &World, i: usize, j: usize) -> bool {
    let mj = w.mat[j];
    if mat::get(mj).kind != Kind_::Powder || w.body[j] != 0 {
        return false;
    }
    let ions = ions_at(w, i);
    if w.mat[i] != WATER && ions.is_none() {
        return false;
    }
    if mj == QUICKLIME {
        return true;
    }
    if mj == SUGAR || charrable(w, j) {
        return ions.is_none_or(|(p, _)| p == Pair::new(Cat::H, an::SULFATE));
    }
    if let Some(p) = salts::crystal_pair(mj, w.aux[j]) {
        let dissolves = p.a != an::OXIDE && salts::saturated(p, w.t[i]) > 0.01;
        let eaten = ions.is_some_and(|(q, _)| q.c == Cat::H) && [an::CARBONATE, an::HYDROXIDE, an::OXIDE, an::SULFIDE].contains(&p.a);
        return dissolves || eaten;
    }
    if ions.is_none() {
        return false;
    }
    mat::metal_or_powder(mj).is_some() || matches!(mj, MALACHITE | COPPER_OXIDE | HEMATITE | MAGNETITE | WUSTITE | OXIDE | CALAMINE | HYDROXIDE)
}

/// Has the pile round powder j (beside and under it: what's over it may
/// be the pool) as much liquid in its gaps as they hold? `down`: the
/// direction gravity pulls (None: none).
fn soaked_full(w: &World, j: usize, from: usize, down: Option<usize>) -> bool {
    let (x, y) = (j % w.w, j / w.w);
    let mut n = 0;
    for (d, (dx, dy)) in crate::motion::DIRS.into_iter().enumerate() {
        if down.is_some_and(|g| matches!((d + 8 - g) % 8, 3..=5)) {
            continue;
        }
        if let Some(k) = w.nb(x, y, dx, dy)
            && k != from
            && mat::get(w.mat[k]).kind == Kind_::Liquid
        {
            n += 1;
        }
    }
    n >= SOAK_FULL
}

/// Liquid i seeps into a powder below or beside it that it soaks into,
/// trading places with a grain, while the pile has room. True: it did
/// (or is waiting to).
pub fn seep(w: &mut World, i: usize, dh: f32) -> bool {
    if w.body[i] != 0 {
        return false;
    }
    if w.mat[i] != WATER && ions_at(w, i).is_none() {
        return false;
    }
    let (x, y) = (i % w.w, i / w.w);
    // (Nothing to soak into: nothing to do, and no dice rolled.)
    if !crate::motion::DIRS.iter().any(|&(dx, dy)| w.nb(x, y, dx, dy).is_some_and(|j| soaks(w, i, j))) {
        return false;
    }
    let dt = dh / w.settings.heat_speed.max(1.0);
    let (gx, gy) = w.gravity_at(x, y);
    let r = w.rng.f32();
    // Down, down on a slant, or sideways (no gravity: any way).
    let (d, side, down) = if gx == 0.0 && gy == 0.0 {
        (w.rng.below(8), false, None)
    } else {
        let down = crate::motion::dir_index(gx, gy, r);
        const TURN: [usize; 5] = [0, 1, 7, 2, 6];
        let t = TURN[w.rng.below(5)];
        ((down + t) % 8, t >= 2, Some(down))
    };
    let (dx, dy) = crate::motion::DIRS[d];
    let Some(j) = w.nb(x, y, dx, dy) else { return false };
    if !soaks(w, i, j) || soaked_full(w, j, i, down) {
        return false;
    }
    w.mark(i);
    w.mark(j);
    let rate = if side { SEEP / 3.0 } else { SEEP };
    if w.rng.chance((rate * dt).min(1.0)) {
        w.swap_cells(i, j);
    }
    true
}

/// Does powder i (moving towards liquid j) rest there on the grains under
/// the liquid, the liquid being one it soaks up (the liquid in a wet
/// pile's gaps holds no grain up)? `(dx, dy)`: from i to j.
pub fn rests_on_wet(w: &World, i: usize, j: usize, dx: i32, dy: i32) -> bool {
    let (x, y) = (j % w.w, j / w.w);
    let Some(b) = w.nb(x, y, dx, dy) else { return true };
    let kb = mat::get(w.mat[b]).kind;
    !matches!(kb, Kind_::Liquid | Kind_::Empty | Kind_::Gas) && soaks(w, j, i)
}
