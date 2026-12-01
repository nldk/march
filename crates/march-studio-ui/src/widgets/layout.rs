//! Structure: headings, section headers, field rows, cards, list rows,
//! badges, empty states.

use super::anim::{hover_t, lerp_color, select_t};
use super::focus_ring;
use crate::{Theme, icons};
use egui::text::{LayoutJob, TextFormat};
use egui::{
    Align, Align2, Color32, FontId, Frame, InnerResponse, Layout, Margin, Response, RichText,
    Sense, Shadow, Stroke, StrokeKind, Ui, Vec2, pos2, vec2,
};

/// A heading in the theme's heading font (serif in Wartime).
pub fn heading(ui: &mut Ui, text: &str) -> Response {
    let theme = Theme::current(ui.ctx());
    ui.label(
        RichText::new(text)
            .font(theme.heading_font(theme.metrics.heading_size))
            .color(theme.palette.text),
    )
}

/// A large title (window or editor name).
pub fn title(ui: &mut Ui, text: &str) -> Response {
    let theme = Theme::current(ui.ctx());
    ui.label(
        RichText::new(text)
            .font(theme.heading_font(theme.metrics.heading_size + 6.0))
            .color(theme.palette.text),
    )
}

/// Small upper-case caption galley (letter-spaced per theme).
fn caption_job(theme: &Theme, text: &str, color: Color32) -> LayoutJob {
    let mut job = LayoutJob::default();
    job.append(
        &text.to_uppercase(),
        0.0,
        TextFormat {
            font_id: theme.strong_font(10.5),
            color,
            extra_letter_spacing: theme.metrics.caps_spacing,
            ..TextFormat::default()
        },
    );
    job
}

fn caption_color(theme: &Theme) -> Color32 {
    if theme.kind == crate::ThemeKind::Wartime {
        theme.palette.accent
    } else {
        theme.palette.text_weak
    }
}

/// A small upper-case label, e.g. a panel name.
pub fn caption(ui: &mut Ui, text: &str) -> Response {
    let theme = Theme::current(ui.ctx());
    let job = caption_job(&theme, text, caption_color(&theme));
    ui.label(job)
}

/// Caption with optional icon and a hairline rule to the right.
pub fn section_header(ui: &mut Ui, icon: Option<&str>, title: &str) -> Response {
    let theme = Theme::current(ui.ctx());
    let color = caption_color(&theme);
    let h = 22.0;
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
    paint_caption_row(ui, &theme, rect, icon, title, color, None);
    resp
}

fn paint_caption_row(
    ui: &Ui,
    theme: &Theme,
    rect: egui::Rect,
    icon: Option<&str>,
    title: &str,
    color: Color32,
    openness: Option<f32>,
) {
    let painter = ui.painter();
    let mut x = rect.left();
    if let Some(open) = openness {
        let c = rect.left_center() + vec2(5.0, 0.0);
        let angle = (open - 1.0) * std::f32::consts::FRAC_PI_2;
        let rot = egui::emath::Rot2::from_angle(angle);
        let pts = [vec2(-3.5, -2.0), vec2(3.5, -2.0), vec2(0.0, 2.5)].map(|v| c + rot * v);
        painter.add(egui::Shape::convex_polygon(
            pts.to_vec(),
            color.gamma_multiply(0.85),
            Stroke::NONE,
        ));
        x += 14.0;
    }
    if let Some(icon) = icon {
        let r = painter.text(
            pos2(x, rect.center().y),
            Align2::LEFT_CENTER,
            icon,
            FontId::proportional(13.0),
            color,
        );
        x = r.right() + 6.0;
    }
    let g = painter.layout_job(caption_job(theme, title, color));
    let gpos = pos2(x, rect.center().y - g.size().y / 2.0);
    let end = gpos.x + g.size().x;
    painter.galley(gpos, g, color);
    let rule_color = if theme.kind == crate::ThemeKind::Wartime {
        theme.palette.accent.gamma_multiply(0.35)
    } else {
        theme.palette.border
    };
    if end + 10.0 < rect.right() {
        painter.line_segment(
            [
                pos2(end + 10.0, rect.center().y + 0.5),
                pos2(rect.right(), rect.center().y + 0.5),
            ],
            Stroke::new(1.0, rule_color),
        );
    }
}

/// A collapsible section with a caption header (Inspector groups).
pub struct Section<'a> {
    title: &'a str,
    icon: Option<&'a str>,
    default_open: bool,
    id_salt: Option<egui::Id>,
}

impl<'a> Section<'a> {
    pub fn new(title: &'a str) -> Self {
        Section {
            title,
            icon: None,
            default_open: true,
            id_salt: None,
        }
    }

    pub fn icon(mut self, icon: &'a str) -> Self {
        self.icon = Some(icon);
        self
    }

    pub fn default_open(mut self, open: bool) -> Self {
        self.default_open = open;
        self
    }

    pub fn id_salt(mut self, salt: impl std::hash::Hash + std::fmt::Debug) -> Self {
        self.id_salt = Some(egui::Id::unique(salt));
        self
    }

    pub fn show<R>(self, ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> Option<R> {
        let theme = Theme::current(ui.ctx());
        let id =
            ui.make_persistent_id(self.id_salt.unwrap_or_else(|| egui::Id::unique(self.title)));
        let mut state = egui::collapsing_header::CollapsingState::load_with_default_open(
            ui.ctx(),
            id,
            self.default_open,
        );
        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::click());
        if resp.clicked() {
            state.toggle(ui);
        }
        let t = hover_t(ui, resp.id, resp.hovered());
        let color = lerp_color(caption_color(&theme), theme.palette.text, t * 0.6);
        paint_caption_row(
            ui,
            &theme,
            rect,
            self.icon,
            self.title,
            color,
            Some(state.openness(ui.ctx())),
        );
        focus_ring(ui, &resp, rect, theme.radius_small());
        state
            .show_body_unindented(ui, |ui| {
                ui.add_space(theme.metrics.space[0]);
                let r = add(ui);
                ui.add_space(theme.metrics.space[1]);
                r
            })
            .map(|r| r.inner)
    }
}

/// `label | contents` with a fixed label column (Inspector fields).
pub fn field_row<R>(ui: &mut Ui, label: &str, add: impl FnOnce(&mut Ui) -> R) -> InnerResponse<R> {
    field_row_impl(ui, label, None, add)
}

/// [`field_row`] with a help text shown when hovering the label.
pub fn field_row_help<R>(
    ui: &mut Ui,
    label: &str,
    help: &str,
    add: impl FnOnce(&mut Ui) -> R,
) -> InnerResponse<R> {
    field_row_impl(ui, label, Some(help), add)
}

fn field_row_impl<R>(
    ui: &mut Ui,
    label: &str,
    help: Option<&str>,
    add: impl FnOnce(&mut Ui) -> R,
) -> InnerResponse<R> {
    let theme = Theme::current(ui.ctx());
    let h = ui.spacing().interact_size.y.max(26.0);
    ui.horizontal(|ui| {
        let (rect, resp) =
            ui.allocate_exact_size(vec2(theme.metrics.label_width, h), Sense::hover());
        let mut job = LayoutJob::simple_singleline(
            label.to_owned(),
            theme.body_font(theme.metrics.body_size - 0.5),
            theme.palette.text_weak,
        );
        job.wrap.max_width = rect.width() - if help.is_some() { 16.0 } else { 4.0 };
        job.wrap.max_rows = 1;
        job.wrap.break_anywhere = true;
        let g = ui.painter().layout_job(job);
        let gpos = pos2(rect.left(), rect.center().y - g.size().y / 2.0);
        let g_right = gpos.x + g.size().x;
        ui.painter().galley(gpos, g, theme.palette.text_weak);
        if let Some(help) = help {
            ui.painter().text(
                pos2(g_right + 4.0, rect.center().y),
                Align2::LEFT_CENTER,
                icons::QUESTION,
                FontId::proportional(11.0),
                theme.palette.text_faint,
            );
            resp.on_hover_text(help);
        }
        ui.with_layout(Layout::left_to_right(Align::Center), add)
            .inner
    })
}

/// A framed surface; highlighted while hovered, outlined in the accent when
/// `selected`. The returned response senses clicks on the whole card.
pub fn card<R>(ui: &mut Ui, selected: bool, add: impl FnOnce(&mut Ui) -> R) -> InnerResponse<R> {
    let theme = Theme::current(ui.ctx());
    let p = &theme.palette;
    let id = ui.next_auto_id().with("march_card");
    let hovered_last = ui.ctx().read_response(id).is_some_and(|r| r.hovered());
    let t = hover_t(ui, id, hovered_last);
    let s = select_t(ui, id, selected);
    let stroke = lerp_color(lerp_color(p.border, p.border_strong, t), p.accent, s);
    let shadow = if theme.kind == crate::ThemeKind::Slate || s > 0.0 {
        Shadow {
            offset: [0, 3],
            blur: (8.0 + 8.0 * s) as u8,
            spread: 0,
            color: Color32::from_black_alpha((50.0 + 60.0 * s) as u8),
        }
    } else {
        Shadow::NONE
    };
    let frame = Frame::new()
        .fill(lerp_color(p.bg_surface, p.bg_raised, t * 0.5))
        .stroke(Stroke::new(theme.metrics.border_width + s * 0.5, stroke))
        .corner_radius(theme.radius_large())
        .inner_margin(Margin::same(theme.metrics.space[2] as i8))
        .shadow(shadow);
    let InnerResponse { inner, response } = frame.show(ui, add);
    let response = ui.interact(response.rect, id, Sense::click());
    InnerResponse::new(inner, response)
}

/// A row in a list or tree (Hierarchy, search results).
pub struct ListRow<'a> {
    text: &'a str,
    icon: Option<&'a str>,
    selected: bool,
    depth: usize,
    dirty: bool,
    trailing: Option<&'a str>,
    error: bool,
}

impl<'a> ListRow<'a> {
    pub fn new(text: &'a str) -> Self {
        ListRow {
            text,
            icon: None,
            selected: false,
            depth: 0,
            dirty: false,
            trailing: None,
            error: false,
        }
    }

    pub fn icon(mut self, icon: &'a str) -> Self {
        self.icon = Some(icon);
        self
    }

    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    /// Indentation level.
    pub fn depth(mut self, depth: usize) -> Self {
        self.depth = depth;
        self
    }

    /// Shows the unsaved-changes dot.
    pub fn dirty(mut self, dirty: bool) -> Self {
        self.dirty = dirty;
        self
    }

    /// Faint text at the right edge (a count, a file name).
    pub fn trailing(mut self, text: &'a str) -> Self {
        self.trailing = Some(text);
        self
    }

    /// Marks the row as having errors (red text and marker).
    pub fn error(mut self, error: bool) -> Self {
        self.error = error;
        self
    }

    pub fn show(self, ui: &mut Ui) -> Response {
        let theme = Theme::current(ui.ctx());
        let p = &theme.palette;
        let h = 24.0;
        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::click());
        resp.widget_info(|| {
            egui::WidgetInfo::selected(
                egui::Role::ListItem,
                ui.is_enabled(),
                self.selected,
                self.text,
            )
        });
        if !ui.is_rect_visible(rect) {
            return resp;
        }
        let t = hover_t(ui, resp.id, resp.hovered());
        let s = select_t(ui, resp.id, self.selected);
        let painter = ui.painter();
        let wartime = theme.kind == crate::ThemeKind::Wartime;
        let bg = lerp_color(
            lerp_color(Color32::TRANSPARENT, p.bg_raised.gamma_multiply(0.8), t),
            p.accent_soft,
            s,
        );
        painter.rect_filled(rect, if wartime { 0.into() } else { theme.radius() }, bg);
        if wartime && s > 0.0 {
            let bar = egui::Rect::from_min_size(rect.min, vec2(2.0, rect.height()));
            painter.rect_filled(bar, 0.0, p.accent.gamma_multiply(s));
        }
        let mut x = rect.left() + 8.0 + self.depth as f32 * 14.0;
        let text_color = if self.error {
            p.error
        } else if !wartime && s > 0.5 {
            lerp_color(p.text, p.accent, s)
        } else {
            p.text
        };
        if let Some(icon) = self.icon {
            let icon_color = if self.error {
                p.error
            } else {
                lerp_color(p.text_weak, p.accent, s.max(t * 0.5))
            };
            let r = painter.text(
                pos2(x, rect.center().y),
                Align2::LEFT_CENTER,
                icon,
                FontId::proportional(14.0),
                icon_color,
            );
            x = r.right() + 7.0;
        }
        let mut right = rect.right() - 8.0;
        if self.dirty {
            painter.circle_filled(pos2(right - 3.0, rect.center().y), 3.0, p.accent);
            right -= 12.0;
        }
        if let Some(tr) = self.trailing {
            let r = painter.text(
                pos2(right, rect.center().y),
                Align2::RIGHT_CENTER,
                tr,
                theme.body_font(11.5),
                p.text_faint,
            );
            right = r.left() - 8.0;
        }
        let mut job = LayoutJob::simple_singleline(
            self.text.to_owned(),
            theme.body_font(theme.metrics.body_size),
            text_color,
        );
        job.wrap.max_width = (right - x).max(10.0);
        job.wrap.max_rows = 1;
        job.wrap.break_anywhere = true;
        let g = painter.layout_job(job);
        painter.galley(pos2(x, rect.center().y - g.size().y / 2.0), g, text_color);
        focus_ring(ui, &resp, rect, theme.radius());
        resp
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Neutral,
    Accent,
    Success,
    Warning,
    Error,
    Info,
}

pub fn tone_color(theme: &Theme, tone: Tone) -> Color32 {
    let p = &theme.palette;
    match tone {
        Tone::Neutral => p.text_weak,
        Tone::Accent => p.accent,
        Tone::Success => p.success,
        Tone::Warning => p.warning,
        Tone::Error => p.error,
        Tone::Info => p.info,
    }
}

/// A small pill with tinted background.
pub fn badge(ui: &mut Ui, text: &str, tone: Tone) -> Response {
    let theme = Theme::current(ui.ctx());
    let color = tone_color(&theme, tone);
    let g = ui
        .painter()
        .layout_no_wrap(text.to_owned(), theme.strong_font(11.0), color);
    let size = vec2(g.size().x + 14.0, 19.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::hover());
    let radius = if theme.kind == crate::ThemeKind::Wartime {
        theme.radius_small()
    } else {
        egui::CornerRadius::same(255)
    };
    ui.painter().rect(
        rect,
        radius,
        color.gamma_multiply(0.14),
        Stroke::new(1.0, color.gamma_multiply(0.35)),
        StrokeKind::Inside,
    );
    ui.painter()
        .galley(rect.center() - g.size() / 2.0, g, color);
    resp
}

/// A keyboard shortcut chip, e.g. `kbd(ui, "Ctrl+S")`.
pub fn kbd(ui: &mut Ui, keys: &str) -> Response {
    let theme = Theme::current(ui.ctx());
    let p = &theme.palette;
    let g = ui
        .painter()
        .layout_no_wrap(keys.to_owned(), FontId::monospace(11.0), p.text_weak);
    let (rect, resp) = ui.allocate_exact_size(g.size() + vec2(10.0, 6.0), Sense::hover());
    ui.painter().rect(
        rect,
        theme.radius_small(),
        p.bg_input,
        Stroke::new(1.0, p.border),
        StrokeKind::Inside,
    );
    ui.painter().line_segment(
        [
            rect.left_bottom() + vec2(1.0, -0.5),
            rect.right_bottom() + vec2(-1.0, -0.5),
        ],
        Stroke::new(1.0, p.border_strong),
    );
    ui.painter()
        .galley(rect.center() - g.size() / 2.0, g, p.text_weak);
    resp
}

/// A friendly placeholder for an empty panel. Returns true when the action
/// button was clicked.
pub fn empty_state(
    ui: &mut Ui,
    icon: &str,
    title: &str,
    body: &str,
    action: Option<(&str, &str)>,
) -> bool {
    let theme = Theme::current(ui.ctx());
    let p = &theme.palette;
    let mut clicked = false;
    ui.vertical_centered(|ui| {
        ui.add_space(theme.metrics.space[3]);
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(64.0), Sense::hover());
        let painter = ui.painter();
        if theme.kind == crate::ThemeKind::Wartime {
            painter.rect(
                rect.shrink(4.0),
                theme.radius_small(),
                p.bg_surface,
                Stroke::new(1.0, p.accent.gamma_multiply(0.45)),
                StrokeKind::Inside,
            );
            painter.rect_stroke(
                rect.shrink(8.0),
                0.0,
                Stroke::new(1.0, p.accent.gamma_multiply(0.18)),
                StrokeKind::Inside,
            );
        } else {
            painter.circle(
                rect.center(),
                30.0,
                p.bg_surface,
                Stroke::new(1.0, p.border),
            );
        }
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            icon,
            FontId::proportional(28.0),
            p.accent.gamma_multiply(0.9),
        );
        ui.add_space(theme.metrics.space[2]);
        ui.label(
            RichText::new(title)
                .font(theme.heading_font(theme.metrics.heading_size - 2.0))
                .color(p.text),
        );
        ui.add_space(theme.metrics.space[0]);
        ui.scope(|ui| {
            ui.set_max_width(ui.available_width().min(300.0));
            ui.label(RichText::new(body).color(p.text_weak));
        });
        if let Some((icon, label)) = action {
            ui.add_space(theme.metrics.space[2]);
            clicked = super::primary_button(ui, Some(icon), label).clicked();
        }
        ui.add_space(theme.metrics.space[3]);
    });
    clicked
}
