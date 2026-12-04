//! `march.ids.toml`: stable numeric IDs (events), committed with the mod so
//! reordering or removing source never renumbers existing IDs (save games),
//! and the ordered lists of numbered mod objects (`[numbered]`: a mod's new
//! states, numbered gap-free after the game's own).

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
    /// Numbered mod objects (a construct's `adds object <Kind> numbered`):
    /// kind → keys in numbering order. An object's number is the game's
    /// highest of that kind plus its 1-based place here, so the list has
    /// no gaps and removing an entry moves the later ones down.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    numbered: BTreeMap<String, Vec<String>>,
}

/// A numbered mod object of a build: a declaration of a construct that
/// `adds object <kind> numbered` (contract 2 §5), with the number it got.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NumberedObject {
    /// The game object kind (`State`).
    pub kind: String,
    /// `<module path>::<Name>`, as listed in `[numbered]`.
    pub key: String,
    /// The declaration's MARCH name (`Kempen`).
    pub name: String,
    /// What it is called (its `name = "…"` field), else [`Self::name`].
    pub display: String,
    /// The game's highest number of `kind` plus the key's place in the list.
    pub number: u32,
    /// Plain top-level values of the declaration (`owner = BEL`) whose
    /// names the game's objects of `kind` use as props, so compile-time
    /// code reads them like a game object's (`s.owner`).
    pub props: std::collections::BTreeMap<String, String>,
    /// The declaration's name.
    pub span: Span,
    /// The build had no game objects of `kind` to number after: `number`
    /// is only the place in the list, and nothing may be written (E0705).
    pub degraded: bool,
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

    /// The numbered objects of `kind` this build declares (`declared`, keys
    /// `<module path>::<Name>`), each with its 1-based place: keys already
    /// listed keep their order, keys no longer declared are dropped, new
    /// keys are appended in the order given. The list is updated (and
    /// removed when empty).
    pub fn numbered(&mut self, kind: &str, declared: &[String]) -> Vec<(String, u32)> {
        let wanted: std::collections::BTreeSet<&str> =
            declared.iter().map(String::as_str).collect();
        let mut list: Vec<String> = self
            .numbered
            .remove(kind)
            .unwrap_or_default()
            .into_iter()
            .filter(|k| wanted.contains(k.as_str()))
            .collect();
        for key in declared {
            if !list.contains(key) {
                list.push(key.clone());
            }
        }
        let out = list
            .iter()
            .enumerate()
            .map(|(i, k)| (k.clone(), i as u32 + 1))
            .collect();
        if !list.is_empty() {
            self.numbered.insert(kind.to_owned(), list);
        }
        out
    }

    /// `@renamedFrom(Old)` on a numbered object: `new` takes `old`'s place
    /// in `kind`'s list. `false` when `old` is not listed (or `new` already is).
    pub fn rename_numbered(&mut self, kind: &str, old: &str, new: &str) -> bool {
        let Some(list) = self.numbered.get_mut(kind) else {
            return false;
        };
        if list.iter().any(|k| k == new) {
            return false;
        }
        match list.iter_mut().find(|k| *k == old) {
            Some(k) => {
                *k = new.to_owned();
                true
            }
            None => false,
        }
    }

    /// The stored order of `kind`'s numbered objects.
    pub fn numbered_keys(&self, kind: &str) -> &[String] {
        self.numbered
            .get(kind)
            .map(Vec::as_slice)
            .unwrap_or_default()
    }
}
