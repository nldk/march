//! The editor's own pieces, drawn from the Studio theme so both themes
//! work: field rows with the "changed" dot, game value and reset button,
//! chips marked game / added / removed, the info box, tabs.

use egui::{
    Align, Align2, Color32, CornerRadius, FontId, Layout, Rect, Response, RichText, Sense, Stroke,
    StrokeKind, Ui, Vec2, WidgetInfo, pos2, vec2,
};
use march_studio_ui::{Theme, icons as icon};

/// The "you changed this" marker.
pub const GOLD: Color32 = Color32::from_rgb(0xe0, 0xb0, 0x40);

/// Width of the label column.
pub const LABEL_W: f32 = 170.0;
pub const ROW_H: f32 = 32.0;

pub fn theme(ui: &Ui) -> std::sync::Arc<Theme> {
    Theme::current(ui.ctx())
}

/// A small gold dot at `center`.
pub fn dot(ui: &Ui, center: egui::Pos2) {
    ui.painter().circle_filled(center, 3.5, GOLD);
}

/// What a field row asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RowOut {
    pub reset: bool,
    /// The label was clicked: show the change in the code.
    pub show_code: bool,
}

/// One field: `[•] Label   value…   game 45%  ↺ Reset to game`.
/// `changed`: the mod changes it (dot, game value and reset shown);
/// `code`: the MARCH line that does (hover text of the label).
pub fn field_row(
    ui: &mut Ui,
    label: &str,
    changed: bool,
    game: &str,
    code: Option<&str>,
    lead: Option<&egui::TextureHandle>,
    add: impl FnOnce(&mut Ui),
) -> RowOut {
    let t = theme(ui);
    let p = &t.palette;
    let mut out = RowOut::default();
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(width, ROW_H), Sense::hover());
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(rect)
            .layout(Layout::left_to_right(Align::Center)),
    );
    let ui2 = &mut child;
    // Label column.
    let (lrect, lresp) = ui2.allocate_exact_size(vec2(LABEL_W, ROW_H), Sense::click());
    let name = label.to_owned();
    lresp.widget_info(|| WidgetInfo::labeled(egui::Role::Label, true, &name));
    let mut x = lrect.left() + 2.0;
    if changed {
        dot(ui2, pos2(x + 3.5, lrect.center().y));
        x += 13.0;
    }
    if let Some(tex) = lead {
        let r = Rect::from_min_size(pos2(x, lrect.center().y - 6.0), vec2(18.0, 12.0));
        egui::Image::new(tex)
            .corner_radius(CornerRadius::same(2))
            .paint_at(ui2, r);
        x += 25.0;
    }
    let hovered = lresp.hovered() && code.is_some();
    ui2.painter().text(
        pos2(x, lrect.center().y),
        Align2::LEFT_CENTER,
        label,
        t.body_font(t.metrics.body_size),
        if hovered { p.accent } else { p.text },
    );
    if let Some(code) = code {
        let code = code.to_owned();
        let lresp = lresp.on_hover_ui(|ui| {
            ui.label(RichText::new(code).monospace().size(12.0));
            ui.label(
                RichText::new("Click to show it in the code")
                    .size(11.5)
                    .weak(),
            );
        });
        if lresp.clicked() {
            out.show_code = true;
        }
    }
    // Value, then the game value and reset at the right.
    let right_w = if changed { 250.0 } else { 0.0 };
    let value_w = (ui2.available_width() - right_w).max(80.0);
    ui2.allocate_ui_with_layout(
        vec2(value_w, ROW_H),
        Layout::left_to_right(Align::Center),
        |ui| {
            ui.set_min_width(value_w);
            add(ui)
        },
    );
    if changed {
        ui2.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if reset_button_for(ui, label).clicked() {
                out.reset = true;
            }
            ui.add_space(6.0);
            if !game.is_empty() {
                ui.add(
                    egui::Label::new(RichText::new(format!("game: {game}")).color(p.text_faint))
                        .truncate(),
                );
            }
        });
    }
    // Row separator, as in the game's lists.
    ui.painter().hline(
        rect.x_range(),
        rect.bottom() - 0.5,
        Stroke::new(1.0, p.border.gamma_multiply(0.5)),
    );
    out
}

/// `↺ Reset to game`, a small outlined accent button.
pub fn reset_button(ui: &mut Ui) -> Response {
    small_button(
        ui,
        &format!("{}  Reset to game", icon::ARROW_COUNTER_CLOCKWISE),
    )
}

/// `↺ Reset to game` for one field: its accessible name says which
/// ("Reset stability to game").
pub fn reset_button_for(ui: &mut Ui, field: &str) -> Response {
    let r = reset_button(ui);
    let name = format!("Reset {} to game", field.to_lowercase());
    r.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, &name));
    r
}

/// A compact outlined button in the accent colour.
pub fn small_button(ui: &mut Ui, text: &str) -> Response {
    let t = theme(ui);
    let p = &t.palette;
    let font = t.body_font(12.0);
    let g = ui.painter().layout_no_wrap(text.to_owned(), font, p.accent);
    let size = vec2(g.size().x + 16.0, 22.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let name = text.to_owned();
    resp.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, &name));
    let h = ui.ctx().animate_bool_responsive(resp.id, resp.hovered());
    ui.painter().rect(
        rect,
        t.radius_small(),
        march_studio_ui::widgets::anim::lerp_color(p.bg_surface, p.bg_raised, h),
        Stroke::new(1.0, p.accent.gamma_multiply(0.6 + 0.4 * h)),
        StrokeKind::Inside,
    );
    ui.painter()
        .galley(rect.center() - g.size() / 2.0, g, p.accent);
    resp
}

/// How a chip reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    /// The game's, kept.
    Game,
    /// Added by the mod (dot, ×).
    Added,
    /// The game's, removed by the mod (dot, struck through, ↺).
    Removed,
}

/// What a chip asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChipOut {
    None,
    /// × (take it out) or ↺ (put it back).
    Toggle,
}

/// A chip `text` sized from its text (wraps in `horizontal_wrapped`), with
/// an optional leading texture (a flag), its mark, and × / ↺. The text is
/// its accessible label; the button is "Remove …" / "Restore …".
pub fn chip(
    ui: &mut Ui,
    text: &str,
    mark: Mark,
    lead: Option<&egui::TextureHandle>,
    tip: &mut dyn FnMut(&mut Ui),
) -> ChipOut {
    let t = theme(ui);
    let p = &t.palette;
    let font = t.body_font(12.5);
    let ink = match mark {
        Mark::Removed => p.text_faint,
        _ => p.text,
    };
    let g = ui.painter().layout_no_wrap(text.to_owned(), font, ink);
    let pad = 9.0;
    let dot_w = if mark == Mark::Game { 0.0 } else { 11.0 };
    let lead_w = if lead.is_some() { 23.0 } else { 0.0 };
    let x_w = 18.0;
    let h = 24.0;
    let max_w = ui.available_width().max(60.0);
    let w = (pad * 2.0 + dot_w + lead_w + g.size().x + x_w).min(max_w);
    let (rect, resp) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
    let label = text.to_owned();
    resp.widget_info(|| WidgetInfo::labeled(egui::Role::Label, true, &label));
    let xr = Rect::from_center_size(
        pos2(rect.right() - pad / 2.0 - 7.0, rect.center().y),
        Vec2::splat(18.0),
    );
    let x = ui.interact(xr, resp.id.with("x"), Sense::click());
    let (glyph, verb) = match mark {
        Mark::Removed => (icon::ARROW_COUNTER_CLOCKWISE, "Restore"),
        _ => (icon::X, "Remove"),
    };
    let xname = format!("{verb} {text}");
    let xname2 = xname.clone();
    x.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, &xname2));
    let hover = ui
        .ctx()
        .animate_bool_responsive(resp.id, resp.hovered() || x.hovered());
    let radius = CornerRadius::same((h / 2.0) as u8);
    let stroke = match mark {
        Mark::Game => march_studio_ui::widgets::anim::lerp_color(p.border_strong, p.accent, hover),
        _ => march_studio_ui::widgets::anim::lerp_color(GOLD.gamma_multiply(0.55), GOLD, hover),
    };
    let fill = match mark {
        Mark::Removed => p.bg_input,
        _ => p.bg_surface,
    };
    ui.painter().rect(
        rect,
        radius,
        fill,
        Stroke::new(1.0, stroke),
        StrokeKind::Inside,
    );
    let mut at = rect.left() + pad;
    if mark != Mark::Game {
        dot(ui, pos2(at + 3.5, rect.center().y));
        at += dot_w;
    }
    if let Some(tex) = lead {
        let r = Rect::from_min_size(pos2(at, rect.center().y - 6.0), vec2(18.0, 12.0));
        egui::Image::new(tex)
            .corner_radius(CornerRadius::same(2))
            .paint_at(ui, r);
        at += lead_w;
    }
    let text_w = (xr.left() - at - 2.0).max(0.0);
    let clip = Rect::from_min_max(pos2(at, rect.top()), pos2(at + text_w, rect.bottom()));
    let gpos = pos2(at, rect.center().y - g.size().y / 2.0);
    let gw = g.size().x.min(text_w);
    ui.painter().with_clip_rect(clip).galley(gpos, g, ink);
    if mark == Mark::Removed {
        ui.painter().hline(
            at..=at + gw,
            rect.center().y + 0.5,
            Stroke::new(1.0, p.text_faint),
        );
    }
    let xt = ui.ctx().animate_bool_responsive(x.id, x.hovered());
    if xt > 0.0 {
        let c = if mark == Mark::Removed {
            p.accent
        } else {
            p.error
        };
        ui.painter()
            .circle_filled(xr.center(), 8.0, c.gamma_multiply(0.85 * xt));
    }
    ui.painter().text(
        xr.center(),
        Align2::CENTER_CENTER,
        glyph,
        FontId::proportional(11.0),
        march_studio_ui::widgets::anim::lerp_color(p.text_weak, Color32::WHITE, xt),
    );
    let clicked = x.clicked();
    x.on_hover_text(xname);
    resp.on_hover_ui(|ui| tip(ui));
    if clicked {
        ChipOut::Toggle
    } else {
        ChipOut::None
    }
}

/// A dashed "+ add" chip; returns its response (a popup's anchor).
pub fn add_chip(ui: &mut Ui, text: &str) -> Response {
    let t = theme(ui);
    let p = &t.palette;
    let font = t.body_font(12.5);
    let label = format!("{}  {text}", icon::PLUS);
    let g = ui.painter().layout_no_wrap(label.clone(), font, p.accent);
    let (rect, resp) = ui.allocate_exact_size(vec2(g.size().x + 18.0, 24.0), Sense::click());
    resp.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, &label));
    let h = ui.ctx().animate_bool_responsive(resp.id, resp.hovered());
    let stroke = Stroke::new(1.0, p.accent.gamma_multiply(0.45 + 0.55 * h));
    let radius = CornerRadius::same(12);
    if h > 0.0 {
        ui.painter()
            .rect_filled(rect, radius, p.accent_soft.gamma_multiply(h));
    }
    ui.painter()
        .rect_stroke(rect, radius, stroke, StrokeKind::Inside);
    ui.painter()
        .galley(rect.center() - g.size() / 2.0, g, p.accent);
    resp
}

/// The info box of a carry-forward note; returns whether its button was
/// clicked.
pub fn info_box(ui: &mut Ui, text: &str, button: &str) -> bool {
    let t = theme(ui);
    let p = &t.palette;
    let mut clicked = false;
    egui::Frame::new()
        .fill(p.warning.gamma_multiply(0.08))
        .stroke(Stroke::new(1.0, p.warning.gamma_multiply(0.6)))
        .corner_radius(t.radius_small())
        .inner_margin(egui::Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(icon::INFO).color(p.warning).size(15.0));
                ui.label(RichText::new(text).color(p.text));
                clicked = small_button(ui, button).clicked();
            });
        });
    clicked
}

/// A caps section caption, as in the mockup (`RESEARCH AT START`).
pub fn caption(ui: &mut Ui, text: &str) {
    let t = theme(ui);
    ui.add_space(8.0);
    ui.label(
        RichText::new(text.to_uppercase())
            .color(t.palette.accent)
            .size(10.5)
            .extra_letter_spacing(1.2),
    );
    ui.add_space(4.0);
}

/// A weak hint line.
pub fn hint(ui: &mut Ui, text: &str) {
    let t = theme(ui);
    ui.add(egui::Label::new(RichText::new(text).color(t.palette.text_weak).size(12.0)).wrap());
}

/// A header pill (`📅 1936.1.1 ▾`); returns its response.
pub fn pill(ui: &mut Ui, text: &str, name: &str) -> Response {
    let t = theme(ui);
    let p = &t.palette;
    let font = t.body_font(13.0);
    let label = format!("{text}  {}", icon::CARET_DOWN);
    let g = ui.painter().layout_no_wrap(label, font, p.text);
    let (rect, resp) = ui.allocate_exact_size(vec2(g.size().x + 20.0, 28.0), Sense::click());
    let name = name.to_owned();
    resp.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, &name));
    let h = ui.ctx().animate_bool_responsive(resp.id, resp.hovered());
    ui.painter().rect(
        rect,
        t.radius_small(),
        march_studio_ui::widgets::anim::lerp_color(p.bg_surface, p.bg_raised, h),
        Stroke::new(
            1.0,
            march_studio_ui::widgets::anim::lerp_color(p.border, p.accent, h),
        ),
        StrokeKind::Inside,
    );
    ui.painter()
        .galley(rect.center() - g.size() / 2.0, g, p.text);
    resp
}

/// The tab strip; returns the tab clicked. `marks[i]`: the tab holds
/// changes (gold dot).
pub fn tabs(ui: &mut Ui, labels: &[&str], current: usize, marks: &[bool]) -> Option<usize> {
    let t = theme(ui);
    let p = &t.palette;
    let mut clicked = None;
    let font = t.body_font(13.5);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 3.0;
        for (i, label) in labels.iter().enumerate() {
            let on = i == current;
            let ink = if on { p.accent } else { p.text_weak };
            let g = ui
                .painter()
                .layout_no_wrap((*label).to_owned(), font.clone(), ink);
            let extra = if marks.get(i) == Some(&true) {
                12.0
            } else {
                0.0
            };
            let (rect, resp) =
                ui.allocate_exact_size(vec2(g.size().x + 26.0 + extra, 32.0), Sense::click());
            let name = (*label).to_owned();
            resp.widget_info(|| WidgetInfo::selected(egui::Role::Button, true, on, &name));
            let h = ui.ctx().animate_bool_responsive(resp.id, resp.hovered());
            let fill = if on {
                p.bg_raised
            } else {
                march_studio_ui::widgets::anim::lerp_color(p.bg_panel, p.bg_surface, h)
            };
            let r = t.metrics.radius_small;
            let radius = CornerRadius {
                nw: r,
                ne: r,
                sw: 0,
                se: 0,
            };
            ui.painter().rect(
                rect,
                radius,
                fill,
                Stroke::new(
                    1.0,
                    if on {
                        p.accent.gamma_multiply(0.8)
                    } else {
                        p.border
                    },
                ),
                StrokeKind::Inside,
            );
            if on {
                // Open into the panel below.
                ui.painter().hline(
                    rect.x_range().shrink(1.0),
                    rect.bottom() - 0.5,
                    Stroke::new(2.0, p.bg_raised),
                );
            }
            ui.painter().galley(
                pos2(rect.left() + 13.0, rect.center().y - g.size().y / 2.0),
                g,
                ink,
            );
            if extra > 0.0 {
                dot(ui, pos2(rect.right() - 12.0, rect.center().y));
            }
            if resp.clicked() {
                clicked = Some(i);
            }
        }
    });
    clicked
}

/// A frameless panel under the tabs.
pub fn panel<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let t = theme(ui);
    let p = &t.palette;
    let r = t.metrics.radius_small;
    egui::Frame::new()
        .fill(p.bg_raised.gamma_multiply(0.55))
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(CornerRadius {
            nw: 0,
            ne: r,
            sw: r,
            se: r,
        })
        .inner_margin(egui::Margin::symmetric(16, 12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}
