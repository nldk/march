//! Focus tree preview (spec §10): a [`TreePreview`] of a `focusTree`
//! declaration, placed by the same code as the `focusTree` hook, so the
//! positions are exactly the `x`/`y` written to the game files.

use crate::focus::{
    TreeFocuses, field_text, focus_days, focus_icon, prerequisite_groups, tree_focuses,
};
use march_diagnostics::Diagnostic;
use march_ir::ir::{IrDecl, IrLoc};
use march_preview::{EdgeKind, PreviewEdge, PreviewNode, TreePreview};
use std::collections::HashSet;

/// Preview of a `focusTree` declaration. `loc` are the checker's entries
/// (`<focus id>.name`, `<focus id>.desc`); without one the field's constant
/// text is used, else the focus ID. Layout errors (E1312–E1314) are the
/// hook's.
pub fn focus_tree_preview(tree: &IrDecl, loc: &[IrLoc]) -> Result<TreePreview, Vec<Diagnostic>> {
    let TreeFocuses {
        focuses,
        positions,
        exclusive,
    } = tree_focuses(tree)?;
    let known: HashSet<&str> = focuses.iter().map(|f| f.generated_id.as_str()).collect();

    let nodes = focuses
        .iter()
        .zip(&positions)
        .map(|(f, &(x, y))| PreviewNode {
            id: f.generated_id.clone(),
            label: field_text(loc, f, "name")
                .map(|l| l.text)
                .filter(|t| !t.is_empty())
                .unwrap_or_else(|| f.generated_id.clone()),
            x,
            y,
            icon: Some(focus_icon(f)),
            cost_days: focus_days(f),
            tooltip: field_text(loc, f, "desc")
                .map(|l| l.text)
                .unwrap_or_default(),
        })
        .collect();

    let mut edges = Vec::new();
    for f in &focuses {
        for (group, ids) in prerequisite_groups(f).into_iter().enumerate() {
            for id in ids.into_iter().filter(|id| known.contains(id.as_str())) {
                edges.push(PreviewEdge {
                    from: id,
                    to: f.generated_id.clone(),
                    kind: EdgeKind::Prerequisite { group },
                });
            }
        }
    }
    // One edge per exclusive pair, from the focus declared first.
    let order = |id: &str| focuses.iter().position(|f| f.generated_id == id);
    for (i, (f, excl)) in focuses.iter().zip(&exclusive).enumerate() {
        for other in excl {
            if order(other).is_some_and(|j| j > i) {
                edges.push(PreviewEdge {
                    from: f.generated_id.clone(),
                    to: other.clone(),
                    kind: EdgeKind::Exclusive,
                });
            }
        }
    }

    let title = match tree.generated_id.rsplit_once("__") {
        Some((_, name)) if !name.is_empty() => name.to_string(),
        _ => tree.generated_id.clone(),
    };
    Ok(TreePreview {
        title,
        nodes,
        edges,
    })
}
