//! MARCH Studio: a Unity-style visual editor for MARCH mods.
//!
//! `march-studio [DIR]` opens the project in DIR (or the folder above it
//! with a mod.toml); without DIR it shows the welcome screen.

// Windows: a release build is a GUI program, without a console window next
// to it (debug builds keep the console for logs).
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use march_studio::Studio;
use march_studio::jobs::{SystemLauncher, Toolchain, driver_compiler};
use march_studio::settings::{RECENT_KEY, RecentProjects, SETTINGS_KEY, Settings};
use std::path::PathBuf;
use std::sync::Arc;

struct App {
    studio: Studio,
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        self.studio.ui(ui);
        if self.studio.take_persist()
            && let Some(storage) = frame.storage_mut()
        {
            self.save(storage);
        }
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        eframe::set_value(storage, SETTINGS_KEY, &self.studio.settings);
        eframe::set_value(storage, RECENT_KEY, &self.studio.recent);
    }

    fn on_exit(&mut self) {
        self.studio.on_exit();
    }
}

fn main() -> eframe::Result {
    let dir = std::env::args_os().nth(1).map(PathBuf::from);
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("MARCH Studio")
            .with_app_id("march-studio")
            .with_inner_size([1440.0, 900.0])
            .with_min_inner_size([900.0, 560.0]),
        ..Default::default()
    };
    eframe::run_native(
        "MARCH Studio",
        options,
        Box::new(move |cc| {
            let storage = cc.storage;
            let settings: Settings = storage
                .and_then(|s| eframe::get_value(s, SETTINGS_KEY))
                .unwrap_or_default();
            let recent: RecentProjects = storage
                .and_then(|s| eframe::get_value(s, RECENT_KEY))
                .unwrap_or_default();
            let toolchain = Toolchain {
                packs: march_studio::packs::registrations(),
                compiler: driver_compiler,
                launcher: Arc::new(SystemLauncher),
            };
            let mut studio = Studio::new(settings, recent, toolchain);
            // The map's GPU pipeline (Map tab and map picker); idempotent.
            match cc.wgpu_render_state.as_ref() {
                Some(render_state) => march_studio_map::init(render_state),
                None => studio.toasts.error(
                    "The GPU map renderer is not available (no wgpu render state): the Map \
                     tab and the map picker cannot draw the map. Everything else works.",
                ),
            }
            if let Some(dir) = dir
                && let Err(e) = studio.open_project(&dir)
            {
                studio
                    .toasts
                    .error(format!("Cannot open {}: {e}", dir.display()));
            }
            Ok(Box::new(App { studio }))
        }),
    )
}
