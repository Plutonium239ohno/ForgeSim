//! Metal salts: which exist, how well they dissolve, what heat does to
//! them, and how many moles a cell of them holds.
//!
//! Solubilities are grams of the (anhydrous) salt in 100 g of water at
//! 20 °C and 100 °C (handbook values, rounded; copper sulfate's are of the
//! blue pentahydrate it crystallises as), so a cell of water holds
//! `s / (100 ρ)` cells of crystal (ρ in g/cm³), linear in between. A few go
//! the other way (lithium sulfate, gypsum: less hot).
//!
//! Heated, the crystals of most nitrates break down to the metal's oxide
//! and brown nitrogen dioxide (silver's to silver itself); sulfates, far
//! hotter, to the oxide and sulfur trioxide; gold and platinum chlorides
//! give back the metal and chlorine. Some lose their water of
//! crystallisation first and change colour: blue copper sulfate goes
//! white, pink cobalt chloride blue, green nickel chloride yellow.

use crate::mat::{METALS, METAL_BOIL};
use crate::solution::{ATE, CHLORIDE, NITRATE, SULFATE};

/// What a salt's crystals leave when heat breaks them down.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Leaves {
    Oxide,
    Metal,
}

#[derive(Clone, Copy, Debug)]
pub struct Salt {
    /// Solubility (g / 100 g water) at 20 and 100 °C.
    pub s20: f32,
    pub s100: f32,
    /// Crystal density (g/cm³).
    pub rho: f32,
    /// Breaks down above (K), leaving.
    pub breaks: Option<(f32, Leaves)>,
    /// Loses its water above (K), turning this colour.
    pub dries: Option<(f32, [u8; 3])>,
    /// Colour dissolved (strong) and as crystals.
    pub sol: [u8; 3],
    pub crystal: [u8; 3],
}

const WHITE: [u8; 3] = [236, 236, 232];
const CLEAR: [u8; 3] = [205, 212, 220];

const fn s(s20: f32, s100: f32, rho: f32, sol: [u8; 3], crystal: [u8; 3]) -> Salt {
    Salt { s20, s100, rho, breaks: None, dries: None, sol, crystal }
}

const fn breaks(mut x: Salt, t: f32, l: Leaves) -> Salt {
    x.breaks = Some((t, l));
    x
}

const fn dries(mut x: Salt, t: f32, c: [u8; 3]) -> Salt {
    x.dries = Some((t, c));
    x
}

use Leaves::{Metal, Oxide};

/// Metal k's salt of an acid, if there is such a thing.
pub fn info(k: usize, anion: u16) -> Option<Salt> {
    let sym = METALS[k].symbol;
    Some(match anion {
        SULFATE => match sym {
            "Cu" => dries(breaks(s(32.0, 203.0, 2.29, [30, 105, 240], [40, 110, 225]), 923.0, Oxide), 420.0, WHITE),
            "Fe" => breaks(s(26.0, 43.0, 1.90, [150, 185, 110], [150, 200, 140]), 953.0, Oxide),
            "Zn" => breaks(s(54.0, 61.0, 3.54, CLEAR, WHITE), 953.0, Oxide),
            "Ni" => breaks(s(44.0, 77.0, 4.01, [70, 180, 110], [60, 170, 110]), 1121.0, Oxide),
            "Co" => breaks(s(36.0, 39.0, 3.71, [215, 90, 135], [200, 70, 110]), 1008.0, Oxide),
            "Mg" => breaks(s(34.0, 50.0, 2.66, CLEAR, WHITE), 1397.0, Oxide),
            "Al" => breaks(s(36.0, 89.0, 2.67, CLEAR, WHITE), 1043.0, Oxide),
            "Mn" => breaks(s(63.0, 35.0, 3.25, [230, 170, 180], [235, 190, 200]), 1123.0, Oxide),
            "Cr" => breaks(s(64.0, 64.0, 3.10, [90, 140, 110], [110, 60, 140]), 973.0, Oxide),
            "Cd" => breaks(s(77.0, 61.0, 4.69, CLEAR, WHITE), 1273.0, Oxide),
            "Sn" => breaks(s(33.0, 33.0, 4.15, CLEAR, WHITE), 651.0, Oxide),
            "Na" => s(19.5, 42.5, 2.66, CLEAR, WHITE),
            "K" => s(11.1, 24.1, 2.66, CLEAR, WHITE),
            "Li" => s(34.8, 29.2, 2.22, CLEAR, WHITE),
            // Gypsum.
            "Ca" => s(0.24, 0.16, 2.32, CLEAR, WHITE),
            "Ag" => breaks(s(0.79, 1.33, 5.45, CLEAR, WHITE), 1358.0, Metal),
            "Pb" => breaks(s(0.0044, 0.0056, 6.29, CLEAR, WHITE), 1273.0, Oxide),
            _ => return None,
        },
        CHLORIDE => match sym {
            "Cu" => dries(s(73.0, 108.0, 2.51, [40, 160, 140], [50, 150, 140]), 373.0, [150, 95, 50]),
            "Fe" => s(64.0, 95.0, 3.16, [150, 185, 110], [160, 200, 140]),
            "Zn" => s(395.0, 614.0, 2.91, CLEAR, WHITE),
            "Ni" => dries(s(64.0, 88.0, 3.55, [70, 180, 110], [60, 170, 100]), 413.0, [215, 195, 95]),
            "Co" => dries(s(53.0, 105.0, 3.36, [215, 90, 135], [200, 60, 110]), 393.0, [50, 80, 205]),
            "Mg" => s(55.0, 73.0, 2.32, CLEAR, WHITE),
            "Al" => s(46.0, 49.0, 2.48, CLEAR, WHITE),
            "Mn" => s(74.0, 124.0, 2.98, [230, 170, 180], [235, 185, 195]),
            "Cr" => s(58.5, 58.5, 2.87, [90, 150, 100], [120, 80, 150]),
            "Cd" => s(135.0, 147.0, 4.05, CLEAR, WHITE),
            "Sn" => s(84.0, 120.0, 3.95, CLEAR, WHITE),
            "K" => s(34.2, 56.3, 1.98, CLEAR, WHITE),
            "Li" => s(83.0, 128.0, 2.07, CLEAR, WHITE),
            "Ca" => s(74.5, 159.0, 2.15, CLEAR, WHITE),
            // Insoluble: white curds.
            "Ag" => s(0.00019, 0.0021, 5.56, CLEAR, WHITE),
            // Barely; three times more hot.
            "Pb" => s(0.99, 3.2, 5.85, CLEAR, WHITE),
            "Au" => breaks(s(68.0, 68.0, 4.70, [230, 190, 60], [190, 90, 40]), 527.0, Metal),
            // (Chloroplatinic acid, what aqua regia makes of it.)
            "Pt" => breaks(s(140.0, 140.0, 2.43, [220, 160, 50], [200, 130, 40]), 773.0, Metal),
            "Pd" => breaks(s(40.0, 40.0, 4.00, [190, 130, 70], [150, 90, 50]), 952.0, Metal),
            // (Sodium's is common salt: Salt and Salt water.)
            _ => return None,
        },
        NITRATE => match sym {
            "Cu" => breaks(s(125.0, 247.0, 2.32, [40, 110, 235], [40, 100, 220]), 443.0, Oxide),
            "Fe" => breaks(s(82.0, 150.0, 1.68, [200, 160, 90], [210, 190, 200]), 398.0, Oxide),
            "Zn" => breaks(s(120.0, 200.0, 2.07, CLEAR, WHITE), 573.0, Oxide),
            "Ni" => breaks(s(94.0, 160.0, 2.05, [70, 180, 110], [60, 170, 100]), 573.0, Oxide),
            "Co" => breaks(s(97.0, 217.0, 2.49, [215, 90, 135], [200, 60, 100]), 473.0, Oxide),
            "Mg" => breaks(s(70.0, 91.0, 2.30, CLEAR, WHITE), 603.0, Oxide),
            "Al" => breaks(s(74.0, 160.0, 1.72, CLEAR, WHITE), 423.0, Oxide),
            "Mn" => breaks(s(118.0, 200.0, 2.13, [230, 170, 180], [235, 190, 200]), 473.0, Oxide),
            "Cr" => breaks(s(81.0, 150.0, 1.85, [110, 80, 150], [110, 60, 140]), 373.0, Oxide),
            "Cd" => breaks(s(150.0, 250.0, 2.45, CLEAR, WHITE), 633.0, Oxide),
            "Li" => breaks(s(70.0, 200.0, 2.38, CLEAR, WHITE), 873.0, Oxide),
            "Ca" => breaks(s(129.0, 363.0, 2.50, CLEAR, WHITE), 773.0, Oxide),
            "Pb" => breaks(s(54.0, 127.0, 4.53, CLEAR, WHITE), 743.0, Oxide),
            "Ag" => breaks(s(216.0, 733.0, 4.35, CLEAR, WHITE), 713.0, Metal),
            // Saltpetres: they melt rather than break (to nitrite, here
            // not followed).
            "Na" => s(87.6, 180.0, 2.26, CLEAR, WHITE),
            "K" => s(31.6, 246.0, 2.11, CLEAR, WHITE),
            _ => return None,
        },
        ATE => match sym {
            "Al" | "Zn" => s(40.0, 60.0, 2.0, CLEAR, WHITE),
            _ => return None,
        },
        _ => return None,
    })
}

/// Metals that have at least one salt (for the palette), in table order.
pub fn metals() -> Vec<usize> {
    (0..METALS.len()).filter(|&k| [SULFATE, CHLORIDE, NITRATE].iter().any(|&a| info(k, a).is_some())).collect()
}

/// Cells of crystal a cell of water holds at temperature t.
pub fn saturated(k: usize, anion: u16, t: f32) -> f32 {
    let Some(x) = info(k, anion) else { return 0.4 };
    let h = ((t - 293.0) / 80.0).clamp(0.0, 1.0);
    (x.s20 + (x.s100 - x.s20) * h) / (100.0 * x.rho)
}

fn valence(k: usize) -> u32 {
    crate::acid::reactivity(k).valence as u32
}

fn gcd(a: u32, b: u32) -> u32 {
    if b == 0 { a } else { gcd(b, a % b) }
}

/// Charge of the acid's part (sulfate 2, the rest 1).
fn charge(anion: u16) -> u32 {
    if anion == SULFATE { 2 } else { 1 }
}

/// Metal atoms, and acid parts, in one formula of the salt (Al₂(SO₄)₃:
/// 2 and 3).
pub fn formula(k: usize, anion: u16) -> (f32, f32) {
    let (v, c) = (valence(k), charge(anion));
    let l = v / gcd(v, c) * c;
    ((l / v) as f32, (l / c) as f32)
}

/// Molar mass of a formula of the salt (kg/mol).
pub fn molar(k: usize, anion: u16) -> f32 {
    let m = METAL_BOIL[k].2;
    if anion == ATE {
        // NaAl(OH)₄, Na₂Zn(OH)₄.
        return m + if METALS[k].symbol == "Al" { 0.091 } else { 0.114 };
    }
    let (nm, na) = formula(k, anion);
    let part = match anion {
        SULFATE => 0.09606,
        CHLORIDE => 0.03545,
        _ => 0.06201,
    };
    // (Copper sulfate's figures are of the pentahydrate.)
    let water = if anion == SULFATE && METALS[k].symbol == "Cu" { 5.0 * 0.018 } else { 0.0 };
    nm * m + na * part + water
}

/// Moles of the metal in a cell (a m³) of the salt's crystals.
pub fn metal_mol_per_cell(k: usize, anion: u16) -> f32 {
    let rho = info(k, anion).map_or(2.5, |x| x.rho) * 1000.0;
    rho / molar(k, anion) * formula(k, anion).0
}

/// Equivalents (moles of charge) of the metal in a cell of crystal.
pub fn eq_per_cell(k: usize, anion: u16) -> f32 {
    metal_mol_per_cell(k, anion) * valence(k) as f32
}

use crate::mat::{self, Mat, CHLORINE, EMPTY, HEMATITE, NO2, SO2};
use crate::solution::{anion_of, metal_of, DRY};
use crate::world::World;

const N4: [(i32, i32); 4] = [(1, 0), (-1, 0), (0, 1), (0, -1)];

/// Metal salt crystal cell i, hot: dries (changing colour), or breaks
/// down: to the oxide (or metal) and gas, by the mole. True if it did
/// either (or is waiting to).
pub fn heat(w: &mut World, i: usize, dh: f32) -> bool {
    let aux = w.aux[i];
    let (k, anion) = (metal_of(aux), anion_of(aux));
    let Some(x) = info(k, anion) else { return false };
    let t = w.t[i];
    let dt = dh / w.settings.heat_speed.max(1.0);
    if let Some((td, _)) = x.dries
        && aux & DRY == 0
        && t > td
    {
        w.mark(i);
        if w.rng.chance((1.0 * dt).min(1.0)) {
            w.aux[i] |= DRY;
            // (The water goes off as steam: it takes some heat.)
            w.t[i] -= 20.0;
        }
        return true;
    }
    let Some((tb, leaves)) = x.breaks else { return false };
    if t < tb {
        return false;
    }
    w.mark(i);
    if !w.rng.chance((0.8 * dt).min(1.0)) {
        return true;
    }
    // The metal in it, and how much of a cell of what's left that makes:
    // most of a cell of crystals goes off as gas.
    let mol = w.fuel[i].max(0.0) * metal_mol_per_cell(k, anion);
    let (to, to_aux, per_cell) = match leaves {
        Leaves::Metal => {
            let m = if t >= METALS[k].melt { mat::metal_molten(k) } else { mat::metal_solid(k) };
            (m, 0, METALS[k].rho / METAL_BOIL[k].2)
        }
        Leaves::Oxide => {
            // (Iron's nitrate and sulfate leave rust, Fe₂O₃.)
            let (m, a) = if METALS[k].symbol == "Fe" { (HEMATITE, 0) } else { crate::ore::oxide_of(k) };
            // An oxide holds roughly half a cell of its metal's atoms.
            (m, a, 0.55 * METALS[k].rho / METAL_BOIL[k].2)
        }
    };
    let gas: Mat = match anion {
        NITRATE => NO2,
        SULFATE => SO2,
        _ => CHLORINE,
    };
    if w.rng.chance((mol / per_cell).min(1.0)) {
        w.set_aux(i, to, t, to_aux);
        // The gas into an open cell beside it.
        let (x0, y0) = (i % w.w, i / w.w);
        let start = w.rng.below(4);
        for n in 0..4 {
            let (dx, dy) = N4[(start + n) % 4];
            if let Some(j) = w.nb(x0, y0, dx, dy)
                && w.mat[j] == EMPTY
            {
                put_gas(w, j, gas, anion, t);
                break;
            }
        }
    } else {
        put_gas(w, i, gas, anion, t);
    }
    true
}

/// A cell of the gas a salt gives off, a few atmospheres' worth.
fn put_gas(w: &mut World, j: usize, gas: Mat, anion: u16, t: f32) {
    w.set(j, gas, t);
    if anion == SULFATE {
        // Sulfur trioxide.
        w.aux[j] = 1;
    }
    if w.gd[j] >= 0.0 {
        w.gd[j] *= 3.0;
    }
}
