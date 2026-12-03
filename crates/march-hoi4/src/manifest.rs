//! `packs/hoi4/pack.toml`: the single source of truth for folder names and
//! documentation paths.

use march_gamepack::data::PackError;
use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PackManifest {
    pub id: String,
    pub name: String,
    /// Game versions the overlay was written for (semver requirement).
    pub game_versions: String,
    /// Folder name under `steamapps/common`.
    pub steam_folder: String,
    /// Steam app id (workshop folder `steamapps/workshop/content/<id>`).
    #[serde(default)]
    pub steam_app_id: Option<u64>,
    /// `game_version` written by `march new` when no game is installed.
    #[serde(default)]
    pub default_game_version: Option<String>,
    /// Relative to the game folder.
    pub effects_doc: String,
    pub triggers_doc: String,
    /// Game values readable as variables (contract 2 §4.7); optional.
    #[serde(default)]
    pub variables_doc: Option<String>,
    /// Modifiers (contract 2 §4.8); optional.
    #[serde(default)]
    pub modifiers_doc: Option<String>,
    pub mod_dir: ModDirs,
    /// MARCH list name → `GameData::objects` key.
    #[serde(default)]
    pub comptime_lists: BTreeMap<String, String>,
    /// Where effects run when a new game starts (`GamePack::startup_effects`).
    #[serde(default)]
    pub startup: Option<StartupFile>,
    /// Where new ideologies are written (`[ideologies]`).
    #[serde(default)]
    pub ideologies: IdeologyFiles,
}

/// `[ideologies]`: `own_file = true` writes new ideologies to the mod's
/// own `common/ideologies/<mod_id>_ideologies.txt`; `false` (default) adds
/// them to the game's `00_ideologies.txt` by a patch (crates/march-hoi4/
/// src/ideology.rs).
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IdeologyFiles {
    #[serde(default)]
    pub own_file: bool,
}

/// `[startup]`: `path` relative to the mod folder (`{mod_id}` replaced),
/// `blocks` nested around the effects, outermost first.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StartupFile {
    pub path: String,
    pub blocks: Vec<String>,
}

/// The game's user mod folder per OS, relative to the home folder.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModDirs {
    pub linux: String,
    pub windows: String,
    pub macos: String,
}

impl PackManifest {
    pub fn load(path: &Path) -> Result<PackManifest, PackError> {
        let text = std::fs::read_to_string(path).map_err(|source| PackError::Io {
            path: path.to_owned(),
            source,
        })?;
        toml::from_str(&text).map_err(|source| PackError::Toml {
            path: path.to_owned(),
            source,
        })
    }
}
