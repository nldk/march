//! `march new <name>`.

use crate::error::BuildError;
use crate::pack::load_pack;
use crate::session::PackRegistration;
use march_project::Manifest;
use march_project::naming::sanitize;
use std::fs;
use std::path::{Path, PathBuf};

/// What to create. `game`, `game_version` and `main_template` come from the
/// selected game pack's registration (the core has no game-specific text).
#[derive(Debug, Clone)]
pub struct NewOptions {
    pub path: PathBuf,
    /// Explicit `mod.id`; derived from the folder name when `None`.
    pub id: Option<String>,
    pub game: String,
    pub game_version: String,
    /// Contents of `src/main.march`.
    pub main_template: String,
}

/// `game_version` for a new project: the pack's choice for the game at
/// `game_dir` (or the detected install, or none installed), else the
/// registration's fallback.
pub fn default_game_version(registration: &PackRegistration, game_dir: Option<&Path>) -> String {
    let Ok(pack) = load_pack(registration) else {
        return registration.game_version.to_owned();
    };
    let install = game_dir
        .map(Path::to_owned)
        .or_else(|| pack.detect_install());
    let installed = install.and_then(|i| pack.installed_version(&i));
    pack.new_game_version(installed.as_deref())
        .unwrap_or_else(|| registration.game_version.to_owned())
}

/// A valid `mod.id` from a display name: ASCII-folded, lowercase, single `_`
/// separators, starting with a letter (`mod_` is prefixed otherwise).
pub fn derive_mod_id(name: &str) -> String {
    let id = sanitize(name).to_ascii_lowercase();
    let id = id.trim_matches('_');
    if id.is_empty() {
        "my_mod".to_owned()
    } else if id.starts_with(|c: char| c.is_ascii_lowercase()) {
        id.to_owned()
    } else {
        format!("mod_{id}")
    }
}

fn toml_string(s: &str) -> String {
    toml::Value::String(s.to_owned()).to_string()
}

/// `.march-studio/` holds MARCH Studio's panel layout (UI state, not mod content).
const GITIGNORE: &str = "target/\n.march-studio/\n";

/// Creates the project folder. Refuses an existing non-empty folder; nothing
/// is written when the options are invalid.
pub fn new_project(opts: &NewOptions) -> Result<(), BuildError> {
    let path = &opts.path;
    if path.exists() {
        let empty = path.is_dir()
            && fs::read_dir(path)
                .map_err(BuildError::io(path))?
                .next()
                .is_none();
        if !empty {
            return Err(BuildError::NotEmpty(path.clone()));
        }
    }
    let name = dunce::canonicalize(path)
        .unwrap_or_else(|_| path.clone())
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "My Mod".to_owned());
    let id = opts.id.clone().unwrap_or_else(|| derive_mod_id(&name));
    let manifest = format!(
        "[mod]\nname = {}\nid = {}\nversion = \"0.1.0\"\ngame = {}\ngame_version = {}\n\n\
         # Other mods this one needs, e.g.\n\
         # kr = {{ workshop = 1521695605, name = \"Kaiserreich\" }}\n[mods]\n\n\
         # MARCH libraries, e.g.\n\
         # my-helpers = {{ path = \"../my-helpers\" }}\n[libraries]\n",
        toml_string(&name),
        toml_string(&id),
        toml_string(&opts.game),
        toml_string(&opts.game_version),
    );
    Manifest::parse(&manifest).map_err(|e| BuildError::Invalid(e.to_string()))?;

    let write = |rel: &str, text: &str| -> Result<(), BuildError> {
        let file = path.join(rel);
        fs::create_dir_all(file.parent().expect("has parent")).map_err(BuildError::io(&file))?;
        fs::write(&file, text).map_err(BuildError::io(&file))
    };
    write("mod.toml", &manifest)?;
    write("src/main.march", &opts.main_template)?;
    write(".gitignore", GITIGNORE)?;
    let icons = path.join("icons");
    fs::create_dir_all(&icons).map_err(BuildError::io(&icons))?;
    Ok(())
}
