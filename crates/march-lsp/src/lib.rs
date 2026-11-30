//! The MARCH language server (`march lsp`, track H).
//!
//! Game-agnostic: game knowledge comes from the `GamePack`s the CLI registers.
//! [`analysis::Analysis`] answers queries in byte offsets; `server` speaks
//! LSP; [`analysis::Semantics`] is where the type checker plugs in.

pub mod analysis;
pub mod position;
mod server;

pub use analysis::{ParsedFile, Semantics, SyntaxOnly};
pub use server::{Config, MarchLanguageServer, run};
