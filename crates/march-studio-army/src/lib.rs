//! The army editor (Studio part 4, track E): the Army tab of a country
//! setup — the game's army read-only with "Edit the army", a division
//! template designer like the game's, starting divisions, air wings and
//! production lines — and the Map tab's Army layer (division counters you
//! drag between provinces).
//! Spec: docs/superpowers/specs/2026-12-02-march-studio-part4-setup-design.md (§3 Army, §7).
//! Plan: docs/superpowers/plans/2026-12-02-part4-e-army.md.
//!
//! - [`syntax`]: the army language's keywords and how values are written
//!   (one place), and [`syntax::army_text`] writing an army as MARCH.
//! - [`model`]: one setup's army read from its document text, with spans.
//! - [`ops`]: editor gestures → one minimal `march_edit::EditOp` each.
//! - [`stats`]: approximate division numbers.
//! - [`designer::TemplateDesigner`]: the 5 × 5 + support grid and the
//!   sub-unit picker.
//! - [`view::ArmyView`]: the tab; [`host::ArmyHost`] is what it needs from
//!   the Studio (implemented for `StudioCtx`; tests use fakes).
//! - [`overlay::ArmyOverlay`]: the Map tab's Army layer
//!   (`march_studio_map::MapOverlay`); [`layer::ArmyLayer`] connects it to
//!   the workspace.
//!
//! # Approximate numbers
//!
//! The designer's numbers come from the game's sub-unit definitions and
//! equipment ([`march_gamepack::army::ArmyCatalog`]) and are labelled
//! "approximate"; the game also applies technologies' bonuses, doctrines,
//! spirits and support-company multipliers, which are left out.
//!
//! - **Equipment** of each `need` entry of a sub-unit: the newest variant
//!   of that archetype unlocked by the country's starting technologies
//!   (their `enable_equipments`); when the starting research is unknown,
//!   or unlocks none, the newest variant made by 1936; else the archetype.
//!   A variant's values are the archetype's with its own on top.
//! - **Combat width** = Σ `combat_width` of every sub-unit.
//! - **Soft / hard attack, defense, breakthrough** = Σ over sub-units of
//!   Σ over their needed equipment of that equipment's value.
//! - **Organisation** = the mean `max_organisation` of the sub-units
//!   (regiments and support companies alike).
//! - **Speed** = the slowest needed equipment's `maximum_speed` over all
//!   sub-units (the sub-units' own speed factors are left out).
//! - **Production cost** = Σ need amount × equipment `build_cost_ic`.
//! - Sub-units the game doesn't know are listed and add nothing.

pub mod designer;
pub mod host;
pub mod layer;
pub mod model;
pub mod ops;
pub mod overlay;
pub mod shared;
pub mod stats;
pub mod syntax;
pub mod view;

pub use designer::TemplateDesigner;
pub use host::ArmyHost;
pub use layer::ArmyLayer;
pub use overlay::ArmyOverlay;
pub use view::ArmyView;

use march_studio_ui::StudioCtx;

impl ArmyView {
    pub fn ui(&mut self, ui: &mut egui::Ui, cx: &mut StudioCtx) {
        self.ui_with(ui, cx);
    }
}
