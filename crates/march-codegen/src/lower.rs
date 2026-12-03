//! IR → Paradox nodes. Game-specific spelling comes only from the game pack's
//! [`VariableSyntax`] and comparison operators; the rest (`if`/`else_if`/`else`,
//! `limit`, `AND`/`OR`/`NOT`, `always`, `ROOT`/`PREV`/`FROM`) is Clausewitz
//! script shared by Paradox games.

use march_diagnostics::Span;
use march_gamepack::{GamePack, VariableSyntax};
use march_ir::ir::{IrArg, IrEffect, IrEntry, IrModifier, IrScopeRef, IrTrigger, VarOp};
use march_pdx::{Fixed, PdxNode, PdxOp, PdxValue, line_count, lower_compare};

/// What lowering needs to know about the game. Hooks in game packs build one
/// from their own pack with [`LowerCtx::from_pack`] or the struct literal.
#[derive(Debug, Clone, Copy)]
pub struct LowerCtx<'a> {
    pub variables: &'a VariableSyntax,
    pub compare_ops: &'a [PdxOp],
}

impl<'a> LowerCtx<'a> {
    pub fn from_pack(pack: &'a dyn GamePack) -> Self {
        LowerCtx {
            variables: pack.variables(),
            compare_ops: pack.compare_ops(),
        }
    }
}

/// A Paradox node that remembers the IR span it came from (for source maps).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct SNode {
    key: String,
    op: PdxOp,
    value: SValue,
    span: Option<Span>,
}

#[derive(Debug, Clone, PartialEq)]
enum SValue {
    Leaf(PdxValue),
    Block(Vec<SNode>),
}

impl SNode {
    fn leaf(key: impl Into<String>, value: PdxValue, span: Option<Span>) -> SNode {
        SNode {
            key: key.into(),
            op: PdxOp::Eq,
            value: SValue::Leaf(value),
            span,
        }
    }

    pub(crate) fn block(key: impl Into<String>, children: Vec<SNode>, span: Option<Span>) -> SNode {
        SNode {
            key: key.into(),
            op: PdxOp::Eq,
            value: SValue::Block(children),
            span,
        }
    }

    /// Converts to a plain node. `first_line` is the 1-based output line this
    /// node starts on; `(line, span)` pairs for it and its descendants are
    /// appended to `lines`.
    pub(crate) fn finish(&self, first_line: usize, lines: &mut Vec<(usize, Span)>) -> PdxNode {
        if let Some(span) = self.span {
            lines.push((first_line, span));
        }
        let value = match &self.value {
            SValue::Leaf(v) => v.clone(),
            SValue::Block(children) => {
                let mut line = first_line + 1;
                let mut out = Vec::with_capacity(children.len());
                for child in children {
                    let node = child.finish(line, lines);
                    line += line_count(&node);
                    out.push(node);
                }
                PdxValue::Block(out)
            }
        };
        PdxNode {
            key: self.key.clone(),
            op: self.op,
            value,
            comment: None,
        }
    }

    fn to_pdx(&self) -> PdxNode {
        self.finish(1, &mut Vec::new())
    }
}

/// A map block's entries as `key = value` nodes (an `+=` / `-=` entry is
/// written the same way: what it means is the lowering hook's), list
/// items (entries without a value) as bare items.
pub fn lower_entries(entries: &[IrEntry], ctx: &LowerCtx) -> Vec<PdxNode> {
    entries
        .iter()
        .map(|e| {
            let key = lower_arg(&e.key, ctx);
            match &e.value {
                Some(v) => PdxNode::new(key_text(&key), lower_arg(v, ctx)),
                None => PdxNode::bare(key),
            }
        })
        .collect()
}

/// A value written as a key (`6446`, `infrastructure`).
pub fn key_text(v: &PdxValue) -> String {
    match v {
        PdxValue::Ident(s) | PdxValue::Str(s) | PdxValue::Raw(s) => s.clone(),
        PdxValue::Int(i) => i.to_string(),
        PdxValue::Fixed(f) => f.to_string(),
        PdxValue::Block(_) => String::new(),
    }
}

/// Lowers effects (statements) to Paradox effect nodes.
/// A modifier block's entries: `game_name = value`, raw text as written.
/// Removals (`modifiers -= [x]` of a `body: patch` declaration) are
/// changes for the hook, not entries: they are left out.
pub fn lower_modifiers(modifiers: &[IrModifier]) -> Vec<PdxNode> {
    modifiers
        .iter()
        .filter_map(|m| match m {
            IrModifier::Set {
                game_name, value, ..
            } => Some(PdxNode::new(game_name.clone(), value.clone())),
            IrModifier::Raw { text, .. } => Some(PdxNode::raw(dedent(text))),
            IrModifier::Remove { .. } => None,
        })
        .collect()
}

pub fn lower_effects(effects: &[IrEffect], ctx: &LowerCtx) -> Vec<PdxNode> {
    lower_effects_spanned(effects, ctx)
        .iter()
        .map(SNode::to_pdx)
        .collect()
}

/// Lowers a trigger to the nodes of an implicit-AND block (`limit = { … }`,
/// `trigger = { … }`): a top-level `And` is flattened into several nodes.
pub fn lower_trigger(trigger: &IrTrigger, ctx: &LowerCtx) -> Vec<PdxNode> {
    lower_trigger_spanned(trigger, ctx)
        .iter()
        .map(SNode::to_pdx)
        .collect()
}

/// Lowers an argument value: constants as-is, variables with the pack's
/// reference prefix (`var:x`), blocks as nested `key = value` nodes.
pub fn lower_arg(arg: &IrArg, ctx: &LowerCtx) -> PdxValue {
    match arg {
        IrArg::Const(v) => v.clone(),
        IrArg::Var(name) => PdxValue::Ident(format!("{}{name}", ctx.variables.reference_prefix)),
        IrArg::Block(pairs) => PdxValue::Block(
            pairs
                .iter()
                .map(|(k, v)| PdxNode::new(k.clone(), lower_arg(v, ctx)))
                .collect(),
        ),
        IrArg::GameValue { name, scope } => PdxValue::Ident(game_value(name, scope.as_ref(), ctx)),
        IrArg::ScopedVar { name, scope } => PdxValue::Ident(game_value(name, Some(scope), ctx)),
    }
}

/// `name`, or `<scope keys>.name` (`BEL.stability`, `PREV.level`).
fn game_value(name: &str, scope: Option<&IrScopeRef>, ctx: &LowerCtx) -> String {
    let mut parts = scope.map(|s| scope_keys(s, ctx)).unwrap_or_default();
    parts.push(name.to_owned());
    parts.join(".")
}

/// The negated constant, for `prop -= v` → `effect = -v`. `None` for
/// non-numeric or runtime values (those need a temporary variable).
pub fn negate_arg(arg: &IrArg) -> Option<IrArg> {
    match arg {
        IrArg::Const(PdxValue::Int(i)) => Some(IrArg::Const(PdxValue::Int(i.checked_neg()?))),
        IrArg::Const(PdxValue::Fixed(f)) => {
            Some(IrArg::Const(PdxValue::Fixed(Fixed(f.0.checked_neg()?))))
        }
        _ => None,
    }
}

/// Scope keys to nest a block in, outermost first. Empty for `This`.
pub fn scope_keys(target: &IrScopeRef, ctx: &LowerCtx) -> Vec<String> {
    match target {
        IrScopeRef::This => Vec::new(),
        IrScopeRef::Root => vec!["ROOT".into()],
        IrScopeRef::Prev => vec!["PREV".into()],
        IrScopeRef::From => vec!["FROM".into()],
        IrScopeRef::Literal(s) => vec![s.clone()],
        IrScopeRef::Var(v) => vec![format!("{}{v}", ctx.variables.reference_prefix)],
        IrScopeRef::Path(p) => p.clone(),
    }
}

pub(crate) fn lower_effects_spanned(effects: &[IrEffect], ctx: &LowerCtx) -> Vec<SNode> {
    let mut out = Vec::new();
    for e in effects {
        effect(e, ctx, &mut out);
    }
    out
}

pub(crate) fn lower_trigger_spanned(trigger: &IrTrigger, ctx: &LowerCtx) -> Vec<SNode> {
    let mut out = Vec::new();
    trigger_into(trigger, ctx, &mut out);
    out
}

fn yes() -> PdxValue {
    PdxValue::Ident("yes".into())
}

fn call_node(name: &str, args: &[(String, IrArg)], span: Span, ctx: &LowerCtx) -> SNode {
    match args {
        [] => SNode::leaf(name, yes(), Some(span)),
        [(key, value)] if key == "value" => SNode::leaf(name, lower_arg(value, ctx), Some(span)),
        _ => SNode::block(
            name,
            args.iter()
                .map(|(k, v)| SNode::leaf(k.clone(), lower_arg(v, ctx), None))
                .collect(),
            Some(span),
        ),
    }
}

/// Wraps `body` in nested scope blocks; with no keys the body is returned as-is.
fn nest(keys: Vec<String>, body: Vec<SNode>, span: Span) -> Vec<SNode> {
    let mut nodes = body;
    for key in keys.into_iter().rev() {
        nodes = vec![SNode::block(key, nodes, Some(span))];
    }
    nodes
}

fn limit(cond: &IrTrigger, ctx: &LowerCtx) -> SNode {
    SNode::block("limit", lower_trigger_spanned(cond, ctx), None)
}

fn effect(e: &IrEffect, ctx: &LowerCtx, out: &mut Vec<SNode>) {
    let vars = ctx.variables;
    match e {
        IrEffect::Call {
            game_name,
            args,
            span,
        } => out.push(call_node(game_name, args, *span, ctx)),
        IrEffect::If {
            cond,
            then,
            els,
            span,
        } => {
            let mut children = vec![limit(cond, ctx)];
            children.extend(lower_effects_spanned(then, ctx));
            out.push(SNode::block("if", children, Some(*span)));
            let mut els = els;
            loop {
                match els.as_slice() {
                    [] => break,
                    [
                        IrEffect::If {
                            cond,
                            then,
                            els: next,
                            span,
                        },
                    ] => {
                        let mut children = vec![limit(cond, ctx)];
                        children.extend(lower_effects_spanned(then, ctx));
                        out.push(SNode::block("else_if", children, Some(*span)));
                        els = next;
                    }
                    _ => {
                        out.push(SNode::block("else", lower_effects_spanned(els, ctx), None));
                        break;
                    }
                }
            }
        }
        IrEffect::Scoped { target, body, span } => out.extend(nest(
            scope_keys(target, ctx),
            lower_effects_spanned(body, ctx),
            *span,
        )),
        IrEffect::Iterate {
            effect_form,
            filter,
            body,
            span,
        } => {
            let mut children: Vec<SNode> = filter.iter().map(|f| limit(f, ctx)).collect();
            children.extend(lower_effects_spanned(body, ctx));
            out.push(SNode::block(effect_form.clone(), children, Some(*span)));
        }
        IrEffect::SetVar { name, value, span } => {
            out.push(var_effect(vars.set, name, value, *span, ctx));
        }
        IrEffect::VarOp {
            op,
            name,
            value,
            span,
        } => {
            let key = match op {
                VarOp::Add => vars.add,
                VarOp::Sub => vars.sub,
                VarOp::Mul => vars.mul,
                VarOp::Div => vars.div,
            };
            out.push(var_effect(key, name, value, *span, ctx));
        }
        IrEffect::CallScripted { name, span } => out.push(SNode::leaf(name, yes(), Some(*span))),
        IrEffect::Raw { text, span } => out.push(raw(text, *span)),
        IrEffect::SetTemp { name, value, span } => {
            out.push(var_effect(vars.temp_set, name, value, *span, ctx));
        }
        IrEffect::TempOp {
            op,
            name,
            value,
            span,
        } => out.push(var_effect(temp_key(*op, vars), name, value, *span, ctx)),
    }
}

fn var_effect(key: &str, name: &str, value: &IrArg, span: Span, ctx: &LowerCtx) -> SNode {
    SNode::block(
        key,
        vec![SNode::leaf(name, lower_arg(value, ctx), None)],
        Some(span),
    )
}

fn raw(text: &str, span: Span) -> SNode {
    SNode::leaf("", PdxValue::Raw(dedent(text)), Some(span))
}

/// A trigger as one node: several nodes are wrapped in `AND = { }`.
fn trigger_single(t: &IrTrigger, ctx: &LowerCtx) -> SNode {
    let mut nodes = lower_trigger_spanned(t, ctx);
    if nodes.len() == 1 {
        nodes.pop().expect("one node")
    } else {
        SNode::block("AND", nodes, None)
    }
}

fn negate(op: PdxOp) -> PdxOp {
    match op {
        PdxOp::Eq => PdxOp::Ne,
        PdxOp::Ne => PdxOp::Eq,
        PdxOp::Lt => PdxOp::Ge,
        PdxOp::Ge => PdxOp::Lt,
        PdxOp::Gt => PdxOp::Le,
        PdxOp::Le => PdxOp::Gt,
    }
}

/// `key <op> value`, rewritten for the game's operators (`NOT = { … }`).
fn compare(key: &str, op: PdxOp, value: &IrArg, span: Span, ctx: &LowerCtx) -> SNode {
    let (op, wrap) = lower_compare(op, ctx.compare_ops);
    let node = SNode {
        key: key.to_string(),
        op,
        value: SValue::Leaf(lower_arg(value, ctx)),
        span: Some(span),
    };
    if wrap {
        SNode::block("NOT", vec![node], Some(span))
    } else {
        node
    }
}

fn temp_key(op: VarOp, vars: &march_gamepack::VariableSyntax) -> &'static str {
    match op {
        VarOp::Add => vars.temp_add,
        VarOp::Sub => vars.temp_sub,
        VarOp::Mul => vars.temp_mul,
        VarOp::Div => vars.temp_div,
    }
}

fn compare_var(name: &str, op: PdxOp, value: &IrArg, span: Span, ctx: &LowerCtx) -> SNode {
    let (op, wrap) = lower_compare(op, ctx.compare_ops);
    let inner = SNode {
        key: name.to_string(),
        op,
        value: SValue::Leaf(lower_arg(value, ctx)),
        span: None,
    };
    let node = SNode::block(ctx.variables.check, vec![inner], Some(span));
    if wrap {
        SNode::block("NOT", vec![node], Some(span))
    } else {
        node
    }
}

fn trigger_into(t: &IrTrigger, ctx: &LowerCtx, out: &mut Vec<SNode>) {
    match t {
        IrTrigger::Call {
            game_name,
            args,
            span,
        } => out.push(call_node(game_name, args, *span, ctx)),
        IrTrigger::Compare {
            game_name,
            op,
            value,
            span,
        } => out.push(compare(game_name, *op, value, *span, ctx)),
        IrTrigger::CompareVar {
            name,
            op,
            value,
            span,
        } => out.push(compare_var(name, *op, value, *span, ctx)),
        IrTrigger::CompareGameValue {
            name,
            scope,
            op,
            value,
            span,
        } => out.push(compare_var(
            &game_value(name, scope.as_ref(), ctx),
            *op,
            value,
            *span,
            ctx,
        )),
        IrTrigger::SetTemp { name, value, span } => {
            out.push(var_effect(ctx.variables.temp_set, name, value, *span, ctx));
        }
        IrTrigger::TempOp {
            op,
            name,
            value,
            span,
        } => out.push(var_effect(
            temp_key(*op, ctx.variables),
            name,
            value,
            *span,
            ctx,
        )),
        IrTrigger::And(items) => {
            for item in items {
                trigger_into(item, ctx, out);
            }
        }
        IrTrigger::Or(items) => out.push(SNode::block(
            "OR",
            items.iter().map(|i| trigger_single(i, ctx)).collect(),
            None,
        )),
        IrTrigger::Not(inner) => match inner.as_ref() {
            IrTrigger::Compare {
                game_name,
                op,
                value,
                span,
            } => out.push(compare(game_name, negate(*op), value, *span, ctx)),
            IrTrigger::CompareVar {
                name,
                op,
                value,
                span,
            } => out.push(compare_var(name, negate(*op), value, *span, ctx)),
            IrTrigger::CompareGameValue {
                name,
                scope,
                op,
                value,
                span,
            } => out.push(compare_var(
                &game_value(name, scope.as_ref(), ctx),
                negate(*op),
                value,
                *span,
                ctx,
            )),
            IrTrigger::Not(t) => trigger_into(t, ctx, out),
            IrTrigger::Always(b) => trigger_into(&IrTrigger::Always(!b), ctx, out),
            other => out.push(SNode::block("NOT", vec![trigger_single(other, ctx)], None)),
        },
        IrTrigger::Scoped { target, body, span } => out.extend(nest(
            scope_keys(target, ctx),
            lower_trigger_spanned(body, ctx),
            *span,
        )),
        IrTrigger::Any {
            trigger_form,
            body,
            span,
        } => out.push(SNode::block(
            trigger_form.clone(),
            lower_trigger_spanned(body, ctx),
            Some(*span),
        )),
        IrTrigger::CallScripted { name, span } => out.push(SNode::leaf(name, yes(), Some(*span))),
        IrTrigger::Always(b) => out.push(SNode::leaf(
            "always",
            PdxValue::Ident(if *b { "yes" } else { "no" }.into()),
            None,
        )),
        IrTrigger::Raw { text, span } => out.push(raw(text, *span)),
    }
}

/// Removes leading/trailing blank lines and the indentation all non-blank
/// lines share, so the writer can re-indent raw text to its output depth.
pub(crate) fn dedent(text: &str) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let is_blank = |l: &&str| l.trim().is_empty();
    let Some(first) = lines.iter().position(|l| !is_blank(l)) else {
        return String::new();
    };
    let last = lines.iter().rposition(|l| !is_blank(l)).expect("non-blank");
    let lines = &lines[first..=last];
    let mut common: Option<&str> = None;
    for line in lines.iter().filter(|l| !is_blank(l)) {
        let ws_len = line.len() - line.trim_start().len();
        let ws = &line[..ws_len];
        common = Some(match common {
            None => ws,
            Some(c) => {
                let shared = c
                    .char_indices()
                    .zip(ws.chars())
                    .take_while(|((_, a), b)| a == b)
                    .last()
                    .map_or(0, |((i, a), _)| i + a.len_utf8());
                &c[..shared]
            }
        });
    }
    let common = common.unwrap_or("");
    lines
        .iter()
        .map(|l| l.strip_prefix(common).unwrap_or("").trim_end())
        .collect::<Vec<_>>()
        .join("\n")
}
