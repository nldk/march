//! Changes on top of a game file (Studio part 4, "approach A"): a mod's
//! setup becomes [`PatchOp`]s applied to the game's own parsed file, and the
//! complete file is written back under the same name. Everything not
//! touched is kept as it was, in order.
//!
//! Semantics (spec docs/superpowers/specs/2026-12-02-march-studio-part4-setup-design.md §2–3):
//! - [`PatchOp::Set`] replaces the value at top level **and in every DLC
//!   branch** (and its `else` / `else_if` siblings) that sets that key;
//! - [`PatchOp::RemoveItem`] / [`PatchOp::Remove`] reach every branch too;
//! - [`PatchOp::AddItem`] and new keys are unconditional (top level);
//! - [`PatchOp::AppendDateBlock`] goes after the game's blocks of that date.
//!
//! Game-agnostic: what counts as a DLC condition is the pack's
//! ([`CondEval`]). Track A of the part 4 plan implements this module.

use crate::{PdxNode, PdxValue};

/// One change to a parsed game file. Paths are keys from the top of the
/// file, e.g. `["set_politics", "ruling_party"]`.
#[derive(Debug, Clone, PartialEq)]
pub enum PatchOp {
    /// Replace the value of `path` everywhere it is set; add it at top
    /// level if the file never sets it.
    Set { path: Vec<String>, value: PdxValue },
    /// Remove one item from a list or from repeated keys at `path`
    /// (`add_ideas = X` and `add_ideas = { X Y }` alike), in every branch.
    RemoveItem { path: Vec<String>, item: PdxValue },
    /// Add one item to the list / repeated key at `path`, unconditionally.
    AddItem { path: Vec<String>, item: PdxValue },
    /// Remove every occurrence of `path`.
    Remove { path: Vec<String> },
    /// A `date = { … }` block placed after the game's blocks of that date
    /// (or in date order if the game has none), so it runs last.
    AppendDateBlock { date: String, nodes: Vec<PdxNode> },
    /// Nodes appended at top level as they are (e.g. a `has_dlc` `if` from
    /// `withDlc`, scoped diplomacy effects).
    Raw(Vec<PdxNode>),
}

/// Something the Studio should tell the user about a patch, e.g. "the game
/// changes this again on 1939.1.1 — your value is kept".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PatchNote {
    pub path: Vec<String>,
    pub message: String,
}

/// The pack's view of conditions in a game file.
pub trait CondEval {
    /// Whether an `if`'s `limit` is a DLC condition (e.g. `has_dlc`,
    /// possibly inside `NOT` / `OR` / `AND`).
    fn is_dlc_branch(&self, limit: &[PdxNode]) -> bool;
    /// For a DLC branch: whether the player being previewed takes it.
    fn takes(&self, limit: &[PdxNode]) -> bool;
}

/// Applies `ops` in order. Returns notes for the Studio.
pub fn apply(nodes: &mut Vec<PdxNode>, ops: &[PatchOp], cond: &dyn CondEval) -> Vec<PatchNote> {
    let _ = (nodes, ops, cond);
    todo!("part 4 track A")
}

/// Removes re-sets of `path` in date blocks later than `from` (a change made
/// at `from` carries forward), returning a note per removed re-set.
pub fn drop_later_resets(nodes: &mut Vec<PdxNode>, path: &[String], from: &str) -> Vec<PatchNote> {
    let _ = (nodes, path, from);
    todo!("part 4 track A")
}

/// The effective content a player gets up to date `at`: top-level nodes,
/// then each date block ≤ `at` in date order, with DLC branches resolved by
/// `cond.takes` (non-DLC `if`s are kept as they are).
pub fn view(nodes: &[PdxNode], at: &str, cond: &dyn CondEval) -> Vec<PdxNode> {
    let _ = (nodes, at, cond);
    todo!("part 4 track A")
}
