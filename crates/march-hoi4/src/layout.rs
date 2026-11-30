//! Focus tree layout: automatic, layered by prerequisites, with `@layout`
//! overrides (spec §4.3, §6.2).
//!
//! 1. **Rows.** A focus sits one row below its lowest prerequisite (longest
//!    prerequisite path); focuses without prerequisites are on row 0.
//! 2. **Columns.** Each focus's *primary parent* is its lowest prerequisite
//!    (the first one on a tie). Over that forest, leaves take consecutive
//!    slots two game units apart and parents are centred over their
//!    children, so branches never share columns.
//! 3. **Overrides**, in dependency order: `At` is exact; `Below`/`RightOf`/
//!    `LeftOf` place one row below / two units right / two units left of the
//!    target's final position. Auto-placed descendants (primary-parent
//!    subtree) move along with an overridden focus.
//! 4. **No overlap.** `At` focuses claim their cells first (two on one cell:
//!    E1314); other focuses that land on a taken cell move right in steps of
//!    two until free.
//! 5. Without `At` pins, everything is shifted so the leftmost focus is at
//!    x = 0.
//!
//! Codes: E1312 `@layout` names a focus not in this tree, E1313 `@layout`
//! hints form a cycle, E1314 two focuses pinned to the same position.

use march_diagnostics::{Diagnostic, Span};
use march_ir::ir::LayoutHint;
use std::collections::HashMap;

/// One focus as layout sees it.
#[derive(Debug, Clone, PartialEq)]
pub struct FocusNode {
    /// Generated ID.
    pub id: String,
    /// IDs of every focus named in `requires`, in source order.
    pub prereqs: Vec<String>,
    pub hint: Option<LayoutHint>,
    pub span: Span,
}

/// Horizontal distance between neighbouring focuses, in game units.
const STEP: i32 = 2;

/// Finds a hint target: an exact ID, else the focus whose generated ID ends
/// in `__<target>` (the checker may hand over the MARCH name).
fn resolve(index: &HashMap<&str, usize>, nodes: &[FocusNode], target: &str) -> Option<usize> {
    if let Some(&i) = index.get(target) {
        return Some(i);
    }
    let suffix = format!("__{target}");
    let mut found = nodes
        .iter()
        .enumerate()
        .filter(|(_, n)| n.id.ends_with(&suffix));
    match (found.next(), found.next()) {
        (Some((i, _)), None) => Some(i),
        _ => None,
    }
}

fn rows(nodes: &[FocusNode], prereqs: &[Vec<usize>]) -> Vec<i32> {
    // Kahn's order; focuses in prerequisite cycles follow in source order and
    // ignore prerequisites not yet placed.
    let n = nodes.len();
    let mut pending: Vec<usize> = prereqs.iter().map(Vec::len).collect();
    let mut dependants = vec![Vec::new(); n];
    for (i, ps) in prereqs.iter().enumerate() {
        for &p in ps {
            dependants[p].push(i);
        }
    }
    let mut order: Vec<usize> = (0..n).filter(|&i| pending[i] == 0).collect();
    let mut k = 0;
    while k < order.len() {
        for &d in &dependants[order[k]] {
            pending[d] -= 1;
            if pending[d] == 0 {
                order.push(d);
            }
        }
        k += 1;
    }
    let mut placed = vec![false; n];
    for &i in &order {
        placed[i] = true;
    }
    order.extend((0..n).filter(|&i| !placed[i]));
    let mut y: Vec<Option<i32>> = vec![None; n];
    for i in order {
        let row = prereqs[i]
            .iter()
            .filter_map(|&p| y[p])
            .max()
            .map_or(0, |m| m + 1);
        y[i] = Some(row);
    }
    y.into_iter().map(|r| r.unwrap_or(0)).collect()
}

/// Positions `(x, y)` in game coordinates, one per node, same order.
pub fn layout(nodes: &[FocusNode]) -> Result<Vec<(i32, i32)>, Vec<Diagnostic>> {
    let n = nodes.len();
    let index: HashMap<&str, usize> = nodes
        .iter()
        .enumerate()
        .map(|(i, f)| (f.id.as_str(), i))
        .collect();
    let prereqs: Vec<Vec<usize>> = nodes
        .iter()
        .enumerate()
        .map(|(i, f)| {
            let mut ps: Vec<usize> = Vec::new();
            for p in &f.prereqs {
                if let Some(&j) = index.get(p.as_str())
                    && j != i
                    && !ps.contains(&j)
                {
                    ps.push(j);
                }
            }
            ps
        })
        .collect();
    let y = rows(nodes, &prereqs);

    // Primary parents: the lowest prerequisite above this focus.
    let parent: Vec<Option<usize>> = (0..n)
        .map(|i| {
            let mut best: Option<usize> = None;
            for &p in &prereqs[i] {
                if y[p] < y[i] && best.is_none_or(|b| y[p] > y[b]) {
                    best = Some(p);
                }
            }
            best
        })
        .collect();
    let mut children = vec![Vec::new(); n];
    for (i, p) in parent.iter().enumerate() {
        if let Some(p) = *p {
            children[p].push(i);
        }
    }

    // Columns: iterative post-order over the primary-parent forest.
    let mut x = vec![0i32; n];
    let mut slot = 0i32;
    for root in (0..n).filter(|&i| parent[i].is_none()) {
        let mut stack = vec![(root, false)];
        while let Some((i, done)) = stack.pop() {
            if done || children[i].is_empty() {
                x[i] = match (children[i].first(), children[i].last()) {
                    (Some(&f), Some(&l)) => (x[f] + x[l]).div_euclid(2),
                    _ => {
                        slot += 1;
                        (slot - 1) * STEP
                    }
                };
            } else {
                stack.push((i, true));
                stack.extend(children[i].iter().rev().map(|&c| (c, false)));
            }
        }
    }

    // Overrides.
    let mut errors = Vec::new();
    let mut target: Vec<Option<usize>> = vec![None; n];
    for (i, f) in nodes.iter().enumerate() {
        let name = match &f.hint {
            Some(LayoutHint::Below(t) | LayoutHint::RightOf(t) | LayoutHint::LeftOf(t)) => t,
            _ => continue,
        };
        match resolve(&index, nodes, name) {
            Some(t) => target[i] = Some(t),
            None => errors.push(
                Diagnostic::error(
                    "E1312",
                    format!("`@layout` refers to `{name}`, which is not a focus of this tree"),
                    f.span,
                )
                .with_help("name a focus declared in the same focusTree"),
            ),
        }
    }
    if !errors.is_empty() {
        return Err(errors);
    }
    let hinted = |i: usize| nodes[i].hint.is_some();
    // The hinted focus whose move carries `i` along (itself if hinted).
    let anchor = |mut i: usize| -> Option<usize> {
        loop {
            if hinted(i) {
                return Some(i);
            }
            i = parent[i]?;
        }
    };
    let deps: Vec<Option<usize>> = (0..n).map(|i| target[i].and_then(anchor)).collect();
    let mut order = Vec::new();
    let mut state = vec![0u8; n]; // 0 new, 1 visiting, 2 done
    for start in (0..n).filter(|&i| hinted(i)) {
        let mut chain = Vec::new();
        let mut i = start;
        loop {
            match state[i] {
                2 => break,
                1 => {
                    let f = &nodes[i];
                    errors.push(Diagnostic::error(
                        "E1313",
                        format!("`@layout` hints of `{}` form a cycle", f.id),
                        f.span,
                    ));
                    break;
                }
                _ => {}
            }
            state[i] = 1;
            chain.push(i);
            match deps[i] {
                Some(d) => i = d,
                None => break,
            }
        }
        for &c in chain.iter().rev() {
            if state[c] == 1 {
                state[c] = 2;
                order.push(c);
            }
        }
    }
    if !errors.is_empty() {
        return Err(errors);
    }
    let mut pos: Vec<(i32, i32)> = (0..n).map(|i| (x[i], y[i])).collect();
    for &i in &order {
        let new = match (&nodes[i].hint, target[i]) {
            (Some(LayoutHint::At { x, y }), _) => (*x, *y),
            (Some(LayoutHint::Below(_)), Some(t)) => (pos[t].0, pos[t].1 + 1),
            (Some(LayoutHint::RightOf(_)), Some(t)) => (pos[t].0 + STEP, pos[t].1),
            (Some(LayoutHint::LeftOf(_)), Some(t)) => (pos[t].0 - STEP, pos[t].1),
            _ => continue,
        };
        let (dx, dy) = (new.0 - pos[i].0, new.1 - pos[i].1);
        // Move the focus and its auto-placed subtree.
        let mut stack = vec![i];
        while let Some(j) = stack.pop() {
            pos[j] = (pos[j].0 + dx, pos[j].1 + dy);
            stack.extend(children[j].iter().filter(|&&c| !hinted(c)));
        }
    }

    // Claim cells: pins, then other hinted focuses, then the rest.
    let pinned = |i: usize| matches!(nodes[i].hint, Some(LayoutHint::At { .. }));
    let mut claim_order: Vec<usize> = (0..n).filter(|&i| pinned(i)).collect();
    claim_order.extend(order.iter().copied().filter(|&i| !pinned(i)));
    claim_order.extend((0..n).filter(|&i| !hinted(i)));
    let mut taken: HashMap<(i32, i32), usize> = HashMap::new();
    for i in claim_order {
        let mut cell = pos[i];
        if let Some(&other) = taken.get(&cell) {
            if pinned(i) {
                errors.push(
                    Diagnostic::error(
                        "E1314",
                        format!(
                            "`{}` is pinned to x = {}, y = {}, where `{}` already is",
                            nodes[i].id, cell.0, cell.1, nodes[other].id
                        ),
                        nodes[i].span,
                    )
                    .with_label(nodes[other].span, "also pinned here"),
                );
                continue;
            }
            while taken.contains_key(&cell) {
                cell.0 += STEP;
            }
        }
        pos[i] = cell;
        taken.insert(cell, i);
    }
    if !errors.is_empty() {
        return Err(errors);
    }
    if !(0..n).any(pinned)
        && let Some(min_x) = pos.iter().map(|p| p.0).min()
    {
        for p in &mut pos {
            p.0 -= min_x;
        }
    }
    Ok(pos)
}
