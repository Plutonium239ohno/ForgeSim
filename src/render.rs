//! Drawing the world into a texture, one pixel per cell: material colours,
//! the glow of hot things (from dull red to white), flames (hot gas),
//! smoke, and the heat / oxygen / flow views.

use forge_sim::mat::{self, Device, Kind, EMPTY};
use forge_sim::world::World;
use macroquad::prelude::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum View {
    Normal,
    Heat,
    Oxygen,
    Flow,
}

impl View {
    pub const ALL: [View; 4] = [View::Normal, View::Heat, View::Oxygen, View::Flow];
    pub fn name(self) -> &'static str {
        match self {
            View::Normal => "Plain",
            View::Heat => "Heat",
            View::Oxygen => "O₂",
            View::Flow => "Flow",
        }
    }
}

/// Colour of a black body at temperature t (K), 0..1 per channel (after
/// Tanner Helland's fit).
pub fn blackbody(t: f32) -> [f32; 3] {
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
fn glow(t: f32) -> f32 {
    ((t - 760.0) / 1100.0).clamp(0.0, 1.0).powf(0.8)
}

/// A temperature map: black → blue → red → yellow → white (log scale).
fn heat_map(t: f32) -> [f32; 3] {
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
fn device_look(w: &World, i: usize, d: Device, c: [f32; 3]) -> [f32; 3] {
    let (x, y) = ((i % w.w) as i32, (i / w.w) as i32);
    match d {
        Device::Fan | Device::Pump => {
            let (dx, dy) = forge_sim::devices::DIRS[(w.aux[i] & 3) as usize];
            // Chevrons that point the way it pushes.
            let along = x * dx + y * dy;
            let across = (x * dy - y * dx).abs();
            let k = (along - across).rem_euclid(4);
            let f = if k < 2 { 1.15 } else { 0.7 };
            c.map(|v| v * f)
        }
        Device::Turbine => {
            let f = if (x + y).rem_euclid(3) == 0 { 0.65 } else { 1.0 };
            c.map(|v| v * f)
        }
        Device::Spawner if w.aux[i] != 0 && (x + y).rem_euclid(2) == 0 => {
            let k = mat::get(w.aux[i] as u8).color;
            [0.5 * c[0] + 0.5 * k[0] as f32 / 255.0, 0.5 * c[1] + 0.5 * k[1] as f32 / 255.0, 0.5 * c[2] + 0.5 * k[2] as f32 / 255.0]
        }
        Device::Spark => {
            // A dashed wire; bright for a moment when it fires.
            let lit = w.aux[i] > 0;
            let f = if lit { 1.5 } else if (x + y).rem_euclid(3) == 0 { 0.6 } else { 0.9 };
            c.map(|v| (v * f).min(1.0))
        }
        Device::Detector | Device::Heater | Device::Cooler | Device::Drain | Device::Spawner => {
            let edge = (x + y).rem_euclid(2) == 0;
            c.map(|v| v * if edge { 1.0 } else { 0.85 })
        }
    }
}

pub struct Canvas {
    pub image: Image,
    pub texture: Texture2D,
}

impl Canvas {
    pub fn new(w: usize, h: usize) -> Canvas {
        let image = Image::gen_image_color(w as u16, h as u16, BLACK);
        let texture = Texture2D::from_image(&image);
        texture.set_filter(FilterMode::Nearest);
        Canvas { image, texture }
    }

    pub fn paint(&mut self, w: &World, view: View) {
        let bg = [0.05, 0.05, 0.07];
        let gas_on = w.gas_active();
        use rayon::prelude::*;
        let px = self.image.get_image_data_mut();
        px.par_iter_mut().enumerate().for_each(|(i, out)| {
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
                        c
                    } else {
                        let v = 0.9 + 0.2 * (w.shade[i] as f32 / 255.0);
                        let mut c = color.map(|k| (k as f32 / 255.0 * v).min(1.0));
                        if let Some(d) = x.device {
                            c = device_look(w, i, d, c);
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
    }

    pub fn draw(&self, dest: Rect) {
        draw_texture_ex(&self.texture, dest.x, dest.y, WHITE, DrawTextureParams { dest_size: Some(vec2(dest.w, dest.h)), ..Default::default() });
    }
}
