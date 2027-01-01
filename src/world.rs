//! The world: a grid of cells, its settings (gravity, edges, atmosphere,
//! ambient temperature) and the step that runs everything.

use crate::alloy::Alloys;
use crate::mat::{self, Kind, Mat, Transition, EMPTY, VOL};
use crate::rng::Rng;
use std::sync::atomic::Ordering::Relaxed;

/// Which way things fall.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Gravity {
    /// Down the screen.
    Vertical,
    /// Towards the middle of the world (a planet).
    Radial,
    /// Weightless: nothing falls, and hot gas doesn't rise.
    Off,
}

impl Gravity {
    pub const ALL: [Gravity; 3] = [Gravity::Vertical, Gravity::Radial, Gravity::Off];
    pub fn name(self) -> &'static str {
        match self {
            Gravity::Vertical => "Vertical",
            Gravity::Radial => "Radial",
            Gravity::Off => "Off",
        }
    }
}

/// What happens at the edges of the world.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Edges {
    /// Open: what crosses an edge is gone, and fresh gas comes in.
    Void,
    /// Walls (kept at the ambient temperature for radiation).
    Solid,
    /// What leaves one side comes back on the other.
    Wrap,
}

impl Edges {
    pub const ALL: [Edges; 3] = [Edges::Void, Edges::Solid, Edges::Wrap];
    pub fn name(self) -> &'static str {
        match self {
            Edges::Void => "Void",
            Edges::Solid => "Solid",
            Edges::Wrap => "Wrap around",
        }
    }
}

/// The gas the world is filled with.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Atmosphere {
    Air,
    Oxygen,
    Nitrogen,
    Argon,
    CarbonDioxide,
    Vacuum,
}

/// A gas's properties (at 1 atm, room temperature).
#[derive(Clone, Copy, Debug)]
pub struct Gas {
    /// kg/m³
    pub rho: f32,
    /// J/(kg K)
    pub cp: f32,
    /// W/(m K)
    pub k: f32,
    /// Oxygen, by volume.
    pub o2: f32,
}

impl Atmosphere {
    pub const ALL: [Atmosphere; 6] = [Atmosphere::Air, Atmosphere::Oxygen, Atmosphere::Nitrogen, Atmosphere::Argon, Atmosphere::CarbonDioxide, Atmosphere::Vacuum];

    pub fn name(self) -> &'static str {
        match self {
            Atmosphere::Air => "Air",
            Atmosphere::Oxygen => "Oxygen",
            Atmosphere::Nitrogen => "Nitrogen",
            Atmosphere::Argon => "Argon",
            Atmosphere::CarbonDioxide => "CO₂",
            Atmosphere::Vacuum => "Vacuum",
        }
    }

    pub fn desc(self) -> &'static str {
        match self {
            Atmosphere::Air => "21 % oxygen: fuel burns, hot air rises and carries heat away.",
            Atmosphere::Oxygen => "Pure oxygen: fuel burns fiercely and hot.",
            Atmosphere::Nitrogen => "Inert: nothing burns; it still carries heat and rises when hot.",
            Atmosphere::Argon => "Inert and heavy, a poorer heat carrier than air: nothing burns.",
            Atmosphere::CarbonDioxide => "No oxygen: puts fires out; carries heat like a heavy air.",
            Atmosphere::Vacuum => "Nothing at all: no burning, no convection, no conduction through the gap. Heat leaves only by radiation.",
        }
    }

    pub fn gas(self) -> Gas {
        match self {
            Atmosphere::Air => Gas { rho: 1.20, cp: 1005.0, k: 0.026, o2: 0.21 },
            Atmosphere::Oxygen => Gas { rho: 1.43, cp: 918.0, k: 0.027, o2: 1.0 },
            Atmosphere::Nitrogen => Gas { rho: 1.17, cp: 1040.0, k: 0.026, o2: 0.0 },
            Atmosphere::Argon => Gas { rho: 1.66, cp: 520.0, k: 0.018, o2: 0.0 },
            Atmosphere::CarbonDioxide => Gas { rho: 1.84, cp: 844.0, k: 0.017, o2: 0.0 },
            Atmosphere::Vacuum => Gas { rho: 0.0, cp: 0.0, k: 0.0, o2: 0.0 },
        }
    }

    pub fn is_vacuum(self) -> bool {
        self == Atmosphere::Vacuum
    }
}

/// Gas cells stand for more gas than one cubic centimetre. Heat runs
/// `heat_speed` times faster than the flow we show, and a real draught
/// (~1 m/s) is several times faster than the shown one too, so each cell
/// of flow carries this many cells' worth of heat and oxygen per unit of
/// heat speed: the oxygen a fire gets and the heat the gas carries off
/// come out right in heat time.
pub const GAS_PER_HEAT_SPEED: f32 = 4.0;

/// Cells' worth of gas a cell of vapour (steam, fuel vapour) is born as:
/// boiling in a closed vessel raises the pressure, condensing lets it fall.
pub const VAPOUR_GAS: f32 = 3.0;

#[derive(Clone, Debug)]
pub struct Settings {
    pub gravity: Gravity,
    pub edges: Edges,
    pub atmosphere: Atmosphere,
    /// Temperature of the surroundings (K): the gas coming in at open
    /// edges, the walls of solid edges, what radiation escapes to.
    pub ambient: f32,
    /// The gas holds and moves heat (convection, cooling, flames). Off:
    /// the gas neither takes nor gives heat.
    pub gas_heat: bool,
    /// Thermal radiation between hot things and to the surroundings.
    pub radiation: bool,
    /// Heat, burning and phase changes run this many times faster than
    /// the motion (real heat takes minutes to soak through a brick).
    pub heat_speed: f32,
    /// Pressure of the surroundings (atm). The gas's own pressures are
    /// kept relative to it (1 = the surroundings'); this says how much gas
    /// that is: how hard it pushes on things, how much heat it holds, how
    /// much oxygen a flame finds in it, where water boils.
    pub pressure: f32,
    /// Speed of sound in the gas at the ambient temperature (cells/s):
    /// how stiff it is. Lower, a fan or a piston squeezes it more, and
    /// pressure waves slow enough to watch; higher, it is stiffer, closer
    /// to real air (68 000).
    pub sound: f32,
    /// Gases as flows: the common gases (see `gases`) are shares of the
    /// air in each cell, carried and mixed by it. Off: gases as particles,
    /// cells of their own (faster: no gases but the air's to carry).
    pub gas_flow: bool,
}

/// The range ambient pressure (atm) and the speed of sound (cells/s, up
/// to 70 m/s) can be set in.
pub const P_RANGE: (f32, f32) = (0.05, 20.0);
pub const SOUND_RANGE: (f32, f32) = (150.0, 14000.0);

impl Default for Settings {
    fn default() -> Self {
        Settings {
            gravity: Gravity::Vertical,
            edges: Edges::Void,
            atmosphere: Atmosphere::Air,
            ambient: 293.15,
            gas_heat: true,
            radiation: true,
            heat_speed: 40.0,
            pressure: 1.0,
            sound: crate::air::SOUND,
            gas_flow: true,
        }
    }
}

/// Side of the tiles the world sleeps in (the air's too).
pub const TILE: usize = 32;

/// Which tiles are worked on. A tile sleeps while nothing in it or beside
/// it changes: every system that changes a cell marks its tile (`mark`),
/// and so does one that could change it next step by chance (a fire that
/// may spread, a reaction that may happen); things always at work (fires,
/// devices, hot cells cooling) keep theirs awake by working. Below what
/// would show (a hundredth of a kelvin, a stir of gas no one could see) a
/// tile's last slight differences are left as they are.
pub struct Activity {
    pub tw: usize,
    pub th: usize,
    changed: Vec<std::sync::atomic::AtomicBool>,
    all: bool,
    /// Every tile awake this step (so no need to look).
    pub every: bool,
    /// Asleep tiles whose heat has settled too: left out of conduction's
    /// beats (see `heat`) till woken.
    pub still: Vec<bool>,
    pub awake: Vec<bool>,
    /// The world's width, and 2^42 over it: a cell's row by a multiply
    /// (a divide, per cell, cost more than skipping tiles saved).
    w: usize,
    inv_w: u64,
    /// Per row of tiles, the stretches of cells (x0..x1) awake.
    pub spans: std::sync::Arc<Vec<Vec<(usize, usize)>>>,
}

/// FORGE_NO_SLEEP set: every tile worked on every step (as before tiles
/// slept: to compare).
fn no_sleep() -> bool {
    static N: std::sync::LazyLock<bool> = std::sync::LazyLock::new(|| std::env::var_os("FORGE_NO_SLEEP").is_some());
    *N
}

impl Activity {
    /// Mark cell i's tile changed.
    #[inline]
    pub fn mark(&self, i: usize) {
        self.changed[self.tile(i)].store(true, Relaxed);
    }

    /// Cell i's tile. (Exact while i × width < 2^42.)
    #[inline]
    pub fn tile(&self, i: usize) -> usize {
        (self.tiler())(i)
    }

    /// `tile`, as a closure apart from the world (to use while it changes).
    pub fn tiler(&self) -> impl Fn(usize) -> usize + Copy + Send + Sync {
        let (w, inv, tw) = (self.w, self.inv_w, self.tw);
        move |i| {
            let y = ((i as u64 * inv) >> 42) as usize;
            (y / TILE) * tw + (i - y * w) / TILE
        }
    }

    pub fn new(w: usize, h: usize) -> Activity {
        let (tw, th) = (w.div_ceil(TILE), h.div_ceil(TILE));
        Activity {
            tw,
            th,
            changed: (0..tw * th).map(|_| std::sync::atomic::AtomicBool::new(true)).collect(),
            all: true,
            every: true,
            still: vec![false; tw * th],
            awake: vec![true; tw * th],
            w,
            inv_w: (1u64 << 42) / w.max(1) as u64 + 1,
            spans: std::sync::Arc::new(vec![vec![(0, w)]; th]),
        }
    }

    /// Per row of tiles, the stretches of cells in tiles set in `set`.
    pub fn spans_of(&self, set: &[bool], w: usize) -> Vec<Vec<(usize, usize)>> {
        (0..self.th)
            .map(|ty| {
                let mut v: Vec<(usize, usize)> = Vec::new();
                for tx in 0..self.tw {
                    if !set[ty * self.tw + tx] {
                        continue;
                    }
                    let (x0, x1) = (tx * TILE, ((tx + 1) * TILE).min(w));
                    match v.last_mut() {
                        Some(l) if l.1 == x0 => l.1 = x1,
                        _ => v.push((x0, x1)),
                    }
                }
                v
            })
            .collect()
    }

    /// The tiles in `set` and those beside them (across a side or corner).
    pub fn grown(&self, set: &[bool], wrap: bool) -> Vec<bool> {
        let (tw, th) = (self.tw, self.th);
        let mut out = set.to_vec();
        for ty in 0..th {
            for tx in 0..tw {
                if !set[ty * tw + tx] {
                    continue;
                }
                for dy in -1i32..=1 {
                    for dx in -1i32..=1 {
                        let (mut x, mut y) = (tx as i32 + dx, ty as i32 + dy);
                        if wrap {
                            x = x.rem_euclid(tw as i32);
                            y = y.rem_euclid(th as i32);
                        }
                        if x >= 0 && y >= 0 && (x as usize) < tw && (y as usize) < th {
                            out[y as usize * tw + x as usize] = true;
                        }
                    }
                }
            }
        }
        out
    }

    /// The tiles marked changed so far this step.
    pub fn changed_now(&self) -> Vec<bool> {
        self.changed.iter().map(|c| c.load(Relaxed)).collect()
    }
}

/// The hottest the heat brush and heaters go (K): over tungsten's
/// boiling point (5828 K), so every metal can be boiled.
pub const T_MAX: f32 = 8000.0;


pub struct World {
    pub w: usize,
    pub h: usize,
    pub mat: Vec<Mat>,
    /// Temperature of a material cell (K).
    pub t: Vec<f32>,
    /// Heat stored towards a change of phase (J; + melting/boiling,
    /// − freezing/condensing).
    pub latent: Vec<f32>,
    /// Fuel left (1 = untouched), for burning things.
    pub fuel: Vec<f32>,
    /// Per-material extra: alloy id, oil vapour grade, what a spawner
    /// makes, a fan's or pump's direction, a heater's set temperature (K).
    pub aux: Vec<u16>,
    /// Per-cell colour variation.
    pub shade: Vec<u8>,
    /// Frame a cell last moved (so it moves once per frame).
    pub moved: Vec<u32>,
    /// Power taken out by each turbine cell (W).
    pub power: Vec<f32>,
    // ---- The gas (in every cell; used where the cell is open) ----
    /// Gas temperature (K).
    pub gt: Vec<f32>,
    /// Oxygen, by volume.
    pub o2: Vec<f32>,
    /// The other gases' shares of the gas, by amount (see `gases`).
    pub sp: crate::gases::Shares,
    /// Smoke (soot), 0..1.
    pub soot: Vec<f32>,
    /// Gas velocity (cells/s).
    pub u: Vec<f32>,
    pub v: Vec<f32>,
    pub(crate) scratch: Vec<f32>,
    pub(crate) scratch2: Vec<f32>,
    pub(crate) scratch3: Vec<f32>,
    /// Pressure solve: face weights and inverse totals per cell.
    pub(crate) de: Vec<f32>,
    pub(crate) open_mask: Vec<bool>,
    pub(crate) nb_buf: Vec<u8>,
    /// The air step's working buffers.
    pub(crate) airb: crate::air::Bufs,
    /// Air tiles awake last step (the air sleeps where it's still).
    pub air_awake: Vec<bool>,
    /// Where anything is happening: the rest of the world sleeps (see
    /// `Activity`).
    pub act: Activity,
    // ---- Moving solid objects ----
    /// Which body each cell belongs to (0: none).
    pub body: Vec<u16>,
    pub bodies: crate::bodies::Bodies,
    /// The parts layers (1.., after the world).
    pub layers: Vec<Layer>,
    /// The layer painting goes to (0: the world).
    pub edit: u8,
    /// The layer whose cells are in the world's place while its physics
    /// runs (0: the world's own; see `swap_slice`).
    pub slice: u8,
    /// Cells on their way to another layer (through a port or a pump line
    /// that crosses over), set down there after the devices' turn.
    pub(crate) transfers: Vec<Transfer>,
    /// Electricity: the circuit as last traced (see `electro`).
    pub circuit: crate::electro::Circuit,
    /// Gas pressure (atm) and amount of gas (cells' worth at ambient
    /// temperature and one atmosphere: −1 in a cell with no gas) in each
    /// cell. The gas travels with the cell's contents; sealed spaces next
    /// to moving bodies hold an even pressure (bodies::pressure).
    pub pr: Vec<f32>,
    pub gd: Vec<f32>,
    /// The cell's gas space was sealed off last step.
    pub sealed: Vec<bool>,
    pub label: Vec<u32>,
    pub(crate) claim: Vec<u32>,
    pub(crate) claim_tick: u32,
    /// Scratch marks for searches (cells seen at `seen_tick`).
    pub(crate) seen: Vec<u32>,
    pub(crate) seen_tick: u32,
    /// Spark plug cells a moving body passed over (or a signal fired)
    /// this step.
    pub(crate) spark_hits: Vec<u32>,
    /// Contacts a moving body passed over this step (signals::hit).
    pub(crate) contact_hits: Vec<u32>,
    /// Virtual wires from sensors to devices.
    pub links: Vec<crate::signals::Link>,
    /// Device cells switched by a link last step.
    pub(crate) switched: Vec<crate::signals::End>,
    /// Sensor cells (found again after edits, and now and then).
    pub(crate) sensors: Vec<crate::signals::End>,
    pub(crate) sensors_at: Option<u32>,
    /// Stretches of linked cells, worked out once (cleared with `sensors`).
    pub(crate) groups: crate::signals::Groups,
    pub alloys: Alloys,
    pub settings: Settings,
    pub rng: Rng,
    pub frame: u32,
    /// Heat-time simulated (s).
    pub time: f64,
    /// Cells lost through open edges.
    pub lost: u64,
    /// Cells deleted by drains.
    pub drained: u64,
    /// The pressure in each liquid cell (atm): that of the gas over its
    /// pool (see `liquid_pressure`). A field, not carried with the liquid.
    pub lp: Vec<f32>,
    lp_cells: Vec<usize>,
    /// Each liquid cell's velocity (cells/s, x and y) and how far it has
    /// got towards its next cell (see `liquid`): carried with it.
    pub fl: Vec<[f32; 4]>,
    /// The flow's pressure in each liquid cell (a field; NaN: not yet
    /// worked out there).
    pub fp: Vec<f32>,
    /// Energy that left the world (J): radiation out, gas out of open edges.
    pub energy_out: f64,
}

/// A cell on its way to another layer.
#[derive(Clone, Copy, Debug)]
pub struct Transfer {
    pub to: u8,
    pub dst: u32,
    pub mat: Mat,
    pub t: f32,
    pub aux: u16,
    pub latent: f32,
    pub fuel: f32,
}

/// A brush's shape (Tab changes it, as in TPT).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tip {
    Circle,
    Square,
    /// Point up.
    Triangle,
}

impl Tip {
    pub const ALL: [Tip; 3] = [Tip::Circle, Tip::Square, Tip::Triangle];
    pub fn name(self) -> &'static str {
        match self {
            Tip::Circle => "circle",
            Tip::Square => "square",
            Tip::Triangle => "triangle",
        }
    }
    /// Is (dx, dy) from the centre inside, with radii (rx, ry)? And how
    /// near the middle (1 at the centre, 0 at the edge).
    pub fn inside(self, dx: f32, dy: f32, rx: f32, ry: f32) -> Option<f32> {
        let (u, v) = (dx / rx, dy / ry);
        let f = match self {
            Tip::Circle => 1.0 - (u * u + v * v),
            Tip::Square => 1.0 - u.abs().max(v.abs()).powi(2),
            // Apex at the top (v = −1), base along the bottom (v = 1).
            Tip::Triangle => {
                if v.abs() > 1.0 {
                    return None;
                }
                let half = (v + 1.0) * 0.5;
                if u.abs() > half + 1e-4 {
                    return None;
                }
                1.0 - v.abs().max(if half > 0.0 { u.abs() / half } else { 0.0 })
            }
        };
        (f >= -1e-4).then_some(f.max(0.0))
    }
}

/// A brush: its shape and radii (cells).
#[derive(Clone, Copy, Debug)]
pub struct Pen {
    pub tip: Tip,
    pub rx: f32,
    pub ry: f32,
}

impl Pen {
    pub fn round(r: f32) -> Pen {
        Pen { tip: Tip::Circle, rx: r, ry: r }
    }
    fn of(r: f32, square: bool) -> Pen {
        Pen { tip: if square { Tip::Square } else { Tip::Circle }, rx: r, ry: r }
    }
}

/// What a paint stroke puts down.
#[derive(Clone, Copy, Debug)]
pub struct Brush {
    pub mat: Mat,
    pub aux: u16,
    /// Paint over what's there (otherwise only into open space).
    pub replace: bool,
    /// Powders and liquids go in patchy, as if poured.
    pub patchy: bool,
    /// Temperature to paint at (None: the material's usual).
    pub temp: Option<f32>,
    /// What a painted cell's `fuel` starts at (a solution's strength).
    pub fuel: f32,
    /// Ore: the minerals a cell may be (bit k: mineral k), one picked a
    /// cell.
    pub ore: u64,
}

impl Brush {
    pub fn of(m: Mat) -> Brush {
        Brush { mat: m, aux: 0, replace: false, patchy: false, temp: None, fuel: 1.0, ore: 0 }
    }
    pub fn erase() -> Brush {
        Brush { mat: EMPTY, aux: 0, replace: true, patchy: false, temp: None, fuel: 1.0, ore: 0 }
    }
}

/// How many layers: the world (0), then parts layers.
pub const LAYERS: usize = 4;

/// A layer inside the world: what's behind (or within) what the world
/// layer shows at the same place. Each has the world's materials and
/// physics (falling, flowing, burning, melting, alloys), shares its one
/// air (oxygen, smoke, the gas's heat; walls on any layer block the air
/// at their cells), and trades heat with the other layers where they
/// overlap. Things on different layers don't block each other; axles join
/// moving objects across layers, pumps and ports carry stuff between them.
pub struct Layer {
    pub mat: Vec<Mat>,
    pub aux: Vec<u16>,
    pub t: Vec<f32>,
    /// Which body each cell belongs to (0: none).
    pub body: Vec<u16>,
    pub latent: Vec<f32>,
    pub fuel: Vec<f32>,
    pub shade: Vec<u8>,
    pub moved: Vec<u32>,
    pub power: Vec<f32>,
    pub lp: Vec<f32>,
    pub fl: Vec<[f32; 4]>,
    pub fp: Vec<f32>,
    pub act: Activity,
    /// Bumped whenever its cells change (for drawing).
    pub rev: u32,
    /// Cells in it (none: left out of the step).
    pub used: usize,
}

impl Clone for Layer {
    fn clone(&self) -> Layer {
        let mut l = Layer::new(self.act.w, self.mat.len() / self.act.w.max(1), 0.0);
        l.mat.clone_from(&self.mat);
        l.aux.clone_from(&self.aux);
        l.t.clone_from(&self.t);
        l.body.clone_from(&self.body);
        l.latent.clone_from(&self.latent);
        l.fuel.clone_from(&self.fuel);
        l.shade.clone_from(&self.shade);
        l.power.clone_from(&self.power);
        l.lp.clone_from(&self.lp);
        l.used = self.used;
        l
    }
}

impl Layer {
    pub fn new(w: usize, h: usize, ambient: f32) -> Layer {
        let n = w * h;
        let mut r = Rng::new(0x5eed ^ n as u64);
        Layer {
            mat: vec![EMPTY; n],
            aux: vec![0; n],
            t: vec![ambient; n],
            body: vec![0; n],
            latent: vec![0.0; n],
            fuel: vec![1.0; n],
            shade: (0..n).map(|_| (r.next_u64() & 0xff) as u8).collect(),
            moved: vec![0; n],
            power: vec![0.0; n],
            lp: vec![1.0; n],
            fl: Vec::new(),
            fp: Vec::new(),
            act: Activity::new(w, h),
            rev: 1,
            used: 0,
        }
    }
    pub fn clear_cell(&mut self, i: usize) {
        self.mat[i] = EMPTY;
        self.aux[i] = 0;
        self.body[i] = 0;
        self.latent[i] = 0.0;
        self.fuel[i] = 1.0;
        self.act.mark(i);
        self.rev = self.rev.wrapping_add(1);
    }
    /// Its non-empty cells: (cell, material, aux, temperature, body).
    pub fn cells(&self) -> Vec<(u32, Mat, u16, f32, u16)> {
        (0..self.mat.len()).filter(|&i| self.mat[i] != EMPTY).map(|i| (i as u32, self.mat[i], self.aux[i], self.t[i], self.body[i])).collect()
    }
    pub fn set_cells(&mut self, cells: &[(u32, Mat, u16, f32, u16)], ambient: f32) {
        self.mat.fill(EMPTY);
        self.aux.fill(0);
        self.t.fill(ambient);
        self.body.fill(0);
        self.latent.fill(0.0);
        self.fuel.fill(1.0);
        self.power.fill(0.0);
        self.lp.fill(1.0);
        for &(i, m, a, t, b) in cells {
            let i = i as usize;
            if i < self.mat.len() {
                (self.mat[i], self.aux[i], self.t[i], self.body[i]) = (m, a, t, b);
            }
        }
        self.count();
        self.wake_all();
    }
    /// Count its cells again.
    pub fn count(&mut self) {
        self.used = self.mat.iter().filter(|&&m| m != EMPTY).count();
        self.rev = self.rev.wrapping_add(1);
    }
    pub fn wake_all(&mut self) {
        let a = &mut self.act;
        a.all = true;
        a.every = true;
        a.still.fill(false);
        a.awake.fill(true);
        a.spans = std::sync::Arc::new(vec![vec![(0, a.w)]; a.th]);
    }
}

/// Where liquid CO₂ boils at p atm (from its triple point; L ≈ 348 kJ/kg).
pub(crate) fn co2_boils(p: f32) -> f32 {
    let b = 348e3 * 0.044 / mat::R_GAS;
    1.0 / (1.0 / mat::CO2_TRIPLE_T - (p / mat::CO2_TRIPLE_P).max(1e-3).ln() / b)
}

/// Where dry ice turns to gas at p atm (−78 °C in the open).
pub(crate) fn co2_sublimes(p: f32) -> f32 {
    mat::boils_at(194.7, 571e3, 0.044, p).min(mat::CO2_TRIPLE_T)
}

/// The atmosphere's mix of the air's other gases (see `gases`).
pub fn ambient_mix(a: Atmosphere) -> crate::gases::Mix {
    let mut m = [0.0; crate::gases::NS];
    match a {
        Atmosphere::Argon => m[crate::gases::s::AR] = 1.0,
        Atmosphere::CarbonDioxide => m[crate::gases::s::CO2] = 1.0,
        _ => {}
    }
    m
}

/// A saved state, for undo.
pub struct Snapshot {
    w: usize,
    h: usize,
    mat: Vec<Mat>,
    t: Vec<f32>,
    aux: Vec<u16>,
    gt: Vec<f32>,
    o2: Vec<f32>,
    /// Sparse: only cells away from the usual value.
    sp: Vec<(u32, crate::gases::Mix)>,
    latent: Vec<(u32, f32)>,
    fuel: Vec<(u32, f32)>,
    soot: Vec<(u32, f32)>,
    time: f64,
    body: Vec<(u32, u16)>,
    bodies: crate::bodies::Bodies,
    layers: Vec<Vec<(u32, Mat, u16, f32, u16)>>,
    links: Vec<crate::signals::Link>,
}

fn sparse(v: &[f32], usual: f32) -> Vec<(u32, f32)> {
    v.iter().enumerate().filter(|(_, x)| **x != usual).map(|(i, &x)| (i as u32, x)).collect()
}

impl World {
    /// Mark cell i's tile as changed: it (and the tiles about it) will be
    /// worked on next step. Callable from parallel code.
    #[inline]
    pub fn mark(&self, i: usize) {
        let t = self.act.tile(i);
        let c = &self.act.changed[t];
        if !c.load(Relaxed) {
            c.store(true, Relaxed);
        }
    }

    /// Mark tile t as changed.
    #[inline]
    pub fn mark_tile(&self, t: usize) {
        self.act.changed[t].store(true, Relaxed);
    }

    /// The tile cell i is in.
    #[inline]
    pub fn tile_of(&self, i: usize) -> usize {
        self.act.tile(i)
    }

    /// Wake the whole world (after changes made from outside the step:
    /// edits, loading, settings).
    pub fn wake_all(&mut self) {
        self.act.all = true;
        self.act.every = true;
        self.act.still.fill(false);
        self.act.awake.fill(true);
        self.act.spans = std::sync::Arc::new(vec![vec![(0, self.w)]; self.act.th]);
    }

    /// Put layer k's cells in the world's place (or back again), so the
    /// world's physics runs on them. The air (gas amounts, pressure, its
    /// heat, oxygen, smoke, flow) stays: every layer shares it. While a
    /// layer is in, moving its cells leaves the air where it is.
    pub fn swap_slice(&mut self, k: u8) {
        debug_assert!(k > 0 && (self.slice == 0 || self.slice == k));
        let l = &mut self.layers[k as usize - 1];
        std::mem::swap(&mut self.mat, &mut l.mat);
        std::mem::swap(&mut self.t, &mut l.t);
        std::mem::swap(&mut self.latent, &mut l.latent);
        std::mem::swap(&mut self.fuel, &mut l.fuel);
        std::mem::swap(&mut self.aux, &mut l.aux);
        std::mem::swap(&mut self.shade, &mut l.shade);
        std::mem::swap(&mut self.moved, &mut l.moved);
        std::mem::swap(&mut self.power, &mut l.power);
        std::mem::swap(&mut self.body, &mut l.body);
        std::mem::swap(&mut self.lp, &mut l.lp);
        std::mem::swap(&mut self.fl, &mut l.fl);
        std::mem::swap(&mut self.fp, &mut l.fp);
        std::mem::swap(&mut self.act, &mut l.act);
        self.slice = if self.slice == 0 { k } else { 0 };
    }

    /// Which body has cell i of layer `layer`, wherever its cells are now.
    pub fn body_in(&self, layer: u8, i: usize) -> u16 {
        if layer == self.slice {
            self.body[i]
        } else if layer == 0 {
            self.layers[self.slice as usize - 1].body[i]
        } else {
            self.layers[layer as usize - 1].body[i]
        }
    }

    /// Extra of cell i of layer `layer`, wherever its cells are now.
    pub fn aux_in(&self, layer: u8, i: usize) -> u16 {
        if layer == self.slice {
            self.aux[i]
        } else if layer == 0 {
            self.layers[self.slice as usize - 1].aux[i]
        } else {
            self.layers[layer as usize - 1].aux[i]
        }
    }

    /// Send what's in cell src (of the layer in the world's place) to cell
    /// dst of layer `to`: it leaves now, and lands after the devices' turn
    /// (`layers::ports`).
    pub fn send(&mut self, src: usize, to: u8, dst: usize) {
        self.transfers.push(Transfer { to, dst: dst as u32, mat: self.mat[src], t: self.t[src], aux: self.aux[src], latent: self.latent[src], fuel: self.fuel[src] });
        self.clear_cell(src);
        self.moved[src] = self.frame;
        if self.slice == 0 {
            // The space it leaves: empty (the gas around flows in).
            self.gd[src] = 0.0;
            self.pr[src] = 0.0;
        }
    }

    /// Material at cell i of layer `layer`, wherever its cells are now.
    pub fn mat_in(&self, layer: u8, i: usize) -> Mat {
        if layer == self.slice {
            self.mat[i]
        } else if layer == 0 {
            self.layers[self.slice as usize - 1].mat[i]
        } else {
            self.layers[layer as usize - 1].mat[i]
        }
    }

    /// Run f on each cell in an awake tile, row by row (as `0..n` did).
    pub fn each_awake(&mut self, mut f: impl FnMut(&mut World, usize)) {
        let spans = self.act.spans.clone();
        let w = self.w;
        for y in 0..self.h {
            for &(x0, x1) in &spans[y / TILE] {
                for x in x0..x1 {
                    f(self, y * w + x);
                }
            }
        }
    }

    /// The cells in awake tiles that pass `f`, in order.
    pub fn awake_where(&self, f: impl Fn(usize) -> bool) -> Vec<usize> {
        let mut out = Vec::new();
        for y in 0..self.h {
            for &(x0, x1) in &self.act.spans[y / TILE] {
                out.extend((y * self.w + x0..y * self.w + x1).filter(|&i| f(i)));
            }
        }
        out
    }

    /// As `awake_where`, the rows looked at side by side (in the same
    /// order): for a test run on many cells to pick out a few.
    pub fn awake_where_par(&self, f: impl Fn(usize) -> bool + Sync) -> Vec<usize> {
        self.awake_where_par_in(None, f)
    }

    /// As `awake_where_par`, in the tiles of `tiles` only (all, if None).
    pub fn awake_where_par_in(&self, tiles: Option<&[bool]>, f: impl Fn(usize) -> bool + Sync) -> Vec<usize> {
        use rayon::prelude::*;
        let tw = self.w.div_ceil(TILE);
        let rows: Vec<Vec<usize>> = (0..self.h)
            .into_par_iter()
            .map(|y| {
                let mut out = Vec::new();
                for &(x0, x1) in &self.act.spans[y / TILE] {
                    match tiles {
                        None => out.extend((y * self.w + x0..y * self.w + x1).filter(|&i| f(i))),
                        Some(t) => {
                            let mut tx = x0 / TILE;
                            while tx * TILE < x1 {
                                if t[(y / TILE) * tw + tx] {
                                    let (a, b) = (x0.max(tx * TILE), x1.min((tx + 1) * TILE));
                                    out.extend((y * self.w + a..y * self.w + b).filter(|&i| f(i)));
                                }
                                tx += 1;
                            }
                        }
                    }
                }
                out
            })
            .collect();
        rows.concat()
    }

    /// Whether cell i's tile is awake this step.
    #[inline]
    pub fn awake_at(&self, i: usize) -> bool {
        self.act.every || self.act.awake[self.act.tile(i)]
    }

    /// The tiles awake this step: those changed last step and those about
    /// them. (The air keeps its own: see `air`; heat flows where either is
    /// awake.)
    pub fn roll(&mut self) {
        let wrap = self.settings.edges == Edges::Wrap;
        let a = &mut self.act;
        let (tw, th) = (a.tw, a.th);
        let all = a.all || self.air_awake.len() != tw * th && !self.air_awake.is_empty() || no_sleep();
        let ch: Vec<bool> = a.changed.iter().map(|c| c.swap(false, Relaxed)).collect();
        for ty in 0..th {
            for tx in 0..tw {
                let mut on = all;
                'n: for dy in -1i32..=1 {
                    for dx in -1i32..=1 {
                        if on {
                            break 'n;
                        }
                        let (mut x, mut y) = (tx as i32 + dx, ty as i32 + dy);
                        if wrap {
                            x = x.rem_euclid(tw as i32);
                            y = y.rem_euclid(th as i32);
                        }
                        on = x >= 0 && y >= 0 && (x as usize) < tw && (y as usize) < th && ch[y as usize * tw + x as usize];
                    }
                }
                a.awake[ty * tw + tx] = on;
            }
        }
        a.all = false;
        a.every = a.awake.iter().all(|&b| b);
        a.spans = std::sync::Arc::new(a.spans_of(&a.awake, self.w));
    }

    pub fn new(w: usize, h: usize, settings: Settings, seed: u64) -> World {
        let n = w * h;
        let mut rng = Rng::new(seed);
        let gas = settings.atmosphere.gas();
        let shade = (0..n).map(|_| (rng.next_u64() & 0xff) as u8).collect();
        World {
            w,
            h,
            mat: vec![EMPTY; n],
            t: vec![settings.ambient; n],
            latent: vec![0.0; n],
            fuel: vec![1.0; n],
            aux: vec![0; n],
            shade,
            moved: vec![0; n],
            power: vec![0.0; n],
            gt: vec![settings.ambient; n],
            o2: vec![gas.o2; n],
            sp: crate::gases::Shares::new(n, ambient_mix(settings.atmosphere)),
            soot: vec![0.0; n],
            u: vec![0.0; n],
            v: vec![0.0; n],
            scratch: vec![0.0; n],
            scratch2: vec![0.0; n],
            scratch3: vec![0.0; n],
            de: vec![0.0; n],
            open_mask: Vec::new(),
            nb_buf: Vec::new(),
            airb: Default::default(),
            air_awake: Vec::new(),
            act: Activity::new(w, h),
            body: vec![0; n],
            bodies: Default::default(),
            layers: (1..LAYERS).map(|_| Layer::new(w, h, settings.ambient)).collect(),
            slice: 0,
            transfers: Vec::new(),
            circuit: Default::default(),
            edit: 0,
            pr: vec![1.0; n],
            gd: vec![1.0; n],
            sealed: vec![false; n],
            label: Vec::new(),
            claim: vec![0; n],
            claim_tick: 0,
            seen: vec![0; n],
            seen_tick: 0,
            spark_hits: Vec::new(),
            contact_hits: Vec::new(),
            links: Vec::new(),
            switched: Vec::new(),
            sensors: Vec::new(),
            sensors_at: None,
            groups: Default::default(),
            alloys: Alloys::default(),
            settings,
            rng,
            frame: 1,
            time: 0.0,
            lost: 0,
            drained: 0,
            lp: Vec::new(),
            lp_cells: Vec::new(),
            fl: Vec::new(),
            fp: Vec::new(),
            energy_out: 0.0,
        }
    }

    /// A copy at a new size: the contents stay put against the bottom-left
    /// (the ground), cut off or with new open space at the top and right.
    pub fn resized(&self, nw: usize, nh: usize) -> World {
        let mut out = World::new(nw, nh, self.settings.clone(), self.rng.clone().next_u64());
        out.alloys = self.alloys.clone();
        out.time = self.time;
        let (cw, ch) = (self.w.min(nw), self.h.min(nh));
        for y in 0..ch {
            for x in 0..cw {
                let a = (self.h - 1 - y) * self.w + x;
                let b = (nh - 1 - y) * nw + x;
                out.mat[b] = self.mat[a];
                out.t[b] = self.t[a];
                out.latent[b] = self.latent[a];
                out.fuel[b] = self.fuel[a];
                out.aux[b] = self.aux[a];
                out.gt[b] = self.gt[a];
                out.o2[b] = self.o2[a];
                let x = self.sp.mix(a);
                out.sp.put(b, &x);
                out.soot[b] = self.soot[a];
                out.u[b] = self.u[a];
                out.v[b] = self.v[a];
                out.body[b] = self.body[a];
                for (lo, li) in out.layers.iter_mut().zip(&self.layers) {
                    lo.mat[b] = li.mat[a];
                    lo.aux[b] = li.aux[a];
                    lo.t[b] = li.t[a];
                    lo.body[b] = li.body[a];
                    lo.latent[b] = li.latent[a];
                    lo.fuel[b] = li.fuel[a];
                }
            }
        }
        out.edit = self.edit;
        // Links keep their cells (moved with the ground).
        let dy = nh as i64 - self.h as i64;
        let moved = |e: crate::signals::End| {
            let (x, y) = ((e.cell as usize % self.w) as i64, (e.cell as usize / self.w) as i64 + dy);
            (x < nw as i64 && y >= 0 && y < nh as i64).then(|| crate::signals::End { layer: e.layer, cell: (y as usize * nw + x as usize) as u32 })
        };
        out.links = self.links.iter().filter_map(|l| Some(crate::signals::Link { from: moved(l.from)?, to: moved(l.to)?, flip: l.flip })).collect();
        out.bodies = self.bodies.clone();
        crate::bodies::shift(&mut out.bodies, 0.0, nh as f32 - self.h as f32);
        crate::bodies::reindex(&mut out);
        out
    }

    pub fn snapshot(&self) -> Snapshot {
        Snapshot {
            w: self.w,
            h: self.h,
            mat: self.mat.clone(),
            t: self.t.clone(),
            aux: self.aux.clone(),
            gt: self.gt.clone(),
            o2: self.o2.clone(),
            sp: self.sp.odd_cells().into_iter().map(|i| (i as u32, self.sp.mix(i))).collect(),
            latent: sparse(&self.latent, 0.0),
            fuel: sparse(&self.fuel, 1.0),
            soot: sparse(&self.soot, 0.0),
            time: self.time,
            body: self.body.iter().enumerate().filter(|(_, b)| **b != 0).map(|(i, &b)| (i as u32, b)).collect(),
            bodies: self.bodies.clone(),
            layers: self.layers.iter().map(|l| l.cells()).collect(),
            links: self.links.clone(),
        }
    }

    /// Go back to a snapshot (false if it was taken at another size).
    pub fn restore(&mut self, s: &Snapshot) -> bool {
        if s.w != self.w || s.h != self.h {
            return false;
        }
        self.wake_all();
        self.mat.copy_from_slice(&s.mat);
        self.t.copy_from_slice(&s.t);
        self.aux.copy_from_slice(&s.aux);
        self.gt.copy_from_slice(&s.gt);
        self.o2.copy_from_slice(&s.o2);
        self.sp.reset(self.mat.len(), ambient_mix(self.settings.atmosphere));
        for &(i, x) in &s.sp {
            self.sp.put(i as usize, &x);
        }
        self.latent.fill(0.0);
        self.fuel.fill(1.0);
        self.soot.fill(0.0);
        for &(i, x) in &s.latent {
            self.latent[i as usize] = x;
        }
        for &(i, x) in &s.fuel {
            self.fuel[i as usize] = x;
        }
        for &(i, x) in &s.soot {
            self.soot[i as usize] = x;
        }
        self.u.fill(0.0);
        self.v.fill(0.0);
        self.airb.still();
        self.time = s.time;
        self.body.fill(0);
        for &(i, b) in &s.body {
            self.body[i as usize] = b;
        }
        self.bodies = s.bodies.clone();
        self.links = s.links.clone();
        self.switched.clear();
        self.sensors_at = None;
        let amb = self.settings.ambient;
        for (l, c) in self.layers.iter_mut().zip(&s.layers) {
            l.set_cells(c, amb);
        }
        crate::bodies::reindex(self);
        self.reset_gas();
        true
    }

    /// What's in cell i of a layer (0: the world).
    pub fn mat_on(&self, layer: u8, i: usize) -> Mat {
        if layer == 0 { self.mat[i] } else { self.layers[layer as usize - 1].mat[i] }
    }

    /// Which body has cell i of a layer (0: none).
    pub fn body_on(&self, layer: u8, i: usize) -> u16 {
        if layer == 0 { self.body[i] } else { self.layers[layer as usize - 1].body[i] }
    }

    #[inline]
    pub fn idx(&self, x: usize, y: usize) -> usize {
        y * self.w + x
    }

    /// The cell at (x + dx, y + dy), wrapping when the edges wrap; None
    /// beyond a void or solid edge.
    #[inline]
    pub fn nb(&self, x: usize, y: usize, dx: i32, dy: i32) -> Option<usize> {
        let (mut nx, mut ny) = (x as i32 + dx, y as i32 + dy);
        let (w, h) = (self.w as i32, self.h as i32);
        if nx < 0 || ny < 0 || nx >= w || ny >= h {
            if self.settings.edges != Edges::Wrap {
                return None;
            }
            nx = nx.rem_euclid(w);
            ny = ny.rem_euclid(h);
        }
        Some(ny as usize * self.w + nx as usize)
    }

    #[inline]
    pub fn kind(&self, i: usize) -> Kind {
        mat::get(self.mat[i]).kind
    }

    /// Gas can be in this cell (open space, a vapour, a fan or turbine).
    #[inline]
    pub fn open(&self, i: usize) -> bool {
        mat::gas_open(self.mat[i])
    }

    /// Oxygen a reaction beside cell i can draw on, by volume: open air's,
    /// or (less of it) the air in the gaps of a powder.
    #[inline]
    pub fn air_o2(&self, i: usize) -> f32 {
        match self.mat[i] {
            EMPTY => self.o2[i],
            m if self.gd[i] >= 0.0 && mat::get(m).kind == Kind::Powder => self.o2[i] * 0.4,
            _ => 0.0,
        }
    }

    /// The cell is just gas (no material in it).
    #[inline]
    pub fn holds_gas_only(&self, i: usize) -> bool {
        self.mat[i] == EMPTY
    }

    /// Temperature at a cell: the material's, or the gas's where empty.
    #[inline]
    pub fn temp(&self, i: usize) -> f32 {
        if self.mat[i] == EMPTY { self.gt[i] } else { self.t[i] }
    }

    // ---- Per-cell properties (alloys have their own) ----

    /// Heat capacity of the material in a cell (J/K).
    #[inline]
    pub fn cap(&self, i: usize) -> f32 {
        self.cap_of(self.mat[i], self.aux[i])
    }

    /// Heat capacity of a cell of m (J/K).
    #[inline]
    pub fn cap_of(&self, m: Mat, aux: u16) -> f32 {
        if mat::is_alloy(m) {
            // (Molten, with its metals' molten specific heats, as a molten
            // metal has: or mixing one into it would heat or chill it.)
            let a = self.alloys.get(aux);
            a.rho * VOL * if m == mat::MOLTEN_ALLOY { a.cp_l } else { a.cp }
        } else {
            mat::capacity(m)
        }
    }

    #[inline]
    pub fn mass(&self, i: usize) -> f32 {
        let m = self.mat[i];
        if mat::is_alloy(m) { self.alloys.get(self.aux[i]).rho * VOL } else { mat::mass(m) }
    }

    /// Thermal conductivity (W/m K). In a powder, heat also crosses the
    /// gaps between grains as radiation, which grows as T³: a glowing coal
    /// bed passes heat on far better than a cold one.
    #[inline]
    pub fn cond(&self, i: usize) -> f32 {
        self.cond_of(self.mat[i], self.aux[i], self.t[i])
    }

    /// Thermal conductivity of m at temperature t (W/m K).
    #[inline]
    pub fn cond_of(&self, m: Mat, aux: u16, t: f32) -> f32 {
        if mat::is_alloy(m) {
            let a = self.alloys.get(aux);
            if m == mat::MOLTEN_ALLOY { a.k * 0.5 } else { a.k }
        } else {
            let x = mat::get(m);
            if x.kind == Kind::Powder {
                x.k + 4.0 * 5.67e-8 * x.eps * mat::DX * t * t * t
            } else {
                x.k
            }
        }
    }

    #[inline]
    pub fn eps(&self, i: usize) -> f32 {
        let m = self.mat[i];
        if mat::is_alloy(m) { self.alloys.get(self.aux[i]).eps } else { mat::get(m).eps }
    }

    /// Density for sinking and floating.
    #[inline]
    pub fn weight(&self, i: usize) -> f32 {
        let m = self.mat[i];
        match m {
            mat::ALLOY => self.alloys.get(self.aux[i]).rho,
            mat::MOLTEN_ALLOY => self.alloys.get(self.aux[i]).weight_l,
            m if crate::solution::is_solution(m) => crate::solution::weight(m, self.aux[i], self.fuel[i]),
            mat::MELT => crate::ore::melt_weight(self.aux[i]),
            mat::ORE => crate::minerals::ore_weight(self.aux[i]),
            mat::CRUSHED => crate::minerals::crushed_weight(self.aux[i]),
            _ => mat::get(m).weight,
        }
    }

    /// Colour of a cell's material.
    pub fn color(&self, i: usize) -> [u8; 3] {
        let m = self.mat[i];
        match m {
            mat::ALLOY => self.alloys.get(self.aux[i]).color,
            mat::MOLTEN_ALLOY => self.alloys.get(self.aux[i]).color.map(|c| (c as f32 * 0.7) as u8),
            mat::METAL_SALT => crate::solution::crystal_color(self.aux[i]),
            mat::HYDROXIDE => crate::acid::hydroxide_color(self.aux[i]),
            mat::MELT => crate::ore::melt_color(self.aux[i]),
            mat::OXIDE => crate::ore::oxide_color(self.aux[i]),
            mat::ORE => crate::minerals::ore_color(self.aux[i]),
            mat::CRUSHED => crate::minerals::crushed_color(self.aux[i]),
            m if crate::volatile::is_volatile(m) => crate::volatile::color(m, self.aux[i]),
            m if crate::solution::is_solution(m) => crate::solution::color(m, self.aux[i], self.fuel[i]),
            _ => mat::get(m).color,
        }
    }

    /// The material's name (an alloy's own name).
    pub fn name(&self, i: usize) -> String {
        let m = self.mat[i];
        match m {
            mat::ALLOY => self.alloys.get(self.aux[i]).name.clone(),
            mat::MOLTEN_ALLOY => format!("Molten {}", self.alloys.get(self.aux[i]).name.to_lowercase()),
            mat::OIL_VAPOUR => ["Gasoline vapour", "Kerosene vapour", "Diesel vapour"][(self.aux[i] as usize).min(2)].to_string(),
            mat::METAL_SALT if self.aux[i] & crate::solution::DRY != 0 => format!("{} (dry)", crate::solution::metal_salt_name(self.aux[i])),
            mat::METAL_SALT => crate::solution::metal_salt_name(self.aux[i]),
            mat::SO2 if self.aux[i] == 1 => "Sulfur trioxide".to_string(),
            mat::HYDROXIDE => crate::acid::hydroxide_name(self.aux[i]),
            mat::MELT => crate::ore::melt_name(self.aux[i]),
            mat::OXIDE => crate::ore::oxide_name(self.aux[i]),
            mat::ORE => crate::minerals::ore_name(self.aux[i]),
            mat::CRUSHED => crate::minerals::crushed_name(self.aux[i]),
            m if crate::volatile::is_volatile(m) => crate::volatile::name(m, self.aux[i]),
            m if crate::solution::is_solution(m) => crate::solution::name(m, self.aux[i], self.fuel[i], self.t[i]),
            _ => mat::get(m).name.to_string(),
        }
    }

    /// Melting/boiling (up) and freezing/condensing (down) for this cell.
    pub fn transitions(&self, i: usize) -> (Option<Transition>, Option<Transition>) {
        let m = self.mat[i];
        let x = mat::get(m);
        match m {
            mat::ALLOY => {
                let a = self.alloys.get(self.aux[i]);
                (Some(Transition { t: a.melt, to: mat::MOLTEN_ALLOY, latent: a.latent }), None)
            }
            mat::MOLTEN_ALLOY => {
                let a = self.alloys.get(self.aux[i]);
                // Its metal that boils first boils out of it (zinc out of
                // brass), taking its share's latent heat.
                let up = self.alloy_boils(i).map(|(k, t, f)| Transition { t, to: mat::metal_vapour(k), latent: mat::METAL_BOIL[k].1 * f });
                (up, Some(Transition { t: a.melt, to: mat::ALLOY, latent: a.latent }))
            }
            m if crate::solution::is_solution(m) => crate::solution::transitions(m, self.aux[i], self.fuel[i], self.pressure_at(i)),
            // A melt freezes back to what it was.
            mat::MELT => {
                let (t, latent) = crate::ore::melt_point(self.aux[i]);
                (x.up, Some(Transition { t, to: crate::ore::melt_frozen(self.aux[i]), latent }))
            }
            mat::OXIDE => {
                let t = crate::ore::oxide_melt(crate::solution::metal_of(self.aux[i]));
                (Some(Transition { t, to: mat::MELT, latent: 450e3 }), None)
            }
            mat::CRUSHED => (crate::minerals::crushed_up(self.aux[i]), None),
            m if crate::volatile::is_volatile(m) => crate::volatile::transitions(m, self.aux[i], self.pressure_at(i)),
            // Rock vapour from a melt condenses back to it.
            mat::ROCK_VAPOUR if self.aux[i] != 0 => (None, x.down.map(|d| Transition { to: mat::MELT, ..d })),
            mat::OIL_VAPOUR => {
                let g = (self.aux[i] as usize).min(2);
                let (t, to, molar) = [(400.0, mat::GASOLINE, 0.1), (500.0, mat::KEROSENE, 0.17), (600.0, mat::DIESEL, 0.2)][g];
                (None, Some(Transition { t: mat::boils_at(t, 300e3, molar, self.pressure_at(i)), to, latent: 300e3 }))
            }
            // CO₂: liquid only above its triple point (5.1 atm); below it,
            // dry ice turns straight to gas (and back).
            mat::CO2 => {
                let p = self.pressure_at(i);
                if p >= mat::CO2_TRIPLE_P {
                    (None, Some(Transition { t: co2_boils(p), to: mat::LIQUID_CO2, latent: 348e3 }))
                } else {
                    (None, Some(Transition { t: co2_sublimes(p), to: mat::DRY_ICE, latent: 571e3 }))
                }
            }
            mat::LIQUID_CO2 => {
                let p = self.pressure_at(i).max(mat::CO2_TRIPLE_P * 0.999);
                (Some(Transition { t: co2_boils(p).max(mat::CO2_TRIPLE_T), to: mat::CO2, latent: 348e3 }), x.down)
            }
            _ if x.up.is_some_and(|u| u.to == mat::CO2) => {
                // Dry ice (or its snow).
                let p = self.pressure_at(i);
                let up = if p >= mat::CO2_TRIPLE_P { Transition { t: mat::CO2_TRIPLE_T, to: mat::LIQUID_CO2, latent: 196e3 } } else { Transition { t: co2_sublimes(p), to: mat::CO2, latent: 571e3 } };
                (Some(up), x.down)
            }
            _ if x.molar > 0.0 => {
                // Boiling and condensing at the pressure here.
                let (mut up, mut down) = (x.up, x.down);
                let gas = |m: mat::Mat| mat::get(m).kind == mat::Kind::Gas;
                let p = self.pressure_at(i);
                if let Some(u) = up.as_mut()
                    && gas(u.to)
                {
                    u.t = mat::boils_at(u.t, u.latent, x.molar, p);
                }
                if let Some(d) = down.as_mut()
                    && x.kind == mat::Kind::Gas
                {
                    d.t = mat::boils_at(d.t, d.latent, x.molar, p);
                }
                (up, down)
            }
            _ => (x.up, x.down),
        }
    }

    /// Molten alloy at i: the metal in it that boils first (at the
    /// pressure here), where, and its share by mass.
    pub fn alloy_boils(&self, i: usize) -> Option<(usize, f32, f32)> {
        let p = self.pressure_at(i);
        let comp = &self.alloys.get(self.aux[i]).comp;
        (0..mat::NMETALS)
            .filter(|&k| comp[k] > 0)
            .map(|k| {
                let (t0, lv, molar) = mat::METAL_BOIL[k];
                (k, mat::boils_at(t0, lv, molar, p), comp[k] as f32 / crate::alloy::UNITS as f32)
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
    }

    /// The pressure (atm) at cell i: its gas's, if it holds gas (a vapour's
    /// own); for a liquid (or dry ice), that of the gas over its pool,
    /// shared through it (see `liquid_pressure`).
    pub fn pressure_at(&self, i: usize) -> f32 {
        if self.settings.atmosphere.is_vacuum() {
            // (No air step: open space is empty; a vapour's gas isn't kept.)
            return if self.gd[i] >= 0.0 { 1e-3 } else { self.lp.get(i).copied().unwrap_or(1e-3) };
        }
        let p = if self.gd[i] >= 0.0 { self.pr[i].max(0.0) } else { self.lp.get(i).copied().unwrap_or(1.0) };
        p * self.settings.pressure
    }

    /// Spread the pressure of the gas over each pool of liquid (and on dry
    /// ice) through it: each liquid cell takes the mean of what's around it
    /// (gas at its pressure, liquid at its own), swept down and back up the
    /// world, so a pool's depths feel its surface within a step or two.
    pub fn liquid_pressure(&mut self) {
        let n = self.mat.len();
        let vacuum = self.settings.atmosphere.is_vacuum();
        if self.lp.len() != n {
            self.lp = vec![if vacuum { 1e-3 } else { 1.0 }; n];
        }
        let lite = mat::lite();
        let feels = |m: mat::Mat| lite[m as usize].kind == mat::Kind::Liquid || (m != EMPTY && mat::get(m).up.is_some_and(|u| u.to == mat::CO2));
        let w = self.w;
        let sweep = |s: &mut World, i: usize| {
            let m = s.mat[i];
            if !feels(m) {
                return;
            }
            let (x, y) = (i % w, i / w);
            // A solid (dry ice) feels the lowest pressure round it: gas it
            // gave off inside itself, packed in a pocket, would crack it.
            let solid = lite[m as usize].kind != mat::Kind::Liquid;
            let (mut sum, mut c, mut low) = (0.0f32, 0.0f32, f32::MAX);
            for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                let Some(j) = s.nb(x, y, dx, dy) else { continue };
                if s.gd[j] >= 0.0 && mat::gas_open(s.mat[j]) {
                    let p = if vacuum { 1e-3 } else { s.pr[j].max(0.0) };
                    sum += p;
                    c += 1.0;
                    low = low.min(p);
                } else if feels(s.mat[j]) {
                    sum += s.lp[j];
                    c += 1.0;
                }
            }
            if c > 0.0 {
                s.lp[i] = if solid && low < f32::MAX { low } else { sum / c };
            }
        };
        // (Only the cells that feel it: most of the world doesn't.)
        let mut cells = std::mem::take(&mut self.lp_cells);
        cells.clear();
        let _ = n;
        cells.extend(self.awake_where(|i| {
            let m = self.mat[i];
            m != EMPTY && lite[m as usize].kind != mat::Kind::Empty && feels(m)
        }));
        for &i in &cells {
            sweep(self, i);
        }
        for &i in cells.iter().rev() {
            sweep(self, i);
        }
        self.lp_cells = cells;
    }

    /// Heat capacity of a cell's worth of gas at the ambient temperature
    /// and one atmosphere (J/K); 0 in vacuum. A cell holds `gd` times that.
    #[inline]
    pub fn gas_capacity(&self) -> f32 {
        let g = self.settings.atmosphere.gas();
        g.rho * VOL * g.cp * self.gas_factor()
    }

    /// Cells' worth of real gas (at one atmosphere) one shown gas cell
    /// stands for: more at a higher ambient pressure, its gas denser.
    #[inline]
    pub fn gas_factor(&self) -> f32 {
        GAS_PER_HEAT_SPEED * self.settings.heat_speed.max(1.0) * self.settings.pressure
    }

    /// Are gases flows here: shares of the air (not cells of their own)?
    /// Not in a vacuum, with no air to carry them.
    #[inline]
    pub fn gas_flows(&self) -> bool {
        self.settings.gas_flow && !self.settings.atmosphere.is_vacuum()
    }

    /// Gases to flows (`on`) or to particles. Particles: the gases in the
    /// air go, plain atmosphere in their place. Flows: cells of the air's
    /// gases fold into the air where they are, as they would be made.
    pub fn set_gas_flow(&mut self, on: bool) {
        if self.settings.gas_flow == on {
            return;
        }
        self.settings.gas_flow = on;
        self.wake_all();
        if !on {
            let amb_o2 = self.settings.atmosphere.gas().o2;
            for i in self.sp.odd_cells() {
                self.o2[i] = amb_o2;
                self.soot[i] = 0.0;
            }
            self.sp.reset(self.mat.len(), ambient_mix(self.settings.atmosphere));
        }
    }

    /// The gas takes part in heat exchange.
    #[inline]
    pub fn gas_active(&self) -> bool {
        self.settings.gas_heat && !self.settings.atmosphere.is_vacuum()
    }

    /// The pull of gravity at a cell (unit vector, or zero).
    pub fn gravity_at(&self, x: usize, y: usize) -> (f32, f32) {
        match self.settings.gravity {
            Gravity::Vertical => (0.0, 1.0),
            Gravity::Off => (0.0, 0.0),
            Gravity::Radial => {
                let (dx, dy) = (self.w as f32 * 0.5 - x as f32 - 0.5, self.h as f32 * 0.5 - y as f32 - 0.5);
                let l = (dx * dx + dy * dy).sqrt();
                if l < 0.5 { (0.0, 0.0) } else { (dx / l, dy / l) }
            }
        }
    }

    /// Swap two cells' contents (material and the gas around it travel
    /// together, so a falling stone pushes the air up out of its way).
    #[inline]
    pub fn swap_cells(&mut self, a: usize, b: usize) {
        self.mark(a);
        self.mark(b);
        self.mat.swap(a, b);
        self.t.swap(a, b);
        self.latent.swap(a, b);
        self.fuel.swap(a, b);
        self.aux.swap(a, b);
        self.shade.swap(a, b);
        if !self.fl.is_empty() {
            self.fl.swap(a, b);
        }
        if self.slice != 0 {
            // (A layer's cells move through the air; it stays.)
            return;
        }
        self.gt.swap(a, b);
        self.o2.swap(a, b);
        self.sp.swap(a, b);
        self.soot.swap(a, b);
        self.gd.swap(a, b);
        self.pr.swap(a, b);
    }

    /// The gas in cell i pushed into the open cells beside it (mixed with
    /// theirs by amount), as something comes to fill i.
    pub fn displace_gas(&mut self, i: usize) {
        self.mark(i);
        if self.slice != 0 {
            return;
        }
        let g = self.gd[i];
        if g <= 0.0 {
            return;
        }
        let t = self.t_gas_or_vapour(i).max(1.0);
        let (x, y) = (i % self.w, i / self.w);
        let mut to = [0usize; 4];
        let mut n = 0;
        for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            if let Some(j) = self.nb(x, y, dx, dy)
                && self.body[j] == 0
                && self.gd[j] >= 0.0
                && mat::gas_open(self.mat[j])
            {
                to[n] = j;
                n += 1;
            }
        }
        let share = g / n.max(1) as f32;
        let (o2i, spi) = (self.o2[i], self.sp.mix(i));
        for &j in &to[..n] {
            let gj = self.gd[j];
            let tj = self.t_gas_or_vapour(j).max(1.0);
            let ng = gj + share;
            // (Its gases mixed into theirs, by amount.)
            let (kj, ki) = (gj / ng, share / ng);
            self.o2[j] = self.o2[j] * kj + o2i * ki;
            for k in 0..crate::gases::NS {
                let v = self.sp.get(j, k) * kj + spi[k] * ki;
                self.sp.set(j, k, v);
            }
            let nt = if self.settings.gas_heat { (gj * tj + share * t) / ng } else { tj };
            if mat::get(self.mat[j]).kind == Kind::Gas {
                self.t[j] = nt;
            } else {
                self.gt[j] = nt;
                if self.mat[j] == EMPTY {
                    self.t[j] = nt;
                }
            }
            self.gd[j] = ng;
            self.pr[j] = ng * nt / self.settings.ambient;
        }
        self.gd[i] = 0.0;
    }

    /// Matter carried from cell a to cell b (open: empty or a gas) some
    /// way off: a pump's. The gas stays put: b's is pushed aside into the
    /// cells beside it, and a fills from the gas about it. (Swapped whole,
    /// a pump feeding a cylinder took a cell of its hot squeezed charge
    /// back to the pump's inlet with every drop: the air there came to
    /// 140 °C, and the charge leaked away.)
    pub fn carry(&mut self, a: usize, b: usize) {
        self.mark(a);
        self.displace_gas(b);
        self.mat.swap(a, b);
        self.t.swap(a, b);
        self.latent.swap(a, b);
        self.fuel.swap(a, b);
        self.aux.swap(a, b);
        self.shade.swap(a, b);
        if self.slice != 0 {
            return;
        }
        // b is shut now (no gas of its own); a is open, and given gas
        // from about it by the air step.
        if !mat::gas_open(self.mat[b]) {
            self.gd[b] = -1.0;
        }
        if mat::gas_open(self.mat[a]) {
            self.gd[a] = -1.0;
            self.gt[a] = self.settings.ambient;
            let (x, y) = (a % self.w, a / self.w);
            let (mut s, mut n) = (0.0, 0.0);
            for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                if let Some(j) = self.nb(x, y, dx, dy)
                    && self.gd[j] >= 0.0
                    && mat::gas_open(self.mat[j])
                {
                    s += self.t_gas_or_vapour(j);
                    n += 1.0;
                    if n == 1.0 {
                        self.o2[a] = self.o2[j];
                        self.sp.copy(j, a);
                    }
                }
            }
            if n > 0.0 {
                self.gt[a] = s / n;
            }
            if self.mat[a] == EMPTY {
                self.t[a] = self.gt[a];
            }
        }
    }

    /// Put material `m` at cell i at temperature `temp`.
    pub fn set(&mut self, i: usize, m: Mat, temp: f32) {
        self.set_aux(i, m, temp, 0);
    }

    pub fn set_aux(&mut self, i: usize, m: Mat, temp: f32, aux: u16) {
        self.mark(i);
        self.sensors_at = None;
        self.body[i] = 0;
        self.mat[i] = m;
        self.t[i] = temp;
        self.latent[i] = 0.0;
        self.fuel[i] = 1.0;
        self.aux[i] = aux;
        if let Some(f) = self.fl.get_mut(i) {
            *f = [0.0; 4];
        }
        if let Some(p) = self.fp.get_mut(i) {
            *p = f32::NAN;
        }
        if self.slice != 0 {
            // (A layer: the air's the world's.)
            if m != EMPTY && !mat::gas_open(m) {
                self.u[i] = 0.0;
                self.v[i] = 0.0;
            }
        } else if m == EMPTY {
            self.gt[i] = if self.gas_active() { temp } else { self.settings.ambient };
        } else if !mat::gas_open(m) {
            self.u[i] = 0.0;
            self.v[i] = 0.0;
        }
    }

    /// Empty a cell (the gas around flows in).
    pub fn clear_cell(&mut self, i: usize) {
        self.mark(i);
        self.body[i] = 0;
        self.mat[i] = EMPTY;
        self.latent[i] = 0.0;
        self.fuel[i] = 1.0;
        self.aux[i] = 0;
    }

    /// Paint one cell (of the layer being edited).
    pub fn paint_cell(&mut self, i: usize, b: &Brush) {
        self.mark(i);
        self.sensors_at = None;
        if self.edit > 0 && self.slice == 0 {
            // A layer: painted as the world is, its cells in the world's
            // place (not over a moving object).
            let k = self.edit;
            self.swap_slice(k);
            if self.body[i] == 0 {
                self.paint_cell(i, b);
            }
            self.swap_slice(k);
            self.layers[k as usize - 1].rev = self.layers[k as usize - 1].rev.wrapping_add(1);
            return;
        }
        let m = b.mat;
        if m == EMPTY {
            if self.mat[i] != EMPTY {
                self.clear_cell(i);
            }
            return;
        }
        if self.mat[i] == m && self.aux[i] == b.aux {
            return;
        }
        if !(self.mat[i] == EMPTY || b.replace) {
            return;
        }
        if b.patchy && matches!(mat::get(m).kind, Kind::Powder | Kind::Liquid | Kind::Gas) && self.rng.chance(0.25) {
            return;
        }
        let temp = b.temp.unwrap_or_else(|| mat::paint_temperature(m, self.settings.ambient));
        let mut aux = b.aux;
        if m == mat::ORE {
            // Which of the minerals picked this cell is, and its speckle.
            let k = crate::minerals::pick(b.ore, self.rng.f32());
            let sp = (self.rng.f32() * 64.0) as u16;
            aux = crate::minerals::ore_aux(k, crate::minerals::grade_of(b.aux), sp);
            if self.mat[i] == mat::ORE && crate::minerals::grade_of(self.aux[i]) == crate::minerals::grade_of(aux) && b.ore >> crate::minerals::mineral_of(self.aux[i]) & 1 == 1 {
                return;
            }
        }
        self.set_aux(i, m, temp, aux);
        self.fuel[i] = b.fuel;
    }

    /// The crush tool over a brush area: solids crushed (ore to its
    /// mineral's grains and gravel), or, `press`, powders pressed back to
    /// solid; a few cells a step, nearest the middle soonest.
    pub fn crush_pen(&mut self, cx: f32, cy: f32, pen: Pen, press: bool, dt: f32) {
        if self.edit > 0 {
            return;
        }
        let mut cells = Vec::new();
        self.stamp(cx, cy, pen, |i, f| cells.push((i, f)));
        for (i, f) in cells {
            if self.mat[i] == EMPTY || !self.rng.chance((6.0 * f.max(0.3) * dt).min(1.0)) {
                continue;
            }
            let done = if press { crate::minerals::press(self, i) } else { crate::minerals::crush(self, i) };
            if done {
                self.mark(i);
            }
        }
    }

    /// Cells covered by a brush at (cx, cy), and how near its middle.
    pub fn stamp(&self, cx: f32, cy: f32, pen: Pen, mut f: impl FnMut(usize, f32)) {
        let (rx, ry) = (pen.rx.max(0.5), pen.ry.max(0.5));
        let (x0, x1) = ((cx - rx).floor().max(0.0) as usize, ((cx + rx).ceil().max(0.0) as usize).min(self.w));
        let (y0, y1) = ((cy - ry).floor().max(0.0) as usize, ((cy + ry).ceil().max(0.0) as usize).min(self.h));
        for y in y0..y1 {
            for x in x0..x1 {
                let (dx, dy) = (x as f32 + 0.5 - cx, y as f32 + 0.5 - cy);
                if let Some(k) = pen.tip.inside(dx, dy, rx, ry) {
                    f(y * self.w + x, k);
                }
            }
        }
    }

    pub fn paint(&mut self, cx: f32, cy: f32, r: f32, square: bool, b: &Brush) {
        self.paint_pen(cx, cy, Pen::of(r, square), b);
    }

    pub fn paint_pen(&mut self, cx: f32, cy: f32, pen: Pen, b: &Brush) {
        let mut cells = Vec::new();
        self.stamp(cx, cy, pen, |i, _| cells.push(i));
        for i in cells {
            self.paint_cell(i, b);
        }
    }

    /// Paint along a line (a brush dragged from a to b).
    pub fn paint_line(&mut self, a: (f32, f32), b: (f32, f32), r: f32, square: bool, brush: &Brush) {
        self.paint_line_pen(a, b, Pen::of(r, square), brush);
    }

    pub fn paint_line_pen(&mut self, a: (f32, f32), b: (f32, f32), pen: Pen, brush: &Brush) {
        let len = ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt();
        let n = (len / (pen.rx.min(pen.ry) * 0.5).max(0.5)).ceil().max(1.0) as usize;
        for s in 0..=n {
            let f = s as f32 / n as f32;
            self.paint_pen(a.0 + (b.0 - a.0) * f, a.1 + (b.1 - a.1) * f, pen, brush);
        }
    }

    /// Fill a rectangle between two corners (cells, inclusive).
    pub fn paint_rect(&mut self, a: (f32, f32), b: (f32, f32), brush: &Brush) {
        let (x0, x1) = (a.0.min(b.0).max(0.0) as usize, (a.0.max(b.0).max(0.0) as usize).min(self.w - 1));
        let (y0, y1) = (a.1.min(b.1).max(0.0) as usize, (a.1.max(b.1).max(0.0) as usize).min(self.h - 1));
        for y in y0..=y1 {
            for x in x0..=x1 {
                let i = self.idx(x, y);
                self.paint_cell(i, brush);
            }
        }
    }

    /// Flood fill: the connected region of whatever is at (x, y) becomes
    /// the brush's material.
    pub fn fill(&mut self, x: usize, y: usize, brush: &Brush) {
        if x >= self.w || y >= self.h {
            return;
        }
        let start = self.idx(x, y);
        let target = self.mat_on(self.edit, start);
        if target == brush.mat {
            return;
        }
        let b = Brush { replace: true, patchy: false, ..*brush };
        let mut seen = vec![false; self.mat.len()];
        let mut stack = vec![start];
        seen[start] = true;
        while let Some(i) = stack.pop() {
            self.paint_cell(i, &b);
            let (cx, cy) = (i % self.w, i / self.w);
            for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                if let Some(j) = self.nb(cx, cy, dx, dy)
                    && !seen[j]
                    && self.mat_on(self.edit, j) == target
                {
                    seen[j] = true;
                    stack.push(j);
                }
            }
        }
    }

    /// Heat (rate > 0) or cool a brush area, by `rate` K/s at its centre.
    pub fn heat_brush(&mut self, cx: f32, cy: f32, r: f32, square: bool, rate: f32, dt: f32) {
        self.heat_pen(cx, cy, Pen::of(r, square), rate, dt);
    }

    pub fn heat_pen(&mut self, cx: f32, cy: f32, pen: Pen, rate: f32, dt: f32) {
        if self.edit > 0 {
            return;
        }
        let square = pen.tip == Tip::Square;
        let mut cells = Vec::new();
        self.stamp(cx, cy, pen, |i, f| cells.push((i, f)));
        let gas = self.gas_active();
        for (i, f) in cells {
            let dk = rate * if square { 1.0 } else { f } * dt;
            if self.mat[i] == EMPTY {
                if gas {
                    self.mark(i);
                    self.set_gt(i, (self.gt[i] + dk).clamp(1.0, T_MAX));
                }
            } else if mat::get(self.mat[i]).device.is_none() {
                self.mark(i);
                self.t[i] = (self.t[i] + dk).clamp(1.0, T_MAX);
            }
        }
    }

    /// Pump gas into a brush area (rate > 0: atm a second at its centre) or
    /// out of it (down to a near vacuum): of the open cells' gas, the
    /// atmosphere's or a vapour's. In the open it spreads off as a pressure
    /// wave; in a closed vessel it stays.
    pub fn pressure_pen(&mut self, cx: f32, cy: f32, pen: Pen, rate: f32, dt: f32) {
        if self.edit > 0 || !self.gas_active() {
            return;
        }
        let square = pen.tip == Tip::Square;
        let mut cells = Vec::new();
        self.stamp(cx, cy, pen, |i, f| cells.push((i, f)));
        let amb = self.settings.ambient;
        for (i, f) in cells {
            if self.gd[i] < 0.0 {
                continue;
            }
            let t = self.t_gas_or_vapour(i).max(1.0);
            let dp = rate * if square { 1.0 } else { f } * dt;
            // P = gd·T/T_ambient.
            let p0 = self.gd[i] * t / amb;
            let p = (p0 + dp).clamp(1e-3, 2000.0);
            let m = self.mat[i];
            let in_gt = m == EMPTY || (mat::lite()[m as usize].open && mat::get(m).kind != Kind::Gas);
            if p > p0 && in_gt && self.settings.gas_heat {
                // Pumped in at the room's temperature (gas let in at the
                // cell's own, where it had cooled spreading out, came in
                // colder each time, down to a few kelvin): p − p0 of it,
                // cells' worth at ambient, mixed with what's there.
                let (g0, add) = (self.gd[i].max(0.0), p - p0);
                let tn = ((g0 * t + add * amb) / (g0 + add)).max(1.0);
                self.gd[i] = g0 + add;
                self.set_gt(i, tn);
            } else {
                self.gd[i] = p * amb / t;
            }
            self.pr[i] = p;
            self.mark(i);
        }
    }

    /// Empty everything (keeps the settings), gas back to the atmosphere.
    pub fn clear(&mut self) {
        self.wake_all();
        let gas = self.settings.atmosphere.gas();
        let amb = self.settings.ambient;
        self.mat.fill(EMPTY);
        self.t.fill(amb);
        self.latent.fill(0.0);
        self.fuel.fill(1.0);
        self.aux.fill(0);
        self.power.fill(0.0);
        self.gt.fill(amb);
        self.o2.fill(gas.o2);
        self.sp.reset(self.mat.len(), ambient_mix(self.settings.atmosphere));
        self.soot.fill(0.0);
        self.u.fill(0.0);
        self.v.fill(0.0);
        self.airb.still();
        self.time = 0.0;
        self.lost = 0;
        self.drained = 0;
        self.energy_out = 0.0;
        self.body.fill(0);
        self.bodies = Default::default();
        self.links.clear();
        self.switched.clear();
        for l in self.layers.iter_mut() {
            l.set_cells(&[], amb);
        }
        self.reset_gas();
    }

    /// Vapour at cell i has condensed: its gas is gone, and so is the
    /// extra it was born with (VAPOUR_GAS cells' worth: it had spread into
    /// the gas around), taken back from its neighbours. Boiling in a closed
    /// vessel raises the pressure; condensing there lowers it again.
    pub fn vapour_condensed(&mut self, i: usize) {
        self.mark(i);
        if self.slice != 0 {
            return;
        }
        let p = self.pr[i].max(0.0);
        self.gd[i] = -1.0;
        let (x, y) = (i % self.w, i / self.w);
        let amb = self.settings.ambient;
        let mut nb = [0usize; 8];
        let mut n = 0;
        for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (-1, 1), (1, -1), (-1, -1)] {
            if let Some(j) = self.nb(x, y, dx, dy)
                && self.gd[j] > 0.0
                && crate::mat::gas_open(self.mat[j])
            {
                nb[n] = j;
                n += 1;
            }
        }
        if n == 0 {
            return;
        }
        let share = (VAPOUR_GAS - 1.0) * p / n as f32;
        for &j in &nb[..n] {
            let t = self.t_gas_or_vapour(j).max(1.0);
            let take = (share * amb / t).min(0.7 * self.gd[j]);
            self.pr[j] *= 1.0 - take / self.gd[j];
            self.gd[j] -= take;
        }
    }

    /// The cell held gas at the last air step.
    pub fn open_mask_at(&self, i: usize) -> bool {
        self.open_mask.get(i).copied().unwrap_or(false)
    }

    /// How much gas cell i holds, for its heat capacity and oxygen
    /// (cells' worth; kept from 0 so a thin cell stays stable).
    #[inline]
    pub fn gas_amount(&self, i: usize) -> f32 {
        self.gd[i].clamp(0.05, 50.0)
    }

    /// The gas everywhere back to one atmosphere (its amount worked out
    /// again from its temperature).
    pub fn reset_gas(&mut self) {
        self.wake_all();
        self.open_mask.clear();
        self.air_awake.clear();
        self.pr.fill(1.0);
        self.sealed.fill(false);
        for i in 0..self.gd.len() {
            let t = self.t_gas_or_vapour(i).max(1.0);
            self.gd[i] = self.settings.ambient / t;
        }
    }

    /// The gas everywhere back to the atmosphere's pressure and still (its
    /// temperature kept: hot gas is left thinner, cold gas denser), sealed
    /// spaces included.
    pub fn calm_gas(&mut self) {
        self.u.fill(0.0);
        self.v.fill(0.0);
        self.airb.still();
        self.reset_gas();
    }

    /// A new atmosphere: the gas is replaced everywhere at the ambient
    /// temperature.
    pub fn set_atmosphere(&mut self, a: Atmosphere) {
        self.wake_all();
        self.settings.atmosphere = a;
        let gas = a.gas();
        self.o2.fill(gas.o2);
        self.sp.reset(self.mat.len(), ambient_mix(a));
        self.gt.fill(self.settings.ambient);
        self.soot.fill(0.0);
        self.u.fill(0.0);
        self.v.fill(0.0);
        self.airb.still();
        self.reset_gas();
    }

    /// Heat held by the materials (J, from 0 K, plus stored latent heat).
    pub fn matter_energy(&self) -> f64 {
        let mut e = 0.0f64;
        for i in 0..self.mat.len() {
            if self.mat[i] != EMPTY {
                e += (self.cap(i) * self.t[i]) as f64 + self.latent[i] as f64;
            }
        }
        e
    }

    pub fn gas_energy(&self) -> f64 {
        if !self.gas_active() {
            return 0.0;
        }
        let c = self.gas_capacity() as f64;
        (0..self.mat.len()).filter(|&i| self.mat[i] == EMPTY).map(|i| c * self.gt[i] as f64).sum()
    }

    /// Cells of m. For the air's gases (see `gases`), carried as shares
    /// of the air, cells' worth (the room it would take at an atmosphere,
    /// at its temperature; of oxygen and nitrogen, more than the air
    /// holds); sulfur dioxide counting the trioxide.
    pub fn count(&self, m: Mat) -> usize {
        let cells = self.mat.iter().filter(|&&x| x == m).count();
        if !crate::gases::carried(m) || !self.gas_flows() {
            return cells;
        }
        let a = crate::gases::made_volume(self, m);
        cells + a.round() as usize
    }

    /// One frame: things move by `dt` seconds; heat, burning and phase
    /// changes by `dt × heat_speed`.
    pub fn step(&mut self, dt: f32) {
        self.frame = self.frame.wrapping_add(1).max(1);
        // The layers with anything on them (the rest are left out).
        for l in self.layers.iter_mut() {
            l.used = l.mat.iter().any(|&m| m != EMPTY) as usize;
        }
        let live: Vec<u8> = (1..=self.layers.len() as u8).filter(|&k| self.layers[k as usize - 1].used > 0).collect();
        self.roll();
        self.each_layer(&live, |w| w.roll());
        crate::signals::begin(self);
        crate::liquid::step(self, dt);
        self.each_layer(&live, |w| crate::liquid::step(w, dt));
        crate::motion::step(self);
        self.each_layer(&live, crate::motion::step);
        crate::bodies::step(self, dt);
        let dh = dt * self.settings.heat_speed;
        crate::devices::step(self, dt, dh);
        self.each_layer(&live, |w| crate::devices::step(w, dt, dh));
        crate::layers::ports(self);
        // The air's work sent off to the GPU; heat, fire, chemistry and
        // phases meanwhile (on the gas as it was gathered: what they change
        // of it is kept by the hand-back), then the air handed back.
        crate::electro::trace(self, &live);
        // Cells of the air's gases made since: into the air.
        crate::gases::fold(self);
        let air = crate::air::begin(self, dt);
        let thermal = |w: &mut World| {
            crate::heat::conduct(w, dh);
            if w.settings.radiation {
                crate::heat::radiate(w, dh);
            }
            crate::fire::step(w, dh);
            crate::chem::step(w, dh);
            crate::electro::step(w, dh);
            crate::heat::phases(w);
            crate::gases::condense(w);
        };
        thermal(self);
        self.each_layer(&live, thermal);
        crate::layers::couple(self, &live, dh);
        crate::layers::vent(self, &live);
        if let Some(p) = air {
            crate::air::finish(self, p);
        }
        crate::layers::turbines(self, &live);
        crate::devices::hold(self);
        self.each_layer(&live, crate::devices::hold);
        for &k in &live {
            let l = &mut self.layers[k as usize - 1];
            if l.act.awake.iter().any(|&a| a) {
                l.rev = l.rev.wrapping_add(1);
            }
        }
        self.time += dh as f64;
    }

    /// Run f on each of these layers, its cells in the world's place.
    pub fn each_layer(&mut self, live: &[u8], mut f: impl FnMut(&mut World)) {
        for &k in live {
            self.swap_slice(k);
            f(self);
            self.swap_slice(k);
        }
    }
}

#[cfg(test)]
mod tile_tests {
    use super::*;
    #[test]
    fn tile_by_multiply_matches_divide() {
        for &(w, h) in &[(1usize, 1usize), (7, 5), (33, 65), (960, 544), (1920, 1088), (4097, 3001)] {
            let a = Activity::new(w, h);
            for i in (0..w * h).step_by(((w * h) / 20000).max(1)).chain([w * h - 1]) {
                assert_eq!(a.tile(i), (i / w / TILE) * a.tw + (i % w) / TILE, "w {w} i {i}");
            }
        }
    }
}
