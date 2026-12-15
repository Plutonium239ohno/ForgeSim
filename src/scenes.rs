//! Ready-made starting scenes (laid out in centimetres from the middle of
//! the ground).

use crate::devices::is_device;
use crate::mat::*;
use crate::world::World;

pub const SCENES: [(&str, &str); 8] = [
    ("Empty", "a clean world with a stone floor"),
    ("Coal hearth", "burning coal under a chimney, an iron bar over it: the draught pulls air in low"),
    ("Smelting pot", "copper in a crucible sunk in charcoal, air drawn in by the fire alone"),
    ("Blown forge", "the same pot with a fan blowing through the tuyere: the fire burns hottest where the air comes in"),
    ("Bronze", "copper and tin in a heated crucible: molten, they mix into bronze"),
    ("Still", "crude oil boiled on heaters; its vapour condenses in the cooled pipe"),
    ("Ice and lava", "lava poured over ice, water and stone"),
    ("Charring", "wood heated in a sealed firebrick box: without air it chars, not burns"),
];

/// Cells per centimetre.
const CM: f32 = 0.01 / DX;

struct Lay {
    cx: f32,
    g: f32,
}

impl Lay {
    /// Fill the box from (x0, y0) to (x1, y1) cm (x from the middle, y up
    /// from the ground).
    fn rect(&self, w: &mut World, x0: f32, y0: f32, x1: f32, y1: f32, m: Mat, t: f32) {
        self.rect_aux(w, x0, y0, x1, y1, m, t, 0);
    }

    #[allow(clippy::too_many_arguments)]
    fn rect_aux(&self, w: &mut World, x0: f32, y0: f32, x1: f32, y1: f32, m: Mat, t: f32, aux: u16) {
        let cx = |x: f32| (self.cx + x * CM).round().clamp(0.0, w.w as f32) as usize;
        let cy = |y: f32| (self.g - y * CM).round().clamp(0.0, w.h as f32) as usize;
        let (xa, xb) = (cx(x0.min(x1)), cx(x0.max(x1)));
        let (ya, yb) = (cy(y0.max(y1)), cy(y0.min(y1)));
        for y in ya..yb {
            for x in xa..xb {
                let i = w.idx(x, y);
                w.set_aux(i, m, t, aux);
            }
        }
    }
}

pub fn load(w: &mut World, k: usize) {
    w.clear();
    let amb = w.settings.ambient;
    let floor = (3.0 * CM) as usize;
    let h = w.h;
    for y in h.saturating_sub(floor)..h {
        for x in 0..w.w {
            let i = w.idx(x, y);
            w.set(i, STONE, amb);
        }
    }
    let l = Lay { cx: w.w as f32 * 0.5, g: (h - floor) as f32 };
    match k {
        1 => {
            // Hearth: a firebrick box with an air inlet low on the right and
            // a chimney on top; coal on the floor, lit in the middle.
            l.rect(w, -34.0, 0.0, -30.0, 40.0, BRICK, amb);
            l.rect(w, 30.0, 10.0, 34.0, 40.0, BRICK, amb);
            l.rect(w, -34.0, 40.0, 16.0, 44.0, BRICK, amb);
            l.rect(w, 16.0, 40.0, 20.0, 100.0, BRICK, amb);
            l.rect(w, 30.0, 40.0, 34.0, 100.0, BRICK, amb);
            l.rect(w, -30.0, 0.0, 22.0, 9.0, COAL, amb);
            l.rect(w, -12.0, 3.0, 4.0, 9.0, COAL, 1100.0);
            l.rect(w, -30.0, 9.0, -26.0, 20.0, BRICK, amb);
            l.rect(w, -26.0, 15.0, 14.0, 18.0, IRON, amb);
        }
        2 | 3 => {
            // A narrow firepot of charcoal with a tuyere (air pipe) through
            // the right wall, aimed at the base of a crucible of copper.
            l.rect(w, -14.0, 0.0, -10.0, 26.0, BRICK, amb);
            l.rect(w, 10.0, 0.0, 14.0, 26.0, BRICK, amb);
            l.rect(w, 10.0, 6.0, 14.0, 8.5, EMPTY, amb);
            l.rect(w, 14.0, 4.0, 36.0, 6.0, BRICK, amb);
            l.rect(w, 14.0, 8.5, 36.0, 10.5, BRICK, amb);
            l.rect(w, -10.0, 0.0, 10.0, 22.0, CHARCOAL, amb);
            l.rect(w, -10.0, 0.0, 10.0, 8.0, CHARCOAL, 1200.0);
            // Crucible: 1 cm fireclay, 5 × 3 cm of copper in it.
            l.rect(w, -3.5, 9.0, 3.5, 24.0, EMPTY, amb);
            l.rect(w, -3.5, 9.0, 3.5, 10.0, BRICK, amb);
            l.rect(w, -3.5, 9.0, -2.5, 24.0, BRICK, amb);
            l.rect(w, 2.5, 9.0, 3.5, 24.0, BRICK, amb);
            l.rect(w, -2.5, 10.0, 2.5, 13.0, COPPER, amb);
            if k == 3 {
                l.rect_aux(w, 28.0, 6.0, 29.0, 8.5, FAN, amb, 2);
            }
        }
        4 => {
            // A crucible whose walls are heaters, copper and tin inside,
            // in insulation with a lid.
            l.rect(w, -14.0, 0.0, 14.0, 22.0, INSULATION, amb);
            l.rect_aux(w, -10.0, 2.0, 10.0, 18.0, HEATER, 1700.0, 1700);
            l.rect(w, -9.0, 3.0, 9.0, 18.0, EMPTY, amb);
            l.rect(w, -9.0, 3.0, 9.0, 6.0, COPPER, amb);
            l.rect(w, -9.0, 6.0, 9.0, 7.5, TIN, amb);
            l.rect(w, -9.0, 7.5, 9.0, 10.0, COPPER, amb);
            l.rect(w, -14.0, 18.0, 14.0, 22.0, INSULATION, amb);
        }
        5 => {
            // Pot of crude on heaters; a column up from it, then a pipe
            // off to the right cooled on top, running down into a jar.
            l.rect_aux(w, -16.0, 0.0, 6.0, 2.0, HEATER, 700.0, 700);
            l.rect(w, -16.0, 2.0, 6.0, 3.0, IRON, amb);
            l.rect(w, -16.0, 3.0, -15.0, 14.0, IRON, amb);
            l.rect(w, 5.0, 3.0, 6.0, 14.0, IRON, amb);
            l.rect(w, -15.0, 13.0, -2.0, 14.0, IRON, amb);
            l.rect(w, 2.0, 13.0, 5.0, 14.0, IRON, amb);
            l.rect(w, -15.0, 3.0, 5.0, 9.0, CRUDE, amb);
            // Column.
            l.rect(w, -3.0, 14.0, -2.0, 50.0, GLASS, amb);
            l.rect(w, 2.0, 14.0, 3.0, 45.0, GLASS, amb);
            // Pipe across, cooled on top, with a lip to stop it running back.
            l.rect(w, -3.0, 50.0, 40.0, 51.0, GLASS, amb);
            l.rect_aux(w, 6.0, 51.0, 36.0, 52.0, COOLER, 280.0, 280);
            l.rect(w, 2.0, 44.0, 36.0, 45.0, GLASS, amb);
            l.rect(w, 3.0, 45.0, 4.0, 46.0, GLASS, amb);
            l.rect(w, 39.0, 20.0, 40.0, 50.0, GLASS, amb);
            l.rect(w, 35.0, 20.0, 36.0, 44.0, GLASS, amb);
            // Jar.
            l.rect(w, 30.0, 0.0, 31.0, 20.0, GLASS, amb);
            l.rect(w, 44.0, 0.0, 45.0, 20.0, GLASS, amb);
            l.rect(w, 31.0, 0.0, 44.0, 1.0, GLASS, amb);
        }
        6 => {
            l.rect(w, -40.0, 0.0, 40.0, 10.0, ICE, 260.0);
            l.rect(w, -60.0, 0.0, -40.0, 4.0, WATER, amb);
            let top = (l.g / CM) - 20.0;
            l.rect(w, -12.0, top - 20.0, 12.0, top, LAVA, 1500.0);
        }
        7 => {
            l.rect(w, -20.0, 0.0, 20.0, 30.0, BRICK, 900.0);
            l.rect(w, -16.0, 4.0, 16.0, 26.0, EMPTY, 900.0);
            l.rect(w, -12.0, 8.0, 12.0, 14.0, WOOD, amb);
        }
        _ => {}
    }
    // Gas in open space starts at the ambient temperature.
    for i in 0..w.mat.len() {
        if w.mat[i] == EMPTY || is_device(w.mat[i]) {
            w.gt[i] = amb;
        }
    }
}
