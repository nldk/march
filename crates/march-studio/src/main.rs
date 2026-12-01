//! MARCH Studio: a Unity-style visual editor for MARCH mods.

fn main() -> eframe::Result {
    let _ = march_studio::packs::registrations();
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
