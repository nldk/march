//! Edits to a loaded map (Studio parts 4 and 5).

use crate::input::{ProvinceId, StateId};
use std::collections::BTreeSet;

/// What was changed since loading (or the last [`crate::Map::clear_edited`]):
/// what a later save has to write.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Edited {
    /// States changed, added or removed.
    pub states: BTreeSet<StateId>,
    /// Provinces whose definition or pixels changed.
    pub provinces: BTreeSet<ProvinceId>,
    /// Countries changed or added.
    pub countries: BTreeSet<String>,
    /// The province raster changed.
    pub raster: bool,
}
