//! Generated IDs (contract 3 §4–§5) and pre-collection of declaration names
//! so declarations can be referenced before they appear (`requires (Later)`).

use crate::attrs::{find_attr, int_arg, path_arg, plain_text, string_arg};
use crate::checker::Checker;
use crate::codes;
use crate::ctx::{Ctx, Mode};
use crate::items::{Def, ItemDef, ModId, WorkKind};
use crate::schema::SchemaInfo;
use crate::value::{TExpr, TKind, Value};
use march_diagnostics::Span;
use march_ir::construct::{ForKind, NameKind};
use march_ir::types::Type;
use march_project::naming::{NameOrigin, try_generated_name};
use march_syntax::ast::{
    Attribute, BodyEntry, BodyEntryKind, DeclName, Expr, ExprKind, GenericDecl, StmtKind,
};
use std::collections::BTreeMap;

/// Where pre-collected names go.
#[derive(Clone, Copy)]
pub(crate) enum Register {
    /// Module items (top-level declarations and their nested ones).
    Module(ModId, bool),
    /// A frame of the context (siblings inside a class instance).
    Frame(usize),
}

impl<'a> Checker<'a> {
    /// The generated ID of a named declaration. Reports E0701/E0702/E0703/E0704.
    pub fn decl_id(
        &mut self,
        cx: &Ctx,
        info: &SchemaInfo<'a>,
        name: &str,
        name_span: Span,
        attrs: &[Attribute],
        decl_span: Span,
    ) -> Option<String> {
        let memo_key = (decl_span, cx.instance.join("\u{1}"), name.to_owned());
        if let Some(id) = self.id_memo.remove(&memo_key) {
            return Some(id);
        }
        let module = cx.id_module;
        let origin = self.origin(module);
        let mod_id = self.mod_id();
        let kw = info.schema.keyword.clone();
        let renamed = match find_attr(attrs, "renamedFrom") {
            Some(a) => match path_arg(a) {
                Some(p) => Some(p),
                None => {
                    self.error(
                        codes::BAD_ID_ATTR,
                        "`@renamedFrom` takes the old name: `@renamedFrom(OldName)`",
                        a.span,
                    );
                    None
                }
            },
            None => None,
        };
        let mut parts = cx.instance.clone();
        parts.push(name.to_owned());
        let pin = find_attr(attrs, "id");
        let id = match info.schema.name {
            NameKind::IdPrefixed => {
                match pin {
                    Some(a) => match string_arg(a) {
                        Some(s) => s,
                        None => {
                            self.error(
                                codes::BAD_ID_ATTR,
                                format!("`@id` on a `{kw}` takes the exact name as a string: `@id(\"x\")`"),
                                a.span,
                            );
                            return None;
                        }
                    },
                    None => {
                        let mut parts = parts;
                        if let Some(old) = &renamed {
                            *parts.last_mut().unwrap() = old.last().cloned().unwrap_or_default();
                        }
                        let parts: Vec<&str> = parts.iter().map(String::as_str).collect();
                        match try_generated_name(mod_id, &origin, &parts) {
                            Ok(n) => n,
                            Err(e) => {
                                self.push(e.to_diagnostic(name_span));
                                return None;
                            }
                        }
                    }
                }
            }
            NameKind::IdNumeric => {
                let refs: Vec<&str> = parts.iter().map(String::as_str).collect();
                let seg = match try_generated_name(mod_id, &NameOrigin::Own, &refs) {
                    Ok(n) => n[mod_id.len() + 2..].to_owned(),
                    Err(e) => {
                        self.push(e.to_diagnostic(name_span));
                        return None;
                    }
                };
                let path = self.modules[module].path.clone();
                let key = format!("{path}::{seg}");
                if let Some(old) = &renamed
                    && self.ids.get(&key).is_none()
                {
                    let old_key = match old.len() {
                        0 => String::new(),
                        1 => format!("{path}::{}", old[0]),
                        n => format!("{}::{}", old[..n - 1].join("."), old[n - 1]),
                    };
                    self.ids.rename(&old_key, &key);
                }
                if let Some(a) = pin {
                    match int_arg(a).and_then(|i| u32::try_from(i).ok()) {
                        Some(n) => {
                            if let Err(e) = self.ids.pin(&key, n) {
                                self.push(e.to_diagnostic(a.span));
                            }
                        }
                        None => {
                            self.error(
                                codes::BAD_ID_ATTR,
                                format!("`@id` on a `{kw}` takes a number: `@id(12)`"),
                                a.span,
                            );
                        }
                    }
                }
                self.used_id_keys.insert(key.clone());
                let n = self.ids.assign(&key);
                format!("{mod_id}.{n}")
            }
            _ => return None,
        };
        if let Err(d) = self.decl_names.insert(id.clone(), name_span) {
            self.push(d);
        }
        Some(id)
    }

    /// The generated ID of a `name ident` declaration: the identifier, or
    /// for a construct that `adds object T numbered` the number it got
    /// (`crate::numbered`). Numbered declarations are top-level only and
    /// take no `@id` (their numbers follow the mod's list, without gaps).
    pub fn ident_decl_id(
        &mut self,
        cx: &Ctx,
        info: &SchemaInfo<'a>,
        nested: bool,
        name: &str,
        name_span: Span,
        attrs: &[Attribute],
    ) -> Option<String> {
        let kw = &info.schema.keyword;
        let Some(kind) = &info.adds_numbered else {
            return Some(name.to_owned());
        };
        if let Some(a) = find_attr(attrs, "id") {
            self.error(
                codes::BAD_ID_ATTR,
                format!(
                    "`@id` is not allowed on a `{kw}`: its {kind} number follows the mod's list in `march.ids.toml` so the numbers have no gaps"
                ),
                a.span,
            );
        }
        let key = format!("{}::{name}", self.modules[cx.id_module].path);
        let found = self
            .numbered
            .iter()
            .find(|o| o.key == key && !nested && cx.instance.is_empty())
            .map(|o| (o.number, o.degraded));
        let Some((number, degraded)) = found else {
            self.error(
                codes::CONSTRUCT_PLACEMENT,
                format!("a `{kw}` must be a top-level declaration: it adds a {kind} to the game"),
                name_span,
            );
            return None;
        };
        if degraded {
            self.warn(
                codes::UNCHECKED_OBJECT,
                format!(
                    "{kind} `{name}` gets no number: no game data (game not installed?); a build needs the game's {kind}s to number it after them"
                ),
                name_span,
            );
        }
        let id = number.to_string();
        if let Err(d) = self.decl_names.insert(id.clone(), name_span) {
            self.push(d);
        }
        Some(id)
    }

    /// Phase 3: IDs and names of top-level declarations (and their nested
    /// ones), in source order.
    pub fn collect_decl_names(&mut self) {
        let work = std::mem::take(&mut self.work);
        for w in &work {
            let WorkKind::Decl(g) = &w.kind else {
                continue;
            };
            if !self.conds_active(&w.conds) {
                continue;
            }
            let public = self.decl_public(w.module, g);
            let mut cx = Ctx::new(w.module, Mode::Comptime);
            self.precollect(&mut cx, w.attrs, g, Register::Module(w.module, public));
        }
        self.work = work;
    }

    fn decl_public(&self, module: ModId, g: &GenericDecl) -> bool {
        self.input
            .files
            .iter()
            .chain(&self.input.pack_lib)
            .filter(|f| f.module == self.modules[module].path)
            .flat_map(|f| &f.ast.items)
            .any(|i| i.public && matches!(&i.kind, march_syntax::ast::ItemKind::Declaration(d) if std::ptr::eq(d, g)))
    }

    /// Computes IDs of `g` and the declarations nested in it, and registers
    /// the names of those that define a reference kind.
    pub fn precollect(
        &mut self,
        cx: &mut Ctx,
        attrs: &[Attribute],
        g: &GenericDecl,
        reg: Register,
    ) {
        if !self.attrs_active(cx, attrs) {
            return;
        }
        let Some(info) = self.resolve_decl_construct(g) else {
            return;
        };
        // `pub focus X` inside a tree: public even when the tree is not.
        let reg = match reg {
            Register::Module(m, public) => Register::Module(m, public || g.public),
            other => other,
        };
        let mut own = None;
        if matches!(info.schema.name, NameKind::IdNumeric | NameKind::IdPrefixed) {
            let name = match &g.name {
                Some(DeclName::Ident(i)) => Some((i.text.clone(), i.span)),
                Some(DeclName::Str(s)) => plain_text(s).map(|t| (t, s.span)),
                Some(DeclName::Object(_)) | None => None,
            };
            if let Some((text, nspan)) = name
                && let Some(id) = self.decl_id(cx, &info, &text, nspan, attrs, g.span)
            {
                let key = (g.span, cx.instance.join("\u{1}"), text.clone());
                self.id_memo.insert(key, id.clone());
                own = Some(id.clone());
                if let Some(kind) = info.schema.defines.clone() {
                    let attrs = self.ref_attrs(cx, &info, g);
                    let value = TExpr::constant(
                        Value::Ref {
                            kind: kind.clone(),
                            id,
                            attrs,
                        },
                        Type::Ref(kind),
                        nspan,
                    );
                    self.register(cx, reg, &text, value, nspan);
                }
            }
        }
        if let Some(body) = &g.body {
            let pushed = own.map(|id| self.parents.push(id)).is_some();
            for e in body {
                self.precollect_entry(cx, e, reg);
            }
            if pushed {
                self.parents.pop();
            }
        }
    }

    /// What a reference to `g` knows about it (`Value::Ref::attrs`): its
    /// `for` scope type, its `Bool` fields and its parent's generated ID. Read before the declaration
    /// is checked, so diagnostics of this look-ahead are dropped (the check
    /// reports them).
    fn ref_attrs(
        &mut self,
        cx: &mut Ctx,
        info: &SchemaInfo<'a>,
        g: &GenericDecl,
    ) -> BTreeMap<String, String> {
        let diags = self.diags.len();
        let warned = self.degraded_warned.clone();
        let saved = cx.enter_mode(Mode::Comptime);
        let mut attrs = BTreeMap::new();
        let scope_of = |v: &TExpr| match &v.kind {
            TKind::Const(Value::Scope(sv)) => sv.ty.clone(),
            _ => None,
        };
        let scope = match (&g.for_clause, &info.schema.for_kind) {
            (Some(fc), _) => {
                let path: Vec<&str> = fc.path.iter().map(|i| i.text.as_str()).collect();
                if path.len() == 1 && self.is_scope_type(path[0]) {
                    Some(path[0].to_owned())
                } else if let Some(t) = fc.target.as_ref().filter(|_| path.is_empty()) {
                    let v = self.expr(cx, t, None);
                    scope_of(&v)
                } else if !path.is_empty() {
                    let e = Expr {
                        kind: ExprKind::Path(fc.path.clone()),
                        span: fc.span,
                    };
                    let v = self.expr(cx, &e, None);
                    scope_of(&v)
                } else {
                    None
                }
            }
            (None, ForKind::Target(Type::Scope(t))) => Some(t.clone()),
            _ => None,
        };
        if let Some(s) = scope {
            attrs.insert("scope".to_owned(), s);
        }
        if let Some(p) = self.parents.last() {
            attrs.insert("parent".to_owned(), p.clone());
        }
        for f in info.schema.fields.iter().filter(|f| f.ty == Type::Bool) {
            let given = g.body.iter().flatten().find_map(|e| match &e.kind {
                BodyEntryKind::Field { key, value } if key.text == f.name => Some(value),
                _ => None,
            });
            let b = match given {
                Some(e) => match self.expr(cx, e, Some(&Type::Bool)).kind {
                    TKind::Const(Value::Bool(b)) => Some(b),
                    _ => None,
                },
                None => match f.default.as_deref() {
                    Some("true") => Some(true),
                    Some("false") => Some(false),
                    _ => None,
                },
            };
            if let Some(b) = b {
                attrs.insert(f.name.clone(), if b { "yes" } else { "no" }.to_owned());
            }
        }
        // Enum fields by MARCH name (`kind = countryLeader`), for enums that
        // take declarations (`[[enum]] declared`).
        for f in &info.schema.fields {
            let Type::Enum(_) = &f.ty else {
                continue;
            };
            let given = g.body.iter().flatten().find_map(|e| match &e.kind {
                BodyEntryKind::Field { key, value } if key.text == f.name => Some(value),
                _ => None,
            });
            let value = match given {
                Some(e) => match self.expr(cx, e, Some(&f.ty)).kind {
                    TKind::Const(Value::Enum { march, .. }) => Some(march),
                    _ => None,
                },
                None => f.default.clone(),
            };
            if let Some(v) = value {
                attrs.insert(f.name.clone(), v);
            }
        }
        cx.leave(saved);
        self.diags.truncate(diags);
        self.degraded_warned = warned;
        attrs
    }

    pub fn precollect_entry(&mut self, cx: &mut Ctx, e: &BodyEntry, reg: Register) {
        if !self.attrs_active(cx, &e.attrs) {
            return;
        }
        match &e.kind {
            BodyEntryKind::Nested(g) => self.precollect(cx, &e.attrs, g, reg),
            BodyEntryKind::Stmt(s) => {
                if let StmtKind::Decl(g) = &s.kind {
                    self.precollect(cx, &s.attrs, g, reg);
                }
            }
            BodyEntryKind::CondGroup(g) if self.group_active(cx, &g.cond) => {
                for c in &g.contents {
                    self.precollect_entry(cx, c, reg);
                }
            }
            _ => {}
        }
    }

    fn register(&mut self, cx: &mut Ctx, reg: Register, name: &str, value: TExpr, span: Span) {
        match reg {
            Register::Module(m, public) => {
                let id = self.items.len();
                let existing = self.modules[m].items.get(name).cloned().unwrap_or_default();
                if let Some(&first) = existing.first() {
                    let d = march_diagnostics::Diagnostic::error(
                        codes::DUPLICATE,
                        format!("`{name}` is defined twice in this module"),
                        span,
                    )
                    .with_label(self.items[first].span, "first defined here");
                    self.push(d);
                    return;
                }
                self.modules[m]
                    .items
                    .entry(name.to_owned())
                    .or_default()
                    .push(id);
                self.items.push(ItemDef {
                    name: name.to_owned(),
                    module: m,
                    public,
                    conds: Vec::new(),
                    def: Def::Value(value),
                    span,
                    deprecated: None,
                });
            }
            Register::Frame(i) => {
                cx.frames[i].insert(
                    name.to_owned(),
                    crate::ctx::Local {
                        value,
                        mutable: false,
                        def: Some(span),
                    },
                );
            }
        }
    }
}
