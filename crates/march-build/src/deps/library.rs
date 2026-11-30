//! `march-lib.toml`: the manifest at the root of a MARCH library.
//!
//! ```toml
//! [library]
//! version = "1.4.1"          # semver; git tags must agree (v1.4.1 or 1.4.1)
//!
//! [libraries]                # optional, same schema as in mod.toml
//! other = { git = "https://…", version = "2" }
//! ```
//! Sources live in `src/` like in a mod.

use march_project::manifest::LibDep;
use serde::Deserialize;
use std::collections::BTreeMap;

pub const LIBRARY_FILE: &str = "march-lib.toml";

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LibraryManifest {
    pub library: LibrarySection,
    #[serde(default)]
    pub libraries: BTreeMap<String, LibDep>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LibrarySection {
    pub version: semver::Version,
}

impl LibraryManifest {
    pub fn parse(text: &str) -> Result<LibraryManifest, String> {
        let m: LibraryManifest = toml::from_str(text).map_err(|e| e.message().to_owned())?;
        for (name, dep) in &m.libraries {
            check_dep(name, dep)?;
        }
        Ok(m)
    }
}

/// The `[libraries]` rules of contract 3 §2.
pub fn check_dep(name: &str, dep: &LibDep) -> Result<(), String> {
    match (&dep.git, &dep.path) {
        (None, None) => Err(format!("library {name:?} needs `git` or `path`")),
        (Some(_), _) if dep.version.is_none() && dep.rev.is_none() => {
            Err(format!("git library {name:?} needs `version` or `rev`"))
        }
        _ => Ok(()),
    }
}
