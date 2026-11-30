//! Stages and tools other tracks provide. Each is one line to plug in.

use march_build::compiler::{Compiler, PlaceholderCompiler};
use march_build::tools::{Formatter, LanguageServer};

/// The compile stage (tracks A–C). Replace with the real compiler.
pub fn compiler() -> Box<dyn Compiler> {
    Box::new(PlaceholderCompiler)
}

/// The formatter for `march fmt` (track A).
pub fn formatter() -> Option<Box<dyn Formatter>> {
    None
}

/// The language server for `march lsp` (track H).
pub fn language_server() -> Option<Box<dyn LanguageServer>> {
    None
}
