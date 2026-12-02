//! Hook "focusTree": one `focus_tree` with its focuses, laid out by
//! [`crate::layout`], written to `common/national_focus/<mod_id>_<tree>.txt`.
//! Code E1311: the tree's `for` target is not a country tag.

use crate::layout::{FocusNode, layout};
use crate::util::*;
use march_diagnostics::Diagnostic;
use march_gamepack::LoweringHook;
use march_ir::ir::{IrClause, IrDecl, IrLoc, IrScopeRef, RefExpr};
use march_ir::{LoweringInput, LoweringOutput, OutputFile};
use march_pdx::{PdxNode, PdxValue};

pub(crate) struct FocusTreeHook;

/// Conjunctive normal form: AND of OR-groups (one `prerequisite` block each).
fn cnf(expr: &RefExpr) -> Vec<Vec<String>> {
    match expr {
        RefExpr::Id(id) => vec![vec![id.clone()]],
        RefExpr::And(parts) => parts.iter().flat_map(cnf).collect(),
        RefExpr::Or(parts) => {
            let mut acc: Vec<Vec<String>> = vec![Vec::new()];
            for part in parts {
                let groups = cnf(part);
                let mut next = Vec::new();
                for a in &acc {
                    for g in &groups {
                        let mut merged = a.clone();
                        for id in g {
                            if !merged.contains(id) {
                                merged.push(id.clone());
                            }
                        }
                        next.push(merged);
                    }
                }
                acc = next;
            }
            acc.retain(|g| !g.is_empty());
            acc
        }
    }
}

fn ids(expr: &RefExpr, out: &mut Vec<String>) {
    match expr {
        RefExpr::Id(id) => {
            if !out.contains(id) {
                out.push(id.clone());
            }
        }
        RefExpr::And(parts) | RefExpr::Or(parts) => parts.iter().for_each(|p| ids(p, out)),
    }
}

fn refs<'a>(decl: &'a IrDecl, clause: &str) -> Option<&'a RefExpr> {
    match decl.clauses.get(clause)? {
        IrClause::Refs(r) => Some(r),
        IrClause::Trigger(_) => None,
    }
}

fn focus_list(ids: &[String]) -> Vec<PdxNode> {
    ids.iter()
        .map(|id| kv("focus", ident(id.clone())))
        .collect()
}

/// Text of a `String` field: the checker's loc entry, else the constant.
pub(crate) fn field_text(loc: &[IrLoc], decl: &IrDecl, field: &str) -> Option<IrLoc> {
    let key = format!("{}.{field}", decl.generated_id);
    if let Some(l) = loc.iter().find(|l| l.key == key) {
        return Some(l.clone());
    }
    let typed = decl.fields.get(field)?;
    match &typed.node {
        march_ir::ir::IrArg::Const(PdxValue::Str(text)) => Some(IrLoc {
            key,
            text: text.clone(),
            span: typed.span,
        }),
        _ => None,
    }
}

/// Research time in days (`time`, default 70).
pub(crate) fn focus_days(focus: &IrDecl) -> i64 {
    field_int(focus, "time", 70)
}

/// The icon sprite as written to the script.
pub(crate) fn focus_icon(focus: &IrDecl) -> String {
    gfx(&field_ident(focus, "icon", "goal_unknown"))
}

/// `prerequisite` blocks of a focus: its `requires` in conjunctive normal form.
pub(crate) fn prerequisite_groups(focus: &IrDecl) -> Vec<Vec<String>> {
    refs(focus, "requires").map(cnf).unwrap_or_default()
}

/// A tree's focuses as the game sees them; shared by the hook and the
/// preview so both place every focus identically.
pub(crate) struct TreeFocuses<'a> {
    pub focuses: Vec<&'a IrDecl>,
    /// Layout positions, one per focus.
    pub positions: Vec<(i32, i32)>,
    /// `mutually_exclusive` IDs per focus, completed so both sides list each
    /// other.
    pub exclusive: Vec<Vec<String>>,
}

pub(crate) fn tree_focuses(tree: &IrDecl) -> Result<TreeFocuses<'_>, Vec<Diagnostic>> {
    let focuses: Vec<&IrDecl> = tree
        .children
        .iter()
        .filter(|c| c.construct == "focus")
        .collect();
    let layout_nodes: Vec<FocusNode> = focuses
        .iter()
        .map(|f| {
            let mut prereqs = Vec::new();
            if let Some(r) = refs(f, "requires") {
                ids(r, &mut prereqs);
            }
            FocusNode {
                id: f.generated_id.clone(),
                prereqs,
                hint: f.layout.clone(),
                span: f.span,
            }
        })
        .collect();
    let positions = layout(&layout_nodes)?;

    // Mutual exclusion must be declared on both focuses.
    let mut exclusive: Vec<Vec<String>> = focuses
        .iter()
        .map(|f| {
            let mut out = Vec::new();
            if let Some(r) = refs(f, "excludes") {
                ids(r, &mut out);
            }
            out
        })
        .collect();
    for i in 0..focuses.len() {
        for j in 0..focuses.len() {
            let (a, b) = (&focuses[i].generated_id, &focuses[j].generated_id);
            if i != j && exclusive[j].contains(a) && !exclusive[i].contains(b) {
                exclusive[i].push(b.clone());
            }
        }
    }
    Ok(TreeFocuses {
        focuses,
        positions,
        exclusive,
    })
}

/// Vanilla 1.20 country trees score `add = 10` for their tag and
/// `generic.txt` scores `factor = 1` (`default = yes`); the game picks the
/// highest. A tagged MARCH tree scores 20, a default tree 2 (beats the
/// generic tree, not a country's own); `weight` (> 0) replaces either.
const TAG_WEIGHT: i64 = 20;
const DEFAULT_WEIGHT: i64 = 2;

/// The `country = { … }` block that selects the tree.
fn country_weight(tree: &IrDecl) -> Result<Vec<PdxNode>, Vec<Diagnostic>> {
    let weight = Some(field_int(tree, "weight", 0)).filter(|w| *w > 0);
    let default = field_bool(tree, "default", false);
    let tag = match &tree.for_target {
        None => None,
        Some(IrScopeRef::Literal(tag)) => Some(tag),
        Some(_) => {
            return Err(vec![
                Diagnostic::error("E1311", "a focus tree must be for a country tag", tree.span)
                    .with_help("write `focusTree Name for BEL { … }`"),
            ]);
        }
    };
    let factor = match (default, tag) {
        (false, _) => 0,
        (true, Some(_)) => DEFAULT_WEIGHT,
        (true, None) => weight.unwrap_or(DEFAULT_WEIGHT),
    };
    let mut country = vec![kv("factor", PdxValue::Int(factor))];
    if let Some(tag) = tag {
        country.push(block(
            "modifier",
            vec![
                kv("add", PdxValue::Int(weight.unwrap_or(TAG_WEIGHT))),
                kv("tag", ident(tag.clone())),
            ],
        ));
    }
    Ok(country)
}

impl LoweringHook for FocusTreeHook {
    /// W1316: no country ever gets a tree without `for` target or `default`.
    fn lint(&self, input: &LoweringInput) -> Vec<Diagnostic> {
        let tree = &input.decl;
        if tree.for_target.is_some() || field_bool(tree, "default", false) {
            return Vec::new();
        }
        vec![
            Diagnostic::warning(
                "W1316",
                "this focus tree is for no country: it has no `for` target and is not `default`",
                tree.span,
            )
            .with_help(
                "write `focusTree Name for BEL { … }`, or `default = true` for every country \
                 without a tree of its own",
            ),
        ]
    }

    /// Only `<focus id>` / `<focus id>_desc` reach the files: the game never
    /// reads the checker's `<focus id>.name` keys.
    fn replaces_loc(&self) -> bool {
        true
    }

    fn lower(&self, input: &LoweringInput) -> Result<LoweringOutput, Vec<Diagnostic>> {
        let tree = &input.decl;
        let country = country_weight(tree)?;

        let TreeFocuses {
            focuses,
            positions,
            exclusive,
        } = tree_focuses(tree)?;

        let mut loc = Vec::new();
        let mut nodes = vec![
            kv("id", ident(tree.generated_id.clone())),
            block("country", country),
            kv(
                "default",
                if field_bool(tree, "default", false) {
                    yes()
                } else {
                    ident("no")
                },
            ),
        ];
        for ((f, (x, y)), excl) in focuses.iter().zip(positions).zip(exclusive) {
            let id = &f.generated_id;
            let days = focus_days(f);
            let mut body = vec![
                kv("id", ident(id.clone())),
                kv("icon", ident(focus_icon(f))),
                kv("x", PdxValue::Int(x.into())),
                kv("y", PdxValue::Int(y.into())),
                kv("cost", fixed_or_int((days * 1000 + 3) / 7)),
            ];
            for group in prerequisite_groups(f) {
                body.push(block("prerequisite", focus_list(&group)));
            }
            if !excl.is_empty() {
                body.push(block("mutually_exclusive", focus_list(&excl)));
            }
            for (clause, key) in [("available", "available"), ("bypass", "bypass")] {
                if let Some(t) = trigger_clause(f, clause) {
                    body.push(block(key, t));
                }
            }
            body.push(block(
                "ai_will_do",
                vec![kv("factor", PdxValue::Int(field_int(f, "aiWeight", 1)))],
            ));
            if let Some(effects) = block_nodes(f, "reward") {
                body.push(block("completion_reward", effects));
            }
            nodes.push(block("focus", body));

            if let Some(name) = field_text(&input.loc, f, "name") {
                loc.push(IrLoc {
                    key: id.clone(),
                    ..name
                });
            }
            if let Some(desc) = field_text(&input.loc, f, "desc").filter(|d| !d.text.is_empty()) {
                loc.push(IrLoc {
                    key: format!("{id}_desc"),
                    ..desc
                });
            }
        }

        let prefix = format!("{}__", input.mod_id);
        let tree_name = tree
            .generated_id
            .strip_prefix(&prefix)
            .unwrap_or(&tree.generated_id);
        Ok(LoweringOutput {
            files: vec![OutputFile {
                path: format!("common/national_focus/{}_{tree_name}.txt", input.mod_id),
                nodes: vec![block("focus_tree", nodes)],
            }],
            loc,
            ..Default::default()
        })
    }
}
