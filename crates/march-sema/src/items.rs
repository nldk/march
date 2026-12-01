//! Modules, the item table, imports, `@if` conditions and constants.

use crate::attrs::{attr_conds, deprecated_message, find_attr, string_arg};
use crate::checker::{Checker, Conds};
use crate::codes;
use crate::ctx::{Ctx, Mode};
use crate::value::{TExpr, TKind, Value};
use march_codegen::EmitHint;
use march_diagnostics::{Diagnostic, Span};
use march_ir::types::Type;
use march_project::naming::{NameOrigin, try_generated_name};
use march_syntax::ast::{
    Attribute, ClassDecl, ConstDecl, Expr, ExtendDecl, ExtendEntry, ExternDecl, FunctionDecl,
    GenericDecl, Item, ItemKind, RawBlock, StaticAssert,
};
use std::collections::HashMap;

pub(crate) type ModId = usize;
pub(crate) type ItemId = usize;
pub(crate) type FnId = usize;

pub(crate) struct Module {
    pub path: String,
    pub origin: NameOrigin,
    /// A game pack `lib/` module: its items are visible everywhere.
    pub is_pack: bool,
    pub items: HashMap<String, Vec<ItemId>>,
    pub imports: HashMap<String, Imported>,
}

#[derive(Debug, Clone)]
pub(crate) enum Imported {
    Module(ModId),
    Items(Vec<ItemId>),
}

/// A condition guarding an item: `@if(expr)` / `@if(expr) { … }` or `@debugOnly`.
#[derive(Debug, Clone, Copy)]
pub(crate) enum CondRef<'a> {
    Expr(&'a Expr, ModId),
    Debug,
}

pub(crate) enum Def<'a> {
    Const(&'a ConstDecl),
    Fn(FnId),
    Class(&'a ClassDecl),
    Extern(&'a ExternDecl),
    /// A named declaration (its `Ref`).
    Value(TExpr),
}

pub(crate) struct ItemDef<'a> {
    pub name: String,
    pub module: ModId,
    pub public: bool,
    pub conds: Conds<'a>,
    pub def: Def<'a>,
    pub span: Span,
    pub deprecated: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Owner {
    Free,
    /// `extend Type { … }` method.
    Extend(String),
    /// Method of a class (item id of the class).
    Class(ItemId),
}

pub(crate) struct Func<'a> {
    pub name: String,
    pub decl: &'a FunctionDecl,
    pub attrs: &'a [Attribute],
    pub module: ModId,
    pub owner: Owner,
    pub conds: Conds<'a>,
    /// Generated name of the first specialisation.
    pub base: String,
    pub hint: EmitHint,
    pub deprecated: Option<String>,
    pub recursive: bool,
    pub public: bool,
}

pub(crate) struct ExtVar<'a> {
    pub name: String,
    pub scope: String,
    pub ty: Type,
    pub game: String,
    pub default: Option<&'a Expr>,
    pub module: ModId,
    pub public: bool,
    pub conds: Conds<'a>,
    pub span: Span,
}

pub(crate) struct Work<'a> {
    pub module: ModId,
    pub conds: Conds<'a>,
    pub attrs: &'a [Attribute],
    pub kind: WorkKind<'a>,
    pub span: Span,
}

pub(crate) enum WorkKind<'a> {
    Decl(&'a GenericDecl),
    Comptime(&'a march_syntax::ast::Block),
    Assert(&'a StaticAssert),
    Raw(&'a RawBlock),
    Const(ItemId),
}

pub(crate) enum ConstState {
    Evaluating,
    Done(TExpr),
}

pub(crate) struct PendingExtend<'a> {
    pub module: ModId,
    pub decl: &'a ExtendDecl,
    pub conds: Conds<'a>,
    pub public: bool,
}

/// `event` → `Event`: extern kinds name reference kinds.
pub(crate) fn ref_kind(kind: &str) -> String {
    let mut c = kind.chars();
    match c.next() {
        Some(f) => f.to_uppercase().chain(c).collect(),
        None => String::new(),
    }
}

impl<'a> Checker<'a> {
    pub fn collect_modules(&mut self) {
        let input = self.input;
        let mut files: Vec<_> = input.files.iter().collect();
        files.sort_by(|a, b| a.module.cmp(&b.module));
        let all = input
            .pack_lib
            .iter()
            .map(|f| (f, true))
            .chain(files.into_iter().map(|f| (f, false)));
        let mut pending = Vec::new();
        let mut imports = Vec::new();
        for (file, is_pack) in all {
            let m = self.modules.len();
            self.modules.push(Module {
                path: file.module.clone(),
                origin: file.origin.clone(),
                is_pack,
                items: HashMap::new(),
                imports: HashMap::new(),
            });
            self.collect_items(m, &file.ast.items, Vec::new(), &mut pending, &mut imports);
        }
        self.pending_imports = imports;
        self.pending_extends = pending;
    }

    fn add_item(&mut self, def: ItemDef<'a>) -> ItemId {
        let id = self.items.len();
        self.modules[def.module]
            .items
            .entry(def.name.clone())
            .or_default()
            .push(id);
        self.items.push(def);
        id
    }

    fn collect_items(
        &mut self,
        m: ModId,
        items: &'a [Item],
        conds: Conds<'a>,
        pending: &mut Vec<PendingExtend<'a>>,
        imports: &mut Vec<PendingImport<'a>>,
    ) {
        for item in items {
            let mut conds = conds.clone();
            conds.extend(attr_conds(&item.attrs, m));
            if !matches!(item.kind, ItemKind::Raw(_))
                && let Some(a) = find_attr(&item.attrs, "file")
            {
                self.error(
                    codes::ATTR_PLACEMENT,
                    "`@file` is only valid on top-level `paradox { }` blocks",
                    a.span,
                );
            }
            let deprecated = deprecated_message(&item.attrs);
            match &item.kind {
                ItemKind::Import(imp) => imports.push(PendingImport {
                    module: m,
                    import: imp,
                    span: item.span,
                }),
                ItemKind::Const(c) => {
                    let id = self.add_item(ItemDef {
                        name: c.name.text.clone(),
                        module: m,
                        public: item.public,
                        conds: conds.clone(),
                        def: Def::Const(c),
                        span: c.name.span,
                        deprecated,
                    });
                    self.work.push(Work {
                        module: m,
                        conds,
                        attrs: &item.attrs,
                        kind: WorkKind::Const(id),
                        span: item.span,
                    });
                }
                ItemKind::Function(f) => {
                    let fid =
                        self.add_fn(m, f, Owner::Free, &item.attrs, conds.clone(), item.public);
                    self.add_item(ItemDef {
                        name: f.name.text.clone(),
                        module: m,
                        public: item.public,
                        conds,
                        def: Def::Fn(fid),
                        span: f.name.span,
                        deprecated,
                    });
                }
                ItemKind::Class(c) => {
                    let id = self.add_item(ItemDef {
                        name: c.name.text.clone(),
                        module: m,
                        public: item.public,
                        conds: conds.clone(),
                        def: Def::Class(c),
                        span: c.name.span,
                        deprecated,
                    });
                    for e in &c.entries {
                        if let march_syntax::ast::ClassEntry::Function { attrs, decl, .. } = e {
                            self.add_fn(m, decl, Owner::Class(id), attrs, conds.clone(), true);
                        }
                    }
                }
                ItemKind::Extend(e) => pending.push(PendingExtend {
                    module: m,
                    decl: e,
                    conds,
                    public: item.public,
                }),
                ItemKind::Construct(c) => {
                    if !self.modules[m].is_pack {
                        self.error(
                            codes::CONSTRUCT_OUTSIDE_PACK,
                            format!(
                                "construct `{}` declared outside a game pack: only game packs may declare constructs",
                                c.keyword.text
                            ),
                            c.keyword.span,
                        );
                    }
                }
                ItemKind::Extern(x) => {
                    self.ref_kinds.insert(ref_kind(&x.kind.text));
                    self.add_item(ItemDef {
                        name: x.name.text.clone(),
                        module: m,
                        public: item.public,
                        conds,
                        def: Def::Extern(x),
                        span: x.name.span,
                        deprecated,
                    });
                }
                ItemKind::Comptime(b) => self.work.push(Work {
                    module: m,
                    conds,
                    attrs: &item.attrs,
                    kind: WorkKind::Comptime(b),
                    span: item.span,
                }),
                ItemKind::StaticAssert(sa) => self.work.push(Work {
                    module: m,
                    conds,
                    attrs: &item.attrs,
                    kind: WorkKind::Assert(sa),
                    span: item.span,
                }),
                ItemKind::Declaration(g) => self.work.push(Work {
                    module: m,
                    conds,
                    attrs: &item.attrs,
                    kind: WorkKind::Decl(g),
                    span: item.span,
                }),
                ItemKind::Raw(r) => self.work.push(Work {
                    module: m,
                    conds,
                    attrs: &item.attrs,
                    kind: WorkKind::Raw(r),
                    span: item.span,
                }),
                ItemKind::CondGroup(g) => {
                    let mut inner = conds;
                    inner.push(CondRef::Expr(&g.cond, m));
                    self.collect_items(m, &g.contents, inner, pending, imports);
                }
                ItemKind::DocComment(_) => {}
            }
        }
    }

    pub fn add_fn(
        &mut self,
        m: ModId,
        f: &'a FunctionDecl,
        owner: Owner,
        attrs: &'a [Attribute],
        conds: Conds<'a>,
        public: bool,
    ) -> FnId {
        let hint = if find_attr(attrs, "inline").is_some() {
            EmitHint::Inline
        } else if find_attr(attrs, "scriptedEffect").is_some() {
            EmitHint::Scripted
        } else {
            EmitHint::Auto
        };
        let base = match find_attr(attrs, "id").and_then(string_arg) {
            Some(pinned) => pinned,
            None => {
                let name = find_attr(attrs, "renamedFrom")
                    .and_then(crate::attrs::path_arg)
                    .map(|p| p.last().cloned().unwrap_or_default())
                    .unwrap_or_else(|| f.name.text.clone());
                let mut parts = match &owner {
                    Owner::Free => vec![],
                    Owner::Extend(t) => vec![t.clone()],
                    Owner::Class(c) => vec![self.items[*c].name.clone()],
                };
                parts.push(name);
                let parts: Vec<&str> = parts.iter().map(String::as_str).collect();
                match try_generated_name(self.mod_id(), &self.modules[m].origin, &parts) {
                    Ok(n) => n,
                    Err(e) => {
                        self.push(e.to_diagnostic(f.name.span));
                        format!("{}__invalid", self.mod_id())
                    }
                }
            }
        };
        let id = self.fns.len();
        self.fns.push(Func {
            name: f.name.text.clone(),
            decl: f,
            attrs,
            module: m,
            owner,
            conds,
            base,
            hint,
            deprecated: deprecated_message(attrs),
            recursive: false,
            public,
        });
        id
    }

    pub fn resolve_imports(&mut self) {
        let pending = std::mem::take(&mut self.pending_imports);
        for p in pending {
            let path: Vec<&str> = p.import.path.iter().map(|i| i.text.as_str()).collect();
            let full = path.join(".");
            let span = p.span;
            // W0201: a project module shadows a library of the same name.
            if self.input.libraries.iter().any(|l| l == path[0]) {
                let shadow = self.modules.iter().any(|md| {
                    md.origin == NameOrigin::Own
                        && (md.path == path[0] || md.path.starts_with(&format!("{}.", path[0])))
                });
                if shadow {
                    self.warn(
                        codes::SHADOWED_LIBRARY,
                        format!(
                            "project module `{}` shadows the library `{}`",
                            path[0], path[0]
                        ),
                        span,
                    );
                }
            }
            let target = self.find_module(&full, true);
            match (&p.import.names, target) {
                (Some(names), Some(tm)) => {
                    for n in names {
                        self.import_name(p.module, tm, n);
                    }
                }
                (None, Some(tm)) => {
                    let alias = path.last().unwrap().to_string();
                    let last = p.import.path.last().unwrap();
                    self.import_sites.push((p.module, alias.clone(), last.span));
                    self.modules[p.module]
                        .imports
                        .insert(alias, Imported::Module(tm));
                }
                (None, None) if path.len() > 1 => {
                    // `import a.b.Item`: last segment is an item of module `a.b`.
                    let parent = path[..path.len() - 1].join(".");
                    match self.find_module(&parent, true) {
                        Some(tm) => {
                            let last = p.import.path.last().unwrap();
                            self.import_name(p.module, tm, last);
                        }
                        None => self.error(
                            codes::UNKNOWN_NAME,
                            format!("unknown module `{full}`"),
                            span,
                        ),
                    }
                }
                _ => self.error(
                    codes::UNKNOWN_NAME,
                    format!("unknown module `{full}`"),
                    span,
                ),
            }
        }
    }

    /// `import m.{name}`: an item of `m` right away; a name `m` does not
    /// have yet may be a declaration (named in `collect_decl_names`), so it
    /// is looked up again by [`Checker::resolve_deferred_imports`].
    fn import_name(&mut self, module: ModId, target: ModId, name: &'a march_syntax::ast::Ident) {
        self.import_sites
            .push((module, name.text.clone(), name.span));
        if self.modules[target].items.contains_key(&name.text) {
            if let Some(ids) = self.importable(target, &name.text, name.span) {
                self.modules[module]
                    .imports
                    .insert(name.text.clone(), Imported::Items(ids));
            }
        } else {
            self.deferred_imports.push((module, target, name));
        }
    }

    /// Imports by name of declarations (events, focuses, …), once their
    /// names are collected. Unknown names are E0201 here.
    pub fn resolve_deferred_imports(&mut self) {
        for (module, target, name) in std::mem::take(&mut self.deferred_imports) {
            if let Some(ids) = self.importable(target, &name.text, name.span) {
                self.modules[module]
                    .imports
                    .insert(name.text.clone(), Imported::Items(ids));
            }
        }
    }

    /// E0202: `name` is private to `module`.
    pub fn private_error(&mut self, name: &str, module: ModId, span: Span) {
        let path = self.modules[module].path.clone();
        self.error(
            codes::PRIVATE_ITEM,
            format!("`{name}` is private to module `{path}`; mark it `pub`"),
            span,
        );
    }

    /// Project modules win over library modules of the same path.
    fn find_module(&self, path: &str, prefer_own: bool) -> Option<ModId> {
        let mut found = None;
        for (i, m) in self.modules.iter().enumerate() {
            if m.path == path {
                if !prefer_own || m.origin == NameOrigin::Own {
                    return Some(i);
                }
                found.get_or_insert(i);
            }
        }
        found
    }

    fn importable(&mut self, module: ModId, name: &str, span: Span) -> Option<Vec<ItemId>> {
        let Some(ids) = self.modules[module].items.get(name).cloned() else {
            self.error(
                codes::UNKNOWN_NAME,
                format!(
                    "module `{}` has no item `{name}`",
                    self.modules[module].path
                ),
                span,
            );
            return None;
        };
        let public: Vec<ItemId> = ids.into_iter().filter(|i| self.items[*i].public).collect();
        if public.is_empty() {
            self.private_error(name, module, span);
            return None;
        }
        self.note_item_ref(public[0], span);
        Some(public)
    }

    pub fn check_duplicates(&mut self) {
        for m in 0..self.modules.len() {
            let mut names: Vec<(String, Vec<ItemId>)> = self.modules[m]
                .items
                .iter()
                .filter(|(_, v)| v.len() > 1)
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect();
            names.sort();
            for (name, ids) in names {
                let active: Vec<ItemId> = ids
                    .into_iter()
                    .filter(|i| {
                        let conds = self.items[*i].conds.clone();
                        self.conds_active(&conds)
                    })
                    .collect();
                for dup in active.iter().skip(1) {
                    let first = self.items[active[0]].span;
                    let d = Diagnostic::error(
                        codes::DUPLICATE,
                        format!("`{name}` is defined twice in this module"),
                        self.items[*dup].span,
                    )
                    .with_label(first, "first defined here");
                    self.push(d);
                }
            }
        }
    }

    pub fn collect_extend_vars(&mut self) {
        let pending = std::mem::take(&mut self.pending_extends);
        for p in pending.iter() {
            let Some(scope) = self.scope_type_name(&p.decl.ty) else {
                continue;
            };
            for e in &p.decl.entries {
                match e {
                    ExtendEntry::Var {
                        attrs,
                        public,
                        name,
                        ty,
                        default,
                        span,
                    } => {
                        let mut conds = p.conds.clone();
                        conds.extend(attr_conds(attrs, p.module));
                        let Some(vty) = self.resolve_type(p.module, ty) else {
                            continue;
                        };
                        let game = match find_attr(attrs, "id").and_then(string_arg) {
                            Some(s) => s,
                            None => match try_generated_name(
                                self.mod_id(),
                                &self.modules[p.module].origin,
                                &[&name.text],
                            ) {
                                Ok(n) => n,
                                Err(e) => {
                                    self.push(e.to_diagnostic(name.span));
                                    continue;
                                }
                            },
                        };
                        self.ext_vars.push(ExtVar {
                            name: name.text.clone(),
                            scope: scope.clone(),
                            ty: vty,
                            game,
                            default: default.as_ref(),
                            module: p.module,
                            public: p.public || *public,
                            conds,
                            span: *span,
                        });
                    }
                    ExtendEntry::Function {
                        attrs,
                        public,
                        decl,
                        ..
                    } => {
                        let mut conds = p.conds.clone();
                        conds.extend(attr_conds(attrs, p.module));
                        self.add_fn(
                            p.module,
                            decl,
                            Owner::Extend(scope.clone()),
                            attrs,
                            conds,
                            p.public || *public,
                        );
                    }
                }
            }
        }
        // Defaults and output entries.
        for i in 0..self.ext_vars.len() {
            let conds = self.ext_vars[i].conds.clone();
            if !self.conds_active(&conds) {
                continue;
            }
            let (game, span, module) = {
                let v = &self.ext_vars[i];
                (v.game.clone(), v.span, v.module)
            };
            if let Err(d) = self.var_names.insert(game.clone(), span) {
                self.push(d);
                continue;
            }
            let ty = self.ext_vars[i].ty.clone();
            let default = match self.ext_vars[i].default {
                Some(e) => {
                    let mut cx = Ctx::new(module, Mode::Comptime);
                    let v = self.expr(&mut cx, e, Some(&ty));
                    self.check_assignable(&v, &ty, e.span);
                    self.const_arg(&mut cx, &v, "a variable's default value")
                }
                None => None,
            }
            .unwrap_or_else(|| {
                march_ir::ir::IrArg::Const(match ty {
                    Type::Bool => march_pdx::PdxValue::Ident("no".into()),
                    Type::Fixed(_) => march_pdx::PdxValue::Fixed(march_pdx::Fixed(0)),
                    _ => march_pdx::PdxValue::Int(0),
                })
            });
            let zero = matches!(
                &default,
                march_ir::ir::IrArg::Const(
                    march_pdx::PdxValue::Int(0) | march_pdx::PdxValue::Fixed(march_pdx::Fixed(0))
                )
            ) || matches!(&default, march_ir::ir::IrArg::Const(march_pdx::PdxValue::Ident(s)) if s == "no");
            let scope = self.ext_vars[i].scope.clone();
            if !zero && let Some(e) = self.ext_vars[i].default {
                let startup = self.pack.startup_effects(&self.input.mod_id).is_some();
                let every = self
                    .data
                    .scopes
                    .iter()
                    .any(|s| s.name == scope && s.every_effect.is_some());
                if !(startup && every) {
                    let why = if startup {
                        format!("the game pack has no effect that reaches every {scope}")
                    } else {
                        "the game pack cannot run effects when a game starts".to_owned()
                    };
                    self.push(
                        Diagnostic::error(
                            codes::VAR_DEFAULT,
                            format!(
                                "a {scope} variable's default must be zero (or `false`): the \
                                 game starts every variable at 0, and {why} to set another value"
                            ),
                            e.span,
                        )
                        .with_help("set the starting value in an effect instead"),
                    );
                }
            }
            self.out_vars.push(march_ir::ir::IrVar {
                name: game,
                scope,
                ty,
                default,
                span,
            });
        }
    }

    // ---- lookup -------------------------------------------------------------

    /// First active item `name` visible in `module`: own items, imports, then
    /// the game pack's `lib/` items.
    pub fn lookup_item(&mut self, module: ModId, name: &str) -> Option<ItemId> {
        let mut candidates: Vec<ItemId> = Vec::new();
        if let Some(ids) = self.modules[module].items.get(name) {
            candidates.extend(ids);
        }
        if let Some(Imported::Items(ids)) = self.modules[module].imports.get(name) {
            candidates.extend(ids);
            self.used_imports
                .borrow_mut()
                .insert((module, name.to_owned()));
        }
        for (i, m) in self.modules.iter().enumerate() {
            if m.is_pack
                && i != module
                && let Some(ids) = m.items.get(name)
            {
                candidates.extend(ids);
            }
        }
        candidates.into_iter().find(|i| {
            let conds = self.items[*i].conds.clone();
            self.conds_active(&conds)
        })
    }

    pub fn lookup_module_alias(&self, module: ModId, name: &str) -> Option<ModId> {
        match self.modules[module].imports.get(name) {
            Some(Imported::Module(m)) => {
                self.used_imports
                    .borrow_mut()
                    .insert((module, name.to_owned()));
                Some(*m)
            }
            _ => None,
        }
    }

    /// W0202 for imports of the project's own modules nothing looks up;
    /// W0203 for an imported name the module also defines (its own wins).
    pub fn lint_imports(&mut self) {
        let sites = std::mem::take(&mut self.import_sites);
        for (module, name, span) in &sites {
            if self.modules[*module].origin != NameOrigin::Own {
                continue;
            }
            let own = self.modules[*module]
                .items
                .get(name)
                .cloned()
                .unwrap_or_default();
            if let (Some(&local), Some(Imported::Items(ids))) =
                (own.first(), self.modules[*module].imports.get(name))
            {
                let from = ids
                    .first()
                    .map(|i| self.modules[self.items[*i].module].path.clone())
                    .unwrap_or_default();
                let d = Diagnostic::warning(
                    codes::SHADOWED_IMPORT,
                    format!(
                        "`{name}` is defined here and imported from module `{from}`; this module uses its own"
                    ),
                    self.items[local].span,
                )
                .with_label(*span, "imported here")
                .with_help("rename one of them, or remove the import");
                self.push(d);
                continue;
            }
            if !self
                .used_imports
                .borrow()
                .contains(&(*module, name.clone()))
            {
                self.push(
                    Diagnostic::warning(
                        codes::UNUSED_IMPORT,
                        format!("unused import `{name}`"),
                        *span,
                    )
                    .with_help("remove it"),
                );
            }
        }
        self.import_sites = sites;
    }

    /// Item `name` of another module, which must be public.
    pub fn lookup_in_module(&mut self, target: ModId, name: &str, span: Span) -> Option<ItemId> {
        let ids = self.modules[target]
            .items
            .get(name)
            .cloned()
            .unwrap_or_default();
        let active: Vec<ItemId> = ids
            .into_iter()
            .filter(|i| {
                let conds = self.items[*i].conds.clone();
                self.conds_active(&conds)
            })
            .collect();
        if active.is_empty() {
            self.error(
                codes::UNKNOWN_NAME,
                format!(
                    "module `{}` has no item `{name}`",
                    self.modules[target].path
                ),
                span,
            );
            return None;
        }
        match active.iter().find(|i| self.items[**i].public) {
            Some(i) => Some(*i),
            None => {
                self.private_error(name, target, span);
                None
            }
        }
    }

    /// The value of an item used as an expression.
    pub fn item_value(&mut self, id: ItemId, span: Span) -> TExpr {
        self.note_item_ref(id, span);
        if let Some(msg) = self.items[id].deprecated.clone() {
            self.deprecated_use(&self.items[id].name.clone(), &msg, span);
        }
        match &self.items[id].def {
            Def::Const(_) => self.const_value(id).with_span(span),
            Def::Value(v) => v.clone().with_span(span),
            Def::Extern(x) => {
                let kind = ref_kind(&x.kind.text);
                let game = x
                    .game_name
                    .as_ref()
                    .and_then(crate::attrs::plain_text)
                    .unwrap_or_else(|| x.name.text.clone());
                let attrs = self.extern_attrs(x, &kind).unwrap_or_default();
                TExpr::constant(
                    Value::Ref {
                        kind: kind.clone(),
                        id: game,
                        attrs,
                    },
                    Type::Ref(kind),
                    span,
                )
            }
            Def::Fn(_) | Def::Class(_) => {
                let name = self.items[id].name.clone();
                self.error(
                    codes::TYPE_MISMATCH,
                    format!("`{name}` must be called: `{name}(…)`"),
                    span,
                );
                TExpr::error(span)
            }
        }
    }

    /// What an extern's `: X` tells about it, as `Value::Ref::attrs`:
    /// `extern event X: State` gives `scope = State` (the scope it is for /
    /// lives on); `extern event X: news` gives `news = yes` (a `Bool` field
    /// of the construct defining the kind). `Err(name)` for a name that
    /// is neither (nor any other type).
    pub(crate) fn extern_attrs(
        &self,
        x: &march_syntax::ast::ExternDecl,
        kind: &str,
    ) -> Result<std::collections::BTreeMap<String, String>, march_syntax::ast::Ident> {
        let mut attrs = std::collections::BTreeMap::new();
        let Some(t) = &x.ty else { return Ok(attrs) };
        let [name] = t.name.as_slice() else {
            return Ok(attrs);
        };
        if self.is_scope_type(&name.text) {
            attrs.insert("scope".to_owned(), name.text.clone());
        } else if self.bool_fields_of(kind).contains(&name.text) {
            attrs.insert(name.text.clone(), "yes".to_owned());
        } else if self.basic_type(t).is_err() {
            return Err(name.clone());
        }
        Ok(attrs)
    }

    /// `Bool` fields of the construct that defines reference kind `kind`.
    fn bool_fields_of(&self, kind: &str) -> Vec<String> {
        self.schemas
            .registry
            .iter()
            .filter(|s| s.defines.as_deref() == Some(kind))
            .flat_map(|s| {
                s.fields
                    .iter()
                    .filter(|f| f.ty == Type::Bool)
                    .map(|f| f.name.clone())
            })
            .collect()
    }

    /// Game-side names of active externs (for the checks). Reports an
    /// extern `: x` that is neither a scope type nor a `Bool` field (E0201).
    pub fn collect_externals(&mut self) {
        for i in 0..self.items.len() {
            let Def::Extern(x) = self.items[i].def else {
                continue;
            };
            let conds = self.items[i].conds.clone();
            if self.conds_active(&conds) {
                let kind = ref_kind(&x.kind.text);
                if let Err(name) = self.extern_attrs(x, &kind) {
                    let fields: Vec<String> = self
                        .bool_fields_of(&kind)
                        .iter()
                        .map(|f| format!("`{f}`"))
                        .collect();
                    let help = if fields.is_empty() {
                        "after `:` write a scope type (`: Country`, `: State`)".to_owned()
                    } else {
                        format!(
                            "after `:` write a scope type (`: State`) or one of {}",
                            fields.join(", ")
                        )
                    };
                    self.push(
                        march_diagnostics::Diagnostic::error(
                            codes::UNKNOWN_NAME,
                            format!(
                                "`{}` is neither a scope type nor a Bool field of `{}`",
                                name.text, x.kind.text
                            ),
                            name.span,
                        )
                        .with_help(help),
                    );
                }
                let game = x
                    .game_name
                    .as_ref()
                    .and_then(crate::attrs::plain_text)
                    .unwrap_or_else(|| x.name.text.clone());
                self.externals.insert(game);
            }
        }
    }

    pub fn deprecated_use(&mut self, name: &str, msg: &str, span: Span) {
        let text = if msg.is_empty() {
            format!("`{name}` is deprecated")
        } else {
            format!("`{name}` is deprecated: {msg}")
        };
        self.warn(codes::DEPRECATED, text, span);
    }

    pub fn const_value(&mut self, id: ItemId) -> TExpr {
        match self.const_state.get(&id) {
            Some(ConstState::Done(v)) => return v.clone(),
            Some(ConstState::Evaluating) => {
                let span = self.items[id].span;
                let name = self.items[id].name.clone();
                self.error(
                    codes::CONST_CYCLE,
                    format!("constant `{name}` depends on itself"),
                    span,
                );
                return TExpr::error(span);
            }
            None => {}
        }
        let Def::Const(c) = self.items[id].def else {
            unreachable!("const_value on a non-constant")
        };
        let module = self.items[id].module;
        self.const_state.insert(id, ConstState::Evaluating);
        let mut cx = Ctx::new(module, Mode::Comptime);
        let ty = c.ty.as_ref().and_then(|t| self.resolve_type(module, t));
        let mut v = self.expr(&mut cx, &c.value, ty.as_ref());
        if let Some(t) = &ty
            && self.check_assignable(&v, t, c.value.span)
            && !v.is_error()
        {
            v.ty = t.clone();
        }
        if !matches!(v.kind, TKind::Const(_) | TKind::Error | TKind::Opaque) {
            self.not_const("a constant", c.value.span);
            v = TExpr::error(c.value.span);
        }
        self.const_state.insert(id, ConstState::Done(v.clone()));
        v
    }

    // ---- conditions -------------------------------------------------------

    pub fn conds_active(&mut self, conds: &[CondRef<'a>]) -> bool {
        conds.iter().all(|c| self.cond_true(*c))
    }

    pub fn cond_true(&mut self, c: CondRef<'a>) -> bool {
        match c {
            CondRef::Debug => self.input.variant.debug,
            CondRef::Expr(e, m) => {
                let key = (e as *const Expr as usize, m);
                match self.cond_memo.get(&key) {
                    Some(Some(b)) => return *b,
                    Some(None) => {
                        self.error(
                            codes::CONST_CYCLE,
                            "this `@if` condition depends on itself",
                            e.span,
                        );
                        return false;
                    }
                    None => {}
                }
                self.cond_memo.insert(key, None);
                let mut cx = Ctx::new(m, Mode::Comptime);
                let b = self.const_bool(&mut cx, e, "an `@if` condition");
                self.cond_memo.insert(key, Some(b));
                b
            }
        }
    }

    /// Evaluates a compile-time `Bool` (false after an error).
    pub fn const_bool(&mut self, cx: &mut Ctx, e: &Expr, what: &str) -> bool {
        self.const_bool_known(cx, e, what).unwrap_or(false)
    }

    /// [`Checker::const_bool`], but `None` when the value is unknown here
    /// (an error, or opaque in a generic check) instead of `false`.
    pub fn const_bool_known(&mut self, cx: &mut Ctx, e: &Expr, what: &str) -> Option<bool> {
        let v = self.expr(cx, e, Some(&Type::Bool));
        match &v.kind {
            TKind::Const(Value::Bool(b)) => Some(*b),
            TKind::Error | TKind::Opaque => None,
            TKind::Const(_) => {
                self.error(
                    codes::TYPE_MISMATCH,
                    format!("{what} must be a Bool, found {}", v.ty),
                    e.span,
                );
                None
            }
            _ => {
                self.not_const(what, e.span);
                None
            }
        }
    }

    pub fn static_assert(&mut self, cx: &mut Ctx, sa: &StaticAssert, span: Span) {
        let v = self.expr(cx, &sa.cond, Some(&Type::Bool));
        match &v.kind {
            TKind::Const(Value::Bool(true)) | TKind::Error | TKind::Opaque => {}
            TKind::Const(Value::Bool(false)) => {
                let msg = sa
                    .message
                    .as_ref()
                    .and_then(|m| {
                        let t = self.string_lit(cx, m);
                        match t.kind {
                            TKind::Const(Value::Str(s)) => Some(s),
                            _ => None,
                        }
                    })
                    .unwrap_or_else(|| "static assertion failed".into());
                self.push(
                    Diagnostic::error(codes::ASSERT_FAILED, msg, sa.cond.span)
                        .with_label(span, "this static assert"),
                );
            }
            TKind::Const(_) => self.error(
                codes::TYPE_MISMATCH,
                format!("`static assert` needs a Bool, found {}", v.ty),
                sa.cond.span,
            ),
            _ => self.not_const("a `static assert` condition", sa.cond.span),
        }
    }

    pub fn top_raw(&mut self, cx: &mut Ctx, attrs: &[Attribute], raw: &RawBlock, span: Span) {
        // A missing `@file` is reported by the parser (E0107).
        let Some(a) = find_attr(attrs, "file") else {
            return;
        };
        let Some(path) = string_arg(a) else {
            self.error(
                codes::ATTR_PLACEMENT,
                "`@file` takes the output path as a string: `@file(\"common/x.txt\")`",
                a.span,
            );
            return;
        };
        let text = self.raw_text(cx, raw);
        self.out_items
            .push(march_codegen::Item::Raw { path, text, span });
    }
}

pub(crate) struct PendingImport<'a> {
    pub module: ModId,
    pub import: &'a march_syntax::ast::Import,
    pub span: Span,
}
