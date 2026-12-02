//! Side-panel helpers in the event editor's style. Colours come from the
//! active egui style and the Studio theme, so both themes work.

use egui::{Color32, CornerRadius, FontId, Response, RichText, Sense, Stroke, Ui, Vec2};
use march_studio_ui::Theme;

pub fn accent(ui: &Ui) -> Color32 {
    ui.visuals().selection.stroke.color
}

pub fn weak(ui: &Ui) -> Color32 {
    ui.visuals().weak_text_color()
}

/// `color` with alpha `a` (0–255).
pub fn alpha(color: Color32, a: u8) -> Color32 {
    let [r, g, b, _] = color.to_srgba_unmultiplied();
    Color32::from_rgba_unmultiplied(r, g, b, a)
}

pub fn rgba(c: [u8; 4]) -> Color32 {
    Color32::from_rgba_unmultiplied(c[0], c[1], c[2], c[3])
}

/// A card: a framed group with a small caps header and an icon, and an
/// optional widget at the right of the header.
pub fn section<R>(
    ui: &mut Ui,
    icon: &str,
    title: &str,
    trailing: Option<&mut dyn FnMut(&mut Ui)>,
    add: impl FnOnce(&mut Ui) -> R,
) -> R {
    let visuals = ui.visuals().clone();
    egui::Frame::new()
        .fill(visuals.faint_bg_color)
        .stroke(visuals.widgets.noninteractive.bg_stroke)
        .corner_radius(visuals.widgets.noninteractive.corner_radius)
        .inner_margin(egui::Margin::symmetric(12, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(RichText::new(icon).color(accent(ui)).size(14.0));
                ui.label(
                    RichText::new(title.to_uppercase())
                        .color(weak(ui))
                        .size(11.0)
                        .strong()
                        .extra_letter_spacing(0.8),
                );
                if let Some(t) = trailing {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| t(ui));
                }
            });
            ui.add_space(6.0);
            add(ui)
        })
        .inner
}

/// A label on the left, the control on the right; `add` gets the label's
/// id to name its control (`labelled_by`).
pub fn row<R>(ui: &mut Ui, label: &str, add: impl FnOnce(&mut Ui, egui::Id) -> R) -> R {
    ui.horizontal(|ui| {
        let id = ui.label(RichText::new(label)).id;
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            add(ui, id)
        })
        .inner
    })
    .inner
}

/// A muted hint line.
pub fn hint(ui: &mut Ui, text: &str) {
    ui.add(egui::Label::new(RichText::new(text).color(weak(ui)).size(12.0)).wrap());
}

/// The heading font of the theme at `size`.
pub fn heading_font(ui: &Ui, size: f32) -> FontId {
    Theme::current(ui.ctx()).heading_font(size)
}

/// A small frameless icon button named `label` (its tooltip).
pub fn icon_button(ui: &mut Ui, glyph: &str, label: &str, enabled: bool) -> Response {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(22.0), sense);
    let name = label.to_owned();
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, &name));
    let visuals = ui.visuals();
    let hover = ui
        .ctx()
        .animate_bool_responsive(response.id, response.hovered() && enabled);
    if hover > 0.0 {
        ui.painter().rect_filled(
            rect,
            visuals.widgets.hovered.corner_radius,
            alpha(visuals.widgets.hovered.weak_bg_fill, (255.0 * hover) as u8),
        );
    }
    let color = if enabled {
        lerp_color(visuals.text_color(), accent(ui), hover)
    } else {
        alpha(visuals.text_color(), 50)
    };
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        glyph,
        FontId::proportional(14.0),
        color,
    );
    response.on_hover_text(label)
}

pub fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let (a, b) = (a.to_array(), b.to_array());
    let m = |i: usize| (a[i] as f32 + (b[i] as f32 - a[i] as f32) * t).round() as u8;
    Color32::from_rgba_premultiplied(m(0), m(1), m(2), m(3))
}

/// A removable chip (`Career Officer ✕`): returns whether ✕ was clicked.
pub fn chip(ui: &mut Ui, text: &str, tip: &str, remove_label: &str) -> bool {
    let accent = accent(ui);
    let mut removed = false;
    egui::Frame::new()
        .fill(alpha(accent, 34))
        .stroke(Stroke::new(1.0, alpha(accent, 110)))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(egui::Margin {
            left: 8,
            right: 2,
            top: 1,
            bottom: 1,
        })
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            ui.horizontal(|ui| {
                ui.label(RichText::new(text).size(12.0)).on_hover_text(tip);
                let (rect, r) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::click());
                let name = remove_label.to_owned();
                r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &name));
                let h = ui.ctx().animate_bool_responsive(r.id, r.hovered());
                if h > 0.0 {
                    ui.painter()
                        .circle_filled(rect.center(), 7.0, alpha(accent, (80.0 * h) as u8));
                }
                ui.painter().text(
                    rect.center(),
                    egui::Align2::CENTER_CENTER,
                    march_studio_ui::icons::X,
                    FontId::proportional(10.0),
                    lerp_color(weak(ui), ui.visuals().strong_text_color(), h),
                );
                removed = r.on_hover_text(remove_label).clicked();
            });
        });
    removed
}

/// Shown while there is no check yet.
pub fn checking(ui: &mut Ui) {
    ui.horizontal(|ui| {
        ui.add(egui::Spinner::new().size(12.0));
        hint(ui, "Checking…");
    });
}

/// A dashed outline.
pub fn dashed_rect(ui: &Ui, r: egui::Rect, stroke: Stroke) {
    let p = ui.painter();
    let pts = [
        r.left_top(),
        r.right_top(),
        r.right_bottom(),
        r.left_bottom(),
        r.left_top(),
    ];
    for w in pts.windows(2) {
        p.extend(egui::Shape::dashed_line(&[w[0], w[1]], stroke, 6.0, 4.0));
    }
}
