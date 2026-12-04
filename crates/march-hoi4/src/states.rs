//! Hook "states" (Studio part 5, packs/hoi4/lib/setup.march): a state's
//! setup (`setup State(6) { … }`, lowered by the setup hook, plus its
//! `provinces += / -=`), a new state (`state Kempen { … }`) and a
//! province change (`province Province(6446) { terrain = forest }`).
//!
//! Province membership is decided for the whole build at once (one
//! [`StateLayout`], checked in `check_all`) and written by `lower_all`.

use crate::states_layout::{MapFacts, resolve};
use march_diagnostics::Diagnostic;
use march_gamepack::LoweringHook;
use march_ir::ir::{BuildContext, EntryOp, IrBlock, IrDecl};
use march_ir::{LoweringInput, LoweringOutput};

/// `provinces = [...]` in a game state's setup, or `provinces` inside
/// `at` / `withDlc` (a state's provinces are not history).
pub(crate) const PROVINCES_ASSIGN: &str = "E1397";

pub(crate) struct StatesHook;

impl LoweringHook for StatesHook {
    /// The setup writes its own localisation keys; a new state writes
    /// `STATE_<id>` (in `lower_all`).
    fn replaces_loc(&self) -> bool {
        true
    }

    fn lower(&self, input: &LoweringInput) -> Result<LoweringOutput, Vec<Diagnostic>> {
        let decl = &input.decl;
        match decl.construct.as_str() {
            "setup" => {
                let mut errors = Vec::new();
                provinces_ops(decl, true, &mut errors);
                if !errors.is_empty() {
                    return Err(errors);
                }
                crate::setup::SetupHook.lower(input)
            }
            "state" => {
                let mut errors = Vec::new();
                for child in &decl.children {
                    provinces_ops(child, false, &mut errors);
                }
                if !errors.is_empty() {
                    return Err(errors);
                }
                Ok(LoweringOutput::default())
            }
            _ => Ok(LoweringOutput::default()),
        }
    }

    /// The layout's checks (E1390–E1396, W1390, W1391), on the map as the
    /// build sees the game files; without an install, the checks that need
    /// no map.
    fn check_all(&self, decls: &[&IrDecl], build: &BuildContext) -> Vec<Diagnostic> {
        if !touches_layout(decls) {
            return Vec::new();
        }
        let map = MapFacts::cached(&build.game_files);
        let empty = MapFacts::default();
        resolve(map.as_deref().unwrap_or(&empty), decls).1
    }
}

/// Whether the declarations change provinces or terrain at all.
pub(crate) fn touches_layout(decls: &[&IrDecl]) -> bool {
    decls.iter().any(|d| match d.construct.as_str() {
        "state" | "province" => true,
        "setup" => d.blocks.contains_key("provinces") || d.fields.contains_key("provinces"),
        _ => false,
    })
}

/// E1397: in a game state's setup `provinces` takes only `+=` / `-=`; in
/// a section (`at`, `withDlc`) it is not allowed at all.
fn provinces_ops(decl: &IrDecl, top: bool, errors: &mut Vec<Diagnostic>) {
    if let Some(IrBlock::Entries(entries)) = decl.blocks.get("provinces") {
        for e in entries {
            if !top {
                errors.push(Diagnostic::error(
                    PROVINCES_ASSIGN,
                    "a state's provinces are not history: change them outside `at` / `withDlc`",
                    e.span,
                ));
            } else if e.op == EntryOp::Set {
                errors.push(
                    Diagnostic::error(
                        PROVINCES_ASSIGN,
                        "a game state's provinces are changed with `provinces += [...]` (moved in) and `provinces -= [...]` (moved out), not replaced",
                        e.span,
                    )
                    .with_help(
                        "the game needs every state number, so a game state keeps at least one province; a province listed with `+=` leaves the state it was in",
                    ),
                );
            }
        }
    }
    if let Some(f) = decl.fields.get("provinces") {
        errors.push(Diagnostic::error(
            PROVINCES_ASSIGN,
            if top {
                "a game state's provinces are changed with `provinces += [...]` and `provinces -= [...]`, not replaced"
            } else {
                "a state's provinces are not history: change them outside `at` / `withDlc`"
            },
            f.span,
        ));
    }
    for child in &decl.children {
        if matches!(child.construct.as_str(), "at" | "withDlc" | "withoutDlc") {
            provinces_ops(child, false, errors);
        }
    }
}
