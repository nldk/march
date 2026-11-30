//! Game pack interface: data format and the traits a game pack implements.
//! Contract 2: `docs/contracts/02-game-pack.md`.

pub mod checks;
pub mod data;

use checks::CheckRules;
use data::PackData;
use data::PackError;
use march_diagnostics::Diagnostic;
use march_ir::{LoweringInput, LoweringOutput};
use march_pdx::PdxOp;
use march_project::Manifest;
use std::collections::BTreeMap;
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
    fn lower(&self, input: &LoweringInput) -> Result<LoweringOutput, Vec<Diagnostic>>;
}

/// Files the core writes that are not owned by a construct.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OutputKind {
    ScriptedEffects,
    ScriptedTriggers,
    Localisation { language: String },
}

/// How this game writes Paradox variables (differs between games).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VariableSyntax {
    pub set: &'static str,
    pub add: &'static str,
    pub sub: &'static str,
    pub mul: &'static str,
    pub div: &'static str,
    /// Trigger comparing a variable.
    pub check: &'static str,
    /// Prefix to read a variable as a value, e.g. `var:`.
    pub reference_prefix: &'static str,
}

/// One object from the installed game (a country tag, a state, …).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameObject {
    /// Game-side id: `BEL`, `6`.
    pub id: String,
    /// Display or MARCH name if known: `Belgium`, `Brabant`.
    pub name: String,
    /// Further properties comptime code may read (`owner = BEL`).
    pub props: BTreeMap<String, String>,
}

/// Data read from the installed game. Empty in degraded mode (no install).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GameData {
    pub version: Option<String>,
    /// By MARCH type or list name: `Country` → tags, `State` → states.
    pub objects: BTreeMap<String, Vec<GameObject>>,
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
    /// The installed game folder, if found.
    fn detect_install(&self) -> Option<PathBuf>;
    /// Reads game data from an install; `None` → empty data (degraded mode).
    fn load_game(&self, install: Option<&Path>) -> Result<GameData, PackError>;
    /// Where core-owned output goes, relative to the mod folder.
    fn output_path(&self, kind: &OutputKind, mod_id: &str) -> String;
    fn variables(&self) -> &VariableSyntax;
    /// Comparison operators the game accepts; others are rewritten with
    /// `march_pdx::lower_compare`.
    fn compare_ops(&self) -> &[PdxOp];
    /// Predeclared compile-time lists of game data: `(MARCH name, key in
    /// GameData::objects)`, e.g. `("states", "State")`. Default: none.
    fn comptime_lists(&self) -> Vec<(String, String)> {
        Vec::new()
    }
    /// What `march check` needs to know about this game (lints, conflict
    /// checker, error log). Default: nothing; game-specific checks are skipped.
    fn check_rules(&self) -> Option<&CheckRules> {
        None
    }
}
