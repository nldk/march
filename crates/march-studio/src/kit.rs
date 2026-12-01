//! Small drawing helpers the shell's panels share. Colours come from the
//! active theme's visuals, so they follow whichever theme is applied.

use egui::{Color32, Response, RichText, Sense, Stroke, Ui, Vec2};

/// The theme's accent (selection fill) and accent text colour.
pub fn accent(ui: &Ui) -> (Color32, Color32) {
    let v = ui.visuals();
    (v.selection.bg_fill, v.selection.stroke.color)
}

pub fn weak(ui: &Ui) -> Color32 {
    ui.visuals().weak_text_color()
}

/// Upper-case, letter-spaced caption above a group of rows.
pub fn section_header(ui: &mut Ui, text: &str) {
    ui.add_space(4.0);
    ui.label(
        RichText::new(text.to_uppercase())
            .size(10.5)
            .color(accent(ui).1.gamma_multiply(0.85))
            .extra_letter_spacing(1.2),
    );
    ui.add_space(2.0);
}

/// A filled accent button (▶ Play, Create).
pub fn primary_button(ui: &mut Ui, text: impl Into<String>) -> Response {
    let (fill, text_colour) = accent(ui);
    ui.add(
        egui::Button::new(RichText::new(text.into()).color(Color32::WHITE).strong())
            .fill(fill)
            .stroke(Stroke::new(1.0, text_colour.gamma_multiply(0.7))),
    )
}

/// A frameless icon button with a tooltip.
pub fn icon_button(ui: &mut Ui, icon: &str, tip: &str, enabled: bool) -> Response {
    ui.add_enabled(
        enabled,
        egui::Button::new(RichText::new(icon).size(16.0)).frame(false),
    )
    .on_hover_text(tip)
}

/// A centred icon, title and explanation for a panel with nothing to show.
pub fn empty_state(ui: &mut Ui, icon: &str, title: &str, body: &str) {
    ui.vertical_centered(|ui| {
        ui.add_space((ui.available_height() * 0.25).clamp(8.0, 80.0));
        ui.label(RichText::new(icon).size(32.0).color(weak(ui)));
        ui.add_space(6.0);
        ui.label(RichText::new(title).strong().size(14.0));
        ui.add_space(2.0);
        ui.label(RichText::new(body).color(weak(ui)));
    });
}

/// The unsaved-changes dot.
pub fn dirty_dot(ui: &mut Ui) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
    let colour = accent(ui).1;
    ui.painter().circle_filled(rect.center(), 3.5, colour);
    response.on_hover_text("Unsaved changes")
}

/// Read-only monospace text on the code background.
pub fn code_view(ui: &mut Ui, text: &str) {
    egui::Frame::new()
        .fill(ui.visuals().code_bg_color)
        .stroke(ui.visuals().widgets.noninteractive.bg_stroke)
        .corner_radius(ui.visuals().widgets.noninteractive.corner_radius)
        .inner_margin(8)
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(RichText::new(text).monospace().size(12.5));
        });
}

/// A label/value row in a two-column grid.
pub fn field_row(ui: &mut Ui, label: &str, value: impl FnOnce(&mut Ui)) {
    ui.label(RichText::new(label).color(weak(ui)));
    value(ui);
    ui.end_row();
}
