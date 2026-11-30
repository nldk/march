//! `march.ids.toml`: stable numeric IDs (events), committed with the mod so
//! reordering or removing source never renumbers existing IDs (save games).

use march_diagnostics::{Diagnostic, Span};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct IdRegistry {
    /// Next number to hand out. Never decreases, so a number is never reused,
    /// even after pinning the highest key to a lower number.
    #[serde(default)]
    next: u32,
    /// Key: `<source path>::<qualified name>`; value: numeric ID.
    #[serde(default)]
    ids: BTreeMap<String, u32>,
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum IdError {
    #[error("id {id} is already used by {other}")]
    Taken { id: u32, other: String },
}

impl IdError {
    /// E0702 at the `@id` that tried to pin.
    pub fn to_diagnostic(&self, span: Span) -> Diagnostic {
        Diagnostic::error("E0702", self.to_string(), span)
    }
}

impl IdRegistry {
    pub fn load(text: &str) -> Result<IdRegistry, toml::de::Error> {
        let mut reg: IdRegistry = toml::from_str(text)?;
        reg.next = reg.next.max(reg.ids.values().max().map_or(1, |m| m + 1));
        Ok(reg)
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
        let id = self.next.max(1);
        self.ids.insert(key.to_owned(), id);
        self.next = id + 1;
        id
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
        self.next = self.next.max(id + 1);
        Ok(())
    }

    /// `@renamedFrom(Old)`: moves `old`'s number to `new` and drops `old`.
    /// Returns the moved number, or `None` if `old` has no entry.
    pub fn rename(&mut self, old: &str, new: &str) -> Option<u32> {
        let id = self.ids.remove(old)?;
        self.ids.insert(new.to_owned(), id);
        Some(id)
    }

    pub fn get(&self, key: &str) -> Option<u32> {
        self.ids.get(key).copied()
    }

    /// Every `(key, id)`, sorted by key (stale entries included).
    pub fn entries(&self) -> impl Iterator<Item = (&str, u32)> {
        self.ids.iter().map(|(k, v)| (k.as_str(), *v))
    }
}
