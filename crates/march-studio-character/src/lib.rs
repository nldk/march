//! The visual character editor (Studio part 3, track 3).
//! Plan: docs/superpowers/plans/2026-12-02-march-studio-part3.md.

use march_edit::DeclPath;
use march_studio_ui::StudioCtx;

pub struct CharacterView {
    pub decl: DeclPath,
}

impl CharacterView {
    pub fn new(decl: DeclPath) -> Self {
        CharacterView { decl }
    }

    pub fn ui(&mut self, _ui: &mut egui::Ui, _cx: &mut StudioCtx) {
        todo!("Studio part 3")
    }
}
