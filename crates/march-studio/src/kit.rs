//! Small drawing helpers the shell's panels share. Colours come from the
//! active theme's visuals, so they follow whichever theme is applied.

use egui::{Color32, Response, RichText, Sense, Stroke, Ui, Vec2};

/// The theme's accent: (fill, text-coloured accent). Themes set the text
/// accent as the hyperlink colour.
pub fn accent(ui: &Ui) -> (Color32, Color32) {
    let v = ui.visuals();
    (v.selection.bg_fill, v.hyperlink_color)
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
    let resp = ui.add_enabled(
        enabled,
        egui::Button::new(RichText::new(icon).size(16.0)).frame(false),
    );
    // Named by what it does (screen readers, tests), not by its glyph.
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, tip));
    resp.on_hover_text(tip)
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

/// Read-only MARCH code, highlighted, on the code background (scrolls
/// sideways instead of wrapping).
pub fn code_view(ui: &mut Ui, text: &str) {
    egui::Frame::new()
        .fill(ui.visuals().code_bg_color)
        .stroke(ui.visuals().widgets.noninteractive.bg_stroke)
        .corner_radius(ui.visuals().widgets.noninteractive.corner_radius)
        .inner_margin(8)
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            let job = crate::panels::scene::highlight(ui, text, &[]);
            egui::ScrollArea::horizontal()
                .id_salt("code-view")
                .show(ui, |ui| {
                    ui.add(egui::Label::new(job).extend());
                });
        });
}

/// One full-width row of a tree or list: hover and selection backgrounds,
/// an accent bar on the selected row, icon, text, optional trailing badge
/// and unsaved dot. Click and double-click on the returned response.
pub fn list_row(
    ui: &mut Ui,
    indent: f32,
    selected: bool,
    icon: &str,
    text: &str,
    badge: Option<&str>,
    dirty: bool,
) -> Response {
    let height = 24.0;
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, height), Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::TreeItem, true, selected, text));
    if !ui.is_rect_visible(rect) {
        return response;
    }
    let v = ui.visuals();
    let (fill, accent_text) = accent(ui);
    let radius = v.widgets.inactive.corner_radius;
    let painter = ui.painter();
    if selected {
        painter.rect_filled(rect, radius, fill.gamma_multiply(0.35));
        let bar = egui::Rect::from_min_size(rect.min, Vec2::new(2.0, rect.height()));
        painter.rect_filled(bar, 0.0, accent_text);
    } else if response.hovered() {
        painter.rect_filled(rect, radius, v.widgets.hovered.weak_bg_fill);
    }
    let text_colour = if selected {
        v.strong_text_color()
    } else {
        v.text_color()
    };
    let mut x = rect.left() + 8.0 + indent;
    let y = rect.center().y;
    let icon_colour = if selected { accent_text } else { weak(ui) };
    painter.text(
        egui::pos2(x, y),
        egui::Align2::LEFT_CENTER,
        icon,
        egui::FontId::proportional(14.0),
        icon_colour,
    );
    x += 20.0;
    let mut right = rect.right() - 8.0;
    if dirty {
        painter.circle_filled(egui::pos2(right - 3.0, y), 3.5, accent_text);
        right -= 12.0;
    }
    if let Some(badge) = badge {
        let galley =
            painter.layout_no_wrap(badge.to_owned(), egui::FontId::proportional(11.0), weak(ui));
        let w = galley.size().x + 10.0;
        let badge_rect =
            egui::Rect::from_center_size(egui::pos2(right - w / 2.0, y), Vec2::new(w, 16.0));
        painter.rect_filled(badge_rect, 8.0, v.widgets.inactive.weak_bg_fill);
        painter.galley(badge_rect.center() - galley.size() / 2.0, galley, weak(ui));
        right -= w + 6.0;
    }
    // One line, cut with "…" when the panel is narrow (the full text on
    // hover): a wrapped second line would not fit the row's height.
    let mut job = egui::text::LayoutJob::simple_singleline(
        text.to_owned(),
        egui::FontId::proportional(13.5),
        text_colour,
    );
    job.wrap = egui::text::TextWrapping::truncate_at_width((right - x).max(10.0));
    let galley = painter.layout_job(job);
    let elided = galley.elided;
    let clip =
        egui::Rect::from_min_max(egui::pos2(x, rect.top()), egui::pos2(right, rect.bottom()));
    painter.with_clip_rect(clip).galley(
        egui::pos2(x, y - galley.size().y / 2.0),
        galley,
        text_colour,
    );
    if elided {
        return response.on_hover_text(text);
    }
    response
}

/// A label/value row in a two-column grid.
pub fn field_row(ui: &mut Ui, label: &str, value: impl FnOnce(&mut Ui)) {
    ui.label(RichText::new(label).color(weak(ui)));
    value(ui);
    ui.end_row();
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable;

    const LONG: &str = "Decisions in game categories";

    fn rows(width: f32) -> Harness<'static> {
        let mut h = Harness::builder()
            .with_size(egui::vec2(width, 80.0))
            .build_ui(|ui| {
                list_row(ui, 0.0, false, "*", LONG, Some("0"), false);
                list_row(ui, 0.0, false, "*", "Next", None, false);
            });
        h.run();
        h
    }

    /// A row narrower than its text stays one line tall: the text is cut
    /// with "…" and shown whole on hover.
    #[test]
    fn narrow_row_truncates_with_tooltip() {
        let mut h = rows(170.0);
        let row = h.get_by_label(LONG).rect();
        assert_eq!(row.height(), 24.0);
        assert!(h.get_by_label("Next").rect().top() >= row.bottom());
        assert_eq!(h.query_all_by_label(LONG).count(), 1);
        h.get_by_label(LONG).hover();
        h.run_steps(30);
        assert!(
            h.query_all_by_label(LONG).count() >= 2,
            "the full text in a tooltip"
        );
        // Wide enough: no tooltip.
        let mut h = rows(400.0);
        h.get_by_label(LONG).hover();
        h.run_steps(30);
        assert_eq!(h.query_all_by_label(LONG).count(), 1);
    }
}
