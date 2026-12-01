//! Pan and zoom over the map with easing. World coordinates are map pixels
//! (`x` right, `y` down); on a map that wraps east–west, world `x` is taken
//! modulo the map width and the view shows as many copies as fit.

use egui::{Pos2, Rect, Vec2, pos2, vec2};

/// Closest zoom: screen points per map pixel.
pub const MAX_ZOOM: f32 = 24.0;
/// Larger = snappier easing.
const EASE_RATE: f32 = 14.0;

#[derive(Debug, Clone, PartialEq)]
pub struct MapCamera {
    /// World point at the centre of the view.
    pub center: Vec2,
    /// Screen points per map pixel.
    pub zoom: f32,
    target_center: Vec2,
    target_zoom: f32,
    /// While zooming at the cursor: (screen offset from the view centre,
    /// world point) that stays put.
    anchor: Option<(Vec2, Pos2)>,
    map_size: Vec2,
    wraps: bool,
}

impl Default for MapCamera {
    fn default() -> Self {
        MapCamera::new(vec2(1.0, 1.0), false)
    }
}

/// `x` moved into `[0, width)`.
pub fn wrap_x(x: f32, width: f32) -> f32 {
    if width <= 0.0 { x } else { x.rem_euclid(width) }
}

impl MapCamera {
    pub fn new(map_size: Vec2, wraps: bool) -> Self {
        let center = map_size / 2.0;
        MapCamera {
            center,
            zoom: 1.0,
            target_center: center,
            target_zoom: 1.0,
            anchor: None,
            map_size,
            wraps,
        }
    }

    pub fn map_size(&self) -> Vec2 {
        self.map_size
    }

    pub fn wraps(&self) -> bool {
        self.wraps
    }

    pub fn target_zoom(&self) -> f32 {
        self.target_zoom
    }

    pub fn to_screen(&self, view: Rect, world: Pos2) -> Pos2 {
        view.center() + (world.to_vec2() - self.center) * self.zoom
    }

    /// The world point under `screen`; `x` is not wrapped.
    pub fn to_world(&self, view: Rect, screen: Pos2) -> Pos2 {
        (self.center + (screen - view.center()) / self.zoom).to_pos2()
    }

    /// The world point under `screen` with `x` wrapped onto the map (on a
    /// wrapping map); `None` above or below the map, or beside a map that
    /// does not wrap.
    pub fn to_map(&self, view: Rect, screen: Pos2) -> Option<Pos2> {
        let mut w = self.to_world(view, screen);
        if self.wraps {
            w.x = wrap_x(w.x, self.map_size.x);
        }
        let inside = w.x >= 0.0 && w.x < self.map_size.x && w.y >= 0.0 && w.y < self.map_size.y;
        inside.then_some(w)
    }

    /// The world rectangle on screen (unwrapped).
    pub fn visible(&self, view: Rect) -> Rect {
        Rect::from_min_max(self.to_world(view, view.min), self.to_world(view, view.max))
    }

    /// Horizontal offsets (multiples of the map width) of every copy of the
    /// map that is on screen: `[0.0]` for a map that does not wrap.
    pub fn copies(&self, view: Rect) -> Vec<f32> {
        if !self.wraps {
            return vec![0.0];
        }
        let v = self.visible(view);
        let w = self.map_size.x;
        let first = (v.min.x / w).floor() as i32;
        let last = (v.max.x / w).floor() as i32;
        (first..=last).map(|k| k as f32 * w).collect()
    }

    /// Smallest zoom for a view: the map's height (and, when it does not
    /// wrap, its width) fills 90 % of the view.
    pub fn min_zoom(&self, view: Rect) -> f32 {
        let fy = view.height() / self.map_size.y.max(1.0);
        let fx = view.width() / self.map_size.x.max(1.0);
        let fit = if self.wraps { fy } else { fx.min(fy) };
        (fit * 0.9).clamp(1e-4, MAX_ZOOM)
    }

    /// Moves the view by a screen delta, at once (dragging stays direct).
    pub fn pan_by(&mut self, screen_delta: Vec2) {
        let d = screen_delta / self.zoom;
        self.center -= d;
        self.target_center -= d;
        if let Some((_, world)) = &mut self.anchor {
            *world -= d;
        }
    }

    /// Eased pan by a screen delta (keyboard).
    pub fn nudge(&mut self, screen_delta: Vec2) {
        self.anchor = None;
        self.target_center -= screen_delta / self.target_zoom;
    }

    /// Zooms by `factor` keeping the world point under `screen` in place;
    /// eased.
    pub fn zoom_at(&mut self, view: Rect, screen: Pos2, factor: f32) {
        let world = self.to_world(view, screen);
        self.target_zoom = (self.target_zoom * factor).clamp(self.min_zoom(view), MAX_ZOOM);
        let offset = screen - view.center();
        self.anchor = Some((offset, world));
        self.target_center = world.to_vec2() - offset / self.target_zoom;
    }

    /// Eases (or jumps) to show `world` (with a margin) centred in the view.
    pub fn fit(&mut self, view: Rect, world: Rect, instant: bool) {
        let margin = 40.0;
        let avail = (view.size() - vec2(2.0 * margin, 2.0 * margin)).max(vec2(32.0, 32.0));
        let zoom = (avail.x / world.width().max(1.0))
            .min(avail.y / world.height().max(1.0))
            .clamp(self.min_zoom(view), self.min_zoom(view).max(12.0));
        self.target_zoom = zoom;
        self.target_center = world.center().to_vec2();
        // Ease along the short way round a wrapping map.
        if self.wraps {
            let w = self.map_size.x;
            let d = self.target_center.x - self.center.x;
            self.target_center.x -= (d / w).round() * w;
        }
        self.anchor = None;
        if instant {
            self.zoom = zoom;
            self.center = self.target_center;
        }
        self.clamp(view);
    }

    /// Shows the whole map.
    pub fn fit_map(&mut self, view: Rect, instant: bool) {
        let all = Rect::from_min_size(Pos2::ZERO, self.map_size);
        self.fit(view, all, instant);
    }

    /// One frame of easing; true while still moving.
    pub fn animate(&mut self, view: Rect, dt: f32) -> bool {
        let t = 1.0 - (-EASE_RATE * dt.clamp(0.0, 0.1)).exp();
        let mut moving = false;
        let min = self.min_zoom(view);
        self.target_zoom = self.target_zoom.clamp(min, MAX_ZOOM);
        if (self.zoom / self.target_zoom - 1.0).abs() > 1e-3 {
            // Ease in log space: zooming feels even at every scale.
            let (a, b) = (self.zoom.ln(), self.target_zoom.ln());
            self.zoom = (a + (b - a) * t).exp();
            moving = true;
        } else {
            self.zoom = self.target_zoom;
        }
        match self.anchor {
            Some((offset, world)) => {
                self.center = world.to_vec2() - offset / self.zoom;
                if !moving {
                    self.anchor = None;
                    self.target_center = self.center;
                }
            }
            None => {
                if (self.center - self.target_center).length() * self.zoom > 0.05 {
                    self.center += (self.target_center - self.center) * t;
                    moving = true;
                } else {
                    self.center = self.target_center;
                }
            }
        }
        self.clamp(view);
        moving
    }

    /// Keeps the map in view: `y` (and `x` on a map that does not wrap)
    /// stays inside the map, or centred when the map is smaller than the
    /// view; on a wrapping map `x` is moved into `[0, width)`.
    pub fn clamp(&mut self, view: Rect) {
        let half = view.size() / (2.0 * self.zoom);
        let clamp_axis = |c: f32, half: f32, size: f32| {
            if 2.0 * half >= size {
                size / 2.0
            } else {
                c.clamp(half, size - half)
            }
        };
        let tz_half = view.size() / (2.0 * self.target_zoom);
        let old = self.center;
        self.center.y = clamp_axis(self.center.y, half.y, self.map_size.y);
        self.target_center.y = clamp_axis(self.target_center.y, tz_half.y, self.map_size.y);
        if self.wraps {
            let w = self.map_size.x;
            let shift = self.center.x - wrap_x(self.center.x, w);
            if shift != 0.0 {
                self.center.x -= shift;
                self.target_center.x -= shift;
                if let Some((_, world)) = &mut self.anchor {
                    world.x -= shift;
                }
            }
        } else {
            self.center.x = clamp_axis(self.center.x, half.x, self.map_size.x);
            self.target_center.x = clamp_axis(self.target_center.x, tz_half.x, self.map_size.x);
        }
        if let Some((_, world)) = &mut self.anchor
            && (old.y - self.center.y).abs() > 1e-3
        {
            world.y += self.center.y - old.y;
        }
    }

    /// The world point on screen nearest to the view centre for `world`:
    /// on a wrapping map, the copy of `world` closest to the camera.
    pub fn nearest_copy(&self, world: Pos2) -> Pos2 {
        if !self.wraps {
            return world;
        }
        let w = self.map_size.x;
        let d = world.x - self.center.x;
        pos2(world.x - (d / w).round() * w, world.y)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view() -> Rect {
        Rect::from_min_size(pos2(100.0, 50.0), vec2(800.0, 600.0))
    }

    fn cam() -> MapCamera {
        let mut c = MapCamera::new(vec2(5632.0, 2048.0), true);
        c.fit_map(view(), true);
        c
    }

    #[test]
    fn zoom_keeps_point_under_cursor() {
        let mut cam = cam();
        let cursor = pos2(400.0, 300.0);
        let w = cam.to_world(view(), cursor);
        cam.zoom_at(view(), cursor, 4.0);
        for _ in 0..200 {
            cam.animate(view(), 1.0 / 60.0);
            let now = cam.to_world(view(), cursor);
            assert!((now - w).length() < 0.05, "{now:?} vs {w:?}");
        }
        assert!(cam.zoom > 1.0);
    }

    #[test]
    fn fit_centres_rect() {
        let mut cam = cam();
        let world = Rect::from_min_size(pos2(1000.0, 1000.0), vec2(200.0, 150.0));
        cam.fit(view(), world, false);
        assert!(cam.animate(view(), 1.0 / 60.0));
        for _ in 0..400 {
            cam.animate(view(), 1.0 / 60.0);
        }
        let c = cam.to_screen(view(), world.center());
        assert!((c - view().center()).length() < 1.0, "{c:?}");
        let r = Rect::from_min_max(
            cam.to_screen(view(), world.min),
            cam.to_screen(view(), world.max),
        );
        assert!(view().contains_rect(r));
        assert!(
            r.width() > 600.0 || r.height() > 400.0,
            "fills the view: {r:?}"
        );
    }

    #[test]
    fn pan_wraps_center_x() {
        let mut cam = cam();
        cam.zoom = 2.0;
        cam.pan_by(vec2(cam.center.x * 2.0 + 100.0, 0.0));
        cam.animate(view(), 1.0 / 60.0);
        assert!((0.0..5632.0).contains(&cam.center.x), "{}", cam.center.x);
        cam.pan_by(vec2(-20000.0, 0.0));
        cam.animate(view(), 1.0 / 60.0);
        assert!((0.0..5632.0).contains(&cam.center.x), "{}", cam.center.x);
    }

    #[test]
    fn y_is_clamped() {
        let mut cam = cam();
        cam.zoom = 1.0;
        cam.pan_by(vec2(0.0, 100_000.0));
        cam.animate(view(), 1.0 / 60.0);
        let top = cam.to_world(view(), view().min).y;
        assert!(top >= -0.01, "{top}");
        // Zoomed out beyond the map's height: centred.
        let mut cam = cam.clone();
        cam.zoom = cam.min_zoom(view());
        cam.pan_by(vec2(0.0, 500.0));
        cam.animate(view(), 1.0 / 60.0);
        assert!((cam.center.y - 1024.0).abs() < 0.01);
    }

    #[test]
    fn to_world_wraps_left_of_zero() {
        let mut cam = cam();
        cam.center = vec2(0.0, 1024.0);
        cam.zoom = 1.0;
        let left = view().center() - vec2(10.0, 0.0);
        assert!((cam.to_world(view(), left).x + 10.0).abs() < 1e-3);
        let m = cam.to_map(view(), left).unwrap();
        assert!((m.x - 5622.0).abs() < 1e-3, "{m:?}");
        assert_eq!(cam.copies(view()), vec![-5632.0, 0.0]);
    }

    #[test]
    fn map_that_does_not_wrap_has_edges() {
        let mut cam = MapCamera::new(vec2(100.0, 100.0), false);
        cam.fit_map(view(), true);
        let outside = view().min + vec2(2.0, 2.0);
        assert_eq!(cam.to_map(view(), outside), None);
        assert_eq!(cam.copies(view()), vec![0.0]);
    }
}
