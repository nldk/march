//! Value inputs: text, number with unit, toggle switch.

use super::anim::{hover_t, lerp_color};
use super::focus_ring;
use crate::Theme;
use egui::{
    Color32, DragValue, Margin, Response, RichText, Sense, Shape, Stroke, StrokeKind, TextEdit, Ui,
    emath::Numeric, epaint::RectShape, vec2,
};

/// Single-line text input filling the available width.
pub fn text_input(ui: &mut Ui, text: &mut String, hint: &str) -> Response {
    ui.add(
        TextEdit::singleline(text)
            .hint_text(hint)
            .margin(Margin::symmetric(8, 4))
            .desired_width(ui.available_width()),
    )
}

/// Search field with a magnifier icon.
pub fn search_input(ui: &mut Ui, text: &mut String, hint: &str) -> Response {
    let theme = Theme::current(ui.ctx());
    let resp = ui.add(
        TextEdit::singleline(text)
            .hint_text(hint)
            .margin(Margin {
                left: 26,
                right: 8,
                top: 4,
                bottom: 4,
            })
            .desired_width(ui.available_width()),
    );
    ui.painter().text(
        resp.rect.left_center() + vec2(9.0, 0.0),
        egui::Align2::LEFT_CENTER,
        crate::icons::MAGNIFYING_GLASS,
        egui::FontId::proportional(13.0),
        theme.palette.text_faint,
    );
    resp
}

/// A number field with a unit after it (`70 days`, `15 %`). Drag to change,
/// click to type.
pub fn number_input<N: Numeric>(ui: &mut Ui, value: &mut N, unit: &str) -> Response {
    number_input_with(ui, DragValue::new(value), unit)
}

/// [`number_input`] with a configured [`DragValue`] (range, speed, decimals).
pub fn number_input_with(ui: &mut Ui, drag: DragValue<'_>, unit: &str) -> Response {
    let theme = Theme::current(ui.ctx());
    let p = &theme.palette;
    let bg = ui.painter().add(Shape::Noop);
    let row = ui.scope(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let w = &mut ui.visuals_mut().widgets;
        for v in [&mut w.inactive, &mut w.hovered, &mut w.active] {
            v.weak_bg_fill = Color32::TRANSPARENT;
            v.bg_fill = Color32::TRANSPARENT;
            v.bg_stroke = Stroke::NONE;
        }
        ui.horizontal(|ui| {
            ui.add_space(4.0);
            let r = ui.add(drag.min_size(vec2(40.0, 24.0)).max_decimals(3));
            if !unit.is_empty() {
                ui.label(RichText::new(unit).color(p.text_faint));
            }
            ui.add_space(6.0);
            r
        })
    });
    let frame_rect = row.response.rect;
    let inner = row.inner.inner;
    let t = hover_t(ui, inner.id.with("frame"), inner.hovered());
    let stroke = if inner.has_focus() || inner.dragged() {
        p.accent
    } else {
        lerp_color(p.border, p.border_strong, t)
    };
    ui.painter().set(
        bg,
        RectShape::new(
            frame_rect,
            theme.radius(),
            p.bg_input,
            Stroke::new(theme.metrics.border_width, stroke),
            StrokeKind::Inside,
        ),
    );
    inner
}

/// An animated on/off switch with a label to its right.
pub fn toggle_switch(ui: &mut Ui, on: &mut bool, label: &str) -> Response {
    let theme = Theme::current(ui.ctx());
    let p = &theme.palette;
    let size = vec2(32.0, 18.0);
    ui.horizontal(|ui| {
        let (rect, mut resp) = ui.allocate_exact_size(size, Sense::click());
        resp.widget_info(|| {
            egui::WidgetInfo::selected(egui::Role::Switch, ui.is_enabled(), *on, label)
        });
        if resp.clicked() {
            *on = !*on;
            resp.mark_changed();
        }
        let t = ui.ctx().animate_bool_with_time(resp.id, *on, 0.14);
        let hv = hover_t(ui, resp.id.with("h"), resp.hovered());
        let wartime = theme.kind == crate::ThemeKind::Wartime;
        let radius = if wartime {
            theme.radius_small()
        } else {
            egui::CornerRadius::same(255)
        };
        let track = lerp_color(p.bg_input, p.accent_fill, t);
        let border = lerp_color(lerp_color(p.border, p.border_strong, hv), p.accent, t);
        let painter = ui.painter();
        painter.rect(
            rect,
            radius,
            track,
            Stroke::new(1.0, border),
            StrokeKind::Inside,
        );
        let knob_w = rect.height() - 6.0;
        let x = egui::lerp(
            (rect.left() + 3.0 + knob_w / 2.0)..=(rect.right() - 3.0 - knob_w / 2.0),
            t,
        );
        let knob =
            egui::Rect::from_center_size(egui::pos2(x, rect.center().y), egui::Vec2::splat(knob_w));
        let knob_color = lerp_color(p.text_weak, p.accent_text, t);
        if wartime {
            painter.rect_filled(knob, theme.radius_small(), knob_color);
        } else {
            painter.circle_filled(knob.center(), knob_w / 2.0, knob_color);
        }
        focus_ring(ui, &resp, rect, radius);
        if !label.is_empty() {
            let l = ui.add(egui::Label::new(label).sense(Sense::click()));
            if l.clicked() {
                *on = !*on;
                resp.mark_changed();
            }
        }
        resp
    })
    .inner
}
