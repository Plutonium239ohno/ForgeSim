//! The control panel: materials and tools, the world's settings (gravity,
//! edges, atmosphere, ambient temperature), views.

use crate::render::View;
use forge_sim::mat::{self, Mat};
use forge_sim::scenes;
use forge_sim::world::{Atmosphere, Edges, Gravity, World};
use macroquad::prelude::*;
use sim_core::gui::{Gui, Scale, col};

pub const PANEL_W: f32 = 360.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tool {
    Paint,
    Erase,
    Heat,
    Cool,
}

pub const TOOLS: [(Tool, &str); 4] = [(Tool::Paint, "Paint"), (Tool::Erase, "Erase"), (Tool::Heat, "Heat"), (Tool::Cool, "Cool")];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tab {
    Materials,
    World,
    View,
}

pub struct App {
    pub panel_open: bool,
    pub tab: Tab,
    pub paused: bool,
    pub step_once: bool,
    /// Simulation steps per frame (fractional: some frames do one more).
    pub speed: f32,
    pub tool: Tool,
    pub material: Mat,
    /// Brush radius (cells).
    pub brush: f32,
    /// Paint over what's there.
    pub replace: bool,
    /// Heat / cool brush strength (K/s at the centre).
    pub heat_rate: f32,
    pub view: View,
    pub celsius: bool,
    pub message: Option<(String, f64)>,
    pub step_ms: f32,
}

impl App {
    pub fn new() -> App {
        App {
            panel_open: true,
            tab: Tab::Materials,
            paused: false,
            step_once: false,
            speed: 1.0,
            tool: Tool::Paint,
            material: mat::SAND,
            brush: 4.0,
            replace: false,
            heat_rate: 400.0,
            view: View::Normal,
            celsius: true,
            message: None,
            step_ms: 0.0,
        }
    }

    pub fn say(&mut self, s: impl Into<String>) {
        self.message = Some((s.into(), get_time() + 4.0));
    }

    pub fn fmt_t(&self, t: f32) -> String {
        if self.celsius { format!("{:.0} °C", t - 273.15) } else { format!("{t:.0} K") }
    }
}

#[derive(Default)]
pub struct Actions {
    pub clear: bool,
    pub scene: Option<usize>,
    pub atmosphere: Option<Atmosphere>,
    pub reset_temps: bool,
}

pub fn area(app: &App) -> Rect {
    if app.panel_open { Rect::new(0.0, 0.0, PANEL_W, screen_height()) } else { Rect::new(8.0, 8.0, 170.0, 30.0) }
}

pub fn draw(ui: &mut Gui, w: &mut World, app: &mut App) -> Actions {
    let mut act = Actions::default();
    if !app.panel_open {
        let r = area(app);
        ui.layout(r.x, r.y, r.w);
        ui.scope("mini");
        if ui.button("Show controls  [Tab]") {
            app.panel_open = true;
        }
        return act;
    }
    let (pw, h) = (PANEL_W, screen_height());
    draw_rectangle(0.0, 0.0, pw, h, col::PANEL);
    draw_line(pw, 0.0, pw, h, 1.0, col::EDGE);
    let pad = 12.0;
    ui.layout(pad, 10.0, pw - 2.0 * pad);
    ui.scope("header");
    ui.text("FORGE SIM", pad, 10.0, 18.0, col::TEXT);
    let fps = format!("{} fps   {:.1} ms", get_fps(), app.step_ms);
    let fw = ui.text_width(&fps, 14.0);
    ui.text(&fps, pw - pad - fw, 13.0, 14.0, col::DIM);
    ui.space(30.0);
    let pause = if app.paused { "▶ Resume" } else { "Pause" };
    match ui.buttons(&[pause, "Step", "Clear", "Hide"]) {
        Some(0) => app.paused = !app.paused,
        Some(1) => app.step_once = true,
        Some(2) => act.clear = true,
        Some(3) => app.panel_open = false,
        _ => {}
    }
    ui.slider("Speed  [ / ]", &mut app.speed, 0.25, 4.0, Scale::Log, 1.0, |v| format!("×{v:.2}"));
    let mins = w.time / 60.0;
    ui.note(&format!(
        "{}  ·  {}  ·  heat time {}{}",
        w.settings.atmosphere.name(),
        app.fmt_t(w.settings.ambient),
        if mins < 2.0 { format!("{:.0} s", w.time) } else if mins < 120.0 { format!("{mins:.1} min") } else { format!("{:.1} h", mins / 60.0) },
        if app.paused { "   PAUSED" } else { "" }
    ));
    if let Some((m, _)) = &app.message {
        ui.label_col(m, col::WARN);
    }
    ui.space(4.0);
    let tabs = [(Tab::Materials, "Materials"), (Tab::World, "World"), (Tab::View, "View")];
    let labels: Vec<&str> = tabs.iter().map(|t| t.1).collect();
    let mut k = tabs.iter().position(|t| t.0 == app.tab).unwrap_or(0);
    ui.scope("tabs");
    ui.tabs(&labels, &mut k);
    app.tab = tabs[k].0;
    ui.space(4.0);
    let body = Rect::new(pad, ui.y, pw - pad - 4.0, h - ui.y - 6.0);
    ui.scope(tabs[k].1);
    ui.scroll_begin(tabs[k].1, body);
    match app.tab {
        Tab::Materials => materials_tab(ui, w, app),
        Tab::World => world_tab(ui, w, app, &mut act),
        Tab::View => view_tab(ui, app),
    }
    ui.space(16.0);
    ui.scroll_end();
    act
}

fn materials_tab(ui: &mut Gui, w: &mut World, app: &mut App) {
    let labels: Vec<&str> = TOOLS.iter().map(|t| t.1).collect();
    let mut k = TOOLS.iter().position(|t| t.0 == app.tool).unwrap_or(0);
    if ui.segmented(&labels, &mut k, 4) {
        app.tool = TOOLS[k].0;
    }
    ui.slider("Brush size  (scroll wheel)", &mut app.brush, 0.5, 30.0, Scale::Log, 4.0, |v| format!("{:.0} cm", v * 2.0));
    match app.tool {
        Tool::Paint => {
            ui.checkbox("Paint over what's there", &mut app.replace);
        }
        Tool::Heat | Tool::Cool => {
            ui.slider("Strength", &mut app.heat_rate, 20.0, 5000.0, Scale::Log, 400.0, |v| format!("{v:.0} K/s"));
        }
        Tool::Erase => {}
    }
    ui.note("Left mouse: use the tool.  Right mouse: erase.");
    for (group, mats) in mat::GROUPS {
        ui.heading(group);
        let names: Vec<String> = mats.iter().map(|&m| format!("{}##m", mat::get(m).name)).collect();
        let refs: Vec<&str> = names.iter().map(|s| s.as_str()).collect();
        let on = mats.iter().position(|&m| m == app.material && app.tool == Tool::Paint);
        let top = ui.alloc(0.0).y;
        let x0 = ui.x();
        let bw = (ui.w - 8.0) / 3.0;
        if let Some(k) = ui.button_grid(&refs, 3, on) {
            app.material = mats[k];
            app.tool = Tool::Paint;
        }
        for (k, &m) in mats.iter().enumerate() {
            let r = Rect::new(x0 + (k % 3) as f32 * (bw + 4.0), top + (k / 3) as f32 * 32.0, bw, 28.0);
            ui.tip_if_hover(r, describe(m, app));
        }
    }
    ui.heading(mat::get(app.material).name);
    for l in describe(app.material, app).into_iter().skip(1) {
        ui.note(&l);
    }
    let _ = w;
}

/// A material's description and key numbers.
fn describe(m: Mat, app: &App) -> Vec<String> {
    let x = mat::get(m);
    let mut v = vec![x.name.to_string(), x.desc.to_string()];
    let mut nums = vec![format!("{:.0} kg/m³", x.weight), format!("conducts {} W/m·K", x.k)];
    if let Some(u) = x.up {
        nums.push(format!("→ {} at {}", mat::get(u.to).name.to_lowercase(), app.fmt_t(u.t)));
    }
    if let Some(d) = x.down {
        nums.push(format!("→ {} below {}", mat::get(d.to).name.to_lowercase(), app.fmt_t(d.t)));
    }
    if let Some(b) = x.burn {
        nums.push(format!("burns from {} ({:.0} MJ/kg)", app.fmt_t(b.ignite), b.heat / 1e6));
    }
    v.push(nums.join("  ·  "));
    v
}

fn world_tab(ui: &mut Gui, w: &mut World, _app: &mut App, act: &mut Actions) {
    ui.heading("Gravity  [G]");
    let mut k = Gravity::ALL.iter().position(|&g| g == w.settings.gravity).unwrap_or(0);
    let names: Vec<&str> = Gravity::ALL.iter().map(|g| g.name()).collect();
    if ui.segmented(&names, &mut k, 3) {
        w.settings.gravity = Gravity::ALL[k];
    }
    ui.note(match w.settings.gravity {
        Gravity::Vertical => "Things fall down the screen; hot gas rises.",
        Gravity::Radial => "Everything falls towards the middle, like a small planet; hot gas rises outwards.",
        Gravity::Off => "Weightless: nothing falls, and hot gas doesn't rise, so there is no convection: a flame smothers in its own smoke.",
    });

    ui.heading("Edges  [E]");
    let mut k = Edges::ALL.iter().position(|&e| e == w.settings.edges).unwrap_or(0);
    let names: Vec<&str> = Edges::ALL.iter().map(|e| e.name()).collect();
    if ui.segmented(&names, &mut k, 3) {
        w.settings.edges = Edges::ALL[k];
    }
    ui.note(match w.settings.edges {
        Edges::Void => "Open: whatever crosses an edge is gone, fresh gas at the ambient temperature comes in, radiation escapes.",
        Edges::Solid => "Walls all round, at the ambient temperature: nothing gets out, no fresh gas comes in.",
        Edges::Wrap => "Continuous: what leaves one side comes back on the other (gas and heat too).",
    });
    if w.lost > 0 {
        ui.note(&format!("{} cells have left through the edges.", w.lost));
    }

    ui.heading("Atmosphere");
    let mut k = Atmosphere::ALL.iter().position(|&a| a == w.settings.atmosphere).unwrap_or(0);
    let names: Vec<&str> = Atmosphere::ALL.iter().map(|a| a.name()).collect();
    if ui.segmented(&names, &mut k, 3) {
        act.atmosphere = Some(Atmosphere::ALL[k]);
    }
    ui.note(w.settings.atmosphere.desc());
    let g = w.settings.atmosphere.gas();
    if !w.settings.atmosphere.is_vacuum() {
        ui.note(&format!("{:.2} kg/m³ · heat capacity {:.0} J/kg·K · conducts {:.3} W/m·K · {:.0} % oxygen", g.rho, g.cp, g.k, g.o2 * 100.0));
    }

    ui.heading("Temperature");
    let mut c = w.settings.ambient - 273.15;
    if ui.slider("Ambient", &mut c, -100.0, 600.0, Scale::Lin, 20.0, |v| format!("{v:.0} °C")) {
        w.settings.ambient = c + 273.15;
    }
    ui.note("The surroundings: gas coming in at open edges, solid edge walls, where radiation goes. New materials are painted at it.");
    if ui.button("Bring everything to the ambient temperature") {
        act.reset_temps = true;
    }
    ui.checkbox("Ambient heat (the gas holds and moves heat)", &mut w.settings.gas_heat);
    ui.note(if w.settings.gas_heat {
        "The gas is heated by hot things and carries the heat off as it flows: convection, flames, hot air up a chimney."
    } else {
        "The gas takes no heat: things only cool by radiation and by touching each other. (Fuel still needs its oxygen.)"
    });
    ui.checkbox("Thermal radiation", &mut w.settings.radiation);
    ui.slider("Heat speed", &mut w.settings.heat_speed, 1.0, 300.0, Scale::Log, 40.0, |v| format!("×{v:.0}"));
    ui.note("Heat, burning and melting run this much faster than motion: real heat takes minutes to soak through a brick.");

    ui.heading("Scenes");
    for (k, (name, desc)) in scenes::SCENES.iter().enumerate() {
        let r = ui.alloc(0.0);
        if ui.button(&format!("{name}##scene")) {
            act.scene = Some(k);
        }
        ui.tip_if_hover(Rect::new(r.x, r.y, r.w, 28.0), vec![name.to_string(), desc.to_string()]);
    }
}

fn view_tab(ui: &mut Gui, app: &mut App) {
    ui.heading("Show  [V]");
    let names: Vec<&str> = View::ALL.iter().map(|v| v.name()).collect();
    let mut k = View::ALL.iter().position(|&v| v == app.view).unwrap_or(0);
    if ui.segmented(&names, &mut k, 4) {
        app.view = View::ALL[k];
    }
    ui.note(match app.view {
        View::Normal => "Materials in their colours; hot things glow (red from ~525 °C, yellow, then white); flames are glowing hot gas; smoke is soot.",
        View::Heat => "Temperature of everything, gas included: blue cold, red hot, white very hot (log scale).",
        View::Oxygen => "Oxygen in the gas: bright where there's plenty, dark where a fire has used it up.",
        View::Flow => "Which way the gas moves (colour) and how fast (brightness).",
    });
    ui.heading("Units");
    let mut k = if app.celsius { 0 } else { 1 };
    if ui.segmented(&["°C", "K"], &mut k, 2) {
        app.celsius = k == 0;
    }
    ui.heading("Keys");
    ui.note("Space pause · . step · Tab hide panel · [ ] speed · scroll brush size · G gravity · E edges · V view");
}
