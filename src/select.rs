//! The Select tool: a box around part of the world, moved, copied,
//! flipped, turned or deleted.

use super::*;

/// Something carried with the mouse: a paste, or a selection being moved.
pub(super) struct Floating {
    pub(crate) clip: Clip,
    /// From the mouse cell to the clip's top-left corner.
    pub(crate) grab: (i32, i32),
    /// A move: what was lifted and where from (Esc puts it back).
    pub(crate) origin: Option<(Clip, i32, i32)>,
    /// Dropped when the button is let go (a drag), not on the next click.
    pub(crate) drag: bool,
}

/// What a Shift or Ctrl drag puts down.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Drag {
    Line,
    Rect,
}

#[derive(Default)]
pub(super) struct Sel {
    pub(crate) region: Option<Region>,
    /// Corner of a box being dragged out.
    pub(crate) start: Option<(usize, usize)>,
    pub(crate) clipboard: Option<Clip>,
    pub(crate) floating: Option<Floating>,
    /// See-through picture of what's carried, and which version of it.
    pub(crate) ghost: Option<(Texture2D, u64)>,
    pub(crate) version: u64,
    /// Ctrl+C / X with nothing picked: done to the box dragged next.
    pub(crate) after: Option<SelOp>,
}

impl Sel {
    pub(crate) fn active(&self, app: &App) -> bool {
        app.select || self.floating.is_some()
    }
    pub(crate) fn carry(&mut self, f: Floating) {
        self.floating = Some(f);
        self.version += 1;
    }
    pub(crate) fn changed(&mut self) {
        self.version += 1;
    }
}

pub(super) fn ghost_texture(c: &Clip) -> Texture2D {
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

pub(super) fn dashed_rect(r: Rect, c: Color, px: f32) {
    let edges = [(vec2(r.x, r.y), vec2(r.x + r.w, r.y)), (vec2(r.x + r.w, r.y), vec2(r.x + r.w, r.y + r.h)), (vec2(r.x + r.w, r.y + r.h), vec2(r.x, r.y + r.h)), (vec2(r.x, r.y + r.h), vec2(r.x, r.y))];
    for (a, b) in edges {
        dashed_line(a, b, px, c);
    }
}

pub(super) fn dashed_line(a: Vec2, b: Vec2, px: f32, c: Color) {
    let len = a.distance(b);
    let d = (b - a).normalize_or_zero();
    let mut t = 0.0;
    while t < len {
        let e = (t + 5.0 * px).min(len);
        draw_line(a.x + d.x * t, a.y + d.y * t, a.x + d.x * e, a.y + d.y * e, px, c);
        t += 9.0 * px;
    }
}

pub(super) fn region_px(r: Region) -> Rect {
    Rect::new(r.x as f32 * CELL_PX, r.y as f32 * CELL_PX, r.w as f32 * CELL_PX, r.h as f32 * CELL_PX)
}

/// Selection: the mouse. `c` = the cell under it.
pub(super) fn sel_mouse(w: &mut World, sel: &mut Sel, history: &mut History, app: &mut App, c: (usize, usize), pressed: bool, released: bool, shift: bool) {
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
            sel_op(w, sel, history, app, op);
            sel.region = None;
            app.select = false;
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum SelOp {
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

pub(super) fn sel_op(w: &mut World, sel: &mut Sel, history: &mut History, app: &mut App, op: SelOp) {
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
}
