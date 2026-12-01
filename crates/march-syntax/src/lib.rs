//! MARCH syntax: AST (contract), lexer, parser and formatter (track A).
//!
//! - [`parse`] turns source text into an [`ast::SourceFile`] plus
//!   diagnostics; it always returns a tree (errors are recovered from at the
//!   next statement or item boundary). Nesting deeper than [`MAX_NESTING`]
//!   is E0109 and ends parsing of that file.
//! - [`format`] is `march fmt`: canonical, idempotent, keeps comments.
//! - [`lexer`] is public for tools (syntax highlighting, the language server).

pub mod ast;
mod format;
pub mod lexer;
mod parser;

pub use format::{format, format_node};
pub use parser::{MAX_NESTING, parse};
