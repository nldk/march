//! The scene area's own tabs: the Start overview and the code editor tab
//! (a whole `.march` file; edits go to the document model as text edits,
//! so undo, saving and conflicts work the same as for visual edits).

use crate::actions::Action;
use crate::icons;
use crate::jobs::JobKind;
use crate::kit;
use crate::packs::StudioPackInfo;
use crate::seams::Workspace;
use egui::text::{CCursor, CCursorRange, LayoutJob, TextFormat};
use egui::{Color32, FontId, RichText, Ui};
use march_diagnostics::FileId;
use march_edit::EditOp;
use march_syntax::lexer::{TokenKind, lex};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// The smallest `ReplaceText` turning `old` into `new` (common prefix and
/// suffix kept), or `None` when equal.
pub fn minimal_edit(file: &Path, old: &str, new: &str) -> Option<EditOp> {
    if old == new {
        return None;
    }
    let mut start = old
        .bytes()
        .zip(new.bytes())
        .take_while(|(a, b)| a == b)
        .count();
    while !old.is_char_boundary(start) || !new.is_char_boundary(start) {
        start -= 1;
    }
    let max_suffix = old.len().min(new.len()) - start;
    let mut suffix = old
        .bytes()
        .rev()
        .zip(new.bytes().rev())
        .take(max_suffix)
        .take_while(|(a, b)| a == b)
        .count();
    while !old.is_char_boundary(old.len() - suffix) || !new.is_char_boundary(new.len() - suffix) {
        suffix -= 1;
    }
    Some(EditOp::ReplaceText {
        file: file.to_owned(),
        start: start as u32,
        end: (old.len() - suffix) as u32,
        text: new[start..new.len() - suffix].to_owned(),
    })
}

/// MARCH syntax colouring from the real lexer.
pub fn highlight(ui: &Ui, text: &str) -> LayoutJob {
    let v = ui.visuals();
    let font = FontId::monospace(13.0);
    let plain = v.text_color();
    let keyword = v.hyperlink_color;
    let string = Color32::from_rgb(0x9c, 0xc0, 0x7a);
    let number = Color32::from_rgb(0xd1, 0x9a, 0x66);
    let comment = kit::weak(ui).gamma_multiply(0.85);
    let (tokens, _) = lex(FileId(0), text);
    let mut job = LayoutJob::default();
    let mut at = 0usize;
    let mut line_start = true;
    let push = |job: &mut LayoutJob, s: &str, colour: Color32, italics: bool| {
        if !s.is_empty() {
            job.append(
                s,
                0.0,
                TextFormat {
                    font_id: font.clone(),
                    color: colour,
                    italics,
                    ..Default::default()
                },
            );
        }
    };
    for t in &tokens {
        let (s, e) = (t.span.start as usize, t.span.end as usize);
        if s < at || e > text.len() || !text.is_char_boundary(s) || !text.is_char_boundary(e) {
            continue;
        }
        let gap = &text[at..s];
        if gap.contains('\n') {
            line_start = true;
        }
        push(&mut job, gap, plain, false);
        let (colour, italics) = match &t.kind {
            TokenKind::Kw(_) => (keyword, false),
            TokenKind::Ident(_) if line_start => (keyword, false),
            TokenKind::Str(_) => (string, false),
            TokenKind::Int(_) | TokenKind::Decimal(_) | TokenKind::Percent(_) => (number, false),
            TokenKind::LineComment | TokenKind::BlockComment | TokenKind::DocComment(_) => {
                (comment, true)
            }
            _ => (plain, false),
        };
        if !matches!(
            t.kind,
            TokenKind::LineComment | TokenKind::BlockComment | TokenKind::DocComment(_)
        ) {
            line_start = false;
        }
        push(&mut job, &text[s..e], colour, italics);
        at = e;
    }
    push(&mut job, &text[at.min(text.len())..], plain, false);
    job
}

#[derive(Default)]
pub struct CodeTabs {
    buffers: HashMap<PathBuf, String>,
    /// Put the cursor here on the next frame the tab is drawn.
    pub goto: Option<(PathBuf, u32)>,
}

impl CodeTabs {
    pub fn forget(&mut self, file: &Path) {
        self.buffers.remove(file);
    }

    pub fn ui(&mut self, ui: &mut Ui, file: &Path, ws: &Workspace, actions: &mut Vec<Action>) {
        let Some(doc) = ws.document(file) else {
            kit::empty_state(
                ui,
                icons::WARNING,
                "File not found",
                "This file is no longer part of the project.",
            );
            return;
        };
        // Edits of the previous frame have been applied by now: the
        // document is the truth.
        let buffer = self.buffers.entry(file.to_owned()).or_default();
        if *buffer != doc.text {
            buffer.clone_from(&doc.text);
        }
        let mut layouter = |ui: &Ui, text: &dyn egui::TextBuffer, wrap: f32| {
            let mut job = highlight(ui, text.as_str());
            job.wrap.max_width = wrap;
            ui.fonts_mut(|f| f.layout_job(job))
        };
        let id = egui::Id::unique(("code-tab", file));
        let goto = self.goto.take_if(|(f, _)| f == file);
        egui::ScrollArea::both()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.horizontal_top(|ui| {
                    // Line numbers, in the same font so the rows line up.
                    let lines = buffer.lines().count().max(1) + usize::from(buffer.ends_with('\n'));
                    let numbers: String = (1..=lines).map(|n| format!("{n:>4}\n")).collect();
                    ui.add(
                        egui::Label::new(
                            RichText::new(numbers.trim_end())
                                .font(FontId::monospace(13.0))
                                .color(kit::weak(ui).gamma_multiply(0.6)),
                        )
                        .selectable(false),
                    );
                    let out = egui::TextEdit::multiline(buffer)
                        .id(id)
                        .code_editor()
                        .desired_width(f32::INFINITY)
                        .desired_rows(30)
                        .frame(egui::Frame::NONE)
                        .margin(egui::Margin::symmetric(8, 0))
                        .layouter(&mut layouter)
                        .show(ui);
                    if out.response.changed()
                        && let Some(op) = minimal_edit(file, &doc.text, buffer)
                    {
                        actions.push(Action::Edit(op));
                    }
                    if let Some((_, offset)) = goto {
                        let chars = doc.text[..(offset as usize).min(doc.text.len())]
                            .chars()
                            .count();
                        let mut state = out.state;
                        state
                            .cursor
                            .set_char_range(Some(CCursorRange::one(CCursor::new(chars))));
                        state.store(ui.ctx(), id);
                        ui.memory_mut(|m| m.request_focus(id));
                        let pos = out.galley.pos_from_cursor(CCursor::new(chars));
                        ui.scroll_to_rect(
                            pos.translate(out.galley_pos.to_vec2()),
                            Some(egui::Align::Center),
                        );
                    }
                });
            });
    }
}

/// The Start tab: what is in the project and how to begin.
pub fn start_ui(
    ui: &mut Ui,
    ws: &Workspace,
    name: &str,
    info: &StudioPackInfo,
    actions: &mut Vec<Action>,
) {
    let decls = ws.decls();
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        ui.add_space(18.0);
        ui.vertical_centered(|ui| {
            ui.set_max_width(560.0);
            let heading = march_studio_ui::Theme::current(ui.ctx()).heading_font(26.0);
            ui.label(RichText::new(name).font(heading));
            ui.label(
                RichText::new(ws.root().display().to_string())
                    .color(kit::weak(ui))
                    .size(12.0),
            );
            ui.add_space(16.0);
            ui.horizontal(|ui| {
                let count = |kw: &str| decls.iter().filter(|d| d.keyword == kw).count();
                let mut stats: Vec<(String, usize, &str)> = info
                    .groups
                    .iter()
                    .map(|g| (g.label.to_owned(), count(g.keyword), g.icon))
                    .collect();
                stats.push(("Source files".into(), ws.documents().count(), icons::FILE_CODE));
                let w = (ui.available_width() - 8.0 * (stats.len() as f32 - 1.0)) / stats.len() as f32;
                for (label, n, icon) in stats {
                    egui::Frame::group(ui.style())
                        .fill(ui.visuals().extreme_bg_color)
                        .inner_margin(12)
                        .show(ui, |ui| {
                            ui.set_width(w - 26.0);
                            ui.vertical_centered(|ui| {
                                ui.label(RichText::new(icon).size(20.0).color(kit::accent(ui).1));
                                ui.label(RichText::new(n.to_string()).size(22.0).strong());
                                ui.label(RichText::new(label).color(kit::weak(ui)));
                            });
                        });
                }
            });
            ui.add_space(18.0);
            ui.horizontal(|ui| {
                if kit::primary_button(ui, format!("{}  Play", icons::PLAY))
                    .on_hover_text(format!("Build, install and start {} (F5)", info.game_name))
                    .clicked()
                {
                    actions.push(Action::Run(JobKind::Play { force: false }));
                }
                if ui.button(format!("{}  Build", icons::HAMMER)).clicked() {
                    actions.push(Action::Run(JobKind::Build));
                }
                if let Some(doc) = ws.documents().next()
                    && ui
                        .button(format!("{}  Open {}", icons::FILE_CODE, doc.path.display()))
                        .clicked()
                {
                    actions.push(Action::Open(crate::layout::SceneTab::code(&doc.path)));
                }
            });
            ui.add_space(22.0);
            kit::section_header(ui, "Tips");
            for tip in [
                "Double-click an item in the Hierarchy to open its editor; right-click a group to create one.",
                "Ctrl+S saves the current file, Ctrl+Shift+S all files. Unsaved items show a dot.",
                "Files on disk are the truth: edits in VS Code show up here as you save them.",
                "F5 builds, installs and starts the game; errors show in the Console with Go to.",
            ] {
                ui.label(RichText::new(format!("{}  {tip}", icons::INFO)).color(kit::weak(ui)));
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn apply(old: &str, op: EditOp) -> String {
        let EditOp::ReplaceText {
            start, end, text, ..
        } = op
        else {
            panic!()
        };
        format!("{}{}{}", &old[..start as usize], text, &old[end as usize..])
    }

    #[test]
    fn minimal_edit_replaces_only_the_change() {
        let f = Path::new("a.march");
        assert_eq!(minimal_edit(f, "abc", "abc"), None);
        let op = minimal_edit(f, "time = 70 days", "time = 35 days").unwrap();
        assert_eq!(
            op,
            EditOp::ReplaceText {
                file: f.into(),
                start: 7,
                end: 9,
                text: "35".into()
            }
        );
        for (old, new) in [
            ("aaa", "aaaa"),
            ("aaaa", "aa"),
            ("", "x"),
            ("é✓", "é✗"),
            ("xé", "é"),
        ] {
            assert_eq!(
                apply(old, minimal_edit(f, old, new).unwrap()),
                new,
                "{old} → {new}"
            );
        }
    }
}
