//! The top bar (menus, ▶ Play, Build, Preview, variant, undo/redo) and the
//! status bar.

use crate::actions::Action;
use crate::icons;
use crate::jobs::JobKind;
use crate::kit;
use egui::{RichText, Ui};

pub struct ToolbarState<'a> {
    pub project: &'a str,
    pub game_name: &'a str,
    pub variants: &'a [String],
    pub variant: &'a mut String,
    /// The running job, if any, and for how long.
    pub running: Option<(&'a JobKind, f32)>,
    /// The game was started and its log is being watched.
    pub watching: bool,
    pub dirty_files: usize,
    /// Undo and redo are possible in the current file.
    pub can_undo: bool,
    pub can_redo: bool,
}

fn job_label(kind: &JobKind) -> &'static str {
    match kind {
        JobKind::Check => "Checking",
        JobKind::Build => "Building",
        JobKind::Play { .. } => "Building and installing",
        JobKind::Preview => "Drawing the preview",
        JobKind::ReadLog => "Reading the game log",
    }
}

fn menus(ui: &mut Ui, s: &ToolbarState<'_>, actions: &mut Vec<Action>) {
    let busy = s.running.is_some();
    ui.menu_button("File", |ui| {
        if ui
            .button(format!("{}  New project…", icons::FOLDER_PLUS))
            .clicked()
        {
            actions.push(Action::ShowNewProject);
        }
        if ui
            .button(format!("{}  Open project…", icons::FOLDER_OPEN))
            .clicked()
        {
            actions.push(Action::ShowOpenProject);
        }
        ui.separator();
        if ui
            .add(egui::Button::new(format!("{}  Save", icons::FLOPPY_DISK)).shortcut_text("Ctrl+S"))
            .clicked()
        {
            actions.push(Action::SaveCurrent);
        }
        if ui
            .add(egui::Button::new("      Save all").shortcut_text("Ctrl+Shift+S"))
            .clicked()
        {
            actions.push(Action::SaveAll);
        }
        ui.separator();
        if ui
            .button(format!("{}  Settings…", icons::GEAR_SIX))
            .clicked()
        {
            actions.push(Action::ShowSettings);
        }
        if ui
            .add_enabled(
                !busy,
                egui::Button::new(format!("{}  Reload project", icons::ARROWS_CLOCKWISE))
                    .shortcut_text("Ctrl+R"),
            )
            .on_hover_text("Read the project again from disk: files changed outside Studio, mod.toml, the game data")
            .clicked()
        {
            actions.push(Action::ReloadProject);
        }
        if ui.button("      Close project").clicked() {
            actions.push(Action::CloseProject);
        }
    });
    ui.menu_button("Edit", |ui| {
        if ui
            .add(
                egui::Button::new(format!("{}  Undo", icons::ARROW_U_UP_LEFT))
                    .shortcut_text("Ctrl+Z"),
            )
            .clicked()
        {
            actions.push(Action::Undo);
        }
        if ui
            .add(
                egui::Button::new(format!("{}  Redo", icons::ARROW_U_UP_RIGHT))
                    .shortcut_text("Ctrl+Y"),
            )
            .clicked()
        {
            actions.push(Action::Redo);
        }
    });
    ui.menu_button("View", |ui| {
        if ui.button(format!("{}  Map", icons::MAP_TRIFOLD)).clicked() {
            actions.push(Action::OpenMap);
        }
        if ui
            .button(format!("{}  Reset layout", icons::STACK))
            .clicked()
        {
            actions.push(Action::ResetLayout);
        }
    });
    ui.menu_button("Build", |ui| {
        if ui
            .add_enabled(
                !busy,
                egui::Button::new(format!("{}  Play", icons::PLAY)).shortcut_text("F5"),
            )
            .clicked()
        {
            actions.push(Action::Run(JobKind::Play { force: false }));
        }
        if ui
            .add_enabled(
                !busy,
                egui::Button::new(format!("{}  Build", icons::HAMMER)),
            )
            .clicked()
        {
            actions.push(Action::Run(JobKind::Build));
        }
        if ui
            .add_enabled(
                !busy,
                egui::Button::new(format!("{}  Check", icons::CHECK_CIRCLE)),
            )
            .clicked()
        {
            actions.push(Action::Run(JobKind::Check));
        }
        if ui
            .add_enabled(!busy, egui::Button::new(format!("{}  Preview", icons::EYE)))
            .clicked()
        {
            actions.push(Action::Run(JobKind::Preview));
        }
        ui.separator();
        if ui
            .add_enabled(
                !busy,
                egui::Button::new(format!("{}  Read game log", icons::GAME_CONTROLLER)),
            )
            .clicked()
        {
            actions.push(Action::Run(JobKind::ReadLog));
        }
    });
}

pub fn toolbar(ui: &mut Ui, s: ToolbarState<'_>, actions: &mut Vec<Action>) {
    ui.horizontal_centered(|ui| {
        ui.label(
            RichText::new("MARCH")
                .strong()
                .size(15.0)
                .color(kit::accent(ui).1)
                .extra_letter_spacing(2.0),
        );
        ui.label(RichText::new("Studio").size(15.0).color(kit::weak(ui)));
        ui.add_space(10.0);
        ui.scope(|ui| {
            ui.style_mut().visuals.button_frame = false;
            menus(ui, &s, actions);
        });
        ui.add_space(8.0);
        ui.separator();
        ui.add_space(4.0);
        let busy = s.running.is_some();
        let play = ui
            .add_enabled_ui(!busy, |ui| {
                kit::primary_button(ui, format!("{}  Play", icons::PLAY))
            })
            .inner
            .on_hover_text(format!(
                "Save all, build, install and start {} (F5)",
                s.game_name
            ));
        if play.clicked() {
            actions.push(Action::Run(JobKind::Play { force: false }));
        }
        if s.watching
            && kit::icon_button(
                ui,
                icons::STOP,
                "Stop watching the game's log (the game keeps running)",
                true,
            )
            .clicked()
        {
            actions.push(Action::StopWatching);
        }
        if ui
            .add_enabled(
                !busy,
                egui::Button::new(format!("{}  Build", icons::HAMMER)),
            )
            .on_hover_text("Save all and build into target/")
            .clicked()
        {
            actions.push(Action::Run(JobKind::Build));
        }
        if ui
            .add_enabled(!busy, egui::Button::new(format!("{}  Preview", icons::EYE)))
            .on_hover_text("Draw the focus trees as a web page")
            .clicked()
        {
            actions.push(Action::Run(JobKind::Preview));
        }
        if ui
            .button(format!("{}  Map", icons::MAP_TRIFOLD))
            .on_hover_text("Open the game map")
            .clicked()
        {
            actions.push(Action::OpenMap);
        }
        ui.add_space(4.0);
        egui::ComboBox::from_id_salt("variant")
            .selected_text(format!("{}  {}", icons::STACK, s.variant))
            .width(120.0)
            .show_ui(ui, |ui| {
                for v in s.variants {
                    ui.selectable_value(s.variant, v.clone(), v);
                }
            })
            .response
            .on_hover_text("Variant to build and play ([variants] in mod.toml)");
        ui.add_space(4.0);
        ui.separator();
        if kit::icon_button(ui, icons::ARROW_U_UP_LEFT, "Undo (Ctrl+Z)", s.can_undo).clicked() {
            actions.push(Action::Undo);
        }
        if kit::icon_button(ui, icons::ARROW_U_UP_RIGHT, "Redo (Ctrl+Y)", s.can_redo).clicked() {
            actions.push(Action::Redo);
        }
        if kit::icon_button(
            ui,
            icons::FLOPPY_DISK,
            "Save all (Ctrl+Shift+S)",
            s.dirty_files > 0,
        )
        .clicked()
        {
            actions.push(Action::SaveAll);
        }
        if kit::icon_button(
            ui,
            icons::ARROWS_CLOCKWISE,
            "Reload the project from disk (Ctrl+R)",
            !busy,
        )
        .clicked()
        {
            actions.push(Action::ReloadProject);
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if kit::icon_button(ui, icons::GEAR_SIX, "Settings", true).clicked() {
                actions.push(Action::ShowSettings);
            }
            ui.add_space(6.0);
            if let Some((kind, secs)) = s.running {
                ui.label(
                    RichText::new(format!("{}… {secs:.0}s", job_label(kind))).color(kit::weak(ui)),
                );
                ui.add(egui::Spinner::new().size(14.0));
            } else {
                ui.label(RichText::new(s.project).italics().color(kit::weak(ui)));
            }
        });
    });
}

pub struct StatusState<'a> {
    pub errors: usize,
    pub warnings: usize,
    pub current_file: Option<&'a str>,
    pub dirty_files: usize,
    pub game_found: bool,
    pub autosave: bool,
}

pub fn status_bar(ui: &mut Ui, s: StatusState<'_>) {
    ui.horizontal_centered(|ui| {
        ui.spacing_mut().item_spacing.x = 14.0;
        let small = |t: String| RichText::new(t).size(12.0);
        if s.errors == 0 && s.warnings == 0 {
            ui.label(small(format!("{} No problems", icons::CHECK_CIRCLE)).color(kit::weak(ui)));
        } else {
            ui.label(small(format!("{} {}", icons::X_CIRCLE, s.errors)).color(if s.errors > 0 {
                ui.visuals().error_fg_color
            } else {
                kit::weak(ui)
            }));
            ui.label(small(format!("{} {}", icons::WARNING, s.warnings)).color(if s.warnings > 0 {
                ui.visuals().warn_fg_color
            } else {
                kit::weak(ui)
            }));
        }
        if let Some(f) = s.current_file {
            ui.label(small(format!("{} {f}", icons::FILE_CODE)).color(kit::weak(ui)));
        }
        if s.dirty_files > 0 {
            ui.label(small(format!(
                "{} unsaved file{}",
                s.dirty_files,
                if s.dirty_files == 1 { "" } else { "s" }
            )).color(kit::accent(ui).1));
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(small(if s.autosave { "Autosave on".into() } else { "Autosave off".into() }).color(kit::weak(ui)));
            if s.game_found {
                ui.label(small(format!("{} Game found", icons::GAME_CONTROLLER)).color(kit::weak(ui)));
            } else {
                ui.label(small(format!("{} No game install", icons::WARNING)).color(ui.visuals().warn_fg_color))
                    .on_hover_text("Icons show placeholders and game data is limited. Set the game folder in Settings.");
            }
        });
    });
}
