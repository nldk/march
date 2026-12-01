//! Stand-ins for the Inspector (track 4), focus tree editor (track 5) and
//! event editor (track 6): they show what the declaration is and its MARCH
//! code, read-only, so the shell is usable until the real views land.

use crate::icons;
use crate::kit;
use crate::layout::SceneKind;
use crate::seams::ViewCx;
use egui::{RichText, Ui};
use march_edit::{DeclInfo, DeclPath};
use march_studio_ui::Selection;

#[derive(Default)]
pub struct Views {
    _private: (),
}

fn decl_text(cx: &ViewCx<'_>, info: &DeclInfo) -> String {
    cx.ws
        .document(&info.path.file)
        .and_then(|d| {
            d.text
                .get(info.span.start as usize..info.span.end as usize)
                .map(str::to_owned)
        })
        .unwrap_or_default()
}

fn find(cx: &ViewCx<'_>, path: &DeclPath) -> Option<DeclInfo> {
    cx.ws.decls().into_iter().find(|d| &d.path == path)
}

impl Views {
    pub fn inspector_ui(&mut self, ui: &mut Ui, cx: &mut ViewCx<'_>) {
        match cx.selection.clone() {
            Selection::Decl(path) => match find(cx, &path) {
                Some(info) => {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(icons::CUBE)
                                .size(20.0)
                                .color(kit::accent(ui).1),
                        );
                        ui.vertical(|ui| {
                            ui.label(RichText::new(&info.name).size(16.0).strong());
                            ui.label(RichText::new(&info.keyword).color(kit::weak(ui)));
                        });
                    });
                    ui.add_space(6.0);
                    egui::Grid::new("inspector-facts")
                        .num_columns(2)
                        .spacing([12.0, 6.0])
                        .show(ui, |ui| {
                            kit::field_row(ui, "File", |ui| {
                                ui.label(info.path.file.display().to_string());
                            });
                            if let Some(id) = &info.generated_id {
                                kit::field_row(ui, "Game ID", |ui| {
                                    ui.monospace(id);
                                });
                            }
                            if info.read_only {
                                kit::field_row(ui, "Source", |ui| {
                                    ui.label("generated (read-only)");
                                });
                            }
                        });
                    ui.add_space(8.0);
                    kit::section_header(ui, "MARCH");
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        kit::code_view(ui, &decl_text(cx, &info));
                    });
                }
                None => kit::empty_state(
                    ui,
                    icons::WARNING,
                    "Not found",
                    "The selected declaration is no longer in the project.",
                ),
            },
            Selection::File(file) => {
                let doc = cx.ws.document(&file);
                ui.label(
                    RichText::new(file.display().to_string())
                        .size(15.0)
                        .strong(),
                );
                if let Some(doc) = doc {
                    ui.label(
                        RichText::new(format!(
                            "{} lines{}",
                            doc.text.lines().count(),
                            if doc.dirty { " · unsaved changes" } else { "" }
                        ))
                        .color(kit::weak(ui)),
                    );
                }
            }
            Selection::None => kit::empty_state(
                ui,
                icons::SLIDERS,
                "Nothing selected",
                "Select a declaration in the Hierarchy to see its properties.",
            ),
        }
    }

    pub fn scene_ui(&mut self, ui: &mut Ui, cx: &mut ViewCx<'_>, kind: SceneKind, decl: &DeclPath) {
        let Some(info) = find(cx, decl) else {
            kit::empty_state(
                ui,
                icons::WARNING,
                "Not found",
                "This declaration is no longer in the project.",
            );
            return;
        };
        let (icon, what) = match kind {
            SceneKind::FocusTree => (icons::TREE_STRUCTURE, "focus tree editor"),
            _ => (icons::NEWSPAPER, "event editor"),
        };
        ui.horizontal(|ui| {
            ui.label(RichText::new(icon).size(18.0).color(kit::accent(ui).1));
            ui.label(RichText::new(&info.name).size(16.0).strong());
        });
        ui.label(
            RichText::new(format!(
                "The visual {what} is not part of this build yet; this is the declaration's MARCH code."
            ))
            .color(kit::weak(ui)),
        );
        ui.add_space(6.0);
        egui::ScrollArea::both().show(ui, |ui| kit::code_view(ui, &decl_text(cx, &info)));
    }

    pub fn forget(&mut self, _decl: &DeclPath) {}
}
