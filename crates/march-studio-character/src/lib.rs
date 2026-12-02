//! The visual character editor (Studio part 3, track 3): a character card
//! like the game draws it (portrait, name, roles with their key values,
//! traits) and a side panel for the portrait, roles, traits, start and
//! where the character is used.
//!
//! - [`model`]: one character read from its document text.
//! - [`ops`]: editor gestures → `march_edit::EditOp`s.
//! - [`traits`]: the traits a role may take (game and mod traits).
//! - [`portrait`]: portrait sprites, the game's catalog and PNG import.
//! - [`host::CharacterHost`]: what the view needs from the Studio
//!   (implemented for `StudioCtx`; tests use fakes).
//!
//! How the card looks comes from the game pack
//! (`march_gamepack::visuals::CharacterCardTemplate`); packs without one
//! get [`view::generic_template`].
//! Plan: docs/superpowers/plans/2026-12-02-part3-t3-character.md.

pub mod host;
pub mod model;
pub mod ops;
pub mod portrait;
mod style;
pub mod traits;
pub mod view;

pub use host::CharacterHost;
pub use view::CharacterView;

use march_studio_ui::StudioCtx;

impl CharacterView {
    pub fn ui(&mut self, ui: &mut egui::Ui, cx: &mut StudioCtx) {
        self.ui_with(ui, cx);
    }
}
