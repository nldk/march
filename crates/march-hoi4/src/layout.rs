//! Focus tree layout: automatic, layered by prerequisites, with `@layout`
//! overrides (spec §4.3, §6.2).
//!
//! 1. **Rows.** A focus sits one row below its lowest prerequisite (longest
//!    prerequisite path); focuses without prerequisites are on row 0.
//! 2. **Columns.** Each focus's *primary parent* is its lowest prerequisite
//!    (the first one on a tie). Over that forest, leaves take consecutive
//!    slots two game units apart and parents are centred over their
//!    children, so branches never share columns.
//! 3. **Placement**, one focus at a time, each after its *anchor* (the
//!    target of its `Below`/`RightOf`/`LeftOf` hint, else its primary
//!    parent); among focuses whose anchor is placed, `At` pins go first,
//!    then other hinted focuses, then the rest. `At` is exact; `Below`/
//!    `RightOf`/`LeftOf` mean one row below / two units right / two units
//!    left of the anchor's *final* position; an auto-placed focus keeps its
//!    column offset from its primary parent's final position, so a moved
//!    focus takes its whole auto-placed subtree along. `Offset` focuses are
//!    placed here as if they had no hint (their *base* position).
//! 4. **No overlap.** Focus boxes are two units wide: a focus closer than
//!    two units to an already placed one on its row slides away one unit at
//!    a time (left for `LeftOf`, else right) until free; pins that close are
//!    E1314.
//! 5. **Leftmost shift.** Auto-placed roots are shifted so that the same
//!    placement *without* `At` pins and offsets has its leftmost focus at
//!    x = 0. Pins and offsets never change the shift, so pinning or moving
//!    one focus never moves another.
//! 6. **Offsets** (`@layout(dx:, dy:)`), in source order: the focus moves by
//!    `(dx, dy)` from its base position, sliding on (left if `dx < 0`, else
//!    right) while closer than two units to another focus on its row.
//!    Nothing else moves: dependants use the base position.
//!
//! Codes: E1312 `@layout` names a focus not in this tree, E1313 `@layout`
//! hints form a cycle, E1314 two pinned focuses less than two units apart
//! on one row.

use march_diagnostics::{Diagnostic, Span};
use march_ir::ir::LayoutHint;
use std::collections::{BTreeSet, HashMap};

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

    // Hint targets.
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
    let tree = Tree {
        nodes,
        x: &x,
        y: &y,
        parent: &parent,
        target: &target,
    };
    // The leftmost shift comes from a placement without pins and offsets,
    // so pinning or moving one focus never moves the others.
    // Without pins both placements are the same up to the shift (placement
    // only depends on relative positions), so one run suffices.
    let leftmost = |pos: &[Option<(i32, i32)>]| pos.iter().flatten().map(|p| p.0).min();
    let has_pins = nodes
        .iter()
        .any(|f| matches!(f.hint, Some(LayoutHint::At { .. })));
    let (pos, errors) = if has_pins {
        let (free, _) = tree.place(false, 0);
        tree.place(true, -leftmost(&free).unwrap_or(0))
    } else {
        let (mut pos, errors) = tree.place(true, 0);
        let shift = -leftmost(&pos).unwrap_or(0);
        for p in pos.iter_mut().flatten() {
            p.0 += shift;
        }
        (pos, errors)
    };
    if !errors.is_empty() {
        return Err(errors);
    }
    let mut pos: Vec<(i32, i32)> = pos.into_iter().map(|p| p.unwrap_or((0, 0))).collect();

    // Offsets, in source order: only the offset focus moves (sliding away
    // from anything already there, in the direction it was moved).
    let offset = |i: usize| match nodes[i].hint {
        Some(LayoutHint::Offset { dx, dy }) => Some((dx, dy)),
        _ => None,
    };
    let mut settled: Vec<bool> = (0..n).map(|i| offset(i).is_none()).collect();
    for i in 0..n {
        let Some((dx, dy)) = offset(i) else {
            continue;
        };
        let mut cell = (pos[i].0 + dx, pos[i].1 + dy);
        let dir = if dx < 0 { -1 } else { 1 };
        let taken = |c: (i32, i32), pos: &[(i32, i32)]| {
            (0..n).any(|j| j != i && settled[j] && pos[j].1 == c.1 && (pos[j].0 - c.0).abs() < STEP)
        };
        while taken(cell, &pos) {
            cell.0 += dir;
        }
        pos[i] = cell;
        settled[i] = true;
    }
    Ok(pos)
}

/// What placement needs about a tree.
struct Tree<'a> {
    nodes: &'a [FocusNode],
    /// Tidy columns and rows.
    x: &'a [i32],
    y: &'a [i32],
    parent: &'a [Option<usize>],
    /// Resolved `Below`/`RightOf`/`LeftOf` targets.
    target: &'a [Option<usize>],
}

impl Tree<'_> {
    /// Step 3/4: places every focus after its anchor. Offsets count as no
    /// hint (their base position); `pins: false` treats `At` pins the same.
    /// Auto-placed roots are shifted by `shift` columns.
    fn place(&self, pins: bool, shift: i32) -> (Vec<Option<(i32, i32)>>, Vec<Diagnostic>) {
        let (nodes, x, y) = (self.nodes, self.x, self.y);
        let n = nodes.len();
        let hint = |i: usize| match &nodes[i].hint {
            Some(LayoutHint::At { .. }) if !pins => None,
            Some(LayoutHint::Offset { .. }) => None,
            h => h.as_ref(),
        };
        // What a focus is placed relative to: its hint target, else its
        // primary parent (auto-placed focuses keep their tidy offset from it).
        let anchor: Vec<Option<usize>> = (0..n)
            .map(|i| match hint(i) {
                Some(LayoutHint::At { .. }) => None,
                Some(_) => self.target[i],
                None => self.parent[i],
            })
            .collect();
        let mut dependants = vec![Vec::new(); n];
        for (i, a) in anchor.iter().enumerate() {
            if let Some(a) = *a {
                dependants[a].push(i);
            }
        }
        // Ready focuses (anchor placed): pins, then other hints, then the rest.
        let class = |i: usize| match hint(i) {
            Some(LayoutHint::At { .. }) => 0u8,
            Some(_) => 1,
            None => 2,
        };
        let mut ready: BTreeSet<(u8, usize)> = (0..n)
            .filter(|&i| anchor[i].is_none())
            .map(|i| (class(i), i))
            .collect();
        let mut errors = Vec::new();
        let mut pos: Vec<Option<(i32, i32)>> = vec![None; n];
        let mut rows_taken: HashMap<i32, Vec<(i32, usize)>> = HashMap::new();
        let clash = |rows: &HashMap<i32, Vec<(i32, usize)>>, (x, y): (i32, i32)| {
            rows.get(&y)
                .and_then(|row| row.iter().find(|(ox, _)| (ox - x).abs() < STEP))
                .map(|&(_, other)| other)
        };
        while let Some((_, i)) = ready.pop_first() {
            let at = |j: usize| pos[j].expect("anchors are placed first");
            let (mut cell, dir) = match (hint(i), anchor[i]) {
                (Some(LayoutHint::At { x, y }), _) => ((*x, *y), 0),
                (Some(LayoutHint::Below(_)), Some(t)) => ((at(t).0, at(t).1 + 1), 1),
                (Some(LayoutHint::RightOf(_)), Some(t)) => ((at(t).0 + STEP, at(t).1), 1),
                (Some(LayoutHint::LeftOf(_)), Some(t)) => ((at(t).0 - STEP, at(t).1), -1),
                (_, Some(p)) => ((at(p).0 + x[i] - x[p], at(p).1 + y[i] - y[p]), 1),
                (_, None) => ((x[i] + shift, y[i]), 1),
            };
            if let Some(other) = clash(&rows_taken, cell) {
                if dir == 0 {
                    errors.push(
                        Diagnostic::error(
                            "E1314",
                            format!(
                                "`{}` is pinned to x = {}, y = {}, overlapping `{}` (focuses are {STEP} units wide)",
                                nodes[i].id, cell.0, cell.1, nodes[other].id
                            ),
                            nodes[i].span,
                        )
                        .with_label(nodes[other].span, "also pinned here"),
                    );
                }
                // Slide away (whole subtrees follow: they are placed relative
                // to this focus's final position).
                while dir != 0 && clash(&rows_taken, cell).is_some() {
                    cell.0 += dir;
                }
            }
            pos[i] = Some(cell);
            rows_taken.entry(cell.1).or_default().push((cell.0, i));
            for &d in &dependants[i] {
                ready.insert((class(d), d));
            }
        }
        // Focuses never placed wait on a hint cycle.
        for i in (0..n).filter(|&i| pos[i].is_none() && hint(i).is_some()) {
            let mut j = anchor[i];
            for _ in 0..n {
                match j {
                    Some(k) if k == i => {
                        errors.push(Diagnostic::error(
                            "E1313",
                            format!("`@layout` hints of `{}` form a cycle", nodes[i].id),
                            nodes[i].span,
                        ));
                        break;
                    }
                    Some(k) => j = anchor[k],
                    None => break,
                }
            }
        }
        (pos, errors)
    }
}
