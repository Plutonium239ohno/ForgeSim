//! The saves in the menu: each with a picture and a line about it, read
//! from the start of its file on a thread of their own (a save is tens of
//! megabytes; its picture needs a fraction of that), kept till it changes.

use forge_sim::mat;
use forge_sim::save;
use macroquad::prelude::*;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, channel};
use std::time::SystemTime;

/// A thumbnail's size (px).
pub const THUMB: Vec2 = Vec2::new(128.0, 72.0);

pub struct Entry {
    pub path: PathBuf,
    pub name: String,
    /// Atmosphere, size, time simulated; or why it can't be read.
    pub info: String,
    pub when: SystemTime,
    pub thumb: Option<Texture2D>,
}

/// What the thread makes of a save: its line and its picture's pixels.
type Made = (PathBuf, SystemTime, String, Option<Vec<u8>>);

#[derive(Default)]
pub struct SaveList {
    pub entries: Vec<Entry>,
    done: HashMap<(PathBuf, SystemTime), (String, Option<Texture2D>)>,
    rx: Option<Receiver<Made>>,
}

impl SaveList {
    /// The saves on disk, read again (pictures made for new ones).
    pub fn refresh(&mut self) {
        let mut todo = Vec::new();
        self.entries = save::list()
            .into_iter()
            .map(|path| {
                let when = path.metadata().and_then(|m| m.modified()).unwrap_or(SystemTime::UNIX_EPOCH);
                let name = save::name(&path);
                let (info, thumb) = match self.done.get(&(path.clone(), when)) {
                    Some((i, t)) => (i.clone(), t.clone()),
                    None => {
                        todo.push((path.clone(), when));
                        ("...".to_string(), None)
                    }
                };
                Entry { path, name, info, when, thumb }
            })
            .collect();
        if todo.is_empty() {
            return;
        }
        let (tx, rx) = channel();
        self.rx = Some(rx);
        std::thread::spawn(move || {
            for (path, when) in todo {
                let made = match save::peek(&path) {
                    Ok(p) => (info(&p), Some(picture(&p))),
                    Err(e) => (format!("can't read it: {e}"), None),
                };
                if tx.send((path, when, made.0, made.1)).is_err() {
                    return;
                }
            }
        });
    }

    /// Pictures the thread has finished, into their entries.
    pub fn poll(&mut self) {
        let Some(rx) = &self.rx else { return };
        while let Ok((path, when, info, px)) = rx.try_recv() {
            let thumb = px.map(|px| {
                let t = Texture2D::from_rgba8(THUMB.x as u16, THUMB.y as u16, &px);
                t.set_filter(FilterMode::Linear);
                t
            });
            if let Some(e) = self.entries.iter_mut().find(|e| e.path == path && e.when == when) {
                e.info = info.clone();
                e.thumb = thumb.clone();
            }
            self.done.insert((path, when), (info, thumb));
        }
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

fn info(p: &save::Peek) -> String {
    let t = p.time;
    let time = if t < 60.0 { format!("{t:.0} s") } else if t < 3600.0 { format!("{:.0} min", t / 60.0) } else { format!("{:.1} h", t / 3600.0) };
    format!("{} · {} × {} cells · {time} simulated", p.atmosphere.name(), p.w, p.h)
}

/// The world in little: what's drawn in it (the empty margins cropped),
/// hot things glowing, averaged down to the thumbnail.
fn picture(p: &save::Peek) -> Vec<u8> {
    let (w, h) = (p.w, p.h);
    // (Rows and columns with a few cells in them only: stray dust and
    // sparks don't stretch the picture.)
    let used = |x: usize, y: usize| p.mat[y * w + x] != mat::EMPTY;
    let cols: Vec<usize> = (0..w).filter(|&x| (0..h).filter(|&y| used(x, y)).count() >= 3).collect();
    let rows: Vec<usize> = (0..h).filter(|&y| (0..w).filter(|&x| used(x, y)).count() >= 3).collect();
    let (mut x0, mut x1, mut y0, mut y1) = match (cols.first(), cols.last(), rows.first(), rows.last()) {
        (Some(&a), Some(&b), Some(&c), Some(&d)) => (a as f32 - 6.0, b as f32 + 7.0, c as f32 - 6.0, d as f32 + 7.0),
        _ => (0.0, w as f32, 0.0, h as f32),
    };
    // Widened (or heightened) to the picture's shape, about its middle.
    let aspect = THUMB.x / THUMB.y;
    if (x1 - x0) / (y1 - y0) < aspect {
        let grow = (y1 - y0) * aspect - (x1 - x0);
        x0 -= grow / 2.0;
        x1 += grow / 2.0;
    } else {
        let grow = (x1 - x0) / aspect - (y1 - y0);
        y0 -= grow / 2.0;
        y1 += grow / 2.0;
    }
    let bg = [0.05f32, 0.05, 0.07];
    let colour = |x: i64, y: i64| -> [f32; 3] {
        if x < 0 || y < 0 || x as usize >= w || y as usize >= h {
            return bg;
        }
        let i = y as usize * w + x as usize;
        let m = p.mat[i];
        if m == mat::EMPTY {
            return bg;
        }
        let k = mat::get(m);
        let c = k.color.map(|v| v as f32 / 255.0);
        let g = crate::render::glow(p.t[i]) * k.eps.max(0.4).sqrt();
        if g > 0.0 {
            let b = crate::render::blackbody(p.t[i]);
            [c[0] * (1.0 - g) + b[0] * g * 1.1, c[1] * (1.0 - g) + b[1] * g, c[2] * (1.0 - g) + b[2] * g]
        } else {
            c
        }
    };
    let (tw, th) = (THUMB.x as usize, THUMB.y as usize);
    let (sx, sy) = ((x1 - x0) / tw as f32, (y1 - y0) / th as f32);
    let mut px = vec![0u8; tw * th * 4];
    for ty in 0..th {
        for tx in 0..tw {
            // (A block of cells per pixel, averaged; a few samples if large.)
            let (ax, ay) = (x0 + tx as f32 * sx, y0 + ty as f32 * sy);
            let n = sx.max(sy).ceil().clamp(1.0, 4.0) as usize;
            let mut sum = [0.0f32; 3];
            for j in 0..n {
                for i in 0..n {
                    let c = colour((ax + (i as f32 + 0.5) * sx / n as f32).floor() as i64, (ay + (j as f32 + 0.5) * sy / n as f32).floor() as i64);
                    for k in 0..3 {
                        sum[k] += c[k];
                    }
                }
            }
            let o = (ty * tw + tx) * 4;
            for k in 0..3 {
                px[o + k] = ((sum[k] / (n * n) as f32).clamp(0.0, 1.0) * 255.0) as u8;
            }
            px[o + 3] = 255;
        }
    }
    px
}

/// How long ago, in words.
pub fn age(t: SystemTime) -> String {
    let s = SystemTime::now().duration_since(t).map_or(0, |d| d.as_secs());
    match s {
        0..60 => "just now".into(),
        60..3600 => format!("{} min ago", s / 60),
        3600..86400 => format!("{} h ago", s / 3600),
        _ => format!("{} days ago", s / 86400),
    }
}
