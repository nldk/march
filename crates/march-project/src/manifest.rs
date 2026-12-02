//! `mod.toml`.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub r#mod: ModSection,
    #[serde(default)]
    pub mods: BTreeMap<String, ModDep>,
    #[serde(default)]
    pub libraries: BTreeMap<String, LibDep>,
    #[serde(default)]
    pub variants: BTreeMap<String, Variant>,
    #[serde(default, skip_serializing_if = "Localisation::is_empty")]
    pub localisation: Localisation,
}

/// `[localisation]`: translation settings (spec §10).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Localisation {
    /// Languages to translate into besides the default one (e.g.
    /// `["french", "german"]`): columns of `loc/translations.csv`.
    #[serde(default)]
    pub languages: Vec<String>,
}

impl Localisation {
    pub fn is_empty(&self) -> bool {
        self.languages.is_empty()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModSection {
    /// Display name in the launcher.
    pub name: String,
    /// Namespace and prefix for generated names: `^[a-z][a-z0-9_]*$`.
    pub id: String,
    pub version: semver::Version,
    /// Game pack id.
    pub game: String,
    /// Written to the descriptor's `supported_version`.
    pub game_version: String,
    /// DLC the mod needs, named as the game names them (`requires_dlc =
    /// ["By Blood Alone"]`): content of those DLC (sub-units, equipment)
    /// may be used without a `withDlc` guard (Studio part 4).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub requires_dlc: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModDep {
    pub workshop: Option<u64>,
    pub path: Option<PathBuf>,
    /// The mod's name in the launcher (what the descriptor's `dependencies`
    /// lists). Default: the `[mods]` key. The key itself is the id used by
    /// `mod("…")`, `--with` and `[variants]`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

impl ModDep {
    /// The launcher name: `name`, else the `[mods]` key.
    pub fn launcher_name<'a>(&'a self, key: &'a str) -> &'a str {
        self.name.as_deref().unwrap_or(key)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LibDep {
    pub git: Option<String>,
    pub path: Option<PathBuf>,
    pub version: Option<semver::VersionReq>,
    pub rev: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Variant {
    /// Keys of `[mods]` this build variant is built against.
    pub with: Vec<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum ManifestError {
    #[error("mod.toml: {0}")]
    Toml(#[from] toml::de::Error),
    #[error(
        "mod id {0:?} must be lowercase letters, digits and single _, start with a letter and not end with _"
    )]
    InvalidId(String),
    #[error("mod dependency {0:?} needs `workshop` or `path`")]
    ModWithoutSource(String),
    #[error("library {0:?} needs `git` or `path`")]
    LibraryWithoutSource(String),
    #[error("git library {0:?} needs `version` or `rev`")]
    GitWithoutVersion(String),
    #[error("variant {variant:?} uses mod {name:?}, which is not in [mods]")]
    UnknownVariantMod { variant: String, name: String },
}

fn valid_id(id: &str) -> bool {
    let mut chars = id.chars();
    chars.next().is_some_and(|c| c.is_ascii_lowercase())
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
        && !id.contains("__")
        && !id.ends_with('_')
}

impl Manifest {
    pub fn parse(text: &str) -> Result<Manifest, ManifestError> {
        let m: Manifest = toml::from_str(text)?;
        if !valid_id(&m.r#mod.id) {
            return Err(ManifestError::InvalidId(m.r#mod.id));
        }
        for (name, dep) in &m.mods {
            if dep.workshop.is_none() && dep.path.is_none() {
                return Err(ManifestError::ModWithoutSource(name.clone()));
            }
        }
        for (name, lib) in &m.libraries {
            match (&lib.git, &lib.path) {
                (None, None) => return Err(ManifestError::LibraryWithoutSource(name.clone())),
                (Some(_), _) if lib.version.is_none() && lib.rev.is_none() => {
                    return Err(ManifestError::GitWithoutVersion(name.clone()));
                }
                _ => {}
            }
        }
        for (variant, v) in &m.variants {
            if let Some(name) = v.with.iter().find(|n| !m.mods.contains_key(*n)) {
                return Err(ManifestError::UnknownVariantMod {
                    variant: variant.clone(),
                    name: name.clone(),
                });
            }
        }
        Ok(m)
    }
}
