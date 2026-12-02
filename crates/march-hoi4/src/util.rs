//! Helpers shared by the lowering hooks.

use crate::{COMPARE_OPS, VARIABLES};
use march_codegen::{LowerCtx, lower_effects, lower_trigger};
use march_ir::LoweringInput;
use march_ir::ir::{IrArg, IrBlock, IrClause, IrDecl, IrLoc, IrScopeRef};
use march_pdx::{Fixed, PdxNode, PdxValue};

pub(crate) fn ctx() -> LowerCtx<'static> {
    LowerCtx {
        variables: &VARIABLES,
        compare_ops: &COMPARE_OPS,
    }
}

fn constant<'a>(decl: &'a IrDecl, field: &str) -> Option<&'a PdxValue> {
    match &decl.fields.get(field)?.node {
        IrArg::Const(v) => Some(v),
        _ => None,
    }
}

pub(crate) fn field_bool(decl: &IrDecl, field: &str, default: bool) -> bool {
    match constant(decl, field) {
        Some(PdxValue::Ident(s)) => matches!(s.as_str(), "yes" | "true"),
        Some(PdxValue::Int(i)) => *i != 0,
        _ => default,
    }
}

pub(crate) fn field_int(decl: &IrDecl, field: &str, default: i64) -> i64 {
    match constant(decl, field) {
        Some(PdxValue::Int(i)) => *i,
        Some(PdxValue::Fixed(f)) => f.0 / 1000,
        _ => default,
    }
}

pub(crate) fn field_ident(decl: &IrDecl, field: &str, default: &str) -> String {
    match constant(decl, field) {
        Some(PdxValue::Ident(s) | PdxValue::Str(s)) => s.clone(),
        _ => default.to_string(),
    }
}

/// `x` → `GFX_x`; names already starting with `GFX_` are kept.
pub(crate) fn gfx(name: &str) -> String {
    if name.starts_with("GFX_") {
        name.to_string()
    } else {
        format!("GFX_{name}")
    }
}

pub(crate) fn kv(key: &str, value: PdxValue) -> PdxNode {
    PdxNode::new(key, value)
}

pub(crate) fn ident(s: impl Into<String>) -> PdxValue {
    PdxValue::Ident(s.into())
}

pub(crate) fn block(key: &str, nodes: Vec<PdxNode>) -> PdxNode {
    PdxNode::new(key, PdxValue::Block(nodes))
}

pub(crate) fn yes() -> PdxValue {
    ident("yes")
}

pub(crate) fn fixed_or_int(thousandths: i64) -> PdxValue {
    if thousandths % 1000 == 0 {
        PdxValue::Int(thousandths / 1000)
    } else {
        PdxValue::Fixed(Fixed(thousandths))
    }
}

/// The lowered nodes of a trigger clause, if present.
pub(crate) fn trigger_clause(decl: &IrDecl, name: &str) -> Option<Vec<PdxNode>> {
    match decl.clauses.get(name)? {
        IrClause::Trigger(t) => Some(lower_trigger(t, &ctx())),
        IrClause::Refs(_) => None,
    }
}

/// The lowered nodes of a block, if present.
pub(crate) fn block_nodes(decl: &IrDecl, name: &str) -> Option<Vec<PdxNode>> {
    match decl.blocks.get(name)? {
        IrBlock::Effect(e) => Some(lower_effects(e, &ctx())),
        IrBlock::Trigger(t) => Some(lower_trigger(t, &ctx())),
        IrBlock::Modifiers(m) => Some(march_codegen::lower_modifiers(m)),
        IrBlock::Entries(e) => Some(march_codegen::lower_entries(e, &ctx())),
    }
}

/// Localisation text for a `String` field: the checker's entry for `key`,
/// else the field's constant text (then added to `extra`, so the key always
/// has an entry). `None` when there is no text or it is empty.
pub(crate) fn loc_text(
    input: &LoweringInput,
    decl: &IrDecl,
    field: &str,
    key: &str,
    extra: &mut Vec<IrLoc>,
) -> Option<String> {
    if let Some(l) = input.loc.iter().find(|l| l.key == key) {
        return (!l.text.is_empty()).then(|| l.text.clone());
    }
    let typed = decl.fields.get(field)?;
    let IrArg::Const(PdxValue::Str(text)) = &typed.node else {
        return None;
    };
    if text.is_empty() {
        return None;
    }
    extra.push(IrLoc {
        key: key.to_string(),
        text: text.clone(),
        span: typed.span,
    });
    Some(text.clone())
}

/// `key = { original_tag = TAG <clause> }`: the `for` tag (vanilla writes
/// `original_tag` in `allowed`) and the trigger clause; `None` when both
/// are absent.
pub(crate) fn allowed_block(decl: &IrDecl, clause: &str, key: &str) -> Option<PdxNode> {
    let mut nodes = Vec::new();
    if let Some(IrScopeRef::Literal(tag)) = &decl.for_target {
        nodes.push(kv("original_tag", ident(tag.clone())));
    }
    nodes.extend(trigger_clause(decl, clause).unwrap_or_default());
    (!nodes.is_empty()).then(|| block(key, nodes))
}

/// Localisation `<id>` (field `name`) and `<id>_desc` (field `desc`, when
/// not empty): the keys the game reads for ideas, decisions and their
/// categories.
pub(crate) fn name_and_desc(input: &LoweringInput, decl: &IrDecl) -> Vec<IrLoc> {
    let id = &decl.generated_id;
    let mut loc = Vec::new();
    if let Some(name) = crate::focus::field_text(&input.loc, decl, "name") {
        loc.push(IrLoc {
            key: id.clone(),
            ..name
        });
    }
    if let Some(desc) =
        crate::focus::field_text(&input.loc, decl, "desc").filter(|d| !d.text.is_empty())
    {
        loc.push(IrLoc {
            key: format!("{id}_desc"),
            ..desc
        });
    }
    loc
}
