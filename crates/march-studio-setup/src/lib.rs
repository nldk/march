//! The country setup editor (Studio part 4, track D): a country's starting
//! position — overview, politics, spirits, research, diplomacy, flags and
//! variables, per bookmark — with the game's value next to the mod's
//! change, "Reset to game", and a "Preview as a player with…" DLC switch.
//! The army tab hosts `march-studio-army`.
//!
//! - [`fields`]: how a setup is written (the one place with field names).
//! - [`model`]: one `setup <TAG>` read from its document text.
//! - [`effective`]: the game's start with the mod's changes, per field.
//! - [`ops`]: editor gestures → `march_edit::EditOp`.
//! - [`popularity`]: the stacked bar's shares (always 100%).
//! - [`host::SetupHost`]: what the view needs from the Studio
//!   (implemented for `StudioCtx`; tests use fakes).
//!
//! Spec: docs/superpowers/specs/2026-12-02-march-studio-part4-setup-design.md.
//! Plan: docs/superpowers/plans/2026-12-02-part4-d-country-editor.md.

pub mod effective;
pub mod fields;
pub mod host;
pub mod model;
pub mod ops;
pub mod popularity;
pub mod states;
pub mod view;
mod widgets;

pub use host::SetupHost;
pub use view::{CountrySetupView, Tab};

use march_studio_ui::StudioCtx;

impl CountrySetupView {
    pub fn ui(&mut self, ui: &mut egui::Ui, cx: &mut StudioCtx) {
        self.ui_with(ui, cx);
    }
}
