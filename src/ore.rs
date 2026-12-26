//! Ores and smelting.
//!
//! - Malachite heated gives off carbon dioxide and steam, leaving copper
//!   oxide.
//! - On hot carbon (charcoal, coke, coal), copper oxide and malachite give
//!   copper, cassiterite tin, calamine zinc (as vapour: zinc boils cooler
//!   than it's freed); the carbon goes off as carbon dioxide.
//! - Sand (and ash) with a flux, lime or iron oxide, melts into slag far
//!   cooler than alone; slag is light, floating off molten metal.

use crate::mat::*;
use crate::world::World;

const N4: [(i32, i32); 4] = [(1, 0), (-1, 0), (0, 1), (0, -1)];

/// Ores and what flux reacts here.
pub fn reacts(m: Mat) -> bool {
    matches!(m, MALACHITE | COPPER_OXIDE | CASSITERITE | CALAMINE | SAND)
}

fn metal(symbol: &str) -> usize {
    METALS.iter().position(|m| m.symbol == symbol).unwrap_or(0)
}

fn is_carbon(m: Mat) -> bool {
    matches!(m, CHARCOAL | COKE | COAL)
}

/// Metal k at temperature t: solid, molten, or vapour.
fn metal_at(k: usize, t: f32) -> Mat {
    if t >= METAL_BOIL[k].0 {
        metal_vapour(k)
    } else if t >= METALS[k].melt {
        metal_molten(k)
    } else {
        metal_solid(k)
    }
}

/// Cell i this step; false if nothing reacts.
pub fn react(w: &mut World, i: usize, dh: f32) -> bool {
    let m = w.mat[i];
    let t = w.t[i];
    let (x, y) = (i % w.w, i / w.w);
    if m == MALACHITE && t > 620.0 {
        // Cu₂CO₃(OH)₂ → 2 CuO + CO₂ + H₂O.
        w.mark(i);
        if w.rng.chance((0.05 * dh * ((t - 620.0) / 100.0).min(3.0)).min(1.0)) {
            w.set(i, COPPER_OXIDE, t - 30.0);
            let g = if w.rng.chance(0.5) { CO2 } else { STEAM };
            puff(w, x, y, g, t);
        }
        return true;
    }
    if m == SAND {
        return flux(w, i, x, y, dh);
    }
    // Reduced on hot carbon: from what temperature, and to what metal.
    let (from, k) = match m {
        MALACHITE | COPPER_OXIDE => (1050.0, metal("Cu")),
        CASSITERITE => (1300.0, metal("Sn")),
        _ => (1180.0, metal("Zn")),
    };
    if t < from {
        return false;
    }
    let (dx, dy) = N4[w.rng.below(4)];
    let Some(c) = w.nb(x, y, dx, dy) else { return true };
    if !is_carbon(w.mat[c]) {
        // (Kept awake while carbon is beside it.)
        if N4.iter().any(|&(dx, dy)| w.nb(x, y, dx, dy).is_some_and(|c| is_carbon(w.mat[c]))) {
            w.mark(i);
        }
        return true;
    }
    w.mark(i);
    let rate = 0.02 * ((t - from) / 200.0 + 0.3).min(2.0);
    if !w.rng.chance((rate * dh).min(1.0)) {
        return true;
    }
    // Taking the oxygen away costs heat.
    let tn = t - 120.0;
    w.set(i, metal_at(k, tn), tn);
    let tc = w.t[c];
    if w.rng.chance(0.5) {
        w.set(c, CO2, tc);
    }
    true
}

/// Sand at ~1450 K touching lime (or limestone) or iron oxide: both melt
/// into slag (limestone giving off its carbon dioxide).
fn flux(w: &mut World, i: usize, x: usize, y: usize, dh: f32) -> bool {
    let t = w.t[i];
    if t < 1420.0 {
        return false;
    }
    let (dx, dy) = N4[w.rng.below(4)];
    let Some(j) = w.nb(x, y, dx, dy) else { return true };
    let n = w.mat[j];
    if !matches!(n, QUICKLIME | LIMESTONE | WUSTITE | HEMATITE | MAGNETITE | ASH) {
        return true;
    }
    w.mark(i);
    if !w.rng.chance((0.05 * dh).min(1.0)) {
        return true;
    }
    // (Melting takes heat.)
    let tn = t - 60.0;
    w.set(i, MOLTEN_SLAG, tn);
    let tj = w.t[j] - 60.0;
    w.set(j, MOLTEN_SLAG, tj);
    if n == LIMESTONE {
        puff(w, x, y, CO2, tn);
    }
    true
}

/// Gas g given off into an empty cell beside (x, y), if there is one.
fn puff(w: &mut World, x: usize, y: usize, g: Mat, t: f32) {
    for (dx, dy) in N4 {
        if let Some(k) = w.nb(x, y, dx, dy)
            && w.mat[k] == EMPTY
        {
            w.set(k, g, t);
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mat;
    #[test]
    fn zinc_boils_below_where_its_freed() {
        let zn = metal("Zn");
        assert_eq!(METALS[zn].symbol, "Zn");
        assert!(METAL_BOIL[zn].0 <= 1180.0, "zinc boils at {}", METAL_BOIL[zn].0);
        assert_eq!(mat::get(metal_at(zn, 1200.0)).kind, Kind::Gas);
    }
}
