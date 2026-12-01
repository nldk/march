//! The visual focus tree editor (track 5).

pub mod edits;
pub mod model;
pub mod refexpr;

use march_edit::DeclPath;
use march_studio_ui::StudioCtx;

pub struct FocusTreeView {
    pub tree: DeclPath,
}

impl FocusTreeView {
    pub fn new(tree: DeclPath) -> Self {
        FocusTreeView { tree }
    }
    pub fn ui(&mut self, _ui: &mut egui::Ui, _cx: &mut StudioCtx) {
        todo!()
    }
}
