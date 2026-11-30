//! Stages and tools other tracks provide. Each is one line to plug in.

use march_build::compiler::Compiler;
use march_build::session::Session;
use march_build::tools::{Formatter, LanguageServer};
use march_codegen::Item;
use march_diagnostics::{Diagnostic, FileId};
use march_driver::{Driver, GameSource, check_project, load_game_data};
use march_ir::ir::{IrDecl, IrLoc};

/// The compile stage (parser, type checker, code generation) for a
/// session: game data from the session's install (`--game-dir`,
/// `MARCH_GAME_DIR` or detected).
pub fn compiler(session: &Session) -> Box<dyn Compiler> {
    Box::new(Driver {
        game: GameSource::Install(session.game_install.clone()),
    })
}

/// The formatter for `march fmt` (track A).
pub fn formatter() -> Option<Box<dyn Formatter>> {
    Some(Box::new(SyntaxFormatter))
}

/// `march_syntax::format`, with diagnostics pointed at the formatted file.
struct SyntaxFormatter;

impl Formatter for SyntaxFormatter {
    fn format(&self, file: FileId, source: &str) -> Result<String, Vec<Diagnostic>> {
        march_syntax::format(source).map_err(|diags| {
            diags
                .into_iter()
                .map(|mut d| {
                    d.primary.span.file = file;
                    for label in &mut d.secondary {
                        label.span.file = file;
                    }
                    d
                })
                .collect()
        })
    }
}

/// The language server for `march lsp` (track H) with the type checker.
pub fn language_server() -> Option<Box<dyn LanguageServer>> {
    Some(Box::new(march_lsp::MarchLanguageServer {
        packs: crate::packs::packs(),
        semantics: || Box::new(march_driver::lsp::SemaSemantics::default()),
    }))
}

/// The checked program's typed IR, for `march preview`.
pub struct CheckedProgram {
    /// Top-level declarations (constructs with their children).
    pub decls: Vec<IrDecl>,
    /// The checker's localisation entries.
    pub loc: Vec<IrLoc>,
    /// Diagnostics of parsing and checking.
    pub diagnostics: Vec<Diagnostic>,
}

/// Parses and checks the session's project.
pub fn checked_program(session: &Session) -> Option<CheckedProgram> {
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
    Some(CheckedProgram {
        decls,
        loc,
        diagnostics,
    })
}
