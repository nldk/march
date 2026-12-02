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

/// A removable chip in the theme's accent (`Career Officer ✕`): returns
/// whether ✕ was clicked.
pub fn chip(ui: &mut Ui, text: &str, tip: &str, remove_label: &str) -> bool {
    let accent = accent(ui);
    let ink = ui.visuals().text_color();
    tag(
        ui,
        text,
        tip,
        12.0,
        (alpha(accent, 34), alpha(accent, 110), ink),
        Some(remove_label),
    )
}

/// A tag sized from its text, so wrapped rows break between tags:
/// `(fill, stroke, ink)` colours, an optional ✕ named `remove` (returns
/// whether it was clicked). The text is an accessible label.
pub fn tag(
    ui: &mut Ui,
    text: &str,
    tip: &str,
    size: f32,
    (fill, stroke, ink): (Color32, Color32, Color32),
    remove: Option<&str>,
) -> bool {
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), FontId::proportional(size), ink);
    let pad = (size * 0.6).round();
    let x_w = if remove.is_some() { size + 6.0 } else { 0.0 };
    let h = (size + 8.0).round();
    let w = (galley.size().x + 2.0 * pad + x_w).ceil();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, h), Sense::hover());
    let label = text.to_owned();
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &label));
    let tag_id = resp.id;
    resp.on_hover_text(tip);
    let radius = CornerRadius::same((h / 2.0) as u8);
    ui.painter().rect(
        rect,
        radius,
        fill,
        Stroke::new(1.0, stroke),
        egui::StrokeKind::Inside,
    );
    ui.painter().galley(
        egui::pos2(rect.left() + pad, rect.center().y - galley.size().y / 2.0),
        galley,
        ink,
    );
    let Some(remove) = remove else {
        return false;
    };
    let xr = egui::Rect::from_center_size(
        egui::pos2(rect.right() - pad / 2.0 - x_w / 2.0, rect.center().y),
        Vec2::splat(size + 4.0),
    );
    let r = ui.interact(xr, tag_id.with("remove"), Sense::click());
    let name = remove.to_owned();
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &name));
    let t = ui.ctx().animate_bool_responsive(r.id, r.hovered());
    if t > 0.0 {
        ui.painter()
            .circle_filled(xr.center(), size * 0.6, alpha(stroke, (160.0 * t) as u8));
    }
    ui.painter().text(
        xr.center(),
        egui::Align2::CENTER_CENTER,
        march_studio_ui::icons::X,
        FontId::proportional(size * 0.8),
        lerp_color(alpha(ink, 150), ink, t),
    );
    r.on_hover_text(remove).clicked()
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
