//! Forge Sim: a falling-sand sandbox with real heat.

mod render;
mod ui;

use forge_sim::alloy;
use forge_sim::bodies;
use forge_sim::clip::{self, Clip, Region};
use forge_sim::mat::{self, EMPTY};
use forge_sim::save;
use forge_sim::signals;
use forge_sim::scenes;
use forge_sim::world::{Atmosphere, Brush, Edges, Gravity, Settings, Snapshot, World};
use macroquad::prelude::*;
use render::{Canvas, View};
use sim_core::gui::{Gui, col};
use std::time::Instant;
use ui::{App, Mech, Mode, Tab};
use forge_sim::world::Tip;

/// Screen pixels per cell.
const CELL_PX: f32 = 2.0;
/// Undo steps kept.
const UNDO_MAX: usize = 40;

fn conf() -> Conf {
    Conf {
        window_title: "Forge Sim".to_owned(),
        window_width: 1600,
        window_height: 900,
        window_resizable: true,
        fullscreen: std::env::var("FORGE_WINDOWED").is_err(),
        high_dpi: false,
        // Multisampling: smooth edges on the icons and shapes.
        sample_count: 4,
        platform: miniquad::conf::Platform {
            // FORGE_X11=1 forces the X11 backend (XWayland).
            // No vsync: a frame that just misses a refresh would otherwise
            // wait for the next one (20 ms frames shown at 30 fps). Frames
            // are paced below instead.
            swap_interval: Some(0),
            linux_backend: if std::env::var("FORGE_X11").is_ok() {
                miniquad::conf::LinuxBackend::X11Only
            } else {
                miniquad::conf::LinuxBackend::WaylandWithX11Fallback
            },
            ..Default::default()
        },
        ..Default::default()
    }
}

/// The world's size in cells for the current window.
fn world_size() -> (usize, usize) {
    (((screen_width() - ui::PANEL_W) / CELL_PX).max(40.0) as usize, (screen_height() / CELL_PX).max(40.0) as usize)
}

fn env(name: &str) -> Option<String> {
    std::env::var(name).ok()
}

/// Undo / redo stacks.
#[derive(Default)]
struct History {
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
}

impl History {
    fn save(&mut self, w: &World) {
        self.undo.push(w.snapshot());
        if self.undo.len() > UNDO_MAX {
            self.undo.remove(0);
        }
        self.redo.clear();
    }
    fn undo(&mut self, w: &mut World) -> bool {
        let Some(s) = self.undo.pop() else { return false };
        self.redo.push(w.snapshot());
        w.restore(&s)
    }
    fn redo(&mut self, w: &mut World) -> bool {
        let Some(s) = self.redo.pop() else { return false };
        self.undo.push(w.snapshot());
        w.restore(&s)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ZoomState {
    Off,
    /// The source square follows the mouse; click to lock it.
    Aiming,
    /// Fixed; the mouse works inside the magnified window.
    Locked,
}

/// The magnifier (as in NuclearSim): a square of the world shown enlarged
/// in a window on the other side of the screen. Positions in screen px of
/// the main view.
struct Zoom {
    state: ZoomState,
    center: Vec2,
    factor: f32,
    size: f32,
}

impl Zoom {
    fn src(&self) -> Rect {
        let s = self.size / self.factor;
        Rect::new(self.center.x - s / 2.0, self.center.y - s / 2.0, s, s)
    }
    /// The window, on the side away from the source.
    /// (`cx`: the source's centre on screen.)
    fn dst(&self, cx: f32, view_w: f32) -> Rect {
        let x = if cx < view_w * 0.5 { view_w - self.size - 10.0 } else { 10.0 };
        Rect::new(x.max(0.0), 10.0, self.size, self.size)
    }
    fn clamp(&mut self, w: f32, h: f32) {
        let half = self.size / self.factor / 2.0;
        self.center.x = self.center.x.clamp(half.min(w / 2.0), (w - half).max(w / 2.0));
        self.center.y = self.center.y.clamp(half.min(h / 2.0), (h - half).max(h / 2.0));
    }
    /// Draws main-view coordinates magnified into the window (clipped).
    fn camera(&self, dst: Rect) -> Camera2D {
        let mut cam = Camera2D::from_display_rect(self.src());
        cam.zoom.y = -cam.zoom.y;
        cam.viewport = Some((dst.x as i32, (screen_height() - dst.y - dst.h) as i32, dst.w as i32, dst.h as i32));
        cam
    }
}

/// Screen px to a cell, zoomed all the way in.
const MAX_PX: f32 = 40.0;

/// The main view's camera: the part of the world (in main-view px,
/// CELL_PX to a cell) that fills the view. The scroll wheel zooms it about
/// the cursor, a middle-drag pans it; zoomed out, the whole world is in
/// view, and no further.
struct Cam {
    zoom: f32,
    center: Vec2,
}

impl Cam {
    /// The view on screen (left of the panel).
    fn view() -> Rect {
        Rect::new(0.0, 0.0, (screen_width() - ui::PANEL_W).max(1.0), screen_height().max(1.0))
    }
    /// The zoom that just fits the whole world in view.
    fn fit(dest: Rect) -> f32 {
        let v = Self::view();
        (v.w / dest.w).min(v.h / dest.h)
    }
    fn src(&self) -> Rect {
        let s = Self::view().size() / self.zoom;
        Rect::new(self.center.x - s.x / 2.0, self.center.y - s.y / 2.0, s.x, s.y)
    }
    fn clamp(&mut self, dest: Rect) {
        let lo = Self::fit(dest).min(MAX_PX / CELL_PX);
        self.zoom = self.zoom.clamp(lo, MAX_PX / CELL_PX);
        let s = self.src().size();
        // (Smaller than the view across: centred.)
        let axis = |c: f32, s: f32, d: f32| if s >= d { d / 2.0 } else { c.clamp(s / 2.0, d - s / 2.0) };
        self.center = vec2(axis(self.center.x, s.x, dest.w), axis(self.center.y, s.y, dest.h));
    }
    /// Screen → main-view px.
    fn to_px(&self, m: Vec2) -> Vec2 {
        self.src().point() + m / self.zoom
    }
    /// Main-view px → screen.
    fn to_screen(&self, p: Vec2) -> Vec2 {
        (p - self.src().point()) * self.zoom
    }
    /// Zoom by `k` keeping the main-view point under screen point `at` there.
    fn zoom_at(&mut self, k: f32, at: Vec2, dest: Rect) {
        let p = self.to_px(at);
        let lo = Self::fit(dest).min(MAX_PX / CELL_PX);
        self.zoom = (self.zoom * k).clamp(lo, MAX_PX / CELL_PX);
        self.center += p - self.to_px(at);
        self.clamp(dest);
    }
    fn camera(&self) -> Camera2D {
        let mut cam = Camera2D::from_display_rect(self.src());
        cam.zoom.y = -cam.zoom.y;
        let v = Self::view();
        cam.viewport = Some((0, (screen_height() - v.h) as i32, v.w as i32, v.h as i32));
        cam
    }
}

/// A measurement: from a to b (cells), a box if `area`.
#[derive(Clone, Copy)]
struct Ruler {
    a: Vec2,
    b: Vec2,
    area: bool,
}

/// What a measurement says.
fn ruler_text(r: Ruler) -> String {
    let d = r.b - r.a;
    let mm = |c: f32| {
        let v = c * forge_sim::mat::DX * 1000.0;
        if v.abs() >= 1000.0 { format!("{:.2} m", v / 1000.0) } else if v.abs() >= 100.0 { format!("{:.1} cm", v / 10.0) } else { format!("{v:.0} mm") }
    };
    if r.area {
        let (w, h) = (d.x.abs(), d.y.abs());
        format!("{w:.0} × {h:.0} cells  ({} × {})  ·  {:.0} cells²", mm(w), mm(h), w * h)
    } else {
        let len = d.length();
        let deg = (-d.y).atan2(d.x).to_degrees().rem_euclid(360.0);
        format!("{len:.1} cells  ({})  ·  {deg:.0}°  ·  Δx {:.0}  Δy {:.0}", mm(len), d.x, -d.y)
    }
}

/// Something carried with the mouse: a paste, or a selection being moved.
struct Floating {
    clip: Clip,
    /// From the mouse cell to the clip's top-left corner.
    grab: (i32, i32),
    /// A move: what was lifted and where from (Esc puts it back).
    origin: Option<(Clip, i32, i32)>,
    /// Dropped when the button is let go (a drag), not on the next click.
    drag: bool,
}

/// What a Shift or Ctrl drag puts down.
#[derive(Clone, Copy, PartialEq)]
enum Drag {
    Line,
    Rect,
}

#[derive(Default)]
struct Sel {
    region: Option<Region>,
    /// Corner of a box being dragged out.
    start: Option<(usize, usize)>,
    clipboard: Option<Clip>,
    floating: Option<Floating>,
    /// See-through picture of what's carried, and which version of it.
    ghost: Option<(Texture2D, u64)>,
    version: u64,
    /// Ctrl+C / X with nothing picked: done to the box dragged next.
    after: Option<SelOp>,
}

impl Sel {
    fn active(&self, app: &App) -> bool {
        app.select || self.floating.is_some()
    }
    fn carry(&mut self, f: Floating) {
        self.floating = Some(f);
        self.version += 1;
    }
    fn changed(&mut self) {
        self.version += 1;
    }
}

fn ghost_texture(c: &Clip) -> Texture2D {
    let mut img = Image::gen_image_color(c.w as u16, c.h as u16, Color::new(0.0, 0.0, 0.0, 0.0));
    for y in 0..c.h {
        for x in 0..c.w {
            let m = c.mat[y * c.w + x];
            if m != EMPTY {
                let k = mat::get(m).color;
                img.set_pixel(x as u32, y as u32, Color::from_rgba(k[0], k[1], k[2], 170));
            }
        }
    }
    let t = Texture2D::from_image(&img);
    t.set_filter(FilterMode::Nearest);
    t
}

fn dashed_rect(r: Rect, c: Color, px: f32) {
    let edges = [(vec2(r.x, r.y), vec2(r.x + r.w, r.y)), (vec2(r.x + r.w, r.y), vec2(r.x + r.w, r.y + r.h)), (vec2(r.x + r.w, r.y + r.h), vec2(r.x, r.y + r.h)), (vec2(r.x, r.y + r.h), vec2(r.x, r.y))];
    for (a, b) in edges {
        dashed_line(a, b, px, c);
    }
}

fn dashed_line(a: Vec2, b: Vec2, px: f32, c: Color) {
    let len = a.distance(b);
    let d = (b - a).normalize_or_zero();
    let mut t = 0.0;
    while t < len {
        let e = (t + 5.0 * px).min(len);
        draw_line(a.x + d.x * t, a.y + d.y * t, a.x + d.x * e, a.y + d.y * e, px, c);
        t += 9.0 * px;
    }
}

fn region_px(r: Region) -> Rect {
    Rect::new(r.x as f32 * CELL_PX, r.y as f32 * CELL_PX, r.w as f32 * CELL_PX, r.h as f32 * CELL_PX)
}

/// Selection: the mouse. `c` = the cell under it.
fn sel_mouse(w: &mut World, sel: &mut Sel, history: &mut History, app: &mut App, c: (usize, usize), pressed: bool, released: bool, shift: bool) {
    if let Some(f) = sel.floating.as_ref() {
        let drop = if f.drag { released } else { pressed };
        if drop {
            let f = sel.floating.take().unwrap();
            let (x0, y0) = (c.0 as i32 + f.grab.0, c.1 as i32 + f.grab.1);
            sel.region = Some(f.clip.place(w, x0, y0));
            if shift && !f.drag {
                // Shift-click: keep stamping copies.
                history.save(w);
                sel.carry(Floating { origin: None, drag: false, ..f });
            } else if f.origin.is_none() {
                // A paste put down: back to drawing (as in TPT).
                app.say("Placed");
                sel.region = None;
                app.select = false;
            }
        }
        return;
    }
    if pressed {
        match sel.region {
            Some(r) if r.contains(c.0, c.1) => {
                // Drag the selection to move it.
                history.save(w);
                let clip = Clip::copy(w, r);
                clip::clear(w, r);
                let grab = (r.x as i32 - c.0 as i32, r.y as i32 - c.1 as i32);
                sel.carry(Floating { clip: clip.clone(), grab, origin: Some((clip, r.x as i32, r.y as i32)), drag: true });
            }
            _ => {
                sel.region = None;
                sel.start = Some(c);
            }
        }
    }
    if released && let Some(a) = sel.start.take() {
        let r = Region { x: a.0.min(c.0), y: a.1.min(c.1), w: a.0.abs_diff(c.0) + 1, h: a.1.abs_diff(c.1) + 1 };
        if r.w > 1 || r.h > 1 {
            sel.region = clip::hug(w, r);
            if sel.region.is_none() {
                app.say("Nothing in that box");
            }
        }
        // Ctrl+C / X then a box: copied (cut), and back to drawing.
        if let Some(op) = sel.after.take()
            && sel.region.is_some()
        {
            sel_op(w, sel, history, app, op, c);
            sel.region = None;
            app.select = false;
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum SelOp {
    Copy,
    Cut,
    Paste,
    Delete,
    TurnCcw,
    FlipX,
    FlipY,
    All,
    Cancel,
}

fn sel_op(w: &mut World, sel: &mut Sel, history: &mut History, app: &mut App, op: SelOp, c: (usize, usize)) {
    let change = |clip: &mut Clip| match op {
        SelOp::TurnCcw => clip.rotate_ccw(),
        SelOp::FlipX => clip.flip_x(),
        SelOp::FlipY => clip.flip_y(),
        _ => {}
    };
    // Carrying something: change it as it's carried.
    if sel.floating.is_some() {
        match op {
            SelOp::TurnCcw | SelOp::FlipX | SelOp::FlipY => {
                let f = sel.floating.as_mut().unwrap();
                let (cw, ch) = (f.clip.w as i32, f.clip.h as i32);
                change(&mut f.clip);
                // Turn about the middle of what's carried.
                if op == SelOp::TurnCcw {
                    f.grab = (f.grab.0 + (cw - ch) / 2, f.grab.1 + (ch - cw) / 2);
                }
                sel.changed();
            }
            SelOp::Copy => sel.clipboard = sel.floating.as_ref().map(|f| f.clip.clone()),
            SelOp::Cancel | SelOp::Delete => {
                let f = sel.floating.take().unwrap();
                match f.origin {
                    Some((clip, x, y)) if op == SelOp::Cancel => {
                        sel.region = Some(clip.place(w, x, y));
                        app.say("Move cancelled");
                    }
                    _ => app.say(if op == SelOp::Cancel { "Paste cancelled" } else { "Deleted" }),
                }
            }
            _ => {}
        }
        return;
    }
    match op {
        SelOp::Copy | SelOp::Cut => {
            let Some(r) = sel.region else {
                // As in TPT: drag out what to copy (cut) next.
                app.select = true;
                sel.after = Some(op);
                app.say(if op == SelOp::Cut { "Drag a box to cut" } else { "Drag a box to copy" });
                return;
            };
            let clip = Clip::copy(w, r);
            if op == SelOp::Cut {
                history.save(w);
                clip::clear(w, r);
                sel.region = None;
                app.say(format!("Cut {}", clip.summary()));
            } else {
                app.say(format!("Copied {}", clip.summary()));
            }
            sel.clipboard = Some(clip);
        }
        SelOp::Paste => match sel.clipboard.clone() {
            Some(clip) => {
                history.save(w);
                app.select = true;
                app.say("Click to place (Shift+click: more) · R turns · Shift+R, Ctrl+Shift+R mirror · right-click cancels");
                let grab = (-(clip.w as i32) / 2, -(clip.h as i32) / 2);
                sel.region = None;
                sel.carry(Floating { clip, grab, origin: None, drag: false });
            }
            None => app.say("Nothing copied yet: select something and press Ctrl+C"),
        },
        SelOp::Delete => {
            if let Some(r) = sel.region.take() {
                history.save(w);
                clip::clear(w, r);
                app.say("Deleted");
            }
        }
        SelOp::TurnCcw | SelOp::FlipX | SelOp::FlipY => {
            // Change it where it is: lift, change, put back about its middle.
            let Some(r) = sel.region else { return };
            history.save(w);
            let mut clip = Clip::copy(w, r);
            clip::clear(w, r);
            change(&mut clip);
            let (mx, my) = (r.x as i32 + r.w as i32 / 2, r.y as i32 + r.h as i32 / 2);
            let placed = clip.place(w, mx - clip.w as i32 / 2, my - clip.h as i32 / 2);
            sel.region = clip::hug(w, placed).or(Some(placed));
        }
        SelOp::All => {
            app.select = true;
            sel.region = clip::hug(w, Region { x: 0, y: 0, w: w.w, h: w.h });
        }
        SelOp::Cancel => sel.region = None,
    }
    let _ = c;
}

/// A readout on the world: detector temperatures, turbine power.
struct Label {
    at: Vec2,
    text: String,
}

/// An arrow over a fan or pump: which way it pushes (cell coordinates).
struct Arrow {
    at: Vec2,
    dir: u8,
}

/// Arrows for fans and pumps: one per 12-cell patch of each.
fn arrows(w: &World) -> Vec<Arrow> {
    use std::collections::HashMap;
    let mut tiles: HashMap<(usize, usize, u8, u8), (f32, f32, f32)> = HashMap::new();
    for i in 0..w.mat.len() {
        let m = w.mat[i];
        if m != mat::FAN && m != mat::PUMP {
            continue;
        }
        let (x, y) = (i % w.w, i / w.w);
        let e = tiles.entry((x / 12, y / 12, m, (w.aux[i] & 3) as u8)).or_insert((0.0, 0.0, 0.0));
        e.0 += x as f32 + 0.5;
        e.1 += y as f32 + 0.5;
        e.2 += 1.0;
    }
    tiles.into_iter().map(|((_, _, _, d), (sx, sy, n))| Arrow { at: vec2(sx / n, sy / n), dir: d }).collect()
}

/// Draw an arrow (screen px) pointing along device direction `d`.
fn draw_arrow(at: Vec2, d: u8, len: f32) {
    let (dx, dy) = forge_sim::devices::DIRS[d as usize];
    let dv = vec2(dx as f32, dy as f32);
    let n = vec2(-dv.y, dv.x);
    let tip = at + dv * len * 0.5;
    let tail = at - dv * len * 0.5;
    let head = [tip, tip - dv * len * 0.45 + n * len * 0.35, tip - dv * len * 0.45 - n * len * 0.35];
    let dark = Color::new(0.0, 0.0, 0.0, 0.7);
    let lite = Color::new(1.0, 1.0, 1.0, 0.95);
    draw_line(tail.x, tail.y, tip.x - dv.x * 2.0, tip.y - dv.y * 2.0, 4.0, dark);
    draw_triangle(head[0] + dv * 1.5, head[1] - dv * 0.5 + n * 1.2, head[2] - dv * 0.5 - n * 1.2, dark);
    draw_line(tail.x, tail.y, tip.x - dv.x * 2.0, tip.y - dv.y * 2.0, 2.0, lite);
    draw_triangle(head[0], head[1], head[2], lite);
}

/// Group touching detector (and turbine) cells and read them.
fn readouts(w: &World, app: &App) -> Vec<Label> {
    let mut out = Vec::new();
    let mut seen = vec![false; w.mat.len()];
    for s in 0..w.mat.len() {
        let m = w.mat[s];
        let gauge = matches!(m, mat::DETECTOR | mat::AIR_THERMOMETER | mat::PRESSURE_SENSOR | mat::FLOW_SENSOR);
        if seen[s] || !(gauge || m == mat::TURBINE) {
            continue;
        }
        let mut stack = vec![s];
        seen[s] = true;
        let (mut n, mut sum, mut sx, mut miny) = (0.0f32, 0.0f32, 0.0f32, f32::MAX);
        while let Some(i) = stack.pop() {
            n += 1.0;
            sum += if gauge { signals::reading(w, m, i).unwrap_or(0.0) } else { w.power[i] };
            let (x, y) = (i % w.w, i / w.w);
            sx += x as f32;
            miny = miny.min(y as f32);
            for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                if let Some(j) = w.nb(x, y, dx, dy)
                    && !seen[j]
                    && w.mat[j] == m
                {
                    seen[j] = true;
                    stack.push(j);
                }
            }
        }
        let text = match m {
            mat::DETECTOR | mat::AIR_THERMOMETER => app.fmt_t(sum / n),
            mat::PRESSURE_SENSOR => format!("{:.2} atm", sum / n / 100.0),
            mat::FLOW_SENSOR => format!("{:.0} cm/s", sum / n),
            _ => fmt_power(sum),
        };
        out.push(Label { at: vec2(sx / n + 0.5, miny) * CELL_PX, text });
    }
    out
}

/// A device's setting, for showing.
fn fmt_setting(app: &App, s: forge_sim::devices::Setting) -> String {
    use forge_sim::devices::Setting;
    match s {
        Setting::Temp(t) => app.fmt_t(t),
        Setting::Atm(p) => format!("{p:.2} atm"),
        Setting::Speed(v) => format!("{v:.0} cm/s"),
        Setting::Period(s) => format!("every {s:.2} s"),
    }
}

/// Picking up a device: what it's set to becomes what painting sets.
fn take_setting(app: &mut App, w: &World, i: usize) {
    use forge_sim::devices::{setting, Setting};
    let m = w.mat[i];
    if forge_sim::devices::turnable(m) {
        app.dir = (w.aux[i] & 3) as u8;
    }
    match (m, setting(w, i)) {
        (mat::HEATER, Some(Setting::Temp(t))) => app.heater_t = t,
        (mat::COOLER, Some(Setting::Temp(t))) => app.cooler_t = t,
        (mat::DETECTOR | mat::AIR_THERMOMETER, Some(Setting::Temp(t))) => app.sensor_t = t,
        (mat::HOT_FILTER | mat::COLD_FILTER, Some(Setting::Temp(t))) => app.filter_t = t,
        (_, Some(Setting::Atm(p))) => app.press_set = p,
        (_, Some(Setting::Speed(v))) => app.flow_set = v,
        (_, Some(Setting::Period(s))) => app.clock_s = s,
        _ => {}
    }
}

fn fmt_power(p: f32) -> String {
    if p >= 1.0 {
        format!("{p:.2} W")
    } else if p >= 1e-3 {
        format!("{:.1} mW", p * 1e3)
    } else {
        format!("{:.0} µW", p * 1e6)
    }
}

#[macroquad::main(conf)]
async fn main() {
    let seed = env("FORGE_SEED").and_then(|s| s.parse().ok()).unwrap_or_else(|| miniquad::date::now().to_bits());
    let mut settings = Settings::default();
    // Dev automation: FORGE_ATMO=air|oxygen|nitrogen|argon|co2|vacuum,
    // FORGE_GRAVITY=vertical|radial|off, FORGE_EDGES=void|solid|wrap,
    // FORGE_SCENE=<k>, FORGE_OPEN=world|scenes,
    // FORGE_VIEW=heat|oxygen|flow|pressure, FORGE_WINDOWED (not fullscreen),
    // FORGE_GROUP=<k>, FORGE_MAT=<id>, FORGE_AXLES (axle tool),
    // FORGE_SHOT=<png> saves frame
    // FORGE_FRAMES (240) and exits.
    if let Some(a) = env("FORGE_ATMO") {
        settings.atmosphere = match a.as_str() {
            "oxygen" => Atmosphere::Oxygen,
            "nitrogen" => Atmosphere::Nitrogen,
            "argon" => Atmosphere::Argon,
            "co2" => Atmosphere::CarbonDioxide,
            "vacuum" => Atmosphere::Vacuum,
            _ => Atmosphere::Air,
        };
    }
    if let Some(g) = env("FORGE_GRAVITY") {
        settings.gravity = match g.as_str() {
            "radial" => Gravity::Radial,
            "off" => Gravity::Off,
            _ => Gravity::Vertical,
        };
    }
    if let Some(e) = env("FORGE_EDGES") {
        settings.edges = match e.as_str() {
            "solid" => Edges::Solid,
            "wrap" => Edges::Wrap,
            _ => Edges::Void,
        };
    }
    let (cw, ch) = world_size();
    let mut w = World::new(cw, ch, settings, seed);
    scenes::load(&mut w, env("FORGE_SCENE").and_then(|s| s.parse().ok()).unwrap_or(1));
    // Dev: FORGE_LOAD=<path> opens a save (read only).
    if let Some(p) = env("FORGE_LOAD")
        && let Ok(v) = save::load(std::path::Path::new(&p), seed)
    {
        w = v;
    }
    let mut canvas = Canvas::new(w.w, w.h);
    let mut gui = Gui::new();
    gui.size = 13.0;
    let mut app = App::new();
    match env("FORGE_OPEN").as_deref() {
        Some("world") => app.open_menu(Some(Tab::World)),
        Some("scenes") => app.open_menu(Some(Tab::Scenes)),
        Some("saves") => app.open_menu(Some(Tab::Saves)),
        Some("keys") => app.open_menu(Some(Tab::Keys)),
        _ => {}
    }
    if let Some(l) = env("FORGE_LAYER").and_then(|s| s.parse::<u8>().ok()) {
        w.edit = l.min(forge_sim::world::LAYERS as u8 - 1);
    }
    // Dev: FORGE_MODE=wire or slide starts with that tool.
    match env("FORGE_MODE").as_deref() {
        Some("wire") => app.mode = Mode::Wire,
        Some("slide") => {
            app.mode = Mode::Axle;
            app.mech = Mech::Slide;
        }
        _ => {}
    }
    if let Some(g) = env("FORGE_GROUP").and_then(|s| s.parse::<usize>().ok()) {
        app.open = Some(g.min(mat::GROUPS.len() - 1));
    }
    if let Some(m) = env("FORGE_MAT").and_then(|s| s.parse().ok()) {
        app.material = m;
    }
    if env("FORGE_AXLES").is_some() {
        app.mode = Mode::Axle;
    }
    match env("FORGE_VIEW").as_deref() {
        Some("heat") => app.view = View::Heat,
        Some("oxygen") => app.view = View::Oxygen,
        Some("flow") => app.view = View::Flow,
        Some("pressure") => app.view = View::Pressure,
        _ => {}
    }
    let auto_shot = env("FORGE_SHOT");
    let shot_frame: u64 = env("FORGE_FRAMES").and_then(|s| s.parse().ok()).unwrap_or(240);
    let mut frame: u64 = 0;
    let mut history = History::default();
    let mut last_cell: Option<Vec2> = None;
    let mut drag_from: Option<(Vec2, bool, Drag)> = None; // line/box start, right button
    let (mut ctrl_at, mut z_plain) = (-1.0f64, false);
    let mut drag_end = Vec2::ZERO; // where a line/box ends (after snapping)
    let mut wire_from: Option<signals::End> = None; // a wire being drawn
    let mut slide_from: Option<Vec2> = None; // a piston's line being drawn
    let mut step_debt = 0.0f32;
    let mut pending_size: Option<((usize, usize), u32)> = None;
    let mut labels: Vec<Label> = Vec::new();
    let mut marks: Vec<Arrow> = Vec::new();
    let mut fps = 60.0f32;
    let mut zoom = Zoom { state: ZoomState::Off, center: Vec2::ZERO, factor: 4.0, size: 380.0 };
    let mut cam = Cam { zoom: 0.0, center: Vec2::ZERO };
    // A middle-drag: where it started (screen) and the view's centre then;
    // and whether it has moved enough to be a pan (not a pick).
    let mut pan: Option<(Vec2, Vec2, bool)> = None;
    let mut ruler: Option<Ruler> = None;
    let mut measuring = false;
    let mut fullscreen = env("FORGE_WINDOWED").is_none();
    // Each moving object's place before the last step (drawn between it
    // and where it is now, as far as the next step is due).
    let mut before: std::collections::HashMap<u16, (bodies::V2, f32)> = Default::default();
    let mut sel = Sel::default();
    // Dev: FORGE_ZOOM=1 locks a zoom window on the middle; FORGE_SELECT=1
    // selects everything (Select tool).
    let mut dev_zoom = env("FORGE_ZOOM").is_some();
    let dev_select = env("FORGE_SELECT").is_some();

    loop {
        let frame_start = Instant::now();
        frame += 1;
        fps = fps * 0.95 + (1.0 / get_frame_time().max(1e-4)) * 0.05;
        if app.message.as_ref().is_some_and(|m| get_time() > m.1) {
            app.message = None;
        }
        // ---- Follow the window size (once it settles) ----
        let want = world_size();
        if want != (w.w, w.h) {
            match pending_size {
                Some((s, n)) if s == want && n >= 8 => {
                    w = w.resized(want.0, want.1);
                    canvas = Canvas::new(w.w, w.h);
                    history = History::default();
                    pending_size = None;
                }
                Some((s, n)) if s == want => pending_size = Some((s, n + 1)),
                _ => pending_size = Some((want, 0)),
            }
        }

        let dest = Rect::new(0.0, 0.0, w.w as f32 * CELL_PX, w.h as f32 * CELL_PX);
        let mouse: Vec2 = mouse_position().into();
        cam.clamp(dest);
        // ---- The view: scroll zooms (about the cursor), middle-drag pans ----
        if is_mouse_button_pressed(MouseButton::Middle) && Cam::view().contains(mouse) {
            pan = Some((mouse, cam.center, false));
        }
        if let Some((m0, c0, moved)) = pan.as_mut() {
            if !*moved && (mouse - *m0).length() > 4.0 {
                *moved = true;
            }
            if *moved {
                cam.center = *c0 - (mouse - *m0) / cam.zoom;
                cam.clamp(dest);
            }
        }
        // (Let go without moving: a middle click, picking up a material.)
        let pick_click = is_mouse_button_released(MouseButton::Middle) && pan.is_some_and(|p| !p.2);
        if !is_mouse_button_down(MouseButton::Middle) {
            pan = None;
        }
        // Dev: FORGE_CAMZOOM=k zooms k times about the view's middle;
        // FORGE_RULER=x0,y0,x1[,y1][,box] puts down a measurement (cells).
        if frame == 3 {
            if let Some(k) = env("FORGE_CAMZOOM").and_then(|s| s.parse::<f32>().ok()) {
                cam.zoom_at(k, Cam::view().center(), dest);
            }
            if let Some(v) = env("FORGE_RULER") {
                let n: Vec<f32> = v.split(',').filter_map(|s| s.parse().ok()).collect();
                if n.len() >= 4 {
                    measuring = true;
                    ruler = Some(Ruler { a: vec2(n[0], n[1]), b: vec2(n[2], n[3]), area: v.ends_with("box") });
                }
            }
        }
        let vmouse = cam.to_px(mouse);
        gui.begin();
        let over_ui = ui::blocks(&app, mouse);
        if dev_zoom {
            zoom.state = ZoomState::Locked;
            zoom.center = vec2(dest.w * 0.5, dest.h - 50.0);
            dev_zoom = false;
        }
        if dev_select && frame == 2 {
            sel_op(&mut w, &mut sel, &mut history, &mut app, SelOp::All, (0, 0));
        }
        // ---- Zoom: aim, lock, and where the mouse points in the world ----
        if zoom.state == ZoomState::Aiming {
            zoom.center = vmouse;
        }
        zoom.clamp(dest.w, dest.h);
        let zdst = zoom.dst(cam.to_screen(zoom.center).x, Cam::view().w);
        let in_window = zoom.state == ZoomState::Locked && zdst.contains(mouse) && !over_ui;
        let mut click_used = false;
        if zoom.state == ZoomState::Aiming && is_mouse_button_pressed(MouseButton::Left) && !over_ui {
            zoom.state = ZoomState::Locked;
            click_used = true;
        }
        // The world point under the mouse (in main-view px), and its cell.
        let pt = if in_window { zoom.src().point() + (mouse - zdst.point()) / zoom.factor } else { vmouse };
        let cell = (pt - dest.point()) / CELL_PX;
        // Drawing snaps to the grid: the brush, axles, pistons' lines and
        // wires sit on the middle of the cell under the mouse (only
        // dragging an object keeps the exact point).
        let gcell = cell.floor() + Vec2::splat(0.5);
        let gpt = gcell * CELL_PX;
        let in_world = (in_window || (Cam::view().contains(mouse) && dest.contains(vmouse) && !over_ui && !(zoom.state == ZoomState::Locked && zdst.contains(mouse)))) && zoom.state != ZoomState::Aiming && !click_used;
        let cell_u = (cell.x.clamp(0.0, w.w as f32 - 1.0) as usize, cell.y.clamp(0.0, w.h as f32 - 1.0) as usize);
        let ctrl = is_key_down(KeyCode::LeftControl) || is_key_down(KeyCode::RightControl);
        let shift = is_key_down(KeyCode::LeftShift) || is_key_down(KeyCode::RightShift);
        let alt = is_key_down(KeyCode::LeftAlt) || is_key_down(KeyCode::RightAlt);
        // As in TPT: Alt snaps a line to 45° (a box to a square).
        let snap = alt.then_some(std::f32::consts::FRAC_PI_4);

        // ---- Mouse: tools ----
        let wheel = mouse_wheel().1;
        if wheel != 0.0 && !app.menu && (zoom.state == ZoomState::Aiming || in_window) {
            zoom.factor = (zoom.factor * if wheel > 0.0 { 1.25 } else { 0.8 }).clamp(1.5, 24.0);
        } else if wheel != 0.0 && w.bodies.grab.is_some() {
            // Turning what's carried (below).
        } else if wheel != 0.0 && in_world && !app.menu && app.mode == Mode::Axle && let Some(k) = bodies::motor_near(&w, bodies::v2(gcell.x, gcell.y), 3.0) {
            // Scrolling over a motor: its speed (through nought: the other way).
            let m = w.bodies.joints[k].motor.get_or_insert(0.0);
            *m = (*m + if wheel > 0.0 { 1.0 } else { -1.0 }).clamp(-40.0, 40.0);
            let m = *m;
            app.say(match m {
                0.0 => "Motor: stopped (holds still)".to_string(),
                _ => format!("Motor: {:.0} rpm {}", (m * 60.0 / std::f32::consts::TAU).abs(), if m > 0.0 { "clockwise" } else { "anticlockwise" }),
            });
        } else if wheel != 0.0 && in_world && !app.menu && app.mode == Mode::Wire && !ctrl && forge_sim::devices::adjustable(w.mat[w.idx(cell_u.0, cell_u.1)]) {
            // Wires: scrolling over a device changes its setting (Shift:
            // finely), the whole of it at once.
            let i = w.idx(cell_u.0, cell_u.1);
            if let Some(s) = forge_sim::devices::adjust(&mut w, i, wheel > 0.0, shift) {
                app.say(format!("{}: {}", mat::get(w.mat[i]).name, fmt_setting(&app, s)));
            }
        } else if wheel != 0.0 && in_world && !app.menu && (ctrl || shift || alt) {
            // The brush: Ctrl: its size; Shift: across only, Alt: up and
            // down only.
            let grow = |r: f32| {
                let step = if r < 2.0 { 0.5 } else { (r * 0.1).ceil() };
                (r + if wheel > 0.0 { step } else { -step }).clamp(0.5, 60.0)
            };
            if !alt || ctrl {
                app.brush = grow(app.brush);
            }
            if !shift || ctrl {
                app.brush_y = grow(app.brush_y);
            }
        } else if wheel != 0.0 && !app.menu && Cam::view().contains(mouse) && !over_ui {
            cam.zoom_at(if wheel > 0.0 { 1.2 } else { 1.0 / 1.2 }, mouse, dest);
        }
        let left = is_mouse_button_down(MouseButton::Left);
        let right = is_mouse_button_down(MouseButton::Right);
        let pressed = is_mouse_button_pressed(MouseButton::Left) || is_mouse_button_pressed(MouseButton::Right);
        let heat_mode = matches!(app.mode, Mode::Heat | Mode::Cool);
        // Left: the picked material (or tool); right: the right-hand one
        // (as in TPT; erasing unless one is set).
        let brush = |app: &App, right: bool| -> Brush {
            if right && app.right != EMPTY {
                Brush { mat: app.right, aux: 0, replace: app.replace, patchy: false, temp: None }
            } else if right || app.mode == Mode::Erase {
                Brush::erase()
            } else {
                let m = app.paint_material();
                let aux = app.paint_aux();
                let temp = match m {
                    mat::HEATER | mat::COOLER => Some(aux as f32),
                    _ => None,
                };
                Brush { mat: m, aux, replace: app.replace, patchy: false, temp }
            }
        };
        let selecting = sel.active(&app);
        if selecting {
            let released = is_mouse_button_released(MouseButton::Left);
            if (in_world && is_mouse_button_pressed(MouseButton::Left)) || released || sel.floating.is_some() {
                let p = in_world && is_mouse_button_pressed(MouseButton::Left);
                sel_mouse(&mut w, &mut sel, &mut history, &mut app, cell_u, p, released, shift);
            }
            if is_mouse_button_pressed(MouseButton::Right) && in_world {
                if sel.region.is_none() && sel.floating.is_none() {
                    // Nothing picked: back to drawing.
                    app.select = false;
                    sel.after = None;
                }
                sel_op(&mut w, &mut sel, &mut history, &mut app, SelOp::Cancel, cell_u);
            }
        }
        // ---- Mechanics (J): move things, axles, motors ----
        let axles = app.mode == Mode::Axle && !selecting;
        if axles && in_world && !app.menu {
            // (Grabbing an object takes hold of it at the exact point.)
            let exact = bodies::v2(cell.x, cell.y);
            let p = bodies::v2(gcell.x, gcell.y);
            let i = w.idx(cell_u.0, cell_u.1);
            if is_mouse_button_pressed(MouseButton::Left) {
                history.save(&w);
                match app.mech {
                    Mech::Move => {
                        // Pick it up (a fixed piece starts moving).
                        let id = if w.body_on(w.edit, i) != 0 {
                            Some(w.body_on(w.edit, i))
                        } else {
                            match bodies::piece(&w, i) {
                                Ok(c) => {
                                    let id = bodies::make(&mut w, &c);
                                    app.say(format!("Moving: {} cells  (right-click: fix it in place)", c.len()));
                                    id
                                }
                                Err("not a solid") => None,
                                Err(e) => {
                                    app.say(format!("That piece is {e}: select it (S) and press M, or draw it in another material"));
                                    None
                                }
                            }
                        };
                        if let Some(b) = id.and_then(|id| w.bodies.get(id)) {
                            w.bodies.grab = Some(bodies::Grab { id: b.id, at: b.to_local(exact), to: exact, angle: b.angle });
                        }
                    }
                    Mech::Slide => slide_from = Some(gcell),
                    Mech::Axle | Mech::Motor => {
                        let motor = app.mech == Mech::Motor;
                        if let Some(k) = bodies::axle_near(&w, p, 1.5) {
                            // One here already: an axle becomes a motor (with the
                            // motor tool), else it comes out.
                            let j = &mut w.bodies.joints[k];
                            if motor && j.motor.is_none() {
                                j.motor = Some(6.0);
                                app.say("Now a motor  (scroll over it: speed)");
                            } else {
                                w.bodies.joints.remove(k);
                                app.say(if motor { "Motor taken out" } else { "Axle taken out" });
                            }
                        } else {
                            // Fixed pieces there start moving: the one
                            // clicked, and one of another material it
                            // meets there (so a click on the seam joins
                            // the two).
                            if w.body_on(w.edit, i) == 0
                                && let Ok(c) = bodies::piece(&w, i)
                            {
                                bodies::make(&mut w, &c);
                            }
                            let near = |w: &World| {
                                let mut v: Vec<usize> = Vec::new();
                                for dy in -2i32..=2 {
                                    for dx in -2i32..=2 {
                                        let (x, y) = (cell_u.0 as i32 + dx, cell_u.1 as i32 + dy);
                                        if x < 0 || y < 0 || x >= w.w as i32 || y >= w.h as i32 {
                                            continue;
                                        }
                                        if (x as f32 + 0.5 - p.x).hypot(y as f32 + 0.5 - p.y) <= 1.6 {
                                            v.push(w.idx(x as usize, y as usize));
                                        }
                                    }
                                }
                                v
                            };
                            let moving = |w: &World| {
                                let mut ids: Vec<u16> = near(w).iter().map(|&j| w.body_on(w.edit, j)).filter(|&b| b != 0).collect();
                                ids.sort();
                                ids.dedup();
                                ids.len()
                            };
                            if moving(&w) < 2 {
                                for j in near(&w) {
                                    if w.body_on(w.edit, j) == 0
                                        && let Ok(c) = bodies::piece(&w, j)
                                    {
                                        bodies::make(&mut w, &c);
                                        break;
                                    }
                                }
                            }
                            let what = if motor { "Motor" } else { "Axle" };
                            match bodies::add_axle(&mut w, p, motor.then_some(6.0)) {
                                0 => app.say(format!("Click on a solid to put a{} {} through it", if motor { "" } else { "n" }, what.to_lowercase())),
                                1 => app.say(format!("{what}: held to the world{}", if motor { "  (scroll over it: speed)" } else { ", free to turn" })),
                                _ => app.say(format!("{what} joining the two")),
                            }
                        }
                    }
                }
            }
            if is_mouse_button_pressed(MouseButton::Right) {
                history.save(&w);
                let n = if app.mech == Mech::Move { 0 } else { bodies::remove_axles(&mut w, p, 2.5) };
                if n > 0 {
                    app.say(format!("Took out {n} axle{}", if n == 1 { "" } else { "s" }));
                } else if w.body_on(w.edit, i) != 0 {
                    let id = w.body_on(w.edit, i);
                    bodies::release(&mut w, id);
                    app.say("Fixed in place");
                }
            }
        }
        // Slide: on release, what was under the press slides along the
        // line dragged (a click lets a piston turn freely again).
        if let Some(a) = slide_from
            && !left
        {
            slide_from = None;
            let i = w.idx((a.x.max(0.0) as usize).min(w.w - 1), (a.y.max(0.0) as usize).min(w.h - 1));
            let d = slide_vec(gcell - a, alt);
            let mut id = w.body_on(w.edit, i);
            if id == 0 && d.length() > 2.0 {
                match bodies::piece(&w, i) {
                    Ok(c) => id = bodies::make(&mut w, &c).unwrap_or(0),
                    Err("not a solid") => {}
                    Err(e) => app.say(format!("That piece is {e}: select it (S) and press M first")),
                }
            }
            if let Some(b) = w.bodies.list.iter_mut().find(|b| b.id == id && id != 0) {
                if d.length() > 2.0 {
                    b.upright = true;
                    b.slide = d.x.atan2(d.y).rem_euclid(std::f32::consts::PI);
                    app.say(format!("Piston: slides at {}° (no turning)", angle_deg(d) % 180));
                } else if b.upright {
                    b.upright = false;
                    app.say("Free to turn again");
                } else {
                    app.say("Drag across it the way it should slide");
                }
            } else if d.length() <= 2.0 {
                app.say("Drag across a solid the way it should slide");
            }
        }
        // ---- Wires (W): link sensors to devices ----
        let wires = app.mode == Mode::Wire && !selecting;
        if wires && !app.menu {
            // R over a fan, pump or one-way valve turns it (Shift: back).
            if in_world && !ctrl && is_key_pressed(KeyCode::R) {
                let i = w.idx(cell_u.0, cell_u.1);
                if let Some(d) = forge_sim::devices::turn(&mut w, i, shift) {
                    app.say(format!("{}: {}", mat::get(w.mat[i]).name, ["→", "↓", "←", "↑"][d as usize]));
                }
            }
            let here = in_world.then(|| wire_end(&w, cell_u));
            if is_mouse_button_pressed(MouseButton::Left) && in_world {
                match here.flatten() {
                    Some(e) => wire_from = Some(e),
                    None => {
                        if let Some(k) = link_near(&w, gcell, 1.5) {
                            history.save(&w);
                            w.links[k].flip = !w.links[k].flip;
                            app.say(if w.links[k].flip { "Flipped: on while its sensor is off" } else { "On while its sensor is on" });
                        }
                    }
                }
            }
            if is_mouse_button_pressed(MouseButton::Right) && in_world {
                if let Some(k) = link_near(&w, gcell, 1.5) {
                    history.save(&w);
                    w.links.remove(k);
                    app.say("Wire cut");
                } else if let Some(e) = here.flatten() {
                    let s = w.stretch(e);
                    let before = w.links.len();
                    history.save(&w);
                    w.links.retain(|l| !s.contains(&l.from) && !s.contains(&l.to));
                    let n = before - w.links.len();
                    if n > 0 {
                        app.say(format!("Cut {n} wire{}", if n == 1 { "" } else { "s" }));
                    }
                }
            }
            if let Some(a) = wire_from
                && !left
            {
                wire_from = None;
                let s = w.stretch(a);
                match here.flatten() {
                    Some(b) if s.contains(&b) => {
                        if w.mat_at(a) == mat::SWITCH {
                            history.save(&w);
                            let on = w.aux_of(a) & 1 == 0;
                            for c in s {
                                w.set_aux_of(c, on as u16);
                            }
                            app.say(if on { "Switched on" } else { "Switched off" });
                        } else {
                            app.say(wire_hint(w.mat_at(a)));
                        }
                    }
                    Some(b) => {
                        history.save(&w);
                        match w.link(a, b) {
                            Ok(()) => app.say("Linked  (click the wire to flip it, right-click to cut it)"),
                            Err(e) => {
                                history.undo.pop();
                                app.say(format!("Can't: {e}"));
                            }
                        }
                    }
                    None => app.say("Let go over a device to link it"),
                }
            }
        } else {
            wire_from = None;
        }
        // Carrying: the held point follows the mouse; scroll (or R) turns it.
        if axles && left && let Some(g) = &mut w.bodies.grab {
            g.to = bodies::v2(cell.x.clamp(0.0, w.w as f32), cell.y.clamp(0.0, w.h as f32));
            let step = 15f32.to_radians();
            if wheel != 0.0 {
                g.angle += if wheel > 0.0 { step } else { -step };
            }
            if is_key_pressed(KeyCode::R) {
                g.angle += if shift { -std::f32::consts::FRAC_PI_2 } else { std::f32::consts::FRAC_PI_2 };
            }
            if app.paused {
                bodies::step_held(&mut w, 1.0 / 60.0);
            }
        } else {
            w.bodies.grab = None;
        }
        // ---- Drawing, as in TPT ----
        // Shift+drag: a line; Ctrl+drag: a box; Ctrl+Shift+click: flood
        // fill; middle click or Alt+click: pick up what's under the mouse.
        let middle = pick_click;
        if in_world && !app.menu && (middle || (alt && is_mouse_button_pressed(MouseButton::Left) && !shift && !ctrl)) {
            let i = w.idx(cell_u.0, cell_u.1);
            let m = w.mat_on(w.edit, i);
            let msg = app.sample(m);
            // A device's setting comes with it.
            if w.edit == 0 {
                take_setting(&mut app, &w, i);
            }
            app.say(msg);
        } else if measuring && in_world && !app.menu {
            // The ruler: drag from one point to another (Ctrl: a box;
            // Shift: in steps of 15°); right-click clears it.
            if is_mouse_button_pressed(MouseButton::Left) {
                ruler = Some(Ruler { a: gcell, b: gcell, area: ctrl });
            } else if is_mouse_button_pressed(MouseButton::Right) {
                ruler = None;
            }
            if left && let Some(r) = ruler.as_mut() {
                r.b = if shift && !r.area { r.a + snap_vec(gcell - r.a, std::f32::consts::PI / 12.0) } else { gcell };
            }
        } else if pressed && in_world && !selecting && !axles && !wires {
            history.save(&w);
            if right || !heat_mode {
                if ctrl && shift {
                    let b = brush(&app, right);
                    w.fill(cell_u.0, cell_u.1, &b);
                } else if ctrl {
                    drag_from = Some((gcell, right, Drag::Rect));
                } else if shift {
                    drag_from = Some((gcell, right, Drag::Line));
                }
            }
        }
        let painting = in_world && (left || right) && drag_from.is_none() && !selecting && !axles && !wires && !measuring && !(ctrl && shift) && !(alt && !app.menu);
        if painting {
            let from = last_cell.unwrap_or(gcell);
            if heat_mode && !right {
                let sign = if app.mode == Mode::Heat { 1.0 } else { -1.0 };
                w.heat_pen(gcell.x, gcell.y, app.pen(), sign * app.heat_rate, get_frame_time().min(0.05));
            } else {
                let mut b = brush(&app, right);
                b.patchy = !app.replace;
                w.paint_line_pen((from.x, from.y), (gcell.x, gcell.y), app.pen(), &b);
            }
            last_cell = Some(gcell);
        } else {
            last_cell = None;
        }
        // Line / box: put down on release.
        let mut snapped = false;
        if let Some((start, erase, kind)) = drag_from {
            let lim = vec2(w.w as f32 - 0.01, w.h as f32 - 0.01);
            let mut end = gcell.clamp(Vec2::ZERO, lim);
            let d = end - start;
            // Alt snaps (as in TPT); without it a line within a few degrees
            // of a multiple of 45°, or a box nearly square, snaps anyway.
            let step = std::f32::consts::FRAC_PI_4;
            let near = match kind {
                Drag::Line => (snap_vec(d, step) - d).length() <= (d.length() * 0.07).max(0.6),
                Drag::Rect => (d.x.abs() - d.y.abs()).abs() <= (d.x.abs().max(d.y.abs()) * 0.06).max(0.6),
            };
            if snap.is_some() || (near && d.length() > 3.0) {
                end = match kind {
                    // Along a 45° direction, to a whole number of cells
                    // (the end on a cell's middle, as the start is).
                    Drag::Line => {
                        let u = snap_vec(d, step).normalize_or_zero();
                        let g = vec2(u.x.round(), u.y.round());
                        start + g * (d.dot(g) / g.length_squared().max(1.0)).round()
                    }
                    Drag::Rect => start + vec2(d.x.signum(), d.y.signum()) * d.x.abs().max(d.y.abs()),
                }
                .clamp(Vec2::ZERO, lim);
                snapped = true;
            }
            drag_end = end;
            if !(left || right) {
                let b = brush(&app, erase);
                match kind {
                    Drag::Line => w.paint_line_pen((start.x, start.y), (end.x, end.y), app.pen(), &b),
                    Drag::Rect => w.paint_rect((start.x, start.y), (end.x, end.y), &b),
                }
                drag_from = None;
            }
        }

        // Leaving selecting: a paste is dropped, a move put back.
        if !app.select {
            if sel.floating.is_some() {
                sel_op(&mut w, &mut sel, &mut history, &mut app, SelOp::Cancel, cell_u);
            }
            sel.region = None;
            sel.start = None;
        }

        // ---- Step ----
        if !app.paused || app.step_once {
            let t0 = Instant::now();
            // 60 steps per second of real time (times the speed), at most
            // 3 a frame: the picture keeps up even when the physics can't.
            step_debt += if app.step_once { 1.0 } else { app.speed * get_frame_time().min(0.1) * 60.0 };
            let mut n = 0;
            // (And no more than ~20 ms of them: if the physics is slow, it
            // runs slower rather than the picture stuttering.)
            while step_debt >= 1.0 && n < 3 && (n == 0 || t0.elapsed().as_secs_f32() * 1000.0 + app.step_ms < 22.0) {
                before.clear();
                before.extend(w.bodies.list.iter().map(|b| (b.id, (b.pos, b.angle))));
                w.step(1.0 / 60.0);
                step_debt -= 1.0;
                n += 1;
            }
            step_debt = step_debt.min(2.0);
            if n > 0 {
                app.step_ms = app.step_ms * 0.9 + t0.elapsed().as_secs_f32() * 100.0 / n as f32;
            }
            app.step_once = false;
        }
        if frame % 10 == 1 {
            labels = readouts(&w, &app);
            marks = arrows(&w);
        }

        // ---- Draw ----
        clear_background(Color::from_rgba(8, 8, 11, 255));
        canvas.paint(&w, app.view);
        // Moving objects are drawn between where they were before the last
        // step and where they are, as far on as the next step is due: they
        // move smoothly however the steps fall among the frames. (Put back
        // after drawing.)
        let shown_at = if app.paused { 1.0 } else { step_debt.clamp(0.0, 1.0) };
        let held = w.bodies.grab.map(|g| g.id);
        let mut real_poses = Vec::new();
        for b in w.bodies.list.iter_mut() {
            real_poses.push((b.pos, b.angle));
            if Some(b.id) == held {
                continue;
            }
            if let Some(&(p0, a0)) = before.get(&b.id)
                && b.pos.sub(p0).len() < 60.0
            {
                let k = shown_at as f32;
                b.pos = p0.add(b.pos.sub(p0).mul(k));
                let da = (b.angle - a0 + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI;
                b.angle = a0 + da * k;
            }
        }
        set_camera(&cam.camera());
        canvas.draw(&w, dest, w.edit);
        if let Some(f) = &sel.floating
            && sel.ghost.as_ref().is_none_or(|g| g.1 != sel.version)
        {
            sel.ghost = Some((ghost_texture(&f.clip), sel.version));
        }
        // Things drawn on the world (main view, and again magnified).
        // Mechanics: what's under the mouse (the object, or the piece a
        // click would set moving).
        let lit: Vec<usize> = if axles && in_world && app.mech == Mech::Move && w.bodies.grab.is_none() {
            let i = w.idx(cell_u.0, cell_u.1);
            if w.body_on(w.edit, i) != 0 {
                w.bodies.get(w.body_on(w.edit, i)).map(|b| b.stamped.iter().map(|&(i, _)| i as usize).collect()).unwrap_or_default()
            } else {
                bodies::piece(&w, i).unwrap_or_default()
            }
        } else {
            Vec::new()
        };
        let overlays = |px: f32| {
            for a in &marks {
                draw_arrow(a.at * CELL_PX, a.dir, 12.0 * px.max(0.35));
            }
            let accent = Color::new(0.45, 0.75, 1.0, 0.9);
            if let Some(f) = &sel.floating {
                let (x0, y0) = (cell_u.0 as i32 + f.grab.0, cell_u.1 as i32 + f.grab.1);
                let r = Rect::new(x0 as f32 * CELL_PX, y0 as f32 * CELL_PX, f.clip.w as f32 * CELL_PX, f.clip.h as f32 * CELL_PX);
                if let Some((t, _)) = &sel.ghost {
                    draw_texture_ex(t, r.x, r.y, WHITE, DrawTextureParams { dest_size: Some(r.size()), ..Default::default() });
                }
                dashed_rect(r, accent, px);
            } else if sel.active(&app) {
                if let Some(a) = sel.start {
                    let (x0, y0) = (a.0.min(cell_u.0), a.1.min(cell_u.1));
                    let r = region_px(Region { x: x0, y: y0, w: a.0.abs_diff(cell_u.0) + 1, h: a.1.abs_diff(cell_u.1) + 1 });
                    draw_rectangle(r.x, r.y, r.w, r.h, Color::new(0.45, 0.75, 1.0, 0.07));
                    dashed_rect(r, accent, px);
                }
                if let Some(rg) = sel.region {
                    let r = region_px(rg);
                    draw_rectangle(r.x, r.y, r.w, r.h, Color::new(0.45, 0.75, 1.0, 0.06));
                    dashed_rect(r, accent, px);
                }
            }
            // Wires: shown while the wire tool is on.
            if app.mode == Mode::Wire {
                let lit_of = |e: signals::End| w.stretch(e).iter().any(|&c| signals::lit(w.mat_at(c), w.aux_of(c)));
                for l in &w.links {
                    let (a, b) = (end_pos(&w, l.from) * CELL_PX, end_pos(&w, l.to) * CELL_PX);
                    let on = lit_of(l.from) != l.flip;
                    let col = if on { Color::new(1.0, 0.85, 0.3, 0.95) } else { Color::new(0.75, 0.78, 0.85, 0.7) };
                    draw_line(a.x, a.y, b.x, b.y, 1.5 * px, col);
                    draw_circle(a.x, a.y, 2.2 * px, col);
                    let d = (b - a).normalize_or_zero();
                    let n = vec2(-d.y, d.x);
                    let tip = b - d * 3.0 * px;
                    draw_triangle(tip, tip - d * 6.0 * px + n * 3.5 * px, tip - d * 6.0 * px - n * 3.5 * px, col);
                    if l.flip {
                        let m = (a + b) * 0.5;
                        draw_circle_lines(m.x, m.y, 3.5 * px, 1.2 * px, col);
                    }
                }
                if let Some(e) = wire_from {
                    let a = end_pos(&w, e) * CELL_PX;
                    draw_line(a.x, a.y, gpt.x, gpt.y, 1.5 * px, Color::new(1.0, 0.85, 0.35, 0.9));
                }
            }
            // Tool preview.
            if (in_world || drag_from.is_some()) && !sel.active(&app) {
                let k = mat::get(app.paint_material()).color;
                let c = match app.mode {
                    Mode::Heat => Color::new(1.0, 0.5, 0.3, 0.8),
                    Mode::Cool => Color::new(0.4, 0.7, 1.0, 0.8),
                    Mode::Erase => Color::new(1.0, 0.4, 0.4, 0.7),
                    Mode::Axle | Mode::Wire => Color::new(1.0, 0.85, 0.35, 0.9),
                    Mode::Paint => Color::from_rgba(k[0].max(90), k[1].max(90), k[2].max(90), 220),
                };
                let c = if right { Color::new(1.0, 0.4, 0.4, 0.7) } else { c };
                let (rx, ry) = (app.brush * CELL_PX, app.brush_y * CELL_PX);
                let ring = |p: Vec2| draw_cells_outline(p / CELL_PX, app.tip, app.brush, app.brush_y, px, c);
                match drag_from.map(|d| (d.0, d.2)) {
                    Some((s, Drag::Line)) => {
                        let (a, b) = (s * CELL_PX, drag_end * CELL_PX);
                        draw_line(a.x, a.y, b.x, b.y, (rx + ry).max(px), Color::new(c.r, c.g, c.b, 0.35));
                        ring(a);
                        ring(b);
                    }
                    Some((s, Drag::Rect)) => {
                        // The cells it will fill.
                        let (lo, hi) = (s.min(drag_end).floor(), s.max(drag_end).floor() + Vec2::ONE);
                        let (a, b) = (lo * CELL_PX, hi * CELL_PX);
                        draw_rectangle(a.x, a.y, b.x - a.x, b.y - a.y, Color::new(c.r, c.g, c.b, 0.25));
                        draw_rectangle_lines(a.x, a.y, b.x - a.x, b.y - a.y, px, c);
                    }
                    None if app.mode == Mode::Axle => {
                        for &i in &lit {
                            let (x, y) = ((i % w.w) as f32 * CELL_PX, (i / w.w) as f32 * CELL_PX);
                            draw_rectangle(x, y, CELL_PX, CELL_PX, Color::new(1.0, 0.85, 0.35, 0.16));
                        }
                        let near = bodies::axle_near(&w, bodies::v2(gcell.x, gcell.y), 1.5);
                        match app.mech {
                            Mech::Move => draw_circle(pt.x, pt.y, 1.5 * px, c),
                            Mech::Slide => {
                                // The pistons' lines; the one being drawn.
                                for b in &w.bodies.list {
                                    if let Some(a) = b.axis() {
                                        let r = (b.size().0.max(b.size().1) as f32 * 0.5 + 6.0) * CELL_PX;
                                        let (q, d) = (vec2(b.pos.x, b.pos.y) * CELL_PX, vec2(a.x, a.y) * r);
                                        dashed_line(q - d, q + d, px, Color::new(c.r, c.g, c.b, 0.6));
                                    }
                                }
                                if let Some(a) = slide_from {
                                    let d = slide_vec(gcell - a, alt);
                                    let (p0, p1) = (a * CELL_PX, (a + d) * CELL_PX);
                                    draw_line(p0.x, p0.y, p1.x, p1.y, 1.5 * px, c);
                                    draw_circle(p0.x, p0.y, 2.0 * px, c);
                                } else {
                                    draw_circle_lines(gpt.x, gpt.y, 3.0 * px, px, c);
                                }
                            }
                            _ => {
                                // Where an axle would go (it takes what's
                                // within 1.6 cells); red: a click takes the
                                // one there out.
                                let out = near.is_some_and(|k| app.mech == Mech::Axle || w.bodies.joints[k].motor.is_some());
                                let c = if out { Color::new(1.0, 0.4, 0.4, 0.9) } else { c };
                                let r = 1.6 * CELL_PX;
                                draw_circle_lines(gpt.x, gpt.y, r, px, c);
                                draw_line(gpt.x - r * 0.5, gpt.y, gpt.x + r * 0.5, gpt.y, px, c);
                                draw_line(gpt.x, gpt.y - r * 0.5, gpt.x, gpt.y + r * 0.5, px, c);
                                if app.mech == Mech::Motor && !out {
                                    draw_arrow_arc(gpt, r * 1.5, px, c);
                                }
                            }
                        }
                        if let Some(g) = w.bodies.grab
                            && let Some(b) = w.bodies.get(g.id)
                        {
                            let q = b.to_world(g.at);
                            draw_line(q.x * CELL_PX, q.y * CELL_PX, g.to.x * CELL_PX, g.to.y * CELL_PX, px, c);
                            draw_circle(q.x * CELL_PX, q.y * CELL_PX, 2.0 * px, c);
                        }
                    }
                    None if app.mode == Mode::Wire => {
                        if let Some(e) = wire_end(&w, cell_u) {
                            for c2 in w.stretch(e) {
                                let q = end_pos(&w, c2) * CELL_PX;
                                draw_rectangle(q.x - CELL_PX * 0.5, q.y - CELL_PX * 0.5, CELL_PX, CELL_PX, Color::new(1.0, 0.85, 0.35, 0.25));
                            }
                        }
                        draw_circle_lines(gpt.x, gpt.y, 3.0 * px, px, c);
                    }
                    // Ctrl+Shift: a fill; Ctrl: a box's corner.
                    None if ctrl && shift && !heat_mode => draw_circle(pt.x, pt.y, 3.0 * px, c),
                    None if ctrl && !heat_mode => {
                        draw_line(pt.x - 6.0 * px, pt.y, pt.x + 6.0 * px, pt.y, px, c);
                        draw_line(pt.x, pt.y - 6.0 * px, pt.x, pt.y + 6.0 * px, px, c);
                    }
                    _ => ring(gcell * CELL_PX),
                }
            }
            // Axles: a hub on each (a motor's has an arrow round it).
            for j in &w.bodies.joints {
                let Some((pa, _)) = w.bodies.joint_points(j) else { continue };
                let p = vec2(pa.x, pa.y) * CELL_PX;
                let r = (1.1 * CELL_PX).max(3.0 * px);
                draw_circle(p.x, p.y, r, Color::new(0.1, 0.1, 0.12, 0.9));
                draw_circle_lines(p.x, p.y, r, 1.2 * px, Color::new(0.85, 0.85, 0.9, 0.95));
                if let Some(m) = j.motor {
                    // An arc and arrowhead, the way it drives.
                    let rr = r + 2.5 * px;
                    let sgn = m.signum();
                    let n = 10;
                    for k in 0..n {
                        let (a0, a1) = (k as f32 / n as f32 * 4.5, (k + 1) as f32 / n as f32 * 4.5);
                        let q = |a: f32| p + vec2((a * sgn).cos(), (a * sgn).sin()) * rr;
                        draw_line(q(a0).x, q(a0).y, q(a1).x, q(a1).y, 1.2 * px, Color::new(1.0, 0.85, 0.35, 0.95));
                    }
                    let a = 4.5 * sgn;
                    let tip = p + vec2(a.cos(), a.sin()) * rr;
                    let along = vec2(-a.sin(), a.cos()) * sgn;
                    let out = vec2(a.cos(), a.sin());
                    let h = 2.5 * px;
                    draw_triangle(tip + along * h, tip - along * h * 0.3 + out * h, tip - along * h * 0.3 - out * h, Color::new(1.0, 0.85, 0.35, 0.95));
                }
            }
        };
        overlays(1.0 / cam.zoom);
        // The ruler.
        if let Some(r) = ruler.filter(|_| measuring) {
            let (a, b) = (r.a * CELL_PX, r.b * CELL_PX);
            let c = Color::new(1.0, 0.85, 0.3, 0.95);
            let px = 1.0 / cam.zoom;
            if r.area {
                let rect = Rect::new(a.x.min(b.x), a.y.min(b.y), (b.x - a.x).abs(), (b.y - a.y).abs());
                draw_rectangle(rect.x, rect.y, rect.w, rect.h, Color::new(1.0, 0.85, 0.3, 0.08));
                draw_rectangle_lines(rect.x, rect.y, rect.w, rect.h, 1.5 * px, c);
            } else {
                draw_line(a.x, a.y, b.x, b.y, 1.5 * px, c);
                for e in [a, b] {
                    draw_circle(e.x, e.y, 2.5 * px, c);
                }
            }
        }
        let zframe = zoom.src();
        if zoom.state != ZoomState::Off {
            let frame_col = if zoom.state == ZoomState::Locked { Color::new(1.0, 0.85, 0.3, 0.9) } else { Color::new(1.0, 1.0, 1.0, 0.7) };
            draw_rectangle_lines(zframe.x, zframe.y, zframe.w, zframe.h, 1.0 / cam.zoom, frame_col);
        }
        set_default_camera();
        for l in &labels {
            let at = cam.to_screen(l.at);
            if !Cam::view().contains(at) {
                continue;
            }
            let tw = gui.text_width(&l.text, 11.0);
            let (x, y) = ((at.x - tw * 0.5 - 3.0).max(0.0), (at.y - 17.0).max(0.0));
            draw_rectangle(x, y, tw + 6.0, 14.0, Color::new(0.0, 0.0, 0.0, 0.6));
            gui.text(&l.text, x + 3.0, y + 1.0, 11.0, Color::new(1.0, 0.92, 0.5, 1.0));
        }
        if let Some(r) = ruler.filter(|_| measuring) {
            let t = ruler_text(r);
            let tw = gui.text_width(&t, 12.0);
            let at = cam.to_screen(r.b * CELL_PX) + vec2(12.0, 10.0);
            let v = Cam::view();
            let (x, y) = (at.x.min(v.w - tw - 10.0).max(0.0), at.y.min(v.h - 22.0).max(0.0));
            draw_rectangle(x, y, tw + 10.0, 18.0, Color::new(0.0, 0.0, 0.0, 0.7));
            gui.text(&t, x + 5.0, y + 2.0, 12.0, Color::new(1.0, 0.9, 0.55, 1.0));
        }
        // The snapped angle, by the cursor.
        let angle_of = |d: Vec2| (-d.y).atan2(d.x).to_degrees().rem_euclid(360.0).round() as i32 % 360;
        let shown = match drag_from {
            Some((s, _, Drag::Line)) if snapped && (drag_end - s).length() > 0.5 => Some(angle_of(drag_end - s)),
            _ => None,
        };
        if let Some(deg) = shown {
            gui.text(&format!("{deg}°"), mouse.x + 14.0, mouse.y + 14.0, 11.0, Color::new(1.0, 1.0, 1.0, 0.8));
        }
        if let Some(rg) = sel.region
            && sel.floating.is_none()
            && sel.active(&app)
        {
            let r = cam.to_screen(region_px(rg).point());
            gui.text("drag to move · R turn · H mirror · Ctrl+C / X · Del", r.x.max(0.0), (r.y - 16.0).max(0.0), 11.0, Color::new(0.6, 0.8, 1.0, 0.85));
        }
        // The zoom window.
        if zoom.state != ZoomState::Off {
            let frame_col = if zoom.state == ZoomState::Locked { Color::new(1.0, 0.85, 0.3, 0.9) } else { Color::new(1.0, 1.0, 1.0, 0.7) };
            draw_rectangle(zdst.x, zdst.y, zdst.w, zdst.h, Color::from_rgba(8, 8, 11, 255));
            set_camera(&zoom.camera(zdst));
            canvas.draw(&w, dest, w.edit);
            overlays(1.0 / zoom.factor);
            set_default_camera();
            draw_rectangle_lines(zdst.x - 1.0, zdst.y - 1.0, zdst.w + 2.0, zdst.h + 2.0, 2.0, frame_col);
            let hint = if zoom.state == ZoomState::Aiming { "click to lock, scroll to zoom" } else { "Z / Esc to close, scroll to zoom" };
            gui.text(&format!("×{:.1}  {hint}", zoom.factor), zdst.x + 6.0, zdst.y + zdst.h - 18.0, 12.0, frame_col);
        }
        for (b, &(p, a)) in w.bodies.list.iter_mut().zip(&real_poses) {
            (b.pos, b.angle) = (p, a);
        }
        if measuring && ruler.is_none() {
            gui.text("Measure: drag (Ctrl: a box, Shift: 15° steps) · D to stop", 10.0, 10.0, 12.0, Color::new(1.0, 0.9, 0.55, 0.9));
        }
        if let Some((msg, _)) = &app.message {
            let tw = gui.text_width(msg, 13.0);
            let vh = Cam::view().h;
            draw_rectangle(10.0, vh - 34.0, tw + 16.0, 22.0, Color::new(0.06, 0.065, 0.09, 0.9));
            gui.text(msg, 18.0, vh - 30.0, 13.0, col::TEXT);
        }
        let act = ui::draw(&mut gui, &mut w, &mut app, fps);
        // Hover: what's under the mouse.
        if in_world && !left && !right {
            let (x, y) = (cell.x as usize, cell.y as usize);
            if x < w.w && y < w.h {
                let i = w.idx(x, y);
                gui.draw_tooltip(&hover(&w, &app, i));
            }
        } else if let Some(t) = gui.tooltip.take() {
            gui.draw_tooltip(&t);
        }
        gui.tooltip = None;
        gui.end();

        // ---- Actions ----
        if act.clear {
            history.save(&w);
            w.clear();
            app.say("Cleared  (Ctrl+Z to undo)");
        }
        if let Some(k) = act.scene {
            history.save(&w);
            scenes::load(&mut w, k);
            app.say(scenes::SCENES[k].0);
        }
        if let Some(a) = act.atmosphere {
            w.set_atmosphere(a);
        }
        if act.reset_temps {
            history.save(&w);
            let amb = w.settings.ambient;
            for i in 0..w.mat.len() {
                if !forge_sim::devices::is_device(w.mat[i]) {
                    w.t[i] = amb;
                }
                w.gt[i] = amb;
                w.latent[i] = 0.0;
            }
        }
        if act.reset_pressure {
            history.save(&w);
            w.calm_gas();
            app.say("Pressure back to normal");
        }
        if act.save {
            save_world(&w, &mut app);
        }
        if let Some(p) = act.load {
            load_world(&mut w, &mut history, &mut app, &p, seed);
            canvas = Canvas::new(w.w, w.h);
        }
        if let Some(p) = act.delete {
            match std::fs::remove_file(&p) {
                Ok(()) => app.say(format!("Deleted {}", save::name(&p))),
                Err(e) => app.say(format!("Couldn't delete: {e}")),
            }
            app.saves = save::list();
        }
        if act.quit {
            break;
        }
        let mut undo = false;
        let mut redo = false;

        // ---- Keys ----
        if ctrl && is_key_pressed(KeyCode::Z) {
            if shift { redo = true } else { undo = true }
        }
        if ctrl && is_key_pressed(KeyCode::Y) {
            redo = true;
        }
        if undo && !history.undo(&mut w) {
            app.say("Nothing to undo");
        }
        if redo && !history.redo(&mut w) {
            app.say("Nothing to redo");
        }
        let sel_on = sel.active(&app) && !app.menu;
        if is_key_pressed(KeyCode::Escape) {
            if app.open.is_some() {
                app.open = None;
            } else if sel_on && (sel.floating.is_some() || sel.region.is_some()) {
                sel_op(&mut w, &mut sel, &mut history, &mut app, SelOp::Cancel, cell_u);
            } else if zoom.state != ZoomState::Off && !app.menu {
                zoom.state = ZoomState::Off;
            } else if app.menu {
                app.menu = false;
            } else {
                app.open_menu(None);
            }
        }
        if ctrl && is_key_pressed(KeyCode::Q) {
            break;
        }
        // Selections: Ctrl+V with any tool; the rest while selecting.
        if ctrl && !app.menu {
            for (key, op) in [(KeyCode::C, SelOp::Copy), (KeyCode::X, SelOp::Cut), (KeyCode::V, SelOp::Paste), (KeyCode::A, SelOp::All)] {
                if is_key_pressed(key) {
                    sel_op(&mut w, &mut sel, &mut history, &mut app, op, cell_u);
                }
            }
            if shift && is_key_pressed(KeyCode::R) && sel_on {
                sel_op(&mut w, &mut sel, &mut history, &mut app, SelOp::FlipY, cell_u);
            }
        }
        if sel_on && !ctrl {
            // As in TPT: R turns anticlockwise, Shift+R mirrors left to right.
            if is_key_pressed(KeyCode::R) {
                sel_op(&mut w, &mut sel, &mut history, &mut app, if shift { SelOp::FlipX } else { SelOp::TurnCcw }, cell_u);
            }
            if is_key_pressed(KeyCode::H) {
                sel_op(&mut w, &mut sel, &mut history, &mut app, if shift { SelOp::FlipY } else { SelOp::FlipX }, cell_u);
            }
            if is_key_pressed(KeyCode::M)
                && let Some(rg) = sel.region
                && sel.floating.is_none()
            {
                history.save(&w);
                app.say(make_body(&mut w, rg, shift));
            }
            if (is_key_pressed(KeyCode::Delete) || is_key_pressed(KeyCode::Backspace)) && (sel.region.is_some() || sel.floating.is_some()) {
                sel_op(&mut w, &mut sel, &mut history, &mut app, SelOp::Delete, cell_u);
            }
        }
        if ctrl && is_key_pressed(KeyCode::S) {
            save_world(&w, &mut app);
        }
        // Z alone: the zoom window, on letting go, and only if Ctrl played no
        // part (so a sloppy Ctrl+Z, Z down a moment before Ctrl or still
        // held after it, only undoes).
        if ctrl {
            ctrl_at = get_time();
        }
        if is_key_pressed(KeyCode::Z) {
            z_plain = !ctrl && get_time() - ctrl_at > 0.3;
        }
        if is_key_down(KeyCode::Z) && ctrl {
            z_plain = false;
        }
        if is_key_released(KeyCode::Z) && std::mem::take(&mut z_plain) && !app.menu {
            zoom.state = if zoom.state == ZoomState::Off { ZoomState::Aiming } else { ZoomState::Off };
        }
        // Plain keys wait a moment after Ctrl is let go (Ctrl+X, C, S... let
        // go of in the wrong order shouldn't erase, cool, select).
        if !ctrl && !app.menu && get_time() - ctrl_at > 0.2 {
            let digits = [KeyCode::Key1, KeyCode::Key2, KeyCode::Key3, KeyCode::Key4, KeyCode::Key5, KeyCode::Key6, KeyCode::Key7, KeyCode::Key8, KeyCode::Key9];
            for (k, key) in digits.iter().enumerate() {
                if is_key_pressed(*key) {
                    app.open = if app.open == Some(k) { None } else { Some(k) };
                }
            }
            for (key, m) in [(KeyCode::X, Mode::Erase), (KeyCode::H, Mode::Heat), (KeyCode::C, Mode::Cool)] {
                if is_key_pressed(key) && !(sel_on && key == KeyCode::H) {
                    app.mode = if app.mode == m { Mode::Paint } else { m };
                }
            }
            if is_key_pressed(KeyCode::M) && in_world && !(sel_on && sel.region.is_some()) {
                history.save(&w);
                let i = w.idx(cell_u.0, cell_u.1);
                if w.body_on(w.edit, i) != 0 {
                    let id = w.body_on(w.edit, i);
                    bodies::release(&mut w, id);
                    app.say("Fixed in place");
                } else {
                    match bodies::piece(&w, i) {
                        Ok(c) => {
                            if let Some(id) = bodies::make(&mut w, &c)
                                && let Some(b) = w.bodies.list.iter_mut().find(|b| b.id == id)
                            {
                                b.upright = shift;
                                app.say(format!("{}: {} cells", if shift { "Piston" } else { "Moving object" }, c.len()));
                            }
                        }
                        Err("not a solid") => app.say("M: point at a solid (or select some) to make it move"),
                        Err(e) => app.say(format!("That piece is {e}: select it (S) and press M")),
                    }
                }
            }
            if is_key_pressed(KeyCode::J) {
                app.mode = if app.mode == Mode::Axle { Mode::Paint } else { Mode::Axle };
            }
            if is_key_pressed(KeyCode::W) && !ctrl {
                app.mode = if app.mode == Mode::Wire { Mode::Paint } else { Mode::Wire };
                app.select = false;
            }
            if is_key_pressed(KeyCode::O) {
                app.replace = !app.replace;
                app.say(if app.replace { "Painting over things" } else { "Painting only into empty space" });
            }
            if is_key_pressed(KeyCode::U) {
                app.celsius = !app.celsius;
            }
            if is_key_pressed(KeyCode::Tab) && app.mode == Mode::Axle {
                let k = Mech::ALL.iter().position(|&x| x == app.mech).unwrap_or(0);
                let n = Mech::ALL.len();
                app.mech = Mech::ALL[if shift { (k + n - 1) % n } else { (k + 1) % n }];
            } else if is_key_pressed(KeyCode::Tab) {
                // Tab: the brush's shape (as in TPT).
                let k = Tip::ALL.iter().position(|&x| x == app.tip).unwrap_or(0);
                app.tip = Tip::ALL[if shift { (k + 2) % 3 } else { (k + 1) % 3 }];
            }
            if is_key_pressed(KeyCode::S) {
                app.select = !app.select;
                sel.after = None;
                if app.select {
                    app.say("Select: drag a box  (right-click or S: back to drawing)");
                }
            }
            if is_key_pressed(KeyCode::L) {
                // The next layer (Shift: the one before).
                let n = forge_sim::world::LAYERS as u8;
                w.edit = if shift { (w.edit + n - 1) % n } else { (w.edit + 1) % n };
                app.say(match w.edit {
                    0 => "World layer".to_string(),
                    k => format!("Parts layer {k}: solids only, touching nothing on other layers (axles join across)"),
                });
            }
            if is_key_pressed(KeyCode::F3) {
                app.show_fps = !app.show_fps;
            }
            if is_key_pressed(KeyCode::D) {
                measuring = !measuring;
                ruler = None;
            }
            if is_key_pressed(KeyCode::F11) {
                fullscreen = !fullscreen;
                set_fullscreen(fullscreen);
            }
            if is_key_pressed(KeyCode::Home) {
                cam.zoom = 0.0;
                cam.clamp(dest);
            }
            // [ ]: brush size (Alt: by one cell), as in TPT.
            for (key, up) in [(KeyCode::LeftBracket, false), (KeyCode::RightBracket, true)] {
                if is_key_pressed(key) {
                    let f = |r: f32| {
                        let step = if alt { 1.0 } else { (r * 0.2).max(1.0) };
                        (r + if up { step } else { -step }).clamp(0.5, 60.0)
                    };
                    (app.brush, app.brush_y) = (f(app.brush), f(app.brush_y));
                }
            }
            if is_key_pressed(KeyCode::Delete) && !sel_on {
                history.save(&w);
                w.clear();
                app.say("Cleared  (Ctrl+Z to undo)");
            }
            if is_key_pressed(KeyCode::A) {
                let k = Atmosphere::ALL.iter().position(|&a| a == w.settings.atmosphere).unwrap_or(0);
                let a = Atmosphere::ALL[(k + 1) % Atmosphere::ALL.len()];
                w.set_atmosphere(a);
                app.say(format!("Atmosphere: {}", a.name()));
            }
            if is_key_pressed(KeyCode::Space) {
                app.paused = !app.paused;
            }
            if is_key_pressed(KeyCode::F) || is_key_pressed(KeyCode::Period) {
                app.step_once = true;
                app.paused = true;
            }
            if is_key_pressed(KeyCode::Minus) {
                app.speed = (app.speed / 2.0).max(0.25);
            }
            if is_key_pressed(KeyCode::Equal) {
                app.speed = (app.speed * 2.0).min(4.0);
            }
            if is_key_pressed(KeyCode::G) {
                let k = Gravity::ALL.iter().position(|&g| g == w.settings.gravity).unwrap_or(0);
                w.settings.gravity = Gravity::ALL[(k + 1) % 3];
                app.say(format!("Gravity: {}", w.settings.gravity.name()));
            }
            if is_key_pressed(KeyCode::E) {
                let k = Edges::ALL.iter().position(|&e| e == w.settings.edges).unwrap_or(0);
                w.settings.edges = Edges::ALL[(k + 1) % 3];
                app.say(format!("Edges: {}", w.settings.edges.name()));
            }
            if is_key_pressed(KeyCode::V) {
                let k = View::ALL.iter().position(|&v| v == app.view).unwrap_or(0);
                app.view = View::ALL[(k + 1) % View::ALL.len()];
                app.say(format!("View: {}", app.view.name()));
            }
        }

        if let Some(path) = &auto_shot
            && frame == shot_frame
        {
            get_screen_data().export_png(path);
            println!("frame {:.2} ms (physics {:.2} ms) at {}×{} cells", get_frame_time() * 1000.0, app.step_ms, w.w, w.h);
            break;
        }
        // Pace frames to at most 144 a second.
        let spent = frame_start.elapsed().as_secs_f32();
        if spent < 1.0 / 144.0 {
            std::thread::sleep(std::time::Duration::from_secs_f32(1.0 / 144.0 - spent));
        }
        next_frame().await;
    }
}

fn save_world(w: &World, app: &mut App) {
    let p = save::new_path();
    match save::save(w, &p) {
        Ok(()) => app.say(format!("Saved as {}", save::name(&p))),
        Err(e) => app.say(format!("Couldn't save: {e}")),
    }
    app.saves = save::list();
}

/// Load a save, fitted to the window (bottom-left kept); undoable.
fn load_world(w: &mut World, history: &mut History, app: &mut App, p: &std::path::Path, seed: u64) {
    match save::load(p, seed) {
        Ok(loaded) => {
            let fitted = if (loaded.w, loaded.h) == (w.w, w.h) { loaded } else { loaded.resized(w.w, w.h) };
            history.save(w);
            *w = fitted;
            app.say(format!("Loaded {}", save::name(p)));
        }
        Err(e) => app.say(format!("Couldn't load: {e}")),
    }
}

/// What's in a cell, for the hover tooltip.
fn hover(w: &World, app: &App, i: usize) -> Vec<String> {
    let mut v = Vec::new();
    if w.edit > 0 {
        // A parts layer: what's on it here.
        let l = &w.layers[w.edit as usize - 1];
        let m = l.mat[i];
        if m == EMPTY {
            return v;
        }
        v.push(mat::get(m).name.to_string());
        if let Some(b) = w.bodies.get(l.body[i]) {
            v.push(format!("moving object · {:.1} kg · {:.0} rpm", b.mass, b.rpm()));
        }
        return v;
    }
    let m = w.mat[i];
    let gas_line = || {
        if w.settings.atmosphere.is_vacuum() {
            "Vacuum".to_string()
        } else {
            let s = (w.u[i] * w.u[i] + w.v[i] * w.v[i]).sqrt() * mat::DX * 100.0;
            let mut l = format!("{}  {} · O₂ {:.0} %", w.settings.atmosphere.name(), app.fmt_t(w.gt[i]), w.o2[i] * 100.0);
            if s >= 0.5 {
                l += &format!(" · {s:.0} cm/s");
            }
            if w.soot[i] > 0.02 {
                l += &format!(" · smoke {:.0} %", w.soot[i] * 100.0);
            }
            if w.sealed.get(i).copied().unwrap_or(false) {
                l += &format!(" · sealed, {:.2} atm", w.pr[i]);
            } else if (w.pr[i] - 1.0).abs() >= 0.005 {
                l += &format!(" · {:.2} atm", w.pr[i]);
            }
            l
        }
    };
    if m == EMPTY {
        v.push(gas_line());
        return v;
    }
    let x = mat::get(m);
    v.push(format!("{}  {}", w.name(i), app.fmt_t(w.t[i])));
    if mat::is_alloy(m) {
        v.push(alloy::describe(&w.alloys.get(w.aux[i]).comp));
    }
    let (up, down) = w.transitions(i);
    if w.latent[i] > 0.0
        && let Some(u) = up
    {
        v.push(format!("{:.0} % of the way to {}", 100.0 * w.latent[i] / (u.latent * w.mass(i)), mat::get(u.to).name.to_lowercase()));
    }
    if w.latent[i] < 0.0
        && let Some(d) = down
    {
        v.push(format!("{:.0} % of the way to {}", 100.0 * -w.latent[i] / (d.latent * w.mass(i)), mat::get(d.to).name.to_lowercase()));
    }
    if let Some(b) = x.burn
        && w.fuel[i] < 1.0
        && m != mat::LITHIUM
    {
        let _ = b;
        v.push(format!("burning: {:.0} % left", w.fuel[i] * 100.0));
    }
    match m {
        mat::SPAWNER => v.push(if w.aux[i] & 0xff == 0 { "makes: (touch it with something)".into() } else { format!("makes {}", mat::get(w.aux[i] as u8).name.to_lowercase()) }),
        mat::HEATER | mat::COOLER => v.push(format!("holds {}", app.fmt_t((w.aux[i] & !signals::OFF) as f32))),
        mat::DETECTOR | mat::AIR_THERMOMETER => v.push(format!("on above {}", app.fmt_t((w.aux[i] & !signals::LIT) as f32))),
        mat::PRESSURE_SENSOR => v.push(format!("on above {:.2} atm", (w.aux[i] & !signals::LIT) as f32 / 100.0)),
        mat::FLOW_SENSOR => v.push(format!("on above {} cm/s", w.aux[i] & !signals::LIT)),
        mat::CHECK_VALVE | mat::CHECK_OPEN => v.push(format!("lets by {}{}", ["→", "↓", "←", "↑"][(w.aux[i] & 3) as usize], if m == mat::CHECK_OPEN { ", open" } else { ", shut" })),
        mat::HOT_FILTER => v.push(format!("passes above {}", app.fmt_t(w.aux[i] as f32))),
        mat::COLD_FILTER => v.push(format!("passes below {}", app.fmt_t(w.aux[i] as f32))),
        mat::ONLY_FILTER => v.push(if w.aux[i] == 0 { "passes: (the first thing to try)".into() } else { format!("passes only {}", mat::get(w.aux[i] as u8).name.to_lowercase()) }),
        mat::CLOCK => v.push(format!("every {:.2} s", (w.aux[i] & !signals::LIT) as f32 / 60.0)),
        mat::VALVE => v.push("closed".into()),
        mat::VALVE_OPEN => v.push("open".into()),
        mat::FAN | mat::PUMP => v.push(["→", "↓", "←", "↑"][(w.aux[i] & 3) as usize].to_string()),
        mat::TURBINE => v.push(fmt_power(w.power[i])),
        _ => {}
    }
    if signals::is_sensor(m) {
        v.push(if signals::lit(m, w.aux[i]) { "on".into() } else { "off".into() });
    }
    if signals::is_switched(m) && w.aux[i] & signals::OFF != 0 && !matches!(m, mat::SPARK | mat::VALVE | mat::VALVE_OPEN) {
        v.push("switched off".into());
    }
    let wired = w.links.iter().filter(|l| l.from.cell as usize == i || l.to.cell as usize == i).count();
    if wired > 0 {
        v.push(format!("{wired} wire{}", if wired == 1 { "" } else { "s" }));
    }
    if let Some(b) = w.bodies.get(w.body_on(w.edit, i)) {
        let mut l = String::from(if b.upright { "piston" } else { "moving object" });
        l += &format!(" · {:.2} kg", b.mass);
        let rpm = b.rpm();
        if rpm.abs() >= 1.0 {
            l += &format!(" · {:.0} rpm", rpm.abs());
        }
        let speed = b.vel.len() * mat::DX * 100.0;
        if speed >= 1.0 {
            l += &format!(" · {speed:.0} cm/s");
        }
        v.push(l);
    }
    if x.gas_open {
        v.push(gas_line());
    }
    v
}

/// M on a selection: its solids become one moving object (Shift: a piston,
/// which slides straight up and down without turning). If everything solid
/// in it already moves, it's fixed back in place instead.
fn make_body(w: &mut World, rg: Region, piston: bool) -> String {
    let mut cells = Vec::new();
    let mut ids: Vec<u16> = Vec::new();
    let mut loose = 0;
    for y in rg.y..(rg.y + rg.h).min(w.h) {
        for x in rg.x..(rg.x + rg.w).min(w.w) {
            let i = w.idx(x, y);
            let m = w.mat_on(w.edit, i);
            if m == EMPTY {
                continue;
            }
            if w.body_on(w.edit, i) != 0 {
                if !ids.contains(&w.body_on(w.edit, i)) {
                    ids.push(w.body_on(w.edit, i));
                }
            } else if matches!(mat::get(m).kind, mat::Kind::Solid) && !forge_sim::devices::is_device(m) {
                cells.push(i);
            } else {
                loose += 1;
            }
        }
    }
    if cells.is_empty() {
        if ids.is_empty() {
            return if loose > 0 { "Only solids (not devices, powders or liquids) can move".into() } else { "Nothing solid selected".into() };
        }
        for &id in &ids {
            forge_sim::bodies::release(w, id);
        }
        return format!("Fixed in place again ({} object{})", ids.len(), if ids.len() == 1 { "" } else { "s" });
    }
    match forge_sim::bodies::make(w, &cells) {
        Some(id) => {
            if piston && let Some(b) = w.bodies.list.iter_mut().find(|b| b.id == id) {
                b.upright = true;
            }
            let what = if piston { "Piston" } else { "Moving object" };
            format!("{what}: {} cells  (J for axles, M again to fix it)", cells.len())
        }
        None => "Couldn't make that move".into(),
    }
}

/// `d` turned to the nearest multiple of `step` radians, keeping its length.
fn snap_vec(d: Vec2, step: f32) -> Vec2 {
    if d.length() < 1e-6 {
        return d;
    }
    let a = (d.y.atan2(d.x) / step).round() * step;
    vec2(a.cos(), a.sin()) * d.length()
}

/// A clockwise arc with an arrowhead round `p` (the motor tool's cursor).
fn draw_arrow_arc(p: Vec2, r: f32, px: f32, c: Color) {
    let q = |a: f32| p + vec2(a.cos(), a.sin()) * r;
    let n = 10;
    for k in 0..n {
        let (a0, a1) = (k as f32 / n as f32 * 4.5, (k + 1) as f32 / n as f32 * 4.5);
        draw_line(q(a0).x, q(a0).y, q(a1).x, q(a1).y, px, c);
    }
    let tip = q(4.5);
    let along = vec2(-(4.5f32).sin(), (4.5f32).cos());
    let out = vec2((4.5f32).cos(), (4.5f32).sin());
    let h = 3.0 * px;
    draw_triangle(tip + along * h, tip - along * h * 0.3 + out * h, tip - along * h * 0.3 - out * h, c);
}

/// A brush's outline at p (radii in px).

/// The sensor or device under the mouse for the wire tool: on the layer
/// being edited first, then the world, then the other layers.
fn wire_end(w: &World, c: (usize, usize)) -> Option<signals::End> {
    let i = w.idx(c.0, c.1);
    let mut order = vec![w.edit, 0];
    order.extend(1..forge_sim::world::LAYERS as u8);
    order.into_iter().find_map(|layer| {
        let m = w.mat_on(layer, i);
        ((signals::is_sensor(m) || signals::is_switched(m)) && w.body_on(layer, i) == 0).then_some(signals::End { layer, cell: i as u32 })
    })
}

/// A cell's centre (in cells).
fn end_pos(w: &World, e: signals::End) -> Vec2 {
    vec2((e.cell as usize % w.w) as f32 + 0.5, (e.cell as usize / w.w) as f32 + 0.5)
}

/// The wire passing nearest p (within r cells).
fn link_near(w: &World, p: Vec2, r: f32) -> Option<usize> {
    let dist = |a: Vec2, b: Vec2| {
        let ab = b - a;
        let t = ((p - a).dot(ab) / ab.length_squared().max(1e-6)).clamp(0.0, 1.0);
        (a + ab * t - p).length()
    };
    w.links
        .iter()
        .enumerate()
        .map(|(k, l)| (k, dist(end_pos(w, l.from), end_pos(w, l.to))))
        .filter(|&(_, d)| d <= r)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|x| x.0)
}

fn wire_hint(m: mat::Mat) -> String {
    if signals::is_sensor(m) {
        format!("{}: drag from it to a device to link them", mat::get(m).name)
    } else {
        format!("{}: drag from a sensor (contact, switch, clock, heat sensor) to it", mat::get(m).name)
    }
}

/// A piston's line as dragged: to 5° (near a multiple of 45°, or with
/// Alt: to it).
fn slide_vec(d: Vec2, alt: bool) -> Vec2 {
    let fine = snap_vec(d, 5f32.to_radians());
    let q = snap_vec(d, std::f32::consts::FRAC_PI_4);
    if alt || (q - d).length() <= d.length() * 0.07 { q } else { fine }
}

/// Angle of d in whole degrees, counter-clockwise from the right (screen
/// y is down).
fn angle_deg(d: Vec2) -> i32 {
    (-d.y).atan2(d.x).to_degrees().rem_euclid(360.0).round() as i32 % 360
}

/// The outline of the cells a brush at p (in cells) covers, drawn along
/// the grid.
fn draw_cells_outline(p: Vec2, tip: Tip, rx: f32, ry: f32, px: f32, c: Color) {
    let (rx, ry) = (rx.max(0.5), ry.max(0.5));
    let (x0, x1) = ((p.x - rx).floor() as i32, (p.x + rx).ceil() as i32);
    let (y0, y1) = ((p.y - ry).floor() as i32, (p.y + ry).ceil() as i32);
    let (wd, ht) = ((x1 - x0) as usize, (y1 - y0) as usize);
    let mut inside = vec![false; wd * ht];
    for y in 0..ht {
        for x in 0..wd {
            let (dx, dy) = ((x0 + x as i32) as f32 + 0.5 - p.x, (y0 + y as i32) as f32 + 0.5 - p.y);
            inside[y * wd + x] = tip.inside(dx, dy, rx, ry).is_some();
        }
    }
    let at = |x: i32, y: i32| x >= 0 && y >= 0 && (x as usize) < wd && (y as usize) < ht && inside[y as usize * wd + x as usize];
    let s = CELL_PX;
    for y in 0..ht as i32 {
        for x in 0..wd as i32 {
            if !at(x, y) {
                continue;
            }
            let (gx, gy) = ((x0 + x) as f32 * s, (y0 + y) as f32 * s);
            if !at(x - 1, y) {
                draw_line(gx, gy, gx, gy + s, px, c);
            }
            if !at(x + 1, y) {
                draw_line(gx + s, gy, gx + s, gy + s, px, c);
            }
            if !at(x, y - 1) {
                draw_line(gx, gy, gx + s, gy, px, c);
            }
            if !at(x, y + 1) {
                draw_line(gx, gy + s, gx + s, gy + s, px, c);
            }
        }
    }
}
