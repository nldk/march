//! Small side-panel widgets. Colours come from the active egui style (which
//! the Studio theme sets), so both themes work without knowing them here.

use egui::{
    Color32, CornerRadius, FontId, Response, RichText, Role, Sense, Stroke, StrokeKind, TextStyle,
    Ui, Vec2, WidgetInfo,
};

pub fn accent(ui: &Ui) -> Color32 {
    ui.visuals().selection.stroke.color
}

pub fn weak(ui: &Ui) -> Color32 {
    ui.visuals().weak_text_color()
}

/// `color` with alpha `a` (0–255), premultiplied.
pub fn alpha(color: Color32, a: u8) -> Color32 {
    let [r, g, b, _] = color.to_srgba_unmultiplied();
    Color32::from_rgba_unmultiplied(r, g, b, a)
}

/// A card: a framed group with a small caps header and an optional icon.
pub fn section<R>(ui: &mut Ui, icon: &str, title: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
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

/// A small frameless icon button whose accessible name is `label` (shown
/// as its tooltip).
pub fn icon_button(ui: &mut Ui, glyph: &str, label: &str, enabled: bool) -> Response {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(22.0), sense);
    let label = label.to_owned();
    response.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, &label));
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

/// An animated on/off switch. Returns the response; `on` flips on click.
pub fn toggle(ui: &mut Ui, on: &mut bool, label: &str) -> Response {
    let size = Vec2::new(32.0, 18.0);
    let (rect, mut response) = ui.allocate_exact_size(size, Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    let label = label.to_owned();
    let state = *on;
    response.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, state, &label));
    if ui.is_rect_visible(rect) {
        let t = ui.ctx().animate_bool_responsive(response.id, *on);
        let visuals = ui.style().interact_selectable(&response, *on);
        let off = ui.visuals().widgets.inactive.bg_fill;
        let fill = lerp_color(off, accent(ui), t);
        let radius = rect.height() / 2.0;
        let stroke = if *on {
            visuals.bg_stroke
        } else {
            Stroke::new(1.0, alpha(ui.visuals().text_color(), 70))
        };
        ui.painter().rect(
            rect,
            CornerRadius::same(radius as u8),
            fill,
            stroke,
            StrokeKind::Inside,
        );
        let x = egui::lerp(rect.left() + radius..=rect.right() - radius, t);
        ui.painter().circle(
            egui::pos2(x, rect.center().y),
            radius - 3.0,
            ui.visuals().widgets.active.fg_stroke.color,
            Stroke::NONE,
        );
    }
    response
}

pub fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let (a, b) = (a.to_array(), b.to_array());
    let m = |i: usize| (a[i] as f32 + (b[i] as f32 - a[i] as f32) * t).round() as u8;
    Color32::from_rgba_premultiplied(m(0), m(1), m(2), m(3))
}

/// A row of mutually exclusive choices; returns the clicked index.
pub fn segmented(ui: &mut Ui, choices: &[&str], selected: usize) -> Option<usize> {
    let mut clicked = None;
    let visuals = ui.visuals().clone();
    egui::Frame::new()
        .fill(visuals.extreme_bg_color)
        .corner_radius(visuals.widgets.inactive.corner_radius)
        .inner_margin(egui::Margin::same(2))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            ui.horizontal(|ui| {
                let w = (ui.available_width() - 2.0 * (choices.len() as f32 - 1.0))
                    / choices.len() as f32;
                for (i, c) in choices.iter().enumerate() {
                    let on = i == selected;
                    let text = RichText::new(*c).size(12.5);
                    let text = if on {
                        text.color(visuals.strong_text_color())
                    } else {
                        text
                    };
                    let b = egui::Button::selectable(on, text).min_size(Vec2::new(w, 24.0));
                    if ui.add(b).clicked() && !on {
                        clicked = Some(i);
                    }
                }
            });
        });
    clicked
}

/// A muted hint line.
pub fn hint(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).color(weak(ui)).size(12.0));
}

/// A read-only MARCH code box (monospace, framed).
pub fn code_box(ui: &mut Ui, code: &str) {
    let visuals = ui.visuals().clone();
    egui::Frame::new()
        .fill(visuals.extreme_bg_color)
        .corner_radius(visuals.widgets.inactive.corner_radius)
        .inner_margin(egui::Margin::symmetric(8, 6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let text = if code.trim().is_empty() {
                RichText::new("(empty)").italics().color(weak(ui))
            } else {
                RichText::new(code.trim()).font(FontId::monospace(12.5))
            };
            ui.label(text);
        });
}

/// The heading font of the theme at `size`.
pub fn heading_font(ui: &Ui, size: f32) -> FontId {
    let family = ui
        .style()
        .text_styles
        .get(&TextStyle::Heading)
        .map_or(egui::FontFamily::Proportional, |f| f.family.clone());
    FontId::new(size, family)
}

/// A selectable list row: a muted number, then the text, left aligned.
pub fn list_row(ui: &mut Ui, selected: bool, number: &str, text: &str, width: f32) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 26.0), Sense::click());
    let label = text.to_owned();
    response.widget_info(|| WidgetInfo::selected(Role::ListItem, true, selected, &label));
    let visuals = ui.visuals();
    let hover = ui
        .ctx()
        .animate_bool_responsive(response.id, response.hovered());
    let fill = if selected {
        visuals.selection.bg_fill
    } else {
        alpha(visuals.widgets.hovered.weak_bg_fill, (255.0 * hover) as u8)
    };
    ui.painter()
        .rect_filled(rect, visuals.widgets.inactive.corner_radius, fill);
    if selected {
        let bar = egui::Rect::from_min_size(rect.min, Vec2::new(3.0, rect.height()));
        ui.painter()
            .rect_filled(bar, visuals.widgets.inactive.corner_radius, accent(ui));
    }
    let painter = ui.painter_at(rect);
    painter.text(
        rect.left_center() + Vec2::new(10.0, 0.0),
        egui::Align2::LEFT_CENTER,
        number,
        FontId::monospace(12.0),
        weak(ui),
    );
    let color = if selected {
        visuals.strong_text_color()
    } else {
        visuals.text_color()
    };
    painter.text(
        rect.left_center() + Vec2::new(28.0, 0.0),
        egui::Align2::LEFT_CENTER,
        text,
        FontId::proportional(13.5),
        color,
    );
    response
}
