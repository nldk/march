//! What the Map tab's States mode writes (Studio part 5): provinces moved
//! between states, new states, merging a new state away, province terrain.
//!
//! The ops live with the state code model in
//! `march_studio_inspector::model::state_ops` (the Inspector's state card
//! merges and renames states too); this module is their home for the
//! setup editors and the Map tab.

pub use march_studio_inspector::model::state_ops::*;
