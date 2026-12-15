//! The panel: a fixed, narrow column on the right. Drawing tools up top,
//! the palette under them, world settings folded away below.

use crate::render::View;
use forge_sim::mat::{self, Group, Mat};
use forge_sim::scenes;
use forge_sim::world::{Atmosphere, Edges, Gravity, World};
use macroquad::prelude::*;
use sim_core::gui::{Gui, col};

pub const PANEL_W: f32 = 228.0;
const PAD: f32 = 8.0;
const FS: f32 = 13.0;
const FS_S: f32 = 11.0;
const GAP: f32 = 3.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Shape {
    Brush,
    Line,
    Rect,
    Fill,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Paint,
    Erase,
    Heat,
    Cool,
}

pub struct App {
    pub shape: Shape,
    pub mode: Mode,
    /// Square brush (else round).
    pub square: bool,
    /// Brush radius (cells).
    pub brush: f32,
    pub material: Mat,
    pub group: usize,
    /// Paint metals molten.
    pub molten: bool,
    pub replace: bool,
    pub heater_t: f32,
    pub cooler_t: f32,
    /// Fan / pump direction (0 right, 1 down, 2 left, 3 up).
    pub dir: u8,
    pub heat_rate: f32,
    pub view: View,
    pub celsius: bool,
    pub paused: bool,
    pub step_once: bool,
    pub speed: f32,
    pub world_open: bool,
    pub scenes_open: bool,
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
    pub undo: bool,
    pub redo: bool,
}

impl App {
    pub fn new() -> App {
        App {
            shape: Shape::Brush,
            mode: Mode::Paint,
            square: false,
            brush: 6.0,
            material: mat::SAND,
            group: 0,
            molten: false,
            replace: false,
            heater_t: 1273.15,
            cooler_t: 253.15,
            dir: 0,
            heat_rate: 600.0,
            view: View::Normal,
            celsius: true,
            paused: false,
            step_once: false,
            speed: 1.0,
            world_open: false,
            scenes_open: false,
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
        if self.molten && mat::get(self.material).group == Group::Metals { mat::molten_of(self.material) } else { self.material }
    }

    /// The per-cell extra a painted device gets.
    pub fn paint_aux(&self) -> u16 {
        match self.material {
            mat::HEATER => self.heater_t as u16,
            mat::COOLER => self.cooler_t as u16,
            mat::FAN | mat::PUMP => self.dir as u16,
            _ => 0,
        }
    }
}

pub fn area() -> Rect {
    Rect::new(screen_width() - PANEL_W, 0.0, PANEL_W, screen_height())
}

// ------------------------------------------------------------------ widgets

#[derive(Clone, Copy)]
enum Icon {
    Pause,
    Play,
    Step,
    Undo,
    Redo,
    Clear,
    Brush,
    Line,
    Rect,
    Fill,
    Round,
    Square,
    Arrow(u8),
}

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

    fn boxed(&self, r: Rect, on: bool) {
        let hov = self.hover(r);
        let held = hov && self.down && self.press_at.is_some_and(|p| r.contains(p));
        let c = if held {
            col::PRESS
        } else if on {
            col::ON
        } else if hov {
            col::HOVER
        } else {
            col::WIDGET
        };
        draw_rectangle(r.x, r.y, r.w, r.h, c);
        if on {
            draw_rectangle_lines(r.x, r.y, r.w, r.h, 1.0, col::ACCENT);
        }
    }

    fn chip(&mut self, r: Rect, label: &str, on: bool) -> bool {
        self.boxed(r, on);
        let (t, _) = self.gui.fit(label, r.w - 6.0, FS_S + 1.0);
        let w = self.tw(&t, FS_S + 1.0);
        self.text(&t, r.x + (r.w - w) * 0.5, r.y + (r.h - FS_S - 1.0) * 0.5 - 1.0, FS_S + 1.0, if on { WHITE } else { col::TEXT });
        self.click(r)
    }

    fn icon(&mut self, r: Rect, ic: Icon, on: bool) -> bool {
        self.boxed(r, on);
        draw_icon(r, ic, if on { WHITE } else { col::TEXT });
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

    /// Label on the left, chips on the right.
    fn labelled_chips(&mut self, label: &str, labels: &[&str], on: usize) -> Option<usize> {
        let lw = 62.0;
        self.text(label, self.x, self.y + 4.0, FS_S, col::DIM);
        let (x, w) = (self.x, self.w);
        self.x += lw;
        self.w -= lw;
        let r = self.chips(labels, Some(on), labels.len(), 18.0);
        self.x = x;
        self.w = w;
        r
    }

    fn sep(&mut self) {
        self.y += 4.0;
        draw_line(self.x, self.y, self.x + self.w, self.y, 1.0, col::EDGE);
        self.y += 6.0;
    }

    /// A compact slider: label and value on one line, a thin track under.
    fn slider(&mut self, label: &str, v: &mut f32, lo: f32, hi: f32, log: bool, fmt: impl Fn(f32) -> String) -> bool {
        let id = self.id();
        self.text(label, self.x, self.y, FS_S, col::DIM);
        let vs = fmt(*v);
        let vw = self.tw(&vs, FS_S);
        self.text(&vs, self.x + self.w - vw, self.y, FS_S, col::TEXT);
        let track = Rect::new(self.x, self.y + 15.0, self.w, 4.0);
        let hit = Rect::new(self.x, self.y + 9.0, self.w, 16.0);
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
        draw_rectangle(track.x, track.y, track.w, track.h, col::TRACK);
        draw_rectangle(track.x, track.y, track.w * f, track.h, col::ON);
        let held = self.active == Some(id);
        draw_circle(track.x + track.w * f, track.y + 2.0, if held || self.hover(hit) { 5.5 } else { 4.5 }, if held { WHITE } else { col::ACCENT });
        self.y += 27.0;
        changed
    }

    fn toggle(&mut self, label: &str, v: &mut bool) -> bool {
        let r = Rect::new(self.x, self.y, self.w, 17.0);
        let b = Rect::new(r.x, r.y + 2.0, 13.0, 13.0);
        let hov = self.hover(r);
        draw_rectangle(b.x, b.y, b.w, b.h, if *v { col::ON } else if hov { col::HOVER } else { col::WIDGET });
        if *v {
            draw_line(b.x + 3.0, b.y + 7.0, b.x + 5.5, b.y + 10.0, 1.6, WHITE);
            draw_line(b.x + 5.5, b.y + 10.0, b.x + 10.0, b.y + 3.5, 1.6, WHITE);
        }
        self.text(label, b.x + 19.0, r.y + 2.0, FS_S + 1.0, if hov { WHITE } else { col::TEXT });
        self.y += 20.0;
        if self.click(r) {
            *v = !*v;
            return true;
        }
        false
    }

    /// A fold-out section header; returns whether it's open.
    fn fold(&mut self, title: &str, summary: &str, open: &mut bool) -> bool {
        let r = Rect::new(self.x - 2.0, self.y, self.w + 4.0, 20.0);
        let hov = self.hover(r);
        if hov {
            draw_rectangle(r.x, r.y, r.w, r.h, col::HOVER);
        }
        let ax = self.x + 4.0;
        let ay = self.y + 10.0;
        if *open {
            draw_triangle(vec2(ax - 4.0, ay - 2.0), vec2(ax + 4.0, ay - 2.0), vec2(ax, ay + 3.0), col::DIM);
        } else {
            draw_triangle(vec2(ax - 2.0, ay - 4.0), vec2(ax - 2.0, ay + 4.0), vec2(ax + 3.0, ay), col::DIM);
        }
        self.text(title, self.x + 14.0, self.y + 3.0, FS, col::TEXT);
        if !*open && !summary.is_empty() {
            let tx = self.x + 14.0 + self.tw(title, FS) + 8.0;
            let (s, _) = self.gui.fit(summary, self.x + self.w - tx, FS_S);
            self.text(&s, tx, self.y + 5.0, FS_S, col::FAINT);
        }
        if self.click(r) {
            *open = !*open;
        }
        self.y += 24.0;
        *open
    }
}

fn draw_icon(r: Rect, ic: Icon, c: Color) {
    let (cx, cy) = (r.x + r.w * 0.5, r.y + r.h * 0.5);
    let s = r.h.min(r.w) * 0.32;
    let arc = |dir: f32| {
        // A curved arrow (undo: dir = 1, redo: -1).
        let n = 10;
        let pt = |a: f32| vec2(cx - dir * s * 0.9 * a.cos(), cy + s * 0.35 - s * 0.9 * a.sin());
        let pi = std::f32::consts::PI;
        for k in 0..n {
            let (a0, a1) = (pi * (0.0 + 0.85 * k as f32 / n as f32), pi * (0.0 + 0.85 * (k + 1) as f32 / n as f32));
            let (p, q) = (pt(a0), pt(a1));
            draw_line(p.x, p.y, q.x, q.y, 1.6, c);
        }
        // Arrowhead at the start (pointing down-left for undo).
        let tip = pt(0.0) + vec2(0.0, 2.5);
        draw_triangle(tip, tip + vec2(-dir * 3.5, -4.5), tip + vec2(dir * 3.5, -4.5), c);
    };
    match ic {
        Icon::Pause => {
            draw_rectangle(cx - s * 0.7, cy - s, s * 0.5, s * 2.0, c);
            draw_rectangle(cx + s * 0.2, cy - s, s * 0.5, s * 2.0, c);
        }
        Icon::Play => draw_triangle(vec2(cx - s * 0.6, cy - s), vec2(cx - s * 0.6, cy + s), vec2(cx + s, cy), c),
        Icon::Step => {
            draw_triangle(vec2(cx - s, cy - s), vec2(cx - s, cy + s), vec2(cx + s * 0.4, cy), c);
            draw_rectangle(cx + s * 0.5, cy - s, s * 0.4, s * 2.0, c);
        }
        Icon::Undo => arc(1.0),
        Icon::Redo => arc(-1.0),
        Icon::Clear => {
            draw_line(cx - s * 0.8, cy - s * 0.8, cx + s * 0.8, cy + s * 0.8, 1.8, c);
            draw_line(cx + s * 0.8, cy - s * 0.8, cx - s * 0.8, cy + s * 0.8, 1.8, c);
        }
        Icon::Brush => {
            draw_circle(cx - s * 0.3, cy + s * 0.3, s * 0.55, c);
            draw_line(cx - s * 0.1, cy + s * 0.1, cx + s, cy - s, 2.0, c);
        }
        Icon::Line => {
            draw_line(cx - s, cy + s, cx + s, cy - s, 2.0, c);
            draw_circle(cx - s, cy + s, 2.2, c);
            draw_circle(cx + s, cy - s, 2.2, c);
        }
        Icon::Rect => draw_rectangle(cx - s, cy - s * 0.8, s * 2.0, s * 1.6, c),
        Icon::Fill => {
            // A paint drop.
            draw_circle(cx, cy + s * 0.35, s * 0.65, c);
            draw_triangle(vec2(cx - s * 0.6, cy + s * 0.15), vec2(cx + s * 0.6, cy + s * 0.15), vec2(cx, cy - s), c);
        }
        Icon::Round => draw_circle_lines(cx, cy, s * 0.8, 1.5, c),
        Icon::Square => draw_rectangle_lines(cx - s * 0.75, cy - s * 0.75, s * 1.5, s * 1.5, 1.5, c),
        Icon::Arrow(d) => {
            let (dx, dy) = forge_sim::devices::DIRS[d as usize];
            let (dx, dy) = (dx as f32, dy as f32);
            let (px, py) = (-dy, dx);
            let tip = vec2(cx + dx * s, cy + dy * s);
            draw_line(cx - dx * s, cy - dy * s, tip.x - dx * 3.0, tip.y - dy * 3.0, 2.0, c);
            draw_triangle(tip, vec2(tip.x - dx * s * 0.8 + px * s * 0.6, tip.y - dy * s * 0.8 + py * s * 0.6), vec2(tip.x - dx * s * 0.8 - px * s * 0.6, tip.y - dy * s * 0.8 - py * s * 0.6), c);
        }
    }
}

fn material_tip(m: Mat, app: &App) -> Vec<String> {
    let x = mat::get(m);
    let mut v = vec![x.name.to_string()];
    if !x.desc.is_empty() {
        v.push(x.desc.to_string());
    }
    if x.device.is_none() {
        let mut nums = vec![format!("{:.0} kg/m³", x.rho), format!("{} W/m·K", fmt_num(x.k))];
        if let Some(u) = x.up {
            nums.push(format!("→ {} at {}", mat::get(u.to).name.to_lowercase(), app.fmt_t(u.t)));
        } else if let Some(d) = x.down {
            nums.push(format!("→ {} below {}", mat::get(d.to).name.to_lowercase(), app.fmt_t(d.t)));
        }
        if let Some(b) = x.burn {
            nums.push(format!("burns above {}", app.fmt_t(b.ignite)));
        }
        v.push(nums.join(" · "));
    }
    v
}

fn fmt_num(x: f32) -> String {
    if x >= 10.0 { format!("{:.0}", x) } else { format!("{:.2}", x).trim_end_matches('0').trim_end_matches('.').to_string() }
}

// -------------------------------------------------------------------- panel

pub fn draw(gui: &mut Gui, w: &mut World, app: &mut App, fps: f32) -> Actions {
    let mut act = Actions::default();
    let r = area();
    draw_rectangle(r.x, r.y, r.w, r.h, col::PANEL);
    draw_line(r.x, 0.0, r.x, r.h, 1.0, col::EDGE);
    let mouse: Vec2 = mouse_position().into();
    if is_mouse_button_pressed(MouseButton::Left) {
        app.press_at = Some(mouse);
    }
    let over = r.contains(mouse);
    let wheel = mouse_wheel().1;
    if over && wheel != 0.0 {
        app.scroll = (app.scroll - wheel.signum() * 40.0).max(0.0);
    }
    let mut c = Ctx {
        gui,
        x: r.x + PAD,
        y: PAD - app.scroll,
        w: r.w - 2.0 * PAD,
        mouse,
        pressed: is_mouse_button_pressed(MouseButton::Left),
        down: is_mouse_button_down(MouseButton::Left),
        released: is_mouse_button_released(MouseButton::Left),
        press_at: app.press_at,
        active: app.active,
        next_id: 0,
        tip: None,
        clip: r,
    };

    // ---- Header: name, timing ----
    c.text("FORGE", c.x, c.y, FS + 1.0, col::ACCENT);
    let t = format!("{:.0} fps · {:.1} ms", fps, app.step_ms);
    let tw = c.tw(&t, FS_S);
    c.text(&t, c.x + c.w - tw, c.y + 2.0, FS_S, col::FAINT);
    c.y += 22.0;

    // ---- Run controls ----
    let b = 26.0;
    let row = c.y;
    let mut x = c.x;
    let mut ib = |c: &mut Ctx, ic: Icon, on: bool, tip: &str| {
        let r = Rect::new(x, row, b, 22.0);
        x += b + GAP;
        let hit = c.icon(r, ic, on);
        c.tip(r, &[tip]);
        hit
    };
    if ib(&mut c, if app.paused { Icon::Play } else { Icon::Pause }, app.paused, if app.paused { "Run  (Space)" } else { "Pause  (Space)" }) {
        app.paused = !app.paused;
    }
    if ib(&mut c, Icon::Step, false, "One step  (.)") {
        app.step_once = true;
        app.paused = true;
    }
    if ib(&mut c, Icon::Undo, false, "Undo  (Ctrl+Z)") {
        act.undo = true;
    }
    if ib(&mut c, Icon::Redo, false, "Redo  (Ctrl+Y)") {
        act.redo = true;
    }
    if ib(&mut c, Icon::Clear, false, "Clear everything") {
        act.clear = true;
    }
    let sr = Rect::new(x, row, c.x + c.w - x, 22.0);
    let speeds = [0.25, 0.5, 1.0, 2.0, 4.0];
    if c.chip(sr, &format!("×{}", app.speed), false) {
        let k = speeds.iter().position(|&s| s == app.speed).unwrap_or(2);
        app.speed = speeds[(k + 1) % speeds.len()];
    }
    c.tip(sr, &["Speed: click to change  ([ ])"]);
    c.y += 22.0;
    c.sep();

    // ---- Drawing tools ----
    let row = c.y;
    let shapes = [(Shape::Brush, Icon::Brush, "Brush  (B)"), (Shape::Line, Icon::Line, "Line  (L)"), (Shape::Rect, Icon::Rect, "Box  (R)"), (Shape::Fill, Icon::Fill, "Fill an area  (F)")];
    let bw = (c.w - 5.0 * GAP - 8.0) / 6.0;
    for (k, (s, ic, tip)) in shapes.iter().enumerate() {
        let r = Rect::new(c.x + k as f32 * (bw + GAP), row, bw, 24.0);
        if c.icon(r, *ic, app.shape == *s) {
            app.shape = *s;
        }
        c.tip(r, &[tip]);
    }
    for (k, (sq, ic, tip)) in [(false, Icon::Round, "Round brush"), (true, Icon::Square, "Square brush")].iter().enumerate() {
        let r = Rect::new(c.x + 8.0 + (4 + k) as f32 * (bw + GAP), row, bw, 24.0);
        if c.icon(r, *ic, app.square == *sq) {
            app.square = *sq;
        }
        c.tip(r, &[tip]);
    }
    c.y += 24.0 + 6.0;
    let mut d = app.brush * 2.0 * mat::DX * 100.0;
    if c.slider("Size", &mut d, 0.5, 40.0, true, |v| format!("{:.1} cm", v)) {
        app.brush = (d / (2.0 * mat::DX * 100.0)).max(0.5);
    }
    let modes = ["Paint", "Erase", "Heat", "Cool"];
    let all = [Mode::Paint, Mode::Erase, Mode::Heat, Mode::Cool];
    if let Some(k) = c.chips(&modes, all.iter().position(|&m| m == app.mode), 4, 20.0) {
        app.mode = all[k];
    }
    if matches!(app.mode, Mode::Heat | Mode::Cool) {
        c.slider("Rate", &mut app.heat_rate, 20.0, 5000.0, true, |v| format!("{:.0} °/s", v));
    } else {
        c.toggle("Paint over things", &mut app.replace);
    }
    c.sep();

    // ---- Palette ----
    let names: Vec<&str> = mat::GROUPS.iter().map(|g| g.1).collect();
    if let Some(k) = c.chips(&names, Some(app.group), 3, 19.0) {
        app.group = k;
    }
    c.y += 3.0;
    let group = mat::GROUPS[app.group].0;
    let mats = mat::in_group(group);
    let cw = (c.w - GAP) / 2.0;
    for (k, &m) in mats.iter().enumerate() {
        let r = Rect::new(c.x + (k % 2) as f32 * (cw + GAP), c.y + (k / 2) as f32 * 21.0, cw, 18.0);
        let on = app.material == m && app.mode == Mode::Paint;
        c.boxed(r, on);
        let shown = if app.molten && group == Group::Metals { mat::molten_of(m) } else { m };
        let k3 = mat::get(shown).color;
        draw_rectangle(r.x + 3.0, r.y + 3.0, 12.0, r.h - 6.0, Color::from_rgba(k3[0], k3[1], k3[2], 255));
        draw_rectangle_lines(r.x + 3.0, r.y + 3.0, 12.0, r.h - 6.0, 1.0, Color::new(1.0, 1.0, 1.0, 0.18));
        let (t, _) = c.gui.fit(mat::get(m).name, r.w - 22.0, FS_S + 1.0);
        c.text(&t, r.x + 20.0, r.y + 2.0, FS_S + 1.0, if on { WHITE } else { col::TEXT });
        if c.click(r) {
            app.material = m;
            app.mode = Mode::Paint;
        }
        if c.hover(r) && !c.down {
            c.tip = Some(material_tip(shown, app));
        }
    }
    c.y += mats.len().div_ceil(2) as f32 * 21.0 + 2.0;

    // ---- Options for what's picked ----
    if group == Group::Metals {
        c.toggle("Molten", &mut app.molten);
    }
    if app.mode == Mode::Paint {
        let celsius = app.celsius;
        let ft = move |v: f32| if celsius { format!("{:.0} °C", v - 273.15) } else { format!("{v:.0} K") };
        match app.material {
            mat::HEATER => {
                c.slider("Holds", &mut app.heater_t, 300.0, 3500.0, false, ft);
            }
            mat::COOLER => {
                c.slider("Holds", &mut app.cooler_t, 4.0, 290.0, false, ft);
            }
            mat::FAN | mat::PUMP => {
                c.text("Direction", c.x, c.y + 5.0, FS_S, col::DIM);
                let row = c.y;
                for d in 0..4u8 {
                    let r = Rect::new(c.x + 62.0 + d as f32 * 28.0, row, 25.0, 22.0);
                    if c.icon(r, Icon::Arrow(d), app.dir == d) {
                        app.dir = d;
                    }
                }
                c.y += 26.0;
            }
            mat::SPAWNER => {
                c.text("Touch it with a material to set it", c.x, c.y, FS_S, col::FAINT);
                c.y += 16.0;
            }
            _ => {}
        }
    }
    c.sep();

    // ---- View ----
    let views: Vec<&str> = View::ALL.iter().map(|v| v.name()).collect();
    let (x0, w0) = (c.x, c.w);
    c.w -= 34.0;
    let vy = c.y;
    if let Some(k) = c.chips(&views, View::ALL.iter().position(|&v| v == app.view), 4, 19.0) {
        app.view = View::ALL[k];
    }
    let ur = Rect::new(x0 + w0 - 31.0, vy, 31.0, 19.0);
    if c.chip(ur, if app.celsius { "°C" } else { "K" }, false) {
        app.celsius = !app.celsius;
    }
    c.tip(ur, &["Celsius or kelvin"]);
    c.x = x0;
    c.w = w0;
    c.y += 4.0;

    // ---- World settings ----
    let s = &w.settings;
    let summary = format!(
        "{} · {} · {}",
        s.atmosphere.name(),
        app.fmt_t(s.ambient),
        match s.gravity {
            Gravity::Vertical => "gravity ↓",
            Gravity::Radial => "radial",
            Gravity::Off => "no gravity",
        }
    );
    if c.fold("World", &summary, &mut app.world_open) {
        let g = Gravity::ALL.iter().position(|&g| g == w.settings.gravity).unwrap_or(0);
        if let Some(k) = c.labelled_chips("Gravity", &["Down", "Radial", "Off"], g) {
            w.settings.gravity = Gravity::ALL[k];
        }
        let e = Edges::ALL.iter().position(|&e| e == w.settings.edges).unwrap_or(0);
        if let Some(k) = c.labelled_chips("Edges", &["Void", "Solid", "Wrap"], e) {
            w.settings.edges = Edges::ALL[k];
        }
        c.text("Atmosphere", c.x, c.y, FS_S, col::DIM);
        c.y += 15.0;
        let at = Atmosphere::ALL.iter().position(|&a| a == w.settings.atmosphere).unwrap_or(0);
        let y0 = c.y;
        if let Some(k) = c.chips(&["Air", "Oxygen", "Nitrogen", "Argon", "CO₂", "Vacuum"], Some(at), 3, 18.0)
            && k != at
        {
            act.atmosphere = Some(Atmosphere::ALL[k]);
        }
        let bw = (c.w - 2.0 * GAP) / 3.0;
        for (k, a) in Atmosphere::ALL.iter().enumerate() {
            let r = Rect::new(c.x + (k % 3) as f32 * (bw + GAP), y0 + (k / 3) as f32 * 21.0, bw, 18.0);
            c.tip(r, &[a.name(), a.desc()]);
        }
        c.y += 3.0;
        let celsius = app.celsius;
        c.slider("Ambient", &mut w.settings.ambient, 3.0, 1273.0, false, |v| if celsius { format!("{:.0} °C", v - 273.15) } else { format!("{v:.0} K") });
        c.toggle("Gas carries heat", &mut w.settings.gas_heat);
        c.toggle("Thermal radiation", &mut w.settings.radiation);
        c.slider("Heat speed", &mut w.settings.heat_speed, 1.0, 200.0, true, |v| format!("×{v:.0}"));
        let r = Rect::new(c.x, c.y, c.w, 19.0);
        if c.chip(r, "Everything to ambient temperature", false) {
            act.reset_temps = true;
        }
        c.y += 25.0;
    }

    // ---- Scenes ----
    if c.fold("Scenes", "", &mut app.scenes_open) {
        for (k, (name, desc)) in scenes::SCENES.iter().enumerate() {
            let r = Rect::new(c.x, c.y, c.w, 19.0);
            if c.chip(r, name, false) {
                act.scene = Some(k);
            }
            c.tip(r, &[name, desc]);
            c.y += 22.0;
        }
    }

    // Keep the scroll in range.
    let content = c.y + app.scroll;
    app.scroll = app.scroll.min((content - r.h + PAD).max(0.0));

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
