//! Short notifications in the bottom-right corner that fade in and out.

use crate::{Theme, icons};
use egui::{Align2, Frame, Margin, Order, Stroke, Vec2};

/// How long a toast stays, in seconds (errors stay longer).
pub const TOAST_SECONDS: f64 = 4.0;
pub const ERROR_TOAST_SECONDS: f64 = 7.0;
const FADE: f64 = 0.25;
const MAX_VISIBLE: usize = 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToastKind {
    Info,
    Success,
    Warning,
    Error,
}

#[derive(Debug, Clone)]
struct Toast {
    kind: ToastKind,
    message: String,
    /// Set on the first frame that shows it.
    shown_at: Option<f64>,
    id: u64,
}

#[derive(Default)]
pub struct Toasts {
    items: Vec<Toast>,
    next_id: u64,
    /// Space kept free at the bottom of the window (a status bar).
    bottom_inset: f32,
}

/// Opacity of a toast `age` seconds after it appeared, for a lifetime of
/// `ttl` seconds: fades in and out over a quarter second.
pub fn toast_alpha(age: f64, ttl: f64) -> f32 {
    if age < 0.0 || age >= ttl {
        return 0.0;
    }
    let a = (age / FADE).min(1.0).min((ttl - age) / FADE);
    // Ease out.
    (1.0 - (1.0 - a).powi(2)) as f32
}

impl Toasts {
    pub fn info(&mut self, msg: impl Into<String>) {
        self.push(ToastKind::Info, msg.into());
    }

    pub fn success(&mut self, msg: impl Into<String>) {
        self.push(ToastKind::Success, msg.into());
    }

    pub fn warning(&mut self, msg: impl Into<String>) {
        self.push(ToastKind::Warning, msg.into());
    }

    pub fn error(&mut self, msg: impl Into<String>) {
        self.push(ToastKind::Error, msg.into());
    }

    pub fn push(&mut self, kind: ToastKind, message: String) {
        self.next_id += 1;
        self.items.push(Toast {
            kind,
            message,
            shown_at: None,
            id: self.next_id,
        });
    }

    /// Keeps `px` free at the bottom of the window, so toasts sit above a
    /// status bar instead of on it.
    pub fn set_bottom_inset(&mut self, px: f32) {
        self.bottom_inset = px.max(0.0);
    }

    /// Toasts not yet expired.
    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// The messages of the toasts not yet expired, oldest first.
    pub fn messages(&self) -> impl Iterator<Item = &str> {
        self.items.iter().map(|t| t.message.as_str())
    }

    fn ttl(kind: ToastKind) -> f64 {
        if kind == ToastKind::Error {
            ERROR_TOAST_SECONDS
        } else {
            TOAST_SECONDS
        }
    }

    /// Starts the clock of new toasts and drops expired ones.
    pub fn prune(&mut self, now: f64) {
        for t in &mut self.items {
            t.shown_at.get_or_insert(now);
        }
        self.items
            .retain(|t| now - t.shown_at.unwrap_or(now) < Self::ttl(t.kind));
    }

    /// Draws the toasts; call once per frame after the panels.
    pub fn ui(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        self.prune(now);
        if self.items.is_empty() {
            return;
        }
        let theme = Theme::current(ctx);
        let p = &theme.palette;
        let start = self.items.len().saturating_sub(MAX_VISIBLE);
        let mut offset = 0.0;
        let mut dismissed = None;
        for t in self.items[start..].iter().rev() {
            let age = now - t.shown_at.unwrap_or(now);
            let alpha = toast_alpha(age, Self::ttl(t.kind));
            let slide = (1.0 - alpha) * 16.0;
            let (icon, color) = match t.kind {
                ToastKind::Info => (icons::INFO, p.info),
                ToastKind::Success => (icons::CHECK_CIRCLE, p.success),
                ToastKind::Warning => (icons::WARNING, p.warning),
                ToastKind::Error => (icons::X_CIRCLE, p.error),
            };
            let area = egui::Area::new(egui::Id::unique(("march_toast", t.id)))
                .order(Order::Tooltip)
                .anchor(
                    Align2::RIGHT_BOTTOM,
                    Vec2::new(-16.0 + slide, -16.0 - self.bottom_inset - offset),
                )
                .interactable(true);
            let resp = area.show(ctx, |ui| {
                ui.set_opacity(alpha);
                Frame::new()
                    .fill(p.bg_surface)
                    .stroke(Stroke::new(theme.metrics.border_width, p.border_strong))
                    .corner_radius(theme.radius_large())
                    .shadow(ctx.global_style().visuals.popup_shadow)
                    .inner_margin(Margin::symmetric(12, 9))
                    .show(ui, |ui| {
                        ui.set_max_width(360.0);
                        ui.horizontal(|ui| {
                            // Coloured stripe on the leading edge.
                            let (r, _) =
                                ui.allocate_exact_size(Vec2::new(3.0, 18.0), egui::Sense::hover());
                            ui.painter().rect_filled(r, 1.5, color);
                            ui.label(egui::RichText::new(icon).size(16.0).color(color));
                            ui.add(
                                egui::Label::new(egui::RichText::new(&t.message).color(p.text))
                                    .wrap(),
                            );
                        });
                    })
            });
            if resp.response.clicked() {
                dismissed = Some(t.id);
            }
            offset += resp.response.rect.height() + 8.0;
        }
        if let Some(id) = dismissed {
            self.items.retain(|t| t.id != id);
        }
        ctx.request_repaint();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toasts_expire_after_ttl() {
        let mut t = Toasts::default();
        t.info("built");
        t.error("failed");
        t.prune(10.0);
        assert_eq!(t.len(), 2);
        t.prune(10.0 + TOAST_SECONDS - 0.01);
        assert_eq!(t.len(), 2);
        t.prune(10.0 + TOAST_SECONDS);
        assert_eq!(t.len(), 1, "info gone, error stays longer");
        t.prune(10.0 + ERROR_TOAST_SECONDS);
        assert!(t.is_empty());
    }

    #[test]
    fn toast_alpha_fades_in_and_out() {
        assert_eq!(toast_alpha(0.0, 4.0), 0.0);
        assert!(toast_alpha(0.1, 4.0) > 0.0 && toast_alpha(0.1, 4.0) < 1.0);
        assert_eq!(toast_alpha(1.0, 4.0), 1.0);
        assert!(toast_alpha(3.9, 4.0) < 1.0);
        assert_eq!(toast_alpha(4.0, 4.0), 0.0);
    }

    /// With a bottom inset (the Studio's status bar), toasts stay above it.
    #[test]
    fn toasts_stay_above_the_bottom_inset() {
        let ctx = egui::Context::default();
        let mut t = Toasts::default();
        t.set_bottom_inset(30.0);
        t.info("Saved src/main.march");
        let input = || egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(800.0, 600.0),
            )),
            ..Default::default()
        };
        for _ in 0..4 {
            let mut out = ctx.run_ui(input(), |ui| t.ui(ui.ctx()));
            out.textures_delta.clear();
        }
        let rect = ctx
            .memory(|m| m.area_rect(egui::Id::unique(("march_toast", 1u64))))
            .expect("toast drawn");
        assert!(rect.bottom() <= 600.0 - 30.0 - 15.0, "{rect:?}");
    }

    #[test]
    fn toasts_draw_without_panic() {
        let ctx = egui::Context::default();
        let mut t = Toasts::default();
        t.success("Built default → target/default/belgium_rework");
        t.warning("W1101 event is never fired");
        for _ in 0..3 {
            let mut out = ctx.run_ui(Default::default(), |ui| t.ui(ui.ctx()));
            out.textures_delta.clear();
        }
        assert_eq!(t.len(), 2);
    }
}
