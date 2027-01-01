//! Ores and smelting.
//!
//! - Malachite heated gives off carbon dioxide and steam, leaving copper
//!   oxide.
//! - On hot carbon (charcoal, coke, coal), copper oxide and malachite give
//!   copper, cassiterite tin, calamine zinc (as vapour: zinc boils cooler
//!   than it's freed); the carbon goes off as carbon dioxide.
//! - Sand (and ash) with a flux, lime or iron oxide, melts into slag far
//!   cooler than alone; slag is light, floating off molten metal.
//! - Thermites: a metal (powder, or molten) touching the oxide of a metal
//!   that holds its oxygen less tightly takes it, once hot enough: rust and
//!   aluminium give iron and alumina, white hot. Any pair will do that the
//!   affinities allow (copper oxide and aluminium, fiercer; rust and
//!   magnesium...), with the heat of the difference.
//! - Oxides melt into a melt that freezes back to what it was (see
//!   `melt_frozen`).

use crate::mat::*;
use crate::solution::{metal_code, metal_of};
use crate::world::World;

/// How tightly a metal holds oxygen: its oxide's heat of formation, a mole
/// of oxygen (kJ). Higher takes oxygen from lower.
pub fn affinity(k: usize) -> f32 {
    match METALS[k].symbol {
        "Nd" => 603.0,
        "La" => 598.0,
        "Sr" => 592.0,
        "Hf" => 572.0,
        "Ba" => 548.0,
        "Ce" => 544.0,
        "Si" => 455.0,
        "Cs" => 346.0,
        "Ge" => 290.0,
        "As" => 219.0,
        "Te" => 161.0,
        "Ru" => 152.0,
        "Rh" => 114.0,
        "Se" => 112.0,
        "Os" => 98.0,
        "Ca" => 635.0,
        "Be" => 609.0,
        "Mg" => 601.0,
        "Li" => 598.0,
        "Al" => 559.0,
        "Zr" => 550.0,
        "U" => 540.0,
        "Ti" => 472.0,
        "Ta" => 410.0,
        "Na" => 418.0,
        "Nb" => 380.0,
        "V" => 390.0,
        "Mn" => 385.0,
        "Cr" => 377.0,
        "K" => 361.0,
        "Zn" => 350.0,
        "Ga" => 360.0,
        "In" => 310.0,
        "Sn" => 290.0,
        "Fe" => 272.0,
        "Mo" => 248.0,
        "W" => 280.0,
        "Cd" => 258.0,
        "Ni" => 240.0,
        "Co" => 238.0,
        "Sb" => 240.0,
        "Bi" => 191.0,
        "Pb" => 219.0,
        "Cu" => 157.0,
        "Hg" => 90.0,
        "Pd" => 85.0,
        "Ag" => 31.0,
        "Pt" | "Ir" => 40.0,
        "Au" => 0.0,
        _ => 300.0,
    }
}

/// The metal an oxide cell holds.
pub fn oxide_metal(w: &World, i: usize) -> Option<usize> {
    let (m, aux) = solid_of(w, i);
    Some(match m {
        HEMATITE | MAGNETITE | WUSTITE => 0,
        COPPER_OXIDE => 1,
        CASSITERITE => metal("Sn"),
        ALUMINA => metal("Al"),
        QUICKLIME => metal("Ca"),
        OXIDE => metal_of(aux),
        _ => return None,
    })
}

/// What cell i is, a melt as what melted (and its extra).
fn solid_of(w: &World, i: usize) -> (Mat, u16) {
    if w.mat[i] == MELT { (melt_source(w.aux[i]), melt_frozen_aux(w.aux[i])) } else { (w.mat[i], w.aux[i]) }
}

/// Moles of oxygen in a cell (a m³) of oxide m.
fn oxygen_in(m: Mat) -> f32 {
    match m {
        HEMATITE => 98_000.0,
        MAGNETITE => 89_000.0,
        WUSTITE => 80_000.0,
        COPPER_OXIDE => 79_000.0,
        CASSITERITE => 92_000.0,
        ALUMINA => 116_000.0,
        QUICKLIME => 59_600.0,
        _ => 80_000.0,
    }
}

/// What metal k burns or is oxidised to: (material, extra).
pub fn oxide_of(k: usize) -> (Mat, u16) {
    // (Osmium's, arsenic's, selenium's: volatile.)
    if let Some(v) = crate::volatile::oxide_of(k) {
        return (VOLATILE, v);
    }
    match METALS[k].symbol {
        "Fe" => (WUSTITE, 0),
        "Cu" => (COPPER_OXIDE, 0),
        "Sn" => (CASSITERITE, 0),
        "Al" => (ALUMINA, 0),
        "Ca" => (QUICKLIME, 0),
        // (Silica: sand.)
        "Si" => (SAND, 0),
        _ => (OXIDE, metal_code(k)),
    }
}

/// A metal oxide's melting point (K).
pub fn oxide_melt(k: usize) -> f32 {
    match METALS[k].symbol {
        "Mg" => 3098.0,
        "Be" => 2780.0,
        "Zr" => 2988.0,
        "Cr" => 2708.0,
        "Zn" => 2247.0,
        "Ni" => 2228.0,
        "Ti" => 2116.0,
        "Co" => 2103.0,
        "Mn" => 2115.0,
        "Li" => 1711.0,
        "Na" => 1405.0,
        "K" => 1013.0,
        "Pb" => 1161.0,
        "Bi" => 1090.0,
        "Sb" => 929.0,
        "Mo" => 1068.0,
        "W" => 1746.0,
        "Hf" => 3031.0,
        "Ba" => 2196.0,
        "Sr" => 2804.0,
        "Cs" => 763.0,
        "La" => 2588.0,
        "Ce" => 2670.0,
        "Nd" => 2506.0,
        "Ge" => 1388.0,
        "Te" => 1006.0,
        "Rh" => 1373.0,
        "Ru" => 1473.0,
        // (Sublime before they melt: see the volatile oxides.)
        "As" => 585.0,
        "Se" => 613.0,
        "Os" => 314.0,
        _ => 2000.0,
    }
}

pub fn oxide_name(aux: u16) -> String {
    let k = metal_of(aux);
    match METALS[k].symbol {
        "Mg" => "Magnesia (magnesium oxide)".into(),
        "Ti" => "Titania (titanium dioxide)".into(),
        "Zn" => "Zinc oxide".into(),
        "Ce" => "Ceria (cerium oxide)".into(),
        "Hf" => "Hafnia (hafnium oxide)".into(),
        "La" => "Lanthana (lanthanum oxide)".into(),
        "As" => "White arsenic (arsenic trioxide)".into(),
        _ => format!("{} oxide", METALS[k].name),
    }
}

pub fn oxide_color(aux: u16) -> [u8; 3] {
    match METALS[metal_of(aux)].symbol {
        "Ni" => [60, 110, 60],
        "Co" => [40, 50, 120],
        "Cr" => [70, 120, 60],
        "Mn" => [50, 40, 40],
        "Pb" => [210, 160, 60],
        "W" | "Mo" => [200, 200, 120],
        "Nd" => [170, 150, 190],
        "Ce" => [236, 226, 190],
        "Ge" | "Hf" | "La" | "Ba" | "Sr" | "As" | "Cs" => [238, 236, 230],
        "Te" => [240, 238, 220],
        "Se" => [220, 190, 200],
        "Rh" => [120, 90, 70],
        "Ru" | "Os" => [40, 40, 50],
        _ => [236, 236, 230],
    }
}

// ---- Melts: an oxide or ceramic melted remembers what it was ----

/// What melt `aux` came from (the material), and for a metal oxide its
/// metal's code.
fn melt_source(aux: u16) -> Mat {
    aux & crate::mat::SRC_BITS
}

/// What a melt freezes to: what it was (dust fused solid: brick dust to
/// firebrick; insulation, its pores gone, to firebrick too).
pub fn melt_frozen(aux: u16) -> Mat {
    let src = melt_source(aux);
    match src {
        INSULATION => BRICK,
        _ => match unpowdered(src) {
            Some(INSULATION) => BRICK,
            Some(m) => m,
            None => src,
        },
    }
}

/// The extra a frozen melt keeps (a metal oxide's metal).
pub fn melt_frozen_aux(aux: u16) -> u16 {
    if melt_source(aux) == OXIDE { aux & !0x3FF } else { 0 }
}

/// A melt's extra, from what melted (and that cell's extra).
pub fn melt_aux(from: Mat, aux: u16) -> u16 {
    from as u16 | if from == OXIDE { aux & !0x3FF } else { 0 }
}

/// Melting (and freezing) point and latent heat of what melted.
pub fn melt_point(aux: u16) -> (f32, f32) {
    let src = melt_source(aux);
    if src == OXIDE {
        return (oxide_melt(metal_of(aux)), 450e3);
    }
    get(src).up.map(|u| (u.t, u.latent)).unwrap_or((1450.0, 400e3))
}

pub fn melt_name(aux: u16) -> String {
    let src = melt_source(aux);
    let what = if src == OXIDE { oxide_name(aux) } else { get(src).name.to_string() };
    let mut c = what.chars();
    let first = c.next().map(|f| f.to_lowercase().collect::<String>()).unwrap_or_default();
    format!("Molten {first}{}", c.as_str())
}

pub fn melt_color(aux: u16) -> [u8; 3] {
    let src = melt_source(aux);
    let c = if src == OXIDE { oxide_color(aux) } else { get(src).color };
    // Its own colour, glowing.
    [(c[0] as f32 * 0.4 + 150.0) as u8, (c[1] as f32 * 0.4 + 50.0) as u8, (c[2] as f32 * 0.3 + 20.0) as u8]
}

pub fn melt_weight(aux: u16) -> f32 {
    let src = melt_source(aux);
    0.9 * if src == OXIDE { 3600.0 } else { get(src).rho }
}

// ---- Thermites ----

/// Molten lead, or a molten alloy with lead in it: see `cupel`.
pub fn cupels(m: Mat) -> bool {
    m == MOLTEN_ALLOY || m == metal_molten(crate::salts::metal_index("Pb"))
}

/// Molten lead (or lead in a molten alloy) in air, hot (past ~830 °C): the
/// lead burns to litharge (2 Pb + O₂ → 2 PbO), which runs off molten,
/// leaving the silver and gold (cupellation). As fast as the air brings
/// oxygen (a cell of it standing for `gas_factor` in heat time, as for a
/// fire).
pub fn cupel(w: &mut World, i: usize, dh: f32) -> bool {
    let pb = crate::salts::metal_index("Pb");
    if w.t[i] < 1100.0 {
        return false;
    }
    if w.mat[i] == MOLTEN_ALLOY && crate::chem::fractions(w, i)[pb] < 0.002 {
        return false;
    }
    let (x, y) = (i % w.w, i / w.w);
    let (dx, dy) = N4[w.rng.below(4)];
    let Some(j) = w.nb(x, y, dx, dy) else { return false };
    let o2 = crate::acid::oxygen_at(w, j);
    if o2 <= 0.0 {
        return false;
    }
    w.mark(i);
    let dt = dh / w.settings.heat_speed.max(1.0) * 4.0;
    if !w.rng.chance((2.0 * dt).min(1.0)) {
        return true;
    }
    let lead = 2.0 * o2 * w.gas_factor().max(1.0);
    if !crate::acid::enough(w, i, pb, lead) {
        return true;
    }
    crate::acid::take_oxygen(w, j, o2);
    crate::acid::take_metal(w, i, pb, lead);
    let t = w.t[i];
    // (~220 kJ a mole of litharge.)
    w.t[i] += 220e3 * lead * VOL / w.cap(i).max(1e-9);
    if w.fuel[i] <= 1e-3 {
        w.clear_cell(i);
    }
    if w.mat[j] == EMPTY && w.rng.chance((lead / (0.55 * moles(pb))).min(1.0)) {
        let (om, oa) = oxide_of(pb);
        w.set_aux(j, om, t, oa);
    }
    true
}

/// Is m an oxide that a more reactive metal can take the oxygen from?
pub fn is_oxide(m: Mat) -> bool {
    matches!(m, HEMATITE | MAGNETITE | WUSTITE | COPPER_OXIDE | CASSITERITE | ALUMINA | QUICKLIME | OXIDE | MELT)
}

/// Oxygen atoms a metal atom takes, burnt (Al₂O₃: 1.5; MgO: 1; Na₂O:
/// 0.5).
pub(crate) fn oxygen_per_atom(k: usize) -> f32 {
    match METALS[k].symbol {
        "Li" | "Na" | "K" | "Cu" | "Ag" | "Cs" => 0.5,
        "Al" | "Cr" | "Ga" | "In" | "Bi" | "Sb" | "La" | "Nd" | "As" | "Rh" => 1.5,
        "Ti" | "Zr" | "Sn" | "Mo" | "W" | "Nb" | "Ta" | "U" | "Hf" | "Ce" | "Si" | "Ge" | "Se" | "Te" | "Ru" => 2.0,
        "Os" => 4.0,
        "V" => 2.5,
        _ => 1.0,
    }
}

/// Oxygen atoms a metal atom holds in oxide m (rust, Fe₂O₃: 1.5).
fn oxygen_per_metal(m: Mat, k: usize) -> f32 {
    match m {
        HEMATITE | ALUMINA => 1.5,
        MAGNETITE => 4.0 / 3.0,
        WUSTITE | COPPER_OXIDE | QUICKLIME => 1.0,
        CASSITERITE => 2.0,
        _ => oxygen_per_atom(k),
    }
}

/// Moles of metal k in a cell (a m³) of it.
fn moles(k: usize) -> f32 {
    METALS[k].rho / METAL_BOIL[k].2
}

/// Oxide cell i and a molten alloy j holding a metal that takes its
/// oxygen: that metal leaves the alloy, becoming oxide where the oxide
/// was, and the metal freed goes into the alloy in its place.
fn alloy_thermite(w: &mut World, i: usize, j: usize, ko: usize, was: Mat) -> bool {
    let mut f = crate::chem::fractions(w, j);
    let ao = affinity(ko);
    let Some(kr) = (0..NMETALS).filter(|&k| f[k] > 0.03 && affinity(k) - ao >= 60.0).max_by(|&a, &b| affinity(a).total_cmp(&affinity(b))) else { return false };
    if w.t[i].max(w.t[j]) < ignites(kr) {
        return false;
    }
    w.mark(i);
    if !w.rng.chance(0.35) {
        return true;
    }
    let o = oxygen_in(was);
    let used = o / oxygen_per_atom(kr) / moles(kr);
    if f[kr] < used && !w.rng.chance(f[kr] / used) {
        return true;
    }
    let freed = o / oxygen_per_metal(was, ko) / moles(ko);
    f[kr] = (f[kr] - used).max(0.0);
    f[ko] += freed;
    let sum: f32 = f.iter().sum();
    for v in f.iter_mut() {
        *v /= sum;
    }
    let comp = crate::alloy::quantize(&f, w.rng.f32());
    let q = (affinity(kr) - ao) * 1e3 * o * VOL;
    let (ci, cj) = (w.cap(i), w.cap(j));
    let tn = ((w.t[i] * ci + w.t[j] * cj + q) / (ci + cj)).min(3000.0);
    let (om, oa) = oxide_of(kr);
    w.set_aux(i, om, tn, oa);
    match crate::alloy::pure(&comp) {
        Some(k) => w.set(j, metal_at(k, tn), tn),
        None => {
            let id = w.alloys.id(comp);
            w.mat[j] = MOLTEN_ALLOY;
            w.aux[j] = id;
            w.t[j] = tn;
        }
    }
    w.mark(j);
    true
}

/// How hot a thermite with metal k (as the one taking the oxygen) has to
/// get to go.
fn ignites(k: usize) -> f32 {
    match METALS[k].symbol {
        "Al" => 1470.0,
        "Mg" | "Li" | "Ca" | "Na" | "K" => 1000.0,
        _ => 1250.0,
    }
}

/// Oxide cell i with a metal beside it that takes its oxygen: the metal
/// comes out (molten, mostly: white hot), the other turns to its oxide.
/// True if it went (or is about to).
pub fn thermite(w: &mut World, i: usize) -> bool {
    let t = w.t[i];
    // (Lit from a hot spot: the metal beside it may be the hot one.)
    if t < 500.0 {
        return false;
    }
    let (x, y) = (i % w.w, i / w.w);
    let Some(ko) = oxide_metal(w, i) else { return false };
    // A metal beside it (a powder, all surface, or molten) that takes its
    // oxygen, hot enough (either of them) to go.
    let r = w.rng.below(4);
    let found = (0..4).find_map(|n| {
        let (dx, dy) = N4[(r + n) % 4];
        let j = w.nb(x, y, dx, dy)?;
        let xj = get(w.mat[j]);
        let kr = metal_or_powder(w.mat[j]).filter(|_| matches!(xj.kind, Kind::Powder | Kind::Liquid))?;
        let gain = affinity(kr) - affinity(ko);
        (gain >= 60.0 && t.max(w.t[j]) >= ignites(kr)).then_some((j, kr, gain))
    });
    let Some((j, kr, gain)) = found else {
        // A molten alloy beside it with such a metal in it.
        let was = solid_of(w, i).0;
        let r = w.rng.below(4);
        for n in 0..4 {
            let (dx, dy) = N4[(r + n) % 4];
            if let Some(j) = w.nb(x, y, dx, dy)
                && w.mat[j] == MOLTEN_ALLOY
                && alloy_thermite(w, i, j, ko, was)
            {
                return true;
            }
        }
        return false;
    };
    w.mark(i);
    if !w.rng.chance(0.35) {
        return true;
    }
    let was = solid_of(w, i).0;
    let q = gain * 1e3 * oxygen_in(was) * VOL;
    let (ci, cj) = (w.cap(i), w.cap(j));
    // (Real thermites reach ~3000 K: past that, the products boil, carrying
    // the heat off.)
    let tn = ((t * ci + w.t[j] * cj + q) / (ci + cj)).min(3000.0);
    w.set(i, metal_at(ko, tn), tn);
    // The metal used: the moles of it the oxygen takes, of what its cell
    // held (a cell of aluminium does ~1.5 of rust; of magnesium, ~0.7).
    let used = oxygen_in(was) / oxygen_per_atom(kr) / (METALS[kr].rho / METAL_BOIL[kr].2);
    w.fuel[j] -= used;
    if w.fuel[j] <= 0.02 {
        let (om, oa) = oxide_of(kr);
        w.set_aux(j, om, tn, oa);
    } else {
        w.t[j] = tn;
        w.mark(j);
    }
    // White hot: it sets off what's round it, throwing sparks.
    for c in [i, j] {
        let (cx, cy) = (c % w.w, c / w.w);
        for (dx, dy) in N4 {
            if let Some(k) = w.nb(cx, cy, dx, dy) {
                let mk = w.mat[k];
                if is_oxide(mk) || metal_or_powder(mk).is_some() && get(mk).kind == Kind::Powder {
                    w.t[k] = w.t[k].max(1800.0f32.min(tn));
                    w.mark(k);
                } else if mk == EMPTY && w.rng.chance(0.2) {
                    w.set(k, FIRE, 2500.0);
                }
            }
        }
    }
    true
}

/// A metal oxide (of its own: magnesia, zinc oxide...) on hot carbon: the
/// metals carbon can free (holding oxygen less than ~400 kJ a mole) come
/// out, the hotter the tighter they hold it.
fn carbon_frees(w: &mut World, i: usize, dh: f32) -> bool {
    let k = metal_of(w.aux[i]);
    let a = affinity(k);
    if a > 400.0 {
        return false;
    }
    let from = 900.0 + (a - 150.0).max(0.0) * 2.5;
    let t = w.t[i];
    if t < from {
        return false;
    }
    let (x, y) = (i % w.w, i / w.w);
    let (dx, dy) = N4[w.rng.below(4)];
    let Some(c) = w.nb(x, y, dx, dy) else { return true };
    if !is_carbon(w.mat[c]) {
        return true;
    }
    w.mark(i);
    if !w.rng.chance((0.02 * dh).min(1.0)) {
        return true;
    }
    let tn = t - 120.0;
    w.set(i, metal_at(k, tn), tn);
    let tc = w.t[c];
    if w.rng.chance(0.5) {
        w.set(c, CO2, tc);
    }
    true
}

const N4: [(i32, i32); 4] = [(1, 0), (-1, 0), (0, 1), (0, -1)];

/// Ores and what flux reacts here.
pub fn reacts(m: Mat) -> bool {
    matches!(m, MALACHITE | COPPER_OXIDE | CASSITERITE | CALAMINE | SAND | OXIDE | MOLTEN_GLASS)
}

/// Molten silica on carbon, arc-hot (~1800 °C and up): SiO₂ + 2 C → Si
/// + 2 CO. By the mole: a cell of silica holds ~0.45 of a cell of
/// silicon's atoms, and takes ~0.7 of a cell of carbon.
fn silica_carbon(w: &mut World, i: usize, dh: f32) -> bool {
    let t = w.t[i];
    if t < 2050.0 {
        return false;
    }
    let (x, y) = (i % w.w, i / w.w);
    let (dx, dy) = N4[w.rng.below(4)];
    let Some(c) = w.nb(x, y, dx, dy) else { return true };
    if !is_carbon(w.mat[c]) {
        return true;
    }
    w.mark(i);
    if !w.rng.chance((0.01 * dh * ((t - 2050.0) / 150.0 + 0.3).min(2.0)).min(1.0)) {
        return true;
    }
    let si = metal("Si");
    // (Taking the oxygen away costs heat: ~690 kJ a mole of silicon.)
    let tn = t - 250.0;
    if w.rng.chance(0.45) {
        w.set(i, metal_at(si, tn), tn);
    } else {
        w.set(i, CO, tn);
    }
    if w.rng.chance(0.7) {
        let tc = w.t[c];
        w.set(c, CO, tc);
    }
    true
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
    if m == MOLTEN_GLASS {
        return silica_carbon(w, i, dh);
    }
    if m == OXIDE {
        return carbon_frees(w, i, dh);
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
