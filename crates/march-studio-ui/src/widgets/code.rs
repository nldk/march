//! MARCH code box: highlighted editor with line numbers and inline
//! diagnostics (underlines, gutter markers, messages below, hover tooltips).

use crate::Theme;
use crate::highlight::{CodeDiagnostic, DiagLevel, layout_job, level_color, normalized_ranges};
use egui::text::LayoutJob;
use egui::{
    Align2, FontId, Frame, Margin, Response, RichText, Stroke, TextBuffer, TextEdit, Ui, pos2, vec2,
};
use std::hash::{Hash, Hasher};
use std::sync::Arc;

/// Highlighting is re-lexed only when text, theme or diagnostics change.
#[derive(Clone)]
struct JobMemo {
    key: u64,
    job: Arc<LayoutJob>,
}

fn memo_job(
    ui: &Ui,
    id: egui::Id,
    text: &str,
    theme: &Theme,
    font: &FontId,
    diags: &[CodeDiagnostic],
) -> LayoutJob {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    text.hash(&mut h);
    theme.kind.hash(&mut h);
    font.size.to_bits().hash(&mut h);
    diags.hash(&mut h);
    let key = h.finish();
    let memo_id = id.with("job_memo");
    if let Some(m) = ui.ctx().data(|d| d.get_temp::<JobMemo>(memo_id))
        && m.key == key
    {
        return (*m.job).clone();
    }
    let job = layout_job(text, theme, font.clone(), diags);
    ui.ctx().data_mut(|d| {
        d.insert_temp(
            memo_id,
            JobMemo {
                key,
                job: Arc::new(job.clone()),
            },
        )
    });
    job
}

pub struct CodeBox<'a> {
    text: &'a mut String,
    id_salt: Option<egui::Id>,
    diagnostics: &'a [CodeDiagnostic],
    rows: usize,
    read_only: bool,
    line_numbers: bool,
}

impl<'a> CodeBox<'a> {
    pub fn new(text: &'a mut String) -> Self {
        CodeBox {
            text,
            id_salt: None,
            diagnostics: &[],
            rows: 4,
            read_only: false,
            line_numbers: true,
        }
    }

    pub fn id_salt(mut self, salt: impl std::hash::Hash + std::fmt::Debug) -> Self {
        self.id_salt = Some(egui::Id::unique(salt));
        self
    }

    /// Byte ranges are offsets into the box's text.
    pub fn diagnostics(mut self, diagnostics: &'a [CodeDiagnostic]) -> Self {
        self.diagnostics = diagnostics;
        self
    }

    /// Minimum visible rows.
    pub fn rows(mut self, rows: usize) -> Self {
        self.rows = rows;
        self
    }

    pub fn read_only(mut self, read_only: bool) -> Self {
        self.read_only = read_only;
        self
    }

    pub fn line_numbers(mut self, on: bool) -> Self {
        self.line_numbers = on;
        self
    }

    /// The text edit's response (`changed()` after typing).
    pub fn show(self, ui: &mut Ui) -> Response {
        let theme = Theme::current(ui.ctx());
        let p = theme.palette.clone();
        let font = theme.code_font();
        let id = ui.make_persistent_id(self.id_salt.unwrap_or_else(|| ui.next_auto_id()));
        let diags = self.diagnostics;
        let worst = diags.iter().map(|d| d.level).max();
        let border = match worst {
            Some(DiagLevel::Error) => p.error.gamma_multiply(0.55),
            Some(DiagLevel::Warning) => p.warning.gamma_multiply(0.5),
            _ => p.border,
        };
        let row_h = ui.fonts_mut(|f| f.row_height(&font));
        let line_count = self.text.split('\n').count().max(self.rows);
        let digits = line_count.to_string().len().max(2);
        let gutter_w = if self.line_numbers {
            digits as f32 * font.size * 0.62 + 18.0
        } else {
            0.0
        };
        // Lines with diagnostics, for gutter markers.
        let marks = normalized_ranges(self.text, diags);
        let mut line_marks: Vec<(usize, DiagLevel)> = Vec::new();
        for (r, level) in &marks {
            let line = self.text[..r.start].matches('\n').count();
            match line_marks.iter_mut().find(|(l, _)| *l == line) {
                Some((_, lv)) => *lv = (*lv).max(*level),
                None => line_marks.push((line, *level)),
            }
        }

        let mut output = None;
        let frame = Frame::new()
            .fill(p.bg_input)
            .stroke(Stroke::new(theme.metrics.border_width, border))
            .corner_radius(theme.radius())
            .inner_margin(Margin::ZERO);
        let frame_resp = frame.show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                let (gutter, _) = ui.allocate_exact_size(
                    vec2(gutter_w, row_h * line_count as f32 + 12.0),
                    egui::Sense::hover(),
                );
                let theme_for_layout = theme.clone();
                let font_for_layout = font.clone();
                let mut layouter = |ui: &Ui, buf: &dyn TextBuffer, _wrap: f32| {
                    let job = memo_job(
                        ui,
                        id,
                        buf.as_str(),
                        &theme_for_layout,
                        &font_for_layout,
                        diags,
                    );
                    ui.fonts_mut(|f| f.layout_job(job))
                };
                let edit = TextEdit::multiline(self.text)
                    .id(id)
                    .font(font.clone())
                    .code_editor()
                    .frame(Frame::NONE.inner_margin(Margin::symmetric(8, 6)))
                    .desired_rows(self.rows)
                    .desired_width(f32::INFINITY)
                    .interactive(!self.read_only)
                    .layouter(&mut layouter);
                let out = edit.show(ui);
                if self.line_numbers {
                    let painter = ui.painter();
                    painter.line_segment(
                        [
                            gutter.right_top(),
                            pos2(gutter.right(), out.response.rect.bottom()),
                        ],
                        Stroke::new(1.0, p.border.gamma_multiply(0.7)),
                    );
                    let top = out.galley_pos.y;
                    let current_line = out
                        .cursor_range
                        .filter(|_| out.response.has_focus())
                        .map(|c| line_of_char(out.galley.text(), c.primary.index.0));
                    let mut line = 0usize;
                    let mut starts_line = true;
                    for row in &out.galley.rows {
                        if starts_line {
                            let y = top + row.min_y() + row.height() / 2.0;
                            let mark = line_marks
                                .iter()
                                .find(|(l, _)| *l == line)
                                .map(|(_, lv)| *lv);
                            let color = match mark {
                                Some(lv) => level_color(&theme, lv),
                                None if current_line == Some(line) => p.text_weak,
                                None => p.text_faint.gamma_multiply(0.8),
                            };
                            painter.text(
                                pos2(gutter.right() - 8.0, y),
                                Align2::RIGHT_CENTER,
                                (line + 1).to_string(),
                                FontId::monospace(font.size - 1.0),
                                color,
                            );
                            if let Some(lv) = mark {
                                painter.rect_filled(
                                    egui::Rect::from_center_size(
                                        pos2(gutter.left() + 4.0, y),
                                        vec2(3.0, row.height() - 4.0),
                                    ),
                                    1.0,
                                    level_color(&theme, lv),
                                );
                            }
                        }
                        starts_line = row.ends_with_newline;
                        if row.ends_with_newline {
                            line += 1;
                        }
                    }
                }
                output = Some(out);
            });
        });
        let out = output.expect("text edit shown");

        // Tooltip for the diagnostic under the pointer.
        if let Some(pos) = out.response.hover_pos() {
            let cursor = out.galley.cursor_from_pos(pos - out.galley_pos);
            let byte = char_to_byte(self.text, cursor.index.0);
            let hits: Vec<&CodeDiagnostic> = diags
                .iter()
                .zip(&marks)
                .filter(|(_, (r, _))| r.start <= byte && byte < r.end)
                .map(|(d, _)| d)
                .collect();
            if !hits.is_empty() {
                out.response.response.clone().on_hover_ui_at_pointer(|ui| {
                    for d in hits {
                        diag_line(ui, &theme, d, None);
                    }
                });
            }
        }

        // Messages under the box.
        if !diags.is_empty() {
            ui.add_space(4.0);
            for d in diags {
                let line = self.text[..d.range.start.min(self.text.len())]
                    .matches('\n')
                    .count();
                diag_line(ui, &theme, d, Some(line + 1));
            }
        }
        let _ = frame_resp;
        out.response.response
    }
}

fn line_of_char(text: &str, char_idx: usize) -> usize {
    text.chars().take(char_idx).filter(|c| *c == '\n').count()
}

fn char_to_byte(text: &str, char_idx: usize) -> usize {
    text.char_indices()
        .nth(char_idx)
        .map_or(text.len(), |(b, _)| b)
}

/// One diagnostic as `icon line N: message`.
pub fn diag_line(ui: &mut Ui, theme: &Theme, d: &CodeDiagnostic, line: Option<usize>) {
    let color = level_color(theme, d.level);
    let icon = match d.level {
        DiagLevel::Error => crate::icons::X_CIRCLE,
        DiagLevel::Warning => crate::icons::WARNING,
        DiagLevel::Note => crate::icons::INFO,
    };
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        ui.label(RichText::new(icon).color(color));
        if let Some(line) = line {
            ui.label(
                RichText::new(format!("line {line}"))
                    .font(FontId::monospace(11.5))
                    .color(theme.palette.text_faint),
            );
        }
        ui.label(RichText::new(&d.message).color(theme.palette.text));
    });
}
