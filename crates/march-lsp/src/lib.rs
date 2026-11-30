//! The MARCH language server (`march lsp`, track H).
//!
//! Game-agnostic: game knowledge comes from the `GamePack`s the CLI registers.
//! [`analysis::Analysis`] answers queries in byte offsets; `server` speaks
//! LSP; [`analysis::Semantics`] is where the type checker plugs in.

pub mod analysis;
mod completion;
mod hover;
pub mod pack;
pub mod position;
mod semantic;
mod server;
pub mod symbols;
mod walk;
mod workspace;

pub use analysis::{ParsedFile, Semantics, SyntaxOnly};
pub use server::{Config, MarchLanguageServer, run};
