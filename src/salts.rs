//! Ions and their salts: which pairs of ions exist, how well they
//! dissolve, what heat does to their crystals, how many moles a cell
//! holds.
//!
//! A solution here is a cation (a metal, in one of its oxidation states;
//! hydrogen, making it an acid; or ammonium) with an anion (sulfate,
//! chloride, nitrate, hydroxide, carbonate, nitrite, sulfite, aluminate or
//! zincate), so one table covers acids, bases and salts alike: hydrochloric
//! acid is H⁺ with Cl⁻, lye Na⁺ with OH⁻, salt water Na⁺ with Cl⁻. When two
//! solutions meet, their ions may pair up the other way round, and do if
//! one of the new pairs can't stay dissolved: H⁺ and OH⁻ are water
//! (neutralising), Ag⁺ and Cl⁻ silver chloride (a precipitate), H⁺ and CO₃²⁻
//! carbonic acid, which fizzes off as carbon dioxide (see `acid`).
//!
//! Solubilities are grams of the (anhydrous) salt in 100 g of water at
//! 20 °C and 100 °C (handbook values, rounded; copper sulfate's are of the
//! blue pentahydrate it crystallises as), linear in between. A few go the
//! other way (lithium sulfate, gypsum, slaked lime: less hot).
//!
//! Heated, the crystals of most nitrates break down to the metal's oxide
//! and brown nitrogen dioxide (silver's to silver itself; sodium's and
//! potassium's to their nitrites, giving off oxygen); sulfates, far
//! hotter, to the oxide and sulfur trioxide; carbonates to the oxide and
//! carbon dioxide; hydroxides to the oxide and steam (blue copper
//! hydroxide goes black); gold and platinum chlorides give back the metal
//! and chlorine; ammonium salts go off entirely as gas (ammonium nitrate
//! to nitrogen, oxygen and steam, letting out heat). Some lose their water
//! of crystallisation first and change colour: blue copper sulfate goes
//! white, pink cobalt chloride blue, green nickel chloride yellow.

use crate::mat::{self, Mat, METALS, METAL_BOIL};

/// Anions (bits 4-8 of a solution's or salt's extra).
pub mod an {
    pub const SULFATE: u16 = 0;
    pub const CHLORIDE: u16 = 1;
    pub const NITRATE: u16 = 2;
    pub const HYDROXIDE: u16 = 3;
    pub const CARBONATE: u16 = 4;
    pub const NITRITE: u16 = 5;
    /// Al(OH)₄⁻, what lye makes of aluminium.
    pub const ALUMINATE: u16 = 6;
    /// Zn(OH)₄²⁻.
    pub const ZINCATE: u16 = 7;
    /// Nitrate and chloride together: aqua regia's (with H⁺ only).
    pub const AQUA: u16 = 8;
    pub const SULFITE: u16 = 9;
    /// O²⁻: oxides, only as solids being dissolved.
    pub const OXIDE: u16 = 10;
    /// Sulfide (S²⁻): solids only, the ores (galena, cinnabar...).
    pub const SULFIDE: u16 = 11;
    pub const BROMIDE: u16 = 12;
    pub const IODIDE: u16 = 13;
    /// F⁻: hydrofluoric acid etches glass (to silicon tetrafluoride) and
    /// takes the metals other acids can't (titanium, zirconium, niobium,
    /// tantalum: as their fluoro-complexes).
    pub const FLUORIDE: u16 = 14;
    /// CN⁻: with air, dissolves gold and silver (as their cyanide
    /// complexes); with acid, hydrogen cyanide.
    pub const CYANIDE: u16 = 15;
    /// CrO₄²⁻ (yellow); acid makes it dichromate.
    pub const CHROMATE: u16 = 16;
    /// Cr₂O₇²⁻ (orange); lye makes it chromate again.
    pub const DICHROMATE: u16 = 17;
    /// MnO₄⁻ (purple): oxidises.
    pub const PERMANGANATE: u16 = 18;
    /// Dimethylglyoximate: nickel's (red) and palladium's (yellow) are
    /// insoluble, nothing else's forms.
    pub const DMG: u16 = 19;
    /// A metal's ammine complex with its hydroxide ([Cu(NH₃)₄](OH)₂): what
    /// ammonia water dissolves of copper's, nickel's, cobalt's, zinc's,
    /// cadmium's and silver's hydroxides (and silver chloride).
    pub const AMMINE: u16 = 20;
    pub const COUNT: u16 = 21;
}
use an::*;

/// A cation: hydrogen (an acid), ammonium, or metal k (in its higher
/// oxidation state if the flag: iron(III), chromium(III), tin(IV)).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Cat {
    H,
    Nh4,
    M(usize, bool),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Pair {
    pub c: Cat,
    pub a: u16,
}

impl Pair {
    pub const fn new(c: Cat, a: u16) -> Pair {
        Pair { c, a }
    }
    pub fn metal(k: usize, a: u16) -> Pair {
        Pair { c: Cat::M(k, false), a }
    }
}

// ---- The extra: cation bits 10-15 (copper 0, as painted), higher state
// bit 9, anion bits 4-8; bit 0 is a crystal's "dry". ----

const H_CODE: u16 = 63;
const NH4_CODE: u16 = 62;
pub const HIGH: u16 = 1 << 9;
pub const DRY: u16 = 1;
/// The bits of an extra that say what it is.
pub const IDENT: u16 = 0xfff0;

fn cat_bits(k: usize) -> u16 {
    (match k {
        0 => 1,
        1 => 0,
        k => k,
    }) as u16
}

pub fn encode(p: Pair) -> u16 {
    let (c, high) = match p.c {
        Cat::H => (H_CODE, false),
        Cat::Nh4 => (NH4_CODE, false),
        Cat::M(k, h) => (cat_bits(k), h && has_high(k)),
    };
    c << 10 | if high { HIGH } else { 0 } | (p.a.min(COUNT - 1)) << 4
}

pub fn decode(aux: u16) -> Pair {
    let c = aux >> 10;
    let cat = match c {
        H_CODE => Cat::H,
        NH4_CODE => Cat::Nh4,
        c => {
            let k = (match c as usize {
                0 => 1,
                1 => 0,
                c => c,
            })
            .min(mat::NMETALS - 1);
            Cat::M(k, aux & HIGH != 0 && has_high(k))
        }
    };
    Pair { c: cat, a: ((aux >> 4) & 0x1f).min(COUNT - 1) }
}

fn sym(k: usize) -> &'static str {
    METALS[k].symbol
}

pub fn metal_index(s: &str) -> usize {
    METALS.iter().position(|m| m.symbol == s).unwrap_or(0)
}

/// Metals with two common oxidation states here.
pub fn has_high(k: usize) -> bool {
    matches!(sym(k), "Fe" | "Cr" | "Sn" | "Ce")
}

/// A cation's charge.
pub fn charge(c: Cat) -> u32 {
    match c {
        Cat::H | Cat::Nh4 => 1,
        Cat::M(k, high) => match (sym(k), high) {
            ("Fe", false) | ("Cr", false) | ("Sn", false) => 2,
            ("Fe", true) | ("Cr", true) | ("Ce", false) => 3,
            ("Sn", true) | ("Ce", true) => 4,
            ("Pt", _) => 4,
            ("Au", _) => 3,
            ("Hg", _) => 2,
            _ => crate::acid::reactivity(k).valence as u32,
        },
    }
}

/// An anion's charge.
pub fn an_charge(a: u16) -> u32 {
    match a {
        SULFATE | CARBONATE | ZINCATE | SULFITE | OXIDE | SULFIDE | CHROMATE | DICHROMATE => 2,
        _ => 1,
    }
}

fn cat_mass(c: Cat) -> f32 {
    match c {
        Cat::H => 0.001,
        Cat::Nh4 => 0.018,
        Cat::M(k, _) => METAL_BOIL[k].2,
    }
}

fn an_mass(a: u16) -> f32 {
    match a {
        SULFATE => 0.09606,
        CHLORIDE => 0.03545,
        NITRATE => 0.06201,
        HYDROXIDE => 0.01701,
        CARBONATE => 0.06001,
        NITRITE => 0.04601,
        ALUMINATE => 0.09503,
        ZINCATE => 0.13345,
        AQUA => 0.05,
        SULFITE => 0.08006,
        SULFIDE => 0.03206,
        BROMIDE => 0.0799,
        IODIDE => 0.1269,
        FLUORIDE => 0.019,
        CYANIDE => 0.026,
        CHROMATE => 0.116,
        DICHROMATE => 0.216,
        PERMANGANATE => 0.1189,
        DMG => 0.1151,
        // (OH⁻ and two ammonias a charge.)
        AMMINE => 0.051,
        _ => 0.016,
    }
}

fn gcd(a: u32, b: u32) -> u32 {
    if b == 0 { a } else { gcd(b, a % b) }
}

/// Cations and anions in one formula (Al₂(SO₄)₃: 2 and 3), and its
/// charge (equivalents: 6).
pub fn formula(p: Pair) -> (f32, f32, f32) {
    let (v, c) = (charge(p.c), an_charge(p.a));
    let l = v / gcd(v, c) * c;
    ((l / v) as f32, (l / c) as f32, l as f32)
}

/// Molar mass of a formula of the salt (kg/mol).
pub fn molar(p: Pair) -> f32 {
    let (nc, na, _) = formula(p);
    // (Copper sulfate's figures are of the pentahydrate.)
    let water = if p.a == SULFATE && p.c == Cat::M(1, false) { 5.0 * 0.018 } else { 0.0 };
    nc * cat_mass(p.c) + na * an_mass(p.a) + water
}

// ---- What each pair is ----

/// What a salt's crystals leave when heat breaks them down.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Leaves {
    Oxide,
    Metal,
    /// Another salt of the same metal (a nitrate its nitrite).
    Salt(u16),
    /// Nothing: it all goes off as gas (ammonium salts).
    Gas,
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

/// What a pair of ions is.
#[derive(Clone, Copy, Debug)]
pub enum Kind {
    /// H⁺ and OH⁻ (or O²⁻): water.
    Water,
    /// An acid: never crystallises; holds up to `cap` (eq/L: concentrated).
    Acid { cap: f32 },
    /// A salt (or base), as crystals when there's too much.
    Salt(Salt),
    /// Held up to cap (eq/L at 20 and 100 °C); past it, gas comes off
    /// (`per_eq` moles of it an equivalent): carbonic acid, ammonia water.
    Volatile { cap20: f32, cap100: f32, gas: Mat, per_eq: f32 },
    /// Can't exist in water: falls apart to the hydroxide of cation `c`
    /// (`per_eq` moles of it an equivalent) and gas (aluminium carbonate:
    /// aluminium hydroxide and carbon dioxide; acid in aluminate: the
    /// hydroxide and water).
    Hydrolyses { c: Cat, per_eq: f32, gas: Option<(Mat, f32)> },
}

const WHITE: [u8; 3] = [236, 236, 232];
const YELLOW_CR: [u8; 3] = [245, 215, 40];
const ORANGE_CR: [u8; 3] = [245, 135, 30];
const PURPLE_MN: [u8; 3] = [130, 20, 140];
const CLEAR: [u8; 3] = [205, 212, 220];

const fn s(s20: f32, s100: f32, rho: f32, sol: [u8; 3], crystal: [u8; 3]) -> Salt {
    Salt { s20, s100, rho, breaks: None, dries: None, sol, crystal }
}

/// White, dissolving clear.
const fn w(s20: f32, s100: f32, rho: f32) -> Salt {
    s(s20, s100, rho, CLEAR, WHITE)
}

const fn breaks(mut x: Salt, t: f32, l: Leaves) -> Salt {
    x.breaks = Some((t, l));
    x
}

const fn dries(mut x: Salt, t: f32, c: [u8; 3]) -> Salt {
    x.dries = Some((t, c));
    x
}

/// Insoluble (a hydroxide, a carbonate...): next to nothing dissolves.
const fn ins(rho: f32, c: [u8; 3], t: f32, l: Leaves) -> Salt {
    breaks(s(0.0001, 0.0001, rho, CLEAR, c), t, l)
}

use Leaves::{Gas, Metal, Oxide};

/// What pair p is, if there's such a thing. (Looked up once for every
/// pair, then from the table.)
pub fn kind(p: Pair) -> Option<Kind> {
    static T: std::sync::LazyLock<Vec<Option<Kind>>> = std::sync::LazyLock::new(|| {
        let mut v = Vec::with_capacity(KIND_CATS * COUNT as usize);
        for c in 0..KIND_CATS {
            let cat = match c {
                0 => Cat::H,
                1 => Cat::Nh4,
                c => Cat::M((c - 2) / 2, (c - 2) % 2 == 1),
            };
            for a in 0..COUNT {
                v.push(kind_of(Pair::new(cat, a)));
            }
        }
        v
    });
    if p.a >= COUNT {
        return None;
    }
    let c = match p.c {
        Cat::H => 0,
        Cat::Nh4 => 1,
        Cat::M(k, h) if k < mat::NMETALS => 2 + 2 * k + h as usize,
        Cat::M(..) => return None,
    };
    T[c * COUNT as usize + p.a as usize]
}

const KIND_CATS: usize = 2 + 2 * mat::NMETALS;

fn kind_of(p: Pair) -> Option<Kind> {
    let a = p.a;
    let (k, high) = match p.c {
        Cat::H => {
            return Some(match a {
                HYDROXIDE | OXIDE => Kind::Water,
                // Concentrated: 37 % hydrochloric, 98 % sulfuric, 68 %
                // nitric.
                CHLORIDE => Kind::Acid { cap: 12.0 },
                SULFATE => Kind::Acid { cap: 36.8 },
                NITRATE => Kind::Acid { cap: 15.0 },
                AQUA => Kind::Acid { cap: 13.0 },
                // Carbonic acid: what water holds of carbon dioxide (an
                // atmosphere's worth: ~1.7 g a litre cold).
                CARBONATE => Kind::Volatile { cap20: 0.08, cap100: 0.02, gas: mat::CO2, per_eq: 0.5 },
                // Sulfurous acid: sulfur dioxide in water (~10 % cold).
                SULFITE => Kind::Volatile { cap20: 3.0, cap100: 0.3, gas: mat::SO2, per_eq: 0.5 },
                // Nitrous acid falls apart (to nitrogen oxides).
                NITRITE => Kind::Volatile { cap20: 0.05, cap100: 0.0, gas: mat::NO2, per_eq: 0.5 },
                ALUMINATE => Kind::Hydrolyses { c: Cat::M(metal_index("Al"), false), per_eq: 1.0, gas: None },
                ZINCATE => Kind::Hydrolyses { c: Cat::M(metal_index("Zn"), false), per_eq: 0.5, gas: None },
                // Concentrated: 48 % hydrobromic, 57 % hydroiodic, 48 %
                // hydrofluoric.
                BROMIDE => Kind::Acid { cap: 8.9 },
                IODIDE => Kind::Acid { cap: 7.6 },
                FLUORIDE => Kind::Acid { cap: 27.6 },
                // Hydrogen cyanide boils at 26 °C: acid on a cyanide sets it
                // free as gas.
                CYANIDE => Kind::Volatile { cap20: 1.0, cap100: 0.0, gas: mat::HCN, per_eq: 1.0 },
                _ => return None,
            });
        }
        Cat::Nh4 => {
            return Some(match a {
                // Ammonia water: 28 % cold, little left boiling.
                HYDROXIDE => Kind::Volatile { cap20: 14.8, cap100: 1.0, gas: mat::AMMONIA, per_eq: 1.0 },
                CHLORIDE => Kind::Salt(breaks(w(37.2, 77.3, 1.53), 611.0, Gas)),
                SULFATE => Kind::Salt(breaks(w(75.4, 103.8, 1.77), 553.0, Gas)),
                // Very soluble; hot, it goes off to nitrogen, oxygen and
                // steam.
                NITRATE => Kind::Salt(breaks(w(192.0, 871.0, 1.72), 483.0, Gas)),
                // Smelling salts: going off from ~60 °C.
                CARBONATE => Kind::Salt(breaks(w(100.0, 100.0, 1.50), 331.0, Gas)),
                // (Warmed, nitrogen and steam: how nitrogen is made in the
                // lab.)
                NITRITE => Kind::Salt(breaks(w(118.0, 160.0, 1.69), 333.0, Gas)),
                SULFITE => Kind::Salt(breaks(w(65.0, 150.0, 1.41), 423.0, Gas)),
                BROMIDE => Kind::Salt(w(76.0, 146.0, 2.43)),
                IODIDE => Kind::Salt(w(172.0, 250.0, 2.51)),
                FLUORIDE => Kind::Salt(w(83.5, 118.0, 1.01)),
                CHROMATE => Kind::Salt(s(40.5, 40.5, 1.90, YELLOW_CR, [240, 200, 30])),
                // Orange; lit, the volcano: it burns by itself to green
                // chromium oxide, nitrogen and steam.
                DICHROMATE => Kind::Salt(breaks(s(36.0, 156.0, 2.15, ORANGE_CR, [230, 100, 30]), 453.0, Oxide)),
                _ => return None,
            });
        }
        Cat::M(k, h) => (k, h),
    };
    let sy = sym(k);
    // Silica in hydrofluoric acid: fluorosilicic acid, which gives off
    // silicon tetrafluoride past what the water holds (a mole of it to four
    // equivalents).
    if a == FLUORIDE && sy == "Si" {
        return Some(Kind::Volatile { cap20: 3.0, cap100: 0.3, gas: mat::SIF4, per_eq: 0.25 });
    }
    // Metals whose carbonate doesn't exist (in water: the hydroxide and
    // carbon dioxide).
    if a == CARBONATE && charge(p.c) >= 3 && !matches!(sy, "La" | "Ce" | "Nd") {
        return Some(Kind::Hydrolyses { c: p.c, per_eq: 1.0 / charge(p.c) as f32, gas: Some((mat::CO2, 0.5)) });
    }
    let salt = match (a, sy, high) {
        // ---- Sulfates ----
        (SULFATE, "Cu", _) => dries(breaks(s(32.0, 203.0, 2.29, [30, 105, 240], [40, 110, 225]), 923.0, Oxide), 420.0, WHITE),
        // Green vitriol: pale green, white dry.
        (SULFATE, "Fe", false) => dries(breaks(s(26.0, 43.0, 1.90, [150, 185, 110], [150, 200, 140]), 953.0, Oxide), 400.0, [232, 232, 222]),
        (SULFATE, "Fe", true) => breaks(s(44.0, 80.0, 3.10, [200, 160, 60], [230, 200, 120]), 753.0, Oxide),
        (SULFATE, "Cr", false) => s(21.0, 30.0, 2.0, [80, 120, 220], [90, 120, 210]),
        (SULFATE, "Cr", true) => breaks(s(64.0, 64.0, 3.10, [90, 140, 110], [110, 60, 140]), 973.0, Oxide),
        (SULFATE, "Sn", false) => breaks(w(33.0, 33.0, 4.15), 651.0, Oxide),
        (SULFATE, "Zn", _) => breaks(w(54.0, 61.0, 3.54), 953.0, Oxide),
        (SULFATE, "Ni", _) => breaks(s(44.0, 77.0, 4.01, [70, 180, 110], [60, 170, 110]), 1121.0, Oxide),
        (SULFATE, "Co", _) => breaks(s(36.0, 39.0, 3.71, [215, 90, 135], [200, 70, 110]), 1008.0, Oxide),
        (SULFATE, "Mg", _) => breaks(w(34.0, 50.0, 2.66), 1397.0, Oxide),
        (SULFATE, "Al", _) => breaks(w(36.0, 89.0, 2.67), 1043.0, Oxide),
        (SULFATE, "Mn", _) => breaks(s(63.0, 35.0, 3.25, [230, 170, 180], [235, 190, 200]), 1123.0, Oxide),
        (SULFATE, "Cd", _) => breaks(w(77.0, 61.0, 4.69), 1273.0, Oxide),
        (SULFATE, "Be", _) => breaks(w(40.0, 83.0, 1.71), 1073.0, Oxide),
        (SULFATE, "Na", _) => w(19.5, 42.5, 2.66),
        (SULFATE, "K", _) => w(11.1, 24.1, 2.66),
        (SULFATE, "Li", _) => w(34.8, 29.2, 2.22),
        // Gypsum.
        (SULFATE, "Ca", _) => w(0.24, 0.16, 2.32),
        (SULFATE, "Ag", _) => breaks(w(0.79, 1.33, 5.45), 1358.0, Metal),
        (SULFATE, "Pb", _) => breaks(w(0.0044, 0.0056, 6.29), 1273.0, Oxide),
        // Barite: the test for sulfate (and barium). Celestine.
        (SULFATE, "Ba", _) => breaks(w(0.00024, 0.00041, 4.50), 1853.0, Oxide),
        (SULFATE, "Sr", _) => breaks(w(0.0135, 0.0114, 3.96), 1853.0, Oxide),
        (SULFATE, "Cs", _) => w(179.0, 220.0, 4.24),
        // The rare earths' sulfates dissolve less hot (crystallise by
        // warming).
        (SULFATE, "La", _) => breaks(w(3.0, 0.69, 3.60), 1423.0, Oxide),
        (SULFATE, "Ce", false) => breaks(w(9.6, 0.43, 3.91), 1173.0, Oxide),
        (SULFATE, "Ce", true) => breaks(s(9.8, 9.8, 3.91, [240, 200, 60], [235, 190, 60]), 623.0, Oxide),
        (SULFATE, "Nd", _) => breaks(s(7.0, 1.2, 2.85, [200, 170, 210], [210, 175, 220]), 1173.0, Oxide),
        (SULFATE, "Rh", _) => breaks(s(50.0, 80.0, 3.0, [200, 150, 60], [190, 110, 50]), 773.0, Metal),
        // ---- Chlorides ----
        (CHLORIDE, "Cu", _) => dries(s(73.0, 108.0, 2.51, [40, 160, 140], [50, 150, 140]), 373.0, [150, 95, 50]),
        (CHLORIDE, "Fe", false) => s(64.0, 95.0, 3.16, [150, 185, 110], [160, 200, 140]),
        // Iron(III) chloride: yellow-brown, very soluble hot.
        (CHLORIDE, "Fe", true) => s(92.0, 536.0, 2.90, [200, 150, 50], [190, 120, 40]),
        (CHLORIDE, "Cr", false) => s(100.0, 150.0, 2.88, [70, 110, 225], [80, 120, 220]),
        (CHLORIDE, "Cr", true) => s(58.5, 58.5, 2.87, [90, 150, 100], [120, 80, 150]),
        (CHLORIDE, "Sn", false) => w(84.0, 200.0, 3.95),
        (CHLORIDE, "Sn", true) => w(100.0, 150.0, 2.23),
        (CHLORIDE, "Zn", _) => w(395.0, 614.0, 2.91),
        (CHLORIDE, "Ni", _) => dries(s(64.0, 88.0, 3.55, [70, 180, 110], [60, 170, 100]), 413.0, [215, 195, 95]),
        (CHLORIDE, "Co", _) => dries(s(53.0, 105.0, 3.36, [215, 90, 135], [200, 60, 110]), 393.0, [50, 80, 205]),
        (CHLORIDE, "Mg", _) => w(55.0, 73.0, 2.32),
        (CHLORIDE, "Al", _) => w(46.0, 49.0, 2.48),
        (CHLORIDE, "Mn", _) => s(74.0, 124.0, 2.98, [230, 170, 180], [235, 185, 195]),
        (CHLORIDE, "Cd", _) => w(135.0, 147.0, 4.05),
        (CHLORIDE, "Hg", _) => w(7.4, 55.0, 5.43),
        (CHLORIDE, "Na", _) => w(35.9, 39.2, 2.16),
        (CHLORIDE, "K", _) => w(34.2, 56.3, 1.98),
        (CHLORIDE, "Li", _) => w(83.0, 128.0, 2.07),
        (CHLORIDE, "Ca", _) => w(74.5, 159.0, 2.15),
        // Insoluble: white curds.
        (CHLORIDE, "Ag", _) => w(0.00019, 0.0021, 5.56),
        // Barely; three times more hot.
        (CHLORIDE, "Pb", _) => w(0.99, 3.2, 5.85),
        (CHLORIDE, "Au", _) => breaks(s(68.0, 68.0, 4.70, [230, 190, 60], [190, 90, 40]), 527.0, Metal),
        // (Chloroplatinic acid, what aqua regia makes of it.)
        (CHLORIDE, "Pt", _) => breaks(s(140.0, 140.0, 2.43, [220, 160, 50], [200, 130, 40]), 773.0, Metal),
        (CHLORIDE, "Pd", _) => breaks(s(40.0, 40.0, 4.00, [190, 130, 70], [150, 90, 50]), 952.0, Metal),
        (CHLORIDE, "Ba", _) => w(35.8, 59.4, 3.86),
        (CHLORIDE, "Sr", _) => w(53.8, 100.8, 3.05),
        (CHLORIDE, "Cs", _) => w(186.5, 270.5, 3.99),
        (CHLORIDE, "La", _) => w(95.0, 105.0, 3.84),
        (CHLORIDE, "Ce", false) => w(100.0, 110.0, 3.97),
        (CHLORIDE, "Nd", _) => s(96.0, 106.0, 4.13, [205, 180, 215], [210, 175, 220]),
        (CHLORIDE, "Rh", _) => breaks(s(80.0, 80.0, 5.38, [170, 60, 50], [150, 50, 50]), 1073.0, Metal),
        (CHLORIDE, "Ru", _) => breaks(s(60.0, 60.0, 3.11, [110, 60, 40], [60, 40, 35]), 773.0, Metal),
        // ---- Nitrates ----
        (NITRATE, "Cu", _) => breaks(s(125.0, 247.0, 2.32, [40, 110, 235], [40, 100, 220]), 443.0, Oxide),
        (NITRATE, "Fe", false) => breaks(s(87.0, 167.0, 1.60, [160, 190, 120], [170, 200, 150]), 333.0, Oxide),
        (NITRATE, "Fe", true) => breaks(s(82.0, 150.0, 1.68, [200, 160, 90], [210, 190, 200]), 398.0, Oxide),
        (NITRATE, "Cr", true) => breaks(s(81.0, 150.0, 1.85, [110, 80, 150], [110, 60, 140]), 373.0, Oxide),
        (NITRATE, "Zn", _) => breaks(w(120.0, 200.0, 2.07), 573.0, Oxide),
        (NITRATE, "Ni", _) => breaks(s(94.0, 160.0, 2.05, [70, 180, 110], [60, 170, 100]), 573.0, Oxide),
        (NITRATE, "Co", _) => breaks(s(97.0, 217.0, 2.49, [215, 90, 135], [200, 60, 100]), 473.0, Oxide),
        (NITRATE, "Mg", _) => breaks(w(70.0, 91.0, 2.30), 603.0, Oxide),
        (NITRATE, "Al", _) => breaks(w(74.0, 160.0, 1.72), 423.0, Oxide),
        (NITRATE, "Mn", _) => breaks(s(118.0, 200.0, 2.13, [230, 170, 180], [235, 190, 200]), 473.0, Oxide),
        (NITRATE, "Cd", _) => breaks(w(150.0, 250.0, 2.45), 633.0, Oxide),
        (NITRATE, "Li", _) => breaks(w(70.0, 200.0, 2.38), 873.0, Oxide),
        (NITRATE, "Ca", _) => breaks(w(129.0, 363.0, 2.50), 773.0, Oxide),
        (NITRATE, "Pb", _) => breaks(w(54.0, 127.0, 4.53), 743.0, Oxide),
        (NITRATE, "Ag", _) => breaks(w(216.0, 733.0, 4.35), 713.0, Metal),
        (NITRATE, "Hg", _) => breaks(w(100.0, 100.0, 4.30), 473.0, Metal),
        (NITRATE, "Ba", _) => breaks(w(9.0, 34.4, 3.24), 865.0, Oxide),
        (NITRATE, "Sr", _) => breaks(w(70.9, 101.0, 2.99), 843.0, Oxide),
        (NITRATE, "Cs", _) => breaks(w(23.0, 197.0, 3.66), 687.0, Leaves::Salt(NITRITE)),
        // The rare earths' nitrates: near twins, lanthanum's a little
        // less soluble (they're parted by crystallising, again and again).
        (NITRATE, "La", _) => breaks(w(136.0, 240.0, 2.05), 773.0, Oxide),
        (NITRATE, "Ce", false) => breaks(w(150.0, 265.0, 2.38), 473.0, Oxide),
        (NITRATE, "Ce", true) => breaks(s(140.0, 200.0, 2.50, [240, 140, 40], [230, 120, 40]), 473.0, Oxide),
        (NITRATE, "Nd", _) => breaks(s(165.0, 290.0, 2.26, [205, 180, 215], [210, 175, 220]), 473.0, Oxide),
        // Saltpetres: melt (here, not followed), then hotter give off
        // oxygen and leave the nitrite.
        (NITRATE, "Na", _) => breaks(w(87.6, 180.0, 2.26), 653.0, Leaves::Salt(NITRITE)),
        (NITRATE, "K", _) => breaks(w(31.6, 246.0, 2.11), 673.0, Leaves::Salt(NITRITE)),
        // ---- Nitrites (stable far hotter than followed here) ----
        (NITRITE, "Na", _) => w(82.0, 163.0, 2.17),
        (NITRITE, "K", _) => s(312.0, 413.0, 1.92, CLEAR, [242, 238, 215]),
        (NITRITE, "Ag", _) => breaks(s(0.34, 1.4, 4.45, CLEAR, [235, 225, 150]), 413.0, Metal),
        // ---- Hydroxides: the alkalis' dissolve (lye); slaked lime a
        // little (lime water); the rest come down as precipitates ----
        (HYDROXIDE, "Na", _) => w(109.0, 337.0, 2.13),
        (HYDROXIDE, "K", _) => w(112.0, 178.0, 2.12),
        (HYDROXIDE, "Li", _) => w(12.8, 17.5, 1.46),
        (HYDROXIDE, "Ca", _) => breaks(w(0.173, 0.066, 2.21), 785.0, Oxide),
        (HYDROXIDE, "Mg", _) => ins(2.34, WHITE, 623.0, Oxide),
        (HYDROXIDE, "Al", _) => ins(2.42, WHITE, 573.0, Oxide),
        (HYDROXIDE, "Zn", _) => ins(3.05, WHITE, 398.0, Oxide),
        (HYDROXIDE, "Be", _) => ins(1.92, WHITE, 673.0, Oxide),
        // Blue; warm, it goes black (copper oxide).
        (HYDROXIDE, "Cu", _) => ins(3.37, [90, 150, 230], 353.0, Oxide),
        // Iron(II)'s pale green (going brown in air), iron(III)'s rust.
        (HYDROXIDE, "Fe", false) => ins(3.40, [150, 170, 130], 423.0, Oxide),
        (HYDROXIDE, "Fe", true) => ins(3.40, [165, 85, 40], 473.0, Oxide),
        (HYDROXIDE, "Cr", false) => ins(3.00, [170, 130, 60], 473.0, Oxide),
        (HYDROXIDE, "Cr", true) => ins(3.11, [110, 150, 110], 573.0, Oxide),
        (HYDROXIDE, "Sn", false) => ins(3.30, WHITE, 423.0, Oxide),
        (HYDROXIDE, "Ni", _) => ins(4.10, [120, 200, 120], 503.0, Oxide),
        (HYDROXIDE, "Co", _) => ins(3.60, [230, 140, 170], 441.0, Oxide),
        (HYDROXIDE, "Mn", _) => ins(3.26, [200, 170, 140], 573.0, Oxide),
        (HYDROXIDE, "Cd", _) => ins(4.79, WHITE, 403.0, Oxide),
        (HYDROXIDE, "Pb", _) => ins(7.40, WHITE, 418.0, Oxide),
        // (Silver's and mercury's come down as their oxides: brown, and
        // yellow; hot, they give back the metal.)
        (HYDROXIDE, "Ag", _) => ins(7.14, [80, 60, 50], 553.0, Metal),
        (HYDROXIDE, "Hg", _) => ins(11.1, [225, 170, 40], 773.0, Metal),
        (HYDROXIDE, "Ba", _) => breaks(w(3.89, 101.4, 3.74), 1073.0, Oxide),
        (HYDROXIDE, "Sr", _) => breaks(w(0.41, 21.8, 3.63), 983.0, Oxide),
        (HYDROXIDE, "Cs", _) => w(300.0, 400.0, 3.68),
        (HYDROXIDE, "La", _) => ins(4.35, WHITE, 773.0, Oxide),
        // Cerium(III)'s white, going yellow in air (cerium(IV)), which
        // only strong acid takes back.
        (HYDROXIDE, "Ce", false) => ins(4.30, [240, 236, 226], 573.0, Oxide),
        (HYDROXIDE, "Ce", true) => ins(4.30, [232, 208, 120], 623.0, Oxide),
        (HYDROXIDE, "Nd", _) => ins(4.60, [205, 185, 215], 573.0, Oxide),
        (HYDROXIDE, "Zr" | "Hf", _) => ins(3.25, WHITE, 723.0, Oxide),
        (HYDROXIDE, "Rh", _) => ins(4.0, [220, 190, 60], 673.0, Oxide),
        // ---- Carbonates ----
        (CARBONATE, "Na", _) => w(21.5, 44.7, 2.54),
        (CARBONATE, "K", _) => w(111.0, 156.0, 2.43),
        (CARBONATE, "Li", _) => breaks(w(1.33, 0.72, 2.11), 1573.0, Oxide),
        // Chalk: what makes lime water milky.
        (CARBONATE, "Ca", _) => breaks(w(0.0013, 0.0018, 2.71), 1098.0, Oxide),
        (CARBONATE, "Mg", _) => breaks(w(0.039, 0.011, 2.96), 623.0, Oxide),
        (CARBONATE, "Zn", _) => ins(4.40, WHITE, 573.0, Oxide),
        // (Basic copper carbonate: malachite green.)
        (CARBONATE, "Cu", _) => ins(4.00, [70, 160, 110], 563.0, Oxide),
        (CARBONATE, "Fe", false) => ins(3.90, [190, 180, 150], 773.0, Oxide),
        (CARBONATE, "Ni", _) => ins(4.40, [110, 190, 110], 573.0, Oxide),
        (CARBONATE, "Co", _) => ins(4.10, [210, 120, 150], 573.0, Oxide),
        (CARBONATE, "Mn", _) => ins(3.12, [230, 190, 190], 473.0, Oxide),
        (CARBONATE, "Cd", _) => ins(5.00, WHITE, 773.0, Oxide),
        (CARBONATE, "Pb", _) => ins(6.60, WHITE, 588.0, Oxide),
        (CARBONATE, "Ag", _) => breaks(s(0.0032, 0.05, 6.08, CLEAR, [230, 220, 150]), 491.0, Metal),
        (CARBONATE, "Ba", _) => breaks(w(0.0024, 0.0065, 4.29), 1633.0, Oxide),
        (CARBONATE, "Sr", _) => breaks(w(0.0011, 0.065, 3.50), 1767.0, Oxide),
        (CARBONATE, "Cs", _) => w(261.0, 300.0, 4.07),
        (CARBONATE, "La" | "Ce", false) => ins(2.6, WHITE, 773.0, Oxide),
        (CARBONATE, "Nd", _) => ins(2.8, [210, 190, 220], 773.0, Oxide),
        // ---- Sulfites (going to sulfate in air) ----
        (SULFITE, "Na", _) => w(27.0, 28.0, 2.63),
        (SULFITE, "K", _) => w(106.0, 111.0, 2.0),
        (SULFITE, "Ca", _) => breaks(w(0.0043, 0.0011, 2.50), 873.0, Oxide),
        // ---- Lye's aluminate and zincate ----
        (ALUMINATE | ZINCATE, "Na" | "K", _) => w(40.0, 60.0, 2.0),
        // ---- Sulfides: the ores. Insoluble, untouched by acids short of
        // oxidising ones; roasted in air (from the temperature given) to
        // the oxide and sulfur dioxide (mercury's and silver's to the
        // metal): see `roast`. ----
        (SULFIDE, "Cu", _) => ins(4.60, [40, 60, 130], 700.0, Oxide),
        (SULFIDE, "Fe", false) => ins(4.61, [170, 140, 80], 700.0, Oxide),
        (SULFIDE, "Pb", _) => ins(7.60, [120, 124, 132], 850.0, Oxide),
        (SULFIDE, "Zn", _) => ins(4.09, [120, 80, 45], 950.0, Oxide),
        (SULFIDE, "Hg", _) => ins(8.10, [200, 40, 40], 600.0, Metal),
        (SULFIDE, "Ag", _) => ins(7.23, [50, 50, 55], 800.0, Metal),
        (SULFIDE, "Ni", _) => ins(5.50, [200, 180, 90], 900.0, Oxide),
        (SULFIDE, "Co", _) => ins(5.45, [150, 150, 160], 900.0, Oxide),
        (SULFIDE, "Mo", _) => ins(5.06, [100, 105, 115], 850.0, Oxide),
        (SULFIDE, "Sb", _) => ins(4.63, [90, 95, 105], 700.0, Oxide),
        (SULFIDE, "Cd", _) => ins(4.82, [230, 180, 30], 950.0, Oxide),
        // Orpiment: roasted, white arsenic fumes off.
        (SULFIDE, "As", _) => ins(3.49, [230, 190, 40], 650.0, Oxide),
        // ---- Bromides ----
        (BROMIDE, "Na", _) => w(90.8, 121.0, 3.21),
        (BROMIDE, "K", _) => w(65.3, 104.0, 2.74),
        (BROMIDE, "Li", _) => w(166.0, 266.0, 3.46),
        (BROMIDE, "Ca", _) => w(143.0, 312.0, 3.38),
        (BROMIDE, "Mg", _) => w(101.0, 125.0, 3.72),
        (BROMIDE, "Ba", _) => w(98.0, 149.0, 4.78),
        (BROMIDE, "Sr", _) => w(100.0, 222.0, 4.22),
        (BROMIDE, "Cs", _) => w(108.0, 200.0, 4.44),
        (BROMIDE, "Zn", _) => w(447.0, 675.0, 4.20),
        (BROMIDE, "Cd", _) => w(98.0, 160.0, 5.19),
        (BROMIDE, "Cu", _) => s(126.0, 126.0, 4.71, [110, 120, 60], [45, 35, 35]),
        (BROMIDE, "Fe", false) => s(117.0, 184.0, 4.64, [150, 185, 110], [160, 170, 120]),
        (BROMIDE, "Ni", _) => s(131.0, 155.0, 5.10, [70, 180, 110], [170, 150, 80]),
        (BROMIDE, "Co", _) => s(112.0, 257.0, 4.91, [215, 90, 135], [120, 60, 110]),
        (BROMIDE, "Mn", _) => s(146.0, 228.0, 4.38, [230, 170, 180], [235, 180, 190]),
        // Cream curds, between silver chloride's and iodide's.
        (BROMIDE, "Ag", _) => s(0.000014, 0.00037, 6.47, CLEAR, [236, 226, 176]),
        (BROMIDE, "Pb", _) => w(0.97, 4.75, 6.66),
        (BROMIDE, "Hg", _) => w(0.6, 25.0, 6.05),
        // ---- Iodides ----
        (IODIDE, "Na", _) => w(178.0, 302.0, 3.67),
        (IODIDE, "K", _) => w(144.0, 206.0, 3.12),
        (IODIDE, "Li", _) => w(165.0, 435.0, 4.08),
        (IODIDE, "Ca", _) => w(209.0, 426.0, 3.96),
        (IODIDE, "Mg", _) => w(146.0, 186.0, 4.43),
        (IODIDE, "Ba", _) => w(221.0, 271.0, 5.15),
        (IODIDE, "Sr", _) => w(178.0, 383.0, 5.45),
        (IODIDE, "Cs", _) => w(76.0, 160.0, 4.51),
        (IODIDE, "Zn", _) => w(432.0, 510.0, 4.74),
        (IODIDE, "Cd", _) => w(86.0, 128.0, 5.64),
        (IODIDE, "Ni", _) => s(148.0, 188.0, 5.83, [70, 180, 110], [60, 60, 50]),
        (IODIDE, "Co", _) => s(159.0, 420.0, 5.60, [215, 90, 135], [50, 50, 50]),
        // Yellow: not even ammonia takes it back.
        (IODIDE, "Ag", _) => s(0.0000003, 0.000003, 5.68, CLEAR, [240, 222, 110]),
        // Golden rain: dissolves in boiling water, glitters out cooling.
        (IODIDE, "Pb", _) => s(0.076, 0.42, 6.16, CLEAR, [250, 205, 40]),
        // Scarlet.
        (IODIDE, "Hg", _) => s(0.006, 0.04, 6.36, CLEAR, [228, 60, 35]),
        // ---- Fluorides ----
        (FLUORIDE, "Na", _) => w(4.0, 5.0, 2.56),
        (FLUORIDE, "K", _) => w(95.0, 150.0, 2.48),
        (FLUORIDE, "Li", _) => w(0.13, 0.13, 2.64),
        (FLUORIDE, "Cs", _) => w(367.0, 400.0, 4.12),
        // Fluorite, often purple: sulfuric acid on it sets hydrofluoric
        // acid free.
        (FLUORIDE, "Ca", _) => s(0.0016, 0.0017, 3.18, CLEAR, [170, 130, 210]),
        (FLUORIDE, "Mg", _) => w(0.013, 0.013, 3.15),
        (FLUORIDE, "Ba", _) => w(0.16, 0.16, 4.89),
        (FLUORIDE, "Sr", _) => w(0.012, 0.012, 4.24),
        (FLUORIDE, "Ag", _) => w(172.0, 205.0, 5.85),
        (FLUORIDE, "Pb", _) => w(0.064, 0.064, 8.44),
        (FLUORIDE, "Al", _) => w(0.56, 1.72, 3.10),
        (FLUORIDE, "Zn", _) => w(1.5, 1.6, 4.90),
        (FLUORIDE, "Cu", _) => s(4.7, 4.7, 4.23, [90, 160, 220], [150, 200, 230]),
        (FLUORIDE, "Ni", _) => s(2.6, 2.6, 4.70, [70, 180, 110], [110, 190, 120]),
        (FLUORIDE, "Co", _) => s(1.5, 1.5, 4.46, [215, 90, 135], [220, 130, 160]),
        (FLUORIDE, "Mn", _) => w(1.06, 1.06, 3.98),
        (FLUORIDE, "Sn", false) => w(31.0, 78.0, 4.57),
        // The metals only hydrofluoric acid takes, as their fluoro-
        // complexes (crystallising as the potassium salts: K₂TiF₆,
        // K₂ZrF₆, K₂HfF₆, K₂NbOF₅, K₂TaF₇). Tantalum's far less soluble
        // than niobium's, hafnium's a little more than zirconium's: how
        // they're parted (Marignac), crystallising again and again.
        (FLUORIDE, "Ti", _) => w(12.8, 30.0, 3.01),
        (FLUORIDE, "Zr", _) => w(1.4, 25.0, 3.48),
        (FLUORIDE, "Hf", _) => w(2.2, 35.0, 4.30),
        (FLUORIDE, "Nb", _) => w(8.0, 50.0, 3.21),
        (FLUORIDE, "Ta", _) => w(0.5, 6.0, 4.56),
        // ---- Cyanides: the alkalis', and the complexes gold, silver,
        // copper and zinc dissolve in it as (Na[Au(CN)₂]) ----
        (CYANIDE, "Na", _) => w(48.0, 82.0, 1.60),
        (CYANIDE, "K", _) => w(71.6, 100.0, 1.55),
        (CYANIDE, "Au", _) => w(14.0, 30.0, 3.45),
        (CYANIDE, "Ag", _) => w(20.0, 40.0, 3.95),
        (CYANIDE, "Cu", _) => w(20.0, 40.0, 2.90),
        (CYANIDE, "Zn", _) => w(12.0, 25.0, 1.85),
        (CYANIDE, "Hg", _) => w(9.3, 33.0, 4.0),
        (CYANIDE, "Cd", _) => w(1.7, 1.7, 2.23),
        (CYANIDE, "Ni", _) => s(0.01, 0.01, 2.40, [170, 200, 140], [150, 190, 120]),
        // ---- Chromates (yellow) and dichromates (orange) ----
        (CHROMATE, "Na", _) => s(87.0, 126.0, 2.72, YELLOW_CR, [240, 200, 30]),
        (CHROMATE, "K", _) => s(63.0, 79.0, 2.73, YELLOW_CR, [240, 205, 40]),
        (CHROMATE, "Li", _) => s(111.0, 127.0, 2.43, YELLOW_CR, [240, 200, 30]),
        (CHROMATE, "Cs", _) => s(45.0, 80.0, 4.24, YELLOW_CR, [240, 205, 40]),
        (CHROMATE, "Mg", _) => s(73.0, 90.0, 2.75, YELLOW_CR, [240, 205, 60]),
        (CHROMATE, "Ca", _) => s(2.2, 0.4, 3.12, YELLOW_CR, [240, 210, 80]),
        (CHROMATE, "Sr", _) => s(0.12, 0.12, 3.90, CLEAR, [240, 215, 60]),
        // Chrome yellow, silver's brick red, barium's yellow: the tests
        // for lead, silver and barium.
        (CHROMATE, "Pb", _) => s(0.000017, 0.000017, 6.12, CLEAR, [248, 200, 20]),
        (CHROMATE, "Ag", _) => s(0.0022, 0.008, 5.63, CLEAR, [165, 50, 40]),
        (CHROMATE, "Ba", _) => s(0.00028, 0.0004, 4.50, CLEAR, [240, 222, 70]),
        (DICHROMATE, "Na", _) => s(180.0, 415.0, 2.35, ORANGE_CR, [235, 110, 30]),
        (DICHROMATE, "K", _) => s(12.5, 102.0, 2.68, ORANGE_CR, [230, 95, 30]),
        (DICHROMATE, "Li", _) => s(150.0, 200.0, 2.34, ORANGE_CR, [230, 100, 30]),
        (DICHROMATE, "Cs", _) => s(3.6, 40.0, 3.8, ORANGE_CR, [230, 100, 30]),
        // ---- Permanganates: purple; hot, they give off oxygen, leaving
        // manganese dioxide ----
        (PERMANGANATE, "K", _) => breaks(s(6.4, 25.0, 2.70, PURPLE_MN, [70, 15, 90]), 513.0, Oxide),
        (PERMANGANATE, "Na", _) => breaks(s(90.0, 90.0, 1.97, PURPLE_MN, [80, 20, 100]), 443.0, Oxide),
        (PERMANGANATE, "Cs", _) => breaks(s(0.23, 1.2, 3.60, PURPLE_MN, [70, 15, 90]), 593.0, Oxide),
        (PERMANGANATE, "Ba", _) => breaks(s(62.0, 75.0, 3.77, PURPLE_MN, [70, 15, 90]), 473.0, Oxide),
        // ---- Dimethylglyoxime: sodium's dissolves; nickel's comes down
        // strawberry red, palladium's yellow; nothing else's forms.
        // Heated, the organic part burns off ----
        (DMG, "Na", _) => w(30.0, 60.0, 1.50),
        (DMG, "K", _) => w(30.0, 60.0, 1.50),
        (DMG, "Ni", _) => ins(1.70, [222, 40, 70], 523.0, Oxide),
        (DMG, "Pd", _) => ins(2.10, [235, 210, 80], 523.0, Metal),
        // ---- Ammine complexes: deep blue copper's, violet nickel's,
        // cobalt's brown, the rest clear. Hot, they give off the ammonia
        // (and the hydroxide comes back down) ----
        (AMMINE, "Cu", _) => breaks(s(25.0, 25.0, 1.50, [20, 45, 215], [35, 40, 170]), 373.0, Oxide),
        (AMMINE, "Ni", _) => breaks(s(20.0, 20.0, 1.50, [115, 110, 230], [120, 100, 220]), 373.0, Oxide),
        (AMMINE, "Co", _) => breaks(s(20.0, 20.0, 1.50, [205, 150, 85], [200, 130, 70]), 373.0, Oxide),
        (AMMINE, "Zn" | "Cd", _) => breaks(w(20.0, 20.0, 1.50), 373.0, Oxide),
        (AMMINE, "Ag", _) => breaks(w(20.0, 20.0, 1.50), 373.0, Metal),
        _ => return None,
    };
    Some(Kind::Salt(salt))
}

/// Pair p's salt figures, if it's a salt.
pub fn info(p: Pair) -> Option<Salt> {
    match kind(p)? {
        Kind::Salt(x) => Some(x),
        _ => None,
    }
}

/// Equivalents (moles of charge) a litre of the salt's crystals holds.
pub fn crystal_eq(p: Pair) -> f32 {
    let rho = info(p).map_or(2.5, |x| x.rho);
    rho / molar(p) * formula(p).2
}

/// Moles of the metal (cation) a m³ of crystal holds.
pub fn cat_mol_per_cell(p: Pair) -> f32 {
    crystal_eq(p) * 1000.0 / charge(p.c) as f32
}

/// What solution p holds at temperature t (eq/L): saturated; an acid's
/// concentrated.
pub fn saturated(p: Pair, t: f32) -> f32 {
    let h = ((t - 293.0) / 80.0).clamp(0.0, 1.0);
    match kind(p) {
        Some(Kind::Salt(x)) => {
            // s grams in 100 g of water and the salt's own room.
            let s = x.s20 + (x.s100 - x.s20) * h;
            let kg_l = s / (100.0 + s / x.rho);
            kg_l / molar(p) * formula(p).2
        }
        Some(Kind::Acid { cap }) => cap,
        Some(Kind::Volatile { cap20, cap100, .. }) => cap20 + (cap100 - cap20) * h,
        _ => 0.0,
    }
}

/// Kilograms of the salt a litre of solution at n (eq/L) holds.
pub fn kg_per_l(p: Pair, n: f32) -> f32 {
    n / formula(p).2 * molar(p)
}

/// Dissolved particles a litre (osmol), for freezing and boiling.
pub fn particles(p: Pair, n: f32) -> f32 {
    let (nc, na, eq) = formula(p);
    n / eq * (nc + na)
}

/// The anion a metal pairs with from aqua regia: its chloride.
pub fn with_metal(p: Pair) -> Pair {
    if p.a == AQUA && p.c != Cat::H { Pair { a: CHLORIDE, ..p } } else { p }
}

// ---- Names and colours ----

fn cat_name(c: Cat) -> String {
    match c {
        Cat::H => "Hydrogen".into(),
        Cat::Nh4 => "Ammonium".into(),
        Cat::M(k, high) if has_high(k) => format!("{}({})", METALS[k].name, ["II", "III", "IV"][(charge(Cat::M(k, high)) - 2) as usize]),
        Cat::M(k, _) => METALS[k].name.to_string(),
    }
}

pub fn an_name(a: u16) -> &'static str {
    match a {
        SULFATE => "sulfate",
        CHLORIDE => "chloride",
        NITRATE => "nitrate",
        HYDROXIDE => "hydroxide",
        CARBONATE => "carbonate",
        NITRITE => "nitrite",
        ALUMINATE => "aluminate",
        ZINCATE => "zincate",
        SULFITE => "sulfite",
        AQUA => "chloride",
        SULFIDE => "sulfide",
        BROMIDE => "bromide",
        IODIDE => "iodide",
        FLUORIDE => "fluoride",
        CYANIDE => "cyanide",
        CHROMATE => "chromate",
        DICHROMATE => "dichromate",
        PERMANGANATE => "permanganate",
        DMG => "dimethylglyoximate",
        AMMINE => "ammine",
        _ => "oxide",
    }
}

/// "Copper sulfate", "Iron(III) chloride", "Hydrochloric acid".
/// A pair's formula, written: TiO₂, Fe₂(SO₄)₃, NH₄Cl. (Aqua regia's
/// metal salts are chlorides; an acid is its H⁺ pair, HNO₃.)
pub fn formula_text(p: Pair) -> String {
    fn sub(n: u32) -> String {
        if n <= 1 {
            return String::new();
        }
        n.to_string().chars().map(|d| ['₀', '₁', '₂', '₃', '₄', '₅', '₆', '₇', '₈', '₉'][d as usize - '0' as usize]).collect()
    }
    let p = with_metal(p);
    let c = match p.c {
        Cat::H => "H",
        Cat::Nh4 => "NH₄",
        Cat::M(k, _) => sym(k),
    };
    let (a, multi) = match p.a {
        SULFATE => ("SO₄", true),
        CHLORIDE => ("Cl", false),
        NITRATE => ("NO₃", true),
        HYDROXIDE => ("OH", true),
        CARBONATE => ("CO₃", true),
        NITRITE => ("NO₂", true),
        ALUMINATE => ("Al(OH)₄", true),
        ZINCATE => ("Zn(OH)₄", true),
        AQUA => ("NO₃ + HCl", false),
        SULFITE => ("SO₃", true),
        SULFIDE => ("S", false),
        BROMIDE => ("Br", false),
        IODIDE => ("I", false),
        FLUORIDE => ("F", false),
        CYANIDE => ("CN", true),
        CHROMATE => ("CrO₄", true),
        DICHROMATE => ("Cr₂O₇", true),
        PERMANGANATE => ("MnO₄", true),
        DMG => ("dmgH", true),
        _ => ("O", false),
    };
    if p.a == AQUA {
        return "HNO₃ + 3 HCl".into();
    }
    if p.a == AMMINE {
        // [Cu(NH₃)₄](OH)₂: two ammonias a charge (silver's two, nickel's
        // and cobalt's six).
        let v = charge(p.c);
        let l = match c {
            "Ni" | "Co" => 6,
            "Ag" => 2,
            _ => 4,
        };
        return format!("[{c}(NH₃){}](OH){}", sub(l), sub(v));
    }
    let (nc, na, _) = formula(p);
    let (nc, na) = (nc as u32, na as u32);
    let cpart = if nc > 1 && p.c == Cat::Nh4 { format!("(NH₄){}", sub(nc)) } else { format!("{c}{}", sub(nc)) };
    let apart = if na > 1 && multi { format!("({a}){}", sub(na)) } else { format!("{a}{}", sub(na)) };
    format!("{cpart}{apart}")
}

pub fn name(p: Pair) -> String {
    match (p.c, p.a) {
        (Cat::H, CHLORIDE) => "Hydrochloric acid".into(),
        (Cat::H, SULFATE) => "Sulfuric acid".into(),
        (Cat::H, NITRATE) => "Nitric acid".into(),
        (Cat::H, AQUA) => "Aqua regia".into(),
        (Cat::H, CARBONATE) => "Carbonic acid".into(),
        (Cat::H, SULFITE) => "Sulfurous acid".into(),
        (Cat::H, NITRITE) => "Nitrous acid".into(),
        (Cat::H, HYDROXIDE) => "Water".into(),
        (Cat::H, BROMIDE) => "Hydrobromic acid".into(),
        (Cat::H, IODIDE) => "Hydroiodic acid".into(),
        (Cat::H, FLUORIDE) => "Hydrofluoric acid".into(),
        (Cat::H, CYANIDE) => "Hydrocyanic acid".into(),
        (Cat::Nh4, DICHROMATE) => "Ammonium dichromate".into(),
        (Cat::M(k, _), FLUORIDE) if sym(k) == "Si" => "Fluorosilicic acid".into(),
        (Cat::M(k, _), FLUORIDE) if sym(k) == "Ca" => "Calcium fluoride (fluorite)".into(),
        (Cat::M(_, _), AMMINE) => format!("{} ammine", cat_name(p.c)),
        (Cat::Nh4, HYDROXIDE) => "Ammonia water".into(),
        (Cat::M(k, _), HYDROXIDE) if sym(k) == "Ca" => "Slaked lime".into(),
        (Cat::M(k, _), HYDROXIDE) if sym(k) == "Ag" => "Silver oxide".into(),
        (Cat::M(k, _), HYDROXIDE) if sym(k) == "Hg" => "Mercury oxide".into(),
        (Cat::M(k, _), CHLORIDE) if sym(k) == "Na" => "Salt".into(),
        (Cat::M(k, _), SULFIDE) => {
            let min = match sym(k) {
                "Cu" => "covellite",
                "Fe" => "pyrrhotite",
                "Pb" => "galena",
                "Zn" => "sphalerite",
                "Hg" => "cinnabar",
                "Ag" => "acanthite",
                "Ni" => "millerite",
                "Co" => "jaipurite",
                "Mo" => "molybdenite",
                "Sb" => "stibnite",
                "Cd" => "greenockite",
                _ => "",
            };
            let n = format!("{} sulfide", cat_name(p.c));
            if min.is_empty() { n } else { format!("{n} ({min})") }
        }
        (c, a) => format!("{} {}", cat_name(c), an_name(a)),
    }
}

/// The colour a cation tints water (strong), where the table has none.
fn tint(c: Cat) -> [u8; 3] {
    let Cat::M(k, high) = c else { return CLEAR };
    match (sym(k), high) {
        ("Cu", _) => [30, 105, 240],
        ("Fe", false) => [150, 185, 110],
        ("Fe", true) => [200, 150, 50],
        ("Cr", false) => [70, 110, 225],
        ("Cr", true) => [70, 140, 90],
        ("Ni", _) => [70, 180, 110],
        ("Co", _) => [215, 90, 135],
        ("Mn", _) => [230, 170, 180],
        ("V", _) => [60, 90, 200],
        ("Au", _) => [230, 190, 60],
        ("Pd" | "Pt" | "Ir", _) => [200, 150, 70],
        _ => CLEAR,
    }
}

pub fn sol_color(p: Pair) -> [u8; 3] {
    info(p).map_or_else(|| tint(p.c), |x| x.sol)
}

pub fn crystal_color(p: Pair, dry: bool) -> [u8; 3] {
    match info(p) {
        Some(x) => match x.dries {
            Some((_, c)) if dry => c,
            _ => x.crystal,
        },
        None => tint(p.c).map(|c| (c as f32 * 0.85 + 30.0).min(255.0) as u8),
    }
}

/// The cations with salts, for the palette: each metal (in each of its
/// states), then ammonium.
pub fn cations() -> Vec<Cat> {
    let anions: Vec<u16> = (0..COUNT).filter(|&a| a != OXIDE && a != SULFIDE).collect();
    let mut v = Vec::new();
    for k in 0..METALS.len() {
        for high in [false, true] {
            if high && !has_high(k) {
                continue;
            }
            let c = Cat::M(k, high);
            if anions.iter().any(|&a| info(Pair::new(c, a)).is_some()) {
                v.push(c);
            }
        }
    }
    v.push(Cat::Nh4);
    v
}

pub fn cat_label(c: Cat) -> String {
    cat_name(c)
}

// ---- Crystals in the world ----

use crate::mat::{AMMONIA, CHLORINE, CO2, EMPTY, HCL_GAS, HEMATITE, HYDROXIDE as HYDROXIDE_MAT, METAL_SALT, NACL, NITROGEN, NO2, OXYGEN, SO2, STEAM};
use crate::world::World;

/// The crystals pair p comes out of water as: (material, extra). Salt is
/// Salt; insoluble hydroxides (and slaked lime) are their own material.
pub fn crystal_mat(p: Pair) -> (Mat, u16) {
    if p.a == OXIDE {
        return oxide_mat(p.c).unwrap_or((METAL_SALT, encode(p)));
    }
    match (p.c, p.a) {
        (Cat::M(k, _), CHLORIDE) if sym(k) == "Na" => (NACL, 0),
        (Cat::M(k, _), HYDROXIDE) if !matches!(sym(k), "Na" | "K" | "Li" | "Cs") => (HYDROXIDE_MAT, encode(p)),
        _ => (METAL_SALT, encode(p)),
    }
}

/// A cation's oxide, as the material it is (none: no such oxide here, or
/// one that doesn't keep: gold's, platinum's).
pub fn oxide_mat(c: Cat) -> Option<(Mat, u16)> {
    let Cat::M(k, high) = c else { return None };
    Some(match (sym(k), high) {
        ("Fe", false) => (crate::mat::WUSTITE, 0),
        ("Fe", true) => (HEMATITE, 0),
        ("Sn", true) => (crate::mat::CASSITERITE, 0),
        ("Cr", true) => (crate::mat::OXIDE, crate::solution::metal_code(k)),
        ("Sn", false) | ("Cr", false) | ("Au", _) | ("Pt", _) | ("Pd", _) | ("Ag", _) => return None,
        _ => crate::ore::oxide_of(k),
    })
}

/// What the picker calls cell m (with extra aux): a solution's pair, a
/// crystal's, or a plain oxide's (cation, OXIDE).
pub fn picked_pair(m: Mat, aux: u16) -> Option<Pair> {
    use crate::mat::{ALUMINA, COPPER_OXIDE, OXIDE as OXIDE_MAT, QUICKLIME};
    if let Some(p) = crate::solution::pair_of(m, aux).or_else(|| crystal_pair(m, aux)) {
        return Some(p);
    }
    Some(match m {
        QUICKLIME => Pair::metal(metal_index("Ca"), OXIDE),
        COPPER_OXIDE => Pair::metal(metal_index("Cu"), OXIDE),
        ALUMINA => Pair::metal(metal_index("Al"), OXIDE),
        OXIDE_MAT => {
            let k = crate::solution::metal_of(aux);
            Pair::new(Cat::M(k, has_high(k)), OXIDE)
        }
        _ => return None,
    })
}

/// The cations the picker offers, in order of atomic number (hydrogen
/// and ammonium first).
pub fn picker_cations() -> Vec<Cat> {
    const ORDER: [&str; 39] = [
        "Li", "Be", "Na", "Mg", "Al", "K", "Ca", "Ti", "V", "Cr", "Mn", "Fe", "Co", "Ni", "Cu", "Zn", "Ga", "Ge", "Sr", "Zr", "Nb", "Mo", "Ru", "Rh", "Pd", "Ag", "Cd", "In", "Sn", "Cs", "Ba", "La", "Ce", "Nd", "Hf", "Ta", "Pt", "Au", "Hg",
    ];
    let all = cations();
    let mut v = vec![Cat::H, Cat::Nh4];
    for s in ORDER {
        v.extend(all.iter().copied().filter(|c| matches!(c, Cat::M(k, _) if sym(*k) == s)));
    }
    let rest: Vec<Cat> = all.iter().copied().filter(|c| !v.contains(c)).collect();
    v.extend(rest);
    v
}

/// A cation's formula with its charge: Fe³⁺, NH₄⁺.
pub fn cat_formula(c: Cat) -> String {
    let base = match c {
        Cat::H => "H",
        Cat::Nh4 => "NH₄",
        Cat::M(k, _) => sym(k),
    };
    let q = match charge(c) {
        1 => "⁺",
        2 => "²⁺",
        3 => "³⁺",
        4 => "⁴⁺",
        5 => "⁵⁺",
        _ => "⁶⁺",
    };
    format!("{base}{q}")
}

/// The pair a crystal cell is (Salt, a metal salt, a hydroxide).
pub fn crystal_pair(m: Mat, aux: u16) -> Option<Pair> {
    match m {
        NACL => Some(Pair::metal(metal_index("Na"), CHLORIDE)),
        METAL_SALT => Some(decode(aux)),
        HYDROXIDE_MAT => Some(Pair { a: HYDROXIDE, ..decode(aux) }),
        _ => None,
    }
}

const N4: [(i32, i32); 4] = [(1, 0), (-1, 0), (0, 1), (0, -1)];

/// The most gas a release adds to a cell (atmospheres' worth): little, so
/// it comes out near the pressure round it, as a bubble does (a burst of
/// several atmospheres expands, and cools as it does, then rings).
const LIFT: f32 = 0.3;

/// A gas cell holding more than this (atmospheres' worth) takes no more.
const FULL: f32 = 4.0;

/// Moles of gas a m³ at an atmosphere and room temperature (what `gd`
/// counts).
pub const MOL_PER_GD: f32 = 101_325.0 / (8.314 * 293.0);

/// Puts `mol` moles (a m³ of the cell's size) of gas g into the open cells
/// round i (and i, if `here`), adding to the same gas already there; with
/// none beside it, up through the powder or liquid round it to the nearest
/// open cell (a bubble rising): false if there's nowhere for it.
pub fn put_gas(w: &mut World, i: usize, here: bool, g: Mat, mol: f32, t: f32) -> bool {
    let mut left = mol;
    let mut from = i;
    let mut here = here;
    let mut placed = false;
    // (What the cells round it can't hold goes on up, a few times over;
    // the last place takes the rest.)
    for hop in 0..6 {
        match put_gas_part(w, from, here, g, left, t, hop == 5) {
            Some(rest) => {
                placed = true;
                left = rest;
            }
            None if hop == 0 => {}
            None => break,
        }
        if left <= 0.0 {
            return true;
        }
        let Some(j) = seep(w, from, g) else {
            // Nowhere further: the rest where it got to.
            return put_gas_part(w, from, here, g, left, t, true).is_some() || placed;
        };
        from = j;
        here = true;
    }
    placed
}

/// The same, only into the cells round i: all of it.
pub fn put_gas_near(w: &mut World, i: usize, here: bool, g: Mat, mol: f32, t: f32) -> bool {
    put_gas_part(w, i, here, g, mol, t, true).is_some()
}

/// The same, only starting from the cells beside i (and i, if `here`):
/// spread over as many open cells about them as keeps each to a couple
/// of atmospheres more (a cell of strong acid's worth of gas is a hundred
/// cells of it, which expands as it comes off), the air there pushed
/// aside.
/// How much warmer gas squeezed (as it's put in, quickly) to density gd
/// from p0 is: T ∝ ρ^(γ−1).
fn squeeze(gd: f32, p0: f32) -> f32 {
    (gd / p0).max(1.0).powf(crate::air::GAMMA - 1.0)
}

/// Gas into the open cells round i (see `put_gas`), at most a couple of
/// atmospheres more each unless `all`: what's left over (None: nowhere).
fn put_gas_part(w: &mut World, i: usize, here: bool, g: Mat, mol: f32, t: f32, all: bool) -> Option<f32> {
    let (x, y) = (i % w.w, i / w.w);
    // ("Full" by the pressure round it: in a vessel already pressed full
    // of gas, a little over that.)
    let (sum, cnt) = N4.iter().filter_map(|&(dx, dy)| w.nb(x, y, dx, dy)).filter(|&j| w.gd[j] >= 0.0 && mat::gas_open(w.mat[j])).fold((0.0, 0), |(s, c), j| (s + w.gd[j], c + 1));
    let full = FULL.max(1.5 * sum / cnt.max(1) as f32);
    // (How dense the gas round it was: what the gas put in is squeezed
    // from.)
    let p0 = if cnt > 0 { (sum / cnt as f32).max(0.05) } else { 1.0 };
    let open = |w: &World, j: usize| w.body[j] == 0 && (w.mat[j] == EMPTY || (w.mat[j] == g && w.gd[j] < full));
    let mut to: Vec<usize> = N4.iter().filter_map(|&(dx, dy)| w.nb(x, y, dx, dy)).filter(|&j| open(w, j)).collect();
    if here {
        to.push(i);
    }
    if to.is_empty() {
        return None;
    }
    let total = mol / MOL_PER_GD;
    let need = ((total / LIFT).ceil() as usize).clamp(1, 400);
    let mut k = 0;
    while to.len() < need && k < to.len() {
        let c = to[k];
        k += 1;
        let (cx, cy) = (c % w.w, c / w.w);
        for (dx, dy) in N4 {
            if let Some(j) = w.nb(cx, cy, dx, dy)
                && !to.contains(&j)
                && open(w, j)
            {
                to.push(j);
                if to.len() >= need {
                    break;
                }
            }
        }
    }
    // An empty cell taken: its air pushed into the air beside it (none:
    // not taken, unless it's all there is).
    let mut keep = Vec::with_capacity(to.len());
    for &j in &to {
        if w.mat[j] != EMPTY || w.gd[j] <= 0.0 {
            keep.push(j);
            continue;
        }
        let (jx, jy) = (j % w.w, j / w.w);
        // (Into the emptiest open cell beside it: none, it isn't taken.)
        let k = N4
            .iter()
            .filter_map(|&(dx, dy)| w.nb(jx, jy, dx, dy))
            .filter(|&k| w.mat[k] == EMPTY && w.body[k] == 0 && !to.contains(&k) && w.gd[k] >= 0.0)
            .min_by(|&a, &b| w.gd[a].total_cmp(&w.gd[b]));
        if let Some(k) = k {
            let (gj, gk) = (w.gd[j], w.gd[k]);
            w.o2[k] = (w.o2[k] * gk + w.o2[j] * gj) / (gj + gk).max(1e-9);
            for z in 0..crate::gases::NS {
                let v = (w.sp.get(k, z) * gk + w.sp.get(j, z) * gj) / (gj + gk).max(1e-9);
                w.sp.set(k, z, v);
            }
            // (Squeezed in, it warms, as squeezed gas does: let out
            // again it cools back, not below where it was.)
            let tm = (w.t[k] * gk + w.t[j] * gj) / (gj + gk).max(1e-9);
            w.t[k] = tm * squeeze(gk + gj, p0);
            w.gd[k] = gk + gj;
            w.pr[k] = w.gd[k] * w.t[k].max(1.0) / w.settings.ambient.max(1.0);
            w.gd[j] = 0.0;
            w.mark(k);
            keep.push(j);
        }
    }
    if keep.is_empty() {
        // (Nowhere to push the air: no room for the gas here.)
        return None;
    }
    let to = keep;
    let share = if all { total / to.len() as f32 } else { (total / to.len() as f32).min(LIFT) };
    let rest = (total - share * to.len() as f32).max(0.0) * MOL_PER_GD;
    for j in to {
        if w.mat[j] != g {
            // (Its air pushed out above: the gas alone.)
            w.set(j, g, t);
            w.gd[j] = share.max(1e-3);
        } else {
            let before = w.gd[j].max(0.0);
            let tm = (w.t[j] * before + t * share) / (before + share).max(1e-9);
            w.gd[j] = before + share;
            w.t[j] = tm;
        }
        let tj = w.t[j].max(1.0);
        w.pr[j] = w.gd[j] * tj / w.settings.ambient.max(1.0);
        w.mark(j);
    }
    Some(rest)
}

/// The nearest open cell (empty, or holding gas g) reached from i
/// through powder or liquid (up first), within some cells.
fn seep(w: &World, i: usize, g: Mat) -> Option<usize> {
    let mut seen = std::collections::HashSet::from([i]);
    let mut front = vec![i];
    // (Up, then the sides, then down.)
    const ORDER: [(i32, i32); 4] = [(0, -1), (1, 0), (-1, 0), (0, 1)];
    for _ in 0..40 {
        let mut next = Vec::new();
        for &c in &front {
            let (x, y) = (c % w.w, c / w.w);
            for (dx, dy) in ORDER {
                let Some(j) = w.nb(x, y, dx, dy) else { continue };
                if !seen.insert(j) {
                    continue;
                }
                if w.mat[j] == EMPTY || (w.mat[j] == g && w.gd[j] < FULL) {
                    return Some(j);
                }
                // (Through powder and liquid, and past another gas: a second
                // gas given off beside the first gets out past it.)
                if matches!(mat::get(w.mat[j]).kind, mat::Kind::Powder | mat::Kind::Liquid | mat::Kind::Gas) && w.body[j] == 0 {
                    next.push(j);
                }
            }
        }
        if next.is_empty() {
            break;
        }
        front = next;
    }
    None
}

/// Gas (its extra, and moles a formula's anion) that a salt gives off as
/// it breaks down: nitrates nitrogen dioxide, sulfates the trioxide...
fn an_gas(a: u16) -> (Mat, u16, f32) {
    match a {
        NITRATE => (NO2, 0, 1.0),
        SULFATE => (SO2, 1, 1.0),
        CHLORIDE => (CHLORINE, 0, 0.5),
        CARBONATE => (CO2, 0, 1.0),
        HYDROXIDE => (STEAM, 0, 0.5),
        SULFITE | SULFIDE => (SO2, 0, 1.0),
        // 2 MnO₄⁻ → MnO₂ + MnO₄²⁻... here: half a mole of oxygen each.
        PERMANGANATE => (OXYGEN, 0, 0.5),
        // (Burning off: carbon dioxide, four a dmgH.)
        DMG => (CO2, 0, 4.0),
        AMMINE => (AMMONIA, 0, 2.0),
        CHROMATE | DICHROMATE => (OXYGEN, 0, 0.75),
        _ => (NO2, 0, 1.0),
    }
}

/// How much of a crystal cell a breakdown event takes (the rest goes on
/// as the heat lets it).
const BITE: f32 = 0.05;

/// Crystal cell i (a metal salt or hydroxide), hot: dries (changing
/// colour), or breaks down a little at a time: to the oxide (or metal, or
/// another salt) and gas, by the mole. True if it did either (or is
/// waiting to).
pub fn heat(w: &mut World, i: usize, dh: f32) -> bool {
    let Some(p) = crystal_pair(w.mat[i], w.aux[i]) else { return false };
    let Some(x) = info(p) else { return false };
    let t = w.t[i];
    let dt = dh / w.settings.heat_speed.max(1.0);
    if let Some((td, _)) = x.dries
        && w.mat[i] == METAL_SALT
        && w.aux[i] & DRY == 0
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
    if p.a == SULFIDE {
        return roast(w, i, p, leaves, dt);
    }
    w.mark(i);
    // (Faster the hotter past it.)
    // (Ammonium dichromate, once going, burns through fast.)
    let volcano = p == Pair::new(Cat::Nh4, DICHROMATE);
    let rate = 8.0 * (1.0 + (t - tb) / 100.0).min(5.0) * if volcano { 4.0 } else { 1.0 };
    if !w.rng.chance((rate * dt).min(1.0)) {
        return true;
    }
    let bite = (if volcano { 5.0 * BITE } else { BITE }).min(w.fuel[i].max(0.0));
    let (nc, na, eq) = formula(p);
    // Formulas of the salt broken down (a m³).
    let formulas = bite * crystal_eq(p) * 1000.0 / eq;
    let (g, gaux, per) = an_gas(p.a);
    // Gas off: the anion's; ammonium's ammonia as well; the saltpetres
    // only oxygen (to the nitrite).
    let mut gases: Vec<(Mat, u16, f32)> = Vec::new();
    let mut heat_out = -100e3;
    match (p.c, p.a, leaves) {
        (_, NITRATE, Leaves::Salt(_)) => gases.push((OXYGEN, 0, 0.5 * na)),
        // NH₄NO₃ → N₂ + ½ O₂ + 2 H₂O, letting out heat (and NH₄NO₂ → N₂ +
        // 2 H₂O).
        (Cat::Nh4, NITRATE | NITRITE, _) => {
            gases.push((NITROGEN, 0, 1.0));
            gases.push((STEAM, 0, 2.0));
            if p.a == NITRATE {
                gases.push((OXYGEN, 0, 0.5));
            }
            heat_out = if p.a == NITRATE { 118e3 } else { 300e3 };
        }
        // (NH₄)₂Cr₂O₇ → Cr₂O₃ + N₂ + 4 H₂O: the volcano, which keeps
        // itself going.
        (Cat::Nh4, DICHROMATE, _) => {
            gases.push((NITROGEN, 0, 1.0));
            gases.push((STEAM, 0, 4.0));
            heat_out = 300e3;
        }
        (Cat::Nh4, CHLORIDE, _) => {
            gases.push((AMMONIA, 0, 1.0));
            gases.push((HCL_GAS, 0, 1.0));
        }
        (Cat::Nh4, _, _) => {
            gases.push((AMMONIA, 0, nc));
            gases.push((g, gaux, per * na));
        }
        _ => gases.push((g, gaux, per * na)),
    }
    let (x0, y0) = (i % w.w, i / w.w);
    let tg = w.t[i];
    for (z, &(gm, ga, n)) in gases.iter().enumerate() {
        if !put_gas(w, i, false, gm, n * formulas, tg) && z == 0 {
            // Nowhere for the gas: it waits. (Past the first, what's
            // already out stays out: going on beats making it twice.)
            return true;
        }
        if ga != 0 {
            for (dx, dy) in N4 {
                if let Some(j) = w.nb(x0, y0, dx, dy)
                    && w.mat[j] == gm
                {
                    w.aux[j] = ga;
                }
            }
        }
    }
    // (It takes heat to break, ~100 kJ a mole; ammonium nitrate gives it.)
    let q = heat_out * formulas * mat::VOL;
    if q > 0.0 {
        // (Giving heat, half of it to what's beside it: a front that
        // keeps itself going through the pile.)
        let nbs: Vec<usize> = N4.iter().filter_map(|&(dx, dy)| w.nb(x0, y0, dx, dy)).filter(|&j| w.mat[j] != EMPTY && mat::get(w.mat[j]).kind != mat::Kind::Gas).collect();
        if !nbs.is_empty() {
            let each = 0.5 * q / nbs.len() as f32;
            for &j in &nbs {
                w.t[j] += (each / w.cap(j).max(1e-9)).min(300.0);
                w.mark(j);
            }
            w.t[i] += (0.5 * q / w.cap(i).max(1e-9)).min(300.0);
        } else {
            w.t[i] += (q / w.cap(i).max(1e-9)).min(300.0);
        }
    } else {
        let dtemp = q / w.cap(i).max(1e-9);
        w.t[i] += dtemp.max(-30.0);
    }
    w.fuel[i] -= bite;
    if w.fuel[i] > 1e-3 {
        return true;
    }
    residue(w, i, p, leaves);
    true
}

/// A sulfide crystal cell i (pair p), hot enough, roasting in the air
/// beside it: MS + 1½ O₂ → MO + SO₂ (mercury's and silver's: MS + O₂ → M +
/// SO₂), letting out heat (~400 kJ a mole; it keeps itself going). As
/// fast as the air brings oxygen: a cell of galena takes some five
/// thousand cells of air's.
fn roast(w: &mut World, i: usize, p: Pair, leaves: Leaves, dt: f32) -> bool {
    let (x, y) = (i % w.w, i / w.w);
    // (Air, oxygen, or the air mixed into a gas beside it: its own fumes.)
    let o2_at = |w: &World, j: usize| match w.mat[j] {
        EMPTY | OXYGEN => crate::acid::oxygen_at(w, j),
        m if mat::get(m).kind == mat::Kind::Gas => w.o2[j].clamp(0.0, 1.0) * w.gd[j].max(0.0) * MOL_PER_GD,
        _ => 0.0,
    };
    // (A cell of the air the flow brings stands for `gas_factor` cells'
    // worth of it in heat time, as for a fire.)
    let gf = w.gas_factor().max(1.0);
    let air: Vec<(usize, f32)> = N4.iter().filter_map(|&(dx, dy)| w.nb(x, y, dx, dy)).map(|j| (j, o2_at(w, j) * gf)).filter(|&(_, o)| o > 0.0).collect();
    w.mark(i);
    let have: f32 = air.iter().map(|a| a.1).sum();

    if have <= 0.0 {
        return true;
    }
    let _ = dt;
    let bite = BITE.min(w.fuel[i].max(0.0));
    let (_, na, eq) = formula(p);
    let formulas = bite * crystal_eq(p) * 1000.0 / eq;
    let metal = matches!(leaves, Leaves::Metal);
    let o2_per = na * if metal { 1.0 } else { 1.5 };
    let need = formulas * o2_per;
    let got = need.min(have);
    let frac = got / need.max(1e-9);
    let tg = w.t[i];
    // (The fumes rise off it: let out a little above, not over the face
    // the air comes to.)
    let (from, here) = match air.iter().map(|a| a.0).find(|&j| j / w.w < y) {
        Some(j) => match w.nb(j % w.w, j / w.w, 0, -1) {
            Some(j2) if matches!(w.mat[j2], EMPTY) || w.mat[j2] == SO2 => (j2, true),
            _ => (i, false),
        },
        None => (i, false),
    };
    if !put_gas(w, from, here, SO2, na * formulas * frac, tg) {
        return true;
    }
    for &(j, o) in &air {
        let mol = got * o / have / gf;
        if matches!(w.mat[j], EMPTY | OXYGEN) {
            crate::acid::take_oxygen(w, j, mol);
        } else {
            w.o2[j] = (w.o2[j] - mol / (w.gd[j].max(1e-6) * MOL_PER_GD)).max(0.0);
            w.mark(j);
        }
    }
    let heat = if metal { 240e3 } else { 400e3 } * formulas * frac;
    let dtemp = heat * mat::VOL / w.cap(i).max(1e-9);
    w.t[i] += dtemp.clamp(0.0, 300.0);
    w.fuel[i] -= bite * frac;
    if w.fuel[i] <= 1e-3 {
        residue(w, i, p, leaves);
    }
    true
}

/// Crystal cell i (pair p) used up by breaking down or roasting: what's
/// left, from the whole cell's metal (by chance, by the mole).
fn residue(w: &mut World, i: usize, p: Pair, leaves: Leaves) {
    let mut mol = cat_mol_per_cell(p);
    let t = w.t[i];
    // What's left of the anion's own metal: ammonium dichromate's green
    // chromium oxide (two chromiums a formula); a permanganate's
    // manganese dioxide (as much of it as of the cation's oxide: one or
    // the other a cell).
    let own = match p.a {
        DICHROMATE if p.c == Cat::Nh4 => Some((metal_index("Cr"), 1.0)),
        PERMANGANATE if w.rng.chance(0.5) => Some((metal_index("Mn"), 2.0 * formula(p).1 / formula(p).0)),
        _ => None,
    };
    let (p, leaves) = match own {
        Some((k, per)) => {
            mol *= per;
            (Pair::metal(k, p.a), Leaves::Oxide)
        }
        None if p.a == PERMANGANATE => {
            mol *= 2.0;
            (p, leaves)
        }
        None => (p, leaves),
    };
    let (to, to_aux, per_cell) = match (p.c, leaves) {
        (Cat::M(k, _), Leaves::Metal) => {
            let m = if t >= METALS[k].melt { mat::metal_molten(k) } else { mat::metal_solid(k) };
            (m, 0, METALS[k].rho / METAL_BOIL[k].2)
        }
        (Cat::M(k, _), Leaves::Oxide) => {
            // (Iron's leave rust, Fe₂O₃, in air.)
            let (m, a) = if sym(k) == "Fe" { (HEMATITE, 0) } else { crate::ore::oxide_of(k) };
            // An oxide holds roughly half a cell of its metal's atoms.
            (m, a, 0.55 * METALS[k].rho / METAL_BOIL[k].2)
        }
        (c, Leaves::Salt(a2)) => {
            let q = Pair::new(c, a2);
            let (m, a) = crystal_mat(q);
            (m, a, cat_mol_per_cell(q))
        }
        _ => {
            w.clear_cell(i);
            return;
        }
    };
    if w.rng.chance((mol / per_cell).min(1.0)) {
        w.set_aux(i, to, t, to_aux);
    } else {
        w.clear_cell(i);
    }
}
