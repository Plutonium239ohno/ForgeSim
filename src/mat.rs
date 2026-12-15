//! The material table: one entry per material, with real properties.
//!
//! Each cell is 1 cm across (1 cm³). `rho` is the mass behind a cell's
//! heat capacity; phases of one substance share it, so melting and boiling
//! keep the mass (a "steam" cell is the vapour of one water cell). `weight`
//! is the density that decides what sinks through what.

pub type Mat = u8;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    /// The atmosphere's gas (or vacuum).
    Empty,
    /// Stays where it is put.
    Solid,
    /// Falls and piles up.
    Powder,
    /// Falls and spreads.
    Liquid,
    /// A vapour carried by the gas (rises when hot gas rises).
    Gas,
}

/// A change of phase at temperature `t` (K) into `to`, taking `latent`
/// J/kg (going up) or giving it back (going down).
#[derive(Clone, Copy, Debug)]
pub struct Transition {
    pub t: f32,
    pub to: Mat,
    pub latent: f32,
}

/// Burning: needs oxygen from the gas next to it.
#[derive(Clone, Copy, Debug)]
pub struct Burn {
    /// Below this nothing happens (K).
    pub ignite: f32,
    /// Heat released per kg of fuel burnt (J/kg).
    pub heat: f32,
    /// Oxygen used per kg of fuel (kg/kg).
    pub o2: f32,
    /// Fastest burning, per exposed face (kg/s).
    pub rate: f32,
    /// What is left when it has burnt (EMPTY: nothing).
    pub ash: Mat,
    /// Soot made per kg burnt (more when short of oxygen).
    pub soot: f32,
}

/// How a liquid flows.
#[derive(Clone, Copy, Debug)]
pub enum Flow {
    /// Chance per step of moving.
    Fluid(f32),
    /// Glass: very stiff just above its softening point, runnier as it heats.
    Glass,
}

#[derive(Clone, Copy, Debug)]
pub struct Material {
    pub name: &'static str,
    pub kind: Kind,
    pub color: [u8; 3],
    /// kg/m³ behind the heat capacity (shared by a substance's phases).
    pub rho: f32,
    /// kg/m³ for sinking and floating.
    pub weight: f32,
    /// Specific heat, J/(kg K).
    pub cp: f32,
    /// Thermal conductivity, W/(m K).
    pub k: f32,
    /// Emissivity for thermal radiation.
    pub eps: f32,
    pub up: Option<Transition>,
    pub down: Option<Transition>,
    pub burn: Option<Burn>,
    /// Heated without air: charred into this above this temperature
    /// (wood → charcoal).
    pub chars: Option<(f32, Mat)>,
    pub flow: Flow,
    pub desc: &'static str,
}

pub const EMPTY: Mat = 0;
pub const STONE: Mat = 1;
pub const BRICK: Mat = 2;
pub const IRON: Mat = 3;
pub const COPPER: Mat = 4;
pub const GLASS: Mat = 5;
pub const WOOD: Mat = 6;
pub const ICE: Mat = 7;
pub const SAND: Mat = 8;
pub const COAL: Mat = 9;
pub const CHARCOAL: Mat = 10;
pub const ASH: Mat = 11;
pub const WATER: Mat = 12;
pub const OIL: Mat = 13;
pub const MOLTEN_IRON: Mat = 14;
pub const MOLTEN_COPPER: Mat = 15;
pub const MOLTEN_GLASS: Mat = 16;
pub const LAVA: Mat = 17;
pub const STEAM: Mat = 18;
pub const INSULATION: Mat = 19;

const fn tr(t: f32, to: Mat, latent: f32) -> Option<Transition> {
    Some(Transition { t, to, latent })
}

const BASE: Material = Material {
    name: "",
    kind: Kind::Solid,
    color: [128, 128, 128],
    rho: 1000.0,
    weight: 1000.0,
    cp: 1000.0,
    k: 1.0,
    eps: 0.9,
    up: None,
    down: None,
    burn: None,
    chars: None,
    flow: Flow::Fluid(1.0),
    desc: "",
};

pub static MATERIALS: [Material; 20] = [
    Material { name: "Empty", kind: Kind::Empty, color: [0, 0, 0], rho: 0.0, weight: 0.0, k: 0.0, eps: 0.0, ..BASE },
    Material {
        name: "Stone",
        color: [112, 112, 118],
        rho: 2700.0,
        weight: 2700.0,
        cp: 790.0,
        k: 2.8,
        up: tr(1500.0, LAVA, 400e3),
        desc: "granite: melts to lava at about 1230 °C",
        ..BASE
    },
    Material {
        name: "Firebrick",
        color: [158, 72, 52],
        rho: 2000.0,
        weight: 2000.0,
        cp: 900.0,
        k: 1.0,
        up: tr(1900.0, LAVA, 400e3),
        desc: "fireclay brick: takes furnace heat (melts near 1630 °C), conducts it slowly",
        ..BASE
    },
    Material {
        name: "Iron",
        color: [92, 94, 100],
        rho: 7870.0,
        weight: 7870.0,
        cp: 450.0,
        k: 80.0,
        eps: 0.7,
        up: tr(1811.0, MOLTEN_IRON, 247e3),
        desc: "conducts heat well; glows red from ~525 °C, melts at 1538 °C",
        ..BASE
    },
    Material {
        name: "Copper",
        color: [184, 115, 60],
        rho: 8960.0,
        weight: 8960.0,
        cp: 385.0,
        k: 400.0,
        eps: 0.5,
        up: tr(1358.0, MOLTEN_COPPER, 205e3),
        desc: "conducts heat five times better than iron; melts at 1085 °C",
        ..BASE
    },
    Material {
        name: "Glass",
        color: [170, 205, 215],
        rho: 2500.0,
        weight: 2500.0,
        cp: 840.0,
        k: 1.0,
        up: tr(1000.0, MOLTEN_GLASS, 1e3),
        desc: "soda-lime glass: softens above ~730 °C, runs when much hotter",
        ..BASE
    },
    Material {
        name: "Wood",
        color: [122, 82, 46],
        rho: 600.0,
        weight: 600.0,
        cp: 1700.0,
        k: 0.15,
        burn: Some(Burn { ignite: 570.0, heat: 16e6, o2: 1.4, rate: 6.0e-6, ash: ASH, soot: 0.04 }),
        chars: Some((560.0, CHARCOAL)),
        desc: "burns in air from ~300 °C; heated without air it chars into charcoal",
        ..BASE
    },
    Material {
        name: "Ice",
        color: [190, 225, 245],
        rho: 1000.0,
        weight: 917.0,
        cp: 2100.0,
        k: 2.2,
        up: tr(273.15, WATER, 334e3),
        desc: "melts at 0 °C (takes 334 kJ/kg)",
        ..BASE
    },
    Material {
        name: "Sand",
        kind: Kind::Powder,
        color: [218, 192, 128],
        rho: 1600.0,
        weight: 1600.0,
        cp: 830.0,
        k: 0.3,
        up: tr(1986.0, MOLTEN_GLASS, 156e3),
        desc: "silica: melts into glass at ~1710 °C",
        ..BASE
    },
    Material {
        name: "Coal",
        kind: Kind::Powder,
        color: [36, 36, 40],
        rho: 1350.0,
        weight: 1350.0,
        cp: 1300.0,
        k: 0.25,
        burn: Some(Burn { ignite: 700.0, heat: 29e6, o2: 2.4, rate: 7.0e-6, ash: ASH, soot: 0.03 }),
        desc: "burns in air from ~430 °C (needs oxygen: in argon or vacuum it only gets hot)",
        ..BASE
    },
    Material {
        name: "Charcoal",
        kind: Kind::Powder,
        color: [52, 46, 46],
        rho: 400.0,
        weight: 400.0,
        cp: 1000.0,
        k: 0.1,
        burn: Some(Burn { ignite: 620.0, heat: 30e6, o2: 2.67, rate: 6.0e-6, ash: ASH, soot: 0.005 }),
        desc: "nearly pure carbon: burns hot and clean",
        ..BASE
    },
    Material {
        name: "Ash",
        kind: Kind::Powder,
        color: [168, 164, 158],
        rho: 600.0,
        weight: 600.0,
        cp: 800.0,
        k: 0.1,
        up: tr(1500.0, LAVA, 300e3),
        desc: "what burning leaves; fuses into slag at ~1230 °C",
        ..BASE
    },
    Material {
        name: "Water",
        kind: Kind::Liquid,
        color: [40, 92, 200],
        rho: 1000.0,
        weight: 1000.0,
        cp: 4186.0,
        k: 0.6,
        eps: 0.95,
        up: tr(373.15, STEAM, 2257e3),
        down: tr(273.15, ICE, 334e3),
        desc: "boils at 100 °C (2257 kJ/kg), freezes at 0 °C",
        ..BASE
    },
    Material {
        name: "Oil",
        kind: Kind::Liquid,
        color: [86, 64, 24],
        rho: 900.0,
        weight: 900.0,
        cp: 2000.0,
        k: 0.15,
        burn: Some(Burn { ignite: 530.0, heat: 44e6, o2: 3.4, rate: 1.5e-5, ash: EMPTY, soot: 0.08 }),
        flow: Flow::Fluid(0.6),
        desc: "floats on water; burns from ~260 °C, sooty",
        ..BASE
    },
    Material {
        name: "Molten iron",
        kind: Kind::Liquid,
        color: [120, 60, 30],
        rho: 7870.0,
        weight: 7000.0,
        cp: 820.0,
        k: 35.0,
        eps: 0.4,
        down: tr(1811.0, IRON, 247e3),
        flow: Flow::Fluid(0.8),
        desc: "freezes at 1538 °C",
        ..BASE
    },
    Material {
        name: "Molten copper",
        kind: Kind::Liquid,
        color: [130, 70, 35],
        rho: 8960.0,
        weight: 8000.0,
        cp: 530.0,
        k: 165.0,
        eps: 0.3,
        down: tr(1358.0, COPPER, 205e3),
        flow: Flow::Fluid(0.9),
        desc: "freezes at 1085 °C",
        ..BASE
    },
    Material {
        name: "Molten glass",
        kind: Kind::Liquid,
        color: [190, 120, 60],
        rho: 2500.0,
        weight: 2400.0,
        cp: 1300.0,
        k: 1.5,
        down: tr(1000.0, GLASS, 1e3),
        flow: Flow::Glass,
        desc: "stiff as toffee just above 730 °C, runny near 1500 °C",
        ..BASE
    },
    Material {
        name: "Lava",
        kind: Kind::Liquid,
        color: [110, 40, 20],
        rho: 2700.0,
        weight: 2600.0,
        cp: 1000.0,
        k: 1.5,
        down: tr(1450.0, STONE, 400e3),
        flow: Flow::Fluid(0.15),
        desc: "molten rock: sets into stone below ~1180 °C",
        ..BASE
    },
    Material {
        name: "Steam",
        kind: Kind::Gas,
        color: [200, 202, 212],
        rho: 1000.0,
        weight: 0.6,
        cp: 2010.0,
        k: 0.03,
        eps: 0.1,
        down: tr(373.15, WATER, 2257e3),
        desc: "water vapour: condenses below 100 °C",
        ..BASE
    },
    Material {
        name: "Insulation",
        color: [214, 206, 180],
        rho: 300.0,
        weight: 300.0,
        cp: 1000.0,
        k: 0.08,
        up: tr(1700.0, LAVA, 300e3),
        desc: "insulating firebrick: light, holds heat in (melts near 1430 °C)",
        ..BASE
    },
];

#[inline]
pub fn get(m: Mat) -> &'static Material {
    &MATERIALS[m as usize]
}

/// Mass of one cell (kg).
#[inline]
pub fn mass(m: Mat) -> f32 {
    get(m).rho * 1e-6
}

/// Heat capacity of one cell (J/K).
#[inline]
pub fn capacity(m: Mat) -> f32 {
    let x = get(m);
    x.rho * 1e-6 * x.cp
}

/// The palette, by group.
pub const GROUPS: [(&str, &[Mat]); 4] = [
    ("Solids", &[STONE, BRICK, INSULATION, IRON, COPPER, GLASS, WOOD, ICE]),
    ("Powders", &[SAND, COAL, CHARCOAL, ASH]),
    ("Liquids", &[WATER, OIL, LAVA, MOLTEN_IRON, MOLTEN_COPPER, MOLTEN_GLASS]),
    ("Gases", &[STEAM]),
];

/// The temperature a material is painted at (molten things come out
/// molten, ice cold), given the surroundings' temperature.
pub fn paint_temperature(m: Mat, ambient: f32) -> f32 {
    let x = get(m);
    match (x.kind, x.down, x.up) {
        // Liquids and vapours that only exist hot come out just above the
        // point where they would set.
        (Kind::Liquid | Kind::Gas, Some(d), _) if d.t > ambient => match m {
            MOLTEN_GLASS => 1700.0,
            _ => d.t + 60.0,
        },
        // Solids that only exist cold come out just below their melting point.
        (_, _, Some(u)) if u.t < ambient => u.t - 10.0,
        _ => ambient,
    }
}
