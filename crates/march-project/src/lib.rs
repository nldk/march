//! Project files (`mod.toml`, `march.lock`, `march.ids.toml`), generated-name
//! rules and output layout. Contract 3: `docs/contracts/03-project-files.md`.

pub mod ids;
pub mod lock;
pub mod manifest;
pub mod naming;
pub mod paths;

pub use manifest::Manifest;
