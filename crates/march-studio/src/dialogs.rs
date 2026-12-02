//! Modal dialogs and small windows: folder picker, new project, settings,
//! new declaration name, unsaved changes on close, external change
//! conflict, replacing a mod folder MARCH did not install.

use crate::close::{CloseGuard, CloseState};
use crate::conflict::{DiffTag, line_diff};
use crate::icons;
use crate::kit;
use crate::settings::{Settings, ThemeChoice};
use egui::{Color32, RichText, Ui};
use std::path::{Path, PathBuf};

fn modal<R>(ctx: &egui::Context, id: &str, width: f32, body: impl FnOnce(&mut Ui) -> R) -> R {
    egui::Modal::new(egui::Id::unique(("march-studio-modal", id)))
        // A clear dim behind dialogs: they ask before anything else goes on.
        .backdrop_color(Color32::from_black_alpha(150))
        .frame(
            egui::Frame::popup(&ctx.global_style()).inner_margin(egui::Margin::symmetric(20, 16)),
        )
        .show(ctx, |ui| {
            ui.set_width(width);
            body(ui)
        })
        .inner
}

fn title(ui: &mut Ui, icon: &str, text: &str) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(icon).size(20.0).color(kit::accent(ui).1));
        ui.label(RichText::new(text).size(17.0).strong());
    });
    ui.add_space(6.0);
}

fn buttons_right(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    ui.add_space(10.0);
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), add);
}

// ---------------------------------------------------------------------------
// Folder picker (no native dialog dependency: works the same everywhere)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PickFor {
    OpenProject,
    NewProjectLocation,
    GameDir,
    ModDir,
}

#[derive(Debug, Clone)]
pub struct FolderPicker {
    pub purpose: PickFor,
    pub dir: PathBuf,
    typed: String,
}

impl FolderPicker {
    pub fn new(purpose: PickFor, start: Option<&Path>) -> FolderPicker {
        let dir = start
            .filter(|p| p.is_dir())
            .map(Path::to_owned)
            .or_else(home_dir)
            .unwrap_or_else(|| PathBuf::from("/"));
        FolderPicker {
            purpose,
            typed: dir.display().to_string(),
            dir,
        }
    }
}

pub fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
}

/// Subfolders of `dir` (hidden ones last), sorted.
fn subfolders(dir: &Path) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|r| {
            r.flatten()
                .map(|e| e.path())
                .filter(|p| p.is_dir())
                .collect()
        })
        .unwrap_or_default();
    out.sort_by_key(|p| {
        let name = p
            .file_name()
            .map(|n| n.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        (name.starts_with('.'), name)
    });
    out
}

/// `Some(Some(dir))` chosen, `Some(None)` cancelled, `None` still open.
pub fn folder_picker(ctx: &egui::Context, p: &mut FolderPicker) -> Option<Option<PathBuf>> {
    let heading = match p.purpose {
        PickFor::OpenProject => "Open a project",
        PickFor::NewProjectLocation => "Where to create the project",
        PickFor::GameDir => "Game folder",
        PickFor::ModDir => "Mod folder",
    };
    modal(ctx, "folder-picker", 560.0, |ui| {
        title(ui, icons::FOLDER_OPEN, heading);
        let mut result = None;
        ui.horizontal(|ui| {
            if kit::icon_button(
                ui,
                icons::ARROW_UP,
                "Parent folder",
                p.dir.parent().is_some(),
            )
            .clicked()
                && let Some(parent) = p.dir.parent()
            {
                p.dir = parent.to_owned();
                p.typed = p.dir.display().to_string();
            }
            if kit::icon_button(ui, icons::HOUSE, "Home folder", true).clicked()
                && let Some(home) = home_dir()
            {
                p.dir = home;
                p.typed = p.dir.display().to_string();
            }
            let r = ui.add(egui::TextEdit::singleline(&mut p.typed).desired_width(f32::INFINITY));
            if r.lost_focus() && Path::new(&p.typed).is_dir() {
                p.dir = PathBuf::from(&p.typed);
            }
        });
        ui.add_space(4.0);
        egui::Frame::new()
            .fill(ui.visuals().extreme_bg_color)
            .corner_radius(ui.visuals().widgets.inactive.corner_radius)
            .inner_margin(4)
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .max_height(300.0)
                    .min_scrolled_height(300.0)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        let dirs = subfolders(&p.dir);
                        if dirs.is_empty() {
                            ui.label(RichText::new("No folders here").color(kit::weak(ui)));
                        }
                        for d in dirs {
                            let name = d
                                .file_name()
                                .map(|n| n.to_string_lossy().into_owned())
                                .unwrap_or_default();
                            let project = d.join("mod.toml").is_file();
                            let icon = if project {
                                icons::PACKAGE
                            } else {
                                icons::FOLDER
                            };
                            let badge = project.then_some("project");
                            let r = kit::list_row(ui, 0.0, false, icon, &name, badge, false);
                            if r.double_clicked() && project && p.purpose == PickFor::OpenProject {
                                result = Some(Some(d.clone()));
                            } else if r.clicked() || r.double_clicked() {
                                p.dir = d.clone();
                                p.typed = d.display().to_string();
                            }
                        }
                    });
            });
        let here_is_project = p.dir.join("mod.toml").is_file();
        if p.purpose == PickFor::OpenProject {
            ui.add_space(4.0);
            ui.label(
                RichText::new(if here_is_project {
                    format!("{} This folder is a MARCH project.", icons::CHECK_CIRCLE)
                } else {
                    "Choose a folder with a mod.toml.".to_owned()
                })
                .color(kit::weak(ui)),
            );
        }
        buttons_right(ui, |ui| {
            let ok = match p.purpose {
                PickFor::OpenProject => here_is_project,
                _ => p.dir.is_dir(),
            };
            let label = match p.purpose {
                PickFor::OpenProject => "Open",
                _ => "Choose",
            };
            if ui.add_enabled(ok, egui::Button::new(label)).clicked() {
                result = Some(Some(p.dir.clone()));
            }
            if ui.button("Cancel").clicked() {
                result = Some(None);
            }
        });
        result
    })
}

// ---------------------------------------------------------------------------
// New project
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default)]
pub struct NewProjectForm {
    pub name: String,
    pub location: String,
    pub game: usize,
    pub error: Option<String>,
}

pub enum NewProjectAnswer {
    Create { path: PathBuf, game: usize },
    Browse,
    Cancel,
}

pub fn new_project(
    ctx: &egui::Context,
    f: &mut NewProjectForm,
    games: &[&str],
) -> Option<NewProjectAnswer> {
    modal(ctx, "new-project", 480.0, |ui| {
        title(ui, icons::FOLDER_PLUS, "New project");
        let mut answer = None;
        egui::Grid::new("new-project-grid")
            .num_columns(2)
            .spacing([12.0, 8.0])
            .show(ui, |ui| {
                kit::field_row(ui, "Name", |ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut f.name)
                            .hint_text("Belgium Rework")
                            .desired_width(300.0),
                    )
                    .request_focus_once();
                });
                kit::field_row(ui, "Location", |ui| {
                    ui.horizontal(|ui| {
                        ui.add(egui::TextEdit::singleline(&mut f.location).desired_width(254.0));
                        if ui
                            .button(icons::FOLDER_OPEN)
                            .on_hover_text("Choose a folder")
                            .clicked()
                        {
                            answer = Some(NewProjectAnswer::Browse);
                        }
                    });
                });
                if games.len() > 1 {
                    kit::field_row(ui, "Game", |ui| {
                        egui::ComboBox::from_id_salt("new-project-game")
                            .selected_text(games[f.game.min(games.len() - 1)])
                            .show_ui(ui, |ui| {
                                for (i, g) in games.iter().enumerate() {
                                    ui.selectable_value(&mut f.game, i, *g);
                                }
                            });
                    });
                }
            });
        let name = f.name.trim();
        let path = Path::new(f.location.trim()).join(name);
        ui.add_space(6.0);
        if !name.is_empty() {
            ui.label(
                RichText::new(format!(
                    "Creates {} with mod id `{}`.",
                    path.display(),
                    march_build::new::derive_mod_id(name)
                ))
                .color(kit::weak(ui)),
            );
        }
        if let Some(e) = &f.error {
            ui.colored_label(ui.visuals().error_fg_color, e);
        }
        buttons_right(ui, |ui| {
            let ok = !name.is_empty() && Path::new(f.location.trim()).is_dir();
            if ui
                .add_enabled(ok, egui::Button::new(RichText::new("Create").strong()))
                .clicked()
            {
                answer = Some(NewProjectAnswer::Create {
                    path: path.clone(),
                    game: f.game,
                });
            }
            if ui.button("Cancel").clicked() {
                answer = Some(NewProjectAnswer::Cancel);
            }
        });
        answer
    })
}

trait FocusOnce {
    fn request_focus_once(self) -> Self;
}

impl FocusOnce for egui::Response {
    /// Focus the field when the dialog opens (first frame it exists).
    fn request_focus_once(self) -> Self {
        let key = self.id.with("focused-once");
        let first = self.ctx.data_mut(|d| {
            let seen = d.get_temp::<bool>(key).unwrap_or(false);
            d.insert_temp(key, true);
            !seen
        });
        if first {
            self.request_focus();
        }
        self
    }
}

// ---------------------------------------------------------------------------
// New declaration name
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct NewDeclPrompt {
    pub keyword: String,
    pub noun: String,
    pub template: String,
    pub file: PathBuf,
    /// The declaration it goes in (`None`: top level of `file`).
    pub parent: Option<march_edit::DeclPath>,
    pub name: String,
    pub error: Option<String>,
}

/// A MARCH identifier: letter or `_`, then letters, digits, `_`.
pub fn valid_ident(name: &str) -> bool {
    let mut chars = name.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// `Some(true)` create, `Some(false)` cancel.
pub fn new_decl(ctx: &egui::Context, p: &mut NewDeclPrompt) -> Option<bool> {
    modal(ctx, "new-decl", 380.0, |ui| {
        title(ui, icons::PLUS, &format!("New {}", p.noun));
        let mut answer = None;
        let r = ui
            .add(
                egui::TextEdit::singleline(&mut p.name)
                    .hint_text("Name (letters, digits, _)")
                    .desired_width(f32::INFINITY),
            )
            .request_focus_once();
        if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
            answer = Some(true);
        }
        let place = match p.parent.as_ref().and_then(|d| d.segments.last()) {
            Some((keyword, name)) => format!("Added to {keyword} {name} in {}", p.file.display()),
            None => format!("Added to {}", p.file.display()),
        };
        ui.label(RichText::new(place).color(kit::weak(ui)));
        if let Some(e) = &p.error {
            ui.colored_label(ui.visuals().error_fg_color, e);
        }
        buttons_right(ui, |ui| {
            if ui
                .add_enabled(valid_ident(p.name.trim()), egui::Button::new("Create"))
                .clicked()
            {
                answer = Some(true);
            }
            if ui.button("Cancel").clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                answer = Some(false);
            }
        });
        answer
    })
}

// ---------------------------------------------------------------------------
// Unsaved changes, conflicts, foreign mod folder
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CloseAnswer {
    SaveAll,
    Discard,
    Cancel,
}

pub fn close_prompt(
    ctx: &egui::Context,
    guard: &CloseGuard,
    dirty: &[PathBuf],
    closing_window: bool,
) -> Option<CloseAnswer> {
    modal(ctx, "close", 440.0, |ui| {
        title(ui, icons::FLOPPY_DISK, "Save changes?");
        let n = dirty.len();
        ui.label(format!(
            "{} {} unsaved changes. Save {} before {}?",
            n,
            if n == 1 { "file has" } else { "files have" },
            if n == 1 { "it" } else { "them" },
            if closing_window {
                "closing"
            } else {
                "closing the project"
            }
        ));
        for f in dirty.iter().take(6) {
            ui.label(
                RichText::new(format!("  {}  {}", icons::FILE_CODE, f.display()))
                    .color(kit::weak(ui)),
            );
        }
        if let CloseState::Failed(e) = guard.state() {
            ui.add_space(4.0);
            ui.colored_label(ui.visuals().error_fg_color, format!("Could not save: {e}"));
        }
        let mut answer = None;
        buttons_right(ui, |ui| {
            if kit::primary_button(ui, "Save all").clicked() {
                answer = Some(CloseAnswer::SaveAll);
            }
            if ui.button("Don't save").clicked() {
                answer = Some(CloseAnswer::Discard);
            }
            if ui.button("Cancel").clicked() {
                answer = Some(CloseAnswer::Cancel);
            }
        });
        answer
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConflictAnswer {
    KeepMine,
    LoadFile,
    ToggleDiff,
}

pub fn conflict(
    ctx: &egui::Context,
    file: &Path,
    mine: &str,
    // `None`: the file was deleted on disk.
    disk: Option<&str>,
    show_diff: bool,
    more: usize,
) -> Option<ConflictAnswer> {
    modal(
        ctx,
        "conflict",
        if show_diff { 720.0 } else { 460.0 },
        |ui| {
            title(ui, icons::WARNING, "Changed on disk");
            ui.label(format!(
                "{} was {} outside the Studio, and you have unsaved changes to it here.",
                file.display(),
                if disk.is_some() { "changed" } else { "deleted" }
            ));
            if more > 0 {
                ui.label(
                    RichText::new(format!("{more} more file(s) after this one."))
                        .color(kit::weak(ui)),
                );
            }
            if show_diff {
                ui.add_space(6.0);
                egui::Frame::new()
                    .fill(ui.visuals().code_bg_color)
                    .inner_margin(6)
                    .show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        egui::ScrollArea::both().max_height(360.0).show(ui, |ui| {
                            ui.set_min_width(ui.available_width());
                            for line in line_diff(mine, disk.unwrap_or("")) {
                                let (sign, colour) = match line.tag {
                                    DiffTag::Same => (" ", kit::weak(ui)),
                                    DiffTag::Mine => ("+", Color32::from_rgb(0x8f, 0xc0, 0x7a)),
                                    DiffTag::Disk => ("-", ui.visuals().error_fg_color),
                                };
                                ui.label(
                                    RichText::new(format!("{sign} {}", line.text))
                                        .monospace()
                                        .color(colour),
                                );
                            }
                        });
                    });
                ui.label(
                    RichText::new("+ your changes in the Studio   - the file on disk")
                        .color(kit::weak(ui))
                        .size(11.5),
                );
            }
            let mut answer = None;
            buttons_right(ui, |ui| {
                if kit::primary_button(ui, "Keep my changes")
                    .on_hover_text("The next save overwrites the file on disk")
                    .clicked()
                {
                    answer = Some(ConflictAnswer::KeepMine);
                }
                if ui
                    .button("Load the file")
                    .on_hover_text("Discard your changes to this file")
                    .clicked()
                {
                    answer = Some(ConflictAnswer::LoadFile);
                }
                if ui
                    .button(if show_diff { "Hide diff" } else { "Show diff" })
                    .clicked()
                {
                    answer = Some(ConflictAnswer::ToggleDiff);
                }
            });
            answer
        },
    )
}

/// `Some(true)`: replace it (install with force).
pub fn force_prompt(ctx: &egui::Context, paths: &[PathBuf]) -> Option<bool> {
    modal(ctx, "force", 480.0, |ui| {
        title(ui, icons::WARNING, "Replace this mod folder?");
        ui.label("Installing would replace files that MARCH did not install:");
        for p in paths {
            ui.label(
                RichText::new(format!("  {}", p.display()))
                    .monospace()
                    .color(kit::weak(ui)),
            );
        }
        ui.label("Their contents are deleted. Rename the mod (id in mod.toml) instead if they belong to another mod.");
        let mut answer = None;
        buttons_right(ui, |ui| {
            let danger = ui.visuals().error_fg_color;
            if ui
                .add(
                    egui::Button::new(RichText::new("Replace and play").color(Color32::WHITE))
                        .fill(danger.gamma_multiply(0.8)),
                )
                .clicked()
            {
                answer = Some(true);
            }
            if ui.button("Cancel").clicked() {
                answer = Some(false);
            }
        });
        answer
    })
}

// ---------------------------------------------------------------------------
// Settings
// ---------------------------------------------------------------------------

pub enum SettingsRequest {
    PickGameDir,
    PickModDir,
}

fn theme_card(
    ui: &mut Ui,
    current: &mut ThemeChoice,
    choice: ThemeChoice,
    colours: [Color32; 3],
    blurb: &str,
) {
    let selected = *current == choice;
    let stroke = if selected {
        egui::Stroke::new(2.0, kit::accent(ui).1)
    } else {
        ui.visuals().widgets.noninteractive.bg_stroke
    };
    let r = egui::Frame::new()
        .stroke(stroke)
        .corner_radius(6)
        .inner_margin(8)
        .show(ui, |ui| {
            ui.set_width(170.0);
            ui.vertical(|ui| {
                let (rect, _) =
                    ui.allocate_exact_size(egui::vec2(170.0, 46.0), egui::Sense::hover());
                let p = ui.painter();
                p.rect_filled(rect, 4.0, colours[0]);
                let side = egui::Rect::from_min_size(
                    rect.min + egui::vec2(6.0, 6.0),
                    egui::vec2(44.0, 34.0),
                );
                p.rect_filled(side, 3.0, colours[1]);
                let btn = egui::Rect::from_min_size(
                    rect.min + egui::vec2(60.0, 8.0),
                    egui::vec2(46.0, 14.0),
                );
                p.rect_filled(btn, 3.0, colours[2]);
                ui.label(RichText::new(choice.label()).strong());
                ui.label(RichText::new(blurb).size(11.5).color(kit::weak(ui)));
            });
        })
        .response
        .interact(egui::Sense::click());
    if r.clicked() {
        *current = choice;
    }
}

/// The Settings window; `detected_*` are shown as defaults.
pub fn settings_window(
    ctx: &egui::Context,
    open: &mut bool,
    s: &mut Settings,
    detected_game: Option<&Path>,
    default_mod_dir: Option<&Path>,
) -> Option<SettingsRequest> {
    let mut request = None;
    egui::Window::new(RichText::new(format!("{}  Settings", icons::GEAR_SIX)).strong())
        .open(open)
        .collapsible(false)
        .resizable(false)
        .default_width(440.0)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .show(ctx, |ui| {
            kit::section_header(ui, "Theme");
            ui.horizontal(|ui| {
                let hex = |v: u32| Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8);
                theme_card(
                    ui,
                    &mut s.theme,
                    ThemeChoice::Wartime,
                    [hex(0x1f1d17), hex(0x2f2b20), hex(0x8a6d2f)],
                    "Olive and brass, like the game",
                );
                theme_card(
                    ui,
                    &mut s.theme,
                    ThemeChoice::Slate,
                    [hex(0x1b1e24), hex(0x2a2f38), hex(0x2d6cdf)],
                    "Calm grey, modern IDE",
                );
            });
            kit::section_header(ui, "Folders");
            let mut folder = |ui: &mut Ui,
                              label: &str,
                              value: &mut Option<PathBuf>,
                              default: Option<&Path>,
                              pick: SettingsRequest| {
                ui.label(label);
                ui.horizontal(|ui| {
                    let mut text = value
                        .as_ref()
                        .map(|p| p.display().to_string())
                        .unwrap_or_default();
                    let hint = default.map_or("not found".to_owned(), |d| {
                        format!("{} (detected)", d.display())
                    });
                    if ui
                        .add(
                            egui::TextEdit::singleline(&mut text)
                                .hint_text(hint)
                                .desired_width(330.0),
                        )
                        .changed()
                    {
                        *value = (!text.trim().is_empty()).then(|| PathBuf::from(text.trim()));
                    }
                    if ui
                        .button(icons::FOLDER_OPEN)
                        .on_hover_text("Choose a folder")
                        .clicked()
                    {
                        request = Some(pick);
                    }
                    if value.is_some()
                        && kit::icon_button(ui, icons::X, "Use the detected folder", true).clicked()
                    {
                        *value = None;
                    }
                });
            };
            folder(
                ui,
                "Game folder",
                &mut s.game_dir,
                detected_game,
                SettingsRequest::PickGameDir,
            );
            folder(
                ui,
                "Mod folder (Play installs here)",
                &mut s.mod_dir,
                default_mod_dir,
                SettingsRequest::PickModDir,
            );
            kit::section_header(ui, "Saving");
            ui.checkbox(
                &mut s.autosave,
                "Autosave every 2 minutes and when the window loses focus",
            );
        });
    request
}
