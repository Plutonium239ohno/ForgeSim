//! Forge Sim: a falling-sand sandbox with real heat.

mod render;
mod ui;

use forge_sim::mat::{self, EMPTY};
use forge_sim::scenes;
use forge_sim::world::{Atmosphere, Edges, Gravity, Settings, World};
use macroquad::prelude::*;
use render::{Canvas, View};
use sim_core::gui::Gui;
use std::time::Instant;
use ui::{App, Tool};

/// Screen pixels per cell when the window opens.
const CELL_PX: f32 = 4.0;

fn conf() -> Conf {
    Conf {
        window_title: "Forge Sim".to_owned(),
        window_width: 1600,
        window_height: 900,
        window_resizable: true,
        high_dpi: false,
        platform: miniquad::conf::Platform {
            // FORGE_X11=1 forces the X11 backend (XWayland).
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

/// Where the world is drawn: right of the panel, as big as fits.
fn world_rect(w: &World) -> (Rect, f32) {
    let (sw, sh) = (screen_width(), screen_height());
    let avail = Rect::new(ui::PANEL_W, 0.0, (sw - ui::PANEL_W).max(100.0), sh);
    let s = (avail.w / w.w as f32).min(avail.h / w.h as f32);
    let (dw, dh) = (w.w as f32 * s, w.h as f32 * s);
    (Rect::new(avail.x + (avail.w - dw) * 0.5, avail.y + (avail.h - dh) * 0.5, dw, dh), s)
}

fn env(name: &str) -> Option<String> {
    std::env::var(name).ok()
}

#[macroquad::main(conf)]
async fn main() {
    let seed = env("FORGE_SEED").and_then(|s| s.parse().ok()).unwrap_or_else(|| miniquad::date::now().to_bits());
    let (cw, ch) = (((screen_width() - ui::PANEL_W) / CELL_PX) as usize, (screen_height() / CELL_PX) as usize);
    let mut settings = Settings::default();
    // Dev automation: FORGE_ATMO=air|oxygen|nitrogen|argon|co2|vacuum,
    // FORGE_GRAVITY=vertical|radial|off, FORGE_EDGES=void|solid|wrap,
    // FORGE_SCENE=<k>, FORGE_TAB=world|view, FORGE_VIEW=heat|oxygen|flow,
    // FORGE_SHOT=<png> saves frame FORGE_FRAMES (240) and exits.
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
    let mut w = World::new(cw.max(40), ch.max(40), settings, seed);
    scenes::load(&mut w, env("FORGE_SCENE").and_then(|s| s.parse().ok()).unwrap_or(1));
    let mut canvas = Canvas::new(w.w, w.h);
    let mut ui = Gui::new();
    let mut app = App::new();
    match env("FORGE_TAB").as_deref() {
        Some("world") => app.tab = ui::Tab::World,
        Some("view") => app.tab = ui::Tab::View,
        _ => {}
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
    let mut last_cell: Option<Vec2> = None;
    let mut step_debt = 0.0f32;

    loop {
        frame += 1;
        if app.message.as_ref().is_some_and(|m| get_time() > m.1) {
            app.message = None;
        }
        let (dest, scale) = world_rect(&w);
        let mouse: Vec2 = mouse_position().into();
        ui.begin();
        let over_ui = ui::area(&app).contains(mouse) || ui.dragging();
        let cell = (mouse - dest.point()) / scale;
        let in_world = dest.contains(mouse) && !over_ui;

        // ---- Mouse: tools ----
        let wheel = mouse_wheel().1;
        if wheel != 0.0 && in_world {
            app.brush = (app.brush * if wheel > 0.0 { 1.2 } else { 1.0 / 1.2 }).clamp(0.5, 30.0);
        }
        let left = is_mouse_button_down(MouseButton::Left);
        let right = is_mouse_button_down(MouseButton::Right);
        if in_world && (left || right) {
            // Along the stroke, so fast drags leave no gaps.
            let from = last_cell.unwrap_or(cell);
            let steps = ((cell - from).length() / (app.brush * 0.5).max(0.5)).ceil().max(1.0) as usize;
            for s in 0..=steps {
                let p = from.lerp(cell, s as f32 / steps as f32);
                let tool = if right { Tool::Erase } else { app.tool };
                match tool {
                    Tool::Paint => w.paint(p.x, p.y, app.brush, app.material, app.replace),
                    Tool::Erase => w.paint(p.x, p.y, app.brush, EMPTY, true),
                    Tool::Heat | Tool::Cool => {
                        let sign = if tool == Tool::Heat { 1.0 } else { -1.0 };
                        w.heat_brush(p.x, p.y, app.brush, sign * app.heat_rate, get_frame_time().min(0.05) / (steps + 1) as f32);
                    }
                }
            }
            last_cell = Some(cell);
        } else {
            last_cell = None;
        }

        // ---- Step ----
        if !app.paused || app.step_once {
            let t0 = Instant::now();
            step_debt += if app.step_once { 1.0 } else { app.speed };
            let mut n = 0;
            while step_debt >= 1.0 && n < 8 {
                w.step(1.0 / 60.0);
                step_debt -= 1.0;
                n += 1;
            }
            app.step_ms = app.step_ms * 0.9 + t0.elapsed().as_secs_f32() * 100.0;
            app.step_once = false;
        }

        // ---- Draw ----
        clear_background(Color::from_rgba(8, 8, 11, 255));
        canvas.paint(&w, app.view);
        canvas.draw(dest);
        draw_rectangle_lines(dest.x, dest.y, dest.w, dest.h, 1.0, Color::from_rgba(60, 64, 84, 255));
        if in_world {
            let c = match app.tool {
                Tool::Heat => Color::new(1.0, 0.5, 0.3, 0.7),
                Tool::Cool => Color::new(0.4, 0.7, 1.0, 0.7),
                Tool::Erase => Color::new(1.0, 0.4, 0.4, 0.6),
                Tool::Paint => {
                    let k = mat::get(app.material).color;
                    Color::from_rgba(k[0], k[1], k[2], 200)
                }
            };
            draw_circle_lines(mouse.x, mouse.y, app.brush * scale, 1.0, c);
        }
        let act = ui::draw(&mut ui, &mut w, &mut app);
        // Hover: what's under the mouse.
        if in_world && !left && !right {
            let (x, y) = (cell.x as usize, cell.y as usize);
            if x < w.w && y < w.h {
                let i = w.idx(x, y);
                ui.draw_tooltip(&hover(&w, &app, i));
            }
        } else if let Some(t) = ui.tooltip.take() {
            ui.draw_tooltip(&t);
        }
        let typing = ui.typing();
        ui.end();

        // ---- Actions ----
        if act.clear {
            w.clear();
            app.say("Cleared");
        }
        if let Some(k) = act.scene {
            scenes::load(&mut w, k);
            app.say(format!("Scene: {}", scenes::SCENES[k].0));
        }
        if let Some(a) = act.atmosphere {
            w.set_atmosphere(a);
        }
        if act.reset_temps {
            let amb = w.settings.ambient;
            for i in 0..w.mat.len() {
                w.t[i] = amb;
                w.gt[i] = amb;
                w.latent[i] = 0.0;
            }
        }

        // ---- Keys ----
        if !typing {
            if is_key_pressed(KeyCode::Space) {
                app.paused = !app.paused;
            }
            if is_key_pressed(KeyCode::Period) {
                app.step_once = true;
            }
            if is_key_pressed(KeyCode::Tab) {
                app.panel_open = !app.panel_open;
            }
            if is_key_pressed(KeyCode::LeftBracket) {
                app.speed = (app.speed / 1.5).max(0.25);
            }
            if is_key_pressed(KeyCode::RightBracket) {
                app.speed = (app.speed * 1.5).min(4.0);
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
            }
        }

        if let Some(path) = &auto_shot
            && frame == shot_frame
        {
            get_screen_data().export_png(path);
            println!("frame {:.2} ms (physics {:.2} ms) at {}×{} cells", get_frame_time() * 1000.0, app.step_ms, w.w, w.h);
            break;
        }
        next_frame().await;
    }
}

/// What's in a cell, for the hover tooltip.
fn hover(w: &World, app: &App, i: usize) -> Vec<String> {
    let m = w.mat[i];
    let mut v = Vec::new();
    let gas_line = || {
        if w.settings.atmosphere.is_vacuum() {
            "vacuum".to_string()
        } else {
            let s = (w.u[i] * w.u[i] + w.v[i] * w.v[i]).sqrt();
            format!(
                "{} {} · {:.1} % oxygen{} · moving {:.0} cm/s",
                w.settings.atmosphere.name(),
                app.fmt_t(w.gt[i]),
                w.o2[i] * 100.0,
                if w.soot[i] > 0.01 { format!(" · smoke {:.0} %", w.soot[i] * 100.0) } else { String::new() },
                s
            )
        }
    };
    if m == EMPTY {
        v.push(gas_line());
    } else {
        let x = mat::get(m);
        v.push(format!("{}  {}", x.name, app.fmt_t(w.t[i])));
        if w.latent[i] > 0.0
            && let Some(u) = x.up
        {
            v.push(format!("{:.0} % of the way to {}", 100.0 * w.latent[i] / (u.latent * mat::mass(m)), mat::get(u.to).name.to_lowercase()));
        }
        if w.latent[i] < 0.0
            && let Some(d) = x.down
        {
            v.push(format!("{:.0} % of the way to {}", 100.0 * -w.latent[i] / (d.latent * mat::mass(m)), mat::get(d.to).name.to_lowercase()));
        }
        if let Some(b) = x.burn {
            if w.fuel[i] < 1.0 {
                v.push(format!("burning: {:.0} % left", w.fuel[i] * 100.0));
            } else if w.t[i] < b.ignite {
                v.push(format!("burns above {}", app.fmt_t(b.ignite)));
            }
        }
    }
    v
}
