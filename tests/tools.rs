//! Drawing tools: brush shapes and copying on layers.
use forge_sim::clip::{self, Clip, Region};
use forge_sim::mat::*;
use forge_sim::world::{Brush, Pen, Settings, Tip, World};

fn count(w: &World, m: Mat) -> usize {
    w.mat.iter().filter(|&&x| x == m).count()
}

#[test]
fn brush_shapes_and_radii() {
    let mut w = World::new(100, 100, Settings::default(), 1);
    let b = Brush::of(STONE);
    w.paint_pen(50.0, 50.0, Pen { tip: Tip::Square, rx: 10.0, ry: 4.0 }, &b);
    assert_eq!(count(&w, STONE), 20 * 8, "a 20 × 8 box");
    w.clear();
    w.paint_pen(50.0, 50.0, Pen { tip: Tip::Circle, rx: 10.0, ry: 10.0 }, &b);
    let n = count(&w, STONE) as f32;
    assert!((n - 314.0).abs() < 20.0, "a disc: {n}");
    w.clear();
    w.paint_pen(50.0, 50.0, Pen { tip: Tip::Triangle, rx: 10.0, ry: 10.0 }, &b);
    let n = count(&w, STONE) as f32;
    assert!((n - 200.0).abs() < 25.0, "a triangle, half its box: {n}");
    // Point up: narrow at the top, wide at the bottom.
    let row = |y: usize| (0..100).filter(|&x| w.mat[w.idx(x, y)] == STONE).count();
    assert!(row(42) < 5 && row(58) > 15, "{} {}", row(42), row(58));
}

#[test]
fn copy_and_paste_on_a_layer() {
    let mut w = World::new(60, 60, Settings::default(), 1);
    // Liquids go on layers too (on layer 1 here, out of the way).
    w.edit = 1;
    w.paint_rect((30.0, 30.0), (35.0, 35.0), &Brush::of(WATER));
    assert_eq!(w.layers[0].mat.iter().filter(|&&m| m == WATER).count(), 36);
    assert_eq!(count(&w, WATER), 0, "nothing in the world");
    w.edit = 2;
    w.paint_rect((10.0, 10.0), (19.0, 14.0), &Brush::of(COPPER));
    let r = clip::hug(&w, Region { x: 0, y: 0, w: 60, h: 60 }).unwrap();
    assert_eq!((r.w, r.h), (10, 5));
    let c = Clip::copy(&w, r);
    c.place(&mut w, 30, 40);
    assert_eq!(w.layers[1].mat.iter().filter(|&&m| m == COPPER).count(), 100);
    assert_eq!(count(&w, COPPER), 0, "nothing in the world");
    clip::clear(&mut w, r);
    assert_eq!(w.layers[1].mat.iter().filter(|&&m| m == COPPER).count(), 50);
    // Fill on the layer fills its empty space, not the world's.
    w.edit = 1;
    w.paint_rect((0.0, 0.0), (59.0, 0.0), &Brush::of(GLASS));
    w.fill(5, 5, &Brush::of(STONE));
    assert_eq!(w.layers[0].mat.iter().filter(|&&m| m == STONE).count(), 60 * 59 - 36, "round the water");
    assert_eq!(count(&w, STONE), 0);
}
