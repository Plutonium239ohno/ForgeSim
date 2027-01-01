//! The interface: a narrow icon column on the right (tools and material
//! categories; a category opens a list to pick from), a one-line status at
//! the top left, and a settings menu on Esc for everything else.

use crate::render::View;
use forge_sim::alloy::{self, Alloy};
use forge_sim::mat::{self, Group, Mat, EMPTY};
use forge_sim::scenes;
use forge_sim::world::{Atmosphere, Edges, Gravity, P_RANGE, Pen, SOUND_RANGE, Tip, World};
use macroquad::prelude::*;
use sim_core::gui::{Gui, col};
use std::f32::consts::{PI, TAU};
use std::path::PathBuf;

/// Width of the icon column.
pub const PANEL_W: f32 = 44.0;
const BTN: f32 = 32.0;
const FLY_W: f32 = 176.0;
const ROW: f32 = 20.0;
const FS: f32 = 13.0;
const FS_S: f32 = 11.0;
const GAP: f32 = 3.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Paint,
    Erase,
    Heat,
    Cool,
    /// Pumping gas in (left) and out (right).
    Pressure,
    /// Crushing solids to powder (left), pressing powders solid (right).
    Crush,
    /// Putting in (and taking out) axles.
    Axle,
    /// Virtual wires from sensors to devices.
    Wire,
}

/// What the mechanics tool's click does (Tab changes it).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mech {
    /// Pick things up (a fixed piece starts moving) and put them down.
    Move,
    Axle,
    Motor,
    /// Drag along the line a piston should slide on.
    Slide,
}

impl Mech {
    pub const ALL: [Mech; 4] = [Mech::Move, Mech::Axle, Mech::Motor, Mech::Slide];
    pub fn name(self) -> &'static str {
        match self {
            Mech::Move => "Move",
            Mech::Axle => "Axle",
            Mech::Motor => "Motor",
            Mech::Slide => "Slide",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tab {
    World,
    Scenes,
    Saves,
    Drawing,
    Display,
    Keys,
}

const TABS: [(Tab, &str); 6] = [(Tab::World, "World"), (Tab::Scenes, "Scenes"), (Tab::Saves, "Saves"), (Tab::Drawing, "Drawing"), (Tab::Display, "Display"), (Tab::Keys, "Keys")];

pub struct App {
    /// Brush shape (Tab).
    pub tip: Tip,
    /// Picking a region (S, or Ctrl+C / X with nothing picked).
    pub select: bool,
    pub mode: Mode,
    pub mech: Mech,
    /// Brush radii (cells), across and up/down.
    pub brush: f32,
    pub brush_y: f32,
    /// What the right mouse button puts down (EMPTY: erases).
    pub right: Mat,
    pub material: Mat,
    /// The category whose list is open.
    pub open: Option<usize>,
    /// Paint metals molten.
    pub molten: bool,
    /// Paint metals as vapour.
    pub vapour: bool,
    /// Paint solids as their powders.
    pub powdered: bool,
    /// The alloy to paint (picked from the list, or picked up).
    pub alloy: Alloy,
    pub replace: bool,
    pub heater_t: f32,
    /// A heat sensor comes on above this (K).
    pub sensor_t: f32,
    pub filter_t: f32,
    /// Pressure and flow sensors' settings (atm, cm/s).
    pub press_set: f32,
    pub flow_set: f32,
    /// A clock's period (s).
    pub clock_s: f32,
    /// How strong a painted solution is (of saturated, at room temperature).
    pub strength: f32,
    /// A painted metal salt: which cation (in `salts::cations()`), which
    /// anion.
    pub salt_cat: forge_sim::salts::Cat,
    /// Ore: the elements picked (bit k: `minerals::elements()[k]`), the
    /// mineral (when one element), Random, the grade.
    pub ore_els: u64,
    pub ore_mineral: Option<usize>,
    pub ore_random: bool,
    pub ore_grade: f32,
    pub salt_acid: u16,
    /// The layer a painted port sends to (0: the world).
    pub port_to: f32,
    pub cooler_t: f32,
    /// Fan / pump direction (0 right, 1 down, 2 left, 3 up).
    pub dir: u8,
    pub heat_rate: f32,
    /// How fast the pressure tool pumps (atm a second, at its centre).
    pub pressure_rate: f32,
    pub view: View,
    pub celsius: bool,
    pub paused: bool,
    pub step_once: bool,
    pub speed: f32,
    pub show_fps: bool,
    /// The settings menu (Esc).
    pub menu: bool,
    pub tab: Tab,
    pub saves: crate::savelist::SaveList,
    /// A save waiting for its delete to be confirmed.
    confirm: Option<PathBuf>,
    /// The name the next save goes under (empty: the date and time).
    pub save_name: String,
    /// Typing in the name box.
    typing: bool,
    /// Asked to make sure before gases go to particles (clearing them).
    gas_sure: bool,
    /// The characters typed this frame.
    pub typed: Vec<char>,
    /// The save last loaded or saved (lit in the list).
    pub loaded: Option<PathBuf>,
    pub message: Option<(String, f64)>,
    pub step_ms: f32,
    scroll: f32,
    active: Option<u32>,
    press_at: Option<Vec2>,
}

#[derive(Default)]
pub struct Actions {
    pub clear: bool,
    pub scene: Option<usize>,
    pub atmosphere: Option<Atmosphere>,
    pub reset_temps: bool,
    pub reset_pressure: bool,
    /// Gases to flows (true) or particles.
    pub gas_flow: Option<bool>,
    pub save: bool,
    pub load: Option<PathBuf>,
    pub delete: Option<PathBuf>,
    pub quit: bool,
}

impl App {
    pub fn new() -> App {
        App {
            tip: Tip::Circle,
            select: false,
            mode: Mode::Paint,
            mech: Mech::Move,
            brush: 6.0,
            brush_y: 6.0,
            right: EMPTY,
            material: mat::SAND,
            open: None,
            molten: false,
            vapour: false,
            powdered: false,
            alloy: alloy::preset_alloy(alloy::PRESETS.iter().position(|p| p.0 == "Bronze").unwrap_or(0)).clone(),
            replace: false,
            heater_t: 1273.15,
            sensor_t: 373.15,
            filter_t: 373.15,
            press_set: 1.5,
            flow_set: 20.0,
            clock_s: 1.0,
            strength: 1.0,
            salt_cat: forge_sim::salts::Cat::M(1, false),
            ore_els: 1,
            ore_mineral: None,
            ore_random: false,
            ore_grade: 0.25,
            salt_acid: forge_sim::solution::SULFATE,
            port_to: 1.0,
            cooler_t: 253.15,
            dir: 0,
            heat_rate: 600.0,
            pressure_rate: 2.0,
            view: View::Normal,
            celsius: true,
            paused: false,
            step_once: false,
            speed: 1.0,
            show_fps: false,
            menu: false,
            tab: Tab::World,
            saves: Default::default(),
            confirm: None,
            save_name: String::new(),
            typing: false,
            gas_sure: false,
            typed: Vec::new(),
            loaded: None,
            message: None,
            step_ms: 0.0,
            scroll: 0.0,
            active: None,
            press_at: None,
        }
    }

    pub fn say(&mut self, s: impl Into<String>) {
        self.message = Some((s.into(), get_time() + 2.5));
    }

    pub fn fmt_t(&self, k: f32) -> String {
        if self.celsius { format!("{:.0} °C", k - 273.15) } else { format!("{:.0} K", k) }
    }

    /// What painting puts down now (molten metals when asked).
    pub fn paint_material(&self) -> Mat {
        self.shown(self.material)
    }

    /// The brush's colour (an alloy's own).
    pub fn paint_color(&self) -> [u8; 3] {
        match self.paint_material() {
            mat::ALLOY => self.alloy.color,
            mat::MOLTEN_ALLOY => self.alloy.color.map(|c| (c as f32 * 0.7) as u8),
            mat::CRUSHED => forge_sim::minerals::crushed_color(self.paint_aux()),
            mat::ORE => forge_sim::minerals::ore_color(forge_sim::minerals::ore_aux(forge_sim::minerals::pick(self.ore_mask(), 0.5), self.ore_grade, 40)),
            m => mat::get(m).color,
        }
    }

    /// The brush's name (an alloy's own).
    pub fn paint_name(&self) -> String {
        match self.paint_material() {
            mat::ALLOY => self.alloy.name.clone(),
            mat::MOLTEN_ALLOY => format!("Molten {}", self.alloy.name.to_lowercase()),
            mat::METAL_SALT | mat::METAL_SALT_SOL => salt_label(self.salt_pair()),
            mat::CRUSHED => forge_sim::minerals::crushed_name(self.paint_aux()),
            mat::ORE => self.ore_label(),
            m => mat::get(m).name.to_string(),
        }
    }

    /// The palette group of what's picked.
    pub fn group(&self) -> Group {
        if self.material == mat::ALLOY { Group::Alloys } else { mat::get(self.material).group }
    }

    /// How material `m` comes out with the Molten / Powdered switches.
    pub fn shown(&self, m: Mat) -> Mat {
        if m == mat::ALLOY {
            if self.molten { mat::MOLTEN_ALLOY } else { m }
        } else if self.vapour && mat::get(m).group == Group::Metals {
            mat::vapour_of(m)
        } else if self.molten && mat::get(m).group == Group::Metals {
            mat::molten_of(m)
        } else if self.powdered {
            // (No powder of its own: crushed.)
            mat::powdered(m).or_else(|| forge_sim::minerals::powder_of(m).map(|p| p.0)).unwrap_or(m)
        } else {
            m
        }
    }

    /// The per-cell extra a painted device gets.
    pub fn paint_aux(&self) -> u16 {
        if self.paint_material() == mat::CRUSHED {
            return forge_sim::minerals::crushed_aux(self.material, 0);
        }
        match self.material {
            mat::ORE => forge_sim::minerals::ore_aux(0, self.ore_grade, 0),
            mat::HEATER => self.heater_t as u16,
            mat::COOLER => self.cooler_t as u16,
            mat::FAN | mat::PUMP | mat::CHECK_VALVE => self.dir as u16,
            mat::HOT_FILTER | mat::COLD_FILTER => self.filter_t as u16,
            mat::DETECTOR | mat::AIR_THERMOMETER => self.sensor_t as u16,
            mat::PRESSURE_SENSOR => (self.press_set * 100.0).round().clamp(1.0, 32000.0) as u16,
            mat::FLOW_SENSOR => self.flow_set.round().clamp(1.0, 32000.0) as u16,
            // In steps (60 a second).
            mat::CLOCK => (self.clock_s * 60.0).round().clamp(2.0, 30000.0) as u16,
            mat::PORT => self.port_to.round().clamp(0.0, 3.0) as u16,
            mat::METAL_SALT | mat::METAL_SALT_SOL => self.salt_code(),
            _ => 0,
        }
    }

    /// The minerals an ore cell painted may be (bit k: mineral k).
    pub fn ore_mask(&self) -> u64 {
        use forge_sim::minerals::{elements, of_element, MINERALS};
        if self.ore_random {
            return (1u64 << MINERALS.len()) - 1;
        }
        let els = elements();
        let on: Vec<&str> = (0..els.len()).filter(|&k| self.ore_els >> k & 1 == 1).map(|k| els[k]).collect();
        if on.len() == 1
            && let Some(k) = self.ore_mineral
            && MINERALS[k].el == on[0]
        {
            return 1 << k;
        }
        let mut mask = 0u64;
        for el in &on {
            for k in of_element(el) {
                mask |= 1 << k;
            }
        }
        if mask == 0 { 1 } else { mask }
    }

    /// What the ore picked is called.
    pub fn ore_label(&self) -> String {
        use forge_sim::minerals::{element_name, MINERALS};
        let mask = self.ore_mask();
        let ks: Vec<usize> = (0..MINERALS.len()).filter(|&k| mask >> k & 1 == 1).collect();
        let g = (self.ore_grade * 100.0).round();
        if self.ore_random {
            return format!("Random ore, {g:.0} %");
        }
        if ks.len() == 1 {
            let x = MINERALS[ks[0]];
            return format!("{} ore: {} ({}), {g:.0} %", element_name(x.el), x.name.to_lowercase(), x.formula);
        }
        let mut els: Vec<&str> = ks.iter().map(|&k| MINERALS[k].el).collect();
        els.dedup();
        if els.len() == 1 {
            format!("{} ore (any), {g:.0} %", element_name(els[0]))
        } else {
            format!("Mixed ore ({}), {g:.0} %", els.join(", "))
        }
    }

    /// The metal salt picked (cation and anion).
    pub fn salt_code(&self) -> u16 {
        forge_sim::salts::encode(self.salt_pair())
    }

    pub fn salt_pair(&self) -> forge_sim::salts::Pair {
        forge_sim::salts::Pair::new(self.salt_cat, self.salt_acid)
    }

    pub fn open_menu(&mut self, tab: Option<Tab>) {
        self.menu = true;
        self.open = None;
        if let Some(t) = tab {
            self.tab = t;
        } else if self.tab == Tab::Saves {
            // (Esc opens the menu, not the saves window again.)
            self.tab = Tab::World;
        }
        self.saves.refresh();
        self.confirm = None;
        self.gas_sure = false;
        self.typing = false;
        self.scroll = 0.0;
    }

    pub fn pick(&mut self, m: Mat) {
        self.material = m;
        self.mode = Mode::Paint;
        self.select = false;
    }

    /// Pick up material m (from the world: middle click or Alt+click).
    pub fn sample(&mut self, m: Mat) -> String {
        if m == EMPTY {
            self.mode = Mode::Erase;
            self.select = false;
            return "Picked: erase".into();
        }
        // An alloy (its make-up comes with it: see take_setting).
        if matches!(m, mat::ALLOY | mat::MOLTEN_ALLOY) {
            self.molten = m == mat::MOLTEN_ALLOY;
            self.powdered = false;
            self.vapour = false;
            self.pick(mat::ALLOY);
            return "Picked: alloy".into();
        }
        // As listed, or the molten or powdered form of something listed.
        for k in 0..mat::count() as Mat {
            let metal = mat::get(k).group == Group::Metals;
            let (molten, powdered, vapour) = (metal && mat::molten_of(k) == m && k != m, mat::powdered(k) == Some(m), metal && mat::vapour_of(k) == m && k != m);
            if k == m || molten || powdered || vapour {
                self.molten = molten;
                self.powdered = powdered && !molten;
                self.vapour = vapour;
                self.pick(k);
                if k == m {
                    self.molten = false;
                    self.powdered = false;
                    self.vapour = false;
                }
                return format!("Picked: {}", mat::get(m).name);
            }
        }
        self.pick(m);
        format!("Picked: {}", mat::get(m).name)
    }

    /// The brush now.
    pub fn pen(&self) -> Pen {
        Pen { tip: self.tip, rx: self.brush, ry: self.brush_y }
    }
}

/// What each layer is called.
pub const LAYER_NAMES: [&str; 4] = ["World layer", "Layer 1", "Layer 2", "Layer 3"];

/// The icon column.
pub fn area() -> Rect {
    Rect::new(screen_width() - PANEL_W, 0.0, PANEL_W, screen_height())
}

/// Whether the interface takes the mouse here (so the world doesn't).
pub fn blocks(app: &App, p: Vec2) -> bool {
    app.menu || area().contains(p) || app.open.is_some_and(|g| fly_rect(app, g).contains(p))
}

// ---------------------------------------------------------------- drawing

/// A stroke with round ends.
fn stroke(a: Vec2, b: Vec2, th: f32, c: Color) {
    draw_line(a.x, a.y, b.x, b.y, th, c);
    draw_poly(a.x, a.y, 12, th * 0.5, 0.0, c);
    draw_poly(b.x, b.y, 12, th * 0.5, 0.0, c);
}

/// An arc (angles in radians, 0 = right, clockwise on screen).
fn arc(cx: f32, cy: f32, r: f32, a0: f32, a1: f32, th: f32, c: Color) {
    let n = ((a1 - a0).abs() * r / 2.0).ceil().max(6.0) as usize;
    let pt = |a: f32| vec2(cx + r * a.cos(), cy + r * a.sin());
    for k in 0..n {
        let (p, q) = (pt(a0 + (a1 - a0) * k as f32 / n as f32), pt(a0 + (a1 - a0) * (k + 1) as f32 / n as f32));
        draw_line(p.x, p.y, q.x, q.y, th, c);
        draw_poly(q.x, q.y, 10, th * 0.5, 0.0, c);
    }
    let p = pt(a0);
    draw_poly(p.x, p.y, 10, th * 0.5, 0.0, c);
}

fn disc(cx: f32, cy: f32, r: f32, c: Color) {
    draw_poly(cx, cy, 40, r, 0.0, c);
}

/// A filled convex outline (fan from its first point's centroid).
fn fill_poly(pts: &[Vec2], c: Color) {
    let m = pts.iter().copied().sum::<Vec2>() / pts.len() as f32;
    for k in 0..pts.len() {
        draw_triangle(m, pts[k], pts[(k + 1) % pts.len()], c);
    }
}

/// A teardrop: round bottom of radius r at (cx, cy), point `h` above.
fn teardrop(cx: f32, cy: f32, r: f32, h: f32, lean: f32) -> Vec<Vec2> {
    let th = (r / h).clamp(0.0, 0.99).acos();
    let mut v = vec![vec2(cx + lean, cy - h)];
    let n = 28;
    for k in 0..=n {
        let a = th + (TAU - 2.0 * th) * k as f32 / n as f32;
        v.push(vec2(cx + r * a.sin(), cy - r * a.cos()));
    }
    v
}

fn rrect(x: f32, y: f32, w: f32, h: f32, r: f32, c: Color) {
    draw_rectangle(x + r, y, w - 2.0 * r, h, c);
    draw_rectangle(x, y + r, w, h - 2.0 * r, c);
    for (px, py) in [(x + r, y + r), (x + w - r, y + r), (x + r, y + h - r), (x + w - r, y + h - r)] {
        draw_poly(px, py, 16, r, 0.0, c);
    }
}

fn rrect_lines(x: f32, y: f32, w: f32, h: f32, r: f32, th: f32, c: Color) {
    stroke(vec2(x + r, y), vec2(x + w - r, y), th, c);
    stroke(vec2(x + r, y + h), vec2(x + w - r, y + h), th, c);
    stroke(vec2(x, y + r), vec2(x, y + h - r), th, c);
    stroke(vec2(x + w, y + r), vec2(x + w, y + h - r), th, c);
    arc(x + r, y + r, r, PI, 1.5 * PI, th, c);
    arc(x + w - r, y + r, r, 1.5 * PI, TAU, th, c);
    arc(x + w - r, y + h - r, r, 0.0, 0.5 * PI, th, c);
    arc(x + r, y + h - r, r, 0.5 * PI, PI, th, c);
}

#[derive(Clone, Copy, PartialEq)]
enum Icon {
    Crush,
    Erase,
    Heat,
    Cool,
    Pressure,
    Axle,
    Wire,
    Menu,
    Arrow(u8),
    Group(Group),
}

fn draw_icon(r: Rect, ic: Icon, c: Color, bg: Color) {
    let (cx, cy) = (r.x + r.w * 0.5, r.y + r.h * 0.5);
    let s = r.h.min(r.w) * 0.3;
    let th = 1.7;
    match ic {
        Icon::Erase => {
            // An eraser, half dark.
            let p = |x: f32, y: f32| rot(vec2(cx + x * s, cy + y * s), vec2(cx, cy), -PI * 0.25);
            fill_poly(&[p(-1.0, -0.45), p(0.0, -0.45), p(0.0, 0.45), p(-1.0, 0.45)], c);
            let o = [p(-1.0, -0.45), p(1.0, -0.45), p(1.0, 0.45), p(-1.0, 0.45)];
            for k in 0..4 {
                stroke(o[k], o[(k + 1) % 4], 1.4, c);
            }
            stroke(vec2(cx - s * 0.2, cy + s * 1.05), vec2(cx + s, cy + s * 1.05), 1.2, c);
        }
        Icon::Heat => {
            // The sun: a disc with rays.
            disc(cx, cy, s * 0.42, c);
            for k in 0..8 {
                let a = k as f32 * TAU / 8.0;
                let d = vec2(a.cos(), a.sin());
                stroke(vec2(cx, cy) + d * s * 0.68, vec2(cx, cy) + d * s * 0.98, 1.5, c);
            }
        }
        Icon::Cool => {
            // A snowflake.
            for k in 0..3 {
                let a = k as f32 * PI / 3.0 + PI / 2.0;
                let d = vec2(a.cos(), a.sin());
                stroke(vec2(cx, cy) - d * s, vec2(cx, cy) + d * s, 1.5, c);
                for sgn in [-1.0, 1.0] {
                    let e = vec2(cx, cy) + d * s * 0.6 * sgn;
                    let n = vec2(-d.y, d.x);
                    stroke(e, e + (d * sgn * 0.5 + n * 0.5) * s * 0.55, 1.2, c);
                    stroke(e, e + (d * sgn * 0.5 - n * 0.5) * s * 0.55, 1.2, c);
                }
            }
        }
        Icon::Crush => {
            // A hammer over crumbs.
            let p = |x: f32, y: f32| rot(vec2(cx + x * s, cy + y * s), vec2(cx, cy), -PI * 0.2);
            fill_poly(&[p(-0.75, -0.95), p(0.45, -0.95), p(0.45, -0.4), p(-0.75, -0.4)], c);
            stroke(p(-0.15, -0.4), p(-0.15, 0.75), 2.0, c);
            for (x, y) in [(0.55, 0.75), (0.85, 0.95), (0.3, 1.0), (0.95, 0.6)] {
                disc(cx + x * s, cy + y * s, s * 0.11, c);
            }
        }
        Icon::Pressure => {
            // A gauge: a dial, its ticks and needle.
            let r = s * 0.95;
            for k in 0..28 {
                let a0 = k as f32 * TAU / 28.0;
                let a1 = (k + 1) as f32 * TAU / 28.0;
                stroke(vec2(cx + r * a0.cos(), cy + r * a0.sin()), vec2(cx + r * a1.cos(), cy + r * a1.sin()), 1.4, c);
            }
            for k in 0..5 {
                let a = PI * 0.75 + k as f32 * PI * 1.5 / 4.0;
                let d = vec2(a.cos(), a.sin());
                stroke(vec2(cx, cy) + d * r * 0.62, vec2(cx, cy) + d * r * 0.85, 1.2, c);
            }
            let a = -PI * 0.2;
            stroke(vec2(cx, cy), vec2(cx, cy) + vec2(a.cos(), a.sin()) * r * 0.7, 1.6, c);
            disc(cx, cy, s * 0.14, c);
        }
        Icon::Axle => {
            // A wheel on its axle.
            draw_circle_lines(cx, cy, s, 1.5, c);
            for k in 0..3 {
                let a = k as f32 * 2.0 * PI / 3.0 - PI / 2.0;
                let d = vec2(a.cos(), a.sin());
                stroke(vec2(cx, cy) + d * s * 0.3, vec2(cx, cy) + d * s, 1.3, c);
            }
            disc(cx, cy, s * 0.3, c);
        }
        Icon::Wire => {
            // Two blocks and a curved wire between them.
            let (a, b) = (vec2(cx - s * 0.8, cy + s * 0.55), vec2(cx + s * 0.8, cy - s * 0.55));
            draw_rectangle(a.x - s * 0.3, a.y - s * 0.3, s * 0.6, s * 0.6, c);
            draw_rectangle(b.x - s * 0.3, b.y - s * 0.3, s * 0.6, s * 0.6, c);
            let n = 8;
            for k in 0..n {
                let q = |t: f32| vec2(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t - (t * (1.0 - t)) * s * 1.6);
                stroke(q(k as f32 / n as f32), q((k + 1) as f32 / n as f32), 1.3, c);
            }
        }
        Icon::Menu => {
            for k in -1..=1 {
                let y = cy + k as f32 * s * 0.6;
                stroke(vec2(cx - s * 0.8, y), vec2(cx + s * 0.8, y), th, c);
            }
        }
        Icon::Arrow(d) => {
            let (dx, dy) = forge_sim::devices::DIRS[d as usize];
            let d = vec2(dx as f32, dy as f32);
            let n = vec2(-d.y, d.x);
            let tip = vec2(cx, cy) + d * s * 0.9;
            stroke(vec2(cx, cy) - d * s * 0.9, tip, th, c);
            stroke(tip, tip - d * s * 0.6 + n * s * 0.55, th, c);
            stroke(tip, tip - d * s * 0.6 - n * s * 0.55, th, c);
        }
        Icon::Group(g) => match g {
            Group::Solids => {
                // A little wall of bricks.
                let (bw, bh) = (s * 0.95, s * 0.62);
                for (x, y) in [(-1.0, 0.5), (0.0, 0.5), (-0.5, -0.5)] {
                    rrect(cx + x * (bw + 1.5) - 0.75 + (bw + 1.5) * 0.0, cy + y * (bh + 1.5) - bh * 0.5 + 1.0, bw, bh, 1.5, c);
                }
            }
            Group::Metals => {
                // An ingot: a trapezoid with its top face lighter.
                let top = [vec2(cx - s * 0.6, cy - s * 0.45), vec2(cx + s * 0.6, cy - s * 0.45), vec2(cx + s * 0.4, cy - s * 0.05), vec2(cx - s * 0.4, cy - s * 0.05)];
                let body = [vec2(cx - s, cy + s * 0.55), vec2(cx - s * 0.6, cy - s * 0.45), vec2(cx + s * 0.6, cy - s * 0.45), vec2(cx + s, cy + s * 0.55)];
                fill_poly(&body, c);
                fill_poly(&top, Color::new(c.r * 0.6 + bg.r * 0.4, c.g * 0.6 + bg.g * 0.4, c.b * 0.6 + bg.b * 0.4, 1.0));
            }
            Group::Alloys => {
                // Two ingots, one on the other.
                for (dy, k) in [(s * 0.45, 1.0), (-s * 0.35, 0.62)] {
                    let y = cy + dy;
                    let col = Color::new(c.r * k + bg.r * (1.0 - k), c.g * k + bg.g * (1.0 - k), c.b * k + bg.b * (1.0 - k), 1.0);
                    fill_poly(&[vec2(cx - s * 0.95, y + s * 0.3), vec2(cx - s * 0.6, y - s * 0.3), vec2(cx + s * 0.6, y - s * 0.3), vec2(cx + s * 0.95, y + s * 0.3)], col);
                }
            }
            Group::Liquids => fill_poly(&teardrop(cx, cy + s * 0.35, s * 0.62, s * 1.35, 0.0), c),
            Group::Gases => {
                // A cloud.
                disc(cx - s * 0.45, cy + s * 0.2, s * 0.42, c);
                disc(cx + s * 0.1, cy - s * 0.1, s * 0.55, c);
                disc(cx + s * 0.62, cy + s * 0.25, s * 0.36, c);
                rrect(cx - s * 0.9, cy + s * 0.1, s * 1.85, s * 0.52, s * 0.26, c);
            }
            Group::Fuels => {
                // A flame with a hollow core.
                fill_poly(&teardrop(cx, cy + s * 0.4, s * 0.7, s * 1.5, s * 0.2), c);
                fill_poly(&teardrop(cx, cy + s * 0.62, s * 0.32, s * 0.75, -s * 0.05), bg);
            }
            Group::Explosives => {
                // A bomb: a ball, its fuse, a spark.
                disc(cx - s * 0.15, cy + s * 0.2, s * 0.68, c);
                rrect(cx + s * 0.15, cy - s * 0.62, s * 0.42, s * 0.36, 1.0, c);
                arc(cx + s * 0.75, cy - s * 0.55, s * 0.4, PI, 1.5 * PI, 1.4, c);
                for k in 0..5 {
                    let a = k as f32 * TAU / 5.0 - 0.3;
                    let o = vec2(cx + s * 0.78, cy - s * 0.98);
                    stroke(o + vec2(a.cos(), a.sin()) * s * 0.12, o + vec2(a.cos(), a.sin()) * s * 0.3, 1.1, c);
                }
            }
            Group::Devices => {
                // A cog.
                for k in 0..8 {
                    let a = k as f32 * TAU / 8.0;
                    let d = vec2(a.cos(), a.sin());
                    stroke(vec2(cx, cy) + d * s * 0.5, vec2(cx, cy) + d * s * 0.85, 3.2, c);
                }
                disc(cx, cy, s * 0.68, c);
                disc(cx, cy, s * 0.28, bg);
            }
            Group::Sensors => {
                // A dial: a ring, a needle.
                arc(cx, cy + s * 0.25, s * 0.85, PI, TAU, 2.2, c);
                stroke(vec2(cx, cy + s * 0.25), vec2(cx + s * 0.45, cy - s * 0.35), 2.2, c);
                disc(cx, cy + s * 0.25, s * 0.18, c);
            }
            Group::Filters => {
                // A funnel.
                fill_poly(&[vec2(cx - s * 0.95, cy - s * 0.7), vec2(cx + s * 0.95, cy - s * 0.7), vec2(cx + s * 0.2, cy + s * 0.15), vec2(cx - s * 0.2, cy + s * 0.15)], c);
                rrect(cx - s * 0.2, cy + s * 0.1, s * 0.4, s * 0.75, 1.0, c);
            }
            Group::Ores => {
                // A lump of rock with flecks in it.
                fill_poly(&[vec2(cx - s * 0.95, cy + s * 0.55), vec2(cx - s * 0.7, cy - s * 0.35), vec2(cx - s * 0.1, cy - s * 0.75), vec2(cx + s * 0.65, cy - s * 0.5), vec2(cx + s * 0.95, cy + s * 0.2), vec2(cx + s * 0.6, cy + s * 0.7)], c);
                for (x, y) in [(-0.55, 0.3), (-0.1, -0.35), (0.2, 0.35), (0.6, -0.05)] {
                    disc(cx + x * s, cy + y * s, s * 0.09, bg);
                }
            }
            Group::Hidden => {}
        },
    }
}

fn rot(p: Vec2, o: Vec2, a: f32) -> Vec2 {
    let (s, c) = a.sin_cos();
    let d = p - o;
    o + vec2(d.x * c - d.y * s, d.x * s + d.y * c)
}

// ---------------------------------------------------------------- widgets

struct Ctx<'a> {
    gui: &'a mut Gui,
    x: f32,
    y: f32,
    w: f32,
    mouse: Vec2,
    pressed: bool,
    down: bool,
    released: bool,
    press_at: Option<Vec2>,
    active: Option<u32>,
    next_id: u32,
    tip: Option<Vec<String>>,
    clip: Rect,
}

impl Ctx<'_> {
    fn id(&mut self) -> u32 {
        self.next_id += 1;
        self.next_id
    }

    fn hover(&self, r: Rect) -> bool {
        r.contains(self.mouse) && self.clip.contains(self.mouse)
    }

    /// Clicked: pressed and released inside.
    fn click(&self, r: Rect) -> bool {
        self.released && self.hover(r) && self.press_at.is_some_and(|p| r.contains(p))
    }

    fn text(&self, s: &str, x: f32, y: f32, size: f32, c: Color) {
        self.gui.text(s, x, y, size, c);
    }

    fn tw(&self, s: &str, size: f32) -> f32 {
        self.gui.text_width(s, size)
    }

    fn tip(&mut self, r: Rect, lines: &[&str]) {
        if self.hover(r) && !self.down {
            self.tip = Some(lines.iter().map(|s| s.to_string()).collect());
        }
    }

    fn fill_for(&self, r: Rect, on: bool) -> Color {
        let hov = self.hover(r);
        let held = hov && self.down && self.press_at.is_some_and(|p| r.contains(p));
        if held {
            col::PRESS
        } else if on {
            col::ON
        } else if hov {
            col::HOVER
        } else {
            col::WIDGET
        }
    }

    fn boxed(&self, r: Rect, on: bool) {
        rrect(r.x, r.y, r.w, r.h, 3.0, self.fill_for(r, on));
    }

    fn chip(&mut self, r: Rect, label: &str, on: bool) -> bool {
        self.boxed(r, on);
        // (A size smaller if it won't fit.)
        let fs = if self.tw(label, FS_S + 1.0) > r.w - 4.0 { FS_S } else { FS_S + 1.0 };
        let (t, _) = self.gui.fit(label, r.w - 2.0, fs);
        let w = self.tw(&t, fs);
        self.text(&t, r.x + (r.w - w) * 0.5, r.y + (r.h - fs) * 0.5 - 1.0, fs, if on { WHITE } else { col::TEXT });
        self.click(r)
    }

    /// An icon button; no box unless hovered or on.
    fn icon(&mut self, r: Rect, ic: Icon, on: bool) -> bool {
        let hov = self.hover(r);
        let bg = if on || hov { self.fill_for(r, on) } else { col::PANEL };
        if bg != col::PANEL {
            rrect(r.x, r.y, r.w, r.h, 5.0, bg);
        }
        draw_icon(r, ic, if on { WHITE } else if hov { col::TEXT } else { col::DIM }, bg);
        self.click(r)
    }

    /// A row of equal chips; returns the clicked one.
    fn chips(&mut self, labels: &[&str], on: Option<usize>, cols: usize, h: f32) -> Option<usize> {
        let bw = (self.w - GAP * (cols as f32 - 1.0)) / cols as f32;
        let mut hit = None;
        for (k, l) in labels.iter().enumerate() {
            let (c, row) = (k % cols, k / cols);
            let r = Rect::new(self.x + c as f32 * (bw + GAP), self.y + row as f32 * (h + GAP), bw, h);
            if self.chip(r, l, on == Some(k)) {
                hit = Some(k);
            }
        }
        self.y += labels.len().div_ceil(cols) as f32 * (h + GAP);
        hit
    }

    /// Chips each on or off; returns the clicked one.
    fn toggles(&mut self, labels: &[&str], on: &[bool], cols: usize, h: f32) -> Option<usize> {
        let bw = (self.w - GAP * (cols as f32 - 1.0)) / cols as f32;
        let mut hit = None;
        for (k, l) in labels.iter().enumerate() {
            let (c, row) = (k % cols, k / cols);
            let r = Rect::new(self.x + c as f32 * (bw + GAP), self.y + row as f32 * (h + GAP), bw, h);
            if self.chip(r, l, on.get(k).copied().unwrap_or(false)) {
                hit = Some(k);
            }
        }
        self.y += labels.len().div_ceil(cols) as f32 * (h + GAP);
        hit
    }

    /// Label on the left, chips on the right.
    fn labelled_chips(&mut self, label: &str, labels: &[&str], on: usize) -> Option<usize> {
        let lw = 84.0;
        self.text(label, self.x, self.y + 4.0, FS_S + 1.0, col::DIM);
        let (x, w) = (self.x, self.w);
        self.x += lw;
        self.w -= lw;
        let r = self.chips(labels, Some(on), labels.len().min(3), 20.0);
        self.x = x;
        self.w = w;
        self.y += 3.0;
        r
    }

    /// A compact slider: label and value on one line, a thin track under.
    fn slider(&mut self, label: &str, v: &mut f32, lo: f32, hi: f32, log: bool, fmt: impl Fn(f32) -> String) -> bool {
        let id = self.id();
        self.text(label, self.x, self.y, FS_S + 1.0, col::DIM);
        let vs = fmt(*v);
        let vw = self.tw(&vs, FS_S + 1.0);
        self.text(&vs, self.x + self.w - vw, self.y, FS_S + 1.0, col::TEXT);
        let track = Rect::new(self.x, self.y + 17.0, self.w, 4.0);
        let hit = Rect::new(self.x, self.y + 10.0, self.w, 18.0);
        let to_f = |v: f32| if log { (v / lo).ln() / (hi / lo).ln() } else { (v - lo) / (hi - lo) };
        let from_f = |f: f32| if log { lo * (hi / lo).powf(f) } else { lo + (hi - lo) * f };
        if self.pressed && self.hover(hit) {
            self.active = Some(id);
        }
        let mut changed = false;
        if self.active == Some(id) && self.down {
            let f = ((self.mouse.x - track.x) / track.w).clamp(0.0, 1.0);
            let nv = from_f(f);
            changed = nv != *v;
            *v = nv;
        }
        let f = to_f(*v).clamp(0.0, 1.0);
        rrect(track.x, track.y, track.w, track.h, 2.0, col::TRACK);
        if track.w * f >= 4.0 {
            rrect(track.x, track.y, track.w * f, track.h, 2.0, col::ON);
        }
        let held = self.active == Some(id);
        disc(track.x + track.w * f, track.y + 2.0, if held || self.hover(hit) { 6.0 } else { 5.0 }, if held { WHITE } else { col::ACCENT });
        self.y += 31.0;
        changed
    }

    fn toggle(&mut self, label: &str, v: &mut bool) -> bool {
        let r = Rect::new(self.x, self.y, self.w, 18.0);
        let hov = self.hover(r);
        // A small switch.
        let (sx, sy) = (r.x, r.y + 3.0);
        rrect(sx, sy, 24.0, 12.0, 6.0, if *v { col::ON } else if hov { col::HOVER } else { col::WIDGET });
        disc(if *v { sx + 18.0 } else { sx + 6.0 }, sy + 6.0, 4.5, if *v { WHITE } else { col::DIM });
        self.text(label, sx + 32.0, r.y + 2.0, FS_S + 1.0, if hov { WHITE } else { col::TEXT });
        self.y += 22.0;
        if self.click(r) {
            *v = !*v;
            return true;
        }
        false
    }
}

/// What the brush paints, as a tooltip.
fn brush_tip(app: &App) -> Vec<String> {
    match app.paint_material() {
        m @ (mat::ALLOY | mat::MOLTEN_ALLOY) => alloy_tip(&app.alloy, m == mat::MOLTEN_ALLOY, app),
        m => material_tip(m, app),
    }
}

fn alloy_tip(a: &Alloy, molten: bool, app: &App) -> Vec<String> {
    let name = if molten { format!("Molten {}", a.name.to_lowercase()) } else { a.name.clone() };
    let rho = if molten { a.weight_l } else { a.rho };
    vec![
        name,
        alloy::describe(&a.comp),
        format!("{:.0} kg/m³ · {} W/m·K · melts at {}", rho, fmt_num(a.k), app.fmt_t(a.melt)),
    ]
}

/// The Alloys list: the named alloys, a typical make-up of each.
fn alloy_flyout(c: &mut Ctx, app: &mut App, r: Rect) {
    let n = alloy::PRESETS.len();
    let rows = n.div_ceil(fly_cols(app, Group::Alloys));
    for k in 0..n {
        let a = alloy::preset_alloy(k);
        let (col_x, y) = (r.x + (k / rows) as f32 * FLY_W, r.y + 24.0 + (k % rows) as f32 * ROW);
        let rr = Rect::new(col_x + 4.0, y, FLY_W - 8.0, ROW - 1.0);
        let on = app.material == mat::ALLOY && app.mode == Mode::Paint && app.alloy.comp == a.comp;
        let hov = c.hover(rr);
        if on || hov {
            rrect(rr.x, rr.y, rr.w, rr.h, 3.0, if on { col::ON } else { col::HOVER });
        }
        let k3 = if app.molten { a.color.map(|c| (c as f32 * 0.7) as u8) } else { a.color };
        rrect(rr.x + 5.0, rr.y + 4.0, 11.0, 11.0, 2.0, rgb(k3));
        let (t, _) = c.gui.fit(&a.name, rr.w - 26.0, FS_S + 1.0);
        c.text(&t, rr.x + 22.0, rr.y + 3.0, FS_S + 1.0, if on { WHITE } else { col::TEXT });
        if c.click(rr) {
            app.alloy = a.clone();
            app.pick(mat::ALLOY);
        }
        if hov && !c.down {
            c.tip = Some(alloy_tip(a, app.molten, app));
        }
    }
    c.x = r.x + 10.0;
    c.w = r.w - 20.0;
    c.y = r.y + 24.0 + rows as f32 * ROW + 4.0;
    if c.toggle("Molten", &mut app.molten) && app.molten {
        app.powdered = false;
        app.vapour = false;
    }
}

fn material_tip(m: Mat, app: &App) -> Vec<String> {
    let x = mat::get(m);
    let mut v = vec![x.name.to_string()];
    if !x.desc.is_empty() {
        v.push(x.desc.to_string());
    }
    if x.device.is_none() && m != mat::FIRE {
        let mut nums = vec![format!("{:.0} kg/m³", x.rho), format!("{} W/m·K", fmt_num(x.k))];
        // (Boiling moves with the pressure: as at one atmosphere.)
        let atm = if x.molar > 0.0 { " (1 atm)" } else { "" };
        if let Some(u) = x.up {
            let atm = if mat::get(u.to).kind == mat::Kind::Gas { atm } else { "" };
            nums.push(format!("→ {} at {}{atm}", mat::get(u.to).name.to_lowercase(), app.fmt_t(u.t)));
        } else if let Some(d) = x.down {
            let atm = if x.kind == mat::Kind::Gas { atm } else { "" };
            nums.push(format!("→ {} below {}{atm}", mat::get(d.to).name.to_lowercase(), app.fmt_t(d.t)));
        }
        if let Some(b) = x.burn {
            if b.flash < b.ignite - 1.0 {
                nums.push(format!("lights at {} with a flame, {} alone", app.fmt_t(b.flash), app.fmt_t(b.ignite)));
            } else {
                nums.push(format!("burns above {}", app.fmt_t(b.ignite)));
            }
        }
        v.push(nums.join(" · "));
    }
    if forge_sim::devices::adjustable(m) {
        v.push("placed: change its setting with the wire tool (W), scrolling over it".into());
    } else if forge_sim::devices::turnable(m) {
        v.push("placed: turn it with the wire tool (W), R over it".into());
    }
    v
}

fn fmt_num(x: f32) -> String {
    if x >= 10.0 { format!("{:.0}", x) } else { format!("{:.2}", x).trim_end_matches('0').trim_end_matches('.').to_string() }
}

fn rgb(k: [u8; 3]) -> Color {
    Color::from_rgba(k[0], k[1], k[2], 255)
}

// ---------------------------------------------------------------- layout

/// Where a category's icon sits in the column.
fn group_y(g: usize) -> f32 {
    TOOLS_END + g as f32 * (BTN + 4.0)
}

/// Tools: material swatch, erase/heat/cool/axles.
const TOOLS_END: f32 = 6.0 + 30.0 + 8.0 + 7.0 * (BTN + 2.0) + 10.0;

/// The ore picker: element chips a row.
const ORE_COLS: usize = 5;

/// The minerals the ore picker offers (one element picked, with more
/// than one mineral).
fn ore_minerals(app: &App) -> Option<Vec<usize>> {
    use forge_sim::minerals::{elements, of_element};
    let els = elements();
    let on: Vec<usize> = (0..els.len()).filter(|&k| app.ore_els >> k & 1 == 1).collect();
    if app.ore_random || on.len() != 1 {
        return None;
    }
    let ks = of_element(els[on[0]]);
    (ks.len() > 1).then_some(ks)
}

/// The ore picker's height.
fn ore_h(app: &App) -> f32 {
    let n = forge_sim::minerals::elements().len();
    let mins = ore_minerals(app).map_or(0.0, |ks| 4.0 + (ks.len() + 1).div_ceil(2) as f32 * (18.0 + GAP));
    (n.div_ceil(ORE_COLS) + 1) as f32 * (18.0 + GAP) + mins + 4.0 + 31.0 + 18.0
}

/// The ion picker: cation chips a row.
const SALT_COLS: usize = 4;

/// The anions the picker offers cation c (crystals: salts and oxides;
/// solutions: salts, acids, ammonia water, aqua regia).
pub fn salt_anions(c: forge_sim::salts::Cat, crystal: bool) -> Vec<u16> {
    use forge_sim::salts::{self, an, Kind, Pair};
    const ALL: [u16; 20] = [
        an::SULFATE,
        an::CHLORIDE,
        an::NITRATE,
        an::AQUA,
        an::HYDROXIDE,
        an::CARBONATE,
        an::NITRITE,
        an::SULFITE,
        an::BROMIDE,
        an::IODIDE,
        an::FLUORIDE,
        an::CYANIDE,
        an::CHROMATE,
        an::DICHROMATE,
        an::PERMANGANATE,
        an::DMG,
        an::AMMINE,
        an::ALUMINATE,
        an::ZINCATE,
        an::OXIDE,
    ];
    ALL.into_iter()
        .filter(|&a| {
            if a == an::OXIDE {
                return crystal && salts::oxide_mat(c).is_some();
            }
            match salts::kind(Pair::new(c, a)) {
                Some(Kind::Salt(_)) => true,
                Some(Kind::Acid { .. } | Kind::Volatile { .. }) => !crystal,
                _ => false,
            }
        })
        .collect()
}

fn anion_label(a: u16) -> &'static str {
    use forge_sim::salts::an;
    match a {
        an::SULFATE => "SO₄²⁻",
        an::CHLORIDE => "Cl⁻",
        an::NITRATE => "NO₃⁻",
        an::AQUA => "Regia",
        an::HYDROXIDE => "OH⁻",
        an::CARBONATE => "CO₃²⁻",
        an::NITRITE => "NO₂⁻",
        an::SULFITE => "SO₃²⁻",
        an::ALUMINATE => "AlO₂⁻",
        an::ZINCATE => "ZnO₂²⁻",
        an::BROMIDE => "Br⁻",
        an::IODIDE => "I⁻",
        an::FLUORIDE => "F⁻",
        an::CYANIDE => "CN⁻",
        an::CHROMATE => "CrO₄²⁻",
        an::DICHROMATE => "Cr₂O₇²⁻",
        an::PERMANGANATE => "MnO₄⁻",
        an::DMG => "DMG⁻",
        an::AMMINE => "NH₃",
        _ => "O²⁻",
    }
}

/// What the picker's choice is called.
fn salt_label(p: forge_sim::salts::Pair) -> String {
    use forge_sim::salts::{self, an};
    match (p.a, salts::oxide_mat(p.c)) {
        (an::OXIDE, Some((mat::OXIDE, aux))) => forge_sim::ore::oxide_name(aux),
        (an::OXIDE, Some((m, _))) => mat::get(m).name.to_string(),
        _ => match (p.c, p.a) {
            (forge_sim::salts::Cat::M(k, _), an::HYDROXIDE) if mat::METALS[k].symbol == "Na" => "Sodium hydroxide (lye)".into(),
            _ => salts::name(p),
        },
    }
}

/// The ion picker's height (cation chips, anion chips, the name).
fn salt_h(app: &App) -> f32 {
    use forge_sim::salts;
    let crystal = app.material == mat::METAL_SALT;
    let nc = salts::picker_cations().into_iter().filter(|&c| !salt_anions(c, crystal).is_empty()).count();
    let na = salt_anions(app.salt_cat, crystal).len().max(1);
    nc.div_ceil(SALT_COLS) as f32 * (18.0 + GAP) + 4.0 + na.div_ceil(3) as f32 * (18.0 + GAP) + 18.0
}

/// How tall the options under a category's list are.
fn options_h(app: &App, g: Group) -> f32 {
    // A metal salt's metal and acid.
    let salt = if matches!(app.material, mat::METAL_SALT | mat::METAL_SALT_SOL) && mat::get(app.material).group == g { salt_h(app) } else { 0.0 };
    let ore = if app.material == mat::ORE && g == Group::Ores { ore_h(app) } else { 0.0 };
    salt + ore + match g {
        Group::Metals => 70.0,
        Group::Solids | Group::Alloys => 26.0,
        Group::Liquids if forge_sim::solution::is_solution(app.material) => 38.0,
        Group::Filters => match app.material {
            mat::HOT_FILTER | mat::COLD_FILTER => 38.0,
            mat::CHECK_VALVE => 34.0,
            _ => 0.0,
        },
        Group::Devices | Group::Sensors => match app.material {
            mat::HEATER | mat::COOLER | mat::DETECTOR | mat::CLOCK | mat::AIR_THERMOMETER | mat::PRESSURE_SENSOR | mat::FLOW_SENSOR | mat::PORT => 38.0,
            mat::FAN | mat::PUMP => 34.0,
            mat::SPAWNER => 22.0,
            _ => 0.0,
        },
        _ => 0.0,
    }
}

/// How many columns a category's list takes: two if one won't fit the
/// window's height.
/// How many entries a category's list has.
fn fly_len(g: Group) -> usize {
    if g == Group::Alloys { alloy::PRESETS.len() } else { mat::in_group(g).len() }
}

fn fly_cols(app: &App, g: Group) -> usize {
    let n = fly_len(g) as f32;
    if 26.0 + n * ROW + 6.0 + options_h(app, g) > screen_height() - 10.0 { 2 } else { 1 }
}

fn fly_rect(app: &App, gk: usize) -> Rect {
    let g = mat::GROUPS[gk].0;
    let cols = fly_cols(app, g);
    let rows = fly_len(g).div_ceil(cols) as f32;
    let h = 26.0 + rows * ROW + 6.0 + options_h(app, g);
    let w = FLY_W * cols as f32;
    let y = group_y(gk).min(screen_height() - h - 6.0).max(4.0);
    Rect::new(screen_width() - PANEL_W - w - 4.0, y, w, h)
}

// ---------------------------------------------------------------- frame

pub fn draw(gui: &mut Gui, w: &mut World, app: &mut App, fps: f32) -> Actions {
    let mut act = Actions::default();
    let mouse: Vec2 = mouse_position().into();
    let pressed = is_mouse_button_pressed(MouseButton::Left);
    if pressed {
        app.press_at = Some(mouse);
    }
    // A press anywhere else closes an open list.
    if (pressed || is_mouse_button_pressed(MouseButton::Right))
        && let Some(g) = app.open
        && !fly_rect(app, g).contains(mouse)
        && !area().contains(mouse)
    {
        app.open = None;
    }
    let mut c = Ctx {
        gui,
        x: 0.0,
        y: 0.0,
        w: 0.0,
        mouse: if app.menu { vec2(-1e4, -1e4) } else { mouse },
        pressed,
        down: is_mouse_button_down(MouseButton::Left),
        released: is_mouse_button_released(MouseButton::Left),
        press_at: app.press_at,
        active: app.active,
        next_id: 0,
        tip: None,
        clip: Rect::new(0.0, 0.0, screen_width(), screen_height()),
    };

    status(&mut c, w, app, fps);
    column(&mut c, w, app, &mut act);
    if let Some(g) = app.open {
        flyout(&mut c, app, g);
    }
    if app.menu {
        c.mouse = mouse;
        menu(&mut c, w, app, &mut act);
    }

    // Hand back the widget state.
    if c.released {
        c.active = None;
    }
    app.active = c.active;
    if !c.down && !c.released {
        app.press_at = None;
    }
    if let Some(t) = c.tip.take() {
        gui.tooltip = Some(t);
    }
    act
}

/// One line at the top left: what you're drawing with, and how things run.
fn status(c: &mut Ctx, w: &World, app: &App, fps: f32) {
    let what = match app.mode {
        Mode::Paint => app.paint_name(),
        Mode::Erase => "Erase".into(),
        Mode::Heat => "Heat".into(),
        Mode::Cool => "Cool".into(),
        Mode::Pressure => "Pressure".into(),
        Mode::Crush => "Crush (right: press)".into(),
        Mode::Axle => format!("Mechanics · {}", app.mech.name()),
        Mode::Wire => "Wires".into(),
    };
    let mut parts = vec![what];
    if app.right != EMPTY {
        parts.push(format!("right: {}", mat::get(app.right).name));
    }
    if app.mode == Mode::Axle {
        parts.push(
            match app.mech {
                Mech::Move => "drag a solid to pick it up and carry it · scroll turns it · right-click: fix in place",
                Mech::Axle => "click to put one in, click one to take it out",
                Mech::Motor => "click to put one in (or on an axle) · scroll over it: speed · click one to take it out",
                Mech::Slide => "drag across an object the way it should slide (a piston) · click one to let it turn freely again",
            }
            .into(),
        );
        parts.push("Tab: move / axle / motor / slide".into());
    } else if app.mode == Mode::Wire {
        parts.push("drag from a sensor to a device to link them · click a wire to flip it, right-click to cut it · click a switch · scroll over a device: its setting · R: turn a fan".into());
    } else if app.select {
        parts.push("select: drag a box".into());
    } else {
        let cm = |r: f32| r * 2.0 * mat::DX * 100.0;
        if app.brush == app.brush_y {
            parts.push(format!("{} {:.1} cm", app.tip.name(), cm(app.brush)));
        } else {
            parts.push(format!("{} {:.1} × {:.1} cm", app.tip.name(), cm(app.brush), cm(app.brush_y)));
        }
    }
    parts.push(LAYER_NAMES[w.edit as usize].into());
    let s = &w.settings;
    parts.push(format!("{} {}", s.atmosphere.name(), app.fmt_t(s.ambient)));
    if s.pressure != 1.0 && !s.atmosphere.is_vacuum() {
        parts.push(format!("{:.2} atm", s.pressure));
    }
    if app.speed != 1.0 {
        parts.push(format!("×{}", app.speed));
    }
    if app.show_fps {
        parts.push(format!("{fps:.0} fps · {:.1} ms", app.step_ms));
    }
    let line = parts.join("  ·  ");
    let x = 8.0;
    let sw = if app.mode == Mode::Paint { 14.0 } else { 0.0 };
    let tw = c.tw(&line, FS_S + 1.0);
    let wbox = tw + sw + 14.0 + if app.paused { 56.0 } else { 0.0 };
    rrect(x, 6.0, wbox, 20.0, 4.0, Color::new(0.04, 0.045, 0.06, 0.78));
    if sw > 0.0 {
        let k = rgb(app.paint_color());
        rrect(x + 6.0, 11.0, 10.0, 10.0, 2.0, k);
    }
    c.text(&line, x + 7.0 + sw, 9.0, FS_S + 1.0, col::TEXT);
    if app.paused {
        c.text("paused", x + 14.0 + sw + tw + 6.0, 9.0, FS_S + 1.0, col::WARN);
    }
}

fn column(c: &mut Ctx, w: &mut World, app: &mut App, _act: &mut Actions) {
    let r = area();
    draw_rectangle(r.x, r.y, r.w, r.h, col::PANEL);
    draw_line(r.x, 0.0, r.x, r.h, 1.0, col::EDGE);
    let x = r.x + (PANEL_W - BTN) * 0.5;
    let mut y = 6.0;

    // What's picked.
    let sw = Rect::new(x + 1.0, y, BTN - 2.0, 30.0);
    let k = rgb(app.paint_color());
    rrect(sw.x, sw.y, sw.w, sw.h, 5.0, k);
    rrect_lines(sw.x, sw.y, sw.w, sw.h, 5.0, 1.0, Color::new(1.0, 1.0, 1.0, if c.hover(sw) { 0.5 } else { 0.18 }));
    if app.mode != Mode::Paint {
        let ic = match app.mode {
            Mode::Erase => Icon::Erase,
            Mode::Heat => Icon::Heat,
            Mode::Pressure => Icon::Pressure,
            Mode::Crush => Icon::Crush,
            Mode::Axle => Icon::Axle,
            Mode::Wire => Icon::Wire,
            _ => Icon::Cool,
        };
        rrect(sw.x, sw.y, sw.w, sw.h, 5.0, Color::new(0.07, 0.075, 0.1, 0.85));
        draw_icon(sw, ic, WHITE, col::PANEL);
    }
    if c.click(sw) {
        app.mode = Mode::Paint;
    }
    let tip = if app.mode == Mode::Paint { brush_tip(app) } else { vec!["Click to paint again".into()] };
    if c.hover(sw) && !c.down {
        c.tip = Some(tip);
    }
    y += 30.0 + 8.0;

    // Right-click erase: the right mouse button erases again.
    if c.hover(Rect::new(x, y, BTN, BTN)) && is_mouse_button_pressed(MouseButton::Right) {
        app.right = EMPTY;
    }
    let sep = |y: f32| draw_line(r.x + 9.0, y, r.x + r.w - 9.0, y, 1.0, col::EDGE);
    let mut btn = |c: &mut Ctx, ic: Icon, on: bool, tip: &str| {
        let r = Rect::new(x, y, BTN, BTN);
        y += BTN + 2.0;
        let hit = c.icon(r, ic, on);
        c.tip(r, &[tip]);
        hit
    };
    for (m, ic, tip) in [(Mode::Erase, Icon::Erase, "Erase  X   (or right mouse)"), (Mode::Heat, Icon::Heat, "Heat  H"), (Mode::Cool, Icon::Cool, "Cool  C"), (Mode::Pressure, Icon::Pressure, "Pressure  P: left pumps gas in, right takes it out"), (Mode::Crush, Icon::Crush, "Crush  K: left crushes solids to powder (ore to its mineral and gravel), right presses powder solid"), (Mode::Axle, Icon::Axle, "Mechanics  J"), (Mode::Wire, Icon::Wire, "Wires  W: link sensors to devices, set and turn them")] {
        if btn(c, ic, app.mode == m, tip) {
            app.mode = if app.mode == m { Mode::Paint } else { m };
            app.select = false;
        }
    }
    sep(y + 3.0);

    // Material categories.
    for (k, (g, name)) in mat::GROUPS.iter().enumerate() {
        let r = Rect::new(x, group_y(k), BTN, BTN);
        let has = app.mode == Mode::Paint && app.group() == *g;
        if c.icon(r, Icon::Group(*g), app.open == Some(k)) {
            app.open = if app.open == Some(k) { None } else { Some(k) };
        }
        if has {
            // A dot marks the category of what's picked.
            disc(r.x + r.w + 2.5, r.y + r.h * 0.5, 2.0, col::ACCENT);
        }
        if app.open.is_none() {
            c.tip(r, &[&format!("{name}  {}", k + 1)]);
        }
    }

    // The layer being drawn on (L): four little tabs, the world first.
    let n = forge_sim::world::LAYERS;
    let lh = 9.0;
    let ly = r.h - BTN - 14.0 - n as f32 * (lh + 2.0);
    for k in 0..n {
        let lr = Rect::new(x + 3.0, ly + k as f32 * (lh + 2.0), BTN - 6.0, lh);
        let on = w.edit as usize == k;
        let hov = c.hover(lr);
        let fill = if on { col::ACCENT } else if hov { col::HOVER } else { col::EDGE };
        rrect(lr.x, lr.y, lr.w, lr.h, 2.0, fill);
        if c.click(lr) {
            w.edit = k as u8;
        }
        c.tip(lr, &[LAYER_NAMES[k], if k == 0 { "what you see from outside" } else { "inside the world: same air, heat passes where layers overlap" }, "L, Shift+L"]);
    }

    // The menu, at the bottom.
    let mr = Rect::new(x, r.h - BTN - 6.0, BTN, BTN);
    if c.icon(mr, Icon::Menu, app.menu) {
        app.open_menu(None);
    }
    c.tip(mr, &["Settings, scenes, saves  Esc"]);
}

fn flyout(c: &mut Ctx, app: &mut App, gk: usize) {
    let (g, name) = mat::GROUPS[gk];
    let r = fly_rect(app, gk);
    rrect(r.x + 2.0, r.y + 3.0, r.w, r.h, 6.0, Color::new(0.0, 0.0, 0.0, 0.35));
    rrect(r.x, r.y, r.w, r.h, 6.0, col::PANEL);
    rrect_lines(r.x, r.y, r.w, r.h, 6.0, 1.0, col::EDGE);
    c.text(name, r.x + 10.0, r.y + 6.0, FS_S, col::FAINT);
    if g == Group::Alloys {
        return alloy_flyout(c, app, r);
    }
    let mats = mat::in_group(g);
    let cols = fly_cols(app, g);
    let rows = mats.len().div_ceil(cols);
    let mut picked = false;
    for (k, &m) in mats.iter().enumerate() {
        let (col_x, y) = (r.x + (k / rows) as f32 * FLY_W, r.y + 24.0 + (k % rows) as f32 * ROW);
        let rr = Rect::new(col_x + 4.0, y, FLY_W - 8.0, ROW - 1.0);
        let on = app.material == m && app.mode == Mode::Paint;
        let hov = c.hover(rr);
        if on || hov {
            rrect(rr.x, rr.y, rr.w, rr.h, 3.0, if on { col::ON } else { col::HOVER });
        }
        let shown = app.shown(m);
        rrect(rr.x + 5.0, rr.y + 4.0, 11.0, 11.0, 2.0, rgb(mat::get(shown).color));
        let (t, _) = c.gui.fit(mat::get(m).name, rr.w - 26.0, FS_S + 1.0);
        c.text(&t, rr.x + 22.0, rr.y + 3.0, FS_S + 1.0, if on { WHITE } else { col::TEXT });
        if c.click(rr) {
            app.pick(m);
            picked = true;
        }
        // Right-click: the right mouse button's material (as in TPT).
        if hov && is_mouse_button_pressed(MouseButton::Right) {
            app.right = shown;
            picked = true;
        }
        if app.right == shown {
            c.text("R", rr.x + rr.w - 14.0, rr.y + 3.0, FS_S, col::ACCENT);
        }
        if hov && !c.down {
            c.tip = Some(material_tip(shown, app));
        }
    }
    let y = r.y + 24.0 + rows as f32 * ROW + 4.0;
    c.x = r.x + 10.0;
    c.w = r.w - 20.0;
    c.y = y;
    if g == Group::Metals && c.toggle("Molten", &mut app.molten) && app.molten {
        app.powdered = false;
        app.vapour = false;
    }
    if g == Group::Metals && c.toggle("Vapour", &mut app.vapour) && app.vapour {
        app.powdered = false;
        app.molten = false;
    }
    if matches!(g, Group::Metals | Group::Solids) && c.toggle("Powdered", &mut app.powdered) && app.powdered {
        app.molten = false;
        app.vapour = false;
    }
    if matches!(app.material, mat::METAL_SALT | mat::METAL_SALT_SOL) && mat::get(app.material).group == g {
        use forge_sim::salts::{self, Cat};
        let crystal = app.material == mat::METAL_SALT;
        // The ions: click one, then what it's paired with.
        let cs: Vec<Cat> = salts::picker_cations().into_iter().filter(|&c| !salt_anions(c, crystal).is_empty()).collect();
        if !cs.contains(&app.salt_cat) {
            app.salt_cat = cs.iter().copied().find(|&c| c == Cat::M(1, false)).unwrap_or(cs[0]);
        }
        let labels: Vec<String> = cs.iter().map(|&c| salts::cat_formula(c)).collect();
        let refs: Vec<&str> = labels.iter().map(|s| s.as_str()).collect();
        let on = cs.iter().position(|&c| c == app.salt_cat);
        if let Some(k) = c.chips(&refs, on, SALT_COLS, 18.0) {
            app.salt_cat = cs[k];
        }
        c.y += 4.0;
        let ans = salt_anions(app.salt_cat, crystal);
        if !ans.contains(&app.salt_acid) {
            app.salt_acid = ans[0];
        }
        let labels: Vec<&str> = ans.iter().map(|&a| anion_label(a)).collect();
        let on = ans.iter().position(|&a| a == app.salt_acid);
        if let Some(k) = c.chips(&labels, on, 3, 18.0) {
            app.salt_acid = ans[k];
        }
        let name = format!("{} · {}", salt_label(app.salt_pair()), salts::formula_text(app.salt_pair()));
        c.text(&name, c.x, c.y + 2.0, FS_S, col::FAINT);
        c.y += 18.0;
    }
    if app.material == mat::ORE && g == Group::Ores {
        use forge_sim::minerals::{elements, of_element, MINERALS};
        // The elements in it (as many as you like), or Random.
        let els = elements();
        let ons: Vec<bool> = (0..els.len()).map(|k| !app.ore_random && app.ore_els >> k & 1 == 1).collect();
        let hit = c.toggles(&els, &ons, ORE_COLS, 18.0);
        if c.toggles(&["Random"], &[app.ore_random], 1, 18.0).is_some() {
            app.ore_random = !app.ore_random;
        }
        if let Some(k) = hit {
            {
                if app.ore_random {
                    app.ore_random = false;
                    app.ore_els = 0;
                }
                app.ore_els ^= 1 << k;
                if app.ore_els == 0 {
                    app.ore_els = 1 << k;
                }
                app.ore_mineral = None;
            }
        }
        // One element: which of its minerals (or any).
        if let Some(ks) = ore_minerals(app) {
            c.y += 4.0;
            let names: Vec<&str> = std::iter::once("Any").chain(ks.iter().map(|&k| if MINERALS[k].name.starts_with("Native") { "Native" } else { MINERALS[k].name })).collect();
            let sel = app.ore_mineral.and_then(|m| ks.iter().position(|&k| k == m)).map_or(0, |p| p + 1);
            if let Some(p) = c.chips(&names, Some(sel), 2, 18.0) {
                app.ore_mineral = if p == 0 { None } else { Some(ks[p - 1]) };
            }
        }
        let _ = of_element;
        c.y += 4.0;
        c.slider("Grade", &mut app.ore_grade, 1.0 / 16.0, 1.0, false, |v| format!("{:.0} % mineral", (v * 16.0).round() / 16.0 * 100.0));
        let name = app.ore_label();
        c.text(&name, c.x, c.y + 2.0, FS_S, col::FAINT);
        c.y += 18.0;
    }
    if matches!(g, Group::Devices | Group::Sensors) {
        let celsius = app.celsius;
        let ft = move |v: f32| if celsius { format!("{:.0} °C", v - 273.15) } else { format!("{v:.0} K") };
        match app.material {
            mat::HEATER => {
                c.slider("Holds", &mut app.heater_t, 300.0, forge_sim::world::T_MAX, false, ft);
            }
            mat::DETECTOR | mat::AIR_THERMOMETER => {
                c.slider("On above", &mut app.sensor_t, 250.0, 3000.0, false, ft);
            }
            mat::PRESSURE_SENSOR => {
                c.slider("On above", &mut app.press_set, 0.05, 100.0, true, |v| format!("{v:.2} atm"));
            }
            mat::FLOW_SENSOR => {
                c.slider("On above", &mut app.flow_set, 1.0, 1000.0, true, |v| format!("{v:.0} cm/s"));
            }
            mat::CLOCK => {
                c.slider("Every", &mut app.clock_s, 0.1, 20.0, true, |v| format!("{v:.2} s"));
            }
            mat::PORT => {
                c.slider("Out on", &mut app.port_to, 0.0, 3.0, false, |v| LAYER_NAMES[v.round().clamp(0.0, 3.0) as usize].to_string());
            }
            mat::COOLER => {
                c.slider("Holds", &mut app.cooler_t, 4.0, 290.0, false, ft);
            }
            mat::FAN | mat::PUMP => {
                c.text("Blows", c.x, c.y + 7.0, FS_S + 1.0, col::DIM);
                for d in 0..4u8 {
                    let br = Rect::new(c.x + 50.0 + d as f32 * 27.0, c.y, 25.0, 25.0);
                    if c.icon(br, Icon::Arrow(d), app.dir == d) {
                        app.dir = d;
                    }
                }
            }
            mat::SPAWNER => c.text("copies what touches it first", c.x, c.y + 2.0, FS_S, col::FAINT),
            _ => {}
        }
    }
    if g == Group::Liquids && forge_sim::solution::is_solution(app.material) {
        let m = app.material;
        c.slider("Strength", &mut app.strength, 0.05, 1.0, false, move |v| forge_sim::solution::strength_label(m, v));
    }
    if g == Group::Filters {
        let celsius = app.celsius;
        let ft = move |v: f32| if celsius { format!("{:.0} °C", v - 273.15) } else { format!("{v:.0} K") };
        match app.material {
            mat::HOT_FILTER => {
                c.slider("Passes above", &mut app.filter_t, 100.0, 3000.0, false, ft);
            }
            mat::COLD_FILTER => {
                c.slider("Passes below", &mut app.filter_t, 100.0, 3000.0, false, ft);
            }
            mat::CHECK_VALVE => {
                c.text("Lets by", c.x, c.y + 7.0, FS_S + 1.0, col::DIM);
                for d in 0..4u8 {
                    let br = Rect::new(c.x + 50.0 + d as f32 * 27.0, c.y, 25.0, 25.0);
                    if c.icon(br, Icon::Arrow(d), app.dir == d) {
                        app.dir = d;
                    }
                }
            }
            _ => {}
        }
    }
    // Picking something without options closes the list.
    if picked && options_h(app, g) == 0.0 {
        app.open = None;
    }
}

// ---------------------------------------------------------------- menu

const KEYS: [(&str, &str); 35] = [
    ("Esc", "this menu"),
    ("1 – 9", "material categories"),
    ("Left / right mouse", "draw / erase (right-click a material to set)"),
    ("Shift+drag", "line (snaps near 45°; Alt: always)"),
    ("Ctrl+drag", "box (Alt: square)"),
    ("Ctrl+Shift+click", "flood fill"),
    ("Middle, Alt+click", "pick up a material"),
    ("Tab", "circle, square, triangle brush"),
    ("Scroll, middle-drag", "zoom (to the cursor), move the view"),
    ("Home", "the whole world in view"),
    ("Ctrl+scroll, [ ]", "brush size (Alt+[ ]: by one)"),
    ("Shift / Alt+scroll", "brush width / height"),
    ("D", "measure (drag; Ctrl: a box)"),
    ("L, Shift+L", "next / previous layer"),
    ("S", "select"),
    ("Space, F", "pause, one step"),
    ("- =", "slower, faster"),
    ("X H C", "erase, heat, cool"),
    ("O", "paint over things"),
    ("Z", "zoom window (click to lock)"),
    ("Ctrl+Z, Ctrl+Y", "undo, redo"),
    ("Ctrl+C X V", "copy, cut, paste"),
    ("R", "turn the selection or paste"),
    ("Shift+R, Ctrl+Shift+R", "mirror it"),
    ("M", "make it move / fix it"),
    ("Shift+M", "a piston (J, Slide: set its line)"),
    ("J", "mechanics (Tab: move, axle, motor, slide)"),
    ("W", "wires: link sensors to devices; scroll over one: its setting, R: turn it"),
    ("Ctrl+S, Ctrl+O", "save; the saves window"),
    ("Delete", "clear (or delete the selection)"),
    ("G E A", "gravity, edges, atmosphere"),
    ("V, U", "view; °C or K"),
    ("F3, F11", "show fps, fullscreen"),
    ("Ctrl+Q", "quit"),
    ("Ctrl+A", "select everything"),
];

fn menu(c: &mut Ctx, w: &mut World, app: &mut App, act: &mut Actions) {
    if app.tab == Tab::Saves {
        saves_window(c, app, act);
        return;
    }
    let (sw, sh) = (screen_width(), screen_height());
    draw_rectangle(0.0, 0.0, sw, sh, Color::new(0.0, 0.0, 0.0, 0.45));
    // (Wider for the key list.)
    let mw: f32 = if app.tab == Tab::Keys { 820.0 } else { 560.0 };
    let (mw, mh) = (mw.min(sw - 20.0), 470.0f32.min(sh - 20.0));
    let m = Rect::new(((sw - mw) * 0.5).round(), ((sh - mh) * 0.5).round(), mw, mh);
    rrect(m.x, m.y, m.w, m.h, 8.0, col::PANEL);
    rrect_lines(m.x, m.y, m.w, m.h, 8.0, 1.0, col::EDGE);
    // A press outside closes it.
    if c.pressed && !m.contains(c.mouse) {
        app.menu = false;
        return;
    }

    // Tabs down the left; resume and quit under them.
    let tx = m.x + 10.0;
    c.text("FORGE", tx + 4.0, m.y + 12.0, FS + 1.0, col::ACCENT);
    let mut y = m.y + 40.0;
    for (t, name) in TABS {
        let r = Rect::new(tx, y, 110.0, 24.0);
        let on = app.tab == t;
        let hov = c.hover(r);
        if on || hov {
            rrect(r.x, r.y, r.w, r.h, 4.0, if on { col::ON } else { col::HOVER });
        }
        c.text(name, r.x + 10.0, r.y + 5.0, FS, if on { WHITE } else { col::TEXT });
        if c.click(r) {
            app.tab = t;
            app.scroll = 0.0;
            if t == Tab::Saves {
                app.saves.refresh();
            }
        }
        y += 27.0;
    }
    let rr = Rect::new(tx, m.y + m.h - 64.0, 110.0, 24.0);
    if c.chip(rr, "Resume", false) {
        app.menu = false;
    }
    let qr = Rect::new(tx, m.y + m.h - 36.0, 110.0, 24.0);
    if c.chip(qr, "Quit", false) {
        act.quit = true;
    }
    draw_line(m.x + 130.0, m.y + 12.0, m.x + 130.0, m.y + m.h - 12.0, 1.0, col::EDGE);

    // The page.
    let page = Rect::new(m.x + 146.0, m.y + 14.0, m.w - 162.0, m.h - 28.0);
    c.x = page.x;
    c.w = page.w;
    c.y = page.y;
    c.clip = page;
    match app.tab {
        Tab::World => {
            let g = Gravity::ALL.iter().position(|&g| g == w.settings.gravity).unwrap_or(0);
            if let Some(k) = c.labelled_chips("Gravity", &["Down", "Radial", "Off"], g) {
                w.settings.gravity = Gravity::ALL[k];
            }
            let e = Edges::ALL.iter().position(|&e| e == w.settings.edges).unwrap_or(0);
            if let Some(k) = c.labelled_chips("Edges", &["Void", "Solid", "Wrap"], e) {
                w.settings.edges = Edges::ALL[k];
            }
            let at = Atmosphere::ALL.iter().position(|&a| a == w.settings.atmosphere).unwrap_or(0);
            c.text("Atmosphere", c.x, c.y + 4.0, FS_S + 1.0, col::DIM);
            let (x0, w0, y0) = (c.x, c.w, c.y);
            c.x += 84.0;
            c.w -= 84.0;
            if let Some(k) = c.chips(&["Air", "Oxygen", "Nitrogen", "Argon", "CO₂", "Vacuum"], Some(at), 3, 20.0)
                && k != at
            {
                act.atmosphere = Some(Atmosphere::ALL[k]);
            }
            let bw = (c.w - 2.0 * GAP) / 3.0;
            for (k, a) in Atmosphere::ALL.iter().enumerate() {
                let r = Rect::new(c.x + (k % 3) as f32 * (bw + GAP), y0 + (k / 3) as f32 * 23.0, bw, 20.0);
                c.tip(r, &[a.name(), a.desc()]);
            }
            c.x = x0;
            c.w = w0;
            c.y += 8.0;
            let celsius = app.celsius;
            c.slider("Ambient temperature", &mut w.settings.ambient, 3.0, 1273.0, false, |v| if celsius { format!("{:.0} °C", v - 273.15) } else { format!("{v:.0} K") });
            let (x0, y0, w0) = (c.x, c.y, c.w);
            c.slider("Ambient pressure", &mut w.settings.pressure, P_RANGE.0, P_RANGE.1, true, |v| format!("{v:.2} atm"));
            c.tip(Rect::new(x0, y0, w0, 28.0), &[
                "Ambient pressure",
                "How much gas there is. Thin air: weaker pushes on pistons, less heat held, weaker flames, water boiling cooler. Changes every gas in the world at once, sealed ones too.",
            ]);
            let y0 = c.y;
            c.slider("Speed of sound", &mut w.settings.sound, SOUND_RANGE.0, SOUND_RANGE.1, true, |v| format!("{:.1} m/s", v * mat::DX));
            c.tip(Rect::new(x0, y0, w0, 28.0), &[
                "Speed of sound",
                "How stiff the gas is. Lower: moving gas and pistons squeeze it more, and pressure waves travel slowly enough to watch. Gas can go up to 1.5 times it. (Real air's is 340 m/s; the sim's is slowed down: higher is slower to run.)",
            ]);
            c.slider("Heat speed", &mut w.settings.heat_speed, 1.0, 200.0, true, |v| format!("×{v:.0}"));
            c.toggle("Gas carries heat", &mut w.settings.gas_heat);
            c.toggle("Thermal radiation", &mut w.settings.radiation);
            // Gases as flows or particles (to particles, the gases in the
            // air go: asked first, if there are any).
            let gr = Rect::new(c.x, c.y, c.w, 18.0);
            let mut flow = w.settings.gas_flow;
            let label = if app.gas_sure { "Gases as flows: click again to clear the gases in the air" } else { "Gases as flows" };
            if c.toggle(label, &mut flow) {
                if !flow && !app.gas_sure && !w.sp.odd_cells().is_empty() {
                    app.gas_sure = true;
                } else {
                    app.gas_sure = false;
                    act.gas_flow = Some(flow);
                }
            } else if c.pressed && !c.hover(gr) {
                app.gas_sure = false;
            }
            c.tip(gr, &[
                "Gases as flows",
                "On: carbon dioxide, hydrogen, chlorine, steam and the other common gases are part of the air, carried and mixed by it, seeping through powders, reacting where they meet.",
                "Off: gases as particles, cells of their own. Faster.",
                "Switching to particles clears the gases in the air (plain atmosphere in their place). Switching to flows turns gas cells into gas in the air.",
            ]);
            c.y += 8.0;
            let bw = (c.w - GAP) / 2.0;
            if c.chip(Rect::new(c.x, c.y, bw, 24.0), "All to ambient temperature", false) {
                act.reset_temps = true;
            }
            if c.chip(Rect::new(c.x + bw + GAP, c.y, bw, 24.0), "All to normal pressure", false) {
                act.reset_pressure = true;
            }
            c.y += 24.0 + GAP;
            if c.chip(Rect::new(c.x, c.y, bw, 24.0), "Clear the world", false) {
                act.clear = true;
                app.menu = false;
            }
        }
        Tab::Scenes => {
            // (More than fit: the list scrolls, clipped to the page.)
            let list = Rect::new(c.x, c.y, c.w, page.y + page.h - c.y);
            let rows = scenes::SCENES.len() as f32 * 43.0 - 3.0;
            // (By whole rows, so every row shown is whole: drawing isn't
            // clipped.)
            let most = ((rows - list.h).max(0.0) / 43.0).ceil() * 43.0;
            let wheel = mouse_wheel().1;
            if c.hover(list) && wheel != 0.0 {
                app.scroll = (app.scroll - wheel.signum() * 43.0).clamp(0.0, most);
            }
            app.scroll = app.scroll.min(most);
            c.clip = list;
            for (k, (name, desc)) in scenes::SCENES.iter().enumerate() {
                let r = Rect::new(c.x, list.y + k as f32 * 43.0 - app.scroll, c.w, 40.0);
                if r.y < list.y - 0.5 || r.y + r.h > list.y + list.h + 0.5 {
                    continue;
                }
                let hov = c.hover(r);
                if hov {
                    rrect(r.x, r.y, r.w, r.h, 4.0, col::HOVER);
                }
                c.text(name, r.x + 8.0, r.y + 4.0, FS, col::TEXT);
                let (d, _) = c.gui.fit(desc, r.w - 16.0, FS_S);
                c.text(&d, r.x + 8.0, r.y + 22.0, FS_S, col::FAINT);
                if c.click(r) {
                    act.scene = Some(k);
                    app.menu = false;
                }
            }
            c.clip = page;
            if most > 0.0 {
                // A scroll bar at the page's edge.
                let bar = list.h * list.h / (most + list.h);
                let by = list.y + (list.h - bar) * app.scroll / most;
                rrect(list.x + list.w + 4.0, by, 3.0, bar, 1.5, col::HOVER);
            }
        }
        // (Its own window: saves_window.)
        Tab::Saves => {}
        Tab::Drawing => {
            let mut d = app.brush * 2.0 * mat::DX * 100.0;
            if c.slider("Brush size", &mut d, 0.5, 40.0, true, |v| format!("{:.1} cm", v)) {
                app.brush = (d / (2.0 * mat::DX * 100.0)).max(0.5);
                app.brush_y = app.brush;
            }
            c.slider("Heating and cooling rate", &mut app.heat_rate, 20.0, 5000.0, true, |v| format!("{:.0} °/s", v));
            c.slider("Pressure tool rate", &mut app.pressure_rate, 0.1, 50.0, true, |v| format!("{:.1} atm/s", v));
            c.toggle("Paint over things", &mut app.replace);
            let k = Tip::ALL.iter().position(|&t| t == app.tip).unwrap_or(0);
            if let Some(k) = c.labelled_chips("Brush (Tab)", &["Circle", "Square", "Triangle"], k) {
                app.tip = Tip::ALL[k];
            }
        }
        Tab::Display => {
            let v = View::ALL.iter().position(|&v| v == app.view).unwrap_or(0);
            let views: Vec<&str> = View::ALL.iter().map(|v| v.name()).collect();
            c.text("View", c.x, c.y + 4.0, FS_S + 1.0, col::DIM);
            let (x0, w0) = (c.x, c.w);
            c.x += 84.0;
            c.w -= 84.0;
            if let Some(k) = c.chips(&views, Some(v), 4, 20.0) {
                app.view = View::ALL[k];
            }
            c.x = x0;
            c.w = w0;
            c.y += 3.0;
            let speeds = [0.25, 0.5, 1.0, 2.0, 4.0];
            let s = speeds.iter().position(|&s| s == app.speed).unwrap_or(2);
            c.text("Speed", c.x, c.y + 4.0, FS_S + 1.0, col::DIM);
            c.x += 84.0;
            c.w -= 84.0;
            if let Some(k) = c.chips(&["¼", "½", "1", "2", "4"], Some(s), 5, 20.0) {
                app.speed = speeds[k];
            }
            c.x = x0;
            c.w = w0;
            c.y += 3.0;
            if let Some(k) = c.labelled_chips("Units", &["°C", "K"], if app.celsius { 0 } else { 1 }) {
                app.celsius = k == 0;
            }
            c.toggle("Show frame rate", &mut app.show_fps);
            c.toggle("Paused", &mut app.paused);
        }
        Tab::Keys => {
            // Two columns.
            let half = KEYS.len().div_ceil(2);
            let (x0, y0, cw) = (c.x, c.y, c.w * 0.5);
            let kw = |r: std::ops::Range<usize>| KEYS[r].iter().map(|(k, _)| c.gui.text_width(k, FS_S)).fold(0.0, f32::max) + 12.0;
            let (k0, k1) = (kw(0..half), kw(half..KEYS.len()));
            for (n, (k, d)) in KEYS.iter().enumerate() {
                let (x, y) = (x0 + if n < half { 0.0 } else { cw }, y0 + (n % half) as f32 * 19.0);
                c.text(k, x, y, FS_S, col::TEXT);
                let (d, _) = c.gui.fit(d, cw - if n < half { k0 } else { k1 } - 8.0, FS_S);
                c.text(&d, x + if n < half { k0 } else { k1 }, y, FS_S, col::DIM);
            }
            c.y = y0 + half as f32 * 19.0;
        }
    }
    c.clip = Rect::new(0.0, 0.0, sw, sh);
}

const SAVES_BG: Color = Color::new(0.05, 0.05, 0.07, 1.0);

/// A save's row in the saves window (px).
const SAVE_ROW: f32 = 84.0;

/// The saves, in a window of their own (as Nozzle Lab's): a name to save
/// under, and each save with a picture, what it is and when; a click on
/// Load (or a double click) loads it, Delete twice deletes it.
fn saves_window(c: &mut Ctx, app: &mut App, act: &mut Actions) {
    use crate::savelist::{THUMB, age};
    use forge_sim::save;
    app.saves.poll();
    let (sw, sh) = (screen_width(), screen_height());
    draw_rectangle(0.0, 0.0, sw, sh, Color::new(0.0, 0.0, 0.0, 0.55));
    let (ww, wh) = (600.0f32.min(sw - 40.0), 620.0f32.min(sh - 40.0));
    let r = Rect::new(((sw - ww) * 0.5).round(), ((sh - wh) * 0.5).round(), ww, wh);
    rrect(r.x, r.y, r.w, r.h, 8.0, col::PANEL);
    rrect_lines(r.x, r.y, r.w, r.h, 8.0, 1.0, col::EDGE);
    c.text("Saves", r.x + 18.0, r.y + 14.0, FS + 5.0, col::TEXT);
    let close = Rect::new(r.x + r.w - 40.0, r.y + 10.0, 28.0, 26.0);
    if c.chip(close, "×", false) || (c.pressed && !r.contains(c.mouse)) {
        app.menu = false;
        app.typing = false;
        return;
    }
    c.tip(close, &["Close  Esc"]);

    // The name box, and Save (Replace, if a save has that name).
    let name = save::clean(&app.save_name);
    let there = !name.is_empty() && app.saves.entries.iter().any(|e| e.name == name);
    let bw = 90.0;
    let nb = Rect::new(r.x + 18.0, r.y + 48.0, r.w - 36.0 - bw - 6.0, 26.0);
    let sb = Rect::new(nb.x + nb.w + 6.0, nb.y, bw, 26.0);
    let over_box = c.hover(nb);
    rrect(nb.x, nb.y, nb.w, nb.h, 3.0, if app.typing { SAVES_BG } else if over_box { col::HOVER } else { col::WIDGET });
    if app.typing {
        rrect_lines(nb.x, nb.y, nb.w, nb.h, 3.0, 1.5, col::ACCENT);
    }
    if app.save_name.is_empty() && !app.typing {
        c.text("Name (none: the date and time)", nb.x + 8.0, nb.y + 6.5, FS, col::FAINT);
    } else {
        // (The end of it, if it's too long to show.)
        let mut shown: &str = &app.save_name;
        while c.tw(shown, FS) > nb.w - 18.0 && !shown.is_empty() {
            let mut cs = shown.chars();
            cs.next();
            shown = cs.as_str();
        }
        let tw = c.tw(shown, FS);
        c.text(shown, nb.x + 8.0, nb.y + 6.5, FS, col::TEXT);
        if app.typing && get_time().fract() < 0.6 {
            draw_line(nb.x + 9.0 + tw, nb.y + 5.0, nb.x + 9.0 + tw, nb.y + nb.h - 5.0, 1.5, col::TEXT);
        }
    }
    c.tip(nb, &["Click to name it; Enter saves"]);
    let mut save_now = c.chip(sb, if there { "Replace" } else { "Save" }, false);
    c.tip(sb, &[if there { "Save over the one of this name" } else { "Save this world" }, "Ctrl+S"]);
    let typed = std::mem::take(&mut app.typed);
    if c.pressed && over_box && !app.typing {
        // (Typing from the next frame on.)
        app.typing = true;
    } else if c.pressed && !over_box && !c.hover(sb) {
        app.typing = false;
    }
    if app.typing {
        for &ch in &typed {
            if !ch.is_control() && app.save_name.chars().count() < 60 {
                app.save_name.push(ch);
            }
        }
        if is_key_pressed(KeyCode::Backspace) {
            app.save_name.pop();
        }
        if is_key_pressed(KeyCode::Enter) || is_key_pressed(KeyCode::KpEnter) {
            save_now = true;
        }
    }
    if save_now {
        act.save = true;
        app.typing = false;
    }
    c.text("Ctrl+S saves under this name at once; Ctrl+O opens this window.", r.x + 18.0, nb.y + nb.h + 9.0, FS_S, col::FAINT);
    let ly = nb.y + nb.h + 26.0;

    // The list, scrolled, drawn inside its box only.
    let list = Rect::new(r.x + 10.0, ly + 6.0, r.w - 20.0, r.y + r.h - ly - 16.0);
    rrect(list.x, list.y, list.w, list.h, 4.0, SAVES_BG);
    if app.saves.is_empty() {
        c.text("Nothing saved yet.", list.x + 14.0, list.y + 16.0, FS, col::DIM);
    }
    let inside = c.hover(list);
    let wheel = mouse_wheel().1;
    if inside && wheel != 0.0 {
        app.scroll -= wheel.signum() * SAVE_ROW;
    }
    let most = (app.saves.entries.len() as f32 * SAVE_ROW - list.h).max(0.0);
    app.scroll = app.scroll.clamp(0.0, most);
    let dpi = screen_dpi_scale();
    scissor(Some(((list.x * dpi) as i32, (list.y * dpi) as i32, (list.w * dpi) as i32, (list.h * dpi) as i32)));
    let keep = c.clip;
    c.clip = list;
    let double = c.pressed && inside && double_click(c.mouse);
    // (A press anywhere but on a Delete button drops the question: the
    // button's click comes on letting go, after the press.)
    let mut sure = app.confirm.clone();
    let mut on_del = false;
    let (mut load, mut delete) = (None, None);
    for e in app.saves.entries.iter() {
        let k = app.saves.entries.iter().position(|x| x.path == e.path).unwrap_or(0);
        let y = list.y + k as f32 * SAVE_ROW - app.scroll;
        if y + SAVE_ROW < list.y || y > list.y + list.h {
            continue;
        }
        let row = Rect::new(list.x, y, list.w, SAVE_ROW);
        let over = c.hover(row);
        let current = app.loaded.as_ref() == Some(&e.path);
        if over || current {
            draw_rectangle(row.x, row.y, row.w, row.h, if current { Color::new(0.12, 0.2, 0.32, 1.0) } else { col::WIDGET });
        }
        let tr = Rect::new(row.x + 8.0, y + (SAVE_ROW - THUMB.y) * 0.5, THUMB.x, THUMB.y);
        match &e.thumb {
            Some(t) => draw_texture_ex(t, tr.x, tr.y, WHITE, DrawTextureParams { dest_size: Some(THUMB), ..Default::default() }),
            None => draw_rectangle(tr.x, tr.y, tr.w, tr.h, col::PANEL),
        }
        draw_rectangle_lines(tr.x, tr.y, tr.w, tr.h, 1.0, col::EDGE);
        let tx = tr.x + tr.w + 14.0;
        let (bw, bh) = (66.0, 24.0);
        let del = Rect::new(row.x + row.w - bw - 10.0, y + (SAVE_ROW - bh) * 0.5, bw, bh);
        let ld = Rect::new(del.x - bw - 6.0, del.y, bw, bh);
        let room = ld.x - tx - 8.0;
        let (n, _) = c.gui.fit(&e.name, room, FS + 1.0);
        c.text(&n, tx, y + 18.0, FS + 1.0, col::TEXT);
        let (i, _) = c.gui.fit(&e.info, room, FS_S);
        c.text(&i, tx, y + 38.0, FS_S, col::DIM);
        c.text(&age(e.when), tx, y + 54.0, FS_S, col::FAINT);
        let asked = app.confirm.as_ref() == Some(&e.path);
        let hit_load = c.chip(ld, "Load", false);
        c.tip(ld, &["Load it (Ctrl+Z brings back this world)"]);
        rrect(del.x, del.y, del.w, del.h, 3.0, if asked { col::BAD } else { c.fill_for(del, false) });
        let label = if asked { "Sure?" } else { "Delete" };
        let lw = c.tw(label, FS_S + 1.0);
        c.text(label, del.x + (del.w - lw) * 0.5, del.y + 5.0, FS_S + 1.0, if asked { WHITE } else { col::TEXT });
        c.tip(del, &["Delete this save (click twice)"]);
        on_del |= c.pressed && c.hover(del);
        let hit_del = c.click(del);
        if hit_del {
            if asked { delete = Some(e.path.clone()) } else { sure = Some(e.path.clone()) }
        } else if hit_load || (over && double && !c.hover(del) && !c.hover(ld)) {
            load = Some(e.path.clone());
        }
    }
    scissor(None);
    c.clip = keep;
    if most > 0.0 {
        let bar = list.h * list.h / (most + list.h);
        draw_rectangle(list.x + list.w - 4.0, list.y + (list.h - bar) * app.scroll / most, 3.0, bar, col::HOVER);
    }
    if c.pressed && !on_del && sure == app.confirm {
        sure = None;
    }
    app.confirm = sure;
    if delete.is_some() {
        app.confirm = None;
        act.delete = delete;
    }
    if let Some(p) = load {
        act.load = Some(p);
        app.menu = false;
        app.typing = false;
    }
}

/// Drawing kept to a screen rectangle (pixels), or not.
fn scissor(r: Option<(i32, i32, i32, i32)>) {
    let mut gl = unsafe { get_internal_gl() };
    gl.flush();
    gl.quad_gl.scissor(r);
}

/// A second press soon after the first, about where it was.
fn double_click(at: Vec2) -> bool {
    use std::sync::Mutex;
    static LAST: Mutex<(f64, Vec2)> = Mutex::new((-1.0, Vec2::ZERO));
    let now = get_time();
    let mut l = LAST.lock().unwrap();
    let double = now - l.0 < 0.5 && at.distance(l.1) < 8.0;
    *l = if double { (-1.0, at) } else { (now, at) };
    double
}
