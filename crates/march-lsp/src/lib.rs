//! The MARCH language server (`march lsp`, track H).
//!
//! Game-agnostic: game knowledge comes from the `GamePack`s the CLI registers.
//! [`analysis::Analysis`] answers queries in byte offsets; `server` speaks
//! LSP; [`analysis::Semantics`] is where the type checker plugs in. With a
//! checker, its resolution table ([`march_sema::SymbolTable`]) makes hover,
//! navigation, rename, completion, signature help, inlay hints and semantic
//! tokens type-aware; without one, everything falls back to the syntax.

mod actions;
pub mod analysis;
mod calls;
pub mod checks;
mod completion;
mod extras;
mod hover;
mod info;
mod nav;
pub mod pack;
pub mod position;
mod semantic;
mod server;
mod start;
pub mod symbols;
mod walk;
mod workspace;

pub use analysis::{ParsedFile, Semantics, SyntaxOnly};
pub use extras::InlayConfig;
pub use server::{Config, MarchLanguageServer, run};

/// The semantic token types and modifiers the server uses.
pub fn semantic_legend() -> lsp_types::SemanticTokensLegend {
    semantic::legend()
}
