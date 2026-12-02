//! The MARCH build tool: project loading, dependency resolution, the build
//! pipeline (with the compile stage injected through [`compiler::Compiler`]),
//! installing into the game's mod folder and terminal diagnostics.
//! Game-agnostic: everything game-specific comes through `GamePack`.

pub mod codes;
pub mod error;
pub mod new;
pub mod project;
pub mod render;
pub mod source;
pub mod variant;

pub use error::BuildError;
pub mod assets;
pub mod build;
pub mod checks;
pub mod compiler;
pub mod deps;
pub mod game_patch;
pub mod install;
pub mod loc;
pub mod mods;
pub mod pack;
pub mod session;
pub mod tools;
pub mod version;
pub mod watch;
