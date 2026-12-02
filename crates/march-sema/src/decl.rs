//! Generic declarations resolved through construct schemas (contract 1 §8).

use crate::attrs::find_attr;
use crate::checker::Checker;
use crate::codes;
use crate::cond::and_all;
use crate::ctx::{Ctx, Mode};
use crate::schema::SchemaInfo;
use crate::stmt::Sink;
use crate::value::{ScopeBase, TExpr, TKind, Value};
use march_diagnostics::{Diagnostic, Span};
use march_ir::construct::{BlockCtx, BodyCtx, ClauseKind, FieldSchema, ForKind, NameKind};
use march_ir::ir::{
    IrArg, IrBlock, IrClause, IrDecl, IrEffect, IrLoc, IrScopeRef, IrTrigger, LayoutHint, RefExpr,
    Typed,
};
use march_ir::types::{Constness, Type};
use march_pdx::PdxValue;
use march_syntax::ast::{
    AssignOp, Attribute, BinaryOp, BodyEntry, BodyEntryKind, CondGroup, DeclName, Expr, ExprKind,
    GenericDecl, Stmt, StmtKind, UnaryOp,
};
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;

/// Key of the block holding loose statements of an effect/trigger body.
pub const BODY_BLOCK: &str = "body";

/// A declaration being built.
/// The `refs` clause being read.
struct RefClause<'c> {
    name: &'c str,
    /// `refs any`: `||` only.
    any: bool,
    /// Generated ID of the parent of the declaration with the clause.
    parent: Option<&'c str>,
}

pub(crate) struct BodyAcc<'a> {
    pub info: Rc<SchemaInfo<'a>>,
    pub decl: IrDecl,
    pub loc: Vec<IrLoc>,
    pub scope_ty: Option<String>,
    pub root_ty: Option<String>,
    /// Scope type of `from` (schema `from` field, or the parent's).
    pub from_ty: Option<String>,
    pub child_counts: HashMap<String, u32>,
    pub body_effects: Vec<IrEffect>,
    pub body_triggers: Vec<IrTrigger>,
    /// Generated ID of the parent declaration (children only).
    pub parent_id: Option<String>,
}

impl<'a> Checker<'a> {
    pub fn top_decl(&mut self, cx: &mut Ctx, attrs: &[Attribute], g: &GenericDecl) {
        self.nested_decl(cx, attrs, g, None);
    }

    /// Resolves one declaration; it becomes a child of `parent` or a
    /// top-level item.
    pub fn nested_decl(
        &mut self,
        cx: &mut Ctx,
        attrs: &[Attribute],
        g: &GenericDecl,
        mut parent: Option<&mut BodyAcc<'a>>,
    ) {
        if !self.attrs_active(cx, attrs) {
            return;
        }
        self.record_allow(attrs, g.span);
        let kw = g.keyword.text.as_str();
        let Some(info) = self.resolve_construct(kw) else {
            self.error(
                codes::UNKNOWN_CONSTRUCT,
                format!("unknown construct `{kw}`: the game pack declares no such keyword"),
                g.keyword.span,
            );
            return;
        };
        // Placement.
        let n = match parent.as_deref_mut() {
            None => {
                if self.schemas.children.contains(kw) {
                    let parents: Vec<String> = self
                        .schemas
                        .info
                        .values()
                        .filter(|i| i.child(kw).is_some())
                        .map(|i| format!("`{}`", i.schema.keyword))
                        .collect();
                    self.error(
                        codes::CONSTRUCT_PLACEMENT,
                        format!(
                            "`{kw}` can only be declared inside {}",
                            parents.join(" or ")
                        ),
                        g.keyword.span,
                    );
                    return;
                }
                1
            }
            Some(p) => {
                let Some(child) = p.info.child(kw).cloned() else {
                    self.error(
                        codes::CONSTRUCT_PLACEMENT,
                        format!("`{kw}` is not allowed inside `{}`", p.info.schema.keyword),
                        g.keyword.span,
                    );
                    return;
                };
                let count = p.child_counts.entry(kw.to_owned()).or_insert(0);
                *count += 1;
                if !child.many && *count > 1 {
                    self.error(
                        codes::CONSTRUCT_PLACEMENT,
                        format!("`{}` takes only one `{kw}`", p.info.schema.keyword),
                        g.keyword.span,
                    );
                    return;
                }
                *count
            }
        };
        // Name.
        let name = match &g.name {
            None => None,
            Some(DeclName::Ident(i)) => Some((i.text.clone(), i.span)),
            Some(DeclName::Str(s)) => {
                let saved = cx.enter_mode(Mode::Comptime);
                let v = self.string_lit(cx, s);
                cx.leave(saved);
                match v.kind {
                    TKind::Const(Value::Str(t)) => Some((t, s.span)),
                    _ => return,
                }
            }
        };
        let parent_id = parent.as_ref().map(|p| p.decl.generated_id.clone());
        let mut loc = Vec::new();
        let id = match &info.schema.name {
            NameKind::Object(ty) => {
                let Some((text, nspan)) = &name else {
                    self.error(
                        codes::MISSING_FIELD,
                        format!("a `{kw}` needs the name of a {ty}: `{kw} name …`"),
                        g.keyword.span,
                    );
                    return;
                };
                match self.object_name(ty, text, *nspan) {
                    Some(id) => id,
                    None => return,
                }
            }
            NameKind::IdNumeric | NameKind::IdPrefixed => {
                let Some((text, nspan)) = &name else {
                    self.error(
                        codes::MISSING_FIELD,
                        format!("a `{kw}` needs a name: `{kw} Name …`"),
                        g.keyword.span,
                    );
                    return;
                };
                match self.decl_id(cx, &info, text, *nspan, attrs, g.span) {
                    Some(id) => id,
                    None => return,
                }
            }
            NameKind::Text => {
                let Some((text, nspan)) = &name else {
                    self.error(
                        codes::MISSING_FIELD,
                        format!("a `{kw}` needs its text: `{kw} \"…\"`"),
                        g.keyword.span,
                    );
                    return;
                };
                let id = format!(
                    "{}.{kw}{n}",
                    parent_id
                        .clone()
                        .unwrap_or_else(|| self.mod_id().to_owned())
                );
                loc.push(IrLoc {
                    key: id.clone(),
                    text: text.clone(),
                    span: *nspan,
                });
                id
            }
            NameKind::TextOptional => {
                let id = format!(
                    "{}.{kw}{n}",
                    parent_id
                        .clone()
                        .unwrap_or_else(|| self.mod_id().to_owned())
                );
                if let Some((text, nspan)) = &name {
                    loc.push(IrLoc {
                        key: id.clone(),
                        text: text.clone(),
                        span: *nspan,
                    });
                }
                id
            }
            NameKind::None => {
                if let Some((_, nspan)) = &name {
                    self.error(codes::NOT_ALLOWED, format!("`{kw}` takes no name"), *nspan);
                }
                format!(
                    "{}.{kw}{n}",
                    parent_id
                        .clone()
                        .unwrap_or_else(|| self.mod_id().to_owned())
                )
            }
        };
        let parent_scope = parent.as_ref().and_then(|p| p.scope_ty.clone());
        let (for_scope, for_target, scope_ty) = self.for_clause(cx, &info, g, parent_scope);
        let root_ty = match parent.as_ref() {
            Some(p) => p.root_ty.clone(),
            None => scope_ty.clone(),
        };
        let from_ty = match &info.schema.from_field {
            Some(f) => self.scope_of_from_field(&info, g, f),
            None => parent.as_ref().and_then(|p| p.from_ty.clone()),
        };
        let mut acc = BodyAcc {
            info: info.clone(),
            decl: IrDecl {
                construct: kw.to_owned(),
                generated_id: id,
                for_target,
                for_scope,
                fields: BTreeMap::new(),
                clauses: BTreeMap::new(),
                blocks: BTreeMap::new(),
                children: Vec::new(),
                layout: None,
                span: g.span,
            },
            loc,
            scope_ty: scope_ty.clone(),
            root_ty: root_ty.clone(),
            from_ty: from_ty.clone(),
            child_counts: HashMap::new(),
            body_effects: Vec::new(),
            body_triggers: Vec::new(),
            parent_id,
        };
        self.note_decl_body(g.span, &info.schema.body, scope_ty.clone());
        let saved = cx.enter_scope(scope_ty, root_ty, Mode::Comptime);
        let saved_from = std::mem::replace(&mut cx.from_ty, from_ty);
        cx.push_frame();
        self.parents.push(acc.decl.generated_id.clone());
        for c in &g.clauses {
            self.clause(cx, &mut acc, &c.name.text, &c.value, c.span);
        }
        if let Some(body) = &g.body {
            for e in body {
                self.body_entry(cx, e, Some(&mut acc));
            }
        }
        self.parents.pop();
        cx.pop_frame();
        cx.from_ty = saved_from;
        cx.leave(saved);
        self.fill_defaults(cx, &mut acc, g.keyword.span);
        match info.schema.body {
            BodyCtx::Effect => {
                let effects = std::mem::take(&mut acc.body_effects);
                acc.decl
                    .blocks
                    .insert(BODY_BLOCK.into(), IrBlock::Effect(effects));
            }
            BodyCtx::Trigger => {
                let t = and_all(std::mem::take(&mut acc.body_triggers));
                acc.decl
                    .blocks
                    .insert(BODY_BLOCK.into(), IrBlock::Trigger(t));
            }
            _ => {}
        }
        if let Some(a) = find_attr(attrs, "layout") {
            acc.decl.layout = self.layout(cx, &info, a);
        }
        self.note_decl(g, &acc.decl, &acc.loc, acc.scope_ty.clone());
        let BodyAcc { decl, loc, .. } = acc;
        match parent {
            Some(p) => {
                p.decl.children.push(decl);
                p.loc.extend(loc);
            }
            None => match &info.schema.lowering {
                march_ir::construct::Lowering::Comptime(path) => {
                    let path = path.clone();
                    self.comptime_lower(&path, decl, loc);
                }
                _ => self.out_items.push(march_codegen::Item::Decl { decl, loc }),
            },
        }
    }

    /// `name object T`: the game name of the value `text` of enum `T` (a
    /// game object, checked against the installed game; W0301 without it).
    fn object_name(&mut self, ty: &str, text: &str, span: Span) -> Option<String> {
        let v = match self.enum_value(ty, text) {
            Some((v, _)) => v,
            None => match self.game_enum_value(ty, text, span) {
                Some(TExpr {
                    kind: TKind::Const(v),
                    ..
                }) => v,
                Some(_) => return None,
                None => {
                    self.error(
                        codes::UNKNOWN_NAME,
                        format!("enum `{ty}` has no value `{text}`"),
                        span,
                    );
                    return None;
                }
            },
        };
        match v {
            Value::Enum { game, .. } => Some(game),
            _ => None,
        }
    }

    /// The scope type named by the schema's `from` field (`target = State`),
    /// read from the source before the body is checked so the order of
    /// entries does not matter; the default when the field is not given.
    /// The field itself is checked like any other.
    fn scope_of_from_field(
        &self,
        info: &SchemaInfo<'a>,
        g: &GenericDecl,
        field: &str,
    ) -> Option<String> {
        let given = g.body.iter().flatten().find_map(|e| match &e.kind {
            BodyEntryKind::Field { key, value } if key.text == field => Some(value),
            _ => None,
        });
        let value = given.or_else(|| info.defaults.get(field).copied())?;
        match &value.kind {
            ExprKind::Path(p) if p.len() == 1 && self.is_scope_type(&p[0].text) => {
                Some(p[0].text.clone())
            }
            _ => None,
        }
    }

    /// `for Type target`: (for_scope, for_target, scope of the blocks).
    fn for_clause(
        &mut self,
        cx: &mut Ctx,
        info: &SchemaInfo<'a>,
        g: &GenericDecl,
        parent_scope: Option<String>,
    ) -> (Option<String>, Option<IrScopeRef>, Option<String>) {
        let kw = &info.schema.keyword;
        let kind = info.schema.for_kind.clone();
        let Some(fc) = &g.for_clause else {
            return match kind {
                ForKind::None => (None, None, parent_scope),
                ForKind::AnyScope => {
                    self.error(
                        codes::WRONG_FOR,
                        format!("`{kw}` needs a `for` clause naming its scope: `{kw} Name for Country …`"),
                        g.keyword.span,
                    );
                    (None, None, parent_scope)
                }
                ForKind::Target(Type::Scope(t)) => (Some(t.clone()), None, Some(t)),
                ForKind::Target(_) => (None, None, parent_scope),
            };
        };
        if kind == ForKind::None {
            self.error(
                codes::WRONG_FOR,
                format!("`{kw}` takes no `for` clause"),
                fc.span,
            );
            return (None, None, parent_scope);
        }
        let path: Vec<&str> = fc.path.iter().map(|i| i.text.as_str()).collect();
        let (ty_name, target): (Option<String>, Option<Expr>) =
            if path.len() == 1 && self.is_scope_type(path[0]) {
                (Some(path[0].to_owned()), fc.target.clone())
            } else if path.is_empty() {
                (None, fc.target.clone())
            } else {
                if let Some(t) = &fc.target {
                    self.error(
                        codes::WRONG_FOR,
                        format!("`{}` is not a scope type", path.join(".")),
                        t.span,
                    );
                }
                (
                    None,
                    Some(Expr {
                        kind: ExprKind::Path(fc.path.clone()),
                        span: fc.path[0].span.join(fc.path[fc.path.len() - 1].span),
                    }),
                )
            };
        let mut target_ref = None;
        let mut target_ty = None;
        if let Some(t) = &target {
            let saved = cx.enter_mode(Mode::Comptime);
            let v = self.expr(cx, t, None);
            cx.leave(saved);
            match &v.kind {
                TKind::Const(Value::Scope(sv)) => match (&sv.base, sv.links.is_empty()) {
                    (ScopeBase::Literal(id), true) => {
                        target_ref = Some(IrScopeRef::Literal(id.clone()));
                        target_ty = sv.ty.clone();
                    }
                    _ => self.error(
                        codes::WRONG_FOR,
                        "a `for` target must be a game object such as `BEL` or `State(6)`",
                        t.span,
                    ),
                },
                TKind::Error => {}
                _ => self.error(
                    codes::WRONG_FOR,
                    format!("a `for` target must be a game object, found {}", v.ty),
                    t.span,
                ),
            }
        }
        let scope = match kind {
            ForKind::AnyScope => ty_name.clone().or(target_ty.clone()),
            ForKind::Target(Type::Scope(t)) => {
                if let Some(n) = &ty_name
                    && *n != t
                {
                    self.error(
                        codes::WRONG_FOR,
                        format!("`{kw}` is for {t}, not {n}"),
                        fc.span,
                    );
                }
                Some(t)
            }
            _ => ty_name.clone(),
        };
        if let (Some(s), Some(tt)) = (&scope, &target_ty)
            && s != tt
        {
            self.error(
                codes::WRONG_FOR,
                format!("the `for` target is a {tt}, but `{kw}` here is for {s}"),
                fc.span,
            );
        }
        if scope.is_none() {
            self.error(
                codes::WRONG_FOR,
                format!("`{kw}` needs a scope type: `for Country …`"),
                fc.span,
            );
        }
        (scope.clone(), target_ref, scope.or(parent_scope))
    }

    pub fn body_entry(&mut self, cx: &mut Ctx, e: &BodyEntry, mut acc: Option<&mut BodyAcc<'a>>) {
        if !self.attrs_active(cx, &e.attrs) {
            return;
        }
        match &e.kind {
            BodyEntryKind::Field { key, value } => {
                let Some(acc) = acc else {
                    self.error(codes::NOT_ALLOWED, "fields are not allowed here", e.span);
                    return;
                };
                if let Some(fs) = acc.info.field(&key.text).cloned() {
                    self.set_field(cx, acc, &fs, value, e.span);
                } else if acc.info.schema.body == BodyCtx::Effect {
                    let s = Stmt {
                        attrs: Vec::new(),
                        kind: StmtKind::Assign {
                            target: Expr {
                                kind: ExprKind::Path(vec![key.clone()]),
                                span: key.span,
                            },
                            op: AssignOp::Assign,
                            value: value.clone(),
                        },
                        span: e.span,
                    };
                    self.body_stmt(cx, Some(acc), &s);
                } else {
                    let kw = acc.info.schema.keyword.clone();
                    self.error(
                        codes::NOT_ALLOWED,
                        format!("`{kw}` has no field `{}`", key.text),
                        key.span,
                    );
                }
            }
            BodyEntryKind::ClauseOrCall { name, args } => {
                if let Some(a) = acc.as_deref_mut()
                    && a.info.clause(&name.text).is_some()
                {
                    if args.len() == 1 && args[0].name.is_none() {
                        self.clause(cx, a, &name.text, &args[0].value, e.span);
                    } else {
                        self.error(
                            codes::BAD_ARGS,
                            format!(
                                "clause `{}` takes one condition: `{}(…)`",
                                name.text, name.text
                            ),
                            e.span,
                        );
                    }
                    return;
                }
                let call = Expr {
                    kind: ExprKind::Call {
                        callee: Box::new(Expr {
                            kind: ExprKind::Path(vec![name.clone()]),
                            span: name.span,
                        }),
                        args: args.clone(),
                    },
                    span: e.span,
                };
                if let Some(class) = self.class_callee(cx, &call) {
                    match acc {
                        Some(a) => self.paste_class(cx, class, args, e.span, &mut Sink::Body(a)),
                        None => self.paste_class(cx, class, args, e.span, &mut Sink::Top),
                    }
                    return;
                }
                match acc {
                    Some(a) if matches!(a.info.schema.body, BodyCtx::Effect | BodyCtx::Trigger) => {
                        let s = Stmt {
                            attrs: Vec::new(),
                            kind: StmtKind::Expr(call),
                            span: e.span,
                        };
                        self.body_stmt(cx, Some(a), &s);
                    }
                    Some(a) => {
                        let kw = a.info.schema.keyword.clone();
                        self.error(
                            codes::UNKNOWN_CLAUSE,
                            format!(
                                "`{kw}` has no clause `{}` and its body takes no calls",
                                name.text
                            ),
                            name.span,
                        );
                    }
                    None => self.error(
                        codes::UNKNOWN_CLAUSE,
                        format!("`{}(…)` is not allowed at top level", name.text),
                        name.span,
                    ),
                }
            }
            BodyEntryKind::Block { name, stmts } => {
                let Some(acc) = acc else {
                    self.error(codes::NOT_ALLOWED, "blocks are not allowed here", e.span);
                    return;
                };
                if let Some(b) = acc.info.block(&name.text).cloned() {
                    self.note_block(
                        e.span,
                        &b.ctx,
                        b.scope.clone().or_else(|| acc.scope_ty.clone()),
                    );
                    self.run_block(cx, acc, &b.name, b.ctx, b.scope.clone(), stmts);
                    return;
                }
                let unnamed_child = acc.info.child(&name.text).is_some()
                    && self
                        .resolve_construct(&name.text)
                        .is_some_and(|i| matches!(i.schema.name, NameKind::None | NameKind::TextOptional));
                if unnamed_child {
                    let g = GenericDecl {
                        public: false,
                        keyword: name.clone(),
                        name: None,
                        for_clause: None,
                        clauses: Vec::new(),
                        body: Some(stmts.iter().map(stmt_to_entry).collect()),
                        span: e.span,
                    };
                    self.nested_decl(cx, &e.attrs, &g, Some(acc));
                } else {
                    let kw = acc.info.schema.keyword.clone();
                    self.error(
                        codes::NOT_ALLOWED,
                        format!("`{kw}` has no block `{}`", name.text),
                        name.span,
                    );
                }
            }
            // `modifiers { … }` inside a child written `role { … }`: its
            // statements were read as a nested declaration without a
            // header; it is the child's block.
            BodyEntryKind::Nested(g)
                if g.name.is_none()
                    && g.for_clause.is_none()
                    && g.clauses.is_empty()
                    && acc
                        .as_ref()
                        .is_some_and(|a| a.info.block(&g.keyword.text).is_some()) =>
            {
                let block = BodyEntry {
                    attrs: e.attrs.clone(),
                    kind: BodyEntryKind::Block {
                        name: g.keyword.clone(),
                        stmts: g.body.iter().flatten().map(entry_to_stmt).collect(),
                    },
                    span: e.span,
                };
                self.body_entry(cx, &block, acc);
            }
            BodyEntryKind::Nested(g) => self.nested_decl(cx, &e.attrs, g, acc),
            BodyEntryKind::Comptime(b) => {
                let saved = cx.enter_mode(Mode::Comptime);
                match acc {
                    Some(a) => self.exec_block(cx, &b.stmts, &mut Sink::Body(a)),
                    None => self.exec_block(cx, &b.stmts, &mut Sink::Top),
                };
                cx.leave(saved);
            }
            BodyEntryKind::CondGroup(g) => {
                if self.group_active(cx, &g.cond) {
                    for c in &g.contents {
                        self.body_entry(cx, c, acc.as_deref_mut());
                    }
                }
            }
            BodyEntryKind::Stmt(s) => match &s.kind {
                StmtKind::Decl(g) => self.nested_decl(cx, &s.attrs, g, acc),
                StmtKind::Comptime(b) => {
                    if !self.attrs_active(cx, &s.attrs) {
                        return;
                    }
                    let saved = cx.enter_mode(Mode::Comptime);
                    match acc {
                        Some(a) => self.exec_block(cx, &b.stmts, &mut Sink::Body(a)),
                        None => self.exec_block(cx, &b.stmts, &mut Sink::Top),
                    };
                    cx.leave(saved);
                }
                StmtKind::CondGroup(g) => {
                    if self.attrs_active(cx, &s.attrs) && self.group_active(cx, &g.cond) {
                        for c in &g.contents {
                            self.body_entry(cx, &stmt_to_entry(c), acc.as_deref_mut());
                        }
                    }
                }
                _ => self.body_stmt(cx, acc, s),
            },
        }
    }

    /// A loose statement in a declaration body.
    fn body_stmt(&mut self, cx: &mut Ctx, acc: Option<&mut BodyAcc<'a>>, s: &Stmt) {
        let Some(acc) = acc else {
            self.error(
                codes::NOT_ALLOWED,
                "statements are not allowed at top level",
                s.span,
            );
            return;
        };
        match acc.info.schema.body {
            BodyCtx::Effect => {
                let saved = cx.enter_mode(Mode::Effect);
                self.exec_stmt(cx, s, &mut Sink::Body(acc));
                cx.leave(saved);
            }
            BodyCtx::Trigger => {
                let saved = cx.enter_mode(Mode::Trigger);
                let t = self.trigger_block(cx, std::slice::from_ref(s));
                cx.leave(saved);
                acc.body_triggers.push(t);
            }
            _ => {
                let kw = acc.info.schema.keyword.clone();
                self.error(
                    codes::NOT_ALLOWED,
                    format!(
                        "`{kw}` takes no statements here; did you mean a field, clause or block?"
                    ),
                    s.span,
                );
            }
        }
    }

    fn set_field(
        &mut self,
        cx: &mut Ctx,
        acc: &mut BodyAcc<'a>,
        fs: &FieldSchema,
        value: &Expr,
        span: Span,
    ) {
        if acc.decl.fields.contains_key(&fs.name) {
            self.error(
                codes::NOT_ALLOWED,
                format!("field `{}` is set twice", fs.name),
                span,
            );
            return;
        }
        let saved = cx.enter_mode(Mode::Comptime);
        let v = self.expr(cx, value, Some(&fs.ty));
        cx.leave(saved);
        if !self.check_assignable(&v, &fs.ty, value.span) {
            return;
        }
        self.store_field(cx, acc, fs, v, span);
    }

    fn store_field(
        &mut self,
        cx: &mut Ctx,
        acc: &mut BodyAcc<'a>,
        fs: &FieldSchema,
        v: TExpr,
        span: Span,
    ) {
        let node = match (&fs.ty, &v.kind) {
            (Type::String, TKind::Const(Value::Str(text))) if !text.is_empty() => {
                let key = format!("{}.{}", acc.decl.generated_id, fs.name);
                acc.loc.push(IrLoc {
                    key: key.clone(),
                    text: text.clone(),
                    span: v.span,
                });
                IrArg::Const(PdxValue::Ident(key))
            }
            (_, TKind::Error) => return,
            _ => match self.const_arg(cx, &v, "a field value") {
                Some(a) => a,
                None => return,
            },
        };
        acc.decl.fields.insert(
            fs.name.clone(),
            Typed {
                node,
                ty: fs.ty.clone(),
                constness: Constness::Const,
                span,
            },
        );
    }

    fn fill_defaults(&mut self, cx: &mut Ctx, acc: &mut BodyAcc<'a>, span: Span) {
        let info = acc.info.clone();
        for fs in &info.schema.fields {
            if acc.decl.fields.contains_key(&fs.name) {
                continue;
            }
            match info.defaults.get(&fs.name) {
                Some(d) => {
                    let mut dcx = Ctx::new(info.module, Mode::Comptime);
                    let v = self.expr(&mut dcx, d, Some(&fs.ty));
                    if self.check_assignable(&v, &fs.ty, d.span) {
                        self.store_field(cx, acc, fs, v, d.span);
                    }
                }
                None => self.error(
                    codes::MISSING_FIELD,
                    format!(
                        "`{}` needs the field `{}`: `{} = …`",
                        info.schema.keyword, fs.name, fs.name
                    ),
                    span,
                ),
            }
        }
    }

    fn clause(
        &mut self,
        cx: &mut Ctx,
        acc: &mut BodyAcc<'a>,
        name: &str,
        value: &Expr,
        span: Span,
    ) {
        let Some(cs) = acc.info.clause(name).cloned() else {
            let kw = acc.info.schema.keyword.clone();
            self.error(
                codes::UNKNOWN_CLAUSE,
                format!("`{kw}` has no clause `{name}`"),
                span,
            );
            return;
        };
        let new = match &cs.kind {
            ClauseKind::Trigger => {
                let saved = cx.enter_mode(Mode::Trigger);
                let t = self.cond_expr(cx, value);
                cx.leave(saved);
                IrClause::Trigger(t)
            }
            ClauseKind::Refs(kind) | ClauseKind::RefsAny(kind) => {
                let rc = RefClause {
                    name,
                    any: matches!(cs.kind, ClauseKind::RefsAny(_)),
                    parent: acc.parent_id.as_deref(),
                };
                let saved = cx.enter_mode(Mode::Comptime);
                let r = self.ref_expr(cx, value, kind, &rc);
                cx.leave(saved);
                match r {
                    Some(r) => IrClause::Refs(r),
                    None => return,
                }
            }
        };
        let merged = match (acc.decl.clauses.remove(name), new) {
            (None, n) => n,
            (Some(IrClause::Trigger(a)), IrClause::Trigger(b)) => {
                IrClause::Trigger(and_all(vec![a, b]))
            }
            (Some(IrClause::Refs(a)), IrClause::Refs(b)) => {
                IrClause::Refs(if matches!(cs.kind, ClauseKind::RefsAny(_)) {
                    RefExpr::Or(vec![a, b])
                } else {
                    RefExpr::And(vec![a, b])
                })
            }
            (Some(old), _) => old,
        };
        acc.decl.clauses.insert(name.to_owned(), merged);
    }

    /// `A && (B || C)` over references of `kind`.
    fn ref_expr(
        &mut self,
        cx: &mut Ctx,
        e: &Expr,
        kind: &str,
        rc: &RefClause<'_>,
    ) -> Option<RefExpr> {
        let clause = rc.name;
        match &e.kind {
            ExprKind::Binary {
                op: BinaryOp::And, ..
            } if rc.any => {
                self.push(
                    Diagnostic::error(
                        codes::TYPE_MISMATCH,
                        format!("`{clause}` lists alternatives: join them with `||`, not `&&`"),
                        e.span,
                    )
                    .with_help(format!(
                        "`{clause} (A || B)` applies to each of A and B on its own; \
                         a condition on several of them together (`&&`) cannot be expressed"
                    )),
                );
                None
            }
            ExprKind::Unary {
                op: UnaryOp::Not, ..
            } => {
                self.push(
                    Diagnostic::error(
                        codes::TYPE_MISMATCH,
                        format!("`!` cannot be used in `{clause}`"),
                        e.span,
                    )
                    .with_help(format!(
                        "`{clause}` takes {kind} references joined with `&&` and `||`; \
                         to rule a {kind} out, use the construct's exclusion clause if it has one"
                    )),
                );
                None
            }
            ExprKind::Binary {
                op: op @ (BinaryOp::And | BinaryOp::Or),
                lhs,
                rhs,
            } => {
                let l = self.ref_expr(cx, lhs, kind, rc);
                let r = self.ref_expr(cx, rhs, kind, rc);
                let (l, r) = (l?, r?);
                let flatten = |x: RefExpr, and: bool| match x {
                    RefExpr::And(v) if and => v,
                    RefExpr::Or(v) if !and => v,
                    other => vec![other],
                };
                let and = *op == BinaryOp::And;
                let mut items = flatten(l, and);
                items.extend(flatten(r, and));
                Some(if and {
                    RefExpr::And(items)
                } else {
                    RefExpr::Or(items)
                })
            }
            _ => {
                let v = self.expr(cx, e, Some(&Type::Ref(kind.to_owned())));
                match &v.kind {
                    TKind::Const(Value::Ref { kind: k, id, attrs }) if k == kind => {
                        if let (Some(mine), Some(theirs)) = (rc.parent, attrs.get("parent"))
                            && mine != theirs
                        {
                            self.error(
                                codes::OTHER_PARENT,
                                format!(
                                    "`{clause}` refers to `{id}`, which belongs to `{theirs}`, not to `{mine}`"
                                ),
                                e.span,
                            );
                            return None;
                        }
                        Some(RefExpr::Id(id.clone()))
                    }
                    TKind::Error => None,
                    TKind::Opaque => Some(RefExpr::Id("?".into())),
                    TKind::Const(_) => {
                        self.error(
                            codes::TYPE_MISMATCH,
                            format!("expected a {kind}, found {}", v.ty),
                            e.span,
                        );
                        None
                    }
                    _ => {
                        self.not_const("a reference", e.span);
                        None
                    }
                }
            }
        }
    }

    fn run_block(
        &mut self,
        cx: &mut Ctx,
        acc: &mut BodyAcc<'a>,
        name: &str,
        ctx: BlockCtx,
        scope: Option<String>,
        stmts: &[Stmt],
    ) {
        let scope = scope.or_else(|| acc.scope_ty.clone());
        let root = acc.root_ty.clone();
        match ctx {
            BlockCtx::Effect => {
                let saved = cx.enter_scope(scope, root, Mode::Effect);
                let effects = self.effect_block(cx, stmts);
                cx.leave(saved);
                match acc.decl.blocks.get_mut(name) {
                    Some(IrBlock::Effect(v)) => v.extend(effects),
                    _ => {
                        acc.decl
                            .blocks
                            .insert(name.to_owned(), IrBlock::Effect(effects));
                    }
                }
            }
            BlockCtx::Trigger => {
                let saved = cx.enter_scope(scope, root, Mode::Trigger);
                cx.push_frame();
                let t = self.trigger_block(cx, stmts);
                cx.pop_frame();
                cx.leave(saved);
                let t = match acc.decl.blocks.remove(name) {
                    Some(IrBlock::Trigger(old)) => and_all(vec![old, t]),
                    _ => t,
                };
                acc.decl.blocks.insert(name.to_owned(), IrBlock::Trigger(t));
            }
            BlockCtx::Modifier => {
                let mods = self.modifier_block(cx, stmts);
                match acc.decl.blocks.get_mut(name) {
                    Some(IrBlock::Modifiers(v)) => v.extend(mods),
                    _ => {
                        acc.decl
                            .blocks
                            .insert(name.to_owned(), IrBlock::Modifiers(mods));
                    }
                }
            }
        }
    }

    /// `@layout(below: X)`, `rightOf`, `leftOf`, `@layout(x: 3, y: 2)`,
    /// `@layout(dx: 1, dy: -1)` (either may be left out: 0).
    fn layout(&mut self, cx: &mut Ctx, info: &SchemaInfo<'a>, a: &Attribute) -> Option<LayoutHint> {
        if !info.schema.layout {
            self.error(
                codes::BAD_LAYOUT,
                format!("`{}` does not support `@layout`", info.schema.keyword),
                a.span,
            );
            return None;
        }
        let saved = cx.enter_mode(Mode::Comptime);
        let mut x = None;
        let mut y = None;
        let mut dx = None;
        let mut dy = None;
        let mut rel = None;
        for arg in &a.args {
            let Some(n) = &arg.name else {
                self.error(
                    codes::BAD_LAYOUT,
                    "`@layout` takes named arguments: `below:`, `rightOf:`, `leftOf:`, `x:` and `y:`, or `dx:` and `dy:`",
                    arg.value.span,
                );
                continue;
            };
            match n.text.as_str() {
                "x" | "y" | "dx" | "dy" => {
                    let v = self.expr(
                        cx,
                        &arg.value,
                        Some(&Type::Int(march_ir::types::UnitKind::None)),
                    );
                    match v.value() {
                        Some(Value::Int(i)) => {
                            let i = i32::try_from(*i).unwrap_or(0);
                            match n.text.as_str() {
                                "x" => x = Some(i),
                                "y" => y = Some(i),
                                "dx" => dx = Some(i),
                                _ => dy = Some(i),
                            }
                        }
                        _ => self.error(
                            codes::BAD_LAYOUT,
                            format!("`{}` must be a whole number", n.text),
                            arg.value.span,
                        ),
                    }
                }
                rel_kind @ ("below" | "rightOf" | "leftOf") => {
                    let kind = info.schema.defines.clone().unwrap_or_default();
                    let v = self.expr(cx, &arg.value, Some(&Type::Ref(kind)));
                    match v.value() {
                        Some(Value::Ref { id, .. }) => {
                            rel = Some(match rel_kind {
                                "below" => LayoutHint::Below(id.clone()),
                                "rightOf" => LayoutHint::RightOf(id.clone()),
                                _ => LayoutHint::LeftOf(id.clone()),
                            })
                        }
                        _ if v.is_error() => {}
                        _ => self.error(
                            codes::BAD_LAYOUT,
                            format!("`{rel_kind}` must name a declaration"),
                            arg.value.span,
                        ),
                    }
                }
                other => self.error(
                    codes::BAD_LAYOUT,
                    format!("unknown `@layout` argument `{other}`"),
                    n.span,
                ),
            }
        }
        cx.leave(saved);
        let offset = dx.is_some() || dy.is_some();
        match (rel, x, y, offset) {
            (Some(r), None, None, false) => Some(r),
            (None, Some(x), Some(y), false) => Some(LayoutHint::At { x, y }),
            (None, None, None, true) => Some(LayoutHint::Offset {
                dx: dx.unwrap_or(0),
                dy: dy.unwrap_or(0),
            }),
            (None, None, None, false) => None,
            _ => {
                self.error(
                    codes::BAD_LAYOUT,
                    "`@layout` takes one of `below:`/`rightOf:`/`leftOf:`, both `x:` and `y:`, or `dx:`/`dy:`",
                    a.span,
                );
                None
            }
        }
    }
}

/// A statement written inside `name { … }` read as a body entry.
/// The statement a body entry was read from (inverse of [`stmt_to_entry`]).
pub(crate) fn entry_to_stmt(e: &BodyEntry) -> Stmt {
    let kind = match &e.kind {
        BodyEntryKind::Field { key, value } => StmtKind::Assign {
            target: Expr {
                kind: ExprKind::Path(vec![key.clone()]),
                span: key.span,
            },
            op: AssignOp::Assign,
            value: value.clone(),
        },
        BodyEntryKind::ClauseOrCall { name, args } => StmtKind::Expr(Expr {
            kind: ExprKind::Call {
                callee: Box::new(Expr {
                    kind: ExprKind::Path(vec![name.clone()]),
                    span: name.span,
                }),
                args: args.clone(),
            },
            span: e.span,
        }),
        BodyEntryKind::Block { name, stmts } => StmtKind::Decl(GenericDecl {
            public: false,
            keyword: name.clone(),
            name: None,
            for_clause: None,
            clauses: Vec::new(),
            body: Some(stmts.iter().map(stmt_to_entry).collect()),
            span: e.span,
        }),
        BodyEntryKind::Nested(g) => StmtKind::Decl(g.clone()),
        BodyEntryKind::Comptime(b) => StmtKind::Comptime(b.clone()),
        BodyEntryKind::CondGroup(g) => StmtKind::CondGroup(CondGroup {
            cond: g.cond.clone(),
            contents: g.contents.iter().map(entry_to_stmt).collect(),
            span: g.span,
        }),
        BodyEntryKind::Stmt(s) => return s.clone(),
    };
    Stmt {
        attrs: e.attrs.clone(),
        kind,
        span: e.span,
    }
}

pub(crate) fn stmt_to_entry(s: &Stmt) -> BodyEntry {
    let kind = match &s.kind {
        StmtKind::Assign {
            target: Expr {
                kind: ExprKind::Path(p),
                ..
            },
            op: AssignOp::Assign,
            value,
        } if p.len() == 1 => BodyEntryKind::Field {
            key: p[0].clone(),
            value: value.clone(),
        },
        StmtKind::Expr(Expr {
            kind: ExprKind::Call { callee, args },
            ..
        }) if matches!(&callee.kind, ExprKind::Path(p) if p.len() == 1) => {
            let ExprKind::Path(p) = &callee.kind else {
                unreachable!()
            };
            BodyEntryKind::ClauseOrCall {
                name: p[0].clone(),
                args: args.clone(),
            }
        }
        StmtKind::Decl(g) => BodyEntryKind::Nested(g.clone()),
        StmtKind::Comptime(b) => BodyEntryKind::Comptime(b.clone()),
        _ => BodyEntryKind::Stmt(Stmt {
            attrs: Vec::new(),
            kind: s.kind.clone(),
            span: s.span,
        }),
    };
    BodyEntry {
        attrs: s.attrs.clone(),
        kind,
        span: s.span,
    }
}
