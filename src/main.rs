//! Forge Sim: a falling-sand sandbox with real heat.

mod render;
mod ui;

use forge_sim::alloy;
use forge_sim::mat::{self, EMPTY};
use forge_sim::save;
use forge_sim::scenes;
use forge_sim::world::{Atmosphere, Brush, Edges, Gravity, Settings, Snapshot, World};
use macroquad::prelude::*;
use render::{Canvas, View};
use sim_core::gui::{Gui, col};
use std::time::Instant;
use ui::{App, Mode, Shape, Tab};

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

/// A readout on the world: detector temperatures, turbine power.
struct Label {
    at: Vec2,
    text: String,
}

/// Group touching detector (and turbine) cells and read them.
fn readouts(w: &World, app: &App) -> Vec<Label> {
    let mut out = Vec::new();
    let mut seen = vec![false; w.mat.len()];
    for s in 0..w.mat.len() {
        let m = w.mat[s];
        if seen[s] || !(m == mat::DETECTOR || m == mat::TURBINE) {
            continue;
        }
        let mut stack = vec![s];
        seen[s] = true;
        let (mut n, mut sum, mut sx, mut miny) = (0.0f32, 0.0f32, 0.0f32, f32::MAX);
        while let Some(i) = stack.pop() {
            n += 1.0;
            sum += if m == mat::DETECTOR { w.t[i] } else { w.power[i] };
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
        let text = if m == mat::DETECTOR { app.fmt_t(sum / n) } else { fmt_power(sum) };
        out.push(Label { at: vec2(sx / n + 0.5, miny) * CELL_PX, text });
    }
    out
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
    // FORGE_SCENE=<k>, FORGE_OPEN=world|scenes, FORGE_VIEW=heat|oxygen|flow,
    // FORGE_GROUP=<k>, FORGE_MAT=<id>, FORGE_SHOT=<png> saves frame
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
    if let Some(g) = env("FORGE_GROUP").and_then(|s| s.parse::<usize>().ok()) {
        app.open = Some(g.min(mat::GROUPS.len() - 1));
    }
    if let Some(m) = env("FORGE_MAT").and_then(|s| s.parse().ok()) {
        app.material = m;
    }
    match env("FORGE_VIEW").as_deref() {
        Some("heat") => app.view = View::Heat,
        Some("oxygen") => app.view = View::Oxygen,
        Some("flow") => app.view = View::Flow,
        _ => {}
    }
    let auto_shot = env("FORGE_SHOT");
    let shot_frame: u64 = env("FORGE_FRAMES").and_then(|s| s.parse().ok()).unwrap_or(240);
    let mut frame: u64 = 0;
    let mut history = History::default();
    let mut last_cell: Option<Vec2> = None;
    let mut drag_from: Option<(Vec2, bool)> = None; // line/box start, right button
    let mut step_debt = 0.0f32;
    let mut pending_size: Option<((usize, usize), u32)> = None;
    let mut labels: Vec<Label> = Vec::new();
    let mut fps = 60.0f32;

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
        gui.begin();
        let over_ui = ui::blocks(&app, mouse);
        let cell = (mouse - dest.point()) / CELL_PX;
        let in_world = dest.contains(mouse) && !over_ui;
        let ctrl = is_key_down(KeyCode::LeftControl) || is_key_down(KeyCode::RightControl);
        let shift = is_key_down(KeyCode::LeftShift) || is_key_down(KeyCode::RightShift);

        // ---- Mouse: tools ----
        let wheel = mouse_wheel().1;
        if wheel != 0.0 && in_world && !app.menu {
            app.brush = (app.brush * if wheel > 0.0 { 1.2 } else { 1.0 / 1.2 }).clamp(0.5, 40.0);
        }
        let left = is_mouse_button_down(MouseButton::Left);
        let right = is_mouse_button_down(MouseButton::Right);
        let pressed = is_mouse_button_pressed(MouseButton::Left) || is_mouse_button_pressed(MouseButton::Right);
        let heat_mode = matches!(app.mode, Mode::Heat | Mode::Cool);
        let brush = |app: &App, erase: bool| -> Brush {
            if erase || app.mode == Mode::Erase {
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
        if pressed && in_world {
            history.save(&w);
            if right || !heat_mode {
                match app.shape {
                    Shape::Line | Shape::Rect => drag_from = Some((cell, right)),
                    Shape::Fill => {
                        let b = brush(&app, right);
                        w.fill(cell.x as usize, cell.y as usize, &b);
                    }
                    Shape::Brush => {}
                }
            }
        }
        if in_world && (left || right) && drag_from.is_none() {
            let from = last_cell.unwrap_or(cell);
            if heat_mode && !right {
                let sign = if app.mode == Mode::Heat { 1.0 } else { -1.0 };
                w.heat_brush(cell.x, cell.y, app.brush, app.square, sign * app.heat_rate, get_frame_time().min(0.05));
            } else if app.shape == Shape::Brush {
                let mut b = brush(&app, right);
                b.patchy = !app.replace;
                w.paint_line((from.x, from.y), (cell.x, cell.y), app.brush, app.square, &b);
            }
            last_cell = Some(cell);
        } else {
            last_cell = None;
        }
        // Line / box: put down on release.
        if let Some((start, erase)) = drag_from {
            let mut end = cell.clamp(Vec2::ZERO, vec2(w.w as f32 - 0.01, w.h as f32 - 0.01));
            if shift && app.shape == Shape::Line {
                // Shift: straight lines (horizontal, vertical, 45°).
                let d = end - start;
                let a = (d.y.atan2(d.x) / std::f32::consts::FRAC_PI_4).round() * std::f32::consts::FRAC_PI_4;
                end = start + vec2(a.cos(), a.sin()) * d.length();
            }
            if !(left || right) {
                let b = brush(&app, erase);
                match app.shape {
                    Shape::Line => w.paint_line((start.x, start.y), (end.x, end.y), app.brush, app.square, &b),
                    _ => w.paint_rect((start.x, start.y), (end.x, end.y), &b),
                }
                drag_from = None;
            }
        }

        // ---- Step ----
        if !app.paused || app.step_once {
            let t0 = Instant::now();
            // 60 steps per second of real time (times the speed), at most
            // 3 a frame: the picture keeps up even when the physics can't.
            step_debt += if app.step_once { 1.0 } else { app.speed * get_frame_time().min(0.1) * 60.0 };
            let mut n = 0;
            while step_debt >= 1.0 && n < 3 {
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
        }

        // ---- Draw ----
        clear_background(Color::from_rgba(8, 8, 11, 255));
        canvas.paint(&w, app.view);
        canvas.draw(dest);
        for l in &labels {
            let tw = gui.text_width(&l.text, 11.0);
            let (x, y) = ((l.at.x - tw * 0.5 - 3.0).max(0.0), (l.at.y - 17.0).max(0.0));
            draw_rectangle(x, y, tw + 6.0, 14.0, Color::new(0.0, 0.0, 0.0, 0.6));
            gui.text(&l.text, x + 3.0, y + 1.0, 11.0, Color::new(1.0, 0.92, 0.5, 1.0));
        }
        // Tool preview.
        if in_world || drag_from.is_some() {
            let k = mat::get(app.paint_material()).color;
            let c = match app.mode {
                Mode::Heat => Color::new(1.0, 0.5, 0.3, 0.8),
                Mode::Cool => Color::new(0.4, 0.7, 1.0, 0.8),
                Mode::Erase => Color::new(1.0, 0.4, 0.4, 0.7),
                Mode::Paint => Color::from_rgba(k[0].max(90), k[1].max(90), k[2].max(90), 220),
            };
            let c = if right { Color::new(1.0, 0.4, 0.4, 0.7) } else { c };
            let r = app.brush * CELL_PX;
            let ring = |p: Vec2| {
                if app.square {
                    draw_rectangle_lines(p.x - r, p.y - r, 2.0 * r, 2.0 * r, 1.0, c);
                } else {
                    draw_circle_lines(p.x, p.y, r, 1.0, c);
                }
            };
            match (drag_from, app.shape) {
                (Some((s, _)), Shape::Line) => {
                    let (a, b) = (s * CELL_PX, mouse);
                    draw_line(a.x, a.y, b.x, b.y, (2.0 * r).max(1.0), Color::new(c.r, c.g, c.b, 0.35));
                    ring(a);
                    ring(b);
                }
                (Some((s, _)), _) => {
                    let a = s * CELL_PX;
                    let (x0, y0) = (a.x.min(mouse.x), a.y.min(mouse.y));
                    draw_rectangle(x0, y0, (a.x - mouse.x).abs(), (a.y - mouse.y).abs(), Color::new(c.r, c.g, c.b, 0.25));
                    draw_rectangle_lines(x0, y0, (a.x - mouse.x).abs(), (a.y - mouse.y).abs(), 1.0, c);
                }
                (None, Shape::Fill) if !heat_mode => {
                    draw_circle(mouse.x, mouse.y, 3.0, c);
                }
                (None, Shape::Rect) if !heat_mode => {
                    draw_line(mouse.x - 6.0, mouse.y, mouse.x + 6.0, mouse.y, 1.0, c);
                    draw_line(mouse.x, mouse.y - 6.0, mouse.x, mouse.y + 6.0, 1.0, c);
                }
                _ => ring(mouse),
            }
        }
        if let Some((msg, _)) = &app.message {
            let tw = gui.text_width(msg, 13.0);
            draw_rectangle(10.0, dest.h - 34.0, tw + 16.0, 22.0, Color::new(0.06, 0.065, 0.09, 0.9));
            gui.text(msg, 18.0, dest.h - 30.0, 13.0, col::TEXT);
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
        if is_key_pressed(KeyCode::Escape) {
            if app.open.is_some() {
                app.open = None;
            } else if app.menu {
                app.menu = false;
            } else {
                app.open_menu(None);
            }
        }
        if ctrl && is_key_pressed(KeyCode::Q) {
            break;
        }
        if ctrl && is_key_pressed(KeyCode::S) {
            save_world(&w, &mut app);
        }
        if !ctrl && !app.menu {
            let digits = [KeyCode::Key1, KeyCode::Key2, KeyCode::Key3, KeyCode::Key4, KeyCode::Key5, KeyCode::Key6];
            for (k, key) in digits.iter().enumerate() {
                if is_key_pressed(*key) {
                    app.open = if app.open == Some(k) { None } else { Some(k) };
                }
            }
            if is_key_pressed(KeyCode::Q) {
                app.square = !app.square;
            }
            for (key, m) in [(KeyCode::X, Mode::Erase), (KeyCode::H, Mode::Heat), (KeyCode::C, Mode::Cool)] {
                if is_key_pressed(key) {
                    app.mode = if app.mode == m { Mode::Paint } else { m };
                }
            }
            if is_key_pressed(KeyCode::O) {
                app.replace = !app.replace;
                app.say(if app.replace { "Painting over things" } else { "Painting only into empty space" });
            }
            if is_key_pressed(KeyCode::U) {
                app.celsius = !app.celsius;
            }
            if is_key_pressed(KeyCode::Tab) {
                app.show_fps = !app.show_fps;
            }
            if is_key_pressed(KeyCode::Minus) {
                app.brush = (app.brush / 1.2).max(0.5);
            }
            if is_key_pressed(KeyCode::Equal) {
                app.brush = (app.brush * 1.2).min(40.0);
            }
            if is_key_pressed(KeyCode::Delete) {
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
            if is_key_pressed(KeyCode::Period) {
                app.step_once = true;
                app.paused = true;
            }
            if is_key_pressed(KeyCode::LeftBracket) {
                app.speed = (app.speed / 2.0).max(0.25);
            }
            if is_key_pressed(KeyCode::RightBracket) {
                app.speed = (app.speed * 2.0).min(4.0);
            }
            for (k, s) in [(KeyCode::B, Shape::Brush), (KeyCode::L, Shape::Line), (KeyCode::R, Shape::Rect), (KeyCode::F, Shape::Fill)] {
                if is_key_pressed(k) {
                    app.shape = s;
                }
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
    let m = w.mat[i];
    let mut v = Vec::new();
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
        mat::SPAWNER => v.push(if w.aux[i] == 0 { "makes: (touch it with something)".into() } else { format!("makes {}", mat::get(w.aux[i] as u8).name.to_lowercase()) }),
        mat::HEATER | mat::COOLER => v.push(format!("holds {}", app.fmt_t(w.aux[i] as f32))),
        mat::FAN | mat::PUMP => v.push(["→", "↓", "←", "↑"][(w.aux[i] & 3) as usize].to_string()),
        mat::TURBINE => v.push(fmt_power(w.power[i])),
        _ => {}
    }
    if x.gas_open {
        v.push(gas_line());
    }
    v
}
