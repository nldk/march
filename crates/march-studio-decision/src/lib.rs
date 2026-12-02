//! The visual decision category editor (Studio part 3, track 2).
//! Plan: docs/superpowers/plans/2026-12-02-march-studio-part3.md.

use march_edit::DeclPath;
use march_studio_ui::StudioCtx;

pub struct DecisionView {
    pub decl: DeclPath,
}

impl DecisionView {
    pub fn new(decl: DeclPath) -> Self {
        DecisionView { decl }
    }

    pub fn ui(&mut self, _ui: &mut egui::Ui, _cx: &mut StudioCtx) {
        todo!("Studio part 3")
    }
}
