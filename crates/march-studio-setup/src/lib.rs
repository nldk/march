//! The country setup editor (Studio part 4, track D): a country's starting
//! position — overview, politics, spirits, research, diplomacy, flags and
//! variables, per bookmark — with the game's value next to the mod's
//! change, "Reset to game", and a "Preview as a player with…" DLC switch.
//! The army tab is `march-studio-army`.
//! Spec: docs/superpowers/specs/2026-12-02-march-studio-part4-setup-design.md.
//! Plan: docs/superpowers/plans/2026-12-02-march-studio-part4.md (Track D).

use march_edit::DeclPath;
use march_studio_ui::StudioCtx;

/// The editor of one `setup <TAG>` declaration.
pub struct CountrySetupView {
    pub decl: DeclPath,
}

impl CountrySetupView {
    pub fn new(decl: DeclPath) -> Self {
        CountrySetupView { decl }
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, cx: &mut StudioCtx) {
        let _ = cx;
        ui.label("The country setup editor is being built (Studio part 4).");
    }
}
