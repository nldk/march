//! The visual national spirit editor (Studio part 3, track 1): the spirit
//! drawn like the game's idea tooltip, with click-to-edit name and
//! description, an icon picker, modifier values coloured good/bad like the
//! game, conditions, effects and a "Used by" list.
//! Plan: docs/superpowers/plans/2026-12-02-part3-t1-spirit.md.
//!
//! - [`model`]: one spirit read from its document text.
//! - [`ops`]: editor gestures → `march_edit::EditOp`.
//! - [`tone`]: a modifier's label, value and colour as the game shows them.
//! - [`used_by`]: uses of the spirit from the checker's resolution table.
//! - [`host::SpiritHost`]: what the view needs from the Studio
//!   (implemented for `StudioCtx`; tests use fakes).
//!
//! How the tooltip looks comes from the game pack
//! (`march_gamepack::visuals::TooltipTemplate`); packs without one get
//! [`view::generic_template`].

pub mod host;
mod icons;
pub mod model;
pub mod ops;
mod style;
pub mod tone;
pub mod used_by;
pub mod view;

pub use host::SpiritHost;
/// A read-only MARCH code box, for hosts without visual lists (tests).
pub use style::code_box;
pub use view::SpiritView;

use march_studio_ui::StudioCtx;

impl SpiritView {
    pub fn ui(&mut self, ui: &mut egui::Ui, cx: &mut StudioCtx) {
        self.ui_with(ui, cx);
    }
}
