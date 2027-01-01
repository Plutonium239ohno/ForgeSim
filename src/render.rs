//! Drawing the world into a texture, one pixel per cell: material colours,
//! the glow of hot things (from dull red to white), flames (hot gas),
//! smoke, and the heat / oxygen / flow / pressure views.

use forge_sim::mat::{self, Device, Kind, EMPTY};
use forge_sim::world::World;
use macroquad::prelude::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum View {
    Normal,
    Heat,
    Oxygen,
    Flow,
    Pressure,
}

impl View {
    pub const ALL: [View; 5] = [View::Normal, View::Heat, View::Oxygen, View::Flow, View::Pressure];
    pub fn name(self) -> &'static str {
        match self {
            View::Normal => "Plain",
            View::Heat => "Heat",
            View::Oxygen => "O₂",
            View::Flow => "Flow",
            View::Pressure => "Pressure",
        }
    }
}

/// Colour of a black body at temperature t (K), 0..1 per channel: from a
/// table every 10 K (the fit's logarithms and powers, per cell per frame,
/// were most of drawing's time).
pub fn blackbody(t: f32) -> [f32; 3] {
    static TABLE: std::sync::LazyLock<Vec<[f32; 3]>> = std::sync::LazyLock::new(|| (0..=3900).map(|k| blackbody_fit(1000.0 + 10.0 * k as f32)).collect());
    TABLE[((t - 1000.0) * 0.1 + 0.5).clamp(0.0, 3900.0) as usize]
}

/// The black body's colour (after Tanner Helland's fit).
fn blackbody_fit(t: f32) -> [f32; 3] {
    let t = (t / 100.0).clamp(10.0, 400.0);
    let r = if t <= 66.0 { 1.0 } else { (329.7 * (t - 60.0).powf(-0.1332) / 255.0).clamp(0.0, 1.0) };
    let g = if t <= 66.0 { ((99.47 * t.ln() - 161.12) / 255.0).clamp(0.0, 1.0) } else { (288.12 * (t - 60.0).powf(-0.0755) / 255.0).clamp(0.0, 1.0) };
    let b = if t >= 66.0 {
        1.0
    } else if t <= 19.0 {
        0.0
    } else {
        ((138.52 * (t - 10.0).ln() - 305.04) / 255.0).clamp(0.0, 1.0)
    };
    [r, g, b]
}

/// How strongly something at t glows (0 below ~500 °C, 1 when white hot).
pub(crate) fn glow(t: f32) -> f32 {
    if t <= 760.0 {
        return 0.0;
    }
    ((t - 760.0) / 1100.0).min(1.0).powf(0.8)
}

/// A temperature map: black → blue → red → yellow → white (log scale);
/// from a table every kelvin up to where it is white.
fn heat_map(t: f32) -> [f32; 3] {
    static TABLE: std::sync::LazyLock<Vec<[f32; 3]>> = std::sync::LazyLock::new(|| (0..=4000).map(|k| heat_map_fit(k as f32)).collect());
    TABLE[(t + 0.5).clamp(0.0, 4000.0) as usize]
}

fn heat_map_fit(t: f32) -> [f32; 3] {
    let x = ((t.max(1.0) / 200.0).ln() / (4000.0f32 / 200.0).ln()).clamp(0.0, 1.0);
    let stops: [(f32, [f32; 3]); 6] = [
        (0.0, [0.05, 0.05, 0.25]),
        (0.12, [0.15, 0.3, 0.9]),
        (0.3, [0.2, 0.75, 0.6]),
        (0.5, [0.95, 0.25, 0.1]),
        (0.75, [1.0, 0.85, 0.2]),
        (1.0, [1.0, 1.0, 1.0]),
    ];
    for k in 1..stops.len() {
        if x <= stops[k].0 {
            let (a, b) = (stops[k - 1], stops[k]);
            let f = (x - a.0) / (b.0 - a.0);
            return [a.1[0] + (b.1[0] - a.1[0]) * f, a.1[1] + (b.1[1] - a.1[1]) * f, a.1[2] + (b.1[2] - a.1[2]) * f];
        }
    }
    [1.0, 1.0, 1.0]
}

/// Devices get a pattern: fans and pumps show their direction in
/// stripes, turbines a hatch, spawners a hint of what they make.
fn device_look(w: &World, i: usize, m: mat::Mat, aux: u16, d: Device, c: [f32; 3]) -> [f32; 3] {
    let (x, y) = ((i % w.w) as i32, (i / w.w) as i32);
    // Switched off by a signal: dimmed.
    let c = if forge_sim::signals::is_switched(m) && !matches!(d, Device::Spark | Device::Valve) && aux & forge_sim::signals::OFF != 0 { c.map(|v| v * 0.5) } else { c };
    match d {
        Device::Fan | Device::Pump => {
            let (dx, dy) = forge_sim::devices::DIRS[(aux & 3) as usize];
            // Chevrons that point the way it pushes.
            let along = x * dx + y * dy;
            let across = (x * dy - y * dx).abs();
            let k = (along - across).rem_euclid(4);
            let f = if k < 2 { 1.15 } else { 0.7 };
            c.map(|v| v * f)
        }
        Device::Electrode => {
            // Plates: stripes across.
            let f = if y.rem_euclid(3) == 0 { 0.75 } else { 1.0 };
            c.map(|v| v * f)
        }
        Device::Turbine => {
            let f = if (x + y).rem_euclid(3) == 0 { 0.65 } else { 1.0 };
            c.map(|v| v * f)
        }
        Device::Spawner if aux != 0 && (x + y).rem_euclid(2) == 0 => {
            let k = mat::get(aux as mat::Mat).color;
            [0.5 * c[0] + 0.5 * k[0] as f32 / 255.0, 0.5 * c[1] + 0.5 * k[1] as f32 / 255.0, 0.5 * c[2] + 0.5 * k[2] as f32 / 255.0]
        }
        Device::Spark => {
            // A dashed wire; bright for a moment when it fires.
            let lit = aux & 0xff > 0;
            let f = if lit { 1.5 } else if (x + y).rem_euclid(3) == 0 { 0.6 } else { 0.9 };
            c.map(|v| (v * f).min(1.0))
        }
        Device::Contact | Device::Switch | Device::Clock => sensor_look(x, y, d, c),
        Device::Port => {
            // Holes through: a bright dot in every third cell, the more of
            // them lit the deeper the layer it goes to.
            let to = (aux & 3) as i32;
            let hole = x.rem_euclid(3) == 1 && y.rem_euclid(3) == 1;
            let f = if hole { if (x / 3 + y / 3).rem_euclid(4) <= to { 1.5 } else { 0.45 } } else { 0.85 };
            c.map(|v| (v * f).min(1.0))
        }
        Device::Valve => {
            // Bars; an open valve shows only a faint frame of them.
            let bar = (x + y).rem_euclid(3) == 0;
            if m == mat::VALVE_OPEN { c.map(|v| v * if bar { 0.8 } else { 0.35 }) } else { c.map(|v| v * if bar { 0.6 } else { 1.0 }) }
        }
        Device::Filter => {
            // A mesh, fine for the gas filters, coarse for the rest.
            let n = if mat::gas_open(m) { 2 } else { 3 };
            let f = if x.rem_euclid(n) == 0 || y.rem_euclid(n) == 0 { 0.62 } else { 1.0 };
            c.map(|v| v * f)
        }
        Device::Check => {
            // Arrowheads the way it lets things through; faint while open.
            let (dx, dy) = forge_sim::devices::DIRS[(aux & 3) as usize];
            let along = x * dx + y * dy;
            let across = (x * dy - y * dx).abs();
            let k = (along + across).rem_euclid(4);
            let f = if k == 0 { 0.55 } else { 1.0 };
            let o = if m == mat::CHECK_OPEN { 0.6 } else { 1.0 };
            c.map(|v| v * f * o)
        }
        Device::Gauge | Device::Presence => {
            // Bright while on; gauges a fine grille (the air passes).
            let on = forge_sim::signals::lit(m, aux);
            let grille = d == Device::Gauge && (x + 2 * y).rem_euclid(3) == 0;
            let f = if grille { 0.7 } else { 1.0 } * if on { 1.25 } else { 0.7 };
            c.map(|v| (v * f + if on { 0.12 } else { 0.0 }).min(1.0))
        }
        Device::Detector | Device::Heater | Device::Cooler | Device::Drain | Device::Spawner => {
            let edge = (x + y).rem_euclid(2) == 0;
            c.map(|v| v * if edge { 1.0 } else { 0.85 })
        }
    }
}

/// Sensors' patterns (their light is in `solid_rgb`).
fn sensor_look(x: i32, y: i32, d: Device, c: [f32; 3]) -> [f32; 3] {
    let f = match d {
        Device::Contact => if (x + y).rem_euclid(2) == 0 { 1.0 } else { 0.85 },
        Device::Clock => if (x - y).rem_euclid(3) == 0 { 0.8 } else { 1.0 },
        _ => 1.0,
    };
    c.map(|v| v * f)
}

/// Colour of a cell (material m, extra aux) at temperature t, as drawn on
/// a layer or a moving object.
fn solid_rgb(w: &World, m: mat::Mat, aux: u16, t: f32, shade: u8, view: View) -> [f32; 3] {
    let (k, eps) = match m {
        mat::ALLOY | mat::MOLTEN_ALLOY => {
            let a = w.alloys.get(aux);
            (a.color, a.eps)
        }
        _ => (mat::get(m).color, mat::get(m).eps),
    };
    match view {
        View::Heat => heat_map(t),
        View::Normal => {
            let v = 0.9 + 0.2 * (shade as f32 / 255.0);
            let c = k.map(|k| (k as f32 / 255.0 * v).min(1.0));
            // Sensors: bright while on, dim while off.
            if forge_sim::signals::is_sensor(m) {
                let on = forge_sim::signals::lit(m, aux);
                return if on { c.map(|v| (v * 1.25 + 0.25).min(1.0)) } else { c.map(|v| v * 0.6) };
            }
            let g = glow(t) * eps.max(0.4).sqrt();
            if g > 0.0 {
                let b = blackbody(t);
                [c[0] * (1.0 - g) + b[0] * g * 1.1, c[1] * (1.0 - g) + b[1] * g, c[2] * (1.0 - g) + b[2] * g]
            } else {
                c
            }
        }
        _ => k.map(|v| v as f32 / 255.0 * 0.35),
    }
}

fn rgba(c: [f32; 3]) -> [u8; 4] {
    [(c[0].clamp(0.0, 1.0) * 255.0) as u8, (c[1].clamp(0.0, 1.0) * 255.0) as u8, (c[2].clamp(0.0, 1.0) * 255.0) as u8, 255]
}

/// A texture that keeps its size (made again when that changes).
struct Tex {
    image: Image,
    texture: Texture2D,
}

impl Tex {
    fn new(w: usize, h: usize) -> Tex {
        let image = Image::gen_image_color(w.max(1) as u16, h.max(1) as u16, BLANK);
        let texture = Texture2D::from_image(&image);
        texture.set_filter(FilterMode::Nearest);
        Tex { image, texture }
    }
    fn fit(t: &mut Option<Tex>, w: usize, h: usize) -> &mut Tex {
        if t.as_ref().is_none_or(|t| t.image.width as usize != w.max(1) || t.image.height as usize != h.max(1)) {
            *t = Some(Tex::new(w, h));
        }
        t.as_mut().unwrap()
    }
}

pub struct Canvas {
    pub image: Image,
    pub texture: Texture2D,
    /// The view last painted.
    pub view: Option<View>,
    /// The layers' cells, and when each was last drawn.
    layers: Vec<(Option<Tex>, u32, View)>,
    /// Each moving object, drawn whole at its exact place and angle.
    sprites: std::collections::HashMap<u16, Option<Tex>>,
}

impl Canvas {
    pub fn new(w: usize, h: usize) -> Canvas {
        let image = Image::gen_image_color(w as u16, h as u16, BLACK);
        let texture = Texture2D::from_image(&image);
        texture.set_filter(FilterMode::Nearest);
        Canvas { image, texture, view: None, layers: Vec::new(), sprites: Default::default() }
    }

    /// The layers and moving objects, made ready to draw. Seen from the
    /// world layer, a layer shows only where the world is open in front of
    /// it (gas or nothing): what's inside the world is hidden till its own
    /// layer is picked.
    fn paint_parts(&mut self, w: &World, view: View) {
        self.layers.resize_with(w.layers.len(), || (None, 0, View::Normal));
        let behind = w.edit == 0;
        let key = |l: &forge_sim::world::Layer| if behind && l.used > 0 { l.rev ^ w.frame.rotate_left(16) ^ 1 } else { l.rev };
        for (l, (tex, rev, v)) in w.layers.iter().zip(self.layers.iter_mut()) {
            if tex.is_some() && *rev == key(l) && *v == view {
                continue;
            }
            *rev = key(l);
            *v = view;
            let t = Tex::fit(tex, w.w, w.h);
            let px = t.image.get_image_data_mut();
            use rayon::prelude::*;
            px.par_chunks_mut(w.w.max(1)).enumerate().for_each(|(y, row)| {
                for (x, out) in row.iter_mut().enumerate() {
                    let i = y * w.w + x;
                    let m = l.mat[i];
                    let hidden = behind && !matches!(mat::get(w.mat[i]).kind, mat::Kind::Empty | mat::Kind::Gas);
                    *out = if m != EMPTY && l.body[i] == 0 && !hidden {
                        let mut c = solid_rgb(w, m, l.aux[i], l.t[i], l.shade[i], view);
                        // (Devices with their patterns, as on the world.)
                        if view == View::Normal
                            && let Some(d) = mat::get(m).device
                        {
                            c = device_look(w, i, m, l.aux[i], d, c);
                        }
                        rgba(if behind { c.map(|v| v * 0.75) } else { c })
                    } else {
                        [0, 0, 0, 0]
                    };
                }
            });
            t.texture.update(&t.image);
        }
        self.sprites.retain(|id, _| w.bodies.get(*id).is_some());
        for b in &w.bodies.list {
            let (lw, lh) = b.size();
            let t = Tex::fit(self.sprites.entry(b.id).or_default(), lw as usize, lh as usize);
            let px = t.image.get_image_data_mut();
            px.fill([0, 0, 0, 0]);
            for c in &b.cells {
                let shade = ((c.ix as u32).wrapping_mul(73856093) ^ (c.iy as u32).wrapping_mul(19349663) ^ (b.id as u32).wrapping_mul(83492791)) as u8;
                px[(c.iy * lw + c.ix) as usize] = rgba(solid_rgb(w, c.mat, c.aux, c.t, shade, view));
            }
            t.texture.update(&t.image);
        }
    }

    /// Draw everything: the world, then the layers over it (seen from the
    /// world, only where it's open), each with its moving objects. While a
    /// layer is picked, the world and the other layers are dimmed.
    pub fn draw(&self, w: &World, dest: Rect, edit: u8) {
        let dim = |l: u8| if edit == 0 || l == edit { WHITE } else { Color::new(1.0, 1.0, 1.0, 0.35) };
        let px = dest.w / w.w as f32;
        let world = if edit == 0 { WHITE } else { Color::new(0.45, 0.45, 0.45, 1.0) };
        draw_texture_ex(&self.texture, dest.x, dest.y, world, DrawTextureParams { dest_size: Some(vec2(dest.w, dest.h)), ..Default::default() });
        for l in 0..=w.layers.len() as u8 {
            if l > 0
                && let Some((Some(t), _, _)) = self.layers.get(l as usize - 1)
            {
                draw_texture_ex(&t.texture, dest.x, dest.y, dim(l), DrawTextureParams { dest_size: Some(vec2(dest.w, dest.h)), ..Default::default() });
            }
            for b in w.bodies.list.iter().filter(|b| b.layer == l) {
                let Some(Some(t)) = self.sprites.get(&b.id) else { continue };
                let (lw, lh) = b.size();
                let pivot = vec2(dest.x + b.pos.x * px, dest.y + b.pos.y * px);
                let top = pivot - vec2(b.com.x, b.com.y) * px;
                let c = if l == 0 { world } else { dim(l) };
                draw_texture_ex(&t.texture, top.x, top.y, c, DrawTextureParams { dest_size: Some(vec2(lw as f32 * px, lh as f32 * px)), rotation: b.angle, pivot: Some(pivot), ..Default::default() });
            }
        }
    }

    pub fn paint(&mut self, w: &World, view: View) {
        self.view = Some(view);
        let bg = [0.05, 0.05, 0.07];
        let gas_on = w.gas_active();
        use rayon::prelude::*;
        let width = w.w;
        let px = self.image.get_image_data_mut();
        px.par_chunks_mut(width).enumerate().for_each(|(y, row)| for (x, out) in row.iter_mut().enumerate() {
            let i = y * width + x;
            if w.body[i] != 0 {
                // A moving object's cell: the object is drawn whole, over it.
                *out = rgba(bg);
                continue;
            }
            let m = w.mat[i];
            let x = mat::get(m);
            let color = w.color(i);
            let c: [f32; 3] = match view {
                View::Heat => heat_map(w.temp(i)),
                View::Oxygen => {
                    if m == EMPTY {
                        let o = w.o2[i];
                        [0.1 * o, 0.25 + 0.75 * (o / 0.21).min(1.0) * 0.6 + 0.15 * o, 0.3 + 0.6 * (o / 0.21).min(1.0)]
                            .map(|v| if w.settings.atmosphere.is_vacuum() { 0.0 } else { v.min(1.0) })
                    } else {
                        color.map(|v| v as f32 / 255.0 * 0.35)
                    }
                }
                View::Flow => {
                    if m == EMPTY || x.gas_open || x.kind == Kind::Gas {
                        let (u, v) = (w.u[i], w.v[i]);
                        let s = ((u * u + v * v).sqrt() / 30.0).min(1.0);
                        let a = v.atan2(u);
                        [0.5 + 0.5 * a.cos(), 0.5 + 0.5 * (a + 2.1).cos(), 0.5 + 0.5 * (a + 4.2).cos()].map(|c| c * s + bg[0] * (1.0 - s))
                    } else {
                        color.map(|v| v as f32 / 255.0 * 0.35)
                    }
                }
                View::Pressure => {
                    if (m == EMPTY || x.gas_open || x.kind == Kind::Gas) && w.gd[i] >= 0.0 {
                        // Above one atmosphere: warm (to white at 30 atm);
                        // below: blue (to vacuum). By the logarithm.
                        let l = w.pr[i].max(1e-3).ln();
                        if l >= 0.0 {
                            let k = (l / 30f32.ln()).min(1.0);
                            let a = (k * 4.0).min(1.0);
                            [bg[0] + (1.0 - bg[0]) * a, bg[1] + (0.55 * a + 0.45 * k), bg[2] + 0.2 * a + 0.8 * k * k]
                        } else {
                            let k = (-l / 3f32.ln()).min(1.0);
                            let a = (k * 3.0).min(1.0);
                            [bg[0], bg[1] + 0.45 * a * k, bg[2] + (0.95 - bg[2]) * a]
                        }
                    } else {
                        color.map(|v| v as f32 / 255.0 * 0.35)
                    }
                }
                View::Normal => {
                    if m == EMPTY {
                        let mut c = bg;
                        if gas_on {
                            let t = w.gt[i];
                            // Flames: hot gas glows (faintly: gas is thin).
                            let a = ((t - 950.0) / 1300.0).clamp(0.0, 1.0) * 0.85;
                            if a > 0.0 {
                                let b = blackbody(t);
                                c = [c[0] + (b[0] - c[0]) * a, c[1] + (b[1] - c[1]) * a, c[2] + (b[2] - c[2]) * a];
                            }
                        }
                        let s = (w.soot[i] * 1.2).min(0.8);
                        if s > 0.0 {
                            let smoke = [0.32, 0.31, 0.3];
                            c = [c[0] + (smoke[0] - c[0]) * s, c[1] + (smoke[1] - c[1]) * s, c[2] + (smoke[2] - c[2]) * s];
                        }
                        // The air's other gases tint it, as much as there is.
                        if let Some((g, a)) = forge_sim::gases::tint(w, i) {
                            c = [c[0] + (g[0] / 255.0 - c[0]) * a, c[1] + (g[1] / 255.0 - c[1]) * a, c[2] + (g[2] / 255.0 - c[2]) * a];
                        }
                        // Dew: a mist of the liquid to come.
                        if w.aux[i] != 0
                            && let Some((col, a)) = forge_sim::gases::dew_look(w, i)
                        {
                            c = [c[0] + (col[0] - c[0]) * a, c[1] + (col[1] - c[1]) * a, c[2] + (col[2] - c[2]) * a];
                        }
                        c
                    } else {
                        let v = 0.9 + 0.2 * (w.shade[i] as f32 / 255.0);
                        let mut c = color.map(|k| (k as f32 / 255.0 * v).min(1.0));
                        if let Some(d) = x.device {
                            c = device_look(w, i, w.mat[i], w.aux[i], d, c);
                        }
                        if m == mat::FIRE {
                            // A flame: bright, flickering.
                            let b = blackbody(w.t[i].max(1300.0));
                            let f = 0.75 + 0.5 * ((w.shade[i] as u32 * 7 + w.frame) % 13) as f32 / 13.0;
                            c = [b[0] * f, b[1] * f * 0.8, b[2] * f * 0.5];
                        } else if x.kind == Kind::Gas {
                            // Vapour: a translucent wisp over the background.
                            let a = 0.45;
                            c = [bg[0] + (c[0] - bg[0]) * a, bg[1] + (c[1] - bg[1]) * a, bg[2] + (c[2] - bg[2]) * a];
                        }
                        let g = glow(w.t[i]) * w.eps(i).max(0.4).sqrt();
                        if g > 0.0 {
                            let b = blackbody(w.t[i]);
                            // Hot things lose their own colour to the glow.
                            c = [c[0] * (1.0 - g) + b[0] * g * 1.1, c[1] * (1.0 - g) + b[1] * g, c[2] * (1.0 - g) + b[2] * g];
                        }
                        // A cell partway to melting shows it a little.
                        c
                    }
                }
            };
            *out = [
                (c[0].clamp(0.0, 1.0) * 255.0) as u8,
                (c[1].clamp(0.0, 1.0) * 255.0) as u8,
                (c[2].clamp(0.0, 1.0) * 255.0) as u8,
                255,
            ];
        });
        self.texture.update(&self.image);
        self.paint_parts(w, view);
    }
}
