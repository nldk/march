//! Schema-driven Inspector and visual condition/effect lists (track 4).

use march_edit::DeclPath;
use march_studio_ui::StudioCtx;

#[derive(Default)]
pub struct Inspector;

impl Inspector {
    pub fn new() -> Self {
        Inspector
    }
    pub fn ui(&mut self, _ui: &mut egui::Ui, _cx: &mut StudioCtx) {
        todo!()
    }
}

pub struct ConditionList;
pub struct EffectList;

impl EffectList {
    pub fn ui(_ui: &mut egui::Ui, _cx: &mut StudioCtx, _decl: &DeclPath, _block: &str) {
        todo!()
    }
}

impl ConditionList {
    pub fn ui(_ui: &mut egui::Ui, _cx: &mut StudioCtx, _decl: &DeclPath, _clause_or_block: &str) {
        todo!()
    }
}
