//! Stages and tools other tracks provide. Each is one line to plug in.

use march_build::compiler::Compiler;
use march_build::session::Session;
use march_build::tools::{Formatter, LanguageServer};
use march_diagnostics::{Diagnostic, FileId};
use march_driver::{Driver, GameSource};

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

pub use march_driver::program::CheckedProgram;

/// Parses and checks the session's project, for `march preview`.
pub fn checked_program(session: &Session) -> Option<CheckedProgram> {
    Some(march_driver::program::checked_program(session))
}
