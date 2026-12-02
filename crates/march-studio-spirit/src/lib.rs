//! The visual national spirit editor (Studio part 3, track 1).
//! Plan: docs/superpowers/plans/2026-12-02-march-studio-part3.md.

use march_edit::DeclPath;
use march_studio_ui::StudioCtx;

pub struct SpiritView {
    pub decl: DeclPath,
}

impl SpiritView {
    pub fn new(decl: DeclPath) -> Self {
        SpiritView { decl }
    }

    pub fn ui(&mut self, _ui: &mut egui::Ui, _cx: &mut StudioCtx) {
        todo!("Studio part 3")
    }
}
