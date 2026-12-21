//! Looking at the world: the camera (scroll to zoom, middle-drag to pan),
//! the zoom window, and the ruler.

use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ZoomState {
    Off,
    /// The source square follows the mouse; click to lock it.
    Aiming,
    /// Fixed; the mouse works inside the magnified window.
    Locked,
}

/// The magnifier (as in NuclearSim): a square of the world shown enlarged
/// in a window on the other side of the screen. Positions in screen px of
/// the main view.
pub(super) struct Zoom {
    pub(crate) state: ZoomState,
    pub(crate) center: Vec2,
    pub(crate) factor: f32,
    pub(crate) size: f32,
}

impl Zoom {
    pub(crate) fn src(&self) -> Rect {
        let s = self.size / self.factor;
        Rect::new(self.center.x - s / 2.0, self.center.y - s / 2.0, s, s)
    }
    /// The window, on the side away from the source.
    /// (`cx`: the source's centre on screen.)
    pub(crate) fn dst(&self, cx: f32, view_w: f32) -> Rect {
        let x = if cx < view_w * 0.5 { view_w - self.size - 10.0 } else { 10.0 };
        Rect::new(x.max(0.0), 10.0, self.size, self.size)
    }
    pub(crate) fn clamp(&mut self, w: f32, h: f32) {
        let half = self.size / self.factor / 2.0;
        self.center.x = self.center.x.clamp(half.min(w / 2.0), (w - half).max(w / 2.0));
        self.center.y = self.center.y.clamp(half.min(h / 2.0), (h - half).max(h / 2.0));
    }
    /// Draws main-view coordinates magnified into the window (clipped).
    pub(crate) fn camera(&self, dst: Rect) -> Camera2D {
        let mut cam = Camera2D::from_display_rect(self.src());
        cam.zoom.y = -cam.zoom.y;
        cam.viewport = Some((dst.x as i32, (screen_height() - dst.y - dst.h) as i32, dst.w as i32, dst.h as i32));
        cam
    }
}

/// Screen px to a cell, zoomed all the way in.
pub(super) const MAX_PX: f32 = 40.0;

/// The main view's camera: the part of the world (in main-view px,
/// CELL_PX to a cell) that fills the view. The scroll wheel zooms it about
/// the cursor, a middle-drag pans it; zoomed out, the whole world is in
/// view, and no further.
pub(super) struct Cam {
    pub(crate) zoom: f32,
    pub(crate) center: Vec2,
}

impl Cam {
    /// The view on screen (left of the panel).
    pub(crate) fn view() -> Rect {
        Rect::new(0.0, 0.0, (screen_width() - ui::PANEL_W).max(1.0), screen_height().max(1.0))
    }
    /// The zoom that just fits the whole world in view.
    pub(crate) fn fit(dest: Rect) -> f32 {
        let v = Self::view();
        (v.w / dest.w).min(v.h / dest.h)
    }
    pub(crate) fn src(&self) -> Rect {
        let s = Self::view().size() / self.zoom;
        Rect::new(self.center.x - s.x / 2.0, self.center.y - s.y / 2.0, s.x, s.y)
    }
    pub(crate) fn clamp(&mut self, dest: Rect) {
        let lo = Self::fit(dest).min(MAX_PX / CELL_PX);
        self.zoom = self.zoom.clamp(lo, MAX_PX / CELL_PX);
        let s = self.src().size();
        // (Smaller than the view across: centred.)
        let axis = |c: f32, s: f32, d: f32| if s >= d { d / 2.0 } else { c.clamp(s / 2.0, d - s / 2.0) };
        self.center = vec2(axis(self.center.x, s.x, dest.w), axis(self.center.y, s.y, dest.h));
    }
    /// Screen → main-view px.
    pub(crate) fn to_px(&self, m: Vec2) -> Vec2 {
        self.src().point() + m / self.zoom
    }
    /// Main-view px → screen.
    pub(crate) fn to_screen(&self, p: Vec2) -> Vec2 {
        (p - self.src().point()) * self.zoom
    }
    /// Zoom by `k` keeping the main-view point under screen point `at` there.
    pub(crate) fn zoom_at(&mut self, k: f32, at: Vec2, dest: Rect) {
        let p = self.to_px(at);
        let lo = Self::fit(dest).min(MAX_PX / CELL_PX);
        self.zoom = (self.zoom * k).clamp(lo, MAX_PX / CELL_PX);
        self.center += p - self.to_px(at);
        self.clamp(dest);
    }
    pub(crate) fn camera(&self) -> Camera2D {
        let mut cam = Camera2D::from_display_rect(self.src());
        cam.zoom.y = -cam.zoom.y;
        let v = Self::view();
        cam.viewport = Some((0, (screen_height() - v.h) as i32, v.w as i32, v.h as i32));
        cam
    }
}

/// A measurement: from a to b (cells), a box if `area`.
#[derive(Clone, Copy)]
pub(super) struct Ruler {
    pub(crate) a: Vec2,
    pub(crate) b: Vec2,
    pub(crate) area: bool,
}

/// What a measurement says.
pub(super) fn ruler_text(r: Ruler) -> String {
    let d = r.b - r.a;
    let mm = |c: f32| {
        let v = c * forge_sim::mat::DX * 1000.0;
        if v.abs() >= 1000.0 { format!("{:.2} m", v / 1000.0) } else if v.abs() >= 100.0 { format!("{:.1} cm", v / 10.0) } else { format!("{v:.0} mm") }
    };
    if r.area {
        let (w, h) = (d.x.abs(), d.y.abs());
        format!("{w:.0} × {h:.0} cells  ({} × {})  ·  {:.0} cells²", mm(w), mm(h), w * h)
    } else {
        let len = d.length();
        let deg = (-d.y).atan2(d.x).to_degrees().rem_euclid(360.0);
        format!("{len:.1} cells  ({})  ·  {deg:.0}°  ·  Δx {:.0}  Δy {:.0}", mm(len), d.x, -d.y)
    }
}
