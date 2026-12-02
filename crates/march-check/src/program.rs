//! The checked program the lints and save checks read, and one walk over it
//! that collects every use of a name.

use march_codegen::{CodegenInput, FnBody, Item};
use march_diagnostics::Span;
use march_gamepack::data::{CallDef, PackData, ParamType};
use march_ir::ir::{
    IrArg, IrBlock, IrClause, IrDecl, IrEffect, IrLoc, IrScopeRef, IrTrigger, LayoutHint, RefExpr,
};
use march_pdx::{PdxNode, PdxValue};
use std::collections::{BTreeMap, BTreeSet};

/// One `@allow(...)` attribute: the lints it names (lint names such as
/// `neverFired`, or codes such as `W1101`) are silenced for every
/// diagnostic whose primary span lies inside `span` (the item, entry or
/// statement the attribute is written on).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Allow {
    pub span: Span,
    pub lints: Vec<String>,
}

/// What the type checker (track B) hands to the checks: the input of code
/// generation plus what code generation does not need.
#[derive(Debug, Clone, Default)]
pub struct Program {
    /// Exactly what is passed to `march_codegen::generate`.
    pub code: CodegenInput,
    /// Every `@allow(...)` in the program.
    pub allows: Vec<Allow>,
    /// Game-side names of `extern` declarations (never reported as unused,
    /// never set or never fired, and not ours for save compatibility).
    pub externals: BTreeSet<String>,
    /// `march.ids.toml` keys this build assigned or looked up; the other
    /// keys of the registry are stale (W0702).
    pub used_id_keys: BTreeSet<String>,
    /// Variables the compiler made up (temporaries, runtime function
    /// arguments): never save IDs.
    pub temporaries: BTreeSet<String>,
}

impl Program {
    /// Every declaration, children included, in source order (pre-order).
    pub fn decls(&self) -> Vec<&IrDecl> {
        fn push<'a>(d: &'a IrDecl, out: &mut Vec<&'a IrDecl>) {
            out.push(d);
            for c in &d.children {
                push(c, out);
            }
        }
        let mut out = Vec::new();
        for item in &self.code.items {
            if let Item::Decl { decl, .. } = item {
                push(decl, &mut out);
            }
        }
        out
    }

    /// Every localisation entry: free entries, then per item (the checker's
    /// entries, then a comptime lowering's extra entries).
    pub fn loc_entries(&self) -> Vec<&IrLoc> {
        let mut out: Vec<&IrLoc> = self.code.loc.iter().collect();
        for item in &self.code.items {
            match item {
                Item::Decl { loc, .. } => out.extend(loc),
                Item::Lowered { output, loc, .. } => {
                    out.extend(loc);
                    out.extend(&output.loc);
                }
                Item::Raw { .. } => {}
            }
        }
        out
    }

    /// Whether an `@allow` naming `lint` (or its `code`) covers `span`.
    pub fn is_allowed(&self, lint: &str, code: &str, span: Span) -> bool {
        self.allows.iter().any(|a| {
            a.span.file == span.file
                && a.span.start <= span.start
                && span.end <= a.span.end
                && a.lints.iter().any(|l| l == lint || l == code)
        })
    }
}

/// Uses of one name: its kind (`flag`, `variable`) and where it is used.
#[derive(Debug, Clone, Default)]
pub(crate) struct Sites {
    pub kind: String,
    pub spans: Vec<Span>,
}

/// Everything the walk found.
#[derive(Debug, Default)]
pub(crate) struct Uses {
    /// Flags / variables checked (read), by name.
    pub reads: BTreeMap<String, Sites>,
    /// Flags / variables set or changed, by name.
    pub writes: BTreeMap<String, Sites>,
    /// Strings mentioned outside the declaration whose ID they are (event
    /// IDs fired by something else, …).
    pub mentioned: BTreeSet<String>,
    /// Words of raw Paradox text and opaque lowered output: anything may
    /// happen there, so names in it count as used every way.
    pub raw: BTreeSet<String>,
}

pub(crate) const VARIABLE: &str = "variable";

/// Walks the whole program once.
pub(crate) fn collect_uses(program: &Program, pack: &PackData, flag_kinds: &[String]) -> Uses {
    let mut w = Walker {
        pack,
        flag_kinds,
        stack: Vec::new(),
        uses: Uses::default(),
    };
    for item in &program.code.items {
        match item {
            Item::Decl { decl, .. } => w.decl(decl),
            Item::Lowered { output, .. } => {
                for file in &output.files {
                    w.nodes(&file.nodes);
                }
            }
            Item::Raw { text, .. } => w.raw_text(text),
        }
    }
    for f in &program.code.functions {
        match &f.body {
            FnBody::Effect(effects) => w.effects(effects),
            FnBody::Trigger(t) => w.trigger(t),
        }
    }
    // Set when a game starts (code generation's startup effects).
    for v in program.code.vars.iter().filter(|v| v.needs_init()) {
        w.record(true, VARIABLE, &v.name, v.span);
    }
    w.uses
}

struct Walker<'a> {
    pack: &'a PackData,
    flag_kinds: &'a [String],
    /// IDs of the declarations being walked (innermost last).
    stack: Vec<&'a str>,
    uses: Uses,
}

impl<'a> Walker<'a> {
    fn mention(&mut self, s: &str) {
        if !self.stack.contains(&s) {
            self.uses.mentioned.insert(s.to_owned());
        }
    }

    fn record(&mut self, write: bool, kind: &str, name: &str, span: Span) {
        let map = if write {
            &mut self.uses.writes
        } else {
            &mut self.uses.reads
        };
        let sites = map.entry(name.to_owned()).or_insert_with(|| Sites {
            kind: kind.to_owned(),
            spans: Vec::new(),
        });
        sites.spans.push(span);
    }

    fn raw_text(&mut self, text: &str) {
        let words = text
            .split(|c: char| !(c.is_alphanumeric() || matches!(c, '_' | '.' | '@')))
            .filter(|w| !w.is_empty());
        for w in words {
            self.uses.raw.insert(w.to_owned());
        }
    }

    fn nodes(&mut self, nodes: &[PdxNode]) {
        for n in nodes {
            self.raw_text(&n.key);
            match &n.value {
                PdxValue::Ident(s) | PdxValue::Str(s) | PdxValue::Raw(s) => self.raw_text(s),
                PdxValue::Block(inner) => self.nodes(inner),
                PdxValue::Int(_) | PdxValue::Fixed(_) => {}
            }
        }
    }

    fn decl(&mut self, d: &'a IrDecl) {
        self.stack.push(&d.generated_id);
        if let Some(target) = &d.for_target {
            self.scope(target, d.span);
        }
        for f in d.fields.values() {
            self.arg(&f.node, f.span);
        }
        for clause in d.clauses.values() {
            match clause {
                IrClause::Trigger(t) => self.trigger(t),
                IrClause::Refs(r) => self.refs(r),
            }
        }
        for block in d.blocks.values() {
            match block {
                IrBlock::Effect(effects) => self.effects(effects),
                IrBlock::Trigger(t) => self.trigger(t),
                IrBlock::Modifiers(_) => {}
                IrBlock::Entries(entries) => {
                    for e in entries {
                        self.arg(&e.key, e.span);
                        if let Some(v) = &e.value {
                            self.arg(v, e.span);
                        }
                    }
                }
            }
        }
        if let Some(LayoutHint::Below(x) | LayoutHint::RightOf(x) | LayoutHint::LeftOf(x)) =
            &d.layout
        {
            self.mention(x);
        }
        for c in &d.children {
            self.decl(c);
        }
        self.stack.pop();
    }

    fn refs(&mut self, r: &RefExpr) {
        match r {
            RefExpr::Id(x) => self.mention(x),
            RefExpr::And(v) | RefExpr::Or(v) => v.iter().for_each(|r| self.refs(r)),
        }
    }

    fn arg(&mut self, a: &IrArg, span: Span) {
        match a {
            IrArg::Const(PdxValue::Ident(s) | PdxValue::Str(s)) => self.mention(s),
            IrArg::Const(PdxValue::Raw(s)) => self.raw_text(s),
            IrArg::Const(PdxValue::Block(nodes)) => self.nodes(nodes),
            IrArg::Const(_) => {}
            IrArg::Var(name) => {
                self.record(false, VARIABLE, name, span);
                self.mention(name);
            }
            IrArg::Block(kv) => kv.iter().for_each(|(_, v)| self.arg(v, span)),
            // The game's own value: never set by the mod.
            IrArg::GameValue { scope, .. } => {
                if let Some(s) = scope {
                    self.scope(s, span);
                }
            }
            IrArg::ScopedVar { name, scope } => {
                self.record(false, VARIABLE, name, span);
                self.mention(name);
                self.scope(scope, span);
            }
        }
    }

    fn scope(&mut self, s: &IrScopeRef, span: Span) {
        match s {
            IrScopeRef::Literal(x) => self.mention(x),
            IrScopeRef::Var(name) => self.record(false, VARIABLE, name, span),
            _ => {}
        }
    }

    /// Flag uses of a call: arguments passed to a `{ ref = <flag kind> }`
    /// parameter. A one-parameter call takes every argument.
    fn flag_args(
        &mut self,
        def: Option<&CallDef>,
        args: &[(String, IrArg)],
        write: bool,
        span: Span,
    ) {
        let Some(def) = def else { return };
        for p in &def.params {
            let ParamType::Ref(kind) = &p.ty else {
                continue;
            };
            if !self.flag_kinds.contains(kind) {
                continue;
            }
            let kind = kind.to_lowercase();
            for (key, value) in args {
                if (def.params.len() == 1 || *key == p.name)
                    && let IrArg::Const(PdxValue::Ident(name) | PdxValue::Str(name)) = value
                {
                    self.record(write, &kind, name, span);
                }
            }
        }
    }

    fn effects(&mut self, effects: &[IrEffect]) {
        for e in effects {
            self.effect(e);
        }
    }

    fn effect(&mut self, e: &IrEffect) {
        match e {
            IrEffect::Call {
                game_name,
                args,
                span,
            } => {
                let pack = self.pack;
                self.flag_args(pack.effect(game_name), args, true, *span);
                args.iter().for_each(|(_, a)| self.arg(a, *span));
            }
            IrEffect::If {
                cond, then, els, ..
            } => {
                self.trigger(cond);
                self.effects(then);
                self.effects(els);
            }
            IrEffect::Scoped { target, body, span } => {
                self.scope(target, *span);
                self.effects(body);
            }
            IrEffect::Iterate { filter, body, .. } => {
                if let Some(f) = filter {
                    self.trigger(f);
                }
                self.effects(body);
            }
            IrEffect::SetVar { name, value, span }
            | IrEffect::VarOp {
                name, value, span, ..
            }
            | IrEffect::SetTemp { name, value, span }
            | IrEffect::TempOp {
                name, value, span, ..
            } => {
                self.record(true, VARIABLE, name, *span);
                self.arg(value, *span);
            }
            IrEffect::CallScripted { name, .. } => self.mention(name),
            IrEffect::Raw { text, .. } => self.raw_text(text),
        }
    }

    fn trigger(&mut self, t: &IrTrigger) {
        match t {
            IrTrigger::Call {
                game_name,
                args,
                span,
            } => {
                let pack = self.pack;
                self.flag_args(pack.trigger(game_name), args, false, *span);
                args.iter().for_each(|(_, a)| self.arg(a, *span));
            }
            IrTrigger::Compare { value, span, .. } => self.arg(value, *span),
            IrTrigger::CompareVar {
                name, value, span, ..
            } => {
                self.record(false, VARIABLE, name, *span);
                self.arg(value, *span);
            }
            IrTrigger::CompareGameValue {
                scope, value, span, ..
            } => {
                if let Some(s) = scope {
                    self.scope(s, *span);
                }
                self.arg(value, *span);
            }
            IrTrigger::SetTemp { name, value, span }
            | IrTrigger::TempOp {
                name, value, span, ..
            } => {
                self.record(true, VARIABLE, name, *span);
                self.arg(value, *span);
            }
            IrTrigger::And(v) | IrTrigger::Or(v) => v.iter().for_each(|t| self.trigger(t)),
            IrTrigger::Not(t) => self.trigger(t),
            IrTrigger::Scoped { target, body, span } => {
                self.scope(target, *span);
                self.trigger(body);
            }
            IrTrigger::Any { body, .. } => self.trigger(body),
            IrTrigger::CallScripted { name, .. } => self.mention(name),
            IrTrigger::Always(_) => {}
            IrTrigger::Raw { text, .. } => self.raw_text(text),
        }
    }
}
