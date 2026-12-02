//! Typed intermediate representation: the contract between the type checker
//! (track B), code generation (track C) and game pack lowering hooks (track D).
//! See `docs/contracts/04-core-interfaces.md`.

pub mod construct;
pub mod ir;
pub mod types;

pub use ir::{BuildContext, LoweringInput, LoweringOutput, OutputFile};
