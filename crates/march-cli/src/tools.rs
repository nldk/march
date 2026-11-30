//! Stages and tools other tracks provide. Each is one line to plug in.

use march_build::compiler::{Compiler, PlaceholderCompiler};
use march_build::tools::{Formatter, LanguageServer};
use march_diagnostics::{Diagnostic, FileId};

/// The compile stage (tracks A–C). Replace with the real compiler.
pub fn compiler() -> Box<dyn Compiler> {
    Box::new(PlaceholderCompiler)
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

/// The language server for `march lsp` (track H).
pub fn language_server() -> Option<Box<dyn LanguageServer>> {
    Some(Box::new(march_lsp::MarchLanguageServer {
        packs: crate::packs::packs(),
    }))
}
