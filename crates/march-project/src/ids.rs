//! `march.ids.toml`: stable numeric IDs (events), committed with the mod so
//! reordering or removing source never renumbers existing IDs (save games).

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct IdRegistry {
    /// Key: `<source path>::<qualified name>`; value: numeric ID.
    #[serde(default)]
    ids: BTreeMap<String, u32>,
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum IdError {
    #[error("id {id} is already used by {other}")]
    Taken { id: u32, other: String },
}

impl IdRegistry {
    pub fn load(text: &str) -> Result<IdRegistry, toml::de::Error> {
        toml::from_str(text)
    }

    pub fn to_toml(&self) -> String {
        toml::to_string(self).expect("id registry serialises")
    }

    /// Existing ID for `key`, or the next unused number (max + 1, starting at 1).
    /// Numbers of removed keys are never reused because their entries stay.
    pub fn assign(&mut self, key: &str) -> u32 {
        if let Some(&id) = self.ids.get(key) {
            return id;
        }
        let next = self.ids.values().max().map_or(1, |m| m + 1);
        self.ids.insert(key.to_owned(), next);
        next
    }

    /// Pins `key` to `id` (from `@id`). Errors if another key holds `id`.
    pub fn pin(&mut self, key: &str, id: u32) -> Result<(), IdError> {
        if let Some((other, _)) = self
            .ids
            .iter()
            .find(|(k, v)| **v == id && k.as_str() != key)
        {
            return Err(IdError::Taken {
                id,
                other: other.clone(),
            });
        }
        self.ids.insert(key.to_owned(), id);
        Ok(())
    }

    pub fn get(&self, key: &str) -> Option<u32> {
        self.ids.get(key).copied()
    }
}
