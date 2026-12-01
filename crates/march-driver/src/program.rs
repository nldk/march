//! The checked program of a session, for tools that draw it rather than
//! build it (`march preview`, MARCH Studio's Preview).

use crate::{GameSource, check_project, load_game_data};
use march_build::session::Session;
use march_codegen::Item;
use march_diagnostics::Diagnostic;
use march_ir::ir::{IrDecl, IrLoc};

/// The checked program's typed IR.
pub struct CheckedProgram {
    /// Top-level declarations (constructs with their children).
    pub decls: Vec<IrDecl>,
    /// The checker's localisation entries.
    pub loc: Vec<IrLoc>,
    /// Diagnostics of parsing and checking.
    pub diagnostics: Vec<Diagnostic>,
}

/// Parses and checks the session's project, with game data from the
/// session's install.
pub fn checked_program(session: &Session) -> CheckedProgram {
    let game = GameSource::Install(session.game_install.clone());
    let (data, mut diagnostics) = load_game_data(&*session.pack, &game);
    // Icon names (not the converted images) resolve short icon references.
    let assets = march_build::assets::build_assets(&session.project, &*session.pack)
        .map(|a| a.assets)
        .unwrap_or_default();
    let checked = check_project(
        &session.project,
        &session.variant,
        &*session.pack,
        data,
        &assets,
    );
    diagnostics.extend(checked.all_diagnostics());
    let mut decls = Vec::new();
    let mut loc = checked.output.loc.clone();
    for item in checked.output.items {
        if let Item::Decl { decl, loc: l } = item {
            decls.push(decl);
            loc.extend(l);
        }
    }
    CheckedProgram {
        decls,
        loc,
        diagnostics,
    }
}
