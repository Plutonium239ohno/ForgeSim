//! The material table: one entry per material, with real properties.
//!
//! Each cell is DX = 5 mm across. `rho` is the mass behind a cell's
//! heat capacity; phases of one substance share it, so melting and boiling
//! keep the mass (a "steam" cell is the vapour of one water cell). `weight`
//! is the density that decides what sinks through what.
//!
//! Metals come in pairs (solid, molten) built from one table, and mix into
//! alloys whose make-up each cell keeps (see alloy.rs).

use std::sync::LazyLock;

pub type Mat = u8;

/// Cell size (m), and a cell's volume and face area.
pub const DX: f32 = 0.005;
pub const VOL: f32 = DX * DX * DX;
pub const FACE: f32 = DX * DX;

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
    /// A vapour or gas of its own (rises when light, burns if fuel).
    Gas,
}

/// Where a material sits in the palette.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Group {
    Solids,
    Metals,
    Liquids,
    Gases,
    Fuels,
    Explosives,
    Devices,
    /// Sensors: what links start from.
    Sensors,
    /// Filters and one-way valves.
    Filters,
    /// Not in the palette (molten metals: paint the metal with Molten on;
    /// alloys: made by mixing).
    Hidden,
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
    /// It catches by itself above this (autoignition, K)...
    pub ignite: f32,
    /// ...or above this when a flame or fire touches it (flash point).
    pub flash: f32,
    /// Heat released per kg of fuel burnt (J/kg).
    pub heat: f32,
    /// Oxygen used per kg of fuel (kg/kg).
    pub o2: f32,
    /// Fastest burning, per exposed face (kg/s).
    pub rate: f32,
    /// What is left when it has burnt (EMPTY: nothing)...
    pub ash: Mat,
    /// ...and the chance a burnt cell leaves it (most fuel is nearly all
    /// carbon and leaves a little ash: the bed burns down).
    pub ash_chance: f32,
    /// Soot made per kg burnt (more when short of oxygen).
    pub soot: f32,
}

/// How a liquid flows.
#[derive(Clone, Copy, Debug)]
pub enum Flow {
    /// Chance per step of spreading.
    Fluid(f32),
    /// Glass: very stiff just above its softening point, runnier as it heats.
    Glass,
}

/// Devices: cells that do something every step.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Device {
    /// Holds its own temperature (set when painted).
    Heater,
    Cooler,
    /// Keeps making the first material that touches it.
    Spawner,
    /// Removes whatever touches it.
    Drain,
    /// Reads the temperature where it is (Readings).
    Detector,
    /// Blows gas one way (gas passes through).
    Fan,
    /// Moves liquids and powders one way.
    Pump,
    /// Sparks along its whole length when a moving object touches it.
    Spark,
    /// Turned by gas flowing through it (power out).
    Turbine,
    /// On while a moving object touches it.
    Contact,
    /// Clicked on and off.
    Switch,
    /// On and off by turns.
    Clock,
    /// Opens while it's on.
    Valve,
    /// Lets only some things through (see `filter_passes`).
    Filter,
    /// Lets gas and matter through one way only.
    Check,
    /// Passes what goes into it to another layer.
    Port,
    /// Reads the gas passing through it (pressure, flow, temperature).
    Gauge,
    /// On while matter touches it.
    Presence,
}

#[derive(Clone, Copy, Debug)]
pub struct Material {
    pub name: &'static str,
    pub kind: Kind,
    pub group: Group,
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
    /// Heated (with or without air): turns into this above this
    /// temperature (wood → charcoal, diamond → coke).
    pub chars: Option<(f32, Mat)>,
    pub flow: Flow,
    pub device: Option<Device>,
    /// Gas can flow through it (fans, turbines).
    pub gas_open: bool,
    /// Index in METALS, for metals (solid or molten).
    pub metal: Option<usize>,
    /// Molar mass (kg/mol), for substances whose boiling point moves with
    /// the pressure (see `boils_at`); 0 for the rest.
    pub molar: f32,
    pub desc: &'static str,
}

const BASE: Material = Material {
    name: "",
    kind: Kind::Solid,
    group: Group::Solids,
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
    device: None,
    gas_open: false,
    metal: None,
    molar: 0.0,
    desc: "",
};

/// The gas constant, J/(mol K).
pub const R_GAS: f32 = 8.314;

/// Where a substance that boils at `t0` K at one atmosphere (taking
/// `latent` J/kg, molar mass `molar` kg/mol) boils at `p` atm: the
/// Clausius–Clapeyron relation, 1/T = 1/T₀ − R·ln(p)/(L·M). Water boils
/// at 100 °C in the open, ~120 °C in a pressure cooker (2 atm), ~180 °C
/// in a 10 atm boiler, and at room temperature in a near-vacuum. (Kept
/// within a sane range: there's no critical point here.)
pub fn boils_at(t0: f32, latent: f32, molar: f32, p: f32) -> f32 {
    if molar <= 0.0 {
        return t0;
    }
    let b = latent * molar / R_GAS;
    let inv = 1.0 / t0 - p.clamp(1e-3, 1e3).ln() / b;
    (1.0 / inv.max(1e-6)).clamp(0.4 * t0, 2.5 * t0)
}

const fn tr(t: f32, to: Mat, latent: f32) -> Option<Transition> {
    Some(Transition { t, to, latent })
}

const fn burn(ignite: f32, heat: f32, o2: f32, rate: f32, ash: Mat, soot: f32) -> Option<Burn> {
    Some(Burn { ignite, flash: ignite, heat, o2, rate, ash, ash_chance: 1.0, soot })
}

/// The same with a flash point below the autoignition temperature.
const fn flash(b: Option<Burn>, t: f32) -> Option<Burn> {
    match b {
        Some(mut b) => {
            b.flash = t;
            Some(b)
        }
        None => None,
    }
}

const fn burn_ash(ignite: f32, heat: f32, o2: f32, rate: f32, ash_chance: f32, soot: f32) -> Option<Burn> {
    Some(Burn { ignite, flash: ignite * 0.85, heat, o2, rate, ash: ASH, ash_chance, soot })
}

// ---- Ids (the table below is built in this order; a test checks it) ----
pub const EMPTY: Mat = 0;
pub const STONE: Mat = 1;
pub const BRICK: Mat = 2;
pub const INSULATION: Mat = 3;
pub const GLASS: Mat = 4;
pub const ICE: Mat = 5;
pub const DIAMOND: Mat = 6;
pub const SAND: Mat = 7;
pub const ASH: Mat = 8;
pub const COKE: Mat = 9;
pub const WATER: Mat = 10;
pub const LAVA: Mat = 11;
pub const MOLTEN_GLASS: Mat = 12;
pub const STEAM: Mat = 13;
pub const WOOD: Mat = 14;
pub const COAL: Mat = 15;
pub const CHARCOAL: Mat = 16;
pub const CRUDE: Mat = 17;
pub const GASOLINE: Mat = 18;
pub const KEROSENE: Mat = 19;
pub const DIESEL: Mat = 20;
pub const TAR: Mat = 21;
pub const OIL_VAPOUR: Mat = 22;
pub const HYDROGEN: Mat = 23;
pub const HEATER: Mat = 24;
pub const COOLER: Mat = 25;
pub const SPAWNER: Mat = 26;
pub const DRAIN: Mat = 27;
pub const DETECTOR: Mat = 28;
pub const FAN: Mat = 29;
pub const PUMP: Mat = 30;
pub const TURBINE: Mat = 31;
pub const ALLOY: Mat = 32;
pub const MOLTEN_ALLOY: Mat = 33;
/// First metal: metal k is METAL0 + 2k (solid), + 1 (molten).
pub const METAL0: Mat = 34;
/// Fire: a short-lived flame you can paint to light things.
pub const FIRE: Mat = METAL0 + 2 * NMETALS as Mat;
// Iron oxides and alumina.
pub const HEMATITE: Mat = FIRE + 1;
pub const MAGNETITE: Mat = FIRE + 2;
pub const WUSTITE: Mat = FIRE + 3;
pub const ALUMINA: Mat = FIRE + 4;
// Gases (and their condensed forms).
pub const OXYGEN: Mat = FIRE + 5;
pub const NITROGEN: Mat = FIRE + 6;
pub const LIQUID_NITROGEN: Mat = FIRE + 7;
pub const CO2: Mat = FIRE + 8;
pub const DRY_ICE: Mat = FIRE + 9;
pub const METHANE: Mat = FIRE + 10;
pub const HELIUM: Mat = FIRE + 11;
pub const PROPANE: Mat = FIRE + 12;
pub const REFRIGERANT: Mat = FIRE + 13;
pub const REFRIGERANT_GAS: Mat = FIRE + 14;
// Explosives.
pub const GUNPOWDER: Mat = FIRE + 15;
pub const TNT: Mat = FIRE + 16;
pub const NITRO: Mat = FIRE + 17;
pub const THERMITE: Mat = FIRE + 18;
pub const FUSE: Mat = FIRE + 19;
/// First powdered twin: POWDER0 + k is the powder of POWDERABLE[k].
pub const POWDER0: Mat = FIRE + 20;
/// Alcohol (ethanol) and its vapour, after the powders.
pub const ALCOHOL: Mat = POWDER0 + POWDERABLE.len() as Mat;
pub const ALCOHOL_VAPOUR: Mat = ALCOHOL + 1;
/// Spark plug: a wire that sparks along its length when a moving object
/// touches it.
pub const SPARK: Mat = ALCOHOL + 2;
/// Signals (see signals.rs): sensors that switch devices linked to them.
/// A contact: on while a moving object touches or passes over it.
pub const CONTACT: Mat = ALCOHOL + 3;
/// A switch: clicked on and off (with the wire tool).
pub const SWITCH: Mat = ALCOHOL + 4;
/// A clock: on half of every period (its aux, in steps).
pub const CLOCK: Mat = ALCOHOL + 5;
/// A valve: a wall that opens (to gas, liquids and powders) while it's on.
pub const VALVE: Mat = ALCOHOL + 6;
pub const VALVE_OPEN: Mat = ALCOHOL + 7;
/// Filters: walls that let some things through (across, however thick, to
/// the first cell past them). Air and gas filters let the gas through too.
pub const AIR_FILTER: Mat = ALCOHOL + 8;
pub const GAS_FILTER: Mat = ALCOHOL + 9;
pub const LIQUID_FILTER: Mat = ALCOHOL + 10;
pub const POWDER_FILTER: Mat = ALCOHOL + 11;
pub const METAL_FILTER: Mat = ALCOHOL + 12;
pub const ALLOY_FILTER: Mat = ALCOHOL + 13;
/// Lets through what is hotter (colder) than its set temperature (aux).
pub const HOT_FILTER: Mat = ALCOHOL + 14;
pub const COLD_FILTER: Mat = ALCOHOL + 15;
/// Lets through only one material: the first to try (aux, 0 till then).
pub const ONLY_FILTER: Mat = ALCOHOL + 16;
/// A one-way valve: open while the pressure behind it is higher than in
/// front (gas and matter pass the way it points, aux & 3).
pub const CHECK_VALVE: Mat = ALCOHOL + 17;
pub const CHECK_OPEN: Mat = ALCOHOL + 18;
/// Sensors the gas passes through: on at or above their setting (aux, its
/// low 15 bits): pressure in hundredths of an atmosphere, flow in cm/s,
/// gas temperature in K.
pub const PRESSURE_SENSOR: Mat = ALCOHOL + 19;
pub const FLOW_SENSOR: Mat = ALCOHOL + 20;
pub const AIR_THERMOMETER: Mat = ALCOHOL + 21;
/// On while a grain, drop, vapour or moving object touches it.
pub const MATTER_SENSOR: Mat = ALCOHOL + 22;
/// Metal vapours: METAL_VAPOUR0 + k boils off molten METALS[k].
pub const METAL_VAPOUR0: Mat = ALCOHOL + 23;
pub const fn metal_vapour(k: usize) -> Mat {
    METAL_VAPOUR0 + k as Mat
}
pub const ROCK_VAPOUR: Mat = METAL_VAPOUR0 + NMETALS as Mat;
pub const SILICA_VAPOUR: Mat = ROCK_VAPOUR + 1;
pub const LIQUID_OXYGEN: Mat = ROCK_VAPOUR + 2;
pub const LIQUID_HYDROGEN: Mat = ROCK_VAPOUR + 3;
pub const LIQUID_METHANE: Mat = ROCK_VAPOUR + 4;
pub const LIQUID_HELIUM: Mat = ROCK_VAPOUR + 5;
pub const LIQUID_PROPANE: Mat = ROCK_VAPOUR + 6;
/// Liquid CO₂: only above 5.1 atm (below, dry ice turns straight to gas).
pub const LIQUID_CO2: Mat = ROCK_VAPOUR + 7;
pub const ARGON: Mat = ROCK_VAPOUR + 8;
pub const LIQUID_ARGON: Mat = ROCK_VAPOUR + 9;
pub const AMMONIA: Mat = ROCK_VAPOUR + 10;
pub const LIQUID_AMMONIA: Mat = ROCK_VAPOUR + 11;
pub const SALT: Mat = ROCK_VAPOUR + 12;
pub const MOLTEN_SALT: Mat = ROCK_VAPOUR + 13;
/// What goes into it comes out at the same place on another layer (aux,
/// its low bits: which, 0 the world).
pub const PORT: Mat = ROCK_VAPOUR + 14;

/// CO₂'s triple point: below this pressure (atm) there's no liquid.
pub const CO2_TRIPLE_P: f32 = 5.11;
pub const CO2_TRIPLE_T: f32 = 216.6;

/// Metals boiling: (boiling point at 1 atm (K), latent heat (J/kg),
/// molar mass (kg/mol)), in the order of METALS.
pub const METAL_BOIL: [(f32, f32, f32); NMETALS] = [
    (3134.0, 6.09e6, 0.0558),
    (2835.0, 4.73e6, 0.0635),
    (2792.0, 10.5e6, 0.0270),
    (1615.0, 21.2e6, 0.00694),
    (1363.0, 5.24e6, 0.0243),
    (2875.0, 2.49e6, 0.1187),
    (2022.0, 0.866e6, 0.2072),
    (1180.0, 1.76e6, 0.0654),
    (3129.0, 1.67e6, 0.1970),
    (2435.0, 2.36e6, 0.1079),
    (3186.0, 6.43e6, 0.0587),
    (3560.0, 8.87e6, 0.0479),
    (5828.0, 4.21e6, 0.1838),
    (630.0, 0.295e6, 0.2006),
];

/// A filter (of any kind).
pub fn is_filter(m: Mat) -> bool {
    (AIR_FILTER..=ONLY_FILTER).contains(&m)
}

/// Does filter `f` (its aux `aux`) let material `m` at `t` K through?
pub fn filter_passes(f: Mat, aux: u16, m: Mat, t: f32) -> bool {
    let x = get(m);
    let moves = matches!(x.kind, Kind::Liquid | Kind::Powder | Kind::Gas);
    moves
        && match f {
            GAS_FILTER => x.kind == Kind::Gas,
            LIQUID_FILTER => x.kind == Kind::Liquid,
            POWDER_FILTER => x.kind == Kind::Powder,
            METAL_FILTER => is_molten_metal(m) || unpowdered(m).is_some_and(|b| get(b).metal.is_some()),
            ALLOY_FILTER => is_alloy(m),
            HOT_FILTER => t > aux as f32,
            COLD_FILTER => t < aux as f32,
            ONLY_FILTER => aux == 0 || aux as Mat == m,
            _ => false,
        }
}

/// Solids that come powdered too (paint with Powdered on), and the name
/// of the powder.
pub const POWDERABLE: [(Mat, &str); 20] = [
    (STONE, "Gravel"),
    (BRICK, "Brick dust"),
    (INSULATION, "Insulation dust"),
    (GLASS, "Glass powder"),
    (ICE, "Snow"),
    (DIAMOND, "Diamond dust"),
    (WOOD, "Sawdust"),
    (DRY_ICE, "Dry ice snow"),
    (metal_solid(0), "Iron powder"),
    (metal_solid(1), "Copper powder"),
    (metal_solid(2), "Aluminium powder"),
    (metal_solid(3), "Lithium powder"),
    (metal_solid(4), "Magnesium powder"),
    (metal_solid(5), "Tin powder"),
    (metal_solid(6), "Lead powder"),
    (metal_solid(7), "Zinc powder"),
    (metal_solid(8), "Gold dust"),
    (metal_solid(9), "Silver powder"),
    (metal_solid(10), "Nickel powder"),
    (metal_solid(11), "Titanium powder"),
];

/// The powdered form of a solid, if it has one.
pub fn powdered(m: Mat) -> Option<Mat> {
    POWDERABLE.iter().position(|p| p.0 == m).map(|k| POWDER0 + k as Mat)
}

/// What a powder is the powdered form of.
pub fn unpowdered(m: Mat) -> Option<Mat> {
    (m >= POWDER0 && ((m - POWDER0) as usize) < POWDERABLE.len()).then(|| POWDERABLE[(m - POWDER0) as usize].0)
}

/// Tungsten powder would be the 21st: kept to the useful ones.
const _: () = assert!(POWDERABLE.len() == 20);

/// Explosives: what sets them off and how hard they go.
#[derive(Clone, Copy, Debug)]
pub struct Blast {
    /// Goes off above this (K).
    pub trigger: f32,
    /// Reach of the blast (cells); 0: it burns fast instead (deflagrates).
    pub radius: f32,
    /// Heat it lets out (J/kg).
    pub heat: f32,
}

pub fn blast(m: Mat) -> Option<Blast> {
    match m {
        GUNPOWDER => Some(Blast { trigger: 600.0, radius: 0.0, heat: 3e6 }),
        TNT => Some(Blast { trigger: 570.0, radius: 7.0, heat: 4.6e6 }),
        NITRO => Some(Blast { trigger: 480.0, radius: 9.0, heat: 6.3e6 }),
        _ => None,
    }
}

/// A metal: name, solid and liquid properties, melting point.
pub struct Metal {
    pub name: &'static str,
    pub molten: &'static str,
    pub symbol: &'static str,
    pub color: [u8; 3],
    pub rho: f32,
    pub cp: f32,
    pub k: f32,
    /// Liquid: specific heat, conductivity, density.
    pub cp_l: f32,
    pub k_l: f32,
    pub rho_l: f32,
    /// Melting point (K) and latent heat (J/kg).
    pub melt: f32,
    pub latent: f32,
    pub eps: f32,
    pub burn: Option<Burn>,
    pub desc: &'static str,
}

pub const NMETALS: usize = 14;

pub static METALS: [Metal; NMETALS] = [
    Metal { name: "Iron", molten: "Molten iron", symbol: "Fe", color: [92, 94, 100], rho: 7870.0, cp: 450.0, k: 80.0, cp_l: 820.0, k_l: 35.0, rho_l: 7000.0, melt: 1811.0, latent: 247e3, eps: 0.7, burn: None, desc: "glows red from ~525 °C, melts at 1538 °C" },
    Metal { name: "Copper", molten: "Molten copper", symbol: "Cu", color: [184, 115, 60], rho: 8960.0, cp: 385.0, k: 400.0, cp_l: 530.0, k_l: 165.0, rho_l: 8000.0, melt: 1358.0, latent: 205e3, eps: 0.5, burn: None, desc: "conducts heat superbly; melts at 1085 °C" },
    Metal { name: "Aluminium", molten: "Molten aluminium", symbol: "Al", color: [192, 197, 207], rho: 2700.0, cp: 900.0, k: 237.0, cp_l: 1180.0, k_l: 90.0, rho_l: 2375.0, melt: 933.0, latent: 397e3, eps: 0.2, burn: None, desc: "light; melts at 660 °C without glowing" },
    Metal { name: "Lithium", molten: "Molten lithium", symbol: "Li", color: [206, 206, 214], rho: 534.0, cp: 3580.0, k: 85.0, cp_l: 4380.0, k_l: 45.0, rho_l: 512.0, melt: 454.0, latent: 432e3, eps: 0.3, burn: burn(460.0, 43e6, 1.15, 4e-6, ASH, 0.01), desc: "floats on water and fizzes in it (hydrogen); burns once molten" },
    Metal { name: "Magnesium", molten: "Molten magnesium", symbol: "Mg", color: [200, 200, 206], rho: 1740.0, cp: 1020.0, k: 156.0, cp_l: 1360.0, k_l: 80.0, rho_l: 1580.0, melt: 923.0, latent: 368e3, eps: 0.3, burn: burn(900.0, 24.7e6, 0.66, 1e-5, ASH, 0.0), desc: "burns blinding white from ~630 °C" },
    Metal { name: "Tin", molten: "Molten tin", symbol: "Sn", color: [200, 200, 190], rho: 7310.0, cp: 228.0, k: 67.0, cp_l: 270.0, k_l: 30.0, rho_l: 6990.0, melt: 505.0, latent: 59e3, eps: 0.3, burn: None, desc: "melts at 232 °C; with copper: bronze" },
    Metal { name: "Lead", molten: "Molten lead", symbol: "Pb", color: [100, 105, 116], rho: 11340.0, cp: 129.0, k: 35.0, cp_l: 150.0, k_l: 16.0, rho_l: 10660.0, melt: 601.0, latent: 23e3, eps: 0.3, burn: None, desc: "very heavy; melts at 327 °C" },
    Metal { name: "Zinc", molten: "Molten zinc", symbol: "Zn", color: [172, 177, 182], rho: 7140.0, cp: 388.0, k: 116.0, cp_l: 480.0, k_l: 50.0, rho_l: 6570.0, melt: 693.0, latent: 113e3, eps: 0.3, burn: None, desc: "melts at 420 °C; with copper: brass" },
    Metal { name: "Gold", molten: "Molten gold", symbol: "Au", color: [232, 190, 64], rho: 19300.0, cp: 129.0, k: 318.0, cp_l: 160.0, k_l: 105.0, rho_l: 17310.0, melt: 1337.0, latent: 64e3, eps: 0.1, burn: None, desc: "melts at 1064 °C" },
    Metal { name: "Silver", molten: "Molten silver", symbol: "Ag", color: [216, 216, 222], rho: 10490.0, cp: 235.0, k: 429.0, cp_l: 310.0, k_l: 175.0, rho_l: 9320.0, melt: 1235.0, latent: 105e3, eps: 0.1, burn: None, desc: "the best conductor of heat among metals; melts at 962 °C" },
    Metal { name: "Nickel", molten: "Molten nickel", symbol: "Ni", color: [160, 160, 148], rho: 8900.0, cp: 444.0, k: 91.0, cp_l: 730.0, k_l: 60.0, rho_l: 7810.0, melt: 1728.0, latent: 298e3, eps: 0.4, burn: None, desc: "melts at 1455 °C" },
    Metal { name: "Titanium", molten: "Molten titanium", symbol: "Ti", color: [150, 150, 162], rho: 4500.0, cp: 523.0, k: 22.0, cp_l: 1000.0, k_l: 30.0, rho_l: 4110.0, melt: 1941.0, latent: 295e3, eps: 0.5, burn: None, desc: "light, strong, conducts poorly; melts at 1668 °C" },
    Metal { name: "Tungsten", molten: "Molten tungsten", symbol: "W", color: [122, 122, 128], rho: 19300.0, cp: 132.0, k: 173.0, cp_l: 260.0, k_l: 70.0, rho_l: 17600.0, melt: 3695.0, latent: 285e3, eps: 0.4, burn: None, desc: "the highest melting point of any metal: 3422 °C" },
    Metal { name: "Mercury", molten: "Mercury", symbol: "Hg", color: [180, 184, 192], rho: 13530.0, cp: 140.0, k: 8.3, cp_l: 140.0, k_l: 8.3, rho_l: 13530.0, melt: 234.0, latent: 11e3, eps: 0.1, burn: None, desc: "liquid at room temperature; freezes at −39 °C" },
];

pub const fn metal_solid(k: usize) -> Mat {
    METAL0 + 2 * k as Mat
}

pub const fn metal_molten(k: usize) -> Mat {
    METAL0 + 2 * k as Mat + 1
}

pub const IRON: Mat = metal_solid(0);
pub const MOLTEN_IRON: Mat = metal_molten(0);
pub const COPPER: Mat = metal_solid(1);
pub const MOLTEN_COPPER: Mat = metal_molten(1);
pub const ALUMINIUM: Mat = metal_solid(2);
pub const LITHIUM: Mat = metal_solid(3);
pub const MAGNESIUM: Mat = metal_solid(4);
pub const TIN: Mat = metal_solid(5);
pub const MOLTEN_TIN: Mat = metal_molten(5);
pub const LEAD: Mat = metal_solid(6);
pub const ZINC: Mat = metal_solid(7);
pub const GOLD: Mat = metal_solid(8);
pub const SILVER: Mat = metal_solid(9);
pub const MERCURY: Mat = metal_molten(13);

pub static MATERIALS: LazyLock<Vec<Material>> = LazyLock::new(build);

/// What the hot loops need of each material, in a table indexed by the
/// material (no bounds check, one cache line or two).
#[derive(Clone, Copy)]
pub struct Lite {
    pub kind: Kind,
    /// Gas can be in it (empty space, vapour, a powder's gaps, a fan...).
    pub open: bool,
}

static LITE: LazyLock<[Lite; 256]> = LazyLock::new(|| {
    let mut t = [Lite { kind: Kind::Solid, open: false }; 256];
    for (i, m) in MATERIALS.iter().enumerate().take(256) {
        t[i] = Lite { kind: m.kind, open: m.gas_open || matches!(m.kind, Kind::Empty | Kind::Gas | Kind::Powder) };
    }
    t
});

/// The table of `Lite`s (fetch it once outside a loop).
#[inline]
pub fn lite() -> &'static [Lite; 256] {
    &LITE
}

fn build() -> Vec<Material> {
    use Group as G;
    use Kind as K;
    let mut v: Vec<Material> = Vec::new();
    let mut add = |id: Mat, m: Material| {
        assert_eq!(v.len(), id as usize, "material {} out of order", m.name);
        v.push(m);
    };
    add(EMPTY, Material { name: "Empty", kind: K::Empty, group: G::Hidden, color: [0, 0, 0], rho: 0.0, weight: 0.0, k: 0.0, eps: 0.0, ..BASE });
    add(STONE, Material { name: "Stone", color: [112, 112, 118], rho: 2700.0, weight: 2700.0, cp: 790.0, k: 2.8, up: tr(1500.0, LAVA, 400e3), desc: "granite: melts to lava at ~1230 °C", ..BASE });
    add(BRICK, Material { name: "Firebrick", color: [158, 72, 52], rho: 2000.0, weight: 2000.0, cp: 900.0, k: 1.0, up: tr(2050.0, LAVA, 400e3), desc: "high-duty fireclay: takes furnace heat (melts ~1780 °C), conducts it slowly", ..BASE });
    add(INSULATION, Material { name: "Insulation", color: [214, 206, 180], rho: 300.0, weight: 300.0, cp: 1000.0, k: 0.08, up: tr(1700.0, LAVA, 300e3), desc: "insulating firebrick: holds heat in", ..BASE });
    add(GLASS, Material { name: "Glass", color: [170, 205, 215], rho: 2500.0, weight: 2500.0, cp: 840.0, k: 1.0, up: tr(1000.0, MOLTEN_GLASS, 1e3), desc: "softens above ~730 °C", ..BASE });
    add(ICE, Material { name: "Ice", color: [190, 225, 245], rho: 1000.0, weight: 917.0, cp: 2100.0, k: 2.2, up: tr(273.15, WATER, 334e3), desc: "melts at 0 °C", ..BASE });
    add(DIAMOND, Material {
        name: "Diamond",
        color: [200, 236, 245],
        rho: 3510.0,
        weight: 3510.0,
        cp: 509.0,
        k: 2000.0,
        burn: burn(1000.0, 32.8e6, 2.67, 1e-6, EMPTY, 0.0),
        chars: Some((1900.0, COKE)),
        desc: "conducts heat best of all; burns in air above ~730 °C; turns to graphite (coke) above ~1630 °C",
        ..BASE
    });
    add(SAND, Material { name: "Sand", kind: K::Powder, group: G::Solids, color: [218, 192, 128], rho: 1600.0, weight: 1600.0, cp: 830.0, k: 0.3, up: tr(1986.0, MOLTEN_GLASS, 156e3), desc: "silica: melts into glass at ~1710 °C", ..BASE });
    add(ASH, Material { name: "Ash", kind: K::Powder, group: G::Solids, color: [168, 164, 158], rho: 600.0, weight: 600.0, cp: 800.0, k: 0.1, up: tr(1700.0, LAVA, 300e3), desc: "fuses into slag at ~1430 °C", ..BASE });
    add(COKE, Material {
        name: "Coke",
        kind: K::Powder,
        group: G::Fuels,
        color: [60, 60, 66],
        rho: 500.0,
        weight: 500.0,
        cp: 800.0,
        k: 0.2,
        burn: burn_ash(700.0, 31e6, 2.67, 6e-6, 0.1, 0.005),
        desc: "carbon left by cracking oil: burns hot",
        ..BASE
    });
    add(WATER, Material {
        name: "Water",
        kind: K::Liquid,
        group: G::Liquids,
        color: [40, 92, 200],
        rho: 1000.0,
        weight: 1000.0,
        cp: 4186.0,
        k: 0.6,
        eps: 0.95,
        up: tr(373.15, STEAM, 2257e3),
        down: tr(273.15, ICE, 334e3),
        desc: "boils at 100 °C, freezes at 0 °C",
        ..BASE
    });
    add(LAVA, Material { name: "Lava", kind: K::Liquid, group: G::Liquids, color: [110, 40, 20], rho: 2700.0, weight: 2600.0, cp: 1000.0, k: 1.5, down: tr(1450.0, STONE, 400e3), flow: Flow::Fluid(0.15), desc: "molten rock: sets below ~1180 °C", ..BASE });
    add(MOLTEN_GLASS, Material {
        name: "Molten glass",
        kind: K::Liquid,
        group: G::Liquids,
        color: [190, 120, 60],
        rho: 2500.0,
        weight: 2400.0,
        cp: 1300.0,
        k: 1.5,
        down: tr(1000.0, GLASS, 1e3),
        flow: Flow::Glass,
        desc: "stiff just above 730 °C, runny near 1500 °C",
        ..BASE
    });
    add(STEAM, Material { name: "Steam", kind: K::Gas, group: G::Gases, color: [200, 202, 212], rho: 1000.0, weight: 0.6, cp: 2010.0, k: 0.03, eps: 0.1, down: tr(373.15, WATER, 2257e3), desc: "condenses below 100 °C", ..BASE });
    add(WOOD, Material {
        name: "Wood",
        group: G::Fuels,
        color: [122, 82, 46],
        rho: 600.0,
        weight: 600.0,
        cp: 1700.0,
        k: 0.15,
        burn: burn_ash(570.0, 16e6, 1.4, 6e-6, 0.08, 0.04),
        chars: Some((560.0, CHARCOAL)),
        desc: "burns from ~300 °C; heated without air it chars into charcoal",
        ..BASE
    });
    add(COAL, Material { name: "Coal", kind: K::Powder, group: G::Fuels, color: [36, 36, 40], rho: 1350.0, weight: 1350.0, cp: 1300.0, k: 0.25, burn: burn_ash(700.0, 29e6, 2.4, 7e-6, 0.25, 0.03), desc: "burns from ~430 °C, smoky", ..BASE });
    add(CHARCOAL, Material { name: "Charcoal", kind: K::Powder, group: G::Fuels, color: [52, 46, 46], rho: 400.0, weight: 400.0, cp: 1000.0, k: 0.1, burn: burn_ash(620.0, 30e6, 2.67, 6e-6, 0.06, 0.005), desc: "nearly pure carbon: burns hot and clean", ..BASE });
    add(CRUDE, Material {
        name: "Crude oil",
        kind: K::Liquid,
        group: G::Fuels,
        color: [40, 30, 18],
        rho: 870.0,
        weight: 870.0,
        cp: 2000.0,
        k: 0.15,
        up: tr(470.0, OIL_VAPOUR, 300e3),
        burn: flash(burn(520.0, 42e6, 3.4, 8e-6, EMPTY, 0.1), 260.0),
        flow: Flow::Fluid(0.4),
        desc: "boiled, it gives oil vapour (which condenses into gasoline, kerosene or diesel by how cold it meets) and leaves tar",
        ..BASE
    });
    add(GASOLINE, Material {
        name: "Gasoline",
        kind: K::Liquid,
        group: G::Fuels,
        color: [210, 190, 90],
        rho: 740.0,
        weight: 740.0,
        cp: 2200.0,
        k: 0.12,
        up: tr(400.0, OIL_VAPOUR, 350e3),
        burn: flash(burn(520.0, 46e6, 3.5, 2e-5, EMPTY, 0.03), 230.0),
        desc: "light fuel: boils off easily, burns fast",
        ..BASE
    });
    add(KEROSENE, Material {
        name: "Kerosene",
        kind: K::Liquid,
        group: G::Fuels,
        color: [180, 200, 220],
        rho: 800.0,
        weight: 800.0,
        cp: 2010.0,
        k: 0.15,
        up: tr(500.0, OIL_VAPOUR, 300e3),
        burn: flash(burn(500.0, 43e6, 3.4, 1.2e-5, EMPTY, 0.04), 320.0),
        desc: "lamp and jet fuel",
        ..BASE
    });
    add(DIESEL, Material {
        name: "Diesel",
        kind: K::Liquid,
        group: G::Fuels,
        color: [200, 150, 60],
        rho: 840.0,
        weight: 840.0,
        cp: 2050.0,
        k: 0.13,
        up: tr(600.0, OIL_VAPOUR, 250e3),
        burn: flash(burn(490.0, 45e6, 3.4, 1e-5, EMPTY, 0.05), 330.0),
        flow: Flow::Fluid(0.7),
        desc: "heavier fuel: ignites from heat alone at ~210 °C",
        ..BASE
    });
    add(TAR, Material {
        name: "Tar",
        kind: K::Liquid,
        group: G::Fuels,
        color: [22, 18, 16],
        rho: 1100.0,
        weight: 1100.0,
        cp: 1500.0,
        k: 0.2,
        burn: flash(burn(600.0, 40e6, 3.2, 5e-6, EMPTY, 0.15), 470.0),
        flow: Flow::Fluid(0.02),
        desc: "the heavy residue of crude: cracks into lighter fuel above ~450 °C",
        ..BASE
    });
    add(OIL_VAPOUR, Material {
        name: "Oil vapour",
        kind: K::Gas,
        group: G::Gases,
        color: [170, 150, 110],
        rho: 800.0,
        weight: 0.9,
        cp: 2000.0,
        k: 0.02,
        eps: 0.1,
        burn: flash(burn(520.0, 45e6, 3.4, 3e-5, EMPTY, 0.03), 200.0),
        desc: "condenses where it meets something cold: diesel (above ~250 °C), kerosene, or gasoline (below ~150 °C)",
        ..BASE
    });
    add(HYDROGEN, Material {
        name: "Hydrogen",
        kind: K::Gas,
        group: G::Gases,
        color: [210, 190, 230],
        rho: 100.0,
        weight: 0.09,
        cp: 14300.0,
        k: 0.18,
        eps: 0.05,
        burn: flash(burn(800.0, 120e6, 8.0, 5e-5, STEAM, 0.0), 20.0),
        desc: "lightest gas; burns to steam",
        ..BASE
    });
    let dev = |name: &'static str, color: [u8; 3], d: Device, k: f32, open: bool, desc: &'static str| Material {
        name,
        group: G::Devices,
        color,
        rho: 3000.0,
        weight: 3000.0,
        cp: 500.0,
        k,
        device: Some(d),
        gas_open: open,
        desc,
        ..BASE
    };
    add(HEATER, dev("Heater", [214, 84, 44], Device::Heater, 50.0, false, "stays at its set temperature"));
    add(COOLER, dev("Cooler", [70, 150, 226], Device::Cooler, 50.0, false, "stays at its set temperature"));
    add(SPAWNER, dev("Spawner", [60, 196, 120], Device::Spawner, 1.0, false, "keeps making whatever first touches it"));
    // Gas, and the heat it carries, pass through a drain as through open
    // space; it has next to no heat of its own.
    add(DRAIN, Material { rho: 30.0, cp: 1000.0, eps: 0.05, ..dev("Drain", [96, 48, 128], Device::Drain, 0.03, true, "deletes whatever falls, flows or drifts into it; air, pressure and heat pass through") });
    add(DETECTOR, Material { group: G::Sensors, ..dev("Heat sensor", [226, 206, 80], Device::Detector, 50.0, false, "reads the temperature where it is; on above the temperature it's set to (link it with the wire tool, W)") });
    add(FAN, dev("Fan", [150, 170, 192], Device::Fan, 1.0, true, "blows gas the way it was drawn, harder the deeper the fan; anything that falls or drifts into it is thrown out the front"));
    add(PUMP, dev("Pump", [86, 116, 200], Device::Pump, 1.0, false, "moves liquids and powders the way it was drawn"));
    add(TURBINE, dev("Turbine", [182, 178, 120], Device::Turbine, 1.0, true, "turned by gas flowing through: power"));
    add(ALLOY, Material { name: "Alloy", group: G::Hidden, color: [150, 140, 120], rho: 8000.0, weight: 8000.0, cp: 400.0, k: 50.0, eps: 0.5, desc: "metals mixed while molten", ..BASE });
    add(MOLTEN_ALLOY, Material { name: "Molten alloy", kind: K::Liquid, group: G::Hidden, color: [140, 90, 50], rho: 8000.0, weight: 7500.0, cp: 500.0, k: 30.0, eps: 0.4, flow: Flow::Fluid(0.8), desc: "metals mixed while molten", ..BASE });
    for (k, m) in METALS.iter().enumerate() {
        let liquid_at_room = m.melt < 280.0;
        add(metal_solid(k), Material {
            name: m.name,
            group: if liquid_at_room { G::Hidden } else { G::Metals },
            color: m.color,
            rho: m.rho,
            weight: m.rho,
            cp: m.cp,
            k: m.k,
            eps: m.eps,
            up: tr(m.melt, metal_molten(k), m.latent),
            burn: m.burn,
            metal: Some(k),
            desc: m.desc,
            ..BASE
        });
        let dim = |c: u8| (c as f32 * if liquid_at_room { 1.0 } else { 0.7 }) as u8;
        add(metal_molten(k), Material {
            name: m.molten,
            kind: K::Liquid,
            group: if liquid_at_room { G::Metals } else { G::Hidden },
            color: m.color.map(dim),
            rho: m.rho,
            weight: m.rho_l,
            cp: m.cp_l,
            k: m.k_l,
            eps: m.eps * 0.8,
            down: tr(m.melt, metal_solid(k), m.latent),
            burn: m.burn,
            flow: Flow::Fluid(0.85),
            metal: Some(k),
            desc: m.desc,
            ..BASE
        });
    }
    add(FIRE, Material {
        name: "Fire",
        kind: K::Gas,
        group: G::Fuels,
        color: [255, 150, 40],
        rho: 100.0,
        weight: 0.3,
        cp: 1000.0,
        k: 0.1,
        eps: 0.0,
        desc: "a flame: lights what it touches (if there is oxygen), then dies down",
        ..BASE
    });
    // ---- Iron oxides, alumina ----
    let oxide = |name: &'static str, color: [u8; 3], rho: f32, melt: f32, desc: &'static str| Material {
        name,
        kind: K::Powder,
        group: G::Solids,
        color,
        rho,
        weight: rho * 0.6,
        cp: 650.0,
        k: 0.4,
        up: tr(melt, LAVA, 450e3),
        desc,
        ..BASE
    };
    add(HEMATITE, oxide("Rust", [150, 62, 34], 5240.0, 1838.0, "hematite, Fe₂O₃: iron rusts in wet air; on hot charcoal or coke it gives the iron back (a bloomery)"));
    add(MAGNETITE, oxide("Magnetite", [40, 38, 40], 5170.0, 1870.0, "Fe₃O₄, black iron ore; reduces to iron on hot charcoal or coke"));
    add(WUSTITE, oxide("Scale", [66, 60, 58], 5700.0, 1650.0, "FeO: the black scale hot iron grows in air"));
    add(ALUMINA, Material { k: 0.6, cp: 880.0, ..oxide("Alumina", [236, 234, 228], 3950.0, 2345.0, "Al₂O₃: what aluminium burns to; melts at 2072 °C") });
    // ---- Gases ----
    let gas = |name: &'static str, color: [u8; 3], weight: f32, cp: f32, desc: &'static str| Material {
        name,
        kind: K::Gas,
        group: G::Gases,
        color,
        rho: 1000.0,
        weight,
        cp,
        k: 0.03,
        eps: 0.05,
        desc,
        ..BASE
    };
    add(OXYGEN, gas("Oxygen", [150, 200, 255], 1.43, 920.0, "pure oxygen: fire burns far hotter in it"));
    add(NITROGEN, Material { rho: 808.0, down: tr(77.4, LIQUID_NITROGEN, 199e3), ..gas("Nitrogen", [160, 170, 200], 1.25, 1040.0, "inert: smothers fire; liquefies at −196 °C") });
    add(LIQUID_NITROGEN, Material { name: "Liquid nitrogen", kind: K::Liquid, group: G::Liquids, color: [200, 220, 245], rho: 808.0, weight: 808.0, cp: 2040.0, k: 0.14, eps: 0.1, up: tr(77.4, NITROGEN, 199e3), flow: Flow::Fluid(1.0), desc: "boils at −196 °C, soaking up heat", ..BASE });
    add(CO2, Material { rho: 1560.0, down: tr(194.7, DRY_ICE, 571e3), ..gas("Carbon dioxide", [130, 130, 136], 1.98, 840.0, "heavy: pools low and smothers fire; freezes to dry ice at −78 °C") });
    add(DRY_ICE, Material { name: "Dry ice", color: [232, 236, 240], rho: 1560.0, weight: 1560.0, cp: 850.0, k: 0.6, up: tr(194.7, CO2, 571e3), desc: "solid CO₂: turns straight to gas at −78 °C", ..BASE });
    add(METHANE, Material { burn: flash(burn(810.0, 50e6, 4.0, 4e-5, STEAM, 0.0), 20.0), ..gas("Methane", [190, 210, 170], 0.72, 2220.0, "natural gas: light, burns to steam (and CO₂)") });
    add(HELIUM, gas("Helium", [240, 200, 210], 0.18, 5190.0, "very light and inert"));
    add(PROPANE, Material { burn: flash(burn(740.0, 46e6, 3.6, 4e-5, STEAM, 0.01), 20.0), ..gas("Propane", [200, 180, 150], 2.0, 1670.0, "heavier than air: pools in low places; burns hot") });
    add(REFRIGERANT, Material {
        name: "Refrigerant",
        kind: K::Liquid,
        group: G::Liquids,
        color: [150, 230, 220],
        rho: 1206.0,
        weight: 1206.0,
        cp: 1430.0,
        k: 1.0,
        eps: 0.2,
        up: tr(247.0, REFRIGERANT_GAS, 217e3),
        flow: Flow::Fluid(1.0),
        desc: "R-134a: boils at −26 °C in the open, soaking up heat; packed tight (pumped into a closed pipe) it only boils near 50 °C",
        ..BASE
    });
    // Condensing on a surface (and boiling off one) moves heat far faster
    // than still gas or liquid conducts it: an effective conductivity.
    add(REFRIGERANT_GAS, Material { rho: 1206.0, k: 5.0, down: tr(247.0, REFRIGERANT, 217e3), ..gas("Refrigerant gas", [120, 200, 190], 4.2, 850.0, "packed tight (pumped into a closed pipe) it condenses near 50 °C, giving off its heat") });
    // ---- Explosives ----
    add(GUNPOWDER, Material { name: "Gunpowder", kind: K::Powder, group: G::Explosives, color: [52, 52, 58], rho: 1700.0, weight: 1000.0, cp: 1000.0, k: 0.2, desc: "carries its own oxygen: flashes through in an instant from ~330 °C", ..BASE });
    add(TNT, Material { name: "TNT", group: G::Explosives, color: [196, 160, 80], rho: 1650.0, weight: 1650.0, cp: 1380.0, k: 0.26, desc: "detonates at ~300 °C, or when a blast reaches it", ..BASE });
    add(NITRO, Material { name: "Nitroglycerin", kind: K::Liquid, group: G::Explosives, color: [220, 216, 160], rho: 1600.0, weight: 1600.0, cp: 1200.0, k: 0.2, flow: Flow::Fluid(0.7), desc: "a touchy liquid: detonates at ~200 °C", ..BASE });
    add(THERMITE, Material { name: "Thermite", kind: K::Powder, group: G::Explosives, color: [120, 96, 92], rho: 4100.0, weight: 2400.0, cp: 750.0, k: 0.3, desc: "aluminium and rust: once lit (~1200 °C) it burns at ~2500 °C with no air, leaving molten iron", ..BASE });
    add(FUSE, Material { name: "Fuse", group: G::Explosives, color: [150, 110, 70], rho: 900.0, weight: 900.0, cp: 1300.0, k: 0.2, desc: "burns along at a steady pace, with or without air: light one end", ..BASE });
    // ---- Powders of the solids ----
    for (k, &(base, name)) in POWDERABLE.iter().enumerate() {
        let b = &get_in(&v, base).clone();
        let metal = b.metal;
        // Fine metal powders burn (iron sparks to rust, aluminium to alumina).
        let burn = match metal {
            Some(0) => burn(1100.0, 7.4e6, 0.43, 3e-6, HEMATITE, 0.0),
            Some(2) => burn(1000.0, 31e6, 0.89, 1e-5, ALUMINA, 0.0),
            Some(3) => burn(450.0, 43e6, 1.15, 1.5e-5, ASH, 0.01),
            Some(4) => burn(750.0, 24.7e6, 0.66, 3e-5, ASH, 0.0),
            Some(11) => burn(1000.0, 19.7e6, 0.67, 8e-6, ALUMINA, 0.0),
            _ => b.burn.map(|mut x| {
                x.rate *= 4.0;
                x
            }),
        };
        let c = b.color.map(|c| (c as f32 * 0.85 + 20.0).min(255.0) as u8);
        let m = Material {
            name,
            kind: K::Powder,
            group: G::Hidden,
            color: c,
            weight: b.rho * 0.6,
            k: (b.k * 0.02).clamp(0.05, 2.0),
            burn,
            metal: None,
            desc: b.desc,
            ..*b
        };
        assert_eq!(v.len(), (POWDER0 + k as Mat) as usize);
        v.push(m);
    }
    assert_eq!(v.len(), ALCOHOL as usize);
    v.push(Material {
        name: "Alcohol",
        kind: K::Liquid,
        group: G::Fuels,
        color: [214, 226, 236],
        rho: 789.0,
        weight: 789.0,
        cp: 2440.0,
        k: 0.17,
        up: tr(351.4, ALCOHOL_VAPOUR, 841e3),
        // Burns clean with a pale flame; flash point ~13 °C.
        burn: flash(burn(636.0, 26.8e6, 2.08, 1.6e-5, EMPTY, 0.0), 286.0),
        flow: Flow::Fluid(0.9),
        desc: "ethanol: boils at 78 °C, its vapour lights from a spark above ~13 °C and burns clean",
        ..BASE
    });
    v.push(Material {
        name: "Alcohol vapour",
        kind: K::Gas,
        group: G::Gases,
        color: [196, 210, 226],
        rho: 789.0,
        weight: 1.6,
        cp: 1700.0,
        k: 0.015,
        eps: 0.05,
        down: tr(351.4, ALCOHOL, 841e3),
        burn: flash(burn(636.0, 26.8e6, 2.08, 5e-5, EMPTY, 0.0), 286.0),
        desc: "heavier than air; condenses below 78 °C; burns clean",
        ..BASE
    });
    v.push(Material {
        k: 50.0,
        ..dev("Spark plug", [236, 226, 150], Device::Spark, 50.0, false, "sparks when a moving object touches it, or when a sensor linked to it comes on (wire tool, W)")
    });
    v.push(Material { group: Group::Sensors, ..dev("Contact", [120, 220, 170], Device::Contact, 50.0, false, "on while a moving object touches or passes over it (they pass over it): link it to a device with the wire tool (W)") });
    v.push(Material { group: Group::Sensors, ..dev("Switch", [220, 120, 120], Device::Switch, 50.0, false, "click it with the wire tool (W) to turn it on and off; link it to devices to control them") });
    v.push(Material { group: Group::Sensors, ..dev("Clock", [160, 140, 230], Device::Clock, 50.0, false, "on for half of every period, set when painted: link it to devices to run them by turns") });
    v.push(dev("Valve", [150, 120, 90], Device::Valve, 30.0, false, "a wall that opens while a sensor linked to it is on (wire tool, W): gas, liquids and powders pass"));
    v.push(Material {
        group: Group::Hidden,
        ..dev("Valve (open)", [190, 160, 120], Device::Valve, 30.0, true, "an open valve")
    });
    let filter = |name: &'static str, color: [u8; 3], open: bool, desc: &'static str| Material { group: Group::Filters, ..dev(name, color, Device::Filter, 1.0, open, desc) };
    v.push(filter("Air filter", [196, 214, 224], true, "a fine mesh: air (its pressure, flow and heat) passes, nothing else"));
    v.push(filter("Gas filter", [170, 200, 214], true, "air and gases pass (steam, fuel vapour, smoke...); liquids and powders don't"));
    v.push(filter("Liquid filter", [92, 140, 214], false, "only liquids pass (no gas, no powder)"));
    v.push(filter("Powder filter", [196, 170, 120], false, "a sieve: only powders pass"));
    v.push(filter("Metal filter", [150, 150, 160], false, "only metals pass: molten, or powdered"));
    v.push(filter("Alloy filter", [170, 150, 110], false, "only molten alloys pass"));
    v.push(filter("Heat filter", [226, 120, 80], false, "only what's hotter than its set temperature passes"));
    v.push(filter("Cold filter", [110, 170, 230], false, "only what's colder than its set temperature passes"));
    v.push(filter("Picky filter", [200, 150, 210], false, "only one material passes: the first that tries"));
    v.push(Material { group: Group::Filters, ..dev("One-way valve", [140, 190, 150], Device::Check, 30.0, false, "opens while the pressure behind it is higher than in front (a reed valve): gas and anything else pass only the way it points") });
    v.push(Material { group: Group::Hidden, ..dev("One-way valve (open)", [170, 220, 180], Device::Check, 30.0, true, "an open one-way valve") });
    // (Light, so they read the gas, not their own warmth.)
    let gauge = |name: &'static str, color: [u8; 3], desc: &'static str| Material { group: Group::Sensors, rho: 30.0, cp: 1000.0, eps: 0.05, ..dev(name, color, Device::Gauge, 0.03, true, desc) };
    v.push(gauge("Pressure sensor", [120, 200, 220], "air passes through it; on at or above the pressure it's set to (link it with the wire tool, W)"));
    v.push(gauge("Flow sensor", [150, 220, 200], "air passes through it; on while the air through it moves at least as fast as it's set to (wire tool, W)"));
    v.push(gauge("Air thermometer", [240, 170, 120], "air passes through it; reads the air's temperature, on above the temperature it's set to (wire tool, W)"));
    v.push(Material { group: Group::Sensors, ..dev("Matter sensor", [200, 220, 120], Device::Presence, 50.0, false, "on while a grain, drop, vapour or moving object touches it (wire tool, W)") });
    // ---- Vapours of the metals (paint a metal with Vapour on) ----
    for (k, m) in METALS.iter().enumerate() {
        let (boil, lv, molar) = METAL_BOIL[k];
        let name: &'static str = Box::leak(format!("{} vapour", m.name).into_boxed_str());
        let desc: &'static str = Box::leak(format!("boils off molten {} at {:.0} °C (in the open: hotter under pressure, cooler in a vacuum)", m.name.to_lowercase(), boil - 273.15).into_boxed_str());
        v.push(Material {
            name,
            kind: K::Gas,
            group: G::Hidden,
            color: m.color.map(|c| (c as f32 * 0.6 + 90.0).min(255.0) as u8),
            rho: m.rho,
            // (The gas's density at room conditions, for floating.)
            weight: molar * 101_325.0 / (R_GAS * 293.0),
            cp: 2.5 * R_GAS / molar,
            k: 0.05,
            eps: 0.05,
            down: tr(boil, metal_molten(k), lv),
            molar,
            desc,
            ..BASE
        });
        v[metal_molten(k) as usize].up = tr(boil, metal_vapour(k), lv);
        v[metal_molten(k) as usize].molar = molar;
    }
    v.push(Material { rho: 2700.0, cp: 1000.0, k: 0.05, molar: 0.06, down: tr(3200.0, LAVA, 8.7e6), ..gas("Rock vapour", [255, 210, 170], 2.5, 1000.0, "boiled-off rock: lava's vapour, from ~2900 °C") });
    v.push(Material { rho: 2500.0, cp: 1000.0, k: 0.05, molar: 0.06, down: tr(3223.0, MOLTEN_GLASS, 8.7e6), ..gas("Silica vapour", [255, 230, 200], 2.5, 1000.0, "boiled-off glass, from ~2950 °C") });
    let cold = |name: &'static str, color: [u8; 3], rho: f32, weight: f32, cp: f32, k: f32, up: Option<Transition>, molar: f32, desc: &'static str| Material { name, kind: K::Liquid, group: G::Liquids, color, rho, weight, cp, k, eps: 0.1, up, molar, flow: Flow::Fluid(1.0), desc, ..BASE };
    v.push(cold("Liquid oxygen", [150, 190, 245], 1000.0, 1141.0, 1700.0, 0.15, tr(90.2, OXYGEN, 213e3), 0.032, "pale blue; boils at −183 °C into pure oxygen"));
    v.push(cold("Liquid hydrogen", [215, 200, 240], 100.0, 71.0, 9700.0, 0.1, tr(20.3, HYDROGEN, 446e3), 0.002, "boils at −253 °C; very light"));
    v.push(Material { burn: v[METHANE as usize].burn, ..cold("Liquid methane", [190, 215, 175], 1000.0, 423.0, 3480.0, 0.19, tr(111.7, METHANE, 510e3), 0.016, "LNG: boils at −162 °C") });
    v.push(cold("Liquid helium", [245, 215, 225], 1000.0, 125.0, 4500.0, 0.02, tr(4.22, HELIUM, 20.7e3), 0.004, "boils at −269 °C: barely any latent heat"));
    v.push(Material { burn: v[PROPANE as usize].burn, ..cold("Liquid propane", [215, 195, 160], 1000.0, 580.0, 2500.0, 0.13, tr(231.0, PROPANE, 356e3), 0.044, "LPG: boils at −42 °C in the open; under ~8 atm it stays liquid at room temperature") });
    v.push(Material { down: tr(CO2_TRIPLE_T, DRY_ICE, 196e3), ..cold("Liquid CO₂", [200, 205, 215], 1560.0, 1100.0, 2000.0, 0.1, tr(CO2_TRIPLE_T, CO2, 348e3), 0.044, "only under 5.1 atm or more (below, CO₂ goes straight from dry ice to gas); boils at ~22 °C at 60 atm") });
    v.push(Material { rho: 1395.0, k: 0.018, molar: 0.040, down: tr(87.3, LIQUID_ARGON, 161e3), ..gas("Argon", [190, 170, 230], 1.78, 520.0, "inert and heavier than air: shields what's hot from oxygen") });
    v.push(cold("Liquid argon", [210, 195, 240], 1395.0, 1395.0, 1100.0, 0.12, tr(87.3, ARGON, 161e3), 0.040, "boils at −186 °C"));
    v.push(Material { rho: 682.0, k: 0.025, molar: 0.017, down: tr(239.8, LIQUID_AMMONIA, 1371e3), ..gas("Ammonia", [215, 225, 240], 0.73, 2100.0, "lighter than air; condenses at −33 °C, or at room temperature under ~9 atm: a refrigerant with a huge latent heat") });
    v.push(cold("Liquid ammonia", [225, 232, 245], 682.0, 682.0, 4700.0, 0.5, tr(239.8, AMMONIA, 1371e3), 0.017, "boils at −33 °C in the open, soaking up a lot of heat; under ~9 atm it stays liquid at room temperature"));
    v.push(Material { name: "Salt", kind: K::Powder, group: G::Solids, color: [236, 232, 226], rho: 1900.0, weight: 1300.0, cp: 1400.0, k: 0.6, eps: 0.9, up: tr(496.0, MOLTEN_SALT, 161e3), desc: "solar salt (sodium and potassium nitrates): melts at 223 °C into a liquid that stores heat", ..BASE });
    v.push(Material { name: "Molten salt", kind: K::Liquid, group: G::Liquids, color: [230, 190, 140], rho: 1900.0, weight: 1800.0, cp: 1500.0, k: 0.5, eps: 0.8, down: tr(496.0, SALT, 161e3), flow: Flow::Fluid(0.8), desc: "liquid from 223 °C to well past 500 °C: stores and carries heat (solar plants)", ..BASE });
    v.push(dev("Port", [120, 110, 190], Device::Port, 30.0, false, "what falls, flows or is pumped into it comes out at the same place on another layer (set when painted; scroll over it with the wire tool, W, to change which)"));
    assert_eq!(v.len() - 1, PORT as usize);
    // ---- Boiling that moves with the pressure: the vapours and liquids
    // that boil, and their molar masses ----
    let rock_up = tr(3200.0, ROCK_VAPOUR, 8.7e6);
    v[LAVA as usize].up = rock_up;
    v[LAVA as usize].molar = 0.06;
    v[MOLTEN_GLASS as usize].up = tr(3223.0, SILICA_VAPOUR, 8.7e6);
    v[MOLTEN_GLASS as usize].molar = 0.06;
    v[OXYGEN as usize].down = tr(90.2, LIQUID_OXYGEN, 213e3);
    v[HYDROGEN as usize].down = tr(20.3, LIQUID_HYDROGEN, 446e3);
    v[METHANE as usize].down = tr(111.7, LIQUID_METHANE, 510e3);
    v[HELIUM as usize].down = tr(4.22, LIQUID_HELIUM, 20.7e3);
    v[PROPANE as usize].down = tr(231.0, LIQUID_PROPANE, 356e3);
    for (m, molar) in [(WATER, 0.018), (STEAM, 0.018), (OXYGEN, 0.032), (HYDROGEN, 0.002), (METHANE, 0.016), (HELIUM, 0.004), (PROPANE, 0.044), (NITROGEN, 0.028), (LIQUID_NITROGEN, 0.028), (CO2, 0.044), (DRY_ICE, 0.044), (REFRIGERANT, 0.102), (REFRIGERANT_GAS, 0.102), (ALCOHOL, 0.046), (ALCOHOL_VAPOUR, 0.046), (CRUDE, 0.15), (GASOLINE, 0.1), (KEROSENE, 0.17), (DIESEL, 0.2)] {
        v[m as usize].molar = molar;
    }
    v[REFRIGERANT as usize].desc = "R-134a: boils at −26 °C in the open, soaking up heat; under ~7 atm (pumped into a closed pipe) it stays liquid at room temperature";
    v[REFRIGERANT_GAS as usize].desc = "condenses at −26 °C in the open, or near room temperature packed to ~7 atm, giving off its heat";
    v[STEAM as usize].desc = "condenses below 100 °C (in the open; hotter under pressure)";
    v
}

fn get_in(v: &[Material], m: Mat) -> &Material {
    &v[m as usize]
}

#[inline]
pub fn get(m: Mat) -> &'static Material {
    &MATERIALS[m as usize]
}

pub fn count() -> usize {
    MATERIALS.len()
}

/// Mass of one cell of a plain material (kg).
#[inline]
pub fn mass(m: Mat) -> f32 {
    get(m).rho * VOL
}

/// Heat capacity of one cell of a plain material (J/K).
#[inline]
pub fn capacity(m: Mat) -> f32 {
    let x = get(m);
    x.rho * VOL * x.cp
}

/// Gas can be in (and flow through) a cell of this material: open space,
/// vapours, fans and turbines, and the gaps between the grains of a
/// powder (a coal bed breathes).
#[inline]
pub fn gas_open(m: Mat) -> bool {
    let x = get(m);
    x.gas_open || matches!(x.kind, Kind::Empty | Kind::Gas | Kind::Powder)
}

/// Takes and gives no heat at all (pumps: what they carry keeps its own).
#[inline]
pub fn insulated(m: Mat) -> bool {
    m == PUMP
}

pub fn is_alloy(m: Mat) -> bool {
    m == ALLOY || m == MOLTEN_ALLOY
}

/// A molten metal or alloy (they mix).
pub fn is_molten_metal(m: Mat) -> bool {
    m == MOLTEN_ALLOY || ((METAL0..FIRE).contains(&m) && (m - METAL0) % 2 == 1)
}

/// The molten form of a metal (or the material itself).
/// A metal's vapour (m itself if it isn't a metal).
pub fn vapour_of(m: Mat) -> Mat {
    match get(m).metal {
        Some(k) => metal_vapour(k),
        None => m,
    }
}

pub fn molten_of(m: Mat) -> Mat {
    match get(m).metal {
        Some(k) => metal_molten(k),
        None => m,
    }
}

/// The palette groups, in order.
pub const GROUPS: [(Group, &str); 9] = [
    (Group::Solids, "Solids"),
    (Group::Metals, "Metals"),
    (Group::Liquids, "Liquids"),
    (Group::Gases, "Gases"),
    (Group::Fuels, "Fuels"),
    (Group::Explosives, "Explosives"),
    (Group::Devices, "Devices"),
    (Group::Sensors, "Sensors"),
    (Group::Filters, "Filters"),
];

pub fn in_group(g: Group) -> Vec<Mat> {
    (0..count() as Mat).filter(|&m| get(m).group == g).collect()
}

/// The temperature a material is painted at (molten things come out
/// molten, ice cold), given the surroundings' temperature.
pub fn paint_temperature(m: Mat, ambient: f32) -> f32 {
    let x = get(m);
    match (x.kind, x.down, x.up) {
        (Kind::Liquid | Kind::Gas, Some(d), _) if d.t > ambient => match m {
            MOLTEN_GLASS => 1700.0,
            _ => d.t + 60.0,
        },
        (Kind::Gas, None, _) if m == FIRE => 1400.0,
        (Kind::Gas, None, _) => ambient,
        (_, _, Some(u)) if u.t < ambient => (u.t - 10.0).max(u.t * 0.8),
        _ => ambient,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_in_order() {
        assert_eq!(get(IRON).name, "Iron");
        assert_eq!(get(MOLTEN_COPPER).name, "Molten copper");
        assert_eq!(get(MERCURY).name, "Mercury");
        assert_eq!(get(TURBINE).name, "Turbine");
        assert_eq!(get(FIRE).name, "Fire");
        assert_eq!(get(FUSE).name, "Fuse");
        assert_eq!(get(POWDER0).name, "Gravel");
        assert_eq!(get(powdered(metal_solid(11)).unwrap()).name, "Titanium powder");
        assert_eq!(unpowdered(POWDER0 + 4), Some(ICE));
        assert!(!is_molten_metal(HEMATITE));
        assert_eq!(get(ALCOHOL_VAPOUR).name, "Alcohol vapour");
        assert_eq!(get(SPARK).name, "Spark plug");
        assert_eq!(get(AIR_FILTER).name, "Air filter");
        assert_eq!(get(CHECK_OPEN).name, "One-way valve (open)");
        assert!(count() < 255);
    }
}
