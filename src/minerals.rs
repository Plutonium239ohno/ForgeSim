//! Ores: rock with a mineral in it, and the crush tool.
//!
//! An ORE cell is gangue (rock) with a mineral through it: which mineral,
//! and how rich (the grade), in its extra. Crushing it frees what's in it:
//! a cell of the mineral's own grains (by chance, as often as the grade:
//! by the mole, nothing made or lost) or of gravel. The grains are what
//! the chemistry works on: a sulfide (galena, cinnabar...) is a salt
//! crystal roasted in air to its oxide; an oxide goes on hot charcoal;
//! carbonates and bauxite dissolve in acid or lye; native metals are the
//! metal's powder; evaporites (halite, sylvite, niter) dissolve in water.
//!
//! The crush tool also turns any solid into its powder (one of its own, or
//! CRUSHED, which remembers what it was) and presses powders back.
//!
//! Extra of an ORE cell: mineral (bits 0-5), grade (6-9: 1/16ths, less
//! one), speckle (10-15, for its look).

use crate::mat::{self, Kind, Mat, CRUSHED, DIAMOND, MAGNETITE, MALACHITE, CALAMINE, CASSITERITE, ORE, STONE, SULFUR, METALS};
use crate::salts::{self, an, Cat, Pair};
use crate::world::World;

/// What crushing frees.
#[derive(Clone, Copy, Debug)]
pub enum Grain {
    /// A salt or oxide: metal (symbol), its higher state, the anion.
    Pair(&'static str, bool, u16),
    /// A native metal.
    Metal(&'static str),
    /// A material of its own.
    Mat(Mat),
}

#[derive(Clone, Copy, Debug)]
pub struct Mineral {
    pub name: &'static str,
    pub formula: &'static str,
    /// The element it's mined for (the picker's chip).
    pub el: &'static str,
    pub grain: Grain,
    /// Its colour in the rock.
    pub color: [u8; 3],
    /// How common (for picking among several, and Random).
    pub common: f32,
}

const fn m(name: &'static str, formula: &'static str, el: &'static str, grain: Grain, color: [u8; 3], common: f32) -> Mineral {
    Mineral { name, formula, el, grain, color, common }
}

use Grain::{Metal as Native, Pair as P};

/// The minerals (in saves by their place here: only ever add at the end).
pub const MINERALS: [Mineral; 58] = [
    m("Native copper", "Cu", "Cu", Native("Cu"), [190, 110, 60], 0.5),
    m("Malachite", "Cu₂CO₃(OH)₂", "Cu", Grain::Mat(MALACHITE), [40, 150, 90], 1.0),
    m("Covellite", "CuS", "Cu", P("Cu", false, an::SULFIDE), [40, 60, 130], 1.0),
    m("Hematite", "Fe₂O₃", "Fe", P("Fe", true, an::OXIDE), [125, 45, 38], 2.0),
    m("Magnetite", "Fe₃O₄", "Fe", Grain::Mat(MAGNETITE), [40, 38, 40], 1.5),
    m("Siderite", "FeCO₃", "Fe", P("Fe", false, an::CARBONATE), [150, 120, 80], 0.6),
    m("Pyrrhotite", "FeS", "Fe", P("Fe", false, an::SULFIDE), [170, 140, 80], 0.5),
    m("Galena", "PbS", "Pb", P("Pb", false, an::SULFIDE), [120, 124, 132], 1.5),
    m("Cerussite", "PbCO₃", "Pb", P("Pb", false, an::CARBONATE), [230, 228, 220], 0.4),
    m("Sphalerite", "ZnS", "Zn", P("Zn", false, an::SULFIDE), [120, 80, 45], 1.5),
    m("Smithsonite", "ZnCO₃", "Zn", Grain::Mat(CALAMINE), [214, 204, 176], 0.5),
    m("Cassiterite", "SnO₂", "Sn", Grain::Mat(CASSITERITE), [92, 62, 44], 1.0),
    m("Cinnabar", "HgS", "Hg", P("Hg", false, an::SULFIDE), [200, 40, 40], 1.0),
    m("Native silver", "Ag", "Ag", Native("Ag"), [205, 205, 210], 0.3),
    m("Acanthite", "Ag₂S", "Ag", P("Ag", false, an::SULFIDE), [50, 50, 55], 0.5),
    m("Native gold", "Au", "Au", Native("Au"), [230, 190, 60], 0.5),
    m("Native platinum", "Pt", "Pt", Native("Pt"), [200, 200, 195], 0.2),
    m("Bauxite", "Al(OH)₃", "Al", P("Al", false, an::HYDROXIDE), [190, 110, 70], 1.5),
    m("Millerite", "NiS", "Ni", P("Ni", false, an::SULFIDE), [200, 180, 90], 0.5),
    m("Jaipurite", "CoS", "Co", P("Co", false, an::SULFIDE), [150, 150, 160], 0.5),
    m("Pyrolusite", "MnO₂", "Mn", P("Mn", false, an::OXIDE), [40, 40, 45], 1.0),
    m("Eskolaite", "Cr₂O₃", "Cr", P("Cr", true, an::OXIDE), [40, 70, 40], 0.5),
    m("Rutile", "TiO₂", "Ti", P("Ti", false, an::OXIDE), [130, 60, 40], 0.8),
    m("Tungstite", "WO₃", "W", P("W", false, an::OXIDE), [200, 190, 60], 0.4),
    m("Molybdenite", "MoS₂", "Mo", P("Mo", false, an::SULFIDE), [100, 105, 115], 0.5),
    m("Stibnite", "Sb₂S₃", "Sb", P("Sb", false, an::SULFIDE), [90, 95, 105], 0.6),
    m("Native bismuth", "Bi", "Bi", Native("Bi"), [210, 190, 200], 0.3),
    m("Greenockite", "CdS", "Cd", P("Cd", false, an::SULFIDE), [230, 180, 30], 0.2),
    m("Magnesite", "MgCO₃", "Mg", P("Mg", false, an::CARBONATE), [240, 238, 230], 0.8),
    m("Halite", "NaCl", "Na", P("Na", false, an::CHLORIDE), [240, 225, 225], 1.0),
    m("Sylvite", "KCl", "K", P("K", false, an::CHLORIDE), [230, 195, 195], 0.6),
    m("Gypsum", "CaSO₄·2H₂O", "Ca", P("Ca", false, an::SULFATE), [235, 232, 225], 1.0),
    m("Niter", "KNO₃", "K", P("K", false, an::NITRATE), [242, 242, 242], 0.3),
    m("Native sulfur", "S", "S", Grain::Mat(SULFUR), [232, 212, 60], 0.6),
    m("Diamond", "C", "C", Grain::Mat(DIAMOND), [220, 240, 250], 0.1),
    // (Added when materials became two bytes.)
    m("Quartz", "SiO₂", "Si", Grain::Mat(mat::SAND), [230, 226, 218], 1.0),
    m("Argutite", "GeO₂", "Ge", P("Ge", false, an::OXIDE), [214, 210, 200], 0.1),
    m("Orpiment", "As₂S₃", "As", P("As", false, an::SULFIDE), [230, 190, 40], 0.5),
    m("Native selenium", "Se", "Se", Native("Se"), [90, 84, 88], 0.1),
    m("Native tellurium", "Te", "Te", Native("Te"), [160, 160, 170], 0.1),
    m("Native palladium", "Pd", "Pd", Native("Pd"), [208, 206, 198], 0.1),
    m("Native rhodium", "Rh", "Rh", Native("Rh"), [222, 220, 216], 0.05),
    m("Native ruthenium", "Ru", "Ru", Native("Ru"), [192, 194, 198], 0.05),
    m("Native osmium", "Os", "Os", Native("Os"), [176, 186, 204], 0.05),
    m("Native iridium", "Ir", "Ir", Native("Ir"), [210, 212, 214], 0.05),
    m("Zircon", "ZrSiO₄", "Zr", P("Zr", false, an::OXIDE), [170, 100, 60], 0.6),
    m("Hafnon", "HfSiO₄", "Hf", P("Hf", false, an::OXIDE), [180, 150, 110], 0.05),
    m("Columbite", "(Fe,Mn)Nb₂O₆", "Nb", P("Nb", false, an::OXIDE), [40, 36, 36], 0.3),
    m("Tantalite", "(Fe,Mn)Ta₂O₆", "Ta", P("Ta", false, an::OXIDE), [50, 40, 36], 0.2),
    m("Shcherbinaite", "V₂O₅", "V", P("V", false, an::OXIDE), [190, 140, 50], 0.2),
    m("Zabuyelite", "Li₂CO₃", "Li", P("Li", false, an::CARBONATE), [240, 238, 236], 0.2),
    m("Bromellite", "BeO", "Be", P("Be", false, an::OXIDE), [236, 236, 236], 0.1),
    m("Barite", "BaSO₄", "Ba", P("Ba", false, an::SULFATE), [230, 222, 210], 0.8),
    m("Celestine", "SrSO₄", "Sr", P("Sr", false, an::SULFATE), [200, 214, 235], 0.4),
    m("Pollucite", "Cs₂O·Al₂O₃·4SiO₂", "Cs", P("Cs", false, an::OXIDE), [226, 226, 230], 0.1),
    m("Lanthanite", "La₂(CO₃)₃·8H₂O", "La", P("La", false, an::CARBONATE), [236, 232, 226], 0.3),
    m("Bastnäsite", "(Ce,La)CO₃F", "Ce", P("Ce", false, an::CARBONATE), [200, 160, 100], 0.5),
    m("Lanthanite-(Nd)", "Nd₂(CO₃)₃·8H₂O", "Nd", P("Nd", false, an::CARBONATE), [214, 180, 214], 0.2),
];

/// The elements, in the picker's order.
pub fn elements() -> Vec<&'static str> {
    let mut v: Vec<&'static str> = Vec::new();
    for x in MINERALS {
        if !v.contains(&x.el) {
            v.push(x.el);
        }
    }
    v
}

/// The minerals of element `el`.
pub fn of_element(el: &str) -> Vec<usize> {
    (0..MINERALS.len()).filter(|&k| MINERALS[k].el == el).collect()
}

/// The gangue's colour.
const ROCK: [u8; 3] = [112, 106, 98];

pub fn mineral_of(aux: u16) -> usize {
    ((aux & 0x3f) as usize).min(MINERALS.len() - 1)
}

/// The grade: the share of the rock that's the mineral.
pub fn grade_of(aux: u16) -> f32 {
    (((aux >> 6) & 0xf) + 1) as f32 / 16.0
}

/// An ORE cell's extra.
pub fn ore_aux(mineral: usize, grade: f32, speckle: u16) -> u16 {
    let g = ((grade * 16.0).round() as u16).clamp(1, 16) - 1;
    (mineral as u16 & 0x3f) | g << 6 | (speckle & 0x3f) << 10
}

/// An ORE cell's mineral picked from those in `mask` (bit k: mineral k),
/// by how common each is.
pub fn pick(mask: u64, r: f32) -> usize {
    let total: f32 = (0..MINERALS.len()).filter(|&k| mask >> k & 1 == 1).map(|k| MINERALS[k].common).sum();
    if total <= 0.0 {
        return 0;
    }
    let mut x = r * total;
    for k in (0..MINERALS.len()).filter(|&k| mask >> k & 1 == 1) {
        x -= MINERALS[k].common;
        if x <= 0.0 {
            return k;
        }
    }
    (0..MINERALS.len()).rev().find(|&k| mask >> k & 1 == 1).unwrap_or(0)
}

fn metal(s: &str) -> usize {
    salts::metal_index(s)
}

/// What a cell of mineral k's grains is: (material, extra).
pub fn grain(k: usize) -> (Mat, u16) {
    match MINERALS[k].grain {
        Grain::Pair(s, high, a) => salts::crystal_mat(Pair::new(Cat::M(metal(s), high), a)),
        Grain::Metal(s) => {
            let km = metal(s);
            if mat::get(mat::metal_solid(km)).kind == Kind::Liquid || METALS[km].melt < 293.0 {
                (mat::metal_molten(km), 0)
            } else {
                match mat::powdered(mat::metal_solid(km)) {
                    Some(p) => (p, 0),
                    None => (CRUSHED, crushed_aux(mat::metal_solid(km), 0)),
                }
            }
        }
        Grain::Mat(m) => (m, 0),
    }
}

/// The density of mineral k (kg/m³).
fn grain_rho(k: usize) -> f32 {
    match MINERALS[k].grain {
        Grain::Pair(s, high, a) => {
            let p = Pair::new(Cat::M(metal(s), high), a);
            match salts::info(p) {
                Some(x) => x.rho * 1000.0,
                None => 5000.0,
            }
        }
        Grain::Metal(s) => METALS[metal(s)].rho,
        Grain::Mat(m) => mat::get(m).rho,
    }
}

pub fn ore_color(aux: u16) -> [u8; 3] {
    let k = mineral_of(aux);
    let g = grade_of(aux);
    let sp = ((aux >> 10) & 0x3f) as f32 / 63.0;
    // Speckled: a cell shows mostly the mineral as often as the grade.
    let f = if sp < g { 0.6 + 0.35 * g } else { 0.03 + 0.12 * g };
    let shade = 0.9 + 0.2 * (((aux >> 12) & 0xf) as f32 / 15.0);
    let c = MINERALS[k].color;
    let mix = |a: u8, b: u8| ((a as f32 * (1.0 - f) + b as f32 * f) * shade).clamp(0.0, 255.0) as u8;
    [mix(ROCK[0], c[0]), mix(ROCK[1], c[1]), mix(ROCK[2], c[2])]
}

pub fn ore_name(aux: u16) -> String {
    let x = MINERALS[mineral_of(aux)];
    format!("{} ore: {} ({}), {:.0} %", element_name(x.el), x.name.to_lowercase(), x.formula, grade_of(aux) * 100.0)
}

pub fn element_name(el: &str) -> &'static str {
    match el {
        "S" => "Sulfur",
        "C" => "Diamond",
        s => METALS.iter().find(|m| m.symbol == s).map(|m| m.name).unwrap_or("Mineral"),
    }
}

pub fn ore_weight(aux: u16) -> f32 {
    let g = grade_of(aux);
    2700.0 * (1.0 - g) + grain_rho(mineral_of(aux)) * g
}

// ---- Crushed ----

/// A CRUSHED cell's extra: what it was (low 9 bits) and that cell's
/// extra's top bits (a metal oxide's metal and state).
pub fn crushed_aux(from: Mat, aux: u16) -> u16 {
    (from & mat::SRC_BITS) | (aux & !mat::SRC_BITS)
}

pub fn crushed_from(aux: u16) -> (Mat, u16) {
    (aux & mat::SRC_BITS, aux & !mat::SRC_BITS)
}

pub fn crushed_color(aux: u16) -> [u8; 3] {
    let (m, _) = crushed_from(aux);
    let c = mat::get(m).color;
    c.map(|v| (v as f32 * 0.85 + 20.0).min(255.0) as u8)
}

pub fn crushed_name(aux: u16) -> String {
    let (m, _) = crushed_from(aux);
    let x = mat::get(m);
    if x.metal.is_some() { format!("{} powder", x.name) } else { format!("Crushed {}", x.name.to_lowercase()) }
}

pub fn crushed_weight(aux: u16) -> f32 {
    mat::get(crushed_from(aux).0).rho * 0.6
}

/// A crushed solid melts as the solid does (molten, it's a liquid: no
/// powder).
pub fn crushed_up(aux: u16) -> Option<mat::Transition> {
    let (m, _) = crushed_from(aux);
    mat::get(m).up
}

/// Solids the crush tool turns to CRUSHED (having no powder of their own).
fn crushable(m: Mat) -> bool {
    let x = mat::get(m);
    x.kind == Kind::Solid && x.device.is_none() && matches!(x.group, mat::Group::Solids | mat::Group::Metals | mat::Group::Ores) && !matches!(m, mat::LIMESTONE | ORE) && !mat::is_alloy(m)
}

/// The crush tool on cell i: ore to its mineral's grains or gravel; a
/// solid to its powder. True if it changed.
pub fn crush(w: &mut World, i: usize) -> bool {
    let m = w.mat[i];
    let t = w.t[i];
    if w.body[i] != 0 {
        return false;
    }
    if m == ORE {
        let aux = w.aux[i];
        let (to, a) = if w.rng.chance(grade_of(aux)) { grain(mineral_of(aux)) } else { (mat::powdered(STONE).unwrap_or(mat::SAND), 0) };
        w.set_aux(i, to, t, a);
        w.fuel[i] = 1.0;
        return true;
    }
    if let Some(p) = mat::powdered(m) {
        w.set(i, p, t);
        return true;
    }
    if crushable(m) {
        let a = crushed_aux(m, w.aux[i]);
        w.set_aux(i, CRUSHED, t, a);
        return true;
    }
    false
}

/// Pressing cell i: a powder back to its solid. True if it changed.
pub fn press(w: &mut World, i: usize) -> bool {
    let m = w.mat[i];
    let t = w.t[i];
    if let Some(s) = mat::unpowdered(m) {
        w.set(i, s, t);
        return true;
    }
    if m == CRUSHED {
        let (s, a) = crushed_from(w.aux[i]);
        w.set_aux(i, s, t, a);
        return true;
    }
    false
}

/// What the Powdered switch paints for material m, if it has no powder of
/// its own: CRUSHED of it.
pub fn powder_of(m: Mat) -> Option<(Mat, u16)> {
    crushable(m).then(|| (CRUSHED, crushed_aux(m, 0)))
}
