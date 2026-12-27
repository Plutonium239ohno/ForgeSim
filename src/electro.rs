//! Electrolysis and gas reactions.
//!
//! Electricity: an anode (+) and a cathode (−) are the two ends of a
//! supply (on while a switch linked to them is, or always with no link).
//! Whatever conducts and touches one carries its charge: metals, alloys,
//! carbon (coke, charcoal), cell to cell, and across layers where cells sit
//! at the same place (as heat does). So a copper wire on another layer,
//! touching the anode at one end and dipping into a tank at the other,
//! makes that end an anode too. A conductor touching both is a short, and
//! does nothing. Where an anode's conductor and a cathode's dip into the
//! same body of electrolyte (liquid that conducts), it splits:
//!
//! - water (slowly: pure water hardly conducts), lye, sulfuric acid, a
//!   metal's salt: hydrogen at the cathode, oxygen at the anode (half as
//!   much);
//! - salt water: hydrogen at the cathode, the brine round it turning to
//!   lye; chlorine at the anode (hydrochloric acid: chlorine too);
//! - a salt of a metal below aluminium (copper, nickel, zinc, iron...):
//!   the metal plates onto the cathode (and, conducting, plates on);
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
use crate::solution::{self, amount, anion_of, metal_of, salt_code};
use crate::world::World;

const N4: [(i32, i32); 4] = [(1, 0), (-1, 0), (0, 1), (0, -1)];

/// Splittings a second at a conductor's face in a good electrolyte.
const RATE: f32 = 1.5;

/// How often the circuit is traced again (frames).
const RETRACE: u32 = 15;

/// The circuit as last traced: the faces where a charged conductor meets
/// electrolyte joined to the other pole.
#[derive(Default, Clone)]
pub struct Circuit {
    contacts: Vec<Contact>,
    /// How many conductor cells carry a charge.
    pub charged: usize,
}

#[derive(Clone, Copy)]
struct Contact {
    /// The electrolyte cell's layer and cell.
    layer: u8,
    liq: u32,
    cathode: bool,
}

/// Does m carry current (metals solid or molten, alloys, carbon, the
/// electrodes)? (A loose powder doesn't: its grains barely touch.)
pub fn conducts(m: Mat) -> bool {
    matches!(m, ANODE | CATHODE | ALLOY | MOLTEN_ALLOY | COKE | CHARCOAL) || {
        let x = mat::get(m);
        x.metal.is_some() && x.kind != Kind::Gas
    }
}

/// How well liquid m conducts (and so how fast it splits): 0 if not.
fn electrolyte(m: Mat, aux: u16) -> f32 {
    match m {
        // Molten alumina (aluminium smelting: in industry dissolved in
        // molten cryolite, to work at ~960 °C rather than 2070).
        MELT if (aux & 0xFF) as Mat == ALUMINA => 0.5,
        WATER => 0.03,
        MOLTEN_NACL | SALT_WATER | HCL | SULFURIC | LYE | METAL_SALT_SOL => 1.0,
        SUGAR_WATER => 0.05,
        _ => 0.0,
    }
}

/// Trace the circuit again (every few frames; the world's own cells in
/// place, not a layer's).
pub fn trace(w: &mut World, live: &[u8]) {
    if w.frame % RETRACE != 1 {
        return;
    }
    debug_assert_eq!(w.slice, 0);
    let n = w.w * w.h;
    let layers: Vec<u8> = std::iter::once(0).chain(live.iter().copied()).collect();
    let mats: Vec<&[Mat]> = layers.iter().map(|&l| if l == 0 { &w.mat[..] } else { &w.layers[l as usize - 1].mat[..] }).collect();
    let auxs: Vec<&[u16]> = layers.iter().map(|&l| if l == 0 { &w.aux[..] } else { &w.layers[l as usize - 1].aux[..] }).collect();
    // The supply's ends that are on.
    let mut seeds = Vec::new();
    for (li, m) in mats.iter().enumerate() {
        for i in 0..n {
            if (m[i] == ANODE || m[i] == CATHODE) && auxs[li][i] & OFF == 0 {
                seeds.push((li, i));
            }
        }
    }
    let mut contacts = Vec::new();
    let mut charged = 0;
    if !seeds.is_empty() {
        let (width, h) = (w.w, w.h);
        let nbs = |li: usize, i: usize, out: &mut Vec<(usize, usize)>| {
            out.clear();
            let (x, y) = (i % width, i / width);
            if x > 0 { out.push((li, i - 1)); }
            if x + 1 < width { out.push((li, i + 1)); }
            if y > 0 { out.push((li, i - width)); }
            if y + 1 < h { out.push((li, i + width)); }
            // (The same place on the other layers: face to face.)
            for lj in 0..layers.len() {
                if lj != li { out.push((lj, i)); }
            }
        };
        // Charge on each conductor cell: 1 anode, 2 cathode, 3 a short;
        // 4 while being traced.
        let mut pol = vec![vec![0u8; n]; layers.len()];
        let mut nb = Vec::new();
        let mut cells = Vec::new();
        let mut stack = Vec::new();
        for &(li, i) in &seeds {
            if pol[li][i] != 0 {
                continue;
            }
            cells.clear();
            let mut bits = 0u8;
            pol[li][i] = 4;
            stack.push((li, i));
            while let Some((l, c)) = stack.pop() {
                cells.push((l, c));
                let m = mats[l][c];
                if (m == ANODE || m == CATHODE) && auxs[l][c] & OFF == 0 {
                    bits |= if m == ANODE { 1 } else { 2 };
                }
                nbs(l, c, &mut nb);
                for &(l2, c2) in &nb {
                    if pol[l2][c2] == 0 && conducts(mats[l2][c2]) {
                        pol[l2][c2] = 4;
                        stack.push((l2, c2));
                    }
                }
            }
            for &(l, c) in &cells {
                pol[l][c] = bits;
            }
            if bits != 3 {
                charged += cells.len();
            }
        }
        // Faces where a charged conductor meets electrolyte.
        let mut faces = Vec::new();
        for li in 0..layers.len() {
            for i in 0..n {
                let p = pol[li][i];
                if p != 1 && p != 2 {
                    continue;
                }
                nbs(li, i, &mut nb);
                for &(l2, c2) in &nb {
                    let m2 = mats[l2][c2];
                    if electrolyte(m2, auxs[l2][c2]) > 0.0 {
                        faces.push((l2, c2, p == 2));
                    }
                }
            }
        }
        // The bodies of electrolyte those faces dip into (each liquid on
        // its own layer): one joined to both poles conducts.
        let mut body = vec![vec![0u32; n]; layers.len()];
        let mut poles: Vec<u8> = vec![0];
        for &(l, c, cathode) in &faces {
            if body[l][c] == 0 {
                let id = poles.len() as u32;
                poles.push(0);
                body[l][c] = id;
                stack.push((l, c));
                while let Some((l1, c1)) = stack.pop() {
                    nbs(l1, c1, &mut nb);
                    for &(l2, c2) in nb.iter().filter(|(l2, _)| *l2 == l1) {
                        if body[l2][c2] == 0 && electrolyte(mats[l2][c2], auxs[l2][c2]) > 0.0 {
                            body[l2][c2] = id;
                            stack.push((l2, c2));
                        }
                    }
                }
            }
            poles[body[l][c] as usize] |= if cathode { 2 } else { 1 };
        }
        for &(l, c, cathode) in &faces {
            if poles[body[l][c] as usize] == 3 {
                contacts.push(Contact { layer: layers[l], liq: c as u32, cathode });
            }
        }
    }
    w.circuit.contacts = contacts;
    w.circuit.charged = charged;
}

/// Electrolysis this step, where the circuit's faces are on this layer
/// (`w.slice`).
pub fn step(w: &mut World, dh: f32) {
    if w.circuit.contacts.is_empty() {
        return;
    }
    let dt = dh / w.settings.heat_speed.max(1.0);
    for k in 0..w.circuit.contacts.len() {
        let c = w.circuit.contacts[k];
        if c.layer != w.slice {
            continue;
        }
        let j = c.liq as usize;
        let n = w.mat[j];
        let e = electrolyte(n, w.aux[j]);
        if e == 0.0 || w.body[j] != 0 {
            continue;
        }
        // (An anode makes half as much oxygen as the cathode hydrogen.)
        let half = if !c.cathode && !matches!(n, SALT_WATER | HCL | MOLTEN_NACL | MELT) { 0.5 } else { 1.0 };
        if w.rng.chance((RATE * e * half * dt).min(1.0)) {
            split(w, j, c.cathode);
        }
    }
}

/// Liquid cell j split at a cathode's face (or an anode's).
fn split(w: &mut World, j: usize, cathode: bool) {
    let n = w.mat[j];
    let t = w.t[j];
    if cathode {
        match n {
            MOLTEN_NACL => {
                w.set(j, metal_molten(OLD_METALS), t);
            }
            MELT => {
                let al = METALS.iter().position(|m| m.symbol == "Al").unwrap_or(2);
                w.set(j, metal_molten(al), t);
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
                // salt of many cells, so by chance); what the salt was of
                // is left as its acid (copper sulfate: sulfuric acid, the
                // water giving up oxygen at the anode for it).
                let km = metal_of(w.aux[j]);
                let anion = anion_of(w.aux[j]);
                let have = amount(METAL_SALT_SOL, w.aux[j]) * SALT_MOL;
                let per_cell = METALS[km].rho / METAL_BOIL[km].2;
                if w.rng.chance((have / per_cell).min(1.0)) {
                    w.set(j, metal_solid(km), t);
                } else {
                    let acid = solution::acid_of(anion);
                    let h = have * reactivity(km).valence;
                    let ions = match acid {
                        HCL => 12_000.0,
                        SULFURIC => 36_000.0,
                        NITRIC => 15_000.0,
                        _ => 19_000.0,
                    };
                    w.set_aux(j, acid, t, solution::with_amount(acid, 0, h / ions));
                }
            }
            _ => bubble(w, j, HYDROGEN, t),
        }
    } else {
        match n {
            MOLTEN_NACL | HCL => bubble(w, j, CHLORINE, t),
            MELT => bubble(w, j, OXYGEN, t),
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
    w.mark(j);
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
                w.set_aux(j, METAL_SALT, t.min(1300.0), salt_code(k, solution::CHLORIDE));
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
