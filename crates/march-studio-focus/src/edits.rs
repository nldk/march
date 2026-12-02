//! Canvas gestures → `EditOp`s. Each function also patches the model's
//! `IrDecl` the same way and lays it out again, so the canvas shows the
//! result at once (exactly what the next check will produce).

use crate::model::TreeModel;
use crate::refexpr;
use march_diagnostics::{FileId, Span};
use march_edit::{DeclPath, EditOp};
use march_gamepack::GamePack;
use march_ir::ir::{IrClause, IrDecl, LayoutHint, RefExpr};
use march_preview::EdgeKind;
use std::collections::{BTreeMap, HashSet};

/// Where a focus is placed relative to another one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Anchor {
    Below,
    RightOf,
    LeftOf,
}

impl Anchor {
    /// Grid offset from the target.
    pub fn offset(self) -> (i32, i32) {
        match self {
            Anchor::Below => (0, 1),
            Anchor::RightOf => (2, 0),
            Anchor::LeftOf => (-2, 0),
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Anchor::Below => "below",
            Anchor::RightOf => "right of",
            Anchor::LeftOf => "left of",
        }
    }
}

/// `@layout(…)` arguments for a hint.
pub fn layout_args(hint: &LayoutHint, name: &dyn Fn(&str) -> String) -> String {
    match hint {
        LayoutHint::Below(t) => format!("below: {}", name(t)),
        LayoutHint::RightOf(t) => format!("rightOf: {}", name(t)),
        LayoutHint::LeftOf(t) => format!("leftOf: {}", name(t)),
        LayoutHint::At { x, y } => format!("x: {x}, y: {y}"),
        LayoutHint::Offset { dx, dy } => match (dx, dy) {
            (dx, 0) => format!("dx: {dx}"),
            (0, dy) => format!("dy: {dy}"),
            (dx, dy) => format!("dx: {dx}, dy: {dy}"),
        },
    }
}

fn editable(model: &TreeModel, i: usize) -> Result<DeclPath, String> {
    let n = model.nodes.get(i).ok_or("no such focus")?;
    match (&n.decl, n.read_only) {
        (Some(d), false) => Ok(d.clone()),
        _ => Err(format!(
            "`{}` is generated (comptime code, a class or a library): edit it at its source",
            n.name
        )),
    }
}

fn set_hint(model: &mut TreeModel, i: usize, hint: Option<LayoutHint>) -> Result<EditOp, String> {
    let decl = editable(model, i)?;
    let args = hint
        .as_ref()
        .map(|h| layout_args(h, &|id| model.ref_name(id)));
    let child = model.nodes[i].child;
    model.ir.children[child].layout = hint;
    Ok(EditOp::SetAttribute {
        decl,
        name: "layout".into(),
        args,
    })
}

/// Moves focuses to grid cells by writing `@layout(dx:, dy:)` (removing
/// `@layout` when a focus ends up at its automatic position). Read-only
/// focuses are skipped.
pub fn move_to(
    model: &mut TreeModel,
    pack: &dyn GamePack,
    moves: &[(usize, (i32, i32))],
) -> Result<Vec<EditOp>, String> {
    let moves: Vec<(usize, (i32, i32))> = moves
        .iter()
        .copied()
        .filter(|(i, _)| editable(model, *i).is_ok())
        .collect();
    let moving: Vec<usize> = moves.iter().map(|m| m.0).collect();
    let base = model.base_positions(pack, &moving)?;
    let mut ops = Vec::new();
    for (i, (tx, ty)) in moves {
        let (bx, by) = base[&model.nodes[i].id];
        let hint = (tx != bx || ty != by).then_some(LayoutHint::Offset {
            dx: tx - bx,
            dy: ty - by,
        });
        ops.push(set_hint(model, i, hint)?);
    }
    model.relayout(pack);
    Ok(ops)
}

/// `@layout(below: X)` and friends.
pub fn anchor(
    model: &mut TreeModel,
    pack: &dyn GamePack,
    i: usize,
    kind: Anchor,
    target: usize,
) -> Result<EditOp, String> {
    let t = model.nodes[target].id.clone();
    let hint = match kind {
        Anchor::Below => LayoutHint::Below(t),
        Anchor::RightOf => LayoutHint::RightOf(t),
        Anchor::LeftOf => LayoutHint::LeftOf(t),
    };
    let op = set_hint(model, i, Some(hint))?;
    model.relayout(pack);
    Ok(op)
}

/// `@layout(x:, y:)` at the focus's current position.
pub fn pin_here(model: &mut TreeModel, pack: &dyn GamePack, i: usize) -> Result<EditOp, String> {
    let (x, y) = (model.nodes[i].x, model.nodes[i].y);
    let op = set_hint(model, i, Some(LayoutHint::At { x, y }))?;
    model.relayout(pack);
    Ok(op)
}

/// Back to the automatic position.
pub fn clear_layout(
    model: &mut TreeModel,
    pack: &dyn GamePack,
    i: usize,
) -> Result<EditOp, String> {
    let op = set_hint(model, i, None)?;
    model.relayout(pack);
    Ok(op)
}

fn refs(decl: &IrDecl, clause: &str) -> Option<RefExpr> {
    match decl.clauses.get(clause) {
        Some(IrClause::Refs(r)) => Some(r.clone()),
        _ => None,
    }
}

/// Writes clause `clause` of focus `i` (patching the IR too).
fn set_refs(
    model: &mut TreeModel,
    i: usize,
    clause: &str,
    expr: Option<RefExpr>,
) -> Result<EditOp, String> {
    let decl = editable(model, i)?;
    let text = expr
        .as_ref()
        .map(|e| refexpr::to_source(e, &|id| model.ref_name(id)));
    let child = model.nodes[i].child;
    match expr {
        Some(e) => model.ir.children[child]
            .clauses
            .insert(clause.to_owned(), IrClause::Refs(e)),
        None => model.ir.children[child].clauses.remove(clause),
    };
    Ok(EditOp::SetClause {
        decl,
        clause: clause.to_owned(),
        expr: text,
    })
}

fn prereq_clause(model: &TreeModel) -> Result<String, String> {
    model
        .schema
        .prereq_clause
        .clone()
        .ok_or_else(|| "this tree's focuses have no prerequisite clause".into())
}

fn exclusive_clause(model: &TreeModel) -> Result<String, String> {
    model
        .schema
        .exclusive_clause
        .clone()
        .ok_or_else(|| "this tree's focuses have no mutual exclusion clause".into())
}

/// Whether `to` (transitively) requires `from`.
fn depends_on(model: &TreeModel, to: usize, from: usize) -> bool {
    let mut seen = HashSet::new();
    let mut stack = vec![from];
    while let Some(k) = stack.pop() {
        if k == to {
            return true;
        }
        if seen.insert(k) {
            stack.extend(
                model
                    .edges
                    .iter()
                    .filter(|e| e.from == k && matches!(e.kind, EdgeKind::Prerequisite { .. }))
                    .map(|e| e.to),
            );
        }
    }
    false
}

/// `child` requires `parent` as well (`&&`), or (`or`) as an alternative in
/// its last OR group.
pub fn add_prerequisite(
    model: &mut TreeModel,
    pack: &dyn GamePack,
    child: usize,
    parent: usize,
    or: bool,
) -> Result<EditOp, String> {
    let clause = prereq_clause(model)?;
    if child == parent {
        return Err("a focus cannot require itself".into());
    }
    editable(model, child)?;
    let pid = model.nodes[parent].id.clone();
    let current = refs(&model.ir.children[model.nodes[child].child], &clause);
    if current.as_ref().is_some_and(|e| refexpr::contains(e, &pid)) {
        return Err(format!(
            "`{}` already requires `{}`",
            model.nodes[child].name, model.nodes[parent].name
        ));
    }
    if depends_on(model, parent, child) {
        return Err(format!(
            "`{}` already depends on `{}`: that would be a cycle",
            model.nodes[parent].name, model.nodes[child].name
        ));
    }
    let new = refexpr::add(current.as_ref(), &pid, or);
    let op = set_refs(model, child, &clause, Some(new))?;
    model.relayout(pack);
    Ok(op)
}

/// `child` no longer requires `parent` (the clause goes when empty).
pub fn remove_prerequisite(
    model: &mut TreeModel,
    pack: &dyn GamePack,
    child: usize,
    parent: usize,
) -> Result<EditOp, String> {
    let clause = prereq_clause(model)?;
    let pid = model.nodes[parent].id.clone();
    let current = refs(&model.ir.children[model.nodes[child].child], &clause)
        .filter(|e| refexpr::contains(e, &pid))
        .ok_or("not a prerequisite")?;
    let op = set_refs(model, child, &clause, refexpr::remove(&current, &pid))?;
    model.relayout(pack);
    Ok(op)
}

/// Makes `a` and `b` mutually exclusive (written on the first editable of
/// the two; the pack writes it on both).
pub fn set_exclusive(
    model: &mut TreeModel,
    pack: &dyn GamePack,
    a: usize,
    b: usize,
) -> Result<EditOp, String> {
    let clause = exclusive_clause(model)?;
    if a == b {
        return Err("pick two different focuses".into());
    }
    if exclusive(model, a, b) {
        return Err("these focuses already exclude each other".into());
    }
    let (on, other) = if editable(model, a).is_ok() {
        (a, b)
    } else {
        (b, a)
    };
    editable(model, on)?;
    let oid = model.nodes[other].id.clone();
    let current = refs(&model.ir.children[model.nodes[on].child], &clause);
    let new = refexpr::add(current.as_ref(), &oid, true);
    let op = set_refs(model, on, &clause, Some(new))?;
    model.relayout(pack);
    Ok(op)
}

/// Whether an exclusive edge joins `a` and `b`.
pub fn exclusive(model: &TreeModel, a: usize, b: usize) -> bool {
    model.edges.iter().any(|e| {
        e.kind == EdgeKind::Exclusive && ((e.from == a && e.to == b) || (e.from == b && e.to == a))
    })
}

/// Removes the mutual exclusion of `a` and `b` from both declarations.
pub fn remove_exclusive(
    model: &mut TreeModel,
    pack: &dyn GamePack,
    a: usize,
    b: usize,
) -> Result<Vec<EditOp>, String> {
    let clause = exclusive_clause(model)?;
    let mut ops = Vec::new();
    for (on, other) in [(a, b), (b, a)] {
        let oid = model.nodes[other].id.clone();
        let Some(current) = refs(&model.ir.children[model.nodes[on].child], &clause)
            .filter(|e| refexpr::contains(e, &oid))
        else {
            continue;
        };
        ops.push(set_refs(
            model,
            on,
            &clause,
            refexpr::remove(&current, &oid),
        )?);
    }
    if ops.is_empty() {
        return Err("these focuses do not exclude each other".into());
    }
    model.relayout(pack);
    Ok(ops)
}

/// Whether `name` can name a new focus.
pub fn check_new_name(model: &TreeModel, name: &str) -> Result<(), String> {
    let mut chars = name.chars();
    let ok_start = chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_');
    if !ok_start || !chars.all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return Err("use letters, digits and `_`, starting with a letter".into());
    }
    if model.nodes.iter().any(|n| n.name == name) {
        return Err(format!("there is already a focus `{name}`"));
    }
    Ok(())
}

/// A new focus at grid cell `cell` (`@layout(dx:, dy:)` from where the
/// layout would put it, so nothing else moves).
pub fn new_focus(
    model: &mut TreeModel,
    pack: &dyn GamePack,
    name: &str,
    cell: (i32, i32),
) -> Result<EditOp, String> {
    check_new_name(model, name)?;
    let keyword = model.schema.child_keyword.clone();
    if keyword.is_empty() {
        return Err("this tree has no child declarations".into());
    }
    let id = format!("{}{name}", model.id_prefix());
    model.ir.children.push(IrDecl {
        form: Default::default(),
        construct: keyword.clone(),
        generated_id: id.clone(),
        for_target: None,
        for_scope: None,
        fields: BTreeMap::new(),
        clauses: BTreeMap::new(),
        blocks: BTreeMap::new(),
        children: Vec::new(),
        layout: None,
        span: Span::new(FileId(u32::MAX), 0, 0),
    });
    let mut path = model.tree.clone();
    path.segments.push((keyword.clone(), name.to_owned()));
    model.remember(&id, name, path);
    let base = match pack.preview(&model.ir, &model.loc) {
        Some(Ok(p)) => p.nodes.iter().find(|n| n.id == id).map(|n| (n.x, n.y)),
        _ => None,
    };
    let Some((bx, by)) = base else {
        model.ir.children.pop();
        return Err("cannot place a new focus while the tree has layout errors".into());
    };
    let hint = (cell != (bx, by)).then_some(LayoutHint::Offset {
        dx: cell.0 - bx,
        dy: cell.1 - by,
    });
    model.ir.children.last_mut().expect("just pushed").layout = hint.clone();
    model.relayout(pack);

    let mut text = String::new();
    if let Some(h) = &hint {
        text.push_str(&format!("@layout({})\n", layout_args(h, &|s| s.into())));
    }
    text.push_str(&format!("{keyword} {name} {{\n"));
    let display = name.replace('_', " ");
    for f in &model.schema.required_text_fields {
        text.push_str(&format!("    {f} = \"{display}\"\n"));
    }
    text.push_str("}\n");
    Ok(EditOp::AddDecl {
        file: model.tree.file.clone(),
        parent: Some(model.tree.clone()),
        text,
    })
}

/// What deleting focus `i` means for save games (W1130).
pub fn delete_warning(model: &TreeModel, i: usize) -> String {
    let n = &model.nodes[i];
    format!(
        "Deleting `{}` removes the focus ID `{}`. Save games that completed or are \
         researching it lose it, and the next build warns about it (W1130). To replace \
         the focus, rename it instead (that keeps the ID with @renamedFrom).",
        n.name, n.id
    )
}

/// Removes focus `i` and every reference to it in the tree's other
/// focuses (prerequisites, exclusions, `@layout` anchors).
pub fn delete_focus(
    model: &mut TreeModel,
    pack: &dyn GamePack,
    i: usize,
) -> Result<Vec<EditOp>, String> {
    let decl = editable(model, i)?;
    let id = model.nodes[i].id.clone();
    let clauses: Vec<String> = [
        model.schema.prereq_clause.clone(),
        model.schema.exclusive_clause.clone(),
    ]
    .into_iter()
    .flatten()
    .collect();
    let mut ops = Vec::new();
    for j in 0..model.nodes.len() {
        if j == i || editable(model, j).is_err() {
            continue;
        }
        let child = model.nodes[j].child;
        for clause in &clauses {
            if let Some(e) = refs(&model.ir.children[child], clause)
                && refexpr::contains(&e, &id)
            {
                ops.push(set_refs(model, j, clause, refexpr::remove(&e, &id))?);
            }
        }
        if let Some(LayoutHint::Below(t) | LayoutHint::RightOf(t) | LayoutHint::LeftOf(t)) =
            &model.ir.children[child].layout
            && *t == id
        {
            ops.push(set_hint(model, j, None)?);
        }
    }
    let child = model.nodes[i].child;
    model.ir.children.remove(child);
    ops.push(EditOp::RemoveDecl { decl });
    model.relayout(pack);
    Ok(ops)
}
