//! Selections: a rectangle of cells lifted out of the world to copy, cut,
//! paste, move, turn and mirror.

use crate::mat::{self, EMPTY, Mat};
use crate::signals::End;
use crate::world::World;

#[derive(Clone)]
pub struct Clip {
    pub w: usize,
    pub h: usize,
    pub mat: Vec<Mat>,
    pub t: Vec<f32>,
    pub aux: Vec<u16>,
    pub fuel: Vec<f32>,
    pub latent: Vec<f32>,
    /// Wires with an end in it: (from, to, flipped).
    pub links: Vec<(Wend, Wend, bool)>,
    /// The air in its cells that hold gas, gases as flows (the gases are
    /// the air's: they go with what holds them). Empty: none taken.
    pub gas: Vec<Option<Air>>,
}

/// A cell's gas: its other gases, oxygen, soot, how much (as the air step
/// counts it) and how hot.
#[derive(Clone, Copy)]
pub struct Air {
    pub mix: crate::gases::Mix,
    pub o2: f32,
    pub soot: f32,
    pub gd: f32,
    pub gt: f32,
}

/// Does cell i hold gas (open, not part of a moving object)?
fn holds_gas(w: &World, i: usize) -> bool {
    w.gd[i] >= 0.0 && mat::gas_open(w.mat[i]) && w.body[i] == 0
}

/// One end of a wire in a clip: a cell of it, or something outside it
/// (copies are wired to the same thing).
#[derive(Clone, Copy, Debug)]
pub enum Wend {
    In(usize),
    Out(End),
}

/// A region of the world (cells, inclusive start, exclusive end).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Region {
    pub x: usize,
    pub y: usize,
    pub w: usize,
    pub h: usize,
}

impl Region {
    pub fn contains(&self, x: usize, y: usize) -> bool {
        x >= self.x && y >= self.y && x < self.x + self.w && y < self.y + self.h
    }
}

/// The smallest region inside `r` holding everything in it (None: empty).
pub fn hug(w: &World, r: Region) -> Option<Region> {
    let (mut x0, mut y0, mut x1, mut y1) = (usize::MAX, usize::MAX, 0, 0);
    for y in r.y..(r.y + r.h).min(w.h) {
        for x in r.x..(r.x + r.w).min(w.w) {
            if w.mat_on(w.edit, w.idx(x, y)) != EMPTY {
                x0 = x0.min(x);
                y0 = y0.min(y);
                x1 = x1.max(x);
                y1 = y1.max(y);
            }
        }
    }
    (x0 != usize::MAX).then(|| Region { x: x0, y: y0, w: x1 - x0 + 1, h: y1 - y0 + 1 })
}

/// Fans and pumps keep a direction: turning or mirroring them turns it.
fn turns(m: Mat) -> bool {
    m == mat::FAN || m == mat::PUMP
}

impl Clip {
    pub fn copy(w: &World, r: Region) -> Clip {
        let n = r.w * r.h;
        let mut c = Clip { w: r.w, h: r.h, mat: vec![EMPTY; n], t: vec![0.0; n], aux: vec![0; n], fuel: vec![1.0; n], latent: vec![0.0; n], links: Vec::new(), gas: Vec::new() };
        let air = w.edit == 0 && w.gas_flows();
        if air {
            c.gas = vec![None; n];
        }
        let inside = |e: End| {
            let (x, y) = (e.cell as usize % w.w, e.cell as usize / w.w);
            if e.layer == w.edit && r.contains(x, y) { Wend::In((y - r.y) * r.w + (x - r.x)) } else { Wend::Out(e) }
        };
        for l in &w.links {
            let (a, b) = (inside(l.from), inside(l.to));
            if matches!(a, Wend::In(_)) || matches!(b, Wend::In(_)) {
                c.links.push((a, b, l.flip));
            }
        }
        for y in 0..r.h {
            for x in 0..r.w {
                let (wx, wy) = (r.x + x, r.y + y);
                if wx >= w.w || wy >= w.h {
                    continue;
                }
                let (i, k) = (w.idx(wx, wy), y * r.w + x);
                if w.edit > 0 {
                    let l = &w.layers[w.edit as usize - 1];
                    c.mat[k] = l.mat[i];
                    c.t[k] = l.t[i];
                    c.aux[k] = l.aux[i];
                    c.fuel[k] = l.fuel[i];
                    c.latent[k] = l.latent[i];
                    continue;
                }
                c.mat[k] = w.mat[i];
                c.t[k] = w.t[i];
                c.aux[k] = w.aux[i];
                c.fuel[k] = w.fuel[i];
                c.latent[k] = w.latent[i];
                if air && holds_gas(w, i) {
                    c.gas[k] = Some(Air { mix: w.sp.mix(i), o2: w.o2[i], soot: w.soot[i], gd: w.gd[i], gt: w.gt[i] });
                }
            }
        }
        c
    }

    pub fn count(&self) -> usize {
        self.mat.iter().filter(|&&m| m != EMPTY).count()
    }

    fn remap(&mut self, nw: usize, nh: usize, from: impl Fn(usize, usize) -> usize, dir: impl Fn(u16) -> u16) {
        let gas = !self.gas.is_empty();
        let mut c = Clip { w: nw, h: nh, mat: vec![EMPTY; nw * nh], t: vec![0.0; nw * nh], aux: vec![0; nw * nh], fuel: vec![1.0; nw * nh], latent: vec![0.0; nw * nh], links: Vec::new(), gas: if gas { vec![None; nw * nh] } else { Vec::new() } };
        // Where each old cell went (for the wires' ends).
        let mut to = vec![0; nw * nh];
        for y in 0..nh {
            for x in 0..nw {
                let (k, s) = (y * nw + x, from(x, y));
                to[s] = k;
                c.mat[k] = self.mat[s];
                c.t[k] = self.t[s];
                c.aux[k] = if turns(self.mat[s]) { dir(self.aux[s] & 3) } else { self.aux[s] };
                c.fuel[k] = self.fuel[s];
                c.latent[k] = self.latent[s];
                if gas {
                    c.gas[k] = self.gas[s];
                }
            }
        }
        let moved = |e: Wend| match e {
            Wend::In(k) => Wend::In(to[k]),
            o => o,
        };
        c.links = self.links.iter().map(|&(a, b, f)| (moved(a), moved(b), f)).collect();
        *self = c;
    }

    /// A quarter turn clockwise on screen.
    pub fn rotate_cw(&mut self) {
        let (w, h) = (self.w, self.h);
        // New (x, y) comes from old (y, h - 1 - x).
        self.remap(h, w, |x, y| (h - 1 - x) * w + y, |d| (d + 1) % 4);
    }

    pub fn rotate_ccw(&mut self) {
        let (w, h) = (self.w, self.h);
        // New (x, y) comes from old (w - 1 - y, x).
        self.remap(h, w, |x, y| x * w + (w - 1 - y), |d| (d + 3) % 4);
    }

    /// Mirror left to right.
    pub fn flip_x(&mut self) {
        let (w, h) = (self.w, self.h);
        self.remap(w, h, |x, y| y * w + (w - 1 - x), |d| if d % 2 == 0 { 2 - d } else { d });
    }

    /// Mirror top to bottom.
    pub fn flip_y(&mut self) {
        let (w, h) = (self.w, self.h);
        self.remap(w, h, |x, y| (h - 1 - y) * w + x, |d| if d % 2 == 1 { 4 - d } else { d });
    }

    /// Put it down with its top-left corner at (x0, y0); empty cells in it
    /// leave the world as it is. Returns the region it covers.
    pub fn place(&self, w: &mut World, x0: i32, y0: i32) -> Region {
        for y in 0..self.h {
            for x in 0..self.w {
                let k = y * self.w + x;
                let m = self.mat[k];
                let (wx, wy) = (x0 + x as i32, y0 + y as i32);
                if m == EMPTY || wx < 0 || wy < 0 || wx as usize >= w.w || wy as usize >= w.h {
                    continue;
                }
                let i = w.idx(wx as usize, wy as usize);
                if w.edit > 0 {
                    // A layer: not over a moving object.
                    let l = &mut w.layers[w.edit as usize - 1];
                    if l.body[i] == 0 {
                        (l.mat[i], l.t[i], l.aux[i], l.fuel[i], l.latent[i]) = (m, self.t[k], self.aux[k], self.fuel[k], self.latent[k]);
                        l.act.mark(i);
                        l.rev = l.rev.wrapping_add(1);
                    }
                    continue;
                }
                w.set_aux(i, m, self.t[k], self.aux[k]);
                w.fuel[i] = self.fuel[k];
                w.latent[i] = self.latent[k];
            }
        }
        // Its air, into the cells there that hold gas (gases as flows).
        if !self.gas.is_empty() && w.edit == 0 && w.gas_flows() {
            let amb = w.settings.ambient;
            for y in 0..self.h {
                for x in 0..self.w {
                    let (wx, wy) = (x0 + x as i32, y0 + y as i32);
                    let Some(a) = self.gas[y * self.w + x] else { continue };
                    if wx < 0 || wy < 0 || wx as usize >= w.w || wy as usize >= w.h {
                        continue;
                    }
                    let i = w.idx(wx as usize, wy as usize);
                    if !holds_gas(w, i) {
                        continue;
                    }
                    w.sp.put(i, &a.mix);
                    (w.o2[i], w.soot[i], w.gd[i], w.gt[i]) = (a.o2, a.soot, a.gd, a.gt);
                    if w.mat[i] == EMPTY {
                        w.t[i] = a.gt;
                    }
                    w.pr[i] = a.gd * a.gt.max(1.0) / amb.max(1.0);
                    w.mark(i);
                }
            }
        }
        // Its wires, between the new cells (or to what they were wired to
        // outside it).
        let at = |w: &World, e: Wend| match e {
            Wend::In(k) => {
                let (wx, wy) = (x0 + (k % self.w) as i32, y0 + (k / self.w) as i32);
                (wx >= 0 && wy >= 0 && (wx as usize) < w.w && (wy as usize) < w.h).then(|| End { layer: w.edit, cell: w.idx(wx as usize, wy as usize) as u32 })
            }
            Wend::Out(e) => Some(e),
        };
        for &(a, b, flip) in &self.links {
            if let (Some(a), Some(b)) = (at(w, a), at(w, b))
                && w.link(a, b).is_ok()
                && let Some(l) = w.links.last_mut()
            {
                l.flip = flip;
            }
        }
        let (cx0, cy0) = (x0.max(0) as usize, y0.max(0) as usize);
        let cx1 = ((x0 + self.w as i32).max(0) as usize).min(w.w);
        let cy1 = ((y0 + self.h as i32).max(0) as usize).min(w.h);
        Region { x: cx0, y: cy0, w: cx1.saturating_sub(cx0), h: cy1.saturating_sub(cy0) }
    }

    /// What's in it, briefly: "412 cells: stone, water…".
    pub fn summary(&self) -> String {
        let mut counts: Vec<(Mat, usize)> = Vec::new();
        for &m in &self.mat {
            if m == EMPTY {
                continue;
            }
            match counts.iter_mut().find(|c| c.0 == m) {
                Some(c) => c.1 += 1,
                None => counts.push((m, 1)),
            }
        }
        counts.sort_by(|a, b| b.1.cmp(&a.1));
        let names: Vec<String> = counts.iter().take(3).map(|c| mat::get(c.0).name.to_lowercase()).collect();
        let more = if counts.len() > 3 { ", …" } else { "" };
        format!("{} cells: {}{more}", self.count(), names.join(", "))
    }
}

/// Clear everything in a region (and the wires to what was in it).
pub fn clear(w: &mut World, r: Region) {
    let edit = w.edit;
    let gone = |e: End| e.layer == edit && r.contains(e.cell as usize % w.w, e.cell as usize / w.w);
    let keep: Vec<bool> = w.links.iter().map(|l| !gone(l.from) && !gone(l.to)).collect();
    let mut k = keep.iter();
    w.links.retain(|_| *k.next().unwrap());
    for y in r.y..(r.y + r.h).min(w.h) {
        for x in r.x..(r.x + r.w).min(w.w) {
            let i = w.idx(x, y);
            if w.edit > 0 {
                let l = &mut w.layers[w.edit as usize - 1];
                if l.mat[i] != EMPTY {
                    l.clear_cell(i);
                }
            } else if w.mat[i] != EMPTY {
                w.clear_cell(i);
            }
        }
    }
    // Its air (gases as flows): taken with it, plain atmosphere left.
    if w.edit == 0 && w.gas_flows() {
        let (amb, amb_o2) = (w.settings.ambient, w.settings.atmosphere.gas().o2);
        let amb_mix = crate::world::ambient_mix(w.settings.atmosphere);
        for y in r.y..(r.y + r.h).min(w.h) {
            for x in r.x..(r.x + r.w).min(w.w) {
                let i = w.idx(x, y);
                if !holds_gas(w, i) {
                    continue;
                }
                w.sp.put(i, &amb_mix);
                (w.o2[i], w.soot[i], w.gd[i], w.gt[i], w.pr[i]) = (amb_o2, 0.0, 1.0, amb, 1.0);
                if w.mat[i] == EMPTY {
                    w.t[i] = amb;
                }
                w.mark(i);
            }
        }
    }
}
