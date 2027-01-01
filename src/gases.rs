//! The gases in the air. Each open cell's gas is a mix: so much oxygen
//! (`World::o2`), so much of each of the gases here (`World::sp`, shares
//! of the cell's gas by amount), and nitrogen the rest. They travel with
//! the air (see `air`), spread through it and through the gaps of
//! powders, tint it, make it heavier or lighter (carbon dioxide pools,
//! helium rises), and react where they meet. One of these gases is never
//! a cell of its own: one made as a cell (painted, boiled, given off by a
//! reaction) is folded into the air where it is (`fold`).

use crate::mat::{self, Kind, Mat, *};
use crate::world::World;

/// How many gases the air carries besides oxygen and nitrogen.
pub const NS: usize = 21;
/// A cell's shares of each.
pub type Mix = [f32; NS];

/// The air's gases' shares in every world cell: a column a gas, kept only
/// while it's somewhere at other than the atmosphere's share (none: the
/// atmosphere's everywhere). The air step works on the columns there are.
#[derive(Clone, Default)]
pub struct Shares {
    n: usize,
    amb: Mix,
    col: [Vec<f32>; NS],
}

impl Shares {
    pub fn new(n: usize, amb: Mix) -> Shares {
        Shares { n, amb, col: Default::default() }
    }
    #[inline]
    pub fn len(&self) -> usize {
        self.n
    }
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.n == 0
    }
    /// The atmosphere's shares (what a missing column stands for).
    #[inline]
    pub fn amb(&self) -> &Mix {
        &self.amb
    }
    /// Cell i's share of gas k.
    #[inline]
    pub fn get(&self, i: usize, k: usize) -> f32 {
        let c = &self.col[k];
        if c.is_empty() { self.amb[k] } else { c[i] }
    }
    /// Set cell i's share of gas k (its column made if need be).
    #[inline]
    pub fn set(&mut self, i: usize, k: usize, v: f32) {
        if self.col[k].is_empty() {
            if v == self.amb[k] {
                return;
            }
            self.col[k] = vec![self.amb[k]; self.n];
        }
        self.col[k][i] = v;
    }
    /// Cell i's shares, all of them.
    pub fn mix(&self, i: usize) -> Mix {
        std::array::from_fn(|k| self.get(i, k))
    }
    /// Set cell i's shares.
    pub fn put(&mut self, i: usize, x: &Mix) {
        for k in 0..NS {
            self.set(i, k, x[k]);
        }
    }
    /// The sum of cell i's shares.
    pub fn sum(&self, i: usize) -> f32 {
        (0..NS).map(|k| self.get(i, k)).sum()
    }
    /// Scale all of cell i's shares by f.
    pub fn scale(&mut self, i: usize, f: f32) {
        for k in 0..NS {
            let v = self.get(i, k);
            if v != 0.0 {
                self.set(i, k, v * f);
            }
        }
    }
    /// Is gas k anywhere at other than the atmosphere's share (has it a
    /// column)?
    #[inline]
    pub fn has(&self, k: usize) -> bool {
        !self.col[k].is_empty()
    }
    /// The gases with columns.
    pub fn present(&self) -> Vec<usize> {
        (0..NS).filter(|&k| self.has(k)).collect()
    }
    /// Gas k's column (made if need be).
    pub fn col_mut(&mut self, k: usize) -> &mut Vec<f32> {
        if self.col[k].is_empty() {
            self.col[k] = vec![self.amb[k]; self.n];
        }
        &mut self.col[k]
    }
    /// Gas k's column, if it has one.
    #[inline]
    pub fn col(&self, k: usize) -> Option<&[f32]> {
        let c = &self.col[k];
        if c.is_empty() { None } else { Some(c) }
    }
    /// Drop gas k's column (it's at the atmosphere's share everywhere).
    pub fn drop_col(&mut self, k: usize) {
        self.col[k] = Vec::new();
    }
    /// Every cell the atmosphere's, as for `amb`.
    pub fn reset(&mut self, n: usize, amb: Mix) {
        *self = Shares::new(n, amb);
    }
    /// Does cell i's gas differ from the atmosphere's (by more than eps)?
    #[inline]
    pub fn differs(&self, i: usize, eps: f32) -> bool {
        (0..NS).any(|k| !self.col[k].is_empty() && (self.col[k][i] - self.amb[k]).abs() > eps)
    }
    /// Swap two cells' shares.
    pub fn swap(&mut self, a: usize, b: usize) {
        for c in self.col.iter_mut() {
            if !c.is_empty() {
                c.swap(a, b);
            }
        }
    }
    /// Cell `to` given cell `from`'s shares.
    pub fn copy(&mut self, from: usize, to: usize) {
        for c in self.col.iter_mut() {
            if !c.is_empty() {
                c[to] = c[from];
            }
        }
    }
    /// The cells (in order) whose shares differ from the atmosphere's.
    pub fn odd_cells(&self) -> Vec<usize> {
        (0..self.n).filter(|&i| self.differs(i, 0.0)).collect()
    }
}

/// The gases (material, extra), in the order of their shares. (Saved:
/// add to the end only.)
pub const SPECIES: [(Mat, u16); NS] = [
    (STEAM, 0),
    (CO2, 0),
    (CO, 0),
    (HYDROGEN, 0),
    (METHANE, 0),
    (PROPANE, 0),
    (AMMONIA, 0),
    (HCL_GAS, 0),
    (CHLORINE, 0),
    (SO2, 0),
    (SO2, 1),
    (NO2, 0),
    (HELIUM, 0),
    (ARGON, 0),
    (ALCOHOL_VAPOUR, 0),
    (ACETONE_VAPOUR, 0),
    (BROMINE_VAPOUR, 0),
    (REFRIGERANT_GAS, 0),
    (IODINE_VAPOUR, 0),
    (SIF4, 0),
    (HCN, 0),
];

/// Each gas's index in a mix.
pub mod s {
    pub const STEAM: usize = 0;
    pub const CO2: usize = 1;
    pub const CO: usize = 2;
    pub const H2: usize = 3;
    pub const CH4: usize = 4;
    pub const C3H8: usize = 5;
    pub const NH3: usize = 6;
    pub const HCL: usize = 7;
    pub const CL2: usize = 8;
    pub const SO2: usize = 9;
    pub const SO3: usize = 10;
    pub const NO2: usize = 11;
    pub const HE: usize = 12;
    pub const AR: usize = 13;
    pub const ALCOHOL: usize = 14;
    pub const ACETONE: usize = 15;
    pub const BR2: usize = 16;
    pub const REFRIGERANT: usize = 17;
    pub const I2: usize = 18;
    pub const SIF4: usize = 19;
    pub const HCN: usize = 20;
}

/// A gas in the air: one of the mix, oxygen, or nitrogen (the rest).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Gas {
    S(usize),
    O2,
    N2,
}

/// Which gas of the air material m (with extra `aux`) is, if it is one.
pub fn of(m: Mat, aux: u16) -> Option<Gas> {
    match m {
        OXYGEN => Some(Gas::O2),
        NITROGEN => Some(Gas::N2),
        SO2 if aux == 1 => Some(Gas::S(s::SO3)),
        _ => lut()[m as usize].map(Gas::S),
    }
}

/// Is m (as a cell) one of the air's gases?
#[inline]
pub fn carried(m: Mat) -> bool {
    m == OXYGEN || m == NITROGEN || lut()[m as usize].is_some()
}

fn lut() -> &'static [Option<usize>; crate::mat::MAX_MATS] {
    static T: std::sync::OnceLock<[Option<usize>; crate::mat::MAX_MATS]> = std::sync::OnceLock::new();
    T.get_or_init(|| {
        let mut t = [None; crate::mat::MAX_MATS];
        for (k, &(m, a)) in SPECIES.iter().enumerate() {
            if a == 0 {
                t[m as usize] = Some(k);
            }
        }
        t
    })
}

/// The material (and extra) of gas k.
#[inline]
pub fn mat_of(k: usize) -> (Mat, u16) {
    SPECIES[k]
}

pub fn name(g: Gas) -> &'static str {
    match g {
        Gas::S(s::SO3) => "Sulfur trioxide",
        Gas::S(k) => mat::get(SPECIES[k].0).name,
        Gas::O2 => "Oxygen",
        Gas::N2 => "Nitrogen",
    }
}

/// Density at room conditions (kg/m³), for what floats on what.
pub fn weight(g: Gas) -> f32 {
    match g {
        Gas::S(s::SO3) => 3.3,
        Gas::S(k) => mat::get(SPECIES[k].0).weight,
        Gas::O2 => 1.43,
        Gas::N2 => 1.25,
    }
}

/// The colour a cell full of it tints the air.
pub fn color(k: usize) -> [u8; 3] {
    match k {
        s::SO3 => [235, 235, 225],
        _ => mat::get(SPECIES[k].0).color,
    }
}

/// How strongly gas k tints the air (a full cell): the coloured ones
/// (chlorine, bromine, nitrogen dioxide, steam's haze) plainly, the rest
/// faintly, to be seen at all.
pub fn tint_strength(k: usize) -> f32 {
    match k {
        s::CL2 | s::BR2 | s::NO2 | s::I2 => 0.85,
        s::STEAM | s::SO3 => 0.5,
        _ => 0.3,
    }
}

/// The atmosphere's own mix (oxygen share, the rest's shares).
pub fn ambient(w: &World) -> (f32, Mix) {
    (w.settings.atmosphere.gas().o2, crate::world::ambient_mix(w.settings.atmosphere))
}

/// Each gas's weight (see `weight`), looked up once.
fn weights() -> &'static [f32; NS] {
    static W: std::sync::OnceLock<[f32; NS]> = std::sync::OnceLock::new();
    W.get_or_init(|| std::array::from_fn(|k| weight(Gas::S(k))))
}

/// Mean density of gas with these shares (kg/m³ at room conditions).
pub fn mean_weight(o2: f32, x: &Mix) -> f32 {
    let ws = weights();
    let mut rest = 1.0 - o2;
    let mut m = o2 * 1.43;
    for (k, &f) in x.iter().enumerate() {
        if f > 0.0 {
            m += f * ws[k];
            rest -= f;
        }
    }
    m + rest.max(0.0) * 1.25
}

/// Density of a cell's gas over the atmosphere's (`amb`, its mean
/// weight), at one temperature: heavier gas sinks through lighter.
#[inline]
pub fn heaviness(o2: f32, x: &Mix, amb: f32) -> f32 {
    mean_weight(o2, x) / amb.max(1e-6)
}

/// Share of cell i's gas that is g (0 where there's none).
pub fn share(w: &World, i: usize, g: Gas) -> f32 {
    if w.gd[i] <= 0.0 {
        return 0.0;
    }
    match g {
        Gas::S(k) => w.sp.get(i, k),
        Gas::O2 => w.o2[i],
        Gas::N2 => (1.0 - w.o2[i] - w.sp.sum(i)).max(0.0),
    }
}

/// How much of g cell i holds (cells' worth at the ambient temperature
/// and one atmosphere, as `gd`).
#[inline]
pub fn amount(w: &World, i: usize, g: Gas) -> f32 {
    w.gd[i].max(0.0) * share(w, i, g)
}

/// Moles of g in cell i (as `salts::MOL_PER_GD` counts).
pub fn mol(w: &World, i: usize, g: Gas) -> f32 {
    amount(w, i, g) * crate::salts::MOL_PER_GD
}

/// Can gas be added to cell i (open, with gas in it or room for it)?
#[inline]
pub fn holds(w: &World, i: usize) -> bool {
    w.slice == 0 && w.gd[i] >= 0.0 && mat::gas_open(w.mat[i]) && w.body[i] == 0
}

/// Add `amt` (cells' worth) of g at temperature t to cell i's gas,
/// mixing in (its heat too). False if the cell holds no gas.
pub fn add(w: &mut World, i: usize, g: Gas, amt: f32, t: f32) -> bool {
    if !holds(w, i) || !(amt > 0.0) {
        return false;
    }
    w.mark(i);
    let g0 = w.gd[i].max(0.0);
    let g1 = g0 + amt;
    let keep = g0 / g1;
    w.sp.scale(i, keep);
    w.o2[i] *= keep;
    w.soot[i] *= keep;
    match g {
        Gas::S(k) => {
            let v = w.sp.get(i, k) + amt / g1;
            w.sp.set(i, k, v);
        }
        Gas::O2 => w.o2[i] += amt / g1,
        Gas::N2 => {}
    }
    let t0 = w.t_gas_or_vapour(i).max(1.0);
    let tn = if w.settings.gas_heat { (g0 * t0 + amt * t.max(1.0)) / g1 } else { t0 };
    if mat::get(w.mat[i]).kind == Kind::Gas {
        w.t[i] = tn;
    } else {
        w.gt[i] = tn;
        if w.mat[i] == EMPTY {
            w.t[i] = tn;
        }
    }
    w.gd[i] = g1;
    w.pr[i] = g1 * tn / w.settings.ambient;
    true
}

/// Take up to `amt` of g out of cell i's gas; returns what was taken.
pub fn take(w: &mut World, i: usize, g: Gas, amt: f32) -> f32 {
    if w.slice != 0 || w.gd[i] <= 0.0 || !(amt > 0.0) {
        return 0.0;
    }
    let g0 = w.gd[i];
    let have = g0 * share(w, i, g);
    let a = amt.min(have);
    if a <= 0.0 {
        return 0.0;
    }
    w.mark(i);
    let g1 = g0 - a;
    if g1 <= 1e-6 * g0.max(1.0) {
        // (All of it: next to nothing left, shares as they were.)
        w.gd[i] = 0.0;
        w.pr[i] = 0.0;
        return a;
    }
    let up = g0 / g1;
    let taken = a / g1;
    for k in 0..NS {
        let f = w.sp.get(i, k);
        if f == 0.0 && g != Gas::S(k) {
            continue;
        }
        let v = if g == Gas::S(k) { f * up - taken } else { f * up };
        w.sp.set(i, k, v.clamp(0.0, 1.0));
    }
    w.o2[i] = if g == Gas::O2 { w.o2[i] * up - taken } else { w.o2[i] * up }.clamp(0.0, 1.0);
    w.soot[i] = (w.soot[i] * up).min(1.0);
    w.gd[i] = g1;
    w.pr[i] *= g1 / g0;
    true_shares(w, i);
    a
}

/// Keep cell i's shares from adding up past one (rounding).
fn true_shares(w: &mut World, i: usize) {
    let sum = w.o2[i] + w.sp.sum(i);
    if sum > 1.0 {
        let k = 1.0 / sum;
        w.o2[i] *= k;
        w.sp.scale(i, k);
    }
}

/// How much of g cell i and the open cells about it (8) hold.
pub fn near(w: &World, i: usize, g: Gas) -> f32 {
    let (x, y) = (i % w.w, i / w.w);
    let mut a = amount(w, i, g);
    for (dx, dy) in crate::motion::DIRS {
        if let Some(j) = w.nb(x, y, dx, dy) {
            a += amount(w, j, g);
        }
    }
    a
}

/// Take up to `amt` of g from cell i and the cells about it (the richest
/// first); returns what was taken.
pub fn take_near(w: &mut World, i: usize, g: Gas, amt: f32) -> f32 {
    let (x, y) = (i % w.w, i / w.w);
    let mut cells = [(0.0f32, usize::MAX); 9];
    cells[0] = (amount(w, i, g), i);
    for (k, (dx, dy)) in crate::motion::DIRS.into_iter().enumerate() {
        if let Some(j) = w.nb(x, y, dx, dy) {
            cells[k + 1] = (amount(w, j, g), j);
        }
    }
    cells.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut got = 0.0;
    for (a, j) in cells {
        if got >= amt || a <= 0.0 || j == usize::MAX {
            break;
        }
        got += take(w, j, g, amt - got);
    }
    got
}

/// Put `amt` of g at temperature t into the open cells about i (and i,
/// if `here`): into those holding gas, shared out. Returns what went in.
pub fn add_near(w: &mut World, i: usize, here: bool, g: Gas, amt: f32, t: f32) -> f32 {
    let (x, y) = (i % w.w, i / w.w);
    let mut to = [usize::MAX; 9];
    let mut n = 0;
    if here && holds(w, i) {
        to[n] = i;
        n += 1;
    }
    for (dx, dy) in crate::motion::DIRS {
        if let Some(j) = w.nb(x, y, dx, dy)
            && holds(w, j)
        {
            to[n] = j;
            n += 1;
        }
    }
    if n == 0 {
        return 0.0;
    }
    let each = amt / n as f32;
    for &j in &to[..n] {
        add(w, j, g, each, t);
    }
    amt
}

/// The whole world's amount of g (cells' worth), and of the cells of its
/// material (as dew waiting to drip, counted as gas).
pub fn total(w: &World, g: Gas) -> f32 {
    let mut a = 0.0f64;
    for i in 0..w.mat.len() {
        a += amount(w, i, g) as f64;
        if let Gas::S(k) = g
            && w.mat[i] == EMPTY
            && w.aux[i] == k as u16 + 1
        {
            a += w.fuel[i] as f64;
        }
    }
    a as f32
}

/// Total of g, in cells of it as a vapour cell would be (VAPOUR_GAS
/// cells' worth at its boiling point; at room temperature for gases that
/// don't condense here): for counting gas made.
pub fn cells(w: &World, g: Gas) -> f32 {
    total(w, g) / unit(g)
}

/// Cells' worth of gas a cell of its liquid (or solid) boils to: what a
/// vapour cell held as boiled (VAPOUR_GAS times an atmosphere at its
/// boiling point). As much again condenses back to a cell.
pub fn unit(g: Gas) -> f32 {
    let m = match g {
        Gas::S(k) => SPECIES[k].0,
        Gas::O2 => OXYGEN,
        Gas::N2 => NITROGEN,
    };
    let tb = match mat::get(m).down {
        Some(d) => d.t,
        None => 293.0,
    };
    crate::world::VAPOUR_GAS * 293.0 / tb.max(1.0)
}

/// Cells of the air's gases (painted, boiled off, given off by
/// reactions) folded into the air where they are: the cell is empty, its
/// gas that gas (as much as it held: VAPOUR_GAS cells' worth at its
/// temperature if it held none yet).
pub fn fold(w: &mut World) {
    // (Gases as particles, or in a vacuum with no air to carry them: gas
    // stays as cells.)
    if w.slice != 0 || !w.gas_flows() {
        return;
    }
    let lite = mat::lite();
    let amb = w.settings.ambient;
    for i in 0..w.mat.len() {
        let m = w.mat[i];
        if lite[m as usize].kind != Kind::Gas || !carried(m) || w.body[i] != 0 {
            continue;
        }
        let Some(g) = of(m, w.aux[i]) else { continue };
        let t = w.t[i].max(1.0);
        let a = if w.gd[i] > 0.0 { w.gd[i] } else { crate::world::VAPOUR_GAS * amb / t };
        w.clear_cell(i);
        w.t[i] = t;
        w.gt[i] = t;
        w.sp.put(i, &[0.0; NS]);
        w.o2[i] = 0.0;
        w.soot[i] = 0.0;
        match g {
            Gas::S(k) => {
                w.sp.set(i, k, 1.0);
            }
            Gas::O2 => w.o2[i] = 1.0,
            Gas::N2 => {}
        }
        w.gd[i] = a;
        w.pr[i] = a * t / amb;
    }
}

/// Cell i is closed (matter came into it): it holds no gas, nor shares of
/// any.
#[inline]
pub fn clear(w: &mut World, i: usize) {
    let amb = *w.sp.amb();
    w.sp.put(i, &amb);
}

/// What's in cell i's gas, the most first, for the inspector ("Carbon
/// dioxide 40 %, ...", leaving out nitrogen and oxygen at their usual
/// shares).
pub fn describe(w: &World, i: usize) -> Vec<(&'static str, f32)> {
    let mut v: Vec<(&'static str, f32)> = Vec::new();
    if w.gd[i] <= 0.0 {
        return v;
    }
    for k in 0..NS {
        let f = w.sp.get(i, k);
        if f >= 0.005 {
            v.push((name(Gas::S(k)), f));
        }
    }
    v.push(("Oxygen", w.o2[i]));
    v.push(("Nitrogen", share(w, i, Gas::N2)));
    v.retain(|x| x.1 >= 0.005);
    v.sort_by(|a, b| b.1.total_cmp(&a.1));
    v
}

/// The colour cell i's gases tint the air, and how strongly (0..1).
pub fn tint(w: &World, i: usize) -> Option<([f32; 3], f32)> {
    if w.gd[i] <= 0.0 {
        return None;
    }
    let x = w.sp.mix(i);
    let (mut c, mut a) = ([0.0f32; 3], 0.0f32);
    let dense = (w.pr[i]).clamp(0.3, 3.0);
    for k in 0..NS {
        let f = x[k];
        if f < 0.002 {
            continue;
        }
        let s = f * tint_strength(k) * dense;
        let col = color(k);
        for q in 0..3 {
            c[q] += s * col[q] as f32;
        }
        a += s;
    }
    if a <= 0.0 {
        return None;
    }
    Some((c.map(|v| v / a), a.min(0.9)))
}

/// Gas k's short name (its formula, mostly).
pub fn formula(k: usize) -> &'static str {
    const F: [&str; NS] = ["H₂O", "CO₂", "CO", "H₂", "CH₄", "C₃H₈", "NH₃", "HCl", "Cl₂", "SO₂", "SO₃", "NO₂", "He", "Ar", "ethanol", "acetone", "Br₂", "refrigerant", "I₂", "SiF₄", "HCN"];
    F[k]
}

// ---- Dew: vapour condensing, gathered in a cell till it's a drop ----
//
// An empty cell where a vapour is condensing keeps what has condensed
// (its `fuel`, in cells' worth of the gas; `aux`: which gas, plus one)
// till there is a cell of its liquid (`unit`), which it then becomes; in
// gas that no longer holds it so, it goes back into the gas.

/// The dew in cell i: (the liquid's name, how far to a cell of it).
pub fn dew_of(w: &World, i: usize) -> Option<(&'static str, f32)> {
    if w.mat[i] != EMPTY || w.aux[i] == 0 || w.aux[i] as usize > NS {
        return None;
    }
    let k = w.aux[i] as usize - 1;
    let d = mat::get(SPECIES[k].0).down?;
    Some((mat::get(d.to).name, (w.fuel[i] / unit(Gas::S(k))).clamp(0.0, 1.0)))
}

/// How dew in cell i looks: the liquid's colour, and how much of it.
pub fn dew_look(w: &World, i: usize) -> Option<([f32; 3], f32)> {
    if w.mat[i] != EMPTY || w.aux[i] == 0 || w.aux[i] as usize > NS {
        return None;
    }
    let k = w.aux[i] as usize - 1;
    let d = mat::get(SPECIES[k].0).down?;
    let c = mat::get(d.to).color;
    let f = (w.fuel[i] / unit(Gas::S(k))).clamp(0.0, 1.0);
    Some((c.map(|v| v as f32 / 255.0), 0.15 + 0.5 * f))
}

/// Where gas k condenses at a partial pressure of p atm: (what to, at what
/// temperature, its latent heat J/kg, the Clausius–Clapeyron curve's
/// (T₀, L·M/R) for the pressure it holds at a temperature). None: it
/// doesn't, here.
fn dew_point(k: usize, p: f32) -> Option<(Mat, f32, f32, (f32, f32))> {
    let m = SPECIES[k].0;
    if m == CO2 {
        // (Below CO₂'s triple point straight to dry ice; above, liquid.)
        return Some(if p >= CO2_TRIPLE_P {
            (LIQUID_CO2, crate::world::co2_boils(p), 348e3, (CO2_TRIPLE_T, 348e3 * 0.044 / R_GAS))
        } else {
            (DRY_ICE, crate::world::co2_sublimes(p), 571e3, (194.7, 571e3 * 0.044 / R_GAS))
        });
    }
    if k == s::SO3 {
        return None;
    }
    let x = mat::get(m);
    let d = x.down?;
    let molar = if x.molar > 0.0 { x.molar } else { x.weight * R_GAS * 293.0 / 101_325.0 };
    Some((d.to, mat::boils_at(d.t, d.latent, molar, p), d.latent, (d.t, d.latent * molar / R_GAS)))
}

/// The pressure (atm) gas holds at T on the curve (T₀, b): above it, it
/// condenses.
fn holds_at((t0, b): (f32, f32), t: f32) -> f32 {
    (b * (1.0 / t0 - 1.0 / t.max(1.0))).clamp(-30.0, 10.0).exp()
}

/// Vapours condensing as dew on cold surfaces, and dew going back to
/// vapour (see `dew_of`). An open cell beside something (a wall, a pipe, a
/// liquid) colder than the dew point of a vapour in it gathers dew, no
/// further than the vapour's share is more than the gas holds at the
/// surface's temperature, and as fast as the surface takes the heat it
/// gives off (it warms: a condenser needs cooling). Dew beside more dew
/// runs into it, a drop gathering, and a drop that's a cell's worth is a
/// cell of the liquid (and runs off). Dew in gas warmer than its dew point
/// goes back to vapour, cooling it. (Vapour in open air, with nothing to
/// condense on, stays vapour.)
pub fn condense(w: &mut World) {
    if w.slice != 0 || !w.gas_flows() {
        return;
    }
    let cg = w.gas_capacity().max(1e-9);
    let heat_on = w.settings.gas_heat;
    let amb = w.settings.ambient;
    let pa = w.settings.pressure;
    let lite = mat::lite();
    w.each_awake(|w, i| {
        if w.mat[i] != EMPTY || w.gd[i] <= 0.0 {
            return;
        }
        let dew = w.aux[i] as usize;
        if dew > NS {
            return;
        }
        // The coldest surface beside it.
        let (x0, y0) = (i % w.w, i / w.w);
        let mut surf: Option<usize> = None;
        for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            if let Some(j) = w.nb(x0, y0, dx, dy)
                && !lite[w.mat[j] as usize].open
                && w.mat[j] != EMPTY
                && surf.is_none_or(|s| w.t[j] < w.t[s])
            {
                surf = Some(j);
            }
        }
        if surf.is_none() && dew == 0 {
            return;
        }
        for k in 0..NS {
            let x = w.sp.get(i, k);
            if dew != 0 && dew != k + 1 {
                continue;
            }
            if x < 1e-4 && dew != k + 1 {
                continue;
            }
            let p = w.pr[i] * pa;
            let Some((to, tc, latent, curve)) = dew_point(k, (p * x).max(1e-6)) else { continue };
            let per = mat::get(to).rho * mat::VOL / unit(Gas::S(k));
            let g = w.gd[i];
            let t_gas = if heat_on { w.gt[i] } else { amb };
            if let Some(j) = surf
                && w.t[j] < tc
                && x >= 1e-4
            {
                // On the cold surface: what's more than the gas holds at
                // its temperature, as fast as it takes the heat.
                let ts = w.t[j];
                let over = g * (x - (holds_at(curve, ts) / p.max(1e-6)).min(1.0)).max(0.0);
                let cap = w.cap(j).max(1e-9);
                let by_heat = 0.5 * cap * (tc - ts) / (latent * per);
                let a = over.min(by_heat).min(0.5 * g * x);
                if a > 1e-7 {
                    let got = take(w, i, Gas::S(k), a);
                    w.aux[i] = k as u16 + 1;
                    w.fuel[i] = if dew == k + 1 { w.fuel[i] + got } else { got };
                    w.t[j] += got * per * latent / cap;
                    w.mark(j);
                }
            } else if dew == k + 1 && t_gas > tc && surf.is_none_or(|j| w.t[j] > tc) {
                // Back to vapour, cooling the gas.
                let by_heat = if heat_on { g * cg * (t_gas - tc) / (latent * per) } else { w.fuel[i] };
                let a = w.fuel[i].min(by_heat.max(0.0));
                if a > 0.0 {
                    w.fuel[i] -= a;
                    add(w, i, Gas::S(k), a, t_gas);
                    if heat_on && w.gd[i] > 0.0 {
                        w.gt[i] = (w.gt[i] - a * per * latent / (w.gd[i] * cg)).max(1.0);
                        w.t[i] = w.gt[i];
                    }
                }
                if w.fuel[i] <= 1e-6 {
                    w.aux[i] = 0;
                    w.fuel[i] = 1.0;
                    return;
                }
            }
            if w.aux[i] as usize != k + 1 {
                return;
            }
            // Dew runs into the most dew beside it (more than its own).
            let mut best: Option<usize> = None;
            for (dx, dy) in crate::motion::DIRS {
                if let Some(j) = w.nb(x0, y0, dx, dy)
                    && w.mat[j] == EMPTY
                    && w.aux[j] == w.aux[i]
                    && w.fuel[j] >= w.fuel[i]
                    && best.is_none_or(|b| w.fuel[j] > w.fuel[b])
                {
                    best = Some(j);
                }
            }
            if let Some(j) = best {
                w.fuel[j] += w.fuel[i];
                w.aux[i] = 0;
                w.fuel[i] = 1.0;
                w.mark(j);
                drop_if_full(w, j, k, to);
                return;
            }
            drop_if_full(w, i, k, to);
            return;
        }
    });
}

/// Dew in cell i (of gas k) a cell's worth or more: a cell of liquid `to`
/// (the rest back into the gas about it).
fn drop_if_full(w: &mut World, i: usize, k: usize, to: Mat) {
    let u = unit(Gas::S(k));
    if w.fuel[i] < u {
        return;
    }
    let left = w.fuel[i] - u;
    let t = w.gt[i];
    // (The temperature of what it condensed on, near enough: no warmer
    // than its dew point at one atmosphere.)
    let tl = t.min(mat::get(SPECIES[k].0).down.map_or(t, |d| d.t));
    w.aux[i] = 0;
    w.fuel[i] = 1.0;
    w.displace_gas(i);
    w.set(i, to, tl);
    if left > 0.0 {
        add_near(w, i, false, Gas::S(k), left, tl);
    }
}

/// Is cell i's gas other than the atmosphere's (a gas, not just air): a
/// pump moves it.
pub fn foreign(w: &World, i: usize) -> bool {
    if w.gd[i] <= 0.0 || w.mat[i] != EMPTY {
        return false;
    }
    let (o2, amb) = ambient(w);
    (w.o2[i] - o2).abs() > 0.05 || (0..NS).any(|k| (w.sp.get(i, k) - amb[k]).abs() > 0.02)
}

/// Move `amt` of cell a's gas (as it is mixed) into cell b, mixing in
/// there (its heat too). Returns what moved.
pub fn move_gas(w: &mut World, a: usize, b: usize, amt: f32) -> f32 {
    if !holds(w, b) || w.gd[a] <= 0.0 {
        return 0.0;
    }
    let amt = amt.min(w.gd[a]);
    if amt <= 0.0 {
        return 0.0;
    }
    w.mark(a);
    w.mark(b);
    let (ga, gb) = (w.gd[a], w.gd[b].max(0.0));
    let gn = gb + amt;
    let (kb, ka) = (gb / gn, amt / gn);
    w.o2[b] = w.o2[b] * kb + w.o2[a] * ka;
    w.soot[b] = w.soot[b] * kb + w.soot[a] * ka;
    for k in 0..NS {
        let v = w.sp.get(b, k) * kb + w.sp.get(a, k) * ka;
        w.sp.set(b, k, v);
    }
    let (ta, tb) = (w.t_gas_or_vapour(a).max(1.0), w.t_gas_or_vapour(b).max(1.0));
    let tn = if w.settings.gas_heat { tb * kb + ta * ka } else { tb };
    if mat::get(w.mat[b]).kind == Kind::Gas {
        w.t[b] = tn;
    } else {
        w.gt[b] = tn;
        if w.mat[b] == EMPTY {
            w.t[b] = tn;
        }
    }
    w.gd[b] = gn;
    w.pr[b] = gn * tn / w.settings.ambient;
    w.gd[a] = ga - amt;
    w.pr[a] *= (ga - amt) / ga;
    amt
}

/// Cell i's whole gas pushed into the open cell beside it holding the
/// least (so the cell can take something else). False if there's none.
pub fn evict(w: &mut World, i: usize) -> bool {
    if w.gd[i] <= 0.0 {
        return true;
    }
    let (x, y) = (i % w.w, i / w.w);
    let to = [(1, 0), (-1, 0), (0, 1), (0, -1)]
        .iter()
        .filter_map(|&(dx, dy)| w.nb(x, y, dx, dy))
        .filter(|&j| w.mat[j] == EMPTY && holds(w, j))
        .min_by(|&a, &b| w.gd[a].total_cmp(&w.gd[b]));
    let Some(j) = to else { return false };
    let g = w.gd[i];
    move_gas(w, i, j, g);
    w.gd[i] = 0.0;
    w.pr[i] = 0.0;
    true
}

/// How much of gas m there is in the air (cells' worth, as `gd`): of
/// oxygen and nitrogen, more than the air holds; sulfur dioxide counting
/// the trioxide. (Not counting cells of it.)
pub fn made(w: &World, m: Mat) -> f32 {
    made_by(w, m, |_| 1.0)
}

/// The same, as the room it takes up at an atmosphere where it is (hot
/// gas taking more): cells' worth at the ambient temperature.
pub fn made_volume(w: &World, m: Mat) -> f32 {
    let amb = w.settings.ambient.max(1.0);
    made_by(w, m, |i| w.gt[i].max(1.0) / amb)
}

fn made_by(w: &World, m: Mat, f: impl Fn(usize) -> f32) -> f32 {
    match of(m, 0) {
        Some(Gas::S(k)) => {
            let mut a = 0.0f64;
            for i in 0..w.mat.len() {
                let mut x = w.sp.get(i, k);
                if k == s::SO2 {
                    x += w.sp.get(i, s::SO3);
                }
                let mut v = w.gd[i].max(0.0) * x;
                if w.mat[i] == EMPTY && (w.aux[i] == k as u16 + 1 || (k == s::SO2 && w.aux[i] == s::SO3 as u16 + 1)) {
                    v += w.fuel[i];
                }
                if v > 0.0 {
                    a += (v * f(i)) as f64;
                }
            }
            a as f32
        }
        Some(g) => {
            let (amb_o2, amb) = ambient(w);
            let amb_g = if g == Gas::O2 { amb_o2 } else { (1.0 - amb_o2 - amb.iter().sum::<f32>()).max(0.0) };
            (0..w.mat.len()).map(|i| ((amount(w, i, g) - w.gd[i].max(0.0) * amb_g) * f(i)) as f64).sum::<f64>().max(0.0) as f32
        }
        None => 0.0,
    }
}
