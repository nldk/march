//! Game pack interface: data format and the traits a game pack implements.
//! Contract 2: `docs/contracts/02-game-pack.md`.

pub mod data;

use data::PackData;
use march_diagnostics::Diagnostic;
use march_ir::LoweringInput;
use march_pdx::PdxNode;
use march_project::Manifest;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Os {
    Linux,
    Windows,
    MacOs,
}

impl Os {
    pub fn current() -> Os {
        if cfg!(windows) {
            Os::Windows
        } else if cfg!(target_os = "macos") {
            Os::MacOs
        } else {
            Os::Linux
        }
    }
}

/// Rust code a construct schema names with `lower with hook "name"`.
pub trait LoweringHook: Send + Sync {
    fn lower(&self, input: &LoweringInput) -> Result<Vec<PdxNode>, Vec<Diagnostic>>;
}

/// One game. Everything game-specific lives behind this trait.
pub trait GamePack: Send + Sync {
    /// Matches `mod.game` in `mod.toml`.
    fn id(&self) -> &str;
    /// Merged generated + overlay data.
    fn data(&self) -> &PackData;
    /// Folder with the pack's MARCH code (construct declarations).
    fn lib_dir(&self) -> &Path;
    fn hook(&self, name: &str) -> Option<&dyn LoweringHook>;
    /// Descriptor files to write: paths relative to `target/<variant>/`.
    fn descriptor(&self, manifest: &Manifest, mod_dir: &Path) -> Vec<(PathBuf, Vec<u8>)>;
    /// The game's user mod folder on this OS, if known.
    fn default_mod_dir(&self, os: Os) -> Option<PathBuf>;
}
