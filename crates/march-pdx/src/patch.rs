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
//! ([`CondEval`]).
//!
//! **Scopes.** `Set`, `RemoveItem` and `Remove` reach the top level of the
//! file and the body of every member of a *DLC chain*, recursively (a DLC
//! `if` inside a DLC branch too). A chain is an `if = { … }` followed by its
//! `else_if = { … }` siblings and an optional `else = { … }`; it is a DLC
//! chain when the `limit` of any of its `if` / `else_if` is a DLC condition
//! ([`CondEval::is_dlc_branch`]). Date blocks (`1939.1.1 = { … }`) are not
//! reached: they are bookmarks, handled by [`PatchOp::AppendDateBlock`] and
//! [`drop_later_resets`]. `if`, `else_if`, `else`, `limit` and the keys of
//! paths compare case-insensitively (game files write both `if` and `IF`).
//!
//! **New top-level content** (a `Set` of a key the file never sets, an
//! `AddItem` without an existing key, [`PatchOp::Raw`]) goes just before the
//! first top-level date block, else at the end, so the game's later bookmark
//! blocks still come after it.
//!
//! Ops change nodes in place: a node no op touches is kept as it was, so
//! `write_script` of the patched tree differs from the original's only where
//! the ops changed something. Read files that are written back with
//! [`crate::reader::read_script_verbatim`].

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
    /// Remove every node at `path` wherever it is: at top level, in every
    /// date block and in every `if` / `else_if` / `else`, whatever its
    /// condition, at any depth. With `first`, only blocks whose first
    /// item is `first` (`victory_points = { 6560 5 }`). A block emptied
    /// by the removal goes (a date block too). Used for something that
    /// leaves the file entirely, history included; nothing removed: no
    /// note.
    RemoveEverywhere {
        path: Vec<String>,
        first: Option<PdxValue>,
    },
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
///
/// - `Set`: replaces the value (keeping the operator) of every node at
///   `path` in every scope (module docs); nested paths walk the parent
///   blocks found in every scope. Set nowhere: for a nested path the missing
///   part is added under the last top-level block of the longest existing
///   prefix, else the whole `key = { … }` is new top-level content.
/// - `RemoveItem`: in every scope, a scalar `key = item` goes; in a block
///   `key = { … }` the bare items equal to `item` go, and so does a keyed
///   child named `item` (`set_x = { item = 1 }`); a block this empties goes.
///   An `Ident` and a `Str` with the same text are equal. Nothing removed
///   anywhere: a note ("the game file doesn't have …").
/// - `AddItem`: top level only. Appended to the last top-level block at
///   `path` unless already there; with only scalar `key = …` nodes, a new
///   `key = item` after the last one (unless one already is `item`); else new
///   top-level content.
/// - `Remove`: every node at `path` in every scope; a parent block this
///   empties goes too. Nothing removed: a note.
/// - `AppendDateBlock`: after the last top-level block of the same date
///   (dates compare numerically, `1939.01.01` = `1939.1.1`); else before the
///   first later date block; else after the last date block; else at the end.
/// - `Raw`: new top-level content, in order.
pub fn apply(nodes: &mut Vec<PdxNode>, ops: &[PatchOp], cond: &dyn CondEval) -> Vec<PatchNote> {
    let mut notes = Vec::new();
    for op in ops {
        match op {
            PatchOp::Set { path, value } => set(nodes, path, value, cond),
            PatchOp::RemoveItem { path, item } => {
                if !path.is_empty() && remove_item(nodes, path, item, cond) == 0 {
                    notes.push(PatchNote {
                        path: path.clone(),
                        message: format!(
                            "the game file doesn't have `{}` in `{}`",
                            value_text(item),
                            path.join(" > ")
                        ),
                    });
                }
            }
            PatchOp::AddItem { path, item } => add_item(nodes, path, item),
            PatchOp::Remove { path } => {
                let mut removed = 0;
                visit_scopes(nodes, Some(cond), &mut |scope| {
                    removed += remove_path(scope, path);
                });
                if !path.is_empty() && removed == 0 {
                    notes.push(PatchNote {
                        path: path.clone(),
                        message: format!("the game file doesn't set `{}`", path.join(" > ")),
                    });
                }
            }
            PatchOp::AppendDateBlock { date, nodes: body } => {
                let at = date_block_position(nodes, date);
                nodes.insert(
                    at,
                    PdxNode::new(date.clone(), PdxValue::Block(body.clone())),
                );
            }
            PatchOp::Raw(raw) => {
                let at = insertion_point(nodes);
                nodes.splice(at..at, raw.iter().cloned());
            }
            PatchOp::RemoveEverywhere { path, first } => {
                remove_everywhere(nodes, path, first.as_ref());
            }
        }
    }
    notes
}

/// [`PatchOp::RemoveEverywhere`]: returns the number of nodes removed.
fn remove_everywhere(nodes: &mut Vec<PdxNode>, path: &[String], first: Option<&PdxValue>) -> usize {
    let mut removed = remove_matching(nodes, path, first);
    nodes.retain_mut(|node| {
        let scope =
            date_of(node).is_some() || ["if", "else_if", "else"].iter().any(|k| key_is(node, k));
        if !scope {
            return true;
        }
        let PdxValue::Block(body) = &mut node.value else {
            return true;
        };
        let n = remove_everywhere(body, path, first);
        removed += n;
        !(n > 0 && body.is_empty())
    });
    removed
}

/// [`remove_path`] that, with `first`, removes only blocks whose first
/// item is `first`.
fn remove_matching(nodes: &mut Vec<PdxNode>, path: &[String], first: Option<&PdxValue>) -> usize {
    match path {
        [] => 0,
        [key] => {
            let before = nodes.len();
            nodes.retain(|n| {
                if !key_is(n, key) {
                    return true;
                }
                match (first, &n.value) {
                    (None, _) => false,
                    (Some(f), PdxValue::Block(body)) => !body
                        .first()
                        .is_some_and(|b| b.key.is_empty() && same(&b.value, f)),
                    (Some(_), _) => true,
                }
            });
            before - nodes.len()
        }
        [head, rest @ ..] => {
            let mut removed = 0;
            nodes.retain_mut(|node| {
                if !key_is(node, head) {
                    return true;
                }
                let PdxValue::Block(body) = &mut node.value else {
                    return true;
                };
                let n = remove_matching(body, rest, first);
                removed += n;
                !(n > 0 && body.is_empty())
            });
            removed
        }
    }
}

/// Removes re-sets of `path` in date blocks later than `from` (a change made
/// at `from` carries forward), returning a note per removed re-set.
///
/// Reaches the body of every top-level date block with a date after `from`
/// and every `if` / `else_if` / `else` inside it, recursively, whatever the
/// condition (a later re-set, conditional or not, would undo the change). A
/// parent block emptied by the removal goes; the date block itself stays.
/// An unreadable `from` changes nothing.
#[allow(clippy::ptr_arg)] // pinned signature (part 4 Task 0)
pub fn drop_later_resets(nodes: &mut Vec<PdxNode>, path: &[String], from: &str) -> Vec<PatchNote> {
    let mut notes = Vec::new();
    let Some(from) = parse_date(from) else {
        return notes;
    };
    if path.is_empty() {
        return notes;
    }
    for node in nodes.iter_mut() {
        if date_of(node).is_none_or(|d| d <= from) {
            continue;
        }
        let PdxValue::Block(body) = &mut node.value else {
            continue;
        };
        let mut removed = 0;
        visit_scopes(body, None, &mut |scope| removed += remove_path(scope, path));
        for _ in 0..removed {
            notes.push(PatchNote {
                path: path.to_vec(),
                message: format!(
                    "the game changes this again on {} — your value is kept",
                    node.key
                ),
            });
        }
    }
    notes
}

/// The effective content a player gets up to date `at`: top-level nodes,
/// then each date block ≤ `at` in date order, with DLC branches resolved by
/// `cond.takes` (non-DLC `if`s are kept as they are).
///
/// A chain whose every `if` / `else_if` limit is a DLC condition is replaced
/// by the body (without `limit`) of its first member the player takes (an
/// `else` always takes), resolved again; none taken → nothing. Chains with a
/// non-DLC condition are kept whole. Date blocks of the same date keep file
/// order; an unreadable `at` takes no date block.
pub fn view(nodes: &[PdxNode], at: &str, cond: &dyn CondEval) -> Vec<PdxNode> {
    let mut out = Vec::new();
    resolve(nodes, cond, &mut out, true);
    if let Some(at) = parse_date(at) {
        let mut dated: Vec<(Date, &[PdxNode])> = nodes
            .iter()
            .filter_map(|n| match (&n.value, date_of(n)) {
                (PdxValue::Block(body), Some(d)) if d <= at => Some((d, body.as_slice())),
                _ => None,
            })
            .collect();
        dated.sort_by_key(|(d, _)| *d);
        for (_, body) in dated {
            resolve(body, cond, &mut out, false);
        }
    }
    out
}

// ------------------------------------------------------------- helpers

/// `y.m.d` or `y.m.d.h`, compared as numbers.
type Date = [u32; 4];

fn parse_date(text: &str) -> Option<Date> {
    let parts: Vec<&str> = text.split('.').collect();
    if !(3..=4).contains(&parts.len()) {
        return None;
    }
    let mut date = [0; 4];
    for (slot, part) in date.iter_mut().zip(&parts) {
        if part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        *slot = part.parse().ok()?;
    }
    Some(date)
}

/// The date of a date block (`1939.1.1 = { … }`).
fn date_of(node: &PdxNode) -> Option<Date> {
    match node.value {
        PdxValue::Block(_) => parse_date(&node.key),
        _ => None,
    }
}

fn key_is(node: &PdxNode, key: &str) -> bool {
    node.key.eq_ignore_ascii_case(key)
}

fn is_block(node: &PdxNode, key: &str) -> bool {
    key_is(node, key) && matches!(node.value, PdxValue::Block(_))
}

/// Index after the chain starting with the `if` at `start`.
fn chain_end(nodes: &[PdxNode], start: usize) -> usize {
    let mut i = start + 1;
    while i < nodes.len() && is_block(&nodes[i], "else_if") {
        i += 1;
    }
    if i < nodes.len() && is_block(&nodes[i], "else") {
        i += 1;
    }
    i
}

/// The `if … else_if … else` chains of one level, as index ranges.
fn chains(nodes: &[PdxNode]) -> Vec<std::ops::Range<usize>> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < nodes.len() {
        if is_block(&nodes[i], "if") {
            let end = chain_end(nodes, i);
            out.push(i..end);
            i = end;
        } else {
            i += 1;
        }
    }
    out
}

fn limit(node: &PdxNode) -> Option<&[PdxNode]> {
    let PdxValue::Block(body) = &node.value else {
        return None;
    };
    body.iter()
        .find(|n| is_block(n, "limit"))
        .and_then(|n| match &n.value {
            PdxValue::Block(l) => Some(l.as_slice()),
            _ => None,
        })
}

/// Whether a chain member is conditional (`if` / `else_if`, not `else`).
fn conditional(node: &PdxNode) -> bool {
    !key_is(node, "else")
}

/// The members of a chain: its `if` / `else_if` / `else` nodes, and the
/// `else_if` / `else` written inside a member's block (the game's files
/// write both `if = { … } else = { … }` and `if = { … else = { … } }`,
/// e.g. 1.20 `history/countries/BEL - Belgium.txt`).
fn members(chain: &[PdxNode]) -> Vec<&PdxNode> {
    fn push<'a>(node: &'a PdxNode, out: &mut Vec<&'a PdxNode>) {
        out.push(node);
        if let PdxValue::Block(body) = &node.value {
            for i in orphans(body) {
                push(&body[i], out);
            }
        }
    }
    let mut out = Vec::new();
    for node in chain {
        push(node, &mut out);
    }
    out
}

/// Indices of the `else_if` / `else` blocks of `nodes` that follow no `if`
/// of the same level: the continuation of the chain whose member holds them.
fn orphans(nodes: &[PdxNode]) -> Vec<usize> {
    let ranges = chains(nodes);
    (0..nodes.len())
        .filter(|&i| {
            (is_block(&nodes[i], "else_if") || is_block(&nodes[i], "else"))
                && !ranges.iter().any(|r| r.contains(&i))
        })
        .collect()
}

/// A member's own content: its body without `limit` and without the
/// members nested in it ([`members`]).
fn member_body(body: &[PdxNode]) -> Vec<PdxNode> {
    let nested = orphans(body);
    body.iter()
        .enumerate()
        .filter(|(i, n)| !is_block(n, "limit") && !nested.contains(i))
        .map(|(_, n)| n.clone())
        .collect()
}

fn chain_any_dlc(chain: &[PdxNode], cond: &dyn CondEval) -> bool {
    members(chain)
        .into_iter()
        .filter(|n| conditional(n))
        .any(|n| limit(n).is_some_and(|l| cond.is_dlc_branch(l)))
}

fn chain_all_dlc(chain: &[PdxNode], cond: &dyn CondEval) -> bool {
    members(chain)
        .into_iter()
        .filter(|n| conditional(n))
        .all(|n| limit(n).is_some_and(|l| cond.is_dlc_branch(l)))
}

/// Calls `f` on `nodes` and on the body of every member of every chain
/// below it that `cond` marks as a DLC chain (every chain when `cond` is
/// `None`), recursively.
fn visit_scopes(
    nodes: &mut Vec<PdxNode>,
    cond: Option<&dyn CondEval>,
    f: &mut dyn FnMut(&mut Vec<PdxNode>),
) {
    f(nodes);
    for range in chains(nodes) {
        if cond.is_some_and(|c| !chain_any_dlc(&nodes[range.clone()], c)) {
            continue;
        }
        for node in &mut nodes[range] {
            if let PdxValue::Block(body) = &mut node.value {
                visit_member(body, cond, f);
            }
        }
    }
}

/// [`visit_scopes`] on a chain member's body and on the members nested in
/// it ([`members`]).
fn visit_member(
    body: &mut Vec<PdxNode>,
    cond: Option<&dyn CondEval>,
    f: &mut dyn FnMut(&mut Vec<PdxNode>),
) {
    visit_scopes(body, cond, f);
    for i in orphans(body) {
        if let PdxValue::Block(inner) = &mut body[i].value {
            visit_member(inner, cond, f);
        }
    }
}

/// Calls `f(parent, last_key)` for every block that holds the last key of
/// `path`: `nodes` itself for a one-key path, else every block reached by
/// the parent keys.
fn at_path(nodes: &mut Vec<PdxNode>, path: &[String], f: &mut dyn FnMut(&mut Vec<PdxNode>, &str)) {
    match path {
        [] => {}
        [key] => f(nodes, key),
        [first, rest @ ..] => {
            for node in nodes.iter_mut() {
                if !key_is(node, first) {
                    continue;
                }
                if let PdxValue::Block(body) = &mut node.value {
                    at_path(body, rest, f);
                }
            }
        }
    }
}

/// Where new top-level content goes: before the first date block.
fn insertion_point(nodes: &[PdxNode]) -> usize {
    nodes
        .iter()
        .position(|n| date_of(n).is_some())
        .unwrap_or(nodes.len())
}

/// The text of a scalar value, for comparisons and notes.
fn scalar_text(value: &PdxValue) -> Option<String> {
    match value {
        PdxValue::Ident(s) | PdxValue::Str(s) => Some(s.clone()),
        PdxValue::Int(i) => Some(i.to_string()),
        PdxValue::Fixed(f) => Some(f.to_string()),
        PdxValue::Block(_) | PdxValue::Raw(_) => None,
    }
}

fn same(a: &PdxValue, b: &PdxValue) -> bool {
    a == b || scalar_text(a).is_some_and(|t| Some(t) == scalar_text(b))
}

fn value_text(value: &PdxValue) -> String {
    scalar_text(value).unwrap_or_else(|| {
        crate::write_script(&[PdxNode::bare(value.clone())])
            .trim()
            .to_string()
    })
}

/// `keys[0] = { keys[1] = { … leaf } }`, or `leaf` itself for no keys.
fn wrap(keys: &[String], leaf: PdxNode) -> PdxNode {
    keys.iter().rev().fold(leaf, |inner, key| {
        PdxNode::new(key.clone(), PdxValue::Block(vec![inner]))
    })
}

/// Adds `leaf` under the last block of the longest existing prefix of
/// `parents`, creating the rest; at top level as new top-level content.
fn insert_nested(container: &mut Vec<PdxNode>, top: bool, parents: &[String], leaf: PdxNode) {
    if let Some((first, rest)) = parents.split_first()
        && let Some(i) = container.iter().rposition(|n| is_block(n, first))
        && let PdxValue::Block(body) = &mut container[i].value
    {
        return insert_nested(body, false, rest, leaf);
    }
    let node = wrap(parents, leaf);
    if top {
        let at = insertion_point(container);
        container.insert(at, node);
    } else {
        container.push(node);
    }
}

// ----------------------------------------------------------------- ops

fn set(nodes: &mut Vec<PdxNode>, path: &[String], value: &PdxValue, cond: &dyn CondEval) {
    let Some((last, parents)) = path.split_last() else {
        return;
    };
    let mut found = false;
    visit_scopes(nodes, Some(cond), &mut |scope| {
        at_path(scope, path, &mut |parent, key| {
            for node in parent.iter_mut().filter(|n| key_is(n, key)) {
                node.value = value.clone();
                found = true;
            }
        });
    });
    if !found {
        insert_nested(
            nodes,
            true,
            parents,
            PdxNode::new(last.clone(), value.clone()),
        );
    }
}

/// Number of items removed.
fn remove_item(
    nodes: &mut Vec<PdxNode>,
    path: &[String],
    item: &PdxValue,
    cond: &dyn CondEval,
) -> usize {
    let item_key = scalar_text(item);
    let matches_child = |child: &PdxNode| {
        if child.key.is_empty() {
            same(&child.value, item)
        } else {
            item_key
                .as_deref()
                .is_some_and(|k| child.key.eq_ignore_ascii_case(k))
        }
    };
    let mut removed = 0;
    visit_scopes(nodes, Some(cond), &mut |scope| {
        at_path(scope, path, &mut |parent, key| {
            parent.retain_mut(|node| {
                if !key_is(node, key) {
                    return true;
                }
                match &mut node.value {
                    PdxValue::Block(items) => {
                        let before = items.len();
                        items.retain(|c| !matches_child(c));
                        removed += before - items.len();
                        !(items.is_empty() && before > 0)
                    }
                    value if same(value, item) => {
                        removed += 1;
                        false
                    }
                    _ => true,
                }
            });
        });
    });
    removed
}

fn add_item(nodes: &mut Vec<PdxNode>, path: &[String], item: &PdxValue) {
    let Some((last, parents)) = path.split_last() else {
        return;
    };
    let leaf = PdxNode::new(last.clone(), item.clone());
    let Some(container) = container_mut(nodes, parents) else {
        insert_nested(nodes, true, parents, leaf);
        return;
    };
    let already = container.iter().any(|n| {
        key_is(n, last)
            && match &n.value {
                PdxValue::Block(items) => items
                    .iter()
                    .any(|c| c.key.is_empty() && same(&c.value, item)),
                value => same(value, item),
            }
    });
    if already {
        return;
    }
    if let Some(i) = container.iter().rposition(|n| is_block(n, last)) {
        if let PdxValue::Block(items) = &mut container[i].value {
            items.push(PdxNode::bare(item.clone()));
        }
    } else if let Some(i) = container.iter().rposition(|n| key_is(n, last)) {
        container.insert(i + 1, leaf);
    } else if parents.is_empty() {
        let at = insertion_point(container);
        container.insert(at, leaf);
    } else {
        container.push(leaf);
    }
}

/// The last block reached by `parents` from the top level (`nodes` itself
/// for none).
fn container_mut<'a>(
    nodes: &'a mut Vec<PdxNode>,
    parents: &[String],
) -> Option<&'a mut Vec<PdxNode>> {
    let Some((first, rest)) = parents.split_first() else {
        return Some(nodes);
    };
    let i = nodes.iter().rposition(|n| is_block(n, first))?;
    match &mut nodes[i].value {
        PdxValue::Block(body) => container_mut(body, rest),
        _ => None,
    }
}

/// Removes every node at `path` below `nodes`; parent blocks emptied by it
/// go too. Returns the number of nodes at `path` removed.
fn remove_path(nodes: &mut Vec<PdxNode>, path: &[String]) -> usize {
    match path {
        [] => 0,
        [key] => {
            let before = nodes.len();
            nodes.retain(|n| !key_is(n, key));
            before - nodes.len()
        }
        [first, rest @ ..] => {
            let mut removed = 0;
            nodes.retain_mut(|node| {
                if !key_is(node, first) {
                    return true;
                }
                let PdxValue::Block(body) = &mut node.value else {
                    return true;
                };
                let n = remove_path(body, rest);
                removed += n;
                !(n > 0 && body.is_empty())
            });
            removed
        }
    }
}

fn date_block_position(nodes: &[PdxNode], date: &str) -> usize {
    let Some(date) = parse_date(date) else {
        return nodes.len();
    };
    let dated: Vec<(usize, Date)> = nodes
        .iter()
        .enumerate()
        .filter_map(|(i, n)| date_of(n).map(|d| (i, d)))
        .collect();
    if let Some((i, _)) = dated.iter().rev().find(|(_, d)| *d == date) {
        return i + 1;
    }
    if let Some((i, _)) = dated.iter().find(|(_, d)| *d > date) {
        return *i;
    }
    dated.last().map_or(nodes.len(), |(i, _)| i + 1)
}

/// Appends `nodes` to `out` with DLC chains resolved (see [`view`]); date
/// blocks are skipped at the top level.
fn resolve(nodes: &[PdxNode], cond: &dyn CondEval, out: &mut Vec<PdxNode>, top: bool) {
    let mut i = 0;
    while i < nodes.len() {
        let node = &nodes[i];
        if is_block(node, "if") {
            let end = chain_end(nodes, i);
            let chain = &nodes[i..end];
            if chain_all_dlc(chain, cond) {
                let taken = members(chain)
                    .into_iter()
                    .find(|n| !conditional(n) || limit(n).is_some_and(|l| cond.takes(l)));
                if let Some(PdxNode {
                    value: PdxValue::Block(body),
                    ..
                }) = taken
                {
                    resolve(&member_body(body), cond, out, false);
                }
            } else {
                out.extend(chain.iter().cloned());
            }
            i = end;
            continue;
        }
        if !(top && date_of(node).is_some()) {
            out.push(node.clone());
        }
        i += 1;
    }
}
