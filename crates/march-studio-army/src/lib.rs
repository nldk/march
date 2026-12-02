//! The army editor (Studio part 4, track E): division template designer,
//! starting divisions and air wings, "Edit the army", and the Map tab's
//! Army overlay (division counters you drag between provinces).
//! Spec: docs/superpowers/specs/2026-12-02-march-studio-part4-setup-design.md.
//! Plan: docs/superpowers/plans/2026-12-02-march-studio-part4.md (Track E).

pub mod model;
pub mod ops;
pub mod syntax;

use march_edit::DeclPath;
use march_studio_ui::StudioCtx;

/// The army tab of one `setup <TAG>` declaration.
pub struct ArmyView {
    pub decl: DeclPath,
}

impl ArmyView {
    pub fn new(decl: DeclPath) -> Self {
        ArmyView { decl }
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, cx: &mut StudioCtx) {
        let _ = cx;
        ui.label("The army editor is being built (Studio part 4).");
    }
}

/// The division template designer (5 × 5 regiments + 5 support companies).
#[derive(Default)]
pub struct TemplateDesigner {}
