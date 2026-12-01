//! Pan and zoom with easing. World coordinates are canvas pixels at zoom 1
//! (one game unit = `UNIT_X` × `UNIT_Y`).

use egui::{Pos2, Rect, Vec2, vec2};

pub const MIN_ZOOM: f32 = 0.15;
pub const MAX_ZOOM: f32 = 2.5;
/// Larger = snappier easing.
const EASE_RATE: f32 = 16.0;

#[derive(Debug, Clone, PartialEq)]
pub struct Camera {
    /// World point at the top-left of the view.
    pub pan: Vec2,
    pub zoom: f32,
    target_pan: Vec2,
    target_zoom: f32,
    /// While zooming at the cursor: (screen offset in the view, world point)
    /// that stays put.
    anchor: Option<(Vec2, Pos2)>,
}

impl Default for Camera {
    fn default() -> Self {
        Camera {
            pan: Vec2::ZERO,
            zoom: 1.0,
            target_pan: Vec2::ZERO,
            target_zoom: 1.0,
            anchor: None,
        }
    }
}

impl Camera {
    pub fn to_screen(&self, view: Rect, world: Pos2) -> Pos2 {
        view.min + (world.to_vec2() - self.pan) * self.zoom
    }

    pub fn to_world(&self, view: Rect, screen: Pos2) -> Pos2 {
        ((screen - view.min) / self.zoom + self.pan).to_pos2()
    }

    pub fn rect_to_screen(&self, view: Rect, world: Rect) -> Rect {
        Rect::from_min_max(
            self.to_screen(view, world.min),
            self.to_screen(view, world.max),
        )
    }

    /// The world rectangle on screen.
    pub fn visible(&self, view: Rect) -> Rect {
        Rect::from_min_max(self.to_world(view, view.min), self.to_world(view, view.max))
    }

    /// Moves the view by a screen delta, at once (dragging stays direct).
    pub fn pan_by(&mut self, screen_delta: Vec2) {
        let d = screen_delta / self.zoom;
        self.pan -= d;
        self.target_pan -= d;
        if let Some((_, world)) = &mut self.anchor {
            *world -= d;
        }
    }

    /// Zooms by `factor` keeping the world point under `screen` in place;
    /// eased.
    pub fn zoom_at(&mut self, view: Rect, screen: Pos2, factor: f32) {
        let world = self.to_world(view, screen);
        self.target_zoom = (self.target_zoom * factor).clamp(MIN_ZOOM, MAX_ZOOM);
        self.anchor = Some((screen - view.min, world));
        self.target_pan = world.to_vec2() - (screen - view.min) / self.target_zoom;
    }

    /// Eases (or jumps) to show `world` (with a margin) centred in the view.
    pub fn frame(&mut self, view: Rect, world: Rect, instant: bool) {
        let margin = 48.0;
        let avail = (view.size() - vec2(2.0 * margin, 2.0 * margin)).max(vec2(32.0, 32.0));
        let zoom = (avail.x / world.width().max(1.0))
            .min(avail.y / world.height().max(1.0))
            .clamp(MIN_ZOOM, 1.0);
        self.target_zoom = zoom;
        self.target_pan = world.center().to_vec2() - view.size() / (2.0 * zoom);
        self.anchor = None;
        if instant {
            self.zoom = zoom;
            self.pan = self.target_pan;
        }
    }

    /// One frame of easing; true while still moving.
    pub fn animate(&mut self, dt: f32) -> bool {
        let t = 1.0 - (-EASE_RATE * dt.clamp(0.0, 0.1)).exp();
        let mut moving = false;
        if (self.zoom - self.target_zoom).abs() > 1e-4 {
            self.zoom += (self.target_zoom - self.zoom) * t;
            moving = true;
        } else {
            self.zoom = self.target_zoom;
        }
        match self.anchor {
            Some((offset, world)) => {
                self.pan = world.to_vec2() - offset / self.zoom;
                if !moving {
                    self.anchor = None;
                    self.target_pan = self.pan;
                }
            }
            None => {
                if (self.pan - self.target_pan).length() > 0.05 {
                    self.pan += (self.target_pan - self.pan) * t;
                    moving = true;
                } else {
                    self.pan = self.target_pan;
                }
            }
        }
        moving
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::pos2;

    #[test]
    fn zoom_keeps_point_under_cursor() {
        let view = Rect::from_min_size(pos2(100.0, 50.0), vec2(800.0, 600.0));
        let mut cam = Camera::default();
        let cursor = pos2(400.0, 300.0);
        let w = cam.to_world(view, cursor);
        cam.zoom_at(view, cursor, 2.0);
        for _ in 0..200 {
            cam.animate(1.0 / 60.0);
            let now = cam.to_world(view, cursor);
            assert!((now - w).length() < 0.01, "{now:?} vs {w:?}");
        }
        assert!((cam.zoom - 2.0).abs() < 1e-3);
    }

    #[test]
    fn frame_fits_and_eases() {
        let view = Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0));
        let mut cam = Camera::default();
        let world = Rect::from_min_size(pos2(1000.0, 1000.0), vec2(400.0, 300.0));
        cam.frame(view, world, false);
        assert!(cam.animate(1.0 / 60.0));
        while cam.animate(1.0 / 60.0) {}
        let c = cam.to_screen(view, world.center());
        assert!((c - view.center()).length() < 1.0);
    }
}
