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

pub type Mat = u16;

/// Room for materials: tables indexed by one are this long. (A melt or a
/// crushed solid keeps what it was in the low 9 bits of its extra, so
/// no more than 512.)
pub const MAX_MATS: usize = 512;
/// The bits of a melt's or crushed cell's extra that say what it was.
pub const SRC_BITS: u16 = 0x1ff;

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
    /// Named alloys (cells of ALLOY / MOLTEN_ALLOY with a make-up): the
    /// palette lists `alloy::PRESETS`.
    Alloys,
    /// Ores and minerals: Ore (pick what's in it) and the named ones.
    Ores,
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
    /// Viscosity `mu` (mPa·s) at `tref` K, thinning with heat as
    /// exp(b (1/T − 1/tref)) (Andrade).
    Visc { mu: f32, tref: f32, b: f32 },
    /// A molten metal or alloy: thin when well above its melting point,
    /// a sludge just above it (half frozen).
    Metal,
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
    /// Electrolyses the liquid touching it (see `electro`).
    Electrode,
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
pub const FIRE: Mat = METAL0 + 2 * OLD_METALS as Mat;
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
    if k < OLD_METALS { METAL_VAPOUR0 + k as Mat } else { metal_solid(k) + 2 }
}
pub const ROCK_VAPOUR: Mat = METAL_VAPOUR0 + OLD_METALS as Mat;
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
/// The second block of metals: metal k (from OLD_METALS) is METAL1 +
/// 3 (k - OLD_METALS) solid, + 1 molten, + 2 vapour.
// (A number, not PORT + 1: the metals in POWDERABLE would make the
// constants depend on themselves.)
pub const METAL1: Mat = 154;
const _: () = assert!(METAL1 == PORT + 1);
/// Liquids added after the second block of metals.
pub const ACETONE: Mat = METAL1 + 3 * (MID_METALS - OLD_METALS) as Mat;
pub const ACETONE_VAPOUR: Mat = ACETONE + 1;
pub const GLYCEROL: Mat = ACETONE + 2;
pub const HONEY: Mat = ACETONE + 3;
pub const VEGETABLE_OIL: Mat = ACETONE + 4;
pub const MOTOR_OIL: Mat = ACETONE + 5;
pub const BROMINE: Mat = ACETONE + 6;
pub const BROMINE_VAPOUR: Mat = ACETONE + 7;
/// Solutions and salts (see `solution`). Table salt (NaCl: SALT is solar
/// salt, the nitrates).
pub const NACL: Mat = ACETONE + 8;
pub const MOLTEN_NACL: Mat = ACETONE + 9;
pub const SALT_WATER: Mat = ACETONE + 10;
pub const SUGAR: Mat = ACETONE + 11;
pub const SUGAR_WATER: Mat = ACETONE + 12;
/// A metal's salt (copper sulfate when painted; the metal in the cell's
/// extra), as crystals and dissolved.
pub const METAL_SALT: Mat = ACETONE + 13;
pub const METAL_SALT_SOL: Mat = ACETONE + 14;
/// Acids and bases (see `acid`): solutions too, their strength in the
/// cell's extra.
pub const HCL: Mat = ACETONE + 15;
pub const SULFURIC: Mat = ACETONE + 16;
pub const LYE: Mat = ACETONE + 17;
/// A metal's hydroxide (the metal in the cell's extra): what lye drops out
/// of a metal's salt solution; calcium's is slaked lime.
pub const HYDROXIDE: Mat = ACETONE + 18;
pub const LIMESTONE: Mat = ACETONE + 19;
pub const QUICKLIME: Mat = ACETONE + 20;
/// Gas reactions and electrolysis (see `electro`).
pub const CHLORINE: Mat = ACETONE + 21;
pub const HCL_GAS: Mat = ACETONE + 22;
/// Ammonium chloride: the white smoke where ammonia meets hydrogen
/// chloride.
pub const NH4CL: Mat = ACETONE + 23;
pub const ANODE: Mat = ACETONE + 24;
pub const CATHODE: Mat = ACETONE + 25;
/// Ores and smelting (see `ore`).
pub const MALACHITE: Mat = ACETONE + 26;
pub const COPPER_OXIDE: Mat = ACETONE + 27;
pub const CASSITERITE: Mat = ACETONE + 28;
pub const CALAMINE: Mat = ACETONE + 29;
pub const SLAG: Mat = ACETONE + 30;
pub const MOLTEN_SLAG: Mat = ACETONE + 31;
/// A melted oxide or ceramic that remembers what it was (in its extra:
/// the material, and for a metal oxide its metal), freezing back to it.
pub const MELT: Mat = ACETONE + 32;
/// A metal's oxide (the metal in its extra, as a salt's): magnesia, lime's
/// cousins, titania... what metals burn to that have no oxide of their own.
pub const OXIDE: Mat = ACETONE + 33;
/// More reactions (see `reactions`).
pub const CO: Mat = ACETONE + 34;
pub const SULFUR: Mat = ACETONE + 35;
/// Sulfur dioxide (its extra 1: trioxide, made over a catalyst).
pub const SO2: Mat = ACETONE + 36;
pub const NITRIC: Mat = ACETONE + 37;
pub const NO2: Mat = ACETONE + 38;
/// Ore: rock with a mineral in it (which, and how much: see `minerals`).
pub const ORE: Mat = ACETONE + 39;
/// A solid crushed that has no powder of its own (what it was in its
/// extra: see `minerals`).
pub const CRUSHED: Mat = ACETONE + 40;
/// The third block of metals (ids past 255): metal k (from MID_METALS)
/// is METAL2 + 3 (k - MID_METALS) solid, + 1 molten, + 2 vapour.
pub const METAL2: Mat = CRUSHED + 1;
/// What comes after the third block of metals.
pub const AFTER_METAL2: Mat = METAL2 + 3 * (NMETALS - MID_METALS) as Mat;
/// Violet-black crystals that sublime.
pub const IODINE: Mat = AFTER_METAL2;
pub const IODINE_VAPOUR: Mat = AFTER_METAL2 + 1;
/// SiF₄: what hydrofluoric acid makes of glass.
pub const SIF4: Mat = AFTER_METAL2 + 2;
/// Hydrogen cyanide.
pub const HCN: Mat = AFTER_METAL2 + 3;
pub const AFTER_HALIDES: Mat = AFTER_METAL2 + 4;
/// The volatile compounds (see `volatile`): solid, liquid, vapour; which,
/// in the extra.
pub const VOLATILE: Mat = AFTER_HALIDES;
pub const VOLATILE_LIQUID: Mat = AFTER_HALIDES + 1;
pub const VOLATILE_VAPOUR: Mat = AFTER_HALIDES + 2;
pub const AFTER_VOLATILE: Mat = AFTER_HALIDES + 3;
pub const SODIUM: Mat = metal_solid(OLD_METALS);
pub const POTASSIUM: Mat = metal_solid(OLD_METALS + 1);
pub const CALCIUM: Mat = metal_solid(OLD_METALS + 2);
pub const GALLIUM: Mat = metal_solid(OLD_METALS + 17);
pub const BISMUTH: Mat = metal_solid(OLD_METALS + 15);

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
    (1156.0, 4.24e6, 0.0230),
    (1032.0, 2.08e6, 0.0391),
    (1757.0, 3.83e6, 0.0401),
    (2742.0, 32.6e6, 0.00901),
    (2944.0, 6.62e6, 0.0520),
    (2334.0, 4.03e6, 0.0549),
    (3200.0, 6.40e6, 0.0589),
    (3680.0, 8.88e6, 0.0509),
    (4912.0, 6.24e6, 0.0959),
    (5017.0, 7.43e6, 0.0929),
    (5731.0, 4.16e6, 0.1809),
    (4650.0, 6.36e6, 0.0912),
    (4098.0, 2.62e6, 0.1951),
    (3236.0, 3.40e6, 0.1064),
    (4403.0, 2.93e6, 0.1922),
    (1837.0, 0.86e6, 0.2090),
    (1040.0, 0.89e6, 0.1124),
    (2673.0, 3.65e6, 0.0697),
    (2345.0, 2.02e6, 0.1148),
    (1860.0, 1.59e6, 0.1218),
    (3538.0, 13.63e6, 0.02809),
    (3106.0, 4.6e6, 0.07263),
    // (Arsenic sublimes at 615 °C: solid straight to vapour.)
    (887.0, 0.48e6, 0.07492),
    (958.0, 1.21e6, 0.07897),
    (1261.0, 0.894e6, 0.1276),
    (3968.0, 4.79e6, 0.10291),
    (4423.0, 5.85e6, 0.10107),
    (5285.0, 3.88e6, 0.19023),
    (4876.0, 3.63e6, 0.17849),
    (2118.0, 1.02e6, 0.13733),
    (1655.0, 1.56e6, 0.08762),
    (944.0, 0.48e6, 0.13291),
    (3737.0, 2.88e6, 0.13891),
    (3716.0, 2.84e6, 0.14012),
    (3347.0, 2.0e6, 0.14424),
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
/// The metal m is: solid, molten, vapour or powdered (a powder's own
/// `metal` is None, so powders don't mix and alloy as metals do).
pub fn metal_or_powder(m: Mat) -> Option<usize> {
    // (Looked up once for every material: it's asked of every cell.)
    static T: LazyLock<Vec<Option<u8>>> = LazyLock::new(|| {
        (0..MAX_MATS)
            .map(|m| {
                let m = m as Mat;
                if (m as usize) >= MATERIALS.len() {
                    return None;
                }
                get(m).metal.or_else(|| unpowdered(m).and_then(|b| get(b).metal)).or_else(|| (0..NMETALS).find(|&k| metal_vapour(k) == m)).map(|k| k as u8)
            })
            .collect()
    });
    T.get(m as usize).copied().flatten().map(|k| k as usize)
}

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
    /// Viscosity of the liquid just above its melting point (mPa·s).
    pub visc: f32,
    pub desc: &'static str,
}

/// The metals with ids in the first block (older saves know only these);
/// the second block comes after PORT, the third after CRUSHED (when
/// materials became two bytes).
pub const OLD_METALS: usize = 14;
/// Metals in the first two blocks.
pub const MID_METALS: usize = OLD_METALS + 20;
pub const NMETALS: usize = MID_METALS + 15;

pub static METALS: [Metal; NMETALS] = [
    Metal { name: "Iron", molten: "Molten iron", symbol: "Fe", color: [92, 94, 100], rho: 7870.0, cp: 450.0, k: 80.0, cp_l: 820.0, k_l: 35.0, rho_l: 7000.0, melt: 1811.0, latent: 247e3, eps: 0.7, burn: None, visc: 6.0, desc: "glows red from ~525 °C, melts at 1538 °C" },
    Metal { name: "Copper", molten: "Molten copper", symbol: "Cu", color: [184, 115, 60], rho: 8960.0, cp: 385.0, k: 400.0, cp_l: 530.0, k_l: 165.0, rho_l: 8000.0, melt: 1358.0, latent: 205e3, eps: 0.5, burn: None, visc: 4.0, desc: "conducts heat superbly; melts at 1085 °C" },
    Metal { name: "Aluminium", molten: "Molten aluminium", symbol: "Al", color: [192, 197, 207], rho: 2700.0, cp: 900.0, k: 237.0, cp_l: 1180.0, k_l: 90.0, rho_l: 2375.0, melt: 933.0, latent: 397e3, eps: 0.2, burn: None, visc: 1.3, desc: "light; melts at 660 °C without glowing" },
    Metal { name: "Lithium", molten: "Molten lithium", symbol: "Li", color: [206, 206, 214], rho: 534.0, cp: 3580.0, k: 85.0, cp_l: 4380.0, k_l: 45.0, rho_l: 512.0, melt: 454.0, latent: 432e3, eps: 0.3, burn: burn(460.0, 43e6, 1.15, 4e-6, OXIDE, 0.01), visc: 0.6, desc: "floats on water and fizzes in it (hydrogen); burns once molten" },
    Metal { name: "Magnesium", molten: "Molten magnesium", symbol: "Mg", color: [200, 200, 206], rho: 1740.0, cp: 1020.0, k: 156.0, cp_l: 1360.0, k_l: 80.0, rho_l: 1580.0, melt: 923.0, latent: 368e3, eps: 0.3, burn: burn(900.0, 24.7e6, 0.66, 1e-5, OXIDE, 0.0), visc: 1.25, desc: "burns blinding white from ~630 °C" },
    Metal { name: "Tin", molten: "Molten tin", symbol: "Sn", color: [200, 200, 190], rho: 7310.0, cp: 228.0, k: 67.0, cp_l: 270.0, k_l: 30.0, rho_l: 6990.0, melt: 505.0, latent: 59e3, eps: 0.3, burn: None, visc: 1.9, desc: "melts at 232 °C; with copper: bronze" },
    Metal { name: "Lead", molten: "Molten lead", symbol: "Pb", color: [100, 105, 116], rho: 11340.0, cp: 129.0, k: 35.0, cp_l: 150.0, k_l: 16.0, rho_l: 10660.0, melt: 601.0, latent: 23e3, eps: 0.3, burn: None, visc: 2.6, desc: "very heavy; melts at 327 °C" },
    Metal { name: "Zinc", molten: "Molten zinc", symbol: "Zn", color: [172, 177, 182], rho: 7140.0, cp: 388.0, k: 116.0, cp_l: 480.0, k_l: 50.0, rho_l: 6570.0, melt: 693.0, latent: 113e3, eps: 0.3, burn: None, visc: 3.9, desc: "melts at 420 °C; with copper: brass" },
    Metal { name: "Gold", molten: "Molten gold", symbol: "Au", color: [232, 190, 64], rho: 19300.0, cp: 129.0, k: 318.0, cp_l: 160.0, k_l: 105.0, rho_l: 17310.0, melt: 1337.0, latent: 64e3, eps: 0.1, burn: None, visc: 5.0, desc: "melts at 1064 °C" },
    Metal { name: "Silver", molten: "Molten silver", symbol: "Ag", color: [216, 216, 222], rho: 10490.0, cp: 235.0, k: 429.0, cp_l: 310.0, k_l: 175.0, rho_l: 9320.0, melt: 1235.0, latent: 105e3, eps: 0.1, burn: None, visc: 3.9, desc: "the best conductor of heat among metals; melts at 962 °C" },
    Metal { name: "Nickel", molten: "Molten nickel", symbol: "Ni", color: [160, 160, 148], rho: 8900.0, cp: 444.0, k: 91.0, cp_l: 730.0, k_l: 60.0, rho_l: 7810.0, melt: 1728.0, latent: 298e3, eps: 0.4, burn: None, visc: 4.9, desc: "melts at 1455 °C" },
    Metal { name: "Titanium", molten: "Molten titanium", symbol: "Ti", color: [150, 150, 162], rho: 4500.0, cp: 523.0, k: 22.0, cp_l: 1000.0, k_l: 30.0, rho_l: 4110.0, melt: 1941.0, latent: 295e3, eps: 0.5, burn: None, visc: 5.2, desc: "light, strong, conducts poorly; melts at 1668 °C" },
    Metal { name: "Tungsten", molten: "Molten tungsten", symbol: "W", color: [122, 122, 128], rho: 19300.0, cp: 132.0, k: 173.0, cp_l: 260.0, k_l: 70.0, rho_l: 17600.0, melt: 3695.0, latent: 285e3, eps: 0.4, burn: None, visc: 7.0, desc: "the highest melting point of any metal: 3422 °C" },
    Metal { name: "Mercury", molten: "Mercury", symbol: "Hg", color: [180, 184, 192], rho: 13530.0, cp: 140.0, k: 8.3, cp_l: 140.0, k_l: 8.3, rho_l: 13530.0, melt: 234.0, latent: 11e3, eps: 0.1, burn: None, visc: 1.5, desc: "liquid at room temperature; freezes at −39 °C" },
    // ---- (Second block: ids after PORT) ----
    Metal { name: "Sodium", molten: "Molten sodium", symbol: "Na", color: [204, 204, 196], rho: 968.0, cp: 1228.0, k: 142.0, cp_l: 1380.0, k_l: 87.0, rho_l: 927.0, melt: 370.9, latent: 113e3, eps: 0.3, burn: burn(400.0, 9.1e6, 0.35, 5e-6, OXIDE, 0.01), visc: 0.68, desc: "soft and light: fizzes hard in water (hydrogen); melts at 98 °C" },
    Metal { name: "Potassium", molten: "Molten potassium", symbol: "K", color: [196, 200, 206], rho: 862.0, cp: 757.0, k: 102.0, cp_l: 820.0, k_l: 54.0, rho_l: 828.0, melt: 336.5, latent: 59.6e3, eps: 0.3, burn: burn(370.0, 7.4e6, 0.2, 6e-6, OXIDE, 0.01), visc: 0.54, desc: "violent in water: its hydrogen catches fire; melts at 63 °C" },
    Metal { name: "Calcium", molten: "Molten calcium", symbol: "Ca", color: [214, 214, 206], rho: 1550.0, cp: 647.0, k: 201.0, cp_l: 775.0, k_l: 80.0, rho_l: 1378.0, melt: 1115.0, latent: 213e3, eps: 0.3, burn: burn(1000.0, 15.8e6, 0.4, 6e-6, QUICKLIME, 0.0), visc: 1.2, desc: "bubbles slowly in water; burns orange-red; melts at 842 °C" },
    Metal { name: "Beryllium", molten: "Molten beryllium", symbol: "Be", color: [170, 176, 180], rho: 1850.0, cp: 1825.0, k: 200.0, cp_l: 3230.0, k_l: 100.0, rho_l: 1690.0, melt: 1560.0, latent: 1356e3, eps: 0.4, burn: None, visc: 2.0, desc: "very light and stiff, a huge heat capacity; melts at 1287 °C" },
    Metal { name: "Chromium", molten: "Molten chromium", symbol: "Cr", color: [176, 182, 192], rho: 7190.0, cp: 449.0, k: 94.0, cp_l: 940.0, k_l: 35.0, rho_l: 6300.0, melt: 2180.0, latent: 404e3, eps: 0.3, burn: None, visc: 5.7, desc: "hard and shiny; with iron and nickel: stainless steel; melts at 1907 °C" },
    Metal { name: "Manganese", molten: "Molten manganese", symbol: "Mn", color: [164, 154, 154], rho: 7210.0, cp: 479.0, k: 7.8, cp_l: 840.0, k_l: 22.0, rho_l: 5950.0, melt: 1519.0, latent: 235e3, eps: 0.5, burn: None, visc: 5.0, desc: "brittle, conducts heat badly; melts at 1246 °C" },
    Metal { name: "Cobalt", molten: "Molten cobalt", symbol: "Co", color: [140, 142, 158], rho: 8900.0, cp: 421.0, k: 100.0, cp_l: 690.0, k_l: 40.0, rho_l: 7750.0, melt: 1768.0, latent: 275e3, eps: 0.4, burn: None, visc: 4.5, desc: "with chromium: stellite; melts at 1495 °C" },
    Metal { name: "Vanadium", molten: "Molten vanadium", symbol: "V", color: [150, 156, 166], rho: 6000.0, cp: 489.0, k: 31.0, cp_l: 780.0, k_l: 40.0, rho_l: 5500.0, melt: 2183.0, latent: 422e3, eps: 0.4, burn: None, visc: 4.8, desc: "with titanium and aluminium: Ti-6Al-4V; melts at 1910 °C" },
    Metal { name: "Molybdenum", molten: "Molten molybdenum", symbol: "Mo", color: [132, 136, 146], rho: 10280.0, cp: 251.0, k: 139.0, cp_l: 570.0, k_l: 60.0, rho_l: 9330.0, melt: 2896.0, latent: 390e3, eps: 0.3, burn: None, visc: 5.6, desc: "keeps its strength red hot; melts at 2623 °C" },
    Metal { name: "Niobium", molten: "Molten niobium", symbol: "Nb", color: [146, 150, 170], rho: 8570.0, cp: 265.0, k: 54.0, cp_l: 450.0, k_l: 60.0, rho_l: 7830.0, melt: 2750.0, latent: 323e3, eps: 0.4, burn: None, visc: 4.5, desc: "rocket nozzle extensions are made of it; melts at 2477 °C" },
    Metal { name: "Tantalum", molten: "Molten tantalum", symbol: "Ta", color: [128, 132, 150], rho: 16690.0, cp: 140.0, k: 57.0, cp_l: 230.0, k_l: 60.0, rho_l: 15000.0, melt: 3290.0, latent: 202e3, eps: 0.4, burn: None, visc: 8.0, desc: "heavy, shrugs off acids; melts at 3017 °C" },
    Metal { name: "Zirconium", molten: "Molten zirconium", symbol: "Zr", color: [176, 178, 168], rho: 6520.0, cp: 278.0, k: 22.6, cp_l: 430.0, k_l: 35.0, rho_l: 5800.0, melt: 2128.0, latent: 230e3, eps: 0.4, burn: None, visc: 4.7, desc: "clads nuclear fuel; melts at 1855 °C" },
    Metal { name: "Platinum", molten: "Molten platinum", symbol: "Pt", color: [222, 222, 216], rho: 21450.0, cp: 133.0, k: 72.0, cp_l: 180.0, k_l: 50.0, rho_l: 19770.0, melt: 2041.0, latent: 113e3, eps: 0.1, burn: None, visc: 5.0, desc: "very heavy, never tarnishes; melts at 1768 °C" },
    Metal { name: "Palladium", molten: "Molten palladium", symbol: "Pd", color: [208, 206, 198], rho: 12020.0, cp: 244.0, k: 72.0, cp_l: 330.0, k_l: 50.0, rho_l: 10380.0, melt: 1828.0, latent: 157e3, eps: 0.1, burn: None, visc: 4.2, desc: "with gold: white gold; melts at 1555 °C" },
    Metal { name: "Iridium", molten: "Molten iridium", symbol: "Ir", color: [210, 212, 214], rho: 22560.0, cp: 131.0, k: 147.0, cp_l: 180.0, k_l: 60.0, rho_l: 19000.0, melt: 2719.0, latent: 213e3, eps: 0.2, burn: None, visc: 6.0, desc: "nearly as dense as osmium, and the one metal nothing dissolves: not even aqua regia; melts at 2446 °C" },
    Metal { name: "Bismuth", molten: "Molten bismuth", symbol: "Bi", color: [206, 186, 204], rho: 9780.0, cp: 122.0, k: 8.0, cp_l: 145.0, k_l: 12.0, rho_l: 10050.0, melt: 544.6, latent: 54e3, eps: 0.3, burn: None, visc: 1.8, desc: "expands as it freezes, like water; the base of low-melting alloys; melts at 271 °C" },
    Metal { name: "Cadmium", molten: "Molten cadmium", symbol: "Cd", color: [170, 176, 186], rho: 8650.0, cp: 231.0, k: 97.0, cp_l: 264.0, k_l: 42.0, rho_l: 8000.0, melt: 594.0, latent: 55e3, eps: 0.3, burn: None, visc: 2.3, desc: "soft, in Wood's metal; melts at 321 °C" },
    Metal { name: "Gallium", molten: "Molten gallium", symbol: "Ga", color: [184, 190, 200], rho: 5910.0, cp: 371.0, k: 40.6, cp_l: 410.0, k_l: 29.0, rho_l: 6095.0, melt: 302.9, latent: 80e3, eps: 0.2, burn: None, visc: 2.0, desc: "melts in your hand, at 30 °C; with indium and tin: galinstan, liquid in the cold" },
    Metal { name: "Indium", molten: "Molten indium", symbol: "In", color: [186, 188, 202], rho: 7310.0, cp: 233.0, k: 82.0, cp_l: 260.0, k_l: 42.0, rho_l: 7020.0, melt: 429.7, latent: 28.6e3, eps: 0.2, burn: None, visc: 1.8, desc: "soft enough to cut with a nail; melts at 157 °C" },
    Metal { name: "Antimony", molten: "Molten antimony", symbol: "Sb", color: [176, 180, 190], rho: 6690.0, cp: 207.0, k: 24.0, cp_l: 260.0, k_l: 25.0, rho_l: 6530.0, melt: 903.8, latent: 162e3, eps: 0.3, burn: None, visc: 1.3, desc: "brittle; hardens tin and lead (babbitt, type metal); melts at 631 °C" },
    // ---- (Third block: ids after CRUSHED) ----
    Metal { name: "Silicon", molten: "Molten silicon", symbol: "Si", color: [96, 104, 124], rho: 2329.0, cp: 705.0, k: 149.0, cp_l: 970.0, k_l: 56.0, rho_l: 2570.0, melt: 1687.0, latent: 1787e3, eps: 0.6, burn: None, visc: 0.7, desc: "blue-grey semiconductor, brittle: made from sand and carbon arc-hot (~1900 °C); denser molten than solid, like water; only hydrofluoric acid and hot lye take it; melts at 1414 °C" },
    Metal { name: "Germanium", molten: "Molten germanium", symbol: "Ge", color: [150, 152, 158], rho: 5323.0, cp: 320.0, k: 60.0, cp_l: 380.0, k_l: 39.0, rho_l: 5600.0, melt: 1211.4, latent: 509e3, eps: 0.5, burn: None, visc: 0.73, desc: "grey-white semiconductor that expands as it freezes; its chloride boils at 84 °C (how it's purified); melts at 938 °C" },
    Metal { name: "Arsenic", molten: "Molten arsenic", symbol: "As", color: [110, 112, 118], rho: 5727.0, cp: 329.0, k: 50.0, cp_l: 400.0, k_l: 10.0, rho_l: 5220.0, melt: 1090.0, latent: 326e3, eps: 0.5, burn: None, visc: 1.0, desc: "steel-grey, brittle, poisonous: turns straight to vapour at 615 °C (melts only under ~36 atm); burnt, its white oxide sublimes" },
    Metal { name: "Selenium", molten: "Molten selenium", symbol: "Se", color: [82, 78, 82], rho: 4810.0, cp: 321.0, k: 0.52, cp_l: 445.0, k_l: 0.3, rho_l: 3990.0, melt: 494.0, latent: 85e3, eps: 0.6, burn: None, visc: 200.0, desc: "grey, conducts when lit; burns to a dioxide that sublimes at 315 °C, whose acid sulfur dioxide turns back to red selenium; melts at 221 °C into a thick liquid" },
    Metal { name: "Tellurium", molten: "Molten tellurium", symbol: "Te", color: [150, 150, 160], rho: 6240.0, cp: 202.0, k: 2.4, cp_l: 235.0, k_l: 2.5, rho_l: 5700.0, melt: 722.7, latent: 137e3, eps: 0.5, burn: None, visc: 2.0, desc: "silvery, brittle: from the slimes of copper refining; melts at 450 °C" },
    Metal { name: "Rhodium", molten: "Molten rhodium", symbol: "Rh", color: [222, 220, 216], rho: 12410.0, cp: 243.0, k: 150.0, cp_l: 350.0, k_l: 70.0, rho_l: 10700.0, melt: 2237.0, latent: 258e3, eps: 0.1, burn: None, visc: 5.0, desc: "the dearest of the platinum metals, bright: aqua regia won't touch it, only hot strong sulfuric acid, slowly; melts at 1964 °C" },
    Metal { name: "Ruthenium", molten: "Molten ruthenium", symbol: "Ru", color: [192, 194, 198], rho: 12370.0, cp: 238.0, k: 117.0, cp_l: 350.0, k_l: 60.0, rho_l: 10650.0, melt: 2607.0, latent: 382e3, eps: 0.2, burn: None, visc: 6.0, desc: "hard platinum metal that aqua regia won't take; white hot in air (~1000 °C) it goes off as a volatile oxide; melts at 2334 °C" },
    Metal { name: "Osmium", molten: "Molten osmium", symbol: "Os", color: [176, 186, 204], rho: 22590.0, cp: 130.0, k: 87.6, cp_l: 200.0, k_l: 50.0, rho_l: 20000.0, melt: 3306.0, latent: 304e3, eps: 0.2, burn: None, visc: 7.0, desc: "bluish, the densest element: aqua regia won't take it, but hot in air (from ~400 °C) it goes off as a poisonous tetroxide that condenses at 130 °C; melts at 3033 °C" },
    Metal { name: "Hafnium", molten: "Molten hafnium", symbol: "Hf", color: [172, 174, 170], rho: 13310.0, cp: 144.0, k: 23.0, cp_l: 200.0, k_l: 30.0, rho_l: 12000.0, melt: 2506.0, latent: 152e3, eps: 0.4, burn: None, visc: 5.2, desc: "zirconium's twin, always found with it and barely told apart: their salts differ only a little in how well they dissolve; melts at 2233 °C" },
    Metal { name: "Barium", molten: "Molten barium", symbol: "Ba", color: [192, 192, 172], rho: 3510.0, cp: 204.0, k: 18.4, cp_l: 228.0, k_l: 10.0, rho_l: 3338.0, melt: 1000.0, latent: 52e3, eps: 0.3, burn: burn(800.0, 4.0e6, 0.117, 5e-6, OXIDE, 0.01), visc: 1.5, desc: "soft, reactive: bubbles in water, burns green; its sulfate is so insoluble it finds sulfate anywhere; melts at 727 °C" },
    Metal { name: "Strontium", molten: "Molten strontium", symbol: "Sr", color: [204, 198, 170], rho: 2640.0, cp: 301.0, k: 35.4, cp_l: 340.0, k_l: 15.0, rho_l: 2375.0, melt: 1050.0, latent: 85e3, eps: 0.3, burn: burn(900.0, 6.76e6, 0.183, 5e-6, OXIDE, 0.01), visc: 1.5, desc: "soft, yellowish, reactive: fizzes in water, burns crimson; melts at 777 °C" },
    Metal { name: "Caesium", molten: "Molten caesium", symbol: "Cs", color: [214, 196, 130], rho: 1930.0, cp: 242.0, k: 35.9, cp_l: 250.0, k_l: 20.0, rho_l: 1843.0, melt: 301.6, latent: 15.7e3, eps: 0.3, burn: burn(310.0, 1.3e6, 0.06, 6e-6, OXIDE, 0.01), visc: 0.68, desc: "golden and soft, melts at 28 °C: catches fire in air and explodes in water, the most reactive of the metals" },
    Metal { name: "Lanthanum", molten: "Molten lanthanum", symbol: "La", color: [198, 198, 188], rho: 6162.0, cp: 195.0, k: 13.4, cp_l: 240.0, k_l: 15.0, rho_l: 5940.0, melt: 1193.0, latent: 44.6e3, eps: 0.3, burn: None, visc: 2.6, desc: "first of the rare earths, soft: their salts are near twins, parted by crystallising again and again; melts at 920 °C" },
    Metal { name: "Cerium", molten: "Molten cerium", symbol: "Ce", color: [190, 186, 172], rho: 6770.0, cp: 192.0, k: 11.3, cp_l: 240.0, k_l: 15.0, rho_l: 6550.0, melt: 1068.0, latent: 39e3, eps: 0.3, burn: burn(450.0, 7.77e6, 0.228, 1e-5, OXIDE, 0.0), visc: 3.2, desc: "the commonest rare earth: scraped, it sparks (lighter flints); alone among them it goes to cerium(IV), which drops out of weak acid: that's how it's parted from the rest; melts at 795 °C" },
    Metal { name: "Neodymium", molten: "Molten neodymium", symbol: "Nd", color: [192, 192, 198], rho: 7010.0, cp: 190.0, k: 16.5, cp_l: 240.0, k_l: 15.0, rho_l: 6890.0, melt: 1297.0, latent: 49.5e3, eps: 0.3, burn: None, visc: 3.0, desc: "the rare earth of the strongest magnets; its salts are lilac; melts at 1024 °C" },
];

pub const fn metal_solid(k: usize) -> Mat {
    if k < OLD_METALS {
        METAL0 + 2 * k as Mat
    } else if k < MID_METALS {
        METAL1 + 3 * (k - OLD_METALS) as Mat
    } else {
        METAL2 + 3 * (k - MID_METALS) as Mat
    }
}

pub const fn metal_molten(k: usize) -> Mat {
    metal_solid(k) + 1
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

static LITE: LazyLock<[Lite; MAX_MATS]> = LazyLock::new(|| {
    let mut t = [Lite { kind: Kind::Solid, open: false }; MAX_MATS];
    for (i, m) in MATERIALS.iter().enumerate().take(MAX_MATS) {
        t[i] = Lite { kind: m.kind, open: m.gas_open || matches!(m.kind, Kind::Empty | Kind::Gas | Kind::Powder) };
    }
    t
});

/// The table of `Lite`s (fetch it once outside a loop).
#[inline]
pub fn lite() -> &'static [Lite; MAX_MATS] {
    &LITE
}

/// Metal k as a solid.
fn metal_solid_mat(k: usize) -> Material {
    let m = &METALS[k];
    let liquid_at_room = m.melt < 280.0;
    Material {
        name: m.name,
        group: if liquid_at_room { Group::Hidden } else { Group::Metals },
        color: m.color,
        rho: m.rho,
        weight: m.rho,
        cp: m.cp,
        k: m.k,
        eps: m.eps,
        up: if METAL_BOIL[k].0 < m.melt { tr(METAL_BOIL[k].0, metal_vapour(k), m.latent + METAL_BOIL[k].1) } else { tr(m.melt, metal_molten(k), m.latent) },
        burn: m.burn,
        metal: Some(k),
        desc: m.desc,
        ..BASE
    }
}

/// Metal k molten (boiling into its vapour).
fn metal_molten_mat(k: usize) -> Material {
    let m = &METALS[k];
    let liquid_at_room = m.melt < 280.0;
    let (boil, lv, molar) = METAL_BOIL[k];
    let dim = |c: u8| (c as f32 * if liquid_at_room { 1.0 } else { 0.7 }) as u8;
    Material {
        name: m.molten,
        kind: Kind::Liquid,
        group: if liquid_at_room { Group::Metals } else { Group::Hidden },
        color: m.color.map(dim),
        rho: m.rho,
        weight: m.rho_l,
        cp: m.cp_l,
        k: m.k_l,
        eps: m.eps * 0.8,
        down: tr(m.melt, metal_solid(k), m.latent),
        up: tr(boil, metal_vapour(k), lv),
        molar,
        burn: m.burn,
        flow: Flow::Metal,
        metal: Some(k),
        desc: m.desc,
        ..BASE
    }
}

/// Metal k's vapour.
fn metal_vapour_mat(k: usize) -> Material {
    let m = &METALS[k];
    let (boil, lv, molar) = METAL_BOIL[k];
    let name: &'static str = Box::leak(format!("{} vapour", m.name).into_boxed_str());
    let desc: &'static str = Box::leak(format!("boils off molten {} at {:.0} °C (in the open: hotter under pressure, cooler in a vacuum)", m.name.to_lowercase(), boil - 273.15).into_boxed_str());
    Material {
        name,
        kind: Kind::Gas,
        group: Group::Hidden,
        color: m.color.map(|c| (c as f32 * 0.6 + 90.0).min(255.0) as u8),
        rho: m.rho,
        // (The gas's density at room conditions, for floating.)
        weight: molar * 101_325.0 / (R_GAS * 293.0),
        cp: 2.5 * R_GAS / molar,
        k: 0.05,
        eps: 0.05,
        // (Arsenic's deposits as the solid: it has no liquid in the open.)
        down: if boil < m.melt { tr(boil, metal_solid(k), lv + m.latent) } else { tr(boil, metal_molten(k), lv) },
        molar,
        desc,
        // Magnesium (and the alkali metals, calcium) burn as vapour, in a
        // blinding flame, to a white smoke of their oxide.
        burn: m.burn.filter(|b| b.ash == OXIDE || b.ash == QUICKLIME),
        ..BASE
    }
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
    add(BRICK, Material { name: "Firebrick", color: [158, 72, 52], rho: 2000.0, weight: 2000.0, cp: 900.0, k: 1.0, up: tr(2050.0, MELT, 400e3), desc: "high-duty fireclay: takes furnace heat (melts ~1780 °C), conducts it slowly", ..BASE });
    add(INSULATION, Material { name: "Insulation", color: [214, 206, 180], rho: 300.0, weight: 300.0, cp: 1000.0, k: 0.08, up: tr(1700.0, MELT, 300e3), desc: "insulating firebrick: holds heat in", ..BASE });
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
    add(ASH, Material { name: "Ash", kind: K::Powder, group: G::Solids, color: [168, 164, 158], rho: 600.0, weight: 600.0, cp: 800.0, k: 0.1, up: tr(1700.0, MOLTEN_SLAG, 300e3), desc: "fuses into slag at ~1430 °C", ..BASE });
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
        flow: Flow::Visc { mu: 1.0, tref: 293.0, b: 1800.0 },
        desc: "boils at 100 °C, freezes at 0 °C",
        ..BASE
    });
    add(LAVA, Material { name: "Lava", kind: K::Liquid, group: G::Liquids, color: [110, 40, 20], rho: 2700.0, weight: 2600.0, cp: 1000.0, k: 1.5, down: tr(1450.0, STONE, 400e3), flow: Flow::Visc { mu: 3000.0, tref: 1500.0, b: 25000.0 }, desc: "molten rock: sets below ~1180 °C", ..BASE });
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
        flow: Flow::Visc { mu: 10.0, tref: 293.0, b: 3000.0 },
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
        flow: Flow::Visc { mu: 0.5, tref: 293.0, b: 1000.0 },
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
        flow: Flow::Visc { mu: 1.6, tref: 293.0, b: 1500.0 },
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
        flow: Flow::Visc { mu: 3.0, tref: 293.0, b: 2000.0 },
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
        flow: Flow::Visc { mu: 100000.0, tref: 293.0, b: 6000.0 },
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
    add(MOLTEN_ALLOY, Material { name: "Molten alloy", kind: K::Liquid, group: G::Hidden, color: [140, 90, 50], rho: 8000.0, weight: 7500.0, cp: 500.0, k: 30.0, eps: 0.4, flow: Flow::Metal, desc: "metals mixed while molten", ..BASE });
    for k in 0..OLD_METALS {
        add(metal_solid(k), metal_solid_mat(k));
        add(metal_molten(k), metal_molten_mat(k));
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
        up: tr(melt, MELT, 450e3),
        desc,
        ..BASE
    };
    add(HEMATITE, oxide("Rust", [150, 62, 34], 5240.0, 1838.0, "hematite, Fe₂O₃: iron rusts in wet air; on hot charcoal or coke it gives the iron back (a bloomery); mixed with aluminium powder and lit (~1200 °C), a thermite"));
    add(MAGNETITE, Material { group: G::Ores, ..oxide("Magnetite", [40, 38, 40], 5170.0, 1870.0, "Fe₃O₄, black iron ore; reduces to iron on hot charcoal or coke") });
    add(WUSTITE, oxide("Scale", [66, 60, 58], 5700.0, 1650.0, "FeO: the black scale hot iron grows in air"));
    add(ALUMINA, Material { k: 0.6, cp: 880.0, group: G::Hidden, ..oxide("Alumina", [236, 234, 228], 3950.0, 2345.0, "Al₂O₃: what aluminium burns to; melts at 2072 °C") });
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
    add(NITRO, Material { name: "Nitroglycerin", kind: K::Liquid, group: G::Explosives, color: [220, 216, 160], rho: 1600.0, weight: 1600.0, cp: 1200.0, k: 0.2, flow: Flow::Visc { mu: 36.0, tref: 293.0, b: 3000.0 }, desc: "a touchy liquid: detonates at ~200 °C", ..BASE });
    add(THERMITE, Material { name: "Thermite", kind: K::Powder, group: G::Hidden, color: [120, 96, 92], rho: 4100.0, weight: 2400.0, cp: 750.0, k: 0.3, desc: "aluminium and rust, premixed (from older saves: now mix rust and aluminium powder yourself): once lit (~1200 °C) it burns at ~2500 °C with no air, leaving molten iron", ..BASE });
    add(FUSE, Material { name: "Fuse", group: G::Explosives, color: [150, 110, 70], rho: 900.0, weight: 900.0, cp: 1300.0, k: 0.2, desc: "burns along at a steady pace, with or without air: light one end", ..BASE });
    // ---- Powders of the solids ----
    for (k, &(base, name)) in POWDERABLE.iter().enumerate() {
        let b = &get_in(&v, base).clone();
        let metal = b.metal;
        // Fine metal powders burn (iron sparks to rust, aluminium to alumina).
        let burn = match metal {
            Some(0) => burn(1100.0, 7.4e6, 0.43, 3e-6, HEMATITE, 0.0),
            Some(2) => burn(1000.0, 31e6, 0.89, 1e-5, ALUMINA, 0.0),
            Some(3) => burn(450.0, 43e6, 1.15, 1.5e-5, OXIDE, 0.01),
            Some(4) => burn(750.0, 24.7e6, 0.66, 3e-5, OXIDE, 0.0),
            Some(11) => burn(1000.0, 19.7e6, 0.67, 8e-6, OXIDE, 0.0),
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
        flow: Flow::Visc { mu: 1.1, tref: 293.0, b: 1600.0 },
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
    for k in 0..OLD_METALS {
        v.push(metal_vapour_mat(k));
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
    v.push(Material { name: "Solar salt", kind: K::Powder, group: G::Solids, color: [236, 232, 226], rho: 1900.0, weight: 1300.0, cp: 1400.0, k: 0.6, eps: 0.9, up: tr(496.0, MOLTEN_SALT, 161e3), desc: "solar salt (sodium and potassium nitrates): melts at 223 °C into a liquid that stores heat", ..BASE });
    v.push(Material { name: "Molten solar salt", kind: K::Liquid, group: G::Liquids, color: [230, 190, 140], rho: 1900.0, weight: 1800.0, cp: 1500.0, k: 0.5, eps: 0.8, down: tr(496.0, SALT, 161e3), flow: Flow::Visc { mu: 3.0, tref: 573.0, b: 2500.0 }, desc: "liquid from 223 °C to well past 500 °C: stores and carries heat (solar plants)", ..BASE });
    v.push(dev("Port", [120, 110, 190], Device::Port, 30.0, false, "what falls, flows or is pumped into it comes out at the same place on another layer (set when painted; scroll over it with the wire tool, W, to change which)"));
    assert_eq!(v.len() - 1, PORT as usize);
    // ---- The second block of metals ----
    for k in OLD_METALS..MID_METALS {
        assert_eq!(v.len(), metal_solid(k) as usize);
        v.push(metal_solid_mat(k));
        v.push(metal_molten_mat(k));
        v.push(metal_vapour_mat(k));
    }
    // ---- More liquids ----
    assert_eq!(v.len(), ACETONE as usize);
    v.push(Material {
        name: "Acetone",
        kind: K::Liquid,
        group: G::Liquids,
        color: [220, 232, 240],
        rho: 784.0,
        weight: 784.0,
        cp: 2160.0,
        k: 0.16,
        up: tr(329.2, ACETONE_VAPOUR, 518e3),
        molar: 0.058,
        burn: flash(burn(738.0, 29e6, 2.2, 2e-5, EMPTY, 0.0), 253.0),
        flow: Flow::Visc { mu: 0.31, tref: 293.0, b: 900.0 },
        desc: "very thin; boils at 56 °C, and its vapour lights even in the cold (flash point −20 °C)",
        ..BASE
    });
    v.push(Material {
        name: "Acetone vapour",
        kind: K::Gas,
        group: G::Gases,
        color: [200, 214, 226],
        rho: 784.0,
        weight: 2.4,
        cp: 1300.0,
        k: 0.012,
        eps: 0.05,
        down: tr(329.2, ACETONE, 518e3),
        molar: 0.058,
        burn: flash(burn(738.0, 29e6, 2.2, 5e-5, EMPTY, 0.0), 253.0),
        desc: "heavier than air; condenses below 56 °C; burns",
        ..BASE
    });
    v.push(Material {
        name: "Glycerol",
        kind: K::Liquid,
        group: G::Liquids,
        color: [232, 226, 206],
        rho: 1261.0,
        weight: 1261.0,
        cp: 2430.0,
        k: 0.29,
        // (Boils at 290 °C as oil vapour would: no vapour of its own.)
        up: tr(563.0, OIL_VAPOUR, 974e3),
        burn: flash(burn(643.0, 16e6, 1.2, 6e-6, EMPTY, 0.02), 433.0),
        flow: Flow::Visc { mu: 1410.0, tref: 293.0, b: 7000.0 },
        desc: "thick and syrupy cold, runny hot (1400 times water's viscosity at 20 °C, 15 at 100 °C)",
        ..BASE
    });
    v.push(Material {
        name: "Honey",
        kind: K::Liquid,
        group: G::Liquids,
        color: [214, 150, 40],
        rho: 1420.0,
        weight: 1420.0,
        cp: 2500.0,
        k: 0.5,
        // Caramelises, then chars.
        up: tr(470.0, CHARCOAL, 500e3),
        flow: Flow::Visc { mu: 10000.0, tref: 293.0, b: 10500.0 },
        desc: "gooey cold, pours like syrup warm; chars above ~200 °C",
        ..BASE
    });
    v.push(Material {
        name: "Vegetable oil",
        kind: K::Liquid,
        group: G::Fuels,
        color: [222, 196, 90],
        rho: 920.0,
        weight: 920.0,
        cp: 2000.0,
        k: 0.17,
        up: tr(570.0, OIL_VAPOUR, 300e3),
        molar: 0.88,
        burn: flash(burn(680.0, 37e6, 2.9, 6e-6, EMPTY, 0.05), 590.0),
        flow: Flow::Visc { mu: 60.0, tref: 293.0, b: 3200.0 },
        desc: "floats on water; smokes and catches fire above ~300 °C",
        ..BASE
    });
    v.push(Material {
        name: "Motor oil",
        kind: K::Liquid,
        group: G::Fuels,
        color: [120, 84, 30],
        rho: 870.0,
        weight: 870.0,
        cp: 1900.0,
        k: 0.14,
        up: tr(620.0, OIL_VAPOUR, 250e3),
        molar: 0.4,
        burn: flash(burn(640.0, 42e6, 3.4, 5e-6, EMPTY, 0.1), 500.0),
        flow: Flow::Visc { mu: 250.0, tref: 293.0, b: 3800.0 },
        desc: "thick when cold, thinner hot (250 times water's viscosity at 20 °C, 10 at 100 °C)",
        ..BASE
    });
    v.push(Material {
        name: "Bromine",
        kind: K::Liquid,
        group: G::Liquids,
        color: [130, 30, 20],
        rho: 3103.0,
        weight: 3103.0,
        cp: 474.0,
        k: 0.12,
        up: tr(332.0, BROMINE_VAPOUR, 187e3),
        down: None,
        molar: 0.16,
        flow: Flow::Visc { mu: 0.94, tref: 293.0, b: 900.0 },
        desc: "the only liquid non-metal element: very heavy; gives off a red-brown vapour, boils at 59 °C",
        ..BASE
    });
    v.push(Material {
        name: "Bromine vapour",
        kind: K::Gas,
        group: G::Gases,
        color: [170, 80, 50],
        rho: 3103.0,
        weight: 6.6,
        cp: 225.0,
        k: 0.005,
        eps: 0.3,
        down: tr(332.0, BROMINE, 187e3),
        molar: 0.16,
        desc: "red-brown and five times as heavy as air: sinks and pools",
        ..BASE
    });
    assert_eq!(v.len() - 1, BROMINE_VAPOUR as usize);
    // ---- Solutions and salts (see `solution`) ----
    let watery = |name: &'static str, color: [u8; 3], desc: &'static str| Material {
        name,
        kind: K::Liquid,
        group: G::Liquids,
        color,
        rho: 1000.0,
        weight: 1000.0,
        cp: 4000.0,
        k: 0.6,
        eps: 0.95,
        up: tr(373.15, STEAM, 2257e3),
        down: tr(273.15, ICE, 334e3),
        flow: Flow::Visc { mu: 1.0, tref: 293.0, b: 1800.0 },
        molar: 0.018,
        desc,
        ..BASE
    };
    v.push(Material { name: "Salt", kind: K::Powder, group: G::Hidden, color: [242, 242, 236], rho: 2160.0, weight: 1250.0, cp: 880.0, k: 0.4, eps: 0.9, up: tr(1074.0, MOLTEN_NACL, 482e3), desc: "table salt (sodium chloride): dissolves in water, about a third of its weight; melts at 801 °C", ..BASE });
    v.push(Material { name: "Molten salt", kind: K::Liquid, group: G::Hidden, color: [255, 214, 170], rho: 2160.0, weight: 1550.0, cp: 1100.0, k: 0.8, eps: 0.8, down: tr(1074.0, NACL, 482e3), flow: Flow::Visc { mu: 1.0, tref: 1100.0, b: 2000.0 }, desc: "molten table salt: sets at 801 °C", ..BASE });
    v.push(Material { group: G::Hidden, ..watery("Salt water", [52, 98, 190], "salt dissolved in water: denser (it sinks under fresh), freezes colder (down to −21 °C) and boils a little hotter; boiled dry, it leaves the salt") });
    v.push(Material { name: "Sugar", kind: K::Powder, group: G::Solids, color: [246, 242, 232], rho: 1590.0, weight: 850.0, cp: 1250.0, k: 0.15, eps: 0.9, burn: burn_ash(620.0, 16.5e6, 1.1, 4e-6, 0.05, 0.03), chars: Some((460.0, COKE)), desc: "dissolves in water (twice its weight, and more hot) into syrup; heated past 190 °C it caramelises to char", ..BASE });
    v.push(watery("Sugar water", [70, 104, 186], "sugar dissolved in water: strong, it's a thick, heavy syrup; boiled dry, it leaves the sugar"));
    v.push(Material { name: "Salt or oxide", kind: K::Powder, group: G::Solids, color: [40, 110, 225], rho: 2280.0, weight: 1300.0, cp: 1000.0, k: 0.3, eps: 0.9, desc: "an acid's, base's or salt's crystals, or a metal oxide: pick the two ions (copper sulfate, saltpetre, table salt, slaked lime, quicklime, any metal's oxide...)", ..BASE });
    v.push(watery("Solution", [40, 120, 235], "an acid, base or salt in water: pick the two ions (hydrochloric, sulfuric and nitric acid, aqua regia, lye, salt water, copper sulfate...). Solutions meeting swap partners where water, a gas or something insoluble can form; a more reactive metal in one takes the dissolved metal's place"));
    assert_eq!(v.len() - 1, METAL_SALT_SOL as usize);
    // ---- Acids and bases (see `acid`) ----
    v.push(Material { weight: 1180.0, group: G::Hidden, ..watery("Hydrochloric acid", [190, 212, 150], "hydrogen chloride in water (painted at 37 %, the strongest sold): eats most metals, fizzing hydrogen (not copper, silver, gold or platinum); fizzes carbon dioxide off limestone; with lye, neutralises into salt water") });
    v.push(Material { weight: 1840.0, group: G::Hidden, ..watery("Sulfuric acid", [214, 204, 160], "oily and heavy (painted at 98 %): eats metals like hydrochloric acid; strong, it chars sugar and wood to carbon, and gets very hot mixed with water") });
    v.push(Material { weight: 1520.0, group: G::Hidden, ..watery("Lye", [205, 212, 235], "sodium hydroxide in water (painted at 50 %): with an acid, neutralises into salt water, hot; drops a metal's hydroxide out of its salt's solution; eats aluminium and zinc, fizzing hydrogen") });
    v.push(Material { name: "Copper hydroxide", kind: K::Powder, group: G::Hidden, color: [90, 150, 230], rho: 3370.0, weight: 1200.0, cp: 900.0, k: 0.3, eps: 0.9, desc: "what lye drops out of a metal's salt: copper's is blue, iron's rust brown, nickel's green; calcium's (slaked lime) white. Acid dissolves it again", ..BASE });
    v.push(Material { name: "Limestone", group: G::Ores, color: [208, 202, 182], rho: 2700.0, weight: 2700.0, cp: 880.0, k: 1.3, desc: "calcium carbonate: fizzes carbon dioxide in acid; above ~830 °C it gives off carbon dioxide and turns to quicklime; melted with ore, a flux", ..BASE });
    v.push(Material { name: "Quicklime", kind: K::Powder, group: G::Hidden, color: [240, 238, 228], rho: 3340.0, weight: 1100.0, cp: 750.0, k: 0.3, eps: 0.9, up: tr(2886.0, MELT, 900e3), desc: "calcium oxide, burnt limestone: with water it slakes, getting hot enough to boil it", ..BASE });
    assert_eq!(v.len() - 1, QUICKLIME as usize);
    // ---- Gas reactions and electrolysis (see `electro`) ----
    v.push(Material { rho: 1560.0, k: 0.009, molar: 0.0709, ..gas("Chlorine", [200, 220, 90], 2.45, 480.0, "yellow-green and heavy: from salt water at an anode. With hydrogen, lit (a spark, a flame, heat), it flashes to hydrogen chloride; it burns sodium to salt, and hot metals to their salts") });
    v.push(Material { rho: 1190.0, k: 0.014, molar: 0.0365, ..gas("Hydrogen chloride", [222, 230, 214], 1.27, 800.0, "fumes in air: dissolves in water into hydrochloric acid; meeting ammonia, makes a white smoke of ammonium chloride") });
    // (A smoke: drifts with the air like a gas, slowly settling.)
    v.push(Material { group: G::Hidden, rho: 1530.0, eps: 0.5, ..gas("Ammonium chloride smoke", [240, 240, 240], 1.6, 1500.0, "a white smoke of fine crystals, where ammonia meets hydrogen chloride; heated above ~340 °C it goes back to the two gases") });
    v.push(Material { k: 30.0, ..dev("Anode (+)", [210, 90, 80], Device::Electrode, 30.0, false, "put it and a cathode in the same liquid (and link a switch, if you like): oxygen bubbles off it in water or lye, chlorine in salt water, hydrochloric acid or molten salt") });
    v.push(Material { k: 30.0, ..dev("Cathode (−)", [80, 110, 210], Device::Electrode, 30.0, false, "put it and an anode in the same liquid: hydrogen bubbles off it (salt water turning to lye round it); a metal's salt plates its metal on; molten salt gives sodium") });
    assert_eq!(v.len() - 1, CATHODE as usize);
    // ---- Ores and smelting (see `ore`) ----
    v.push(Material { up: None, group: G::Ores, ..oxide("Malachite", [40, 150, 90], 4000.0, 0.0, "green copper ore (a carbonate): heated past ~350 °C it gives off carbon dioxide and steam, leaving black copper oxide; on hot charcoal or coke, copper; acid fizzes it into copper's salt") });
    v.push(Material { group: G::Hidden, ..oxide("Copper oxide", [36, 34, 34], 6310.0, 1599.0, "black: what malachite leaves heated, and hot copper's scale; on hot charcoal or coke (from ~800 °C) it gives the copper back; acid dissolves it, blue") });
    v.push(Material { group: G::Ores, ..oxide("Cassiterite", [92, 62, 44], 6950.0, 1900.0, "tin ore (SnO₂): on hot charcoal or coke (from ~1000 °C) it gives tin, running out molten") });
    v.push(Material { up: None, group: G::Ores, ..oxide("Calamine", [214, 204, 176], 4400.0, 0.0, "zinc ore (a carbonate): on hot charcoal or coke (from ~900 °C) the zinc comes off as vapour, zinc boiling cooler than it's freed: catch it on something cold") });
    v.push(Material { name: "Slag", color: [70, 72, 78], rho: 2900.0, weight: 2900.0, cp: 900.0, k: 1.0, up: tr(1450.0, MOLTEN_SLAG, 300e3), desc: "glassy rock: what sand and the like melt into with a flux (lime, or iron oxide), far cooler than alone", ..BASE });
    v.push(Material { name: "Molten slag", kind: K::Liquid, group: G::Hidden, color: [120, 60, 30], rho: 2700.0, weight: 2700.0, cp: 1100.0, k: 1.2, down: tr(1450.0, SLAG, 300e3), flow: Flow::Visc { mu: 500.0, tref: 1600.0, b: 20000.0 }, desc: "light: floats on molten metal, carrying the rock off it", ..BASE });
    assert_eq!(v.len() - 1, MOLTEN_SLAG as usize);
    v.push(Material { name: "Melt", kind: K::Liquid, group: G::Hidden, color: [150, 64, 30], rho: 3000.0, weight: 3000.0, cp: 1000.0, k: 1.5, down: tr(1450.0, STONE, 400e3), flow: Flow::Visc { mu: 2.0, tref: 2000.0, b: 15000.0 }, desc: "melted oxide or ceramic: freezes back to what it was", ..BASE });
    v.push(Material { group: G::Hidden, ..oxide("Metal oxide", [236, 236, 230], 3600.0, 2500.0, "what a metal burns to: magnesium's, lithium's, sodium's, titanium's... white. Carbon gives back the ones it can (zinc, nickel); a more reactive metal any (a thermite)") });
    assert_eq!(v.len() - 1, OXIDE as usize);
    // ---- More reactions (see `reactions`) ----
    v.push(Material { rho: 789.0, k: 0.025, molar: 0.028, burn: flash(burn(880.0, 10.1e6, 0.57, 4e-5, CO2, 0.0), 20.0), ..gas("Carbon monoxide", [200, 200, 212], 1.17, 1040.0, "from carbon short of air, carbon dioxide over hot carbon, or steam over it (with hydrogen: water gas): burns blue to carbon dioxide; takes the oxygen from hot iron and copper ore it flows through, as in a blast furnace") });
    v.push(Material { name: "Sulfur", kind: K::Powder, group: G::Ores, color: [232, 212, 60], rho: 2070.0, weight: 1240.0, cp: 710.0, k: 0.2, burn: burn(520.0, 9.3e6, 1.0, 2e-5, SO2, 0.0), desc: "yellow: burns with a blue flame to sulfur dioxide. Mixed with charcoal and solar salt (saltpetre) and lit: gunpowder", ..BASE });
    v.push(Material { rho: 1460.0, k: 0.009, molar: 0.064, ..gas("Sulfur dioxide", [222, 222, 196], 2.62, 620.0, "choking, heavy: from burning sulfur; in water, a weak acid (acid rain). With air over hot platinum or vanadium (~430-630 °C) it turns to trioxide, which water takes up as strong sulfuric acid") });
    v.push(Material { weight: 1410.0, group: G::Hidden, ..watery("Nitric acid", [232, 222, 168], "painted at 68 %: dissolves copper and silver with brown fumes, which hydrochloric acid can't; mixed with hydrochloric acid (aqua regia), even gold and platinum. Strong, it leaves iron and aluminium alone (passivated). With glycerol: nitroglycerin (keep it cold)") });
    v.push(Material { rho: 1440.0, k: 0.014, molar: 0.046, ..gas("Nitrogen dioxide", [160, 74, 32], 1.88, 800.0, "brown, choking: from nitric acid on metals, and ammonia burnt over hot platinum; dissolves in water into nitric acid") });
    assert_eq!(v.len() - 1, NO2 as usize);
    // ---- Ores (see `minerals`) ----
    v.push(Material { name: "Ore", group: G::Ores, color: [112, 106, 98], rho: 3200.0, weight: 3200.0, cp: 800.0, k: 1.5, desc: "rock with a mineral in it: pick the element (or several, or random) and how rich. Crush it (the crush tool) to free the mineral's grains from the gravel, then work them: acid, lye, roasting in air, charcoal, electrolysis", ..BASE });
    v.push(Material { name: "Crushed", kind: K::Powder, group: G::Hidden, color: [150, 150, 150], rho: 3000.0, weight: 1800.0, cp: 600.0, k: 0.3, eps: 0.6, desc: "a solid crushed to powder: press it (right-click with the crush tool) to make it solid again; heated, it melts as the solid does", ..BASE });
    assert_eq!(v.len() - 1, CRUSHED as usize);
    // ---- The third block of metals ----
    for k in MID_METALS..NMETALS {
        assert_eq!(v.len(), metal_solid(k) as usize);
        v.push(metal_solid_mat(k));
        v.push(metal_molten_mat(k));
        v.push(metal_vapour_mat(k));
    }
    assert_eq!(v.len(), AFTER_METAL2 as usize);
    // ---- Halogens and the gases of the new anions ----
    v.push(Material {
        name: "Iodine",
        kind: K::Powder,
        group: G::Ores,
        color: [62, 44, 78],
        rho: 4930.0,
        weight: 2900.0,
        cp: 214.0,
        k: 0.45,
        eps: 0.6,
        // (Melting at 114 °C and boiling at 184: here it sublimes,
        // straight to the violet vapour.)
        up: tr(387.0, IODINE_VAPOUR, 246e3),
        molar: 0.254,
        desc: "violet-black crystals: warmed, a violet vapour, nine times as heavy as air, which grows crystals again where it cools. Chlorine sets it free from an iodide",
        ..BASE
    });
    v.push(Material { down: tr(387.0, IODINE, 246e3), molar: 0.254, rho: 4930.0, ..gas("Iodine vapour", [150, 60, 185], 10.6, 145.0, "violet and very heavy: cooled, it grows iodine crystals straight from the vapour") });
    v.push(Material { molar: 0.104, rho: 1660.0, ..gas("Silicon tetrafluoride", [214, 218, 224], 4.7, 740.0, "what hydrofluoric acid makes of glass and sand: colourless, fuming, heavy") });
    v.push(Material { molar: 0.027, rho: 690.0, ..gas("Hydrogen cyanide", [220, 226, 212], 1.15, 1330.0, "a little lighter than air, smelling of bitter almonds, deadly: from acid on a cyanide") });
    assert_eq!(v.len(), AFTER_HALIDES as usize);
    // ---- Volatile compounds (their boiling, colour, name by the extra:
    // see `volatile`) ----
    v.push(Material { name: "Volatile compound", kind: K::Powder, group: G::Hidden, color: [236, 236, 230], rho: 3000.0, weight: 1800.0, cp: 600.0, k: 0.2, eps: 0.6, up: tr(500.0, VOLATILE_LIQUID, 60e3), desc: "a metal's volatile chloride or oxide, or nickel carbonyl", ..BASE });
    v.push(Material { name: "Volatile liquid", kind: K::Liquid, group: G::Hidden, color: [222, 224, 214], rho: 2000.0, weight: 2000.0, cp: 800.0, k: 0.15, eps: 0.3, up: tr(400.0, VOLATILE_VAPOUR, 180e3), down: tr(250.0, VOLATILE, 60e3), flow: Flow::Fluid(1.0), desc: "a metal's volatile chloride (titanium tetrachloride...), or nickel carbonyl: fumes in moist air", ..BASE });
    v.push(Material { down: tr(400.0, VOLATILE_LIQUID, 180e3), ..gas("Volatile vapour", [226, 228, 222], 8.0, 500.0, "a volatile compound's vapour, heavy") });
    assert_eq!(v.len(), AFTER_VOLATILE as usize);
    // ---- Boiling that moves with the pressure: the vapours and liquids
    // that boil, and their molar masses ----
    let rock_up = tr(3200.0, ROCK_VAPOUR, 8.7e6);
    v[LAVA as usize].up = rock_up;
    v[MELT as usize].up = rock_up;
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
    let x = get(m);
    m == MOLTEN_ALLOY || (x.metal.is_some() && x.kind == Kind::Liquid)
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
pub const GROUPS: [(Group, &str); 11] = [
    (Group::Solids, "Solids"),
    (Group::Metals, "Metals"),
    (Group::Alloys, "Alloys"),
    (Group::Ores, "Ores"),
    (Group::Liquids, "Liquids"),
    (Group::Gases, "Gases"),
    (Group::Fuels, "Fuels"),
    (Group::Explosives, "Explosives"),
    (Group::Devices, "Devices"),
    (Group::Sensors, "Sensors"),
    (Group::Filters, "Filters"),
];

pub fn in_group(g: Group) -> Vec<Mat> {
    // (Ore first among the ores: the one with the picker.)
    let mut v: Vec<Mat> = (0..count() as Mat).filter(|&m| get(m).group == g).collect();
    v.sort_by_key(|&m| m != ORE);
    v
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
        // (Tables indexed by material are MAX_MATS long; melts and crushed
        // cells keep what they were in 9 bits.)
        assert!(count() <= MAX_MATS);
    }
}
