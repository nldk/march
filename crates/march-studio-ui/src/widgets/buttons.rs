//! Buttons: primary, secondary, ghost, danger, icon and toggle buttons.

use super::anim::{hover_t, lerp_color};
use super::focus_ring;
use crate::Theme;
use egui::{
    Color32, CornerRadius, FontId, Response, Sense, Stroke, StrokeKind, Ui, Vec2, WidgetInfo, pos2,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonKind {
    /// The one main action of a panel (▶ Play, Save).
    Primary,
    /// Ordinary actions.
    Secondary,
    /// Low-emphasis actions in toolbars and rows.
    Ghost,
    /// Destructive actions (Delete).
    Danger,
}

struct Colors {
    fill: Color32,
    stroke: Color32,
    text: Color32,
}

fn colors(theme: &Theme, kind: ButtonKind, hover: f32, pressed: bool) -> Colors {
    let p = &theme.palette;
    let mut c = match kind {
        ButtonKind::Primary => Colors {
            fill: lerp_color(p.accent_fill, p.accent_fill_hover, hover),
            stroke: if theme.kind == crate::ThemeKind::Wartime {
                p.accent
            } else {
                Color32::TRANSPARENT
            },
            text: p.accent_text,
        },
        ButtonKind::Secondary => Colors {
            fill: lerp_color(p.bg_surface, p.bg_raised, hover),
            stroke: lerp_color(p.border, p.border_strong, hover),
            text: p.text,
        },
        ButtonKind::Ghost => Colors {
            fill: lerp_color(Color32::TRANSPARENT, p.bg_raised, hover),
            stroke: Color32::TRANSPARENT,
            text: lerp_color(p.text_weak, p.text, hover),
        },
        ButtonKind::Danger => Colors {
            fill: lerp_color(
                p.error.gamma_multiply(0.16),
                p.error.gamma_multiply(0.30),
                hover,
            ),
            stroke: p.error.gamma_multiply(0.7),
            text: lerp_color(p.error, p.text, hover * 0.5),
        },
    };
    if pressed {
        c.fill = lerp_color(c.fill, Color32::BLACK, 0.18);
    }
    c
}

/// A themed button with optional leading icon. `text` may be empty for an
/// icon-only button.
pub fn button(ui: &mut Ui, kind: ButtonKind, icon: Option<&str>, text: &str) -> Response {
    let theme = Theme::current(ui.ctx());
    let pad = theme.metrics.button_padding;
    let font = if kind == ButtonKind::Primary {
        theme.strong_font(theme.metrics.body_size)
    } else {
        theme.body_font(theme.metrics.body_size)
    };
    let painter = ui.painter();
    let icon_galley = icon.map(|i| {
        painter.layout_no_wrap(
            i.to_owned(),
            FontId::new(15.0, font.family.clone()),
            Color32::WHITE,
        )
    });
    let text_galley =
        (!text.is_empty()).then(|| painter.layout_no_wrap(text.to_owned(), font, Color32::WHITE));
    let gap = if icon_galley.is_some() && text_galley.is_some() {
        6.0
    } else {
        0.0
    };
    let content_w = icon_galley.as_ref().map_or(0.0, |g| g.size().x)
        + gap
        + text_galley.as_ref().map_or(0.0, |g| g.size().x);
    let h = ui.spacing().interact_size.y.max(26.0);
    let w = if text_galley.is_none() {
        h
    } else {
        content_w + pad.x * 2.0
    };
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, h), Sense::click());
    resp.widget_info(|| {
        WidgetInfo::labeled(
            egui::Role::Button,
            ui.is_enabled(),
            if text.is_empty() {
                icon.unwrap_or("")
            } else {
                text
            },
        )
    });
    if ui.is_rect_visible(rect) {
        let t = hover_t(ui, resp.id, resp.hovered());
        let c = colors(&theme, kind, t, resp.is_pointer_button_down_on());
        let radius = theme.radius();
        let painter = ui.painter();
        painter.rect(
            rect,
            radius,
            c.fill,
            Stroke::new(theme.metrics.border_width, c.stroke),
            StrokeKind::Inside,
        );
        if kind == ButtonKind::Primary && theme.kind == crate::ThemeKind::Wartime {
            // A faint highlight along the top edge, like the game's buttons.
            painter.line_segment(
                [
                    pos2(rect.left() + 2.0, rect.top() + 1.5),
                    pos2(rect.right() - 2.0, rect.top() + 1.5),
                ],
                Stroke::new(1.0, Color32::from_white_alpha(28)),
            );
        }
        let mut x = rect.center().x - content_w / 2.0;
        if let Some(g) = icon_galley {
            let pos = pos2(x, rect.center().y - g.size().y / 2.0);
            x += g.size().x + gap;
            painter.galley(pos, g, c.text);
        }
        if let Some(g) = text_galley {
            painter.galley(pos2(x, rect.center().y - g.size().y / 2.0), g, c.text);
        }
        focus_ring(ui, &resp, rect, radius);
    }
    resp
}

pub fn primary_button(ui: &mut Ui, icon: Option<&str>, text: &str) -> Response {
    button(ui, ButtonKind::Primary, icon, text)
}

pub fn secondary_button(ui: &mut Ui, icon: Option<&str>, text: &str) -> Response {
    button(ui, ButtonKind::Secondary, icon, text)
}

pub fn ghost_button(ui: &mut Ui, icon: Option<&str>, text: &str) -> Response {
    button(ui, ButtonKind::Ghost, icon, text)
}

pub fn danger_button(ui: &mut Ui, icon: Option<&str>, text: &str) -> Response {
    button(ui, ButtonKind::Danger, icon, text)
}

/// Square icon-only button with a tooltip.
pub fn icon_button(ui: &mut Ui, icon: &str, tooltip: &str) -> Response {
    let resp = button(ui, ButtonKind::Ghost, Some(icon), "");
    // Named by what it does (screen readers, tests), not by its glyph.
    let enabled = ui.is_enabled();
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, tooltip));
    resp.on_hover_text(tooltip)
}

/// Icon button that stays highlighted while `on`; flips `on` when clicked.
pub fn toggle_icon_button(ui: &mut Ui, icon: &str, on: &mut bool, tooltip: &str) -> Response {
    let theme = Theme::current(ui.ctx());
    let h = ui.spacing().interact_size.y.max(26.0);
    let (rect, mut resp) = ui.allocate_exact_size(Vec2::splat(h), Sense::click());
    resp.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::Button, ui.is_enabled(), *on, tooltip)
    });
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let p = &theme.palette;
    let t = hover_t(ui, resp.id, resp.hovered());
    let s = super::anim::select_t(ui, resp.id, *on);
    let fill = lerp_color(
        lerp_color(Color32::TRANSPARENT, p.bg_raised, t),
        p.accent_soft,
        s,
    );
    let stroke = lerp_color(Color32::TRANSPARENT, p.accent.gamma_multiply(0.6), s);
    let painter = ui.painter();
    painter.rect(
        rect,
        theme.radius(),
        fill,
        Stroke::new(1.0, stroke),
        StrokeKind::Inside,
    );
    let color = lerp_color(lerp_color(p.text_weak, p.text, t), p.accent, s);
    painter.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        icon,
        FontId::new(15.0, egui::FontFamily::Proportional),
        color,
    );
    focus_ring(ui, &resp, rect, theme.radius());
    resp.on_hover_text(tooltip)
}

/// A row of mutually exclusive options (theme picker, AND/OR).
pub fn segmented<T: PartialEq + Clone>(
    ui: &mut Ui,
    value: &mut T,
    options: &[(T, &str)],
) -> Response {
    let theme = Theme::current(ui.ctx());
    let p = &theme.palette;
    let font = theme.body_font(theme.metrics.body_size - 0.5);
    let galleys: Vec<_> = options
        .iter()
        .map(|(_, label)| {
            ui.painter()
                .layout_no_wrap((*label).to_owned(), font.clone(), Color32::WHITE)
        })
        .collect();
    let pad = 12.0;
    let h = ui.spacing().interact_size.y.max(26.0);
    let w: f32 = galleys.iter().map(|g| g.size().x + pad * 2.0).sum::<f32>() + 4.0;
    let (rect, mut resp) = ui.allocate_exact_size(Vec2::new(w, h), Sense::hover());
    let painter = ui.painter().clone();
    painter.rect(
        rect,
        theme.radius(),
        p.bg_input,
        Stroke::new(theme.metrics.border_width, p.border),
        StrokeKind::Inside,
    );
    let mut x = rect.left() + 2.0;
    let inner_r = CornerRadius::same(theme.metrics.radius.saturating_sub(1));
    for (i, ((opt, label), g)) in options.iter().zip(galleys).enumerate() {
        let seg = egui::Rect::from_min_size(
            pos2(x, rect.top() + 2.0),
            Vec2::new(g.size().x + pad * 2.0, h - 4.0),
        );
        x += seg.width();
        let r = ui.interact(seg, resp.id.with(i), Sense::click());
        if r.clicked() && *value != *opt {
            *value = opt.clone();
            resp.mark_changed();
        }
        let selected = *value == *opt;
        r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, selected, *label));
        let s = super::anim::select_t(ui, r.id, selected);
        let hv = hover_t(ui, r.id, r.hovered());
        if s > 0.0 {
            painter.rect(
                seg,
                inner_r,
                lerp_color(Color32::TRANSPARENT, p.accent_soft, s),
                Stroke::new(
                    1.0,
                    lerp_color(Color32::TRANSPARENT, p.accent.gamma_multiply(0.5), s),
                ),
                StrokeKind::Inside,
            );
        }
        let color = lerp_color(lerp_color(p.text_weak, p.text, hv), p.accent, s);
        painter.galley(seg.center() - g.size() / 2.0, g, color);
    }
    resp
}
