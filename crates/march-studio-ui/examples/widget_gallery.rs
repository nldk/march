//! Every Studio widget in one window; switch themes live from the toolbar.
//!
//! `cargo run -p march-studio-ui --example widget_gallery`
//! (set `MARCH_GAME_DIR` to show real sprites from another install path).

use march_studio_ui::gallery::{GalleryState, show};
use march_studio_ui::{ThemeKind, install_fonts};
use std::path::PathBuf;

/// The game folder for real sprites: `MARCH_GAME_DIR`, else the usual Steam
/// location on Linux and macOS (Windows: set the variable).
fn default_game_dir() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("MARCH_GAME_DIR") {
        return Some(PathBuf::from(dir));
    }
    let home = PathBuf::from(std::env::var_os("HOME")?);
    [
        ".local/share/Steam/steamapps/common/Hearts of Iron IV",
        "Library/Application Support/Steam/steamapps/common/Hearts of Iron IV",
    ]
    .iter()
    .map(|c| home.join(c))
    .find(|p| p.is_dir())
}

struct App {
    state: GalleryState,
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        show(ui, &mut self.state);
    }
}

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("MARCH Studio — widget gallery")
            .with_inner_size([1440.0, 940.0]),
        ..Default::default()
    };
    eframe::run_native(
        "march-studio-widget-gallery",
        options,
        Box::new(|cc| {
            install_fonts(&cc.egui_ctx);
            Ok(Box::new(App {
                state: GalleryState::new(ThemeKind::Wartime, default_game_dir()),
            }))
        }),
    )
}
