//! The visual event editor (Studio track 6): an in-game-like event window
//! with click-to-edit text, a picture picker, options and a side panel.
//!
//! - [`model`]: one event read from its document text.
//! - [`ops`]: editor gestures → `march_edit::EditOp`s.
//! - [`fired_by`]: uses of the event from the checker's resolution table.
//! - [`host::EventHost`]: what the view needs from the Studio
//!   (implemented for `StudioCtx`; tests use fakes).
//!
//! How the window looks comes from the game pack
//! (`march_gamepack::visuals::EventWindowTemplate`); packs without visuals
//! get [`view::generic_template`].

pub mod fired_by;
pub mod host;
mod icons;
pub mod map_pick;
pub mod model;
pub mod ops;
mod style;
pub mod view;

pub use host::EventHost;
/// A read-only MARCH code box, for hosts without visual lists (tests).
pub use style::code_box;
pub use view::EventView;

use march_studio_ui::StudioCtx;

impl EventView {
    pub fn ui(&mut self, ui: &mut egui::Ui, cx: &mut StudioCtx) {
        self.ui_with(ui, cx);
    }
}
