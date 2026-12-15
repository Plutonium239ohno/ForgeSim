//! Ready-made starting scenes.

use crate::mat::*;
use crate::world::World;

pub const SCENES: [(&str, &str); 5] = [
    ("Empty", "a clean world with a stone floor"),
    ("Coal hearth", "a firebrick hearth of burning coal with an iron bar over it and a chimney: watch the draught pull air in"),
    ("Smelting pot", "copper in a fireclay crucible over a charcoal fire: an open fire with no bellows can't melt copper (try it in Oxygen)"),
    ("Ice and lava", "lava poured over ice, water and stone"),
    ("Wood in a box", "a log heated in a sealed firebrick box: without air it chars into charcoal instead of burning"),
];

fn rect(w: &mut World, x0: usize, y0: usize, x1: usize, y1: usize, m: Mat, t: f32) {
    for y in y0.min(w.h)..y1.min(w.h) {
        for x in x0.min(w.w)..x1.min(w.w) {
            let i = w.idx(x, y);
            w.set(i, m, t);
        }
    }
}

fn floor(w: &mut World) {
    let amb = w.settings.ambient;
    let h = w.h;
    rect(w, 0, h - 6, w.w, h, STONE, amb);
}

pub fn load(w: &mut World, k: usize) {
    w.clear();
    let amb = w.settings.ambient;
    let (cw, h) = (w.w, w.h);
    floor(w);
    let g = h - 6; // ground level
    match k {
        1 => {
            // Hearth: a firebrick box with an air inlet low on the right and
            // a chimney on top; coal on the floor, lit in the middle.
            let (x0, x1) = (cw / 2 - 34, cw / 2 + 34);
            rect(w, x0, g - 40, x0 + 4, g, BRICK, amb);
            rect(w, x1 - 4, g - 40, x1, g - 10, BRICK, amb); // inlet below
            rect(w, x0, g - 44, x1 - 18, g - 40, BRICK, amb); // roof
            rect(w, x1 - 18, g - 100, x1 - 14, g - 40, BRICK, amb); // chimney
            rect(w, x1 - 4, g - 100, x1, g - 40, BRICK, amb);
            rect(w, x0 + 4, g - 9, x1 - 12, g, COAL, amb);
            rect(w, cw / 2 - 12, g - 9, cw / 2 + 4, g - 3, COAL, 1100.0);
            // An iron bar resting on bricks over the fire.
            rect(w, x0 + 4, g - 20, x0 + 8, g - 9, BRICK, amb);
            rect(w, x0 + 8, g - 18, x1 - 20, g - 15, IRON, amb);
        }
        2 => {
            let (x0, x1) = (cw / 2 - 24, cw / 2 + 24);
            // Fire box with air holes low down, charcoal lit on top.
            rect(w, x0, g - 24, x0 + 4, g, BRICK, amb);
            rect(w, x1 - 4, g - 24, x1, g, BRICK, amb);
            rect(w, x0 + 4, g - 12, x1 - 4, g, CHARCOAL, amb);
            rect(w, x0 + 4, g - 12, x1 - 4, g - 9, CHARCOAL, 1200.0);
            for x in [x0, x1 - 4] {
                rect(w, x, g - 5, x + 4, g - 2, EMPTY, amb);
            }
            // A crucible (1 cm fireclay walls) of copper sitting in the coals.
            let (c0, c1) = (cw / 2 - 9, cw / 2 + 9);
            rect(w, c0, g - 11, c1, g - 10, BRICK, amb);
            rect(w, c0, g - 26, c0 + 1, g - 10, BRICK, amb);
            rect(w, c1 - 1, g - 26, c1, g - 10, BRICK, amb);
            rect(w, c0 + 1, g - 17, c1 - 1, g - 11, COPPER, amb);
        }
        3 => {
            rect(w, cw / 2 - 40, g - 10, cw / 2 + 40, g, ICE, 260.0);
            rect(w, cw / 2 - 60, g - 4, cw / 2 - 40, g, WATER, amb);
            rect(w, cw / 2 - 12, 20, cw / 2 + 12, 40, LAVA, 1500.0);
        }
        4 => {
            let (x0, x1) = (cw / 2 - 20, cw / 2 + 20);
            rect(w, x0, g - 30, x1, g, BRICK, 900.0);
            rect(w, x0 + 4, g - 26, x1 - 4, g - 4, EMPTY, 900.0);
            rect(w, x0 + 8, g - 14, x1 - 8, g - 8, WOOD, amb);
        }
        _ => {}
    }
}
