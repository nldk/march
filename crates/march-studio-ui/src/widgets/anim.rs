//! Small animation helpers for hover and selection states.

use egui::{Color32, Id, Ui};

/// Hover/selection transitions take this long (seconds).
pub const TRANSITION: f32 = 0.12;

/// 0 → 1 as `on` becomes true, eased over [`TRANSITION`].
pub fn hover_t(ui: &Ui, id: Id, on: bool) -> f32 {
    ui.ctx()
        .animate_bool_with_time_and_easing(id, on, TRANSITION, ease_out_cubic)
}

/// A second animated flag for the same widget (e.g. selection next to hover).
pub fn select_t(ui: &Ui, id: Id, on: bool) -> f32 {
    hover_t(ui, id.with("select"), on)
}

pub fn ease_out_cubic(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

/// Linear blend of two colours in gamma space (what designers expect).
pub fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    a.lerp_to_gamma(b, t.clamp(0.0, 1.0))
}

/// `c` with its alpha scaled by `t`.
pub fn fade(c: Color32, t: f32) -> Color32 {
    c.gamma_multiply(t.clamp(0.0, 1.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn easing_and_lerp_hit_their_ends() {
        assert_eq!(ease_out_cubic(0.0), 0.0);
        assert_eq!(ease_out_cubic(1.0), 1.0);
        assert!(ease_out_cubic(0.5) > 0.5);
        let (a, b) = (Color32::BLACK, Color32::WHITE);
        assert_eq!(lerp_color(a, b, 0.0), a);
        assert_eq!(lerp_color(a, b, 1.0), b);
        assert_eq!(fade(Color32::WHITE, 0.0), Color32::TRANSPARENT);
    }
}
