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
    /// DLC the mod needs: their content may be used anywhere, not only
    /// inside a pack's DLC-conditional blocks (contract 3 §2).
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

/// `text` (a `mod.toml`) with `dlcs` added to `[mod] requires_dlc`, as a
/// minimal text edit: the items are appended inside an existing array,
/// else a `requires_dlc = [..]` line is added after the last entry of
/// `[mod]`. Everything else (comments, order, spacing) is kept. DLC already
/// listed are skipped. `Err` when `[mod]` can't be found or the result
/// would not be a valid manifest.
pub fn with_required_dlc(text: &str, dlcs: &[String]) -> Result<String, String> {
    let current = Manifest::parse(text).map_err(|e| e.to_string())?;
    let mut new: Vec<&String> = Vec::new();
    for d in dlcs {
        if !current.r#mod.requires_dlc.contains(d) && !new.contains(&d) {
            new.push(d);
        }
    }
    if new.is_empty() {
        return Ok(text.to_owned());
    }
    let quoted: Vec<String> = new
        .iter()
        .map(|d| toml::Value::String((*d).clone()).to_string())
        .collect();
    let out = match table_key(text, "mod", "requires_dlc") {
        Some(value_start) => {
            let open = value_start
                + text[value_start..]
                    .find('[')
                    .ok_or("requires_dlc is not a list")?;
            let close = array_end(text, open).ok_or("requires_dlc's list is not closed")?;
            let inner = &text[open + 1..close];
            let last = inner.trim_end();
            let (at, insert) = if last.trim().is_empty() {
                (open + 1, quoted.join(", "))
            } else if last.ends_with(',') {
                (open + 1 + last.len(), format!(" {}", quoted.join(", ")))
            } else {
                (open + 1 + last.len(), format!(", {}", quoted.join(", ")))
            };
            format!("{}{}{}", &text[..at], insert, &text[at..])
        }
        None => {
            let at = table_end(text, "mod").ok_or("mod.toml has no [mod] table")?;
            let mut line = format!("requires_dlc = [{}]\n", quoted.join(", "));
            if at > 0 && !text[..at].ends_with('\n') {
                line.insert(0, '\n');
            }
            format!("{}{}{}", &text[..at], line, &text[at..])
        }
    };
    let parsed = Manifest::parse(&out).map_err(|e| format!("mod.toml would not be valid: {e}"))?;
    if new.iter().all(|d| parsed.r#mod.requires_dlc.contains(d)) {
        Ok(out)
    } else {
        Err("requires_dlc could not be edited".into())
    }
}

/// The header of a TOML line (`[mod]` → `mod`), if it is one.
fn header(line: &str) -> Option<&str> {
    let t = line.trim();
    (t.starts_with('[') && !t.starts_with("[[")).then(|| {
        let t = t.split('#').next().unwrap_or(t).trim();
        t.trim_start_matches('[').trim_end_matches(']').trim()
    })
}

/// The offset just after `key =` inside `[table]`.
fn table_key(text: &str, table: &str, key: &str) -> Option<usize> {
    let mut inside = false;
    let mut offset = 0;
    for line in text.split_inclusive('\n') {
        if let Some(h) = header(line) {
            inside = h == table;
        } else if inside {
            let t = line.trim_start();
            for k in [key.to_owned(), format!("\"{key}\"")] {
                if let Some(rest) = t.strip_prefix(k.as_str())
                    && let Some(after) = rest.trim_start().strip_prefix('=')
                {
                    return Some(offset + line.len() - after.len());
                }
            }
        }
        offset += line.len();
    }
    None
}

/// Where a new entry of `[table]` goes: after its last non-blank,
/// non-comment line.
fn table_end(text: &str, table: &str) -> Option<usize> {
    let mut inside = false;
    let mut end = None;
    let mut offset = 0;
    for line in text.split_inclusive('\n') {
        if let Some(h) = header(line) {
            inside = h == table;
            if inside {
                end = Some(offset + line.len());
            }
        } else if inside {
            let t = line.trim();
            if !t.is_empty() && !t.starts_with('#') {
                end = Some(offset + line.len());
            }
        }
        offset += line.len();
    }
    end
}

/// The offset of the `]` closing the array opened at `open` (strings and
/// comments skipped).
fn array_end(text: &str, open: usize) -> Option<usize> {
    let b = text.as_bytes();
    let mut depth = 0usize;
    let mut i = open;
    while i < b.len() {
        match b[i] {
            q @ (b'"' | b'\'') => {
                i += 1;
                while i < b.len() && b[i] != q {
                    if b[i] == b'\\' && q == b'"' {
                        i += 1;
                    }
                    i += 1;
                }
            }
            b'#' => {
                while i < b.len() && b[i] != b'\n' {
                    i += 1;
                }
                continue;
            }
            b'[' => depth += 1,
            b']' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}
