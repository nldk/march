//! Stand-in for the Inspector (Studio track 4): what the selected
//! declaration is and its MARCH code, read-only, until the schema-driven
//! Inspector lands. Same signature as `march_studio_inspector::Inspector`.

use crate::icons;
use crate::kit;
use egui::{RichText, Ui};
use march_edit::{DeclInfo, DeclPath, Workspace};
use march_studio_ui::{Selection, StudioCtx};

#[derive(Default)]
pub struct Inspector {
    _private: (),
}

fn decl_text(ws: &Workspace, info: &DeclInfo) -> String {
    ws.document(&info.path.file)
        .and_then(|d| {
            d.text
                .get(info.span.start as usize..info.span.end as usize)
                .map(str::to_owned)
        })
        .unwrap_or_default()
}

fn find(ws: &Workspace, path: &DeclPath) -> Option<DeclInfo> {
    ws.decls().into_iter().find(|d| &d.path == path)
}

impl Inspector {
    pub fn ui(&mut self, ui: &mut Ui, cx: &mut StudioCtx) {
        match cx.selection.clone() {
            Selection::Decl(path) => match find(cx.ws, &path) {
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
                                    ui.label("read-only");
                                });
                            }
                        });
                    ui.add_space(8.0);
                    kit::section_header(ui, "MARCH");
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        kit::code_view(ui, &decl_text(cx.ws, &info));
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
                ui.label(
                    RichText::new(file.display().to_string())
                        .size(15.0)
                        .strong(),
                );
                if let Some(doc) = cx.ws.document(&file) {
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
}
