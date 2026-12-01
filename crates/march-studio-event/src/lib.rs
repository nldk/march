//! The visual event editor (track 6).

pub mod fired_by;
pub mod model;
pub mod ops;

use march_edit::DeclPath;
use march_studio_ui::StudioCtx;

pub struct EventView {
    pub event: DeclPath,
}

impl EventView {
    pub fn new(event: DeclPath) -> Self {
        EventView { event }
    }
    pub fn ui(&mut self, _ui: &mut egui::Ui, _cx: &mut StudioCtx) {
        todo!()
    }
}
