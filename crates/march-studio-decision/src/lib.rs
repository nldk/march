//! The visual decision category editor (Studio part 3, track 2): the
//! category drawn like the game's decisions panel (header, description and
//! picture, one entry per decision with its icon, name, cost and timer),
//! decisions reordered by dragging, "+ New decision", and a side panel for
//! the selected decision and the category. Plan:
//! docs/superpowers/plans/2026-12-02-part3-t2-decision.md.
//!
//! - [`model`]: one category read from its document text.
//! - [`ops`]: editor gestures → `march_edit::EditOp`s.
//! - [`summary`]: conditions in words, for tooltips.
//! - [`host::DecisionHost`]: what the view needs from the Studio
//!   (implemented for `StudioCtx`; tests use fakes).
//!
//! How the panel looks comes from the game pack
//! (`march_gamepack::visuals::DecisionPanelTemplate`); packs without visuals
//! get [`view::generic_template`]. When the game itself defines decisions in
//! the category's id (a mod adding to a game category), they are listed
//! read-only (`Visuals::game_decisions`).

pub mod host;
pub mod model;
pub mod ops;
pub mod summary;
pub mod view;

pub use host::DecisionHost;
pub use view::DecisionView;

use march_studio_ui::StudioCtx;

impl DecisionView {
    pub fn ui(&mut self, ui: &mut egui::Ui, cx: &mut StudioCtx) {
        self.ui_with(ui, cx);
    }
}
