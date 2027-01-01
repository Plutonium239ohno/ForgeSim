//! Volatile compounds: the metal chlorides that boil low (titanium
//! tetrachloride, a liquid; zirconium's, which sublimes), the oxides
//! that do (osmium tetroxide, white arsenic, selenium dioxide), and
//! nickel carbonyl. One family of three materials (solid, liquid,
//! vapour); which compound, in the extra.
//!
//! - Chlorine takes the metals hot, or their oxides with carbon
//!   (TiO₂ + 2 C + 2 Cl₂ → TiCl₄ + 2 CO), to the chloride, which boils off
//!   and is parted from the rest by distilling.
//! - Molten magnesium or sodium takes the chlorine back (Kroll, Hunter:
//!   TiCl₄ + 2 Mg → Ti + 2 MgCl₂), leaving the metal; hydrogen does, very
//!   hot, for silicon, germanium, tungsten... (SiCl₄ + 2 H₂ → Si + 4 HCl).
//! - Water takes the chlorides apart (TiCl₄ + 2 H₂O → TiO₂ + 4 HCl):
//!   the oxide, and hydrochloric acid.
//! - Osmium heated in air gives off its tetroxide; selenium burns to its
//!   dioxide, arsenic to white arsenic: all go off as vapour.
//! - Nickel takes up carbon monoxide just warm (~50-100 °C) as nickel
//!   carbonyl, which boils at 43 °C and hotter than ~180 °C gives the
//!   nickel back (Mond): nickel, pure, out of anything else.
//!
//! All by the mole: a cell of the vapour holds as many moles as a cell
//! of any gas (~42 an atmosphere), of the liquid or solid its density's
//! worth; a cell of metal ~100 000.

use crate::acid::{oxygen_at, reactivity, take_oxygen};
use crate::gases::{self, Gas};
use crate::mat::{self, Mat, Transition, *};
use crate::salts::{self, an, Pair, MOL_PER_GD};
use crate::world::World;

/// What holds the metal in it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lig {
    Cl,
    O,
    Co,
}

#[derive(Clone, Copy, Debug)]
pub struct Vol {
    pub name: &'static str,
    pub formula: &'static str,
    pub metal: &'static str,
    /// Metal atoms a formula.
    pub per: f32,
    /// Chlorine (oxygen, CO) a formula.
    pub x: f32,
    pub lig: Lig,
    /// Melting and boiling (K, at an atmosphere). Melting at or past
    /// boiling: it sublimes.
    pub melt: f32,
    pub boil: f32,
    /// Density as a liquid or solid (kg/m³), molar mass (kg/mol).
    pub rho: f32,
    pub molar: f32,
    pub color: [u8; 3],
    pub vapour: [u8; 3],
}

const fn v(name: &'static str, formula: &'static str, metal: &'static str, per: f32, x: f32, lig: Lig, melt: f32, boil: f32, rho: f32, molar: f32, color: [u8; 3], vapour: [u8; 3]) -> Vol {
    Vol { name, formula, metal, per, x, lig, melt, boil, rho, molar, color, vapour }
}

const CLEARISH: [u8; 3] = [222, 224, 214];
const HAZE: [u8; 3] = [226, 228, 222];

/// The compounds (saved by index: add to the end only).
pub const VOLS: [Vol; 17] = [
    v("Titanium tetrachloride", "TiCl₄", "Ti", 1.0, 4.0, Lig::Cl, 249.0, 409.0, 1730.0, 0.1897, CLEARISH, HAZE),
    v("Silicon tetrachloride", "SiCl₄", "Si", 1.0, 4.0, Lig::Cl, 204.0, 331.0, 1480.0, 0.1699, CLEARISH, HAZE),
    v("Germanium tetrachloride", "GeCl₄", "Ge", 1.0, 4.0, Lig::Cl, 224.0, 357.0, 1880.0, 0.2144, CLEARISH, HAZE),
    v("Tin(IV) chloride", "SnCl₄", "Sn", 1.0, 4.0, Lig::Cl, 240.0, 387.0, 2226.0, 0.2605, CLEARISH, HAZE),
    v("Vanadium tetrachloride", "VCl₄", "V", 1.0, 4.0, Lig::Cl, 247.0, 427.0, 1816.0, 0.1928, [150, 40, 30], [170, 90, 70]),
    v("Zirconium tetrachloride", "ZrCl₄", "Zr", 1.0, 4.0, Lig::Cl, 604.0, 604.0, 2800.0, 0.2330, [240, 240, 236], HAZE),
    v("Hafnium tetrachloride", "HfCl₄", "Hf", 1.0, 4.0, Lig::Cl, 590.0, 590.0, 3890.0, 0.3203, [240, 240, 236], HAZE),
    v("Niobium pentachloride", "NbCl₅", "Nb", 1.0, 5.0, Lig::Cl, 478.0, 521.0, 2750.0, 0.2702, [240, 215, 70], [235, 220, 140]),
    v("Tantalum pentachloride", "TaCl₅", "Ta", 1.0, 5.0, Lig::Cl, 489.0, 512.0, 3680.0, 0.3582, [245, 242, 205], HAZE),
    v("Molybdenum pentachloride", "MoCl₅", "Mo", 1.0, 5.0, Lig::Cl, 467.0, 541.0, 2930.0, 0.2732, [40, 52, 46], [120, 70, 60]),
    v("Tungsten hexachloride", "WCl₆", "W", 1.0, 6.0, Lig::Cl, 548.0, 620.0, 3520.0, 0.3966, [62, 50, 125], [140, 80, 70]),
    v("Iron(III) chloride", "FeCl₃", "Fe", 1.0, 3.0, Lig::Cl, 588.0, 588.0, 2900.0, 0.1622, [70, 50, 35], [140, 110, 60]),
    v("Aluminium chloride", "AlCl₃", "Al", 1.0, 3.0, Lig::Cl, 453.0, 453.0, 2480.0, 0.1333, [238, 236, 222], HAZE),
    v("Osmium tetroxide", "OsO₄", "Os", 1.0, 4.0, Lig::O, 313.0, 403.0, 4900.0, 0.2542, [242, 232, 170], [236, 232, 200]),
    v("White arsenic (arsenic trioxide)", "As₂O₃", "As", 2.0, 3.0, Lig::O, 585.0, 738.0, 3740.0, 0.1978, [242, 242, 238], HAZE),
    v("Selenium dioxide", "SeO₂", "Se", 1.0, 2.0, Lig::O, 588.0, 588.0, 3950.0, 0.1110, [240, 240, 234], HAZE),
    v("Nickel carbonyl", "Ni(CO)₄", "Ni", 1.0, 4.0, Lig::Co, 248.0, 316.0, 1320.0, 0.1707, CLEARISH, HAZE),
];

pub fn of(aux: u16) -> &'static Vol {
    &VOLS[(aux as usize).min(VOLS.len() - 1)]
}

/// The compound with this formula.
pub fn index(formula: &str) -> u16 {
    VOLS.iter().position(|v| v.formula == formula).unwrap_or(0) as u16
}

/// Each metal's compound with `lig`, looked up once.
fn table(lig: Lig) -> [Option<u16>; NMETALS] {
    std::array::from_fn(|k| VOLS.iter().position(|v| v.lig == lig && v.metal == METALS[k].symbol).map(|i| i as u16))
}

/// Metal k's volatile chloride, if it has one here.
pub fn chloride_of(k: usize) -> Option<u16> {
    static T: std::sync::LazyLock<[Option<u16>; NMETALS]> = std::sync::LazyLock::new(|| table(Lig::Cl));
    T[k]
}

/// Metal k's volatile oxide, if it has one (osmium's, arsenic's,
/// selenium's).
pub fn oxide_of(k: usize) -> Option<u16> {
    static T: std::sync::LazyLock<[Option<u16>; NMETALS]> = std::sync::LazyLock::new(|| table(Lig::O));
    T[k]
}

pub fn is_volatile(m: Mat) -> bool {
    matches!(m, VOLATILE | VOLATILE_LIQUID | VOLATILE_VAPOUR)
}

fn metal_k(v: &Vol) -> usize {
    salts::metal_index(v.metal)
}

fn latent_boil(v: &Vol) -> f32 {
    35e3 / v.molar
}

fn latent_melt(v: &Vol) -> f32 {
    10e3 / v.molar
}

/// Melting, boiling and condensing for compound `aux` as material m, at
/// pressure p (atm).
pub fn transitions(m: Mat, aux: u16, p: f32) -> (Option<Transition>, Option<Transition>) {
    let v = of(aux);
    let sublimes = v.melt >= v.boil;
    let boil = mat::boils_at(v.boil, latent_boil(v), v.molar, p);
    let lb = latent_boil(v);
    let lm = latent_melt(v);
    match m {
        VOLATILE if sublimes => (Some(Transition { t: boil, to: VOLATILE_VAPOUR, latent: lb + lm }), None),
        VOLATILE => (Some(Transition { t: v.melt, to: VOLATILE_LIQUID, latent: lm }), None),
        VOLATILE_LIQUID => (Some(Transition { t: boil.max(v.melt + 1.0), to: VOLATILE_VAPOUR, latent: lb }), Some(Transition { t: v.melt, to: VOLATILE, latent: lm })),
        VOLATILE_VAPOUR if sublimes || boil <= v.melt => (None, Some(Transition { t: boil, to: VOLATILE, latent: lb + lm })),
        _ => (None, Some(Transition { t: boil, to: VOLATILE_LIQUID, latent: lb })),
    }
}

pub fn color(m: Mat, aux: u16) -> [u8; 3] {
    let v = of(aux);
    match m {
        VOLATILE_VAPOUR => v.vapour,
        VOLATILE_LIQUID => v.color.map(|c| (c as f32 * 0.92) as u8),
        _ => v.color,
    }
}

pub fn name(m: Mat, aux: u16) -> String {
    let v = of(aux);
    match m {
        VOLATILE_VAPOUR => format!("{} vapour", v.name),
        _ => v.name.to_string(),
    }
}

/// Moles of the compound in cell i.
fn cell_mol(w: &World, i: usize) -> f32 {
    let v = of(w.aux[i]);
    if w.mat[i] == VOLATILE_VAPOUR { w.gd[i].max(0.0) * MOL_PER_GD } else { v.rho / v.molar }
}

/// Moles of metal k a cell of it holds; of its oxide, about half that.
fn metal_mol(k: usize) -> f32 {
    METALS[k].rho / METAL_BOIL[k].2
}

fn oxide_cell_mol(k: usize) -> f32 {
    0.55 * metal_mol(k)
}

/// Moles of gas m in cell j: as a cell of it, or in the air's mix.
fn gas_mol(w: &World, j: usize, m: Mat) -> f32 {
    if w.mat[j] == m {
        return w.gd[j].max(0.0) * MOL_PER_GD;
    }
    if w.mat[j] != EMPTY {
        return 0.0;
    }
    match gases::of(m, 0) {
        Some(g @ Gas::S(_)) => gases::mol(w, j, g),
        _ => 0.0,
    }
}

fn take_gas(w: &mut World, j: usize, m: Mat, mol: f32) {
    if w.mat[j] == m {
        w.gd[j] -= mol / MOL_PER_GD;
        if w.gd[j] <= 1e-3 {
            w.clear_cell(j);
        }
        w.mark(j);
    } else if let Some(g @ Gas::S(_)) = gases::of(m, 0) {
        gases::take(w, j, g, mol / MOL_PER_GD);
    }
}

/// The vapour of compound `idx`, `mol` moles of it, into cell c (open, or
/// the same vapour).
fn put_vapour(w: &mut World, c: usize, idx: u16, mol: f32, t: f32) {
    if w.mat[c] == VOLATILE_VAPOUR && w.aux[c] == idx {
        let before = w.gd[c].max(0.0);
        let add = mol / MOL_PER_GD;
        w.t[c] = (w.t[c] * before + t * add) / (before + add).max(1e-9);
        w.gd[c] = before + add;
    } else {
        w.set_aux(c, VOLATILE_VAPOUR, t, idx);
        w.gd[c] = (mol / MOL_PER_GD).max(1e-3);
    }
    w.pr[c] = w.gd[c] * w.t[c].max(1.0) / w.settings.ambient.max(1.0);
    w.mark(c);
}

const N4: [(i32, i32); 4] = [(1, 0), (-1, 0), (0, 1), (0, -1)];
const N8: [(i32, i32); 8] = [(1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (-1, 1), (1, -1), (-1, -1)];

/// A cell of the family this step: see the module's notes. True if it
/// did (or is about to do) something.
pub fn react(w: &mut World, i: usize, dh: f32) -> bool {
    let dt = dh / w.settings.heat_speed.max(1.0) * 4.0;
    let v = *of(w.aux[i]);
    let k = metal_k(&v);
    let (x, y) = (i % w.w, i / w.w);
    let t = w.t[i];
    // ---- Nickel carbonyl, hot: nickel and carbon monoxide ----
    if v.lig == Lig::Co {
        let hot_by = N4.iter().filter_map(|&(dx, dy)| w.nb(x, y, dx, dy)).any(|j| w.t[j] > 450.0 && mat::get(w.mat[j]).kind != Kind::Gas && w.mat[j] != EMPTY);
        if t < 450.0 && !hot_by {
            return false;
        }
        w.mark(i);
        if !w.rng.chance((2.0 * dt).min(1.0)) {
            return true;
        }
        let mol = cell_mol(w, i);
        let tn = t.max(450.0);
        if w.rng.chance((mol * v.per / metal_mol(k)).min(1.0)) {
            w.set(i, metal_solid(k), tn);
            salts::put_gas(w, i, false, CO, v.x * mol, tn);
        } else {
            w.clear_cell(i);
            salts::put_gas(w, i, true, CO, v.x * mol, tn);
        }
        return true;
    }
    let (dx, dy) = N4[w.rng.below(4)];
    let Some(j) = w.nb(x, y, dx, dy) else { return false };
    let mj = w.mat[j];
    if v.lig != Lig::Cl {
        return false;
    }
    // ---- A chloride and water: the oxide and hydrochloric acid (iron's
    // and aluminium's dissolve, as their salts) ----
    let water_j = mj == WATER || crate::solution::ions_at(w, j).is_some();
    if water_j {
        return hydrolyse(w, i, j, &v, k, dt);
    }
    // ---- Molten magnesium, sodium...: the metal (Kroll, Hunter) ----
    if let Some(kr) = mat::metal_or_powder(mj)
        && kr != k
        && mat::get(mj).kind != Kind::Gas
        && w.t[i].max(w.t[j]) > 900.0
        && reactivity(kr).series >= 7.6
        && reactivity(kr).series > reactivity(k).series + 1.0
    {
        return reduce(w, i, j, &v, k, kr, dt);
    }
    // ---- Hydrogen, white hot: silicon, germanium, the refractory metals
    // (SiCl₄ + 2 H₂ → Si + 4 HCl) ----
    if w.t[i].max(w.t[j]) > 1300.0 && matches!(v.metal, "Si" | "Ge" | "W" | "Mo" | "Ta" | "Nb" | "V") {
        let h = gas_mol(w, j, HYDROGEN);
        if h > 0.0 {
            w.mark(i);
            if !w.rng.chance((1.0 * dt).min(1.0)) {
                return true;
            }
            let mol = cell_mol(w, i);
            let need = v.x / 2.0 * mol;
            let got = h.min(need);
            take_gas(w, j, HYDROGEN, got);
            if !w.rng.chance(got / need.max(1e-9)) {
                return true;
            }
            let tn = w.t[i];
            if w.rng.chance((mol * v.per / metal_mol(k)).min(1.0)) {
                w.set(i, metal_at(k, tn), tn);
                salts::put_gas(w, i, false, HCL_GAS, v.x * mol, tn);
            } else {
                w.clear_cell(i);
                salts::put_gas(w, i, true, HCL_GAS, v.x * mol, tn);
            }
            return true;
        }
    }
    false
}

fn metal_at(k: usize, t: f32) -> Mat {
    if t >= METALS[k].melt { metal_molten(k) } else { metal_solid(k) }
}

/// Chloride cell i in water (or a solution) j.
fn hydrolyse(w: &mut World, i: usize, j: usize, v: &Vol, k: usize, dt: f32) -> bool {
    let hcl = Pair::new(salts::Cat::H, an::CHLORIDE);
    let salt = match v.metal {
        "Fe" => Some(Pair::new(salts::Cat::M(k, true), an::CHLORIDE)),
        "Al" => Some(Pair::metal(k, an::CHLORIDE)),
        _ => None,
    };
    let into = salt.unwrap_or(hcl);
    let had = match crate::solution::ions_at(w, j) {
        Some((q, n)) if q == into => n,
        None if w.mat[j] == WATER => 0.0,
        _ => return false,
    };
    w.mark(i);
    if !w.rng.chance((3.0 * dt).min(1.0)) {
        return true;
    }
    let mol = cell_mol(w, i);
    // (A cell of the liquid is thousands of moles, far more than the water
    // beside it takes at once: a bite of it, by chance.)
    let cap = salts::saturated(into, w.t[j]).max(1.0) * 1.5;
    let eq_all = v.x * mol / 1000.0;
    let bite = ((cap - had).max(0.0) / eq_all).min(1.0);
    if bite <= 1e-4 {
        return false;
    }
    let eq = eq_all * bite;
    crate::solution::write(w, j, into, had + eq);
    // (Fuming, hot: ~70 kJ a mole of the acid.)
    w.t[j] += 70e3 * eq * 1000.0 * VOL / w.cap(j).max(1e-9);
    if !w.rng.chance(bite) {
        return true;
    }
    let t = w.t[i];
    if salt.is_none() && w.rng.chance((mol * v.per / oxide_cell_mol(k)).min(1.0)) {
        let (om, oa) = crate::ore::oxide_of(k);
        w.set_aux(i, om, t, oa);
    } else {
        w.clear_cell(i);
    }
    true
}

/// Chloride cell i on metal j (kr, more reactive): Kroll, Hunter.
fn reduce(w: &mut World, i: usize, j: usize, v: &Vol, k: usize, kr: usize, dt: f32) -> bool {
    w.mark(i);
    if !w.rng.chance((2.0 * dt).min(1.0)) {
        return true;
    }
    let mol = cell_mol(w, i);
    let valence = reactivity(kr).valence.max(1.0);
    let need = v.x * mol / valence;
    if !crate::acid::enough(w, j, kr, need) {
        return true;
    }
    crate::acid::take_metal(w, j, kr, need);
    // (~120 kJ a chlorine: it runs hot.)
    let q = 120e3 * v.x * mol * VOL;
    let c = w.cap(i) + w.cap(j);
    let tn = ((w.t[i] * w.cap(i) + w.t[j] * w.cap(j) + q) / c.max(1e-9)).min(2500.0);
    let salt = Pair::metal(kr, an::CHLORIDE);
    let salt_cells = need / salts::cat_mol_per_cell(salt);
    let metal_cells = mol * v.per / metal_mol(k);
    if w.fuel[j] <= 1e-3 {
        // (The reducer used up: its room for the salt.)
        let (sm, sa) = salts::crystal_mat(salt);
        if w.rng.chance(salt_cells.min(1.0)) {
            w.set_aux(j, sm, tn, sa);
        } else {
            w.clear_cell(j);
        }
        if w.rng.chance(metal_cells.min(1.0)) {
            w.set(i, metal_at(k, tn), tn);
        } else {
            w.clear_cell(i);
        }
    } else {
        w.t[j] = tn;
        let r = w.rng.f32();
        if r < metal_cells {
            w.set(i, metal_at(k, tn), tn);
        } else if r < metal_cells + salt_cells {
            let (sm, sa) = salts::crystal_mat(salt);
            w.set_aux(i, sm, tn, sa);
        } else {
            w.clear_cell(i);
        }
    }
    true
}

/// Chlorine (a gas cell gi of it, or the chlorine in the air's mix there)
/// on cell j: a metal with a volatile chloride, hot; or its oxide (sand,
/// for silicon), hotter, with carbon beside it. The chloride's vapour
/// where the chlorine was. True if it did (or will).
pub fn chlorinate(w: &mut World, gi: usize, j: usize, dt: f32) -> bool {
    let mj = w.mat[j];
    let (k, oxide) = if let Some(k) = mat::metal_or_powder(mj).filter(|_| mat::get(mj).kind != Kind::Gas) {
        (k, false)
    } else if mj == OXIDE {
        (crate::solution::metal_of(w.aux[j]), true)
    } else if mj == SAND {
        (salts::metal_index("Si"), true)
    } else {
        return false;
    };
    // (Iron, aluminium: as before, their chloride crystals.)
    if matches!(METALS[k].symbol, "Fe" | "Al") {
        return false;
    }
    let Some(idx) = chloride_of(k) else { return false };
    let v = *of(idx);
    let hot = w.t[j].max(w.t[gi]);
    let carbon = |w: &World, c: usize| {
        let (cx, cy) = (c % w.w, c / w.w);
        N8.iter().filter_map(|&(dx, dy)| w.nb(cx, cy, dx, dy)).find(|&q| matches!(w.mat[q], CHARCOAL | COKE | COAL))
    };
    let coal = if oxide { carbon(w, j).or_else(|| carbon(w, gi)) } else { None };
    if (oxide && (hot < 1000.0 || coal.is_none())) || (!oxide && hot < 600.0) {
        return false;
    }
    let cl = gas_mol(w, gi, CHLORINE);
    if cl <= 0.0 {
        return false;
    }
    w.mark(gi);
    if !w.rng.chance((1.0 * dt).min(1.0)) {
        return true;
    }
    // Cl₂ moles → formulas of the chloride, metal and oxygen they take.
    let formulas = cl * 2.0 / v.x;
    let metal = formulas * v.per;
    let t = hot;
    if oxide {
        w.fuel[j] -= metal / oxide_cell_mol(k);
        let o = metal * crate::ore::oxygen_per_atom(k);
        if let Some(c) = coal {
            // (Carbon to carbon monoxide: 120 000 moles a cell of it.)
            w.fuel[c] -= o / 120_000.0;
            if w.fuel[c] <= 1e-3 {
                w.clear_cell(c);
            }
            w.mark(c);
        }
        take_gas(w, gi, CHLORINE, cl);
        put_vapour(w, gi, idx, formulas, t);
        salts::put_gas(w, gi, false, CO, o, t);
        if w.fuel[j] <= 1e-3 {
            w.clear_cell(j);
        }
        w.mark(j);
    } else {
        if !crate::acid::enough(w, j, k, metal) {
            return true;
        }
        crate::acid::take_metal(w, j, k, metal);
        // (The heat of it, ~150 kJ a chlorine, into the metal.)
        let q = 150e3 * 2.0 * cl * VOL;
        w.t[j] += q / w.cap(j).max(1e-9);
        if w.fuel[j] <= 1e-3 {
            w.clear_cell(j);
        }
        take_gas(w, gi, CHLORINE, cl);
        put_vapour(w, gi, idx, formulas, t);
    }
    true
}

/// Metal cell i (osmium, selenium, arsenic), hot, in air: its volatile
/// oxide comes off it (Os + 2 O₂ → OsO₄, above ~400 °C; selenium burns
/// with a blue flame, arsenic to white arsenic, smelling of garlic).
pub fn burns(m: Mat) -> bool {
    mat::metal_or_powder(m).is_some_and(|k| mat::get(m).kind != Kind::Gas && oxide_of(k).is_some())
}

pub fn burn(w: &mut World, i: usize, dh: f32) -> bool {
    let Some(k) = mat::metal_or_powder(w.mat[i]) else { return false };
    let Some(idx) = oxide_of(k) else { return false };
    let v = *of(idx);
    let start = match v.metal {
        "Os" => 670.0,
        "Se" => 520.0,
        _ => 650.0,
    };
    if w.t[i] < start {
        return false;
    }
    let (x, y) = (i % w.w, i / w.w);
    let (dx, dy) = N4[w.rng.below(4)];
    let Some(j) = w.nb(x, y, dx, dy) else { return true };
    let o2 = oxygen_at(w, j);
    w.mark(i);
    if o2 <= 0.0 {
        return true;
    }
    let dt = dh / w.settings.heat_speed.max(1.0) * 4.0;
    if !w.rng.chance((2.0 * dt).min(1.0)) {
        return true;
    }
    let got = o2;
    let formulas = got * 2.0 / v.x;
    let metal = formulas * v.per;
    take_oxygen(w, j, got);
    let t = w.t[i];
    crate::acid::take_metal(w, i, k, metal);
    if w.fuel[i] <= 1e-3 {
        w.clear_cell(i);
    }
    // (Its heat, ~100 kJ an oxygen atom, into the metal.)
    let q = 100e3 * 2.0 * got * VOL;
    if w.mat[i] != EMPTY {
        w.t[i] += q / w.cap(i).max(1e-9);
    }
    // The vapour: where the air was, or the next open cell.
    let spot = if w.mat[j] == EMPTY {
        Some(j)
    } else {
        N4.iter().filter_map(|&(dx, dy)| w.nb(x, y, dx, dy)).find(|&c| w.mat[c] == EMPTY || (w.mat[c] == VOLATILE_VAPOUR && w.aux[c] == idx)).or((w.mat[i] == EMPTY).then_some(i))
    };
    if let Some(c) = spot {
        put_vapour(w, c, idx, formulas, t);
    }
    true
}

/// Nickel (in anything: an alloy, an ore's metal) with carbon monoxide
/// beside it, just warm: nickel carbonyl (Ni + 4 CO → Ni(CO)₄), its vapour
/// where the gas was. Too hot (past ~130 °C) it doesn't form.
pub fn mond(w: &mut World, gi: usize, j: usize, dt: f32) -> bool {
    let ni = salts::metal_index("Ni");
    let has = mat::metal_or_powder(w.mat[j]) == Some(ni) && mat::get(w.mat[j]).kind != Kind::Gas;
    let in_alloy = mat::is_alloy(w.mat[j]) && crate::chem::fractions(w, j)[ni] > 0.01;
    if !(has || in_alloy) {
        return false;
    }
    let t = w.t[j].max(w.t[gi]);
    if !(315.0..=400.0).contains(&t) {
        return false;
    }
    let co = gas_mol(w, gi, CO);
    if co <= 0.0 {
        return false;
    }
    w.mark(gi);
    if !w.rng.chance((1.0 * dt).min(1.0)) {
        return true;
    }
    let idx = index("Ni(CO)₄");
    let formulas = co / 4.0;
    if !crate::acid::enough(w, j, ni, formulas) {
        return true;
    }
    crate::acid::take_metal(w, j, ni, formulas);
    if w.fuel[j] <= 1e-3 {
        w.clear_cell(j);
    }
    take_gas(w, gi, CO, co);
    put_vapour(w, gi, idx, formulas, t);
    true
}
