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
use march_ir::construct::{
    BlockCtx, BodyCtx, ClauseKind, FieldSchema, ForKind, MapTypes, NameKind,
};
use march_ir::ir::{
    DeclForm, EntryOp, IrArg, IrBlock, IrClause, IrDecl, IrEffect, IrEntry, IrLoc, IrModifier,
    IrScopeRef, IrTrigger, LayoutHint, RefExpr, Typed,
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
        if let Some(p) = parent.as_deref_mut()
            && p.info.section(kw).is_some()
        {
            self.section_decl(cx, attrs, g, p);
            return;
        }
        if g.extend {
            match self.resolve_extend_construct(kw) {
                Some(info) => {
                    self.form_decl(cx, attrs, g, info, parent);
                    return;
                }
                None => {
                    let can = self.extendable_constructs();
                    let can = if can.is_empty() {
                        "none in this game pack".to_owned()
                    } else {
                        can.iter()
                            .map(|k| format!("`{k}`"))
                            .collect::<Vec<_>>()
                            .join(", ")
                    };
                    let what = if self.resolve_construct(kw).is_some() {
                        format!("`{kw}` cannot be extended")
                    } else {
                        format!("`{kw}` cannot be extended: the game pack declares no such keyword")
                    };
                    self.push(
                        Diagnostic::error(
                            codes::NOT_EXTENDABLE,
                            format!("{what}; constructs that can: {can}"),
                            g.keyword.span,
                        )
                        .with_help(
                            "`extend <construct> <game object> { … }` changes an object of the game; \
                             `extend Type { … }` (no object name) adds variables and functions to a type",
                        ),
                    );
                    return;
                }
            }
        }
        let Some(info) = self.resolve_construct(kw) else {
            self.error(
                codes::UNKNOWN_CONSTRUCT,
                format!("unknown construct `{kw}`: the game pack declares no such keyword"),
                g.keyword.span,
            );
            return;
        };
        self.form_decl(cx, attrs, g, info, parent);
    }

    /// [`Self::nested_decl`] once the schema is known (its form decides
    /// [`IrDecl::form`]).
    fn form_decl(
        &mut self,
        cx: &mut Ctx,
        attrs: &[Attribute],
        g: &GenericDecl,
        mut info: Rc<SchemaInfo<'a>>,
        mut parent: Option<&mut BodyAcc<'a>>,
    ) {
        let kw = g.keyword.text.as_str();
        let form = info.schema.form;
        // `name object T` of a scope type or `Date`: the name is a value,
        // evaluated once; an overloaded keyword (`setup BEL` / `setup
        // State(6)`) takes the schema of the name's type.
        let mut object = None;
        if info
            .schema
            .name_object()
            .is_some_and(|t| !self.is_enum_type(t))
        {
            let Some((id, ty)) = self.object_value(cx, &info, g) else {
                return;
            };
            if form == DeclForm::Plain && self.is_overloaded(kw) {
                match self.resolve_named_construct(kw, &ty) {
                    Some(i) => info = i,
                    None => {
                        let takes: Vec<String> = self
                            .schemas
                            .named
                            .keys()
                            .filter(|(k, _)| k == kw)
                            .map(|(_, t)| t.clone())
                            .collect();
                        self.error(
                            codes::TYPE_MISMATCH,
                            format!(
                                "`{kw}` takes the name of a {}, found a {ty}",
                                takes.join(" or ")
                            ),
                            g.name.as_ref().map_or(g.keyword.span, |n| n.span()),
                        );
                        return;
                    }
                }
            }
            object = Some(id);
        }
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
            Some(DeclName::Object(_)) if object.is_some() => None,
            Some(DeclName::Object(e)) => {
                self.error(
                    codes::NOT_ALLOWED,
                    format!("`{kw}` is not named by a value; write a name: `{kw} Name …`"),
                    e.span,
                );
                return;
            }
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
            NameKind::Object(_) if object.is_some() => object.clone().unwrap_or_default(),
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
            NameKind::Ident => {
                let Some((text, nspan)) = &name else {
                    self.error(
                        codes::MISSING_FIELD,
                        format!("a `{kw}` needs a name: `{kw} Name …`"),
                        g.keyword.span,
                    );
                    return;
                };
                match self.ident_decl_id(cx, &info, parent.is_some(), text, *nspan, attrs) {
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
        let (for_scope, for_target, mut scope_ty) = self.for_clause(cx, &info, g, parent_scope);
        let mut root_ty = match parent.as_ref() {
            Some(p) => p.root_ty.clone(),
            None => scope_ty.clone(),
        };
        let mut from_ty = match &info.schema.from_field {
            Some(f) => self.scope_of_from_field(&info, g, f),
            None => parent.as_ref().and_then(|p| p.from_ty.clone()),
        };
        let object_scopes = self.object_scopes(&info, &id);
        if let Some(os) = &object_scopes {
            // `Some("")`: a scope of a type the pack does not know.
            scope_ty = os.this.clone().filter(|t| !t.is_empty());
            if parent.is_none() {
                root_ty = os.root.clone().or_else(|| scope_ty.clone());
            }
            from_ty = os.from.clone();
        }
        let mut acc = BodyAcc {
            info: info.clone(),
            decl: IrDecl {
                construct: kw.to_owned(),
                form,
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
        if parent.is_none()
            && info.schema.body == BodyCtx::Patch
            && (object.is_some() || form == DeclForm::Extend)
        {
            self.note_patch_target(&info, &acc.decl.generated_id, g);
        }
        self.note_decl_body(g.span, &info.schema.body, scope_ty.clone());
        let saved = cx.enter_scope(scope_ty, root_ty, Mode::Comptime);
        let saved_from = std::mem::replace(&mut cx.from_ty, from_ty);
        cx.push_frame();
        if let Some(os) = &object_scopes {
            self.enter_object_scopes(cx, os, g);
        }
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
        if !matches!(info.schema.body, BodyCtx::Patch | BodyCtx::Map) {
            self.fill_defaults(cx, &mut acc, g.keyword.span);
        }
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

    /// The value naming a `name object T` declaration whose `T` is a scope
    /// type or `Date` (`setup BEL`, `setup State(6)`, `at 1939.1.1`):
    /// (game id, its type: `Country`, `State`, `Date`). Reports a missing
    /// or wrong name.
    fn object_value(
        &mut self,
        cx: &mut Ctx,
        info: &SchemaInfo<'a>,
        g: &GenericDecl,
    ) -> Option<(String, String)> {
        let kw = &info.schema.keyword;
        let want = info.schema.name_object().unwrap_or_default().to_owned();
        let overloaded = self.is_overloaded(kw);
        let expr = match &g.name {
            Some(DeclName::Object(e)) => e.clone(),
            Some(DeclName::Ident(i)) => Expr {
                kind: ExprKind::Path(vec![i.clone()]),
                span: i.span,
            },
            _ => {
                let example = if want == "Date" {
                    format!("`{kw} 1936.1.1 {{ … }}`")
                } else {
                    format!("`{kw} <{want}> {{ … }}`")
                };
                self.error(
                    codes::MISSING_FIELD,
                    format!("a `{kw}` needs the {want} it is for: {example}"),
                    g.name.as_ref().map_or(g.keyword.span, |n| n.span()),
                );
                return None;
            }
        };
        let expect = match want.as_str() {
            _ if overloaded => None,
            "Date" => Some(Type::Date),
            t => Some(Type::Scope(t.to_owned())),
        };
        let saved = cx.enter_mode(Mode::Comptime);
        let v = self.expr(cx, &expr, expect.as_ref());
        cx.leave(saved);
        match (&v.kind, &v.ty) {
            (TKind::Error, _) => None,
            (TKind::Const(Value::Ident(text)), Type::Date) => Some((text.clone(), "Date".into())),
            (TKind::Const(Value::Scope(sv)), _) if sv.links.is_empty() => match &sv.base {
                ScopeBase::Literal(id) => Some((id.clone(), sv.ty.clone().unwrap_or_default())),
                _ => {
                    self.error(
                        codes::TYPE_MISMATCH,
                        format!("`{kw}` needs a game object such as `BEL` or `State(6)`"),
                        expr.span,
                    );
                    None
                }
            },
            _ => {
                self.error(
                    codes::TYPE_MISMATCH,
                    format!("`{kw}` needs a {want}, found {}", v.ty),
                    expr.span,
                );
                None
            }
        }
    }

    /// One `body: patch` declaration (a `setup`, an `extend keyword X`) per
    /// game object: a second one (in the project or a library) is E0612,
    /// naming both places.
    fn note_patch_target(&mut self, info: &SchemaInfo<'a>, id: &str, g: &GenericDecl) {
        let ty = info.schema.name_object().unwrap_or_default().to_owned();
        let key = (info.schema.keyword.clone(), ty.clone(), id.to_owned());
        let span = g.name.as_ref().map_or(g.keyword.span, |n| n.span());
        if let Some(first) = self.patch_targets.get(&key).copied() {
            let kw = match info.schema.form {
                DeclForm::Plain => info.schema.keyword.clone(),
                DeclForm::Extend => format!("extend {}", info.schema.keyword),
            };
            self.push(
                Diagnostic::error(
                    codes::DUPLICATE_PATCH,
                    format!("a second `{kw}` for {ty} {id}: one `{kw}` per {ty}"),
                    span,
                )
                .with_label(first, "the first one is here")
                .with_help(format!(
                    "both would replace the same game file; merge their entries into one `{kw}`"
                )),
            );
        } else {
            self.patch_targets.insert(key, span);
        }
    }

    /// A `section kw: T` of the parent's construct (`at 1939.1.1 { … }`):
    /// the same entries as the parent, as a child `IrDecl` whose
    /// `construct` is the section keyword and whose `generated_id` is the
    /// section's name.
    fn section_decl(
        &mut self,
        cx: &mut Ctx,
        attrs: &[Attribute],
        g: &GenericDecl,
        parent: &mut BodyAcc<'a>,
    ) {
        let _ = attrs;
        let kw = g.keyword.text.clone();
        let Some(section) = parent.info.section(&kw).cloned() else {
            return;
        };
        let name_span = g.name.as_ref().map_or(g.keyword.span, |n| n.span());
        let id = {
            let expr = match &g.name {
                Some(DeclName::Object(e)) => Some(e.clone()),
                Some(DeclName::Ident(i)) => Some(Expr {
                    kind: ExprKind::Path(vec![i.clone()]),
                    span: i.span,
                }),
                Some(DeclName::Str(s)) => Some(Expr {
                    kind: ExprKind::Str(s.clone()),
                    span: s.span,
                }),
                None => None,
            };
            let Some(expr) = expr else {
                self.error(
                    codes::MISSING_FIELD,
                    format!(
                        "`{kw}` needs a {}: `{kw} {} {{ … }}`",
                        section.ty,
                        if section.ty == Type::Date {
                            "1939.1.1"
                        } else {
                            "\"…\""
                        }
                    ),
                    name_span,
                );
                return;
            };
            let saved = cx.enter_mode(Mode::Comptime);
            let v = match (&section.ty, &expr.kind) {
                (Type::Enum(t), ExprKind::Str(s)) => {
                    let text = self.string_lit(cx, s);
                    match &text.kind {
                        TKind::Const(Value::Str(t2)) => self
                            .object_name(t, t2, expr.span)
                            .map(|game| {
                                TExpr::constant(Value::Ident(game), section.ty.clone(), expr.span)
                            })
                            .unwrap_or_else(|| TExpr::error(expr.span)),
                        _ => TExpr::error(expr.span),
                    }
                }
                _ => self.expr(cx, &expr, Some(&section.ty)),
            };
            cx.leave(saved);
            if !v.is_error() && !self.check_assignable(&v, &section.ty, expr.span) {
                return;
            }
            match &v.kind {
                TKind::Const(Value::Ident(s) | Value::Str(s)) => s.clone(),
                TKind::Const(Value::Enum { game, .. }) => game.clone(),
                _ => return,
            }
        };
        let mut acc = BodyAcc {
            info: parent.info.clone(),
            decl: IrDecl {
                construct: kw.clone(),
                form: DeclForm::Plain,
                generated_id: id,
                for_target: None,
                for_scope: None,
                fields: BTreeMap::new(),
                clauses: BTreeMap::new(),
                blocks: BTreeMap::new(),
                children: Vec::new(),
                layout: None,
                span: g.span,
            },
            loc: Vec::new(),
            scope_ty: parent.scope_ty.clone(),
            root_ty: parent.root_ty.clone(),
            from_ty: parent.from_ty.clone(),
            child_counts: HashMap::new(),
            body_effects: Vec::new(),
            body_triggers: Vec::new(),
            parent_id: Some(parent.decl.generated_id.clone()),
        };
        self.syms
            .construct_uses
            .insert(g.keyword.span, g.keyword.text.clone());
        self.note_decl_body(g.span, &parent.info.schema.body, parent.scope_ty.clone());
        cx.push_frame();
        for c in &g.clauses {
            self.clause(cx, &mut acc, &c.name.text, &c.value, c.span);
        }
        for e in g.body.iter().flatten() {
            self.body_entry(cx, e, Some(&mut acc));
        }
        cx.pop_frame();
        let BodyAcc { decl, loc, .. } = acc;
        parent.decl.children.push(decl);
        parent.loc.extend(loc);
    }

    /// `f += [..]` / `f -= [..]` (also a single item) on a `List` field of
    /// a `body: patch` construct: entries of the block named after the
    /// field.
    fn patch_stmt(&mut self, cx: &mut Ctx, acc: &mut BodyAcc<'a>, s: &Stmt) {
        let kw = acc.info.schema.keyword.clone();
        let StmtKind::Assign { target, op, value } = &s.kind else {
            self.error(
                codes::NOT_ALLOWED,
                format!("`{kw}` takes changes: `field = value`, `field += [..]`, `field -= [..]`"),
                s.span,
            );
            return;
        };
        let field = match &target.kind {
            ExprKind::Path(p) if p.len() == 1 => p[0].clone(),
            _ => {
                self.error(
                    codes::NOT_ALLOWED,
                    format!("`{kw}` takes changes of its fields: `field += [..]`"),
                    target.span,
                );
                return;
            }
        };
        let Some(fs) = acc.info.field(&field.text).cloned() else {
            if acc
                .info
                .block(&field.text)
                .is_some_and(|b| b.ctx == BlockCtx::Modifier)
            {
                self.patch_remove_modifiers(acc, &field.text, op, value, s.span);
                return;
            }
            self.error(
                codes::NOT_ALLOWED,
                format!("`{kw}` has no field `{}`", field.text),
                field.span,
            );
            return;
        };
        let eop = match op {
            AssignOp::AddAssign => EntryOp::Add,
            AssignOp::SubAssign => EntryOp::Sub,
            _ => {
                self.error(
                    codes::NOT_ALLOWED,
                    format!("`{}` takes `=`, `+=` or `-=`", field.text),
                    s.span,
                );
                return;
            }
        };
        let Type::List(item_ty) = &fs.ty else {
            self.error(
                codes::NOT_ALLOWED,
                format!(
                    "`+=` / `-=` add or remove list items; `{}` is a {}: write `{} = …`",
                    field.text, fs.ty, field.text
                ),
                s.span,
            );
            return;
        };
        let items: Vec<&Expr> = match &value.kind {
            ExprKind::List(items) => items.iter().collect(),
            _ => vec![value],
        };
        let mut entries = Vec::new();
        for item in items {
            let saved = cx.enter_mode(Mode::Comptime);
            let v = self.expr(cx, item, Some(item_ty));
            cx.leave(saved);
            if v.is_error() || !self.check_assignable(&v, item_ty, item.span) {
                continue;
            }
            if let Some(key) = self.const_arg(cx, &v, "a list item") {
                entries.push(IrEntry {
                    key,
                    op: eop,
                    value: None,
                    span: item.span,
                });
            }
        }
        match acc.decl.blocks.get_mut(&fs.name) {
            Some(IrBlock::Entries(v)) => v.extend(entries),
            _ => {
                acc.decl
                    .blocks
                    .insert(fs.name.clone(), IrBlock::Entries(entries));
            }
        }
    }

    /// `modifiers -= [a, b]` on a modifier block of a `body: patch`
    /// construct: the named modifiers are removed from the game object
    /// ([`IrModifier::Remove`] in the block).
    fn patch_remove_modifiers(
        &mut self,
        acc: &mut BodyAcc<'a>,
        block: &str,
        op: &AssignOp,
        value: &Expr,
        span: Span,
    ) {
        if *op != AssignOp::SubAssign {
            self.error(
                codes::NOT_ALLOWED,
                format!(
                    "`{block}` takes `{block} {{ name = value }}` to set modifiers and \
                     `{block} -= [name]` to remove them"
                ),
                span,
            );
            return;
        }
        let items: Vec<&Expr> = match &value.kind {
            ExprKind::List(items) => items.iter().collect(),
            _ => vec![value],
        };
        let mut removed = Vec::new();
        for item in items {
            let ExprKind::Path(p) = &item.kind else {
                self.error(
                    codes::NOT_ALLOWED,
                    "write the modifier's name: `modifiers -= [researchSpeed]`",
                    item.span,
                );
                continue;
            };
            let [name] = p.as_slice() else {
                self.error(
                    codes::NOT_ALLOWED,
                    "write the modifier's name: `modifiers -= [researchSpeed]`",
                    item.span,
                );
                continue;
            };
            if let Some(def) = self.modifier_def(&name.text, name.span) {
                removed.push(IrModifier::Remove {
                    game_name: def.game_name,
                    span: item.span,
                });
            }
        }
        match acc.decl.blocks.get_mut(block) {
            Some(IrBlock::Modifiers(v)) => v.extend(removed),
            _ => {
                acc.decl
                    .blocks
                    .insert(block.to_owned(), IrBlock::Modifiers(removed));
            }
        }
    }

    /// `key = value` (`+=`, `-=`) entries of a `map K -> V` block or body.
    pub(crate) fn map_entries(
        &mut self,
        cx: &mut Ctx,
        stmts: &[Stmt],
        map: &MapTypes,
    ) -> Vec<IrEntry> {
        let mut out = Vec::new();
        for s in stmts {
            if !self.attrs_active(cx, &s.attrs) {
                continue;
            }
            let StmtKind::Assign { target, op, value } = &s.kind else {
                self.error(
                    codes::NOT_ALLOWED,
                    format!(
                        "expected `key = value` entries (keys: {}, values: {})",
                        map.key, map.value
                    ),
                    s.span,
                );
                continue;
            };
            let eop = match op {
                AssignOp::Assign => EntryOp::Set,
                AssignOp::AddAssign => EntryOp::Add,
                AssignOp::SubAssign => EntryOp::Sub,
                _ => {
                    self.error(
                        codes::NOT_ALLOWED,
                        "map entries take `=`, `+=` or `-=`",
                        s.span,
                    );
                    continue;
                }
            };
            let saved = cx.enter_mode(Mode::Comptime);
            let key = match (&map.key, &target.kind) {
                // A free name (`neutrality_points`, a variable).
                (Type::Ident, ExprKind::Path(p)) if p.len() == 1 => {
                    TExpr::constant(Value::Ident(p[0].text.clone()), Type::Ident, target.span)
                }
                // An enum key is the enum's value even where the name is
                // also a property (`infrastructure`); one of the mod's
                // declarations where the enum takes them (`[[enum]]
                // declared`: `popularity { Monarchism = 30% }`).
                (Type::Enum(t), ExprKind::Path(p)) if p.len() == 1 => {
                    let declared = self
                        .data
                        .enums
                        .iter()
                        .any(|e| e.name == *t && e.declared.is_some());
                    match self.enum_value(t, &p[0].text) {
                        Some((v, ty)) => TExpr::constant(v, ty, target.span),
                        None if declared && self.lookup_item(cx.module, &p[0].text).is_some() => {
                            self.expr(cx, target, Some(&map.key))
                        }
                        None => self
                            .game_enum_value(t, &p[0].text, target.span)
                            .unwrap_or_else(|| self.expr(cx, target, Some(&map.key))),
                    }
                }
                _ => self.expr(cx, target, Some(&map.key)),
            };
            let v = self.expr(cx, value, Some(&map.value));
            cx.leave(saved);
            if key.is_error() || v.is_error() {
                continue;
            }
            if !self.check_assignable(&key, &map.key, target.span)
                || !self.check_assignable(&v, &map.value, value.span)
            {
                continue;
            }
            let (Some(k), Some(val)) = (
                self.const_arg(cx, &key, "a key"),
                self.const_arg(cx, &v, "a value"),
            ) else {
                continue;
            };
            out.push(IrEntry {
                key: k,
                op: eop,
                value: Some(val),
                span: s.span,
            });
        }
        out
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
        // `for Ident`: the target is a bare name, passed to the hook as it
        // is (a pack's `stats for category_light_infantry`).
        if kind == ForKind::Target(Type::Ident) {
            return match (fc.path.as_slice(), &fc.target) {
                ([name], None) => (
                    None,
                    Some(IrScopeRef::Literal(name.text.clone())),
                    parent_scope,
                ),
                _ => {
                    self.error(
                        codes::WRONG_FOR,
                        format!("`{kw}` is for one name: `{kw} for <name> {{ … }}`"),
                        fc.span,
                    );
                    (None, None, parent_scope)
                }
            };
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
                } else if matches!(acc.info.schema.body, BodyCtx::Effect | BodyCtx::Map) {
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
                    && self.resolve_construct(&name.text).is_some_and(|i| {
                        matches!(i.schema.name, NameKind::None | NameKind::TextOptional)
                    });
                if unnamed_child {
                    let g = GenericDecl {
                        public: false,
                        extend: false,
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
            BodyCtx::Patch => self.patch_stmt(cx, acc, s),
            BodyCtx::Map => {
                let Some(map) = acc.info.schema.body_map.clone() else {
                    return;
                };
                let entries = self.map_entries(cx, std::slice::from_ref(s), &map);
                match acc.decl.blocks.get_mut(BODY_BLOCK) {
                    Some(IrBlock::Entries(v)) => v.extend(entries),
                    _ => {
                        acc.decl
                            .blocks
                            .insert(BODY_BLOCK.into(), IrBlock::Entries(entries));
                    }
                }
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
                // `clause allowed: trigger in Country`: checked in that
                // scope; otherwise in the declaration's.
                let saved = match &cs.scope {
                    Some(scope) => {
                        cx.enter_scope(Some(scope.clone()), acc.root_ty.clone(), Mode::Trigger)
                    }
                    None => cx.enter_mode(Mode::Trigger),
                };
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
            BlockCtx::Map => {
                let Some(map) = acc.info.block(name).and_then(|b| b.map.clone()) else {
                    return;
                };
                let entries = self.map_entries(cx, stmts, &map);
                match acc.decl.blocks.get_mut(name) {
                    Some(IrBlock::Entries(v)) => v.extend(entries),
                    _ => {
                        acc.decl
                            .blocks
                            .insert(name.to_owned(), IrBlock::Entries(entries));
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
            extend: false,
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
