//! Alloys: molten metals that touch mix, and the mixture keeps its
//! make-up (in half-percent units by mass of each metal: UNITS in all). Each distinct
//! make-up is stored once, with the properties worked out from its metals;
//! alloy cells carry its id.

use crate::mat::{METALS, NMETALS};
use std::collections::HashMap;

pub type Comp = [u8; NMETALS];

/// Units in a whole make-up (each is 0.5 %).
pub const UNITS: u32 = 200;

#[derive(Clone, Debug)]
pub struct Alloy {
    pub comp: Comp,
    pub rho: f32,
    pub weight_l: f32,
    pub cp: f32,
    /// Specific heat molten (J/kg·K): as its metals' molten.
    pub cp_l: f32,
    pub k: f32,
    /// Melting point (K) and latent heat (J/kg).
    pub melt: f32,
    pub latent: f32,
    pub eps: f32,
    /// Viscosity of the liquid just above its melting point (mPa·s).
    pub visc: f32,
    pub color: [u8; 3],
    pub name: String,
}

#[derive(Clone, Default)]
pub struct Alloys {
    pub list: Vec<Alloy>,
    index: HashMap<Comp, u16>,
}

/// Mass fractions to units adding up to UNITS, rounded at random (`r` in
/// 0..1) so that on average nothing is lost: a trace of tin mixed into a
/// lot of copper sometimes keeps a unit, sometimes not, as it should.
pub fn quantize(f: &[f32; NMETALS], r: f32) -> Comp {
    let total: f32 = f.iter().sum::<f32>().max(1e-9);
    let mut out = [0u8; NMETALS];
    let mut sum = 0u32;
    let mut rem = [0.0f32; NMETALS];
    for k in 0..NMETALS {
        let x = f[k] / total * UNITS as f32;
        out[k] = x.floor() as u8;
        sum += out[k] as u32;
        rem[k] = x - x.floor();
    }
    // Hand out the units left over by systematic sampling of the
    // remainders: one random offset, then every whole step.
    let left = UNITS.saturating_sub(sum) as f32;
    let rs: f32 = rem.iter().sum();
    if left > 0.0 && rs > 0.0 {
        let scale = left / rs;
        let mut acc = 0.0;
        let mut next = r.clamp(0.0, 0.9999);
        for k in 0..NMETALS {
            acc += rem[k] * scale;
            while acc > next {
                out[k] += 1;
                next += 1.0;
            }
        }
    }
    out
}

/// The single metal this is (nearly) all of, if any.
pub fn pure(c: &Comp) -> Option<usize> {
    (0..NMETALS).find(|&k| c[k] as u32 >= UNITS)
}

/// Its metals, biggest share first.
pub fn parts(c: &Comp) -> Vec<(usize, u8)> {
    let mut v: Vec<(usize, u8)> = (0..NMETALS).filter(|&k| c[k] > 0).map(|k| (k, c[k])).collect();
    v.sort_by(|a, b| b.1.cmp(&a.1));
    v
}

/// A share in units as a percentage ("12 %", "0.5 %").
pub fn percent(units: u8) -> String {
    let p = units as f32 * 100.0 / UNITS as f32;
    if p.fract() == 0.0 { format!("{p:.0} %") } else { format!("{p:.1} %") }
}

/// "Cu 88 % · Sn 12 %"
pub fn describe(c: &Comp) -> String {
    parts(c).iter().map(|&(k, p)| format!("{} {}", METALS[k].symbol, percent(p))).collect::<Vec<_>>().join(" · ")
}

/// Named alloys: each metal's share as a range of percent (metals not
/// listed may make up 3 % at most), and, for the low-melting ones whose
/// melting point the average of their metals gets far wrong, the real one
/// (K). The first that fits names it.
type Recipe = (&'static str, &'static [(&'static str, f32, f32)], Option<f32>);
const RECIPES: &[Recipe] = &[
    // Low-melting (fusible) alloys.
    ("Galinstan", &[("Ga", 60.0, 75.0), ("In", 15.0, 27.0), ("Sn", 5.0, 16.0)], Some(254.0)),
    ("EGaIn", &[("Ga", 70.0, 80.0), ("In", 20.0, 30.0)], Some(289.0)),
    ("NaK", &[("K", 40.0, 90.0), ("Na", 10.0, 60.0)], Some(262.0)),
    ("Field's metal", &[("Bi", 26.0, 38.0), ("In", 45.0, 57.0), ("Sn", 12.0, 22.0)], Some(335.0)),
    ("Wood's metal", &[("Bi", 42.0, 58.0), ("Pb", 20.0, 32.0), ("Sn", 8.0, 18.0), ("Cd", 6.0, 14.0)], Some(343.0)),
    ("Rose's metal", &[("Bi", 42.0, 58.0), ("Pb", 20.0, 34.0), ("Sn", 16.0, 30.0)], Some(371.0)),
    ("Solder", &[("Sn", 40.0, 75.0), ("Pb", 25.0, 60.0)], Some(456.0)),
    ("Babbitt", &[("Sn", 78.0, 92.0), ("Sb", 5.0, 13.0), ("Cu", 2.0, 9.0)], None),
    ("Pewter", &[("Sn", 85.0, 99.5), ("Sb", 0.0, 8.0), ("Cu", 0.0, 4.0), ("Pb", 0.0, 15.0)], None),
    ("Type metal", &[("Pb", 72.0, 90.0), ("Sb", 8.0, 22.0), ("Sn", 2.0, 10.0)], None),
    ("Zamak", &[("Zn", 90.0, 97.0), ("Al", 3.0, 5.0), ("Cu", 0.0, 3.0), ("Mg", 0.0, 0.5)], None),
    // Copper's.
    ("Nordic gold", &[("Cu", 85.0, 92.0), ("Al", 3.0, 7.0), ("Zn", 3.0, 7.0), ("Sn", 0.5, 3.0)], None),
    ("Gunmetal", &[("Cu", 80.0, 92.0), ("Sn", 5.0, 12.0), ("Zn", 2.0, 8.0)], None),
    ("Bronze", &[("Cu", 60.0, 97.0), ("Sn", 3.0, 40.0)], None),
    ("Brass", &[("Cu", 50.0, 95.0), ("Zn", 5.0, 50.0)], None),
    ("Constantan", &[("Cu", 50.0, 60.0), ("Ni", 40.0, 50.0)], None),
    ("Cupronickel", &[("Cu", 55.0, 95.0), ("Ni", 5.0, 45.0)], None),
    ("Monel", &[("Ni", 60.0, 72.0), ("Cu", 28.0, 40.0)], None),
    // Precious.
    ("Sterling silver", &[("Ag", 90.0, 97.0), ("Cu", 3.0, 10.0)], None),
    ("Electrum", &[("Au", 20.0, 80.0), ("Ag", 20.0, 80.0)], None),
    ("Rose gold", &[("Au", 50.0, 85.0), ("Cu", 15.0, 50.0)], None),
    ("White gold", &[("Au", 55.0, 92.0), ("Pd", 8.0, 45.0)], None),
    ("White gold", &[("Au", 55.0, 92.0), ("Ni", 8.0, 45.0)], None),
    ("Platinum-iridium", &[("Pt", 80.0, 95.0), ("Ir", 5.0, 20.0)], None),
    // Light metals'.
    ("Duralumin", &[("Al", 90.0, 96.5), ("Cu", 3.0, 5.0), ("Mg", 0.5, 2.0), ("Mn", 0.3, 1.5)], None),
    ("Magnalium", &[("Al", 50.0, 97.0), ("Mg", 3.0, 50.0)], None),
    ("Ti-6Al-4V", &[("Ti", 86.0, 92.0), ("Al", 5.0, 7.5), ("V", 3.0, 5.0)], None),
    ("Nitinol", &[("Ni", 50.0, 60.0), ("Ti", 40.0, 50.0)], None),
    // Iron's, nickel's, cobalt's.
    ("Kovar", &[("Fe", 50.0, 58.0), ("Ni", 27.0, 31.0), ("Co", 15.0, 19.0)], None),
    ("Alnico", &[("Fe", 30.0, 60.0), ("Al", 7.0, 13.0), ("Ni", 13.0, 28.0), ("Co", 5.0, 42.0), ("Cu", 0.0, 6.0)], None),
    ("Stainless steel", &[("Fe", 60.0, 82.0), ("Cr", 10.0, 30.0), ("Ni", 0.0, 15.0)], None),
    ("Ferrochrome", &[("Fe", 30.0, 50.0), ("Cr", 50.0, 70.0)], None),
    ("Invar", &[("Fe", 60.0, 70.0), ("Ni", 30.0, 40.0)], None),
    ("Inconel", &[("Ni", 50.0, 75.0), ("Cr", 14.0, 25.0), ("Fe", 5.0, 20.0)], None),
    ("Nichrome", &[("Ni", 60.0, 85.0), ("Cr", 15.0, 40.0)], None),
    ("Stellite", &[("Co", 45.0, 65.0), ("Cr", 25.0, 35.0), ("W", 2.0, 15.0)], None),
    ("Tungsten heavy alloy", &[("W", 88.0, 97.0), ("Ni", 2.0, 8.0), ("Fe", 0.0, 4.0), ("Cu", 0.0, 4.0)], None),
];

/// The usual name for a mixture, if it has one, and its real melting
/// point if the averaged one is far off.
fn common_name(c: &Comp) -> (&'static str, Option<f32>) {
    let pct = |sym: &str| METALS.iter().position(|m| m.symbol == sym).map_or(0.0, |k| c[k] as f32 * 100.0 / UNITS as f32);
    for &(name, parts, melt) in RECIPES {
        let fits = parts.iter().all(|&(s, lo, hi)| (lo..=hi).contains(&pct(s)));
        let listed: f32 = parts.iter().map(|&(s, _, _)| pct(s)).sum();
        if fits && listed >= 97.0 {
            return (name, melt);
        }
    }
    let p = parts(c);
    if p.iter().take(2).any(|&(k, _)| METALS[k].symbol == "Hg") {
        return ("Amalgam", None);
    }
    ("Alloy", None)
}

pub fn make(comp: Comp) -> Alloy {
    let f: Vec<f32> = comp.iter().map(|&p| p as f32 / UNITS as f32).collect();
    let mut inv_rho = 0.0;
    let mut inv_rho_l = 0.0;
    let (mut cp, mut k, mut melt, mut latent, mut eps, mut visc) = (0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
    let mut cp_l = 0.0;
    let mut col = [0.0f32; 3];
    let mut sq = 0.0;
    for (i, m) in METALS.iter().enumerate() {
        let x = f[i];
        if x == 0.0 {
            continue;
        }
        inv_rho += x / m.rho;
        inv_rho_l += x / m.rho_l;
        cp += x * m.cp;
        cp_l += x * m.cp_l;
        k += x * m.k;
        melt += x * m.melt;
        latent += x * m.latent;
        eps += x * m.eps;
        visc += x * m.visc;
        for c in 0..3 {
            col[c] += x * m.color[c] as f32;
        }
        sq += x * x;
    }
    let purity = f.iter().copied().fold(0.0, f32::max);
    // Mixed metals conduct heat much worse than pure ones, and melt lower
    // than the average of their metals (towards a eutectic).
    k /= 1.0 + 12.0 * (1.0 - purity);
    melt *= 1.0 - 0.2 * (1.0 - sq);
    let (name, real_melt) = common_name(&comp);
    if let Some(t) = real_melt {
        melt = t;
    }
    let name = name.to_string();
    // Bronze and brass are yellower than their copper.
    if name == "Brass" || name == "Bronze" {
        col = [col[0] * 1.05 + 10.0, col[1] * 1.1 + 12.0, col[2] * 0.8];
    }
    Alloy {
        comp,
        rho: 1.0 / inv_rho,
        weight_l: 1.0 / inv_rho_l,
        cp,
        cp_l,
        k,
        melt,
        latent,
        eps,
        visc,
        color: col.map(|c| c.clamp(0.0, 255.0) as u8),
        name,
    }
}

/// The named alloys to paint with: a typical make-up of each (percent).
pub const PRESETS: &[(&str, &[(&str, f32)])] = &[
    ("Galinstan", &[("Ga", 68.5), ("In", 21.5), ("Sn", 10.0)]),
    ("EGaIn", &[("Ga", 75.5), ("In", 24.5)]),
    ("NaK", &[("K", 78.0), ("Na", 22.0)]),
    ("Field's metal", &[("Bi", 32.5), ("In", 51.0), ("Sn", 16.5)]),
    ("Wood's metal", &[("Bi", 50.0), ("Pb", 26.5), ("Sn", 13.5), ("Cd", 10.0)]),
    ("Rose's metal", &[("Bi", 50.0), ("Pb", 25.0), ("Sn", 25.0)]),
    ("Solder", &[("Sn", 63.0), ("Pb", 37.0)]),
    ("Babbitt", &[("Sn", 89.0), ("Sb", 7.5), ("Cu", 3.5)]),
    ("Pewter", &[("Sn", 94.0), ("Sb", 4.0), ("Cu", 2.0)]),
    ("Type metal", &[("Pb", 82.0), ("Sb", 14.0), ("Sn", 4.0)]),
    ("Zamak", &[("Zn", 95.5), ("Al", 4.0), ("Mg", 0.5)]),
    ("Nordic gold", &[("Cu", 89.0), ("Al", 5.0), ("Zn", 5.0), ("Sn", 1.0)]),
    ("Gunmetal", &[("Cu", 88.0), ("Sn", 8.0), ("Zn", 4.0)]),
    ("Bronze", &[("Cu", 88.0), ("Sn", 12.0)]),
    ("Brass", &[("Cu", 70.0), ("Zn", 30.0)]),
    ("Constantan", &[("Cu", 55.0), ("Ni", 45.0)]),
    ("Cupronickel", &[("Cu", 75.0), ("Ni", 25.0)]),
    ("Monel", &[("Ni", 67.0), ("Cu", 33.0)]),
    ("Sterling silver", &[("Ag", 92.5), ("Cu", 7.5)]),
    ("Electrum", &[("Au", 50.0), ("Ag", 50.0)]),
    ("Rose gold", &[("Au", 75.0), ("Cu", 25.0)]),
    ("White gold", &[("Au", 75.0), ("Pd", 25.0)]),
    ("Platinum-iridium", &[("Pt", 90.0), ("Ir", 10.0)]),
    ("Duralumin", &[("Al", 94.0), ("Cu", 4.0), ("Mg", 1.0), ("Mn", 1.0)]),
    ("Magnalium", &[("Al", 70.0), ("Mg", 30.0)]),
    ("Ti-6Al-4V", &[("Ti", 90.0), ("Al", 6.0), ("V", 4.0)]),
    ("Nitinol", &[("Ni", 55.0), ("Ti", 45.0)]),
    ("Kovar", &[("Fe", 54.0), ("Ni", 29.0), ("Co", 17.0)]),
    ("Alnico", &[("Fe", 51.0), ("Al", 8.0), ("Ni", 14.0), ("Co", 24.0), ("Cu", 3.0)]),
    ("Stainless steel", &[("Fe", 74.0), ("Cr", 18.0), ("Ni", 8.0)]),
    ("Ferrochrome", &[("Fe", 35.0), ("Cr", 65.0)]),
    ("Invar", &[("Fe", 64.0), ("Ni", 36.0)]),
    ("Inconel", &[("Ni", 75.0), ("Cr", 17.0), ("Fe", 8.0)]),
    ("Nichrome", &[("Ni", 80.0), ("Cr", 20.0)]),
    ("Stellite", &[("Co", 60.0), ("Cr", 30.0), ("W", 10.0)]),
    ("Tungsten heavy alloy", &[("W", 93.0), ("Ni", 5.0), ("Fe", 2.0)]),
];

/// Preset k's make-up.
pub fn preset(k: usize) -> Comp {
    let mut f = [0.0f32; NMETALS];
    for &(sym, p) in PRESETS[k].1 {
        let m = METALS.iter().position(|m| m.symbol == sym).unwrap_or_else(|| panic!("no metal {sym}"));
        f[m] += p;
    }
    quantize(&f, 0.5)
}

/// Preset k as an alloy (its properties, for the palette).
pub fn preset_alloy(k: usize) -> &'static Alloy {
    static ALL: std::sync::OnceLock<Vec<Alloy>> = std::sync::OnceLock::new();
    &ALL.get_or_init(|| (0..PRESETS.len()).map(|k| make(preset(k))).collect())[k]
}

impl Alloys {
    pub fn id(&mut self, comp: Comp) -> u16 {
        if let Some(&i) = self.index.get(&comp) {
            return i;
        }
        if self.list.len() >= u16::MAX as usize {
            return 0;
        }
        let i = self.list.len() as u16;
        self.list.push(make(comp));
        self.index.insert(comp, i);
        i
    }

    #[inline]
    pub fn get(&self, id: u16) -> &Alloy {
        &self.list[(id as usize).min(self.list.len().saturating_sub(1))]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_preset_is_what_it_says() {
        for (k, (name, _)) in PRESETS.iter().enumerate() {
            let a = preset_alloy(k);
            assert_eq!(&a.name, name, "{}", describe(&a.comp));
            assert_eq!(a.comp.iter().map(|&u| u as u32).sum::<u32>(), UNITS);
        }
    }

    #[test]
    fn rounding_keeps_traces_on_average() {
        let mut f = [0.0; NMETALS];
        f[1] = 0.999;
        f[5] = 0.001;
        let n = 1000;
        let tin: u32 = (0..n).map(|k| quantize(&f, (k as f32 + 0.5) / n as f32)[5] as u32).sum();
        let mean = tin as f32 / n as f32;
        assert!((mean - 0.2).abs() < 0.02, "{mean}");
    }

    #[test]
    fn bronze() {
        let mut f = [0.0; NMETALS];
        f[1] = 0.88;
        f[5] = 0.12;
        let c = quantize(&f, 0.5);
        assert_eq!(c.iter().map(|&x| x as u32).sum::<u32>(), UNITS);
        let a = make(c);
        assert_eq!(a.name, "Bronze");
        assert!(a.melt > 1100.0 && a.melt < 1300.0, "{}", a.melt);
        assert!(a.k < 200.0);
        assert_eq!(describe(&c), "Cu 88 % · Sn 12 %");
    }

    fn named(parts: &[(&str, f32)]) -> Alloy {
        let mut f = [0.0; NMETALS];
        for &(s, x) in parts {
            f[METALS.iter().position(|m| m.symbol == s).unwrap()] = x;
        }
        make(quantize(&f, 0.5))
    }

    #[test]
    fn named_alloys_and_their_melting_points() {
        let g = named(&[("Ga", 68.5), ("In", 21.5), ("Sn", 10.0)]);
        assert_eq!(g.name, "Galinstan");
        assert!(g.melt < 273.0, "liquid below freezing: {}", g.melt);
        assert_eq!(named(&[("Na", 22.0), ("K", 78.0)]).name, "NaK");
        assert_eq!(named(&[("Bi", 50.0), ("Pb", 26.7), ("Sn", 13.3), ("Cd", 10.0)]).name, "Wood's metal");
        assert_eq!(named(&[("Fe", 70.0), ("Cr", 19.0), ("Ni", 11.0)]).name, "Stainless steel");
        assert_eq!(named(&[("Ni", 80.0), ("Cr", 20.0)]).name, "Nichrome");
        assert_eq!(named(&[("Ti", 90.0), ("Al", 6.0), ("V", 4.0)]).name, "Ti-6Al-4V");
        assert_eq!(named(&[("Al", 87.5), ("Mg", 12.5)]).name, "Magnalium");
        assert_eq!(named(&[("Cu", 65.0), ("Zn", 35.0)]).name, "Brass");
        assert_eq!(named(&[("Cu", 40.0), ("Fe", 30.0), ("Zn", 30.0)]).name, "Alloy");
    }
}
