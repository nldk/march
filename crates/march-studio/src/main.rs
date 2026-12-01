//! MARCH Studio: a Unity-style visual editor for MARCH mods (track 3).

// Windows: a release build is a GUI program, without a console window next
// to it (debug builds keep the console for logs).
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod packs;

fn main() -> eframe::Result {
    let _ = packs::packs;
    eframe::run_native(
        "MARCH Studio",
        eframe::NativeOptions::default(),
        Box::new(|_cc| Ok(Box::new(App))),
    )
}

struct App;

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        ui.label("MARCH Studio");
    }
}
