//! `march.lock`: exact resolved library versions.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Lockfile {
    #[serde(default, rename = "library")]
    pub libraries: Vec<LockedLib>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LockedLib {
    pub name: String,
    pub version: semver::Version,
    /// `git+<url>#<commit>` or `path+<relative path>`.
    pub source: String,
    /// SHA-256 of the library's source files, hex.
    pub checksum: String,
}

impl Lockfile {
    pub fn parse(text: &str) -> Result<Lockfile, toml::de::Error> {
        toml::from_str(text)
    }

    pub fn to_toml(&self) -> String {
        toml::to_string(self).expect("lockfile serialises")
    }
}
