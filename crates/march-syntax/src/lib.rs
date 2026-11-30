//! MARCH syntax: AST (contract), lexer, parser and formatter (track A).
//!
//! - [`parse`] turns source text into an [`ast::SourceFile`] plus
//!   diagnostics; it always returns a tree (errors are recovered from at the
//!   next statement or item boundary).
//! - [`lexer`] is public for tools (syntax highlighting, the language server).

pub mod ast;
pub mod lexer;
mod parser;

pub use parser::parse;
