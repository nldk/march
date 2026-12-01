//! Schema-driven Inspector and visual condition/effect lists (Studio
//! track 4).
//!
//! - [`Inspector`] edits the selected declaration from its construct
//!   schema: fields by type, clauses as condition lists, `refs` clauses as
//!   reference chips, blocks as effect/condition lists, children as
//!   sub-items, attributes, and an advanced MARCH code box.
//! - [`EffectList`] / [`ConditionList`] are the reusable list widgets.
//!   Pass the block name, the clause name, or [`BODY`] for the loose
//!   statements of a declaration's body (an event option's effects).
//! - Every change is a `march_edit::EditOp` (see [`model::edit`]).
//! - The `*_env` variants take an [`InspectorEnv`] instead of the shell's
//!   `StudioCtx` (tests, screenshots, other hosts).

pub mod actions;
pub mod env;
pub mod model;
pub mod ui;

pub use env::{InspectorEnv, StudioEnv, pack_schemas};
use march_edit::DeclPath;
use march_studio_ui::StudioCtx;

/// Block name meaning "the declaration's own body statements" (as in
/// `march-edit`'s `SetBlock`); `""` is accepted too.
pub const BODY: &str = "body";

/// `block` names the body statements (`"body"` or `""`).
pub fn is_body(block: &str) -> bool {
    block == BODY || block.is_empty()
}

#[derive(Default)]
pub struct Inspector {
    state: ui::inspector::InspectorState,
}

impl Inspector {
    pub fn new() -> Self {
        Inspector::default()
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, cx: &mut StudioCtx) {
        let mut env = StudioEnv::new(cx);
        self.ui_env(ui, &mut env);
    }

    /// [`Inspector::ui`] for any host.
    pub fn ui_env(&mut self, ui: &mut egui::Ui, env: &mut dyn InspectorEnv) {
        ui::inspector::show(&mut self.state, ui, env);
    }
}

pub struct ConditionList;
pub struct EffectList;

impl EffectList {
    pub fn ui(ui: &mut egui::Ui, cx: &mut StudioCtx, decl: &DeclPath, block: &str) {
        let mut env = StudioEnv::new(cx);
        Self::ui_env(ui, &mut env, decl, block);
    }

    pub fn ui_env(ui: &mut egui::Ui, env: &mut dyn InspectorEnv, decl: &DeclPath, block: &str) {
        ui::lists::block_list(ui, env, decl, block, Some(model::rows::Mode::Effect));
    }
}

impl ConditionList {
    pub fn ui(ui: &mut egui::Ui, cx: &mut StudioCtx, decl: &DeclPath, clause_or_block: &str) {
        let mut env = StudioEnv::new(cx);
        Self::ui_env(ui, &mut env, decl, clause_or_block);
    }

    pub fn ui_env(
        ui: &mut egui::Ui,
        env: &mut dyn InspectorEnv,
        decl: &DeclPath,
        clause_or_block: &str,
    ) {
        ui::lists::condition_list(ui, env, decl, clause_or_block);
    }
}
