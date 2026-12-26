//! Electrolysis and gas reactions.
//!
//! An anode and a cathode in the same liquid (within 1.5 m of each other),
//! on (a switch linked to them, or nothing linked), split it:
//!
//! - water (slowly: pure water hardly conducts), lye, sulfuric acid, a
//!   metal's salt: hydrogen at the cathode, oxygen at the anode (half as
//!   much);
//! - salt water: hydrogen at the cathode, the brine round it turning to
//!   lye; chlorine at the anode (hydrochloric acid: chlorine too);
//! - a salt of a metal below aluminium (copper, nickel, zinc, iron...):
//!   the metal plates onto the cathode, the solution fading;
//! - molten salt: sodium at the cathode, chlorine at the anode.
//!
//! Gases: hydrogen and chlorine, lit (a flame, a spark, heat), flash to
//! hydrogen chloride; chlorine burns sodium to salt and hot metals to
//! their salts; hydrogen chloride dissolves in water into hydrochloric
//! acid, and meets ammonia in a white smoke of ammonium chloride, which
//! heated goes back to the two gases.

use crate::acid::{SALT_MOL, metal_in, reactivity};
use crate::mat::{self, *};
use crate::signals::OFF;
use crate::solution::{self, amount, metal_code, metal_of};
use crate::world::World;

const N4: [(i32, i32); 4] = [(1, 0), (-1, 0), (0, 1), (0, -1)];

/// How far apart an anode and a cathode can be and still work (cells:
/// 1.5 m).
const REACH: i64 = 300;

thread_local! {
    /// The working electrodes this frame (of which world, which frame):
    /// (x, y, is a cathode).
    static ON: std::cell::RefCell<(usize, u64, Vec<(i32, i32, bool)>)> = const { std::cell::RefCell::new((0, u64::MAX, Vec::new())) };
}

/// Is there a working electrode of the other kind within reach of (x, y)?
fn partner(w: &World, x: usize, y: usize, cathode: bool) -> bool {
    ON.with(|on| {
        let mut on = on.borrow_mut();
        let key = (w.mat.as_ptr() as usize, w.frame as u64);
        if (on.0, on.1) != key {
            on.2.clear();
            for (j, &m) in w.mat.iter().enumerate() {
                if (m == ANODE || m == CATHODE) && w.aux[j] & OFF == 0 {
                    on.2.push(((j % w.w) as i32, (j / w.w) as i32, m == CATHODE));
                }
            }
            on.0 = key.0;
            on.1 = key.1;
        }
        let (x, y) = (x as i64, y as i64);
        on.2.iter().any(|&(ex, ey, c)| c != cathode && (ex as i64 - x).pow(2) + (ey as i64 - y).pow(2) <= REACH * REACH)
    })
}

/// Splittings a second at an electrode's face in a good conductor.
const RATE: f32 = 1.5;

/// Electrode cell i, this step.
pub fn electrode(w: &mut World, i: usize, dh: f32) {
    if w.aux[i] & OFF != 0 {
        return;
    }
    let dt = dh / w.settings.heat_speed.max(1.0) * 4.0;
    let (x, y) = (i % w.w, i / w.w);
    let (dx, dy) = N4[w.rng.below(4)];
    let Some(j) = w.nb(x, y, dx, dy) else { return };
    let n = w.mat[j];
    if mat::get(n).kind != Kind::Liquid || w.body[j] != 0 {
        return;
    }
    w.mark(i);
    let cathode = w.mat[i] == CATHODE;
    // How well it conducts, and so how fast.
    let k = match n {
        WATER => 0.03,
        MOLTEN_NACL | SALT_WATER | HCL | SULFURIC | LYE | METAL_SALT_SOL => 1.0,
        SUGAR_WATER => 0.05,
        _ => 0.0,
    };
    // (An anode makes half as much oxygen as the cathode hydrogen.)
    let half = if !cathode && !matches!(n, SALT_WATER | HCL | MOLTEN_NACL) { 0.5 } else { 1.0 };
    if k == 0.0 || !w.rng.chance((RATE * k * half * dt).min(1.0)) {
        return;
    }
    if !partner(w, x, y, cathode) {
        return;
    }
    let t = w.t[j];
    if cathode {
        match n {
            MOLTEN_NACL => {
                w.set(j, metal_molten(OLD_METALS), t);
            }
            SALT_WATER => {
                // Hydrogen off, the salt round it turned to lye (NaOH, a
                // mole for each of salt).
                if w.rng.chance(0.5) {
                    bubble(w, j, HYDROGEN, t);
                } else {
                    let a = amount(SALT_WATER, w.aux[j]);
                    let lye = a * (2160.0 / 0.0584) / 19_000.0;
                    w.set_aux(j, LYE, t, solution::with_amount(LYE, 0, lye.min(1.0)));
                }
            }
            METAL_SALT_SOL if reactivity(metal_of(w.aux[j])).series < 6.8 => {
                // Plated out: the metal (a cell's worth of it from the
                // salt of many cells), the solution left weaker.
                let km = metal_of(w.aux[j]);
                let have = amount(METAL_SALT_SOL, w.aux[j]);
                let per_cell = METALS[km].rho / METAL_BOIL[km].2;
                if w.rng.chance((have * SALT_MOL / per_cell * 8.0).min(1.0)) {
                    w.set(j, metal_solid(km), t);
                } else {
                    solution::set_amount(w, j, have * 0.5);
                }
            }
            _ => bubble(w, j, HYDROGEN, t),
        }
    } else {
        match n {
            MOLTEN_NACL | HCL => bubble(w, j, CHLORINE, t),
            SALT_WATER => {
                if w.rng.chance(0.5) {
                    bubble(w, j, CHLORINE, t);
                } else {
                    let a = amount(SALT_WATER, w.aux[j]);
                    solution::set_amount(w, j, a - 0.03);
                }
            }
            _ => bubble(w, j, OXYGEN, t),
        }
    }
}

/// Liquid cell j gives off gas g: a bubble where it was. (Its cell's
/// worth of liquid stands for the little that's split: what was in it
/// isn't left behind as crystals.)
fn bubble(w: &mut World, j: usize, g: Mat, t: f32) {
    w.set(j, g, t);
    w.mark(j);
}

/// Hydrogen chloride or chlorine made here, from moles of gas a cell
/// holds: at 1 atm, ~41 a m³ (at room temperature).
fn gas_moles(w: &World, i: usize) -> f32 {
    101_325.0 / (8.314 * w.t[i].max(50.0))
}

/// Gas cell i (chlorine, hydrogen chloride, ammonium chloride smoke), this
/// step.
pub fn gas(w: &mut World, i: usize, dh: f32) {
    let m = w.mat[i];
    let (x, y) = (i % w.w, i / w.w);
    let dt = dh / w.settings.heat_speed.max(1.0) * 4.0;
    if m == NH4CL {
        // Heated, back to ammonia and hydrogen chloride.
        if w.t[i] > 610.0 && w.rng.chance((2.0 * dt).min(1.0)) {
            let t = w.t[i] - 40.0;
            let g = if w.rng.chance(0.5) { AMMONIA } else { HCL_GAS };
            w.set(i, g, t);
        }
        return;
    }
    let (dx, dy) = N4[w.rng.below(4)];
    let Some(j) = w.nb(x, y, dx, dy) else { return };
    let n = w.mat[j];
    let (ti, tj) = (w.t[i], w.t[j]);
    match (m, n) {
        (CHLORINE, HYDROGEN) | (CHLORINE, FIRE) | (CHLORINE, SPARK) if n != HYDROGEN || ti.max(tj) > 520.0 => {
            if n != HYDROGEN {
                // Lit: hot enough to set it off with hydrogen beside it.
                w.t[i] = w.t[i].max(600.0);
                w.mark(i);
                return;
            }
            // H₂ + Cl₂ → 2 HCl, 92 kJ a mole of it.
            let q = 92e3 * 2.0 * gas_moles(w, i) * VOL;
            let c = w.cap(i) + w.cap(j);
            let t = (ti + tj) * 0.5 + q / c.max(1e-9);
            let t = t.min(2700.0);
            w.set(i, HCL_GAS, t);
            w.set(j, HCL_GAS, t);
            // (A chain reaction: it lights the chlorine round it, a flame
            // front going through the mixture.)
            for c in [i, j] {
                let (cx, cy) = (c % w.w, c / w.w);
                for (dx, dy) in N4 {
                    if let Some(k) = w.nb(cx, cy, dx, dy)
                        && w.mat[k] == CHLORINE
                    {
                        w.t[k] = w.t[k].max(600.0);
                        w.mark(k);
                    }
                }
            }
        }
        (CHLORINE, _) if metal_in(w, j).is_some() => {
            let k = metal_in(w, j).unwrap_or(0);
            let r = reactivity(k);
            // Sodium (and potassium...) at once, bright; other metals hot,
            // or as powder; copper, iron... slowly; gold and the like not.
            let alkali = r.series >= 8.5;
            let fine = mat::get(n).kind == Kind::Powder;
            let hot = tj > 500.0 || fine;
            if !(alkali || hot && r.series > 2.5) {
                return;
            }
            w.mark(i);
            if !w.rng.chance(((if alkali { 3.0 } else { 0.6 }) * dt).min(1.0)) {
                return;
            }
            let t = tj + if alkali { 1200.0 } else { 300.0 };
            if METALS[k].symbol == "Na" {
                w.set(j, NACL, t.min(1300.0));
            } else {
                w.set_aux(j, METAL_SALT, t.min(1300.0), metal_code(k));
            }
            w.clear_cell(i);
        }
        (HCL_GAS, WATER | HCL) => {
            // Dissolves (a cell of it in a cell of water: ~2 % acid;
            // hydrochloric acid takes it up to 37 %).
            w.mark(i);
            if !w.rng.chance((4.0 * dt).min(1.0)) {
                return;
            }
            let add = gas_moles(w, i) * 5.0 / 12_000.0;
            let a = if n == HCL { amount(HCL, w.aux[j]) } else { 0.0 };
            if a + add > 1.0 {
                return;
            }
            w.set_aux(j, HCL, tj + 2.0, solution::with_amount(HCL, 0, a + add));
            w.clear_cell(i);
        }
        (HCL_GAS, AMMONIA) => {
            // NH₃ + HCl → NH₄Cl, a white smoke (176 kJ a mole).
            let q = 176e3 * gas_moles(w, i) * VOL;
            let c = w.cap(i) + w.cap(j);
            let t = (ti + tj) * 0.5 + q / c.max(1e-9);
            w.set(i, NH4CL, t.min(600.0));
            w.clear_cell(j);
        }
        _ => {}
    }
}
