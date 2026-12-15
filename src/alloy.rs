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
    pub k: f32,
    /// Melting point (K) and latent heat (J/kg).
    pub melt: f32,
    pub latent: f32,
    pub eps: f32,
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

/// The usual name for a mixture, if it has one.
fn common_name(c: &Comp) -> &'static str {
    let p = parts(c);
    let sym = |n: usize| p.get(n).map(|&(k, _)| METALS[k].symbol).unwrap_or("");
    let share = |n: usize| p.get(n).map(|&(_, s)| s).unwrap_or(0);
    // Two main metals making up nearly all of it.
    if (share(0) as u32 + share(1) as u32) * 100 >= 95 * UNITS {
        let pair = |a: &str, b: &str| (sym(0) == a && sym(1) == b) || (sym(0) == b && sym(1) == a);
        if pair("Cu", "Sn") && sym(0) == "Cu" {
            return "Bronze";
        }
        if pair("Cu", "Zn") && sym(0) == "Cu" {
            return "Brass";
        }
        if pair("Sn", "Pb") {
            return "Solder";
        }
        if pair("Au", "Ag") {
            return "Electrum";
        }
        if pair("Au", "Cu") && sym(0) == "Au" {
            return "Rose gold";
        }
        if pair("Ag", "Cu") && sym(0) == "Ag" && share(0) as u32 * 100 >= 90 * UNITS {
            return "Sterling silver";
        }
        if pair("Cu", "Ni") {
            return "Cupronickel";
        }
        if pair("Al", "Mg") {
            return "Magnalium";
        }
        if pair("Fe", "Ni") {
            return "Invar";
        }
        if pair("Pb", "Sn") || pair("Sn", "Cu") && sym(0) == "Sn" {
            return "Pewter";
        }
        if sym(1) == "Hg" || sym(0) == "Hg" {
            return "Amalgam";
        }
    }
    "Alloy"
}

fn make(comp: Comp) -> Alloy {
    let f: Vec<f32> = comp.iter().map(|&p| p as f32 / UNITS as f32).collect();
    let mut inv_rho = 0.0;
    let mut inv_rho_l = 0.0;
    let (mut cp, mut k, mut melt, mut latent, mut eps) = (0.0, 0.0, 0.0, 0.0, 0.0);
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
        k += x * m.k;
        melt += x * m.melt;
        latent += x * m.latent;
        eps += x * m.eps;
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
    let name = common_name(&comp).to_string();
    // Bronze and brass are yellower than their copper.
    if name == "Brass" || name == "Bronze" {
        col = [col[0] * 1.05 + 10.0, col[1] * 1.1 + 12.0, col[2] * 0.8];
    }
    Alloy {
        comp,
        rho: 1.0 / inv_rho,
        weight_l: 1.0 / inv_rho_l,
        cp,
        k,
        melt,
        latent,
        eps,
        color: col.map(|c| c.clamp(0.0, 255.0) as u8),
        name,
    }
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
}
