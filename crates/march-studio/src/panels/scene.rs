//! The scene area's own tabs: the Start overview and the code editor tab
//! (a whole `.march` file; edits go to the document model as text edits,
//! so undo, saving and conflicts work the same as for visual edits).

use crate::actions::Action;
use crate::icons;
use crate::jobs::JobKind;
use crate::kit;
use crate::packs::StudioPackInfo;
use crate::seams::Workspace;
use egui::text::{CCursor, CCursorRange, LayoutJob};
use egui::{FontId, RichText, Ui};
use march_diagnostics::Severity;
use march_edit::EditOp;
use march_studio_ui::highlight::CodeDiagnostic;
use march_studio_ui::map_highlight::{FilterPreview, Preview, filter_preview};
use march_studio_ui::maplit::{
    MapLiteral, Names, TagOracle, find_literals, insert_request, repick_request,
};
use march_studio_ui::widgets::{MAP_GUTTER, MapAction, map_marks};
use march_studio_ui::{MapHighlight, Picker};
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

/// MARCH syntax colouring from the real lexer, in the theme's code
/// colours; `diags` are underlined.
pub fn highlight(ui: &Ui, text: &str, diags: &[CodeDiagnostic]) -> LayoutJob {
    let theme = march_studio_ui::Theme::current(ui.ctx());
    let font = FontId::monospace(theme.metrics.code_size);
    march_studio_ui::highlight::layout_job(text, &theme, font, diags)
}

/// The live check's diagnostics of `file` as code-box marks, when the check
/// saw the document's current text.
pub fn live_marks(ws: &Workspace, file: &Path) -> Vec<CodeDiagnostic> {
    let (Some(doc), Some(snap)) = (ws.document(file), ws.latest_check()) else {
        return Vec::new();
    };
    if doc.version > snap.version {
        return Vec::new();
    }
    snap.diagnostics
        .iter()
        .filter(|(f, _)| f == file)
        .filter_map(|(_, d)| {
            let span = d.primary.span;
            let range = span.start as usize..(span.end as usize).max(span.start as usize + 1);
            match d.severity {
                Severity::Error => Some(CodeDiagnostic::error(range, d.message.clone())),
                Severity::Warning => Some(CodeDiagnostic::warning(range, d.message.clone())),
                _ => None,
            }
        })
        .collect()
}

/// The map literals of a file's text, for one document and check version.
struct LiteralMemo {
    key: (u64, Option<u64>),
    literals: Vec<MapLiteral>,
}

/// Map literals of `file` (whose current text is `text`). Tags are told
/// apart from other identifiers by the latest check when it saw this text,
/// else by the game's tag list.
pub fn map_literals(ws: &Workspace, file: &Path, text: &str) -> Vec<MapLiteral> {
    let snap = ws.latest_check();
    let game = snap.as_ref().and_then(|s| s.game.clone());
    let mut tags = TagOracle::heuristic().with_game(game.as_deref());
    let current = ws.document(file).is_some_and(|d| d.text == text);
    if let Some(s) = &snap
        && let Some(out) = &s.output
        && current
        && ws.document(file).is_some_and(|d| d.version <= s.version)
    {
        tags = tags.with_check(out, file, 0, text.len());
    }
    find_literals(text, &tags)
}

#[derive(Default)]
pub struct CodeTabs {
    buffers: HashMap<PathBuf, String>,
    literals: HashMap<PathBuf, LiteralMemo>,
    /// Put the cursor here on the next frame the tab is drawn.
    pub goto: Option<(PathBuf, u32)>,
    /// The `where` filter under the cursor (filter preview) and the file
    /// it is in; its highlight is the one this tab put on the map.
    preview: Option<(PathBuf, FilterPreview)>,
}

impl CodeTabs {
    pub fn forget(&mut self, file: &Path) {
        self.buffers.remove(file);
        self.literals.remove(file);
    }

    pub fn ui(
        &mut self,
        ui: &mut Ui,
        file: &Path,
        ws: &Workspace,
        picker: &mut Picker,
        map_highlight: &mut MapHighlight,
        actions: &mut Vec<Action>,
    ) {
        if let Some((f, p)) = &self.preview
            && f == file
        {
            filter_bar(ui, p, map_highlight);
        }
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
        // Errors are underlined while the text is what was checked.
        let marks = if *buffer == doc.text {
            live_marks(ws, file)
        } else {
            Vec::new()
        };
        let mut layouter = |ui: &Ui, text: &dyn egui::TextBuffer, wrap: f32| {
            let mut job = highlight(ui, text.as_str(), &marks);
            job.wrap.max_width = wrap;
            ui.fonts_mut(|f| f.layout_job(job))
        };
        // Map literals, while the buffer is the document.
        let key = (doc.version, ws.latest_check().map(|s| s.version));
        let synced = *buffer == doc.text;
        let names = ws
            .latest_check()
            .and_then(|s| s.game.clone())
            .map_or_else(|| Names::cached(None), |g| Names::cached(Some(&g)));
        if synced && self.literals.get(file).is_none_or(|m| m.key != key) {
            let literals = map_literals(ws, file, &doc.text);
            self.literals
                .insert(file.to_owned(), LiteralMemo { key, literals });
        }
        let literals: &[MapLiteral] = match self.literals.get(file) {
            Some(m) if synced => &m.literals,
            _ => &[],
        };
        let id = egui::Id::unique(("code-tab", file));
        let goto = self.goto.take_if(|(f, _)| f == file);
        let mut cursor = None;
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
                                .font(FontId::monospace(
                                    march_studio_ui::Theme::current(ui.ctx()).metrics.code_size,
                                ))
                                .color(kit::weak(ui).gamma_multiply(0.6)),
                        )
                        .selectable(false),
                    );
                    // The map icons' column.
                    let (gutter, _) =
                        ui.allocate_exact_size(egui::vec2(MAP_GUTTER, 1.0), egui::Sense::hover());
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
                    } else if synced {
                        let strip = egui::Rect::from_x_y_ranges(
                            gutter.x_range(),
                            out.response.rect.y_range(),
                        );
                        let text = doc.text.as_str();
                        match map_marks(ui, &out, Some(strip), text, literals, &names, true) {
                            Some(MapAction::Pick(i)) => {
                                picker.request(repick_request(file, text, 0, &literals[i]))
                            }
                            Some(MapAction::Insert(kind, at)) => {
                                picker.request(insert_request(file, text, 0, at, kind))
                            }
                            None => {}
                        }
                    }
                    if let Some(range) = out.cursor_range {
                        let chars = range.primary.index.0;
                        let byte = buffer
                            .char_indices()
                            .nth(chars)
                            .map_or(buffer.len(), |(i, _)| i);
                        cursor = Some(byte as u32);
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
        if let Some(offset) = cursor {
            self.follow_cursor(ui, ws, file, offset, map_highlight);
        }
    }

    /// Updates the filter preview for the cursor at byte `offset`: the
    /// map highlights what the `where` under it keeps (as the last check
    /// evaluated it); leaving the loop clears what this tab highlighted.
    fn follow_cursor(
        &mut self,
        ui: &Ui,
        ws: &Workspace,
        file: &Path,
        offset: u32,
        highlight: &mut MapHighlight,
    ) {
        match filter_preview(ws, file, offset) {
            Preview::Stale => {}
            Preview::Filter(p) => {
                if self.preview.as_ref() != Some(&(file.to_owned(), p.clone())) {
                    highlight.set(Some(p.highlight.clone()));
                    self.preview = Some((file.to_owned(), p));
                    ui.ctx().request_repaint();
                }
            }
            Preview::Nothing => {
                if let Some((_, old)) = self.preview.take() {
                    // Only clear what this tab put there.
                    if highlight.get() == Some(&old.highlight) {
                        highlight.clear();
                    }
                    ui.ctx().request_repaint();
                }
            }
        }
    }
}

/// The bar above a code tab while the cursor is in a `for … where` over
/// game objects: the filter, how many objects it keeps, "Show on map".
fn filter_bar(ui: &mut Ui, p: &FilterPreview, highlight: &mut MapHighlight) {
    let theme = march_studio_ui::Theme::current(ui.ctx());
    egui::Frame::new()
        .fill(theme.palette.bg_surface)
        .stroke(egui::Stroke::new(1.0, theme.palette.border))
        .corner_radius(theme.radius_small())
        .inner_margin(egui::Margin::symmetric(8, 4))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(march_studio_ui::icons::FUNNEL).color(kit::accent(ui).1));
                ui.label(
                    RichText::new(&p.highlight.label)
                        .strong()
                        .color(theme.palette.text),
                );
                ui.add(
                    egui::Label::new(
                        RichText::new(format!("where ({})", p.filter))
                            .font(theme.code_font())
                            .color(kit::weak(ui)),
                    )
                    .truncate(),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .button(format!(
                            "{}  Show on map",
                            march_studio_ui::icons::MAP_TRIFOLD
                        ))
                        .on_hover_text("Open the Map tab and frame what this filter keeps")
                        .clicked()
                    {
                        highlight.set(Some(p.highlight.clone()));
                        highlight.show_on_map();
                    }
                    if let Some(n) = &p.highlight.note {
                        ui.label(RichText::new(icons::INFO).color(kit::weak(ui)))
                            .on_hover_text(n);
                    }
                });
            });
        });
    ui.add_space(4.0);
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
            ui.set_max_width(720.0);
            let heading = march_studio_ui::Theme::current(ui.ctx()).heading_font(26.0);
            ui.label(RichText::new(name).font(heading));
            ui.label(
                RichText::new(ws.root().display().to_string())
                    .color(kit::weak(ui))
                    .size(12.0),
            );
            ui.add_space(16.0);
            // One card per content type, as many per line as fit (labels
            // never break inside a word).
            let count = |kw: &str| decls.iter().filter(|d| d.keyword == kw).count();
            let mut stats: Vec<(String, usize, &str)> = info
                .groups
                .iter()
                .map(|g| (g.label.to_owned(), count(g.keyword), g.icon))
                .collect();
            stats.push(("Source files".into(), ws.documents().count(), icons::FILE_CODE));
            const CARD: f32 = 108.0;
            const GAP: f32 = 8.0;
            let per_line = (((ui.available_width() + GAP) / (CARD + GAP)) as usize).max(1);
            for line in stats.chunks(per_line) {
                let used = line.len() as f32 * (CARD + GAP) - GAP;
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = GAP;
                    ui.add_space(((ui.available_width() - used) / 2.0).max(0.0));
                    for (label, n, icon) in line {
                        egui::Frame::group(ui.style())
                            .fill(ui.visuals().extreme_bg_color)
                            .inner_margin(egui::Margin::symmetric(6, 12))
                            .show(ui, |ui| {
                                ui.set_width(CARD - 14.0);
                                ui.vertical_centered(|ui| {
                                    ui.label(
                                        RichText::new(*icon).size(20.0).color(kit::accent(ui).1),
                                    );
                                    ui.label(RichText::new(n.to_string()).size(22.0).strong());
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(label.as_str())
                                                .size(12.0)
                                                .color(kit::weak(ui)),
                                        )
                                        .truncate(),
                                    );
                                });
                            });
                    }
                });
                ui.add_space(GAP);
            }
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
                let main = ws
                    .documents()
                    .find(|d| d.path == Path::new("src/main.march"))
                    .or_else(|| ws.documents().next());
                if let Some(doc) = main
                    && ui
                        .button(format!("{}  Open {}", icons::FILE_CODE, doc.path.display()))
                        .clicked()
                {
                    actions.push(Action::Open(crate::layout::SceneTab::code(&doc.path)));
                }
            });
            ui.add_space(22.0);
            kit::section_header(ui, "Tips");
            ui.add_space(4.0);
            // A left-aligned list in the centred column.
            ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                for tip in [
                    "Double-click an item in the Hierarchy to open its editor; right-click a group to create one.",
                    "Ctrl+S saves the current file, Ctrl+Shift+S all files. Unsaved items show a dot.",
                    "Files on disk are the truth: edits in VS Code show up here as you save them.",
                    "F5 builds, installs and starts the game; errors show in the Console with Go to.",
                ] {
                    ui.horizontal_top(|ui| {
                        ui.label(RichText::new(icons::INFO).color(kit::accent(ui).1));
                        ui.add(egui::Label::new(RichText::new(tip).color(kit::weak(ui))).wrap());
                    });
                    ui.add_space(2.0);
                }
            });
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
