//! Small styled building blocks of the Inspector.

use super::style::Palette;
use egui::text::LayoutJob;
use egui::{Color32, FontId, Id, Margin, Response, RichText, Sense, Stroke, TextEdit, Ui};
use march_diagnostics::FileId;
use march_studio_ui::icons as icon;
use march_syntax::lexer::{TokenKind, lex};

pub const LABEL_WIDTH: f32 = 136.0;

/// A collapsible section: accent icon, small-caps title, optional count.
pub fn section<R>(
    ui: &mut Ui,
    id: Id,
    glyph: &str,
    title: &str,
    count: Option<usize>,
    default_open: bool,
    add: impl FnOnce(&mut Ui) -> R,
) -> Option<R> {
    let pal = Palette::of(ui.visuals());
    let mut state = egui::collapsing_header::CollapsingState::load_with_default_open(
        ui.ctx(),
        id,
        default_open,
    );
    let open = state.is_open();
    let header = ui
        .horizontal(|ui| {
            let caret = if open {
                icon::CARET_DOWN
            } else {
                icon::CARET_RIGHT
            };
            ui.label(RichText::new(caret).color(pal.weak).size(11.0));
            ui.label(RichText::new(glyph).color(pal.accent).size(14.0));
            ui.label(
                RichText::new(title.to_uppercase())
                    .color(pal.accent_text)
                    .size(11.5)
                    .strong()
                    .extra_letter_spacing(0.8),
            );
            if let Some(n) = count {
                ui.label(RichText::new(format!("{n}")).color(pal.weak).size(11.0));
            }
            let rest = ui.available_rect_before_wrap();
            let y = rest.center().y;
            ui.painter().line_segment(
                [
                    egui::pos2(rest.left() + 4.0, y),
                    egui::pos2(rest.right(), y),
                ],
                Stroke::new(1.0, pal.border),
            );
            ui.allocate_space(egui::vec2(rest.width(), 1.0));
        })
        .response
        .interact(Sense::click());
    if header.clicked() {
        state.toggle(ui);
    }
    let r = state.show_body_unindented(ui, |ui| {
        ui.add_space(2.0);
        let r = add(ui);
        ui.add_space(6.0);
        r
    });
    r.map(|r| r.inner)
}

/// `label | content` on one line.
pub fn field_row<R>(
    ui: &mut Ui,
    label: &str,
    help: Option<&str>,
    add: impl FnOnce(&mut Ui) -> R,
) -> R {
    let pal = Palette::of(ui.visuals());
    ui.horizontal(|ui| {
        let (rect, resp) = ui.allocate_exact_size(egui::vec2(LABEL_WIDTH, 22.0), Sense::hover());
        ui.painter().text(
            egui::pos2(rect.left(), rect.center().y),
            egui::Align2::LEFT_CENTER,
            label,
            FontId::proportional(13.0),
            pal.weak,
        );
        if let Some(h) = help {
            resp.on_hover_text(h);
        }
        add(ui)
    })
    .inner
}

/// A card frame (rows, list containers).
pub fn card(pal: &Palette, fill: Color32) -> egui::Frame {
    egui::Frame::new()
        .fill(fill)
        .stroke(Stroke::new(1.0, pal.border))
        .corner_radius(pal.radius)
        .inner_margin(Margin::symmetric(8, 5))
}

/// A frameless icon button with a tooltip.
pub fn icon_button(ui: &mut Ui, glyph: &str, tip: &str) -> Response {
    let pal = Palette::of(ui.visuals());
    let resp = ui.add(
        egui::Button::new(RichText::new(glyph).size(14.0).color(pal.weak))
            .frame(false)
            .min_size(egui::vec2(20.0, 20.0)),
    );
    // Named by what it does (screen readers, tests), not by its glyph.
    let enabled = ui.is_enabled();
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, tip));
    resp.on_hover_text(tip)
}

/// A rounded chip.
pub fn chip(ui: &mut Ui, text: &str, strong: bool) -> Response {
    let pal = Palette::of(ui.visuals());
    let (fill, color) = if strong {
        (pal.accent_soft(), pal.text)
    } else {
        (pal.field, pal.weak)
    };
    egui::Frame::new()
        .fill(fill)
        .stroke(Stroke::new(
            1.0,
            if strong { pal.accent } else { pal.border },
        ))
        .corner_radius(egui::CornerRadius::same(pal.radius.nw.max(3) * 2))
        .inner_margin(Margin::symmetric(7, 2))
        .show(ui, |ui| {
            ui.label(RichText::new(text).color(color).size(12.5))
        })
        .response
}

/// A single-line input that reports its text when editing ends (Enter or
/// focus lost) and differs from `current`.
pub fn commit_text(
    ui: &mut Ui,
    id: Id,
    current: &str,
    width: f32,
    mono: bool,
    hint: &str,
) -> Option<String> {
    let mut buf = ui
        .data(|d| d.get_temp::<String>(id))
        .unwrap_or_else(|| current.to_owned());
    // Narrow panels: shrink to what is left of the row (keeping room for a
    // reset button after it), never below a usable minimum.
    let width = width.min(ui.available_width() - 28.0).max(48.0);
    let mut edit = TextEdit::singleline(&mut buf)
        .id(id)
        .desired_width(width)
        .hint_text(hint)
        .margin(Margin::symmetric(6, 3));
    if mono {
        edit = edit.font(egui::TextStyle::Monospace);
    }
    let resp = ui.add(edit);
    if resp.has_focus() {
        ui.data_mut(|d| d.insert_temp(id, buf.clone()));
    }
    if resp.lost_focus() {
        ui.data_mut(|d| d.remove::<String>(id));
        if buf != current {
            return Some(buf);
        }
    }
    None
}

/// Syntax-coloured layout of MARCH code.
pub fn highlight(pal: &Palette, text: &str, font: FontId) -> LayoutJob {
    let mut job = LayoutJob::default();
    let (toks, _) = lex(FileId(0), text);
    let mut pos = 0usize;
    let fmt = |c: Color32| egui::TextFormat::simple(font.clone(), c);
    for t in toks {
        let (s, e) = (t.span.start as usize, t.span.end as usize);
        if s > pos {
            job.append(&text[pos..s], 0.0, fmt(pal.text));
        }
        if e <= s {
            continue;
        }
        let color = match &t.kind {
            TokenKind::Kw(_) => pal.code_keyword,
            TokenKind::Str(_) | TokenKind::Raw(_) => pal.code_string,
            TokenKind::Int(_) | TokenKind::Decimal(_) | TokenKind::Percent(_) => pal.code_number,
            TokenKind::LineComment | TokenKind::BlockComment | TokenKind::DocComment(_) => {
                pal.code_comment
            }
            TokenKind::At => pal.code_keyword,
            _ => pal.text,
        };
        job.append(&text[s..e], 0.0, fmt(color));
        pos = e;
    }
    if pos < text.len() {
        job.append(&text[pos..], 0.0, fmt(pal.text));
    }
    job
}

/// A multi-line MARCH code editor with highlighting; `error` outlines it
/// red with the message below. Returns the response of the text edit.
pub fn code_editor(
    ui: &mut Ui,
    id: Id,
    text: &mut String,
    rows: usize,
    error: Option<&str>,
) -> Response {
    let pal = Palette::of(ui.visuals());
    let font = egui::TextStyle::Monospace.resolve(ui.style());
    let mut layouter = |ui: &Ui, buf: &dyn egui::TextBuffer, wrap: f32| {
        let mut job = highlight(&pal, buf.as_str(), font.clone());
        job.wrap.max_width = wrap;
        ui.fonts_mut(|f| f.layout_job(job))
    };
    let stroke = match error {
        Some(_) => Stroke::new(1.0, pal.error),
        None => Stroke::new(1.0, pal.border),
    };
    let resp = egui::Frame::new()
        .fill(pal.field)
        .stroke(stroke)
        .corner_radius(pal.radius)
        .inner_margin(Margin::same(4))
        .show(ui, |ui| {
            ui.add(
                TextEdit::multiline(text)
                    .id(id)
                    .code_editor()
                    .frame(egui::Frame::NONE)
                    .desired_rows(rows)
                    .desired_width(f32::INFINITY)
                    .layouter(&mut layouter),
            )
        })
        .inner;
    if let Some(e) = error {
        ui.label(
            RichText::new(format!("{} {e}", icon::WARNING))
                .color(pal.error)
                .size(12.0),
        );
    }
    resp
}

/// Read-only highlighted code.
pub fn code_view(ui: &mut Ui, text: &str) {
    let pal = Palette::of(ui.visuals());
    let font = egui::TextStyle::Monospace.resolve(ui.style());
    let job = highlight(&pal, text, font);
    ui.label(job);
}

/// A banner (info / warning) across the inspector.
pub fn banner(ui: &mut Ui, glyph: &str, text: &str, color: Color32) {
    let pal = Palette::of(ui.visuals());
    egui::Frame::new()
        .fill(pal.field)
        .stroke(Stroke::new(1.0, color))
        .corner_radius(pal.radius)
        .inner_margin(Margin::symmetric(8, 6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(glyph).color(color).size(15.0));
                ui.label(RichText::new(text).color(pal.text).size(12.5));
            });
        });
}

/// A dashed "+ add …" button spanning the width.
pub fn add_button(ui: &mut Ui, text: &str) -> Response {
    let pal = Palette::of(ui.visuals());
    let width = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(width, 24.0), Sense::click());
    let hovered = resp.hovered();
    let color = if hovered { pal.accent } else { pal.weak };
    if hovered {
        ui.painter().rect_filled(rect, pal.radius, pal.hover());
    }
    let shape = egui::Shape::dashed_line(
        &[
            rect.left_top(),
            rect.right_top(),
            rect.right_bottom(),
            rect.left_bottom(),
            rect.left_top(),
        ],
        Stroke::new(1.0, if hovered { pal.accent } else { pal.border }),
        4.0,
        3.0,
    );
    ui.painter().extend(shape);
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        format!("{}  {text}", icon::PLUS),
        FontId::proportional(12.5),
        color,
    );
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, text));
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}
