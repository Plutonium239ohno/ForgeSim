//! The world: a grid of cells, its settings (gravity, edges, atmosphere,
//! ambient temperature) and the step that runs everything.

use crate::mat::{self, Kind, Mat, EMPTY};
use crate::rng::Rng;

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
}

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
        }
    }
}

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
    /// Per-cell colour variation.
    pub shade: Vec<u8>,
    /// Frame a cell last moved (so it moves once per frame).
    pub moved: Vec<u32>,
    // ---- The gas (in every cell; used where the cell is empty) ----
    /// Gas temperature (K).
    pub gt: Vec<f32>,
    /// Oxygen, by volume.
    pub o2: Vec<f32>,
    /// Smoke (soot), 0..1.
    pub soot: Vec<f32>,
    /// Gas velocity (cells/s).
    pub u: Vec<f32>,
    pub v: Vec<f32>,
    pub p: Vec<f32>,
    pub(crate) scratch: Vec<f32>,
    pub(crate) scratch2: Vec<f32>,
    pub(crate) scratch3: Vec<f32>,
    pub(crate) div: Vec<f32>,
    pub(crate) de: Vec<f32>,
    pub(crate) open_mask: Vec<bool>,
    pub(crate) nb_buf: Vec<[u32; 4]>,
    pub settings: Settings,
    pub rng: Rng,
    pub frame: u32,
    /// Heat-time simulated (s).
    pub time: f64,
    /// Cells lost through open edges.
    pub lost: u64,
    /// Energy that left the world (J): radiation out, gas out of open edges.
    pub energy_out: f64,
}

impl World {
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
            shade,
            moved: vec![0; n],
            gt: vec![settings.ambient; n],
            o2: vec![gas.o2; n],
            soot: vec![0.0; n],
            u: vec![0.0; n],
            v: vec![0.0; n],
            p: vec![0.0; n],
            scratch: vec![0.0; n],
            scratch2: vec![0.0; n],
            scratch3: vec![0.0; n],
            div: vec![0.0; n],
            de: vec![0.0; n],
            open_mask: vec![true; n],
            nb_buf: Vec::new(),
            settings,
            rng,
            frame: 1,
            time: 0.0,
            lost: 0,
            energy_out: 0.0,
        }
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

    /// Air (or whatever gas) can pass through this cell.
    #[inline]
    pub fn open(&self, i: usize) -> bool {
        matches!(self.kind(i), Kind::Empty | Kind::Gas)
    }

    /// Temperature at a cell: the material's, or the gas's where empty.
    #[inline]
    pub fn temp(&self, i: usize) -> f32 {
        if self.mat[i] == EMPTY { self.gt[i] } else { self.t[i] }
    }

    /// Heat capacity of the gas in one cell (J/K); 0 in vacuum.
    #[inline]
    pub fn gas_capacity(&self) -> f32 {
        let g = self.settings.atmosphere.gas();
        g.rho * 1e-6 * g.cp * self.gas_factor()
    }

    /// Cells' worth of real gas one shown gas cell stands for.
    #[inline]
    pub fn gas_factor(&self) -> f32 {
        GAS_PER_HEAT_SPEED * self.settings.heat_speed.max(1.0)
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

    /// Put material `m` at cell i at temperature `temp`.
    pub fn set(&mut self, i: usize, m: Mat, temp: f32) {
        self.mat[i] = m;
        self.t[i] = temp;
        self.latent[i] = 0.0;
        self.fuel[i] = 1.0;
        if m == EMPTY {
            self.gt[i] = if self.gas_active() { temp } else { self.settings.ambient };
        } else if !mat::get(m).kind.eq(&Kind::Gas) {
            self.u[i] = 0.0;
            self.v[i] = 0.0;
        }
    }

    /// Empty a cell (the gas around flows in).
    pub fn clear_cell(&mut self, i: usize) {
        let around = self.settings.ambient;
        self.mat[i] = EMPTY;
        self.latent[i] = 0.0;
        self.fuel[i] = 1.0;
        let _ = around;
    }

    /// Paint a disc of material (only into empty cells unless `replace`).
    pub fn paint(&mut self, cx: f32, cy: f32, r: f32, m: Mat, replace: bool) {
        let temp = mat::paint_temperature(m, self.settings.ambient);
        let r2 = r * r;
        let (x0, x1) = ((cx - r).floor().max(0.0) as usize, ((cx + r).ceil() as usize).min(self.w));
        let (y0, y1) = ((cy - r).floor().max(0.0) as usize, ((cy + r).ceil() as usize).min(self.h));
        for y in y0..y1 {
            for x in x0..x1 {
                let (dx, dy) = (x as f32 + 0.5 - cx, y as f32 + 0.5 - cy);
                if dx * dx + dy * dy > r2 {
                    continue;
                }
                let i = self.idx(x, y);
                if m == EMPTY {
                    if self.mat[i] != EMPTY {
                        self.clear_cell(i);
                    }
                } else if self.mat[i] == EMPTY || (replace && self.mat[i] != m) {
                    // Powders and liquids go in a little patchy, like poured.
                    let k = mat::get(m).kind;
                    if matches!(k, Kind::Powder | Kind::Liquid | Kind::Gas) && !replace && self.rng.chance(0.25) {
                        continue;
                    }
                    self.set(i, m, temp);
                }
            }
        }
    }

    /// Heat (dt > 0) or cool a disc, by `rate` K/s at its centre.
    pub fn heat_brush(&mut self, cx: f32, cy: f32, r: f32, rate: f32, dt: f32) {
        let r2 = r * r;
        let (x0, x1) = ((cx - r).floor().max(0.0) as usize, ((cx + r).ceil() as usize).min(self.w));
        let (y0, y1) = ((cy - r).floor().max(0.0) as usize, ((cy + r).ceil() as usize).min(self.h));
        for y in y0..y1 {
            for x in x0..x1 {
                let (dx, dy) = (x as f32 + 0.5 - cx, y as f32 + 0.5 - cy);
                let d2 = dx * dx + dy * dy;
                if d2 > r2 {
                    continue;
                }
                let f = 1.0 - d2 / r2;
                let i = self.idx(x, y);
                let dt_k = rate * f * dt;
                if self.mat[i] == EMPTY {
                    if self.gas_active() {
                        self.gt[i] = (self.gt[i] + dt_k).clamp(1.0, 6000.0);
                    }
                } else {
                    self.t[i] = (self.t[i] + dt_k).clamp(1.0, 6000.0);
                }
            }
        }
    }

    /// Empty everything (keeps the settings), gas back to the atmosphere.
    pub fn clear(&mut self) {
        let gas = self.settings.atmosphere.gas();
        let amb = self.settings.ambient;
        for i in 0..self.mat.len() {
            self.mat[i] = EMPTY;
            self.t[i] = amb;
            self.latent[i] = 0.0;
            self.fuel[i] = 1.0;
            self.gt[i] = amb;
            self.o2[i] = gas.o2;
            self.soot[i] = 0.0;
            self.u[i] = 0.0;
            self.v[i] = 0.0;
            self.p[i] = 0.0;
        }
        self.time = 0.0;
        self.lost = 0;
        self.energy_out = 0.0;
    }

    /// A new atmosphere: the gas is replaced everywhere at the ambient
    /// temperature.
    pub fn set_atmosphere(&mut self, a: Atmosphere) {
        self.settings.atmosphere = a;
        let gas = a.gas();
        for i in 0..self.mat.len() {
            self.o2[i] = gas.o2;
            self.gt[i] = self.settings.ambient;
            self.soot[i] = 0.0;
            self.u[i] = 0.0;
            self.v[i] = 0.0;
        }
    }

    /// Heat held by the materials (J, from 0 K, plus stored latent heat).
    pub fn matter_energy(&self) -> f64 {
        let mut e = 0.0f64;
        for i in 0..self.mat.len() {
            if self.mat[i] != EMPTY {
                e += (mat::capacity(self.mat[i]) * self.t[i]) as f64 + self.latent[i] as f64;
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

    pub fn count(&self, m: Mat) -> usize {
        self.mat.iter().filter(|&&x| x == m).count()
    }

    /// One frame: things move by `dt` seconds; heat, burning and phase
    /// changes by `dt × heat_speed`.
    pub fn step(&mut self, dt: f32) {
        self.frame = self.frame.wrapping_add(1).max(1);
        crate::motion::step(self);
        let dh = dt * self.settings.heat_speed;
        if self.gas_active() || !self.settings.atmosphere.is_vacuum() {
            crate::air::step(self, dt);
        }
        crate::heat::conduct(self, dh);
        if self.settings.radiation {
            crate::heat::radiate(self, dh);
        }
        crate::fire::step(self, dh);
        crate::heat::phases(self);
        self.time += dh as f64;
    }
}
