//! Construct schemas: `construct` declarations of the game pack's `lib/`
//! files → `ConstructSchema`, registered under the pack id namespace.

use crate::checker::Checker;
use crate::codes;
use crate::items::ModId;
use march_ir::construct::{
    BlockCtx, BlockSchema, BodyCtx, ChildSchema, ClauseKind, ClauseSchema, ConstructRegistry,
    ConstructSchema, FieldSchema, ForKind, Lowering, MapTypes, NameKind, SectionSchema,
};
use march_ir::ir::DeclForm;
use march_ir::types::Type;
use march_syntax::ast::{
    BodyContext, ChildCount, ClauseSchemaKind, ConstructDecl, ConstructFor, Context, Expr,
    ExprKind, ItemKind, LowerWith, SchemaEntryKind, SchemaName,
};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

pub(crate) struct SchemaInfo<'a> {
    pub schema: ConstructSchema,
    /// Default value expressions of fields, by field name.
    pub defaults: HashMap<String, &'a Expr>,
    /// The pack module that declared it (defaults are evaluated there).
    pub module: ModId,
    /// `scopes by object`: the body's scopes come from the pack data of
    /// the object naming the declaration (`crate::decl`, contract 2 §4.10).
    pub scopes_by_object: bool,
    /// `adds object T numbered`: `T`, the kind of game object each
    /// declaration becomes (`crate::numbered`).
    pub adds_numbered: Option<String>,
}

impl SchemaInfo<'_> {
    pub fn field(&self, name: &str) -> Option<&FieldSchema> {
        self.schema.fields.iter().find(|f| f.name == name)
    }
    pub fn clause(&self, name: &str) -> Option<&ClauseSchema> {
        self.schema.clauses.iter().find(|c| c.name == name)
    }
    pub fn block(&self, name: &str) -> Option<&BlockSchema> {
        self.schema.blocks.iter().find(|b| b.name == name)
    }
    pub fn child(&self, keyword: &str) -> Option<&ChildSchema> {
        self.schema.children.iter().find(|c| c.keyword == keyword)
    }
    pub fn section(&self, keyword: &str) -> Option<&SectionSchema> {
        self.schema.sections.iter().find(|s| s.keyword == keyword)
    }
}

#[derive(Default)]
pub(crate) struct SchemaSet<'a> {
    pub registry: ConstructRegistry,
    /// By keyword (an overloaded keyword: its first schema). Plain
    /// schemas only.
    pub info: HashMap<String, Rc<SchemaInfo<'a>>>,
    /// `form extend` schemas by keyword (`extend keyword <object>`).
    pub extend: HashMap<String, Rc<SchemaInfo<'a>>>,
    /// Every schema of an overloaded keyword (`name object T` with
    /// different `T`s): (keyword, `T`) → schema.
    pub named: HashMap<(String, String), Rc<SchemaInfo<'a>>>,
    /// Keywords that are a `child` of some construct.
    pub children: HashSet<String>,
}

/// Source-like text of a default value (for `FieldSchema::default`).
fn render_default(e: &Expr) -> String {
    match &e.kind {
        ExprKind::Int(i) => i.to_string(),
        ExprKind::Decimal(t) => march_pdx::Fixed(*t).to_string(),
        ExprKind::Percent(t) => format!("{}%", march_pdx::Fixed(*t * 100)),
        ExprKind::Bool(b) => b.to_string(),
        ExprKind::Str(s) => format!(
            "\"{}\"",
            crate::attrs::plain_text(s).unwrap_or_else(|| "…".into())
        ),
        ExprKind::Duration { amount, unit } => {
            let unit = match unit {
                march_syntax::ast::DurationUnit::Days => "days",
                march_syntax::ast::DurationUnit::Weeks => "weeks",
                march_syntax::ast::DurationUnit::Months => "months",
                march_syntax::ast::DurationUnit::Years => "years",
            };
            format!("{} {unit}", render_default(amount))
        }
        ExprKind::Path(p) => p
            .iter()
            .map(|i| i.text.as_str())
            .collect::<Vec<_>>()
            .join("."),
        ExprKind::Unary {
            op: march_syntax::ast::UnaryOp::Neg,
            operand,
        } => format!("-{}", render_default(operand)),
        _ => "…".into(),
    }
}

impl<'a> Checker<'a> {
    pub fn build_schemas(&mut self) {
        let input = self.input;
        let mut decls: Vec<(ModId, &'a ConstructDecl)> = Vec::new();
        for (m, file) in input.pack_lib.iter().enumerate() {
            collect_constructs(m, &file.ast.items, &mut decls);
        }
        for (_, c) in &decls {
            for e in &c.entries {
                if let SchemaEntryKind::Defines(k) = &e.kind {
                    self.ref_kinds.insert(k.text.clone());
                }
                if let SchemaEntryKind::Child { keyword, .. } = &e.kind {
                    self.schemas.children.insert(keyword.text.clone());
                }
            }
        }
        let ns = self.pack.id().to_owned();
        for (m, c) in decls {
            let info = self.convert_schema(&ns, m, c);
            let keyword = info.schema.keyword.clone();
            match self.schemas.registry.register(info.schema.clone()) {
                Ok(()) if info.schema.form == DeclForm::Extend => {
                    self.check_form_extend(&info.schema);
                    self.schemas.extend.insert(keyword, Rc::new(info));
                }
                Ok(()) => {
                    let info = Rc::new(info);
                    if let Some(t) = info.schema.name_object() {
                        self.schemas
                            .named
                            .insert((keyword.clone(), t.to_owned()), info.clone());
                    }
                    self.schemas.info.entry(keyword).or_insert(info);
                }
                Err(d) => self.push(d),
            }
        }
    }

    /// The scope type of a block's or trigger clause's `in T`.
    fn scope_type(&mut self, t: &march_syntax::ast::TypeExpr, what: &str) -> Option<String> {
        match self.basic_type(t) {
            Ok(Type::Scope(s)) => Some(s),
            Ok(other) => {
                self.error(
                    codes::TYPE_MISMATCH,
                    format!("a {what}'s `in` type must be a scope type, found {other}"),
                    t.span,
                );
                None
            }
            Err(msg) => {
                self.error(codes::UNKNOWN_NAME, msg, t.span);
                None
            }
        }
    }

    /// A `map K -> V`'s types.
    fn map_types(
        &mut self,
        k: &march_syntax::ast::TypeExpr,
        v: &march_syntax::ast::TypeExpr,
    ) -> Option<MapTypes> {
        let mut get = |t: &march_syntax::ast::TypeExpr| match self.basic_type(t) {
            Ok(ty) => Some(ty),
            Err(msg) => {
                self.error(codes::UNKNOWN_NAME, msg, t.span);
                None
            }
        };
        let key = get(k);
        let value = get(v);
        Some(MapTypes {
            key: key?,
            value: value?,
        })
    }

    fn convert_schema(&mut self, ns: &str, module: ModId, c: &'a ConstructDecl) -> SchemaInfo<'a> {
        let for_kind = match &c.for_kind {
            None => ForKind::None,
            Some(ConstructFor::AnyScope) => ForKind::AnyScope,
            Some(ConstructFor::Type(t)) => match self.basic_type(t) {
                Ok(ty) => ForKind::Target(ty),
                Err(msg) => {
                    self.error(codes::UNKNOWN_NAME, msg, t.span);
                    ForKind::AnyScope
                }
            },
        };
        let mut schema = ConstructSchema {
            namespace: ns.to_owned(),
            keyword: c.keyword.text.clone(),
            form: DeclForm::Plain,
            for_kind,
            name: NameKind::None,
            defines: None,
            fields: Vec::new(),
            clauses: Vec::new(),
            blocks: Vec::new(),
            body: BodyCtx::Decls,
            body_map: None,
            children: Vec::new(),
            sections: Vec::new(),
            layout: false,
            from_field: None,
            lowering: Lowering::Hook(c.keyword.text.clone()),
            span: c.keyword.span,
        };
        let mut defaults = HashMap::new();
        let mut scopes_by_object = None;
        let mut adds_numbered = None;
        for e in &c.entries {
            match &e.kind {
                SchemaEntryKind::AddsObject { kind, numbered } => {
                    if !*numbered {
                        self.error(
                            codes::NOT_ALLOWED,
                            format!(
                                "only numbered objects can be added: `adds object {} numbered`",
                                kind.text
                            ),
                            e.span,
                        );
                    } else if !self.is_scope_type(&kind.text) {
                        self.error(
                            codes::UNKNOWN_NAME,
                            format!(
                                "`adds object` needs a scope type of the game objects, `{}` is none",
                                kind.text
                            ),
                            kind.span,
                        );
                    } else {
                        adds_numbered = Some((kind.text.clone(), e.span));
                    }
                }
                SchemaEntryKind::ScopesByObject => scopes_by_object = Some(e.span),
                SchemaEntryKind::Name(n) => {
                    schema.name = match n {
                        SchemaName::IdNumeric => NameKind::IdNumeric,
                        SchemaName::IdPrefixed => NameKind::IdPrefixed,
                        SchemaName::Ident => NameKind::Ident,
                        SchemaName::Text => NameKind::Text,
                        SchemaName::TextOptional => NameKind::TextOptional,
                        SchemaName::None => NameKind::None,
                        SchemaName::Object(t) => {
                            if !(self.is_enum_type(&t.text)
                                || self.is_scope_type(&t.text)
                                || t.text == "Date")
                            {
                                self.error(
                                    codes::UNKNOWN_NAME,
                                    format!(
                                        "`name object` needs an enum, a scope type or `Date`, `{}` is none",
                                        t.text
                                    ),
                                    t.span,
                                );
                            }
                            NameKind::Object(t.text.clone())
                        }
                    }
                }
                SchemaEntryKind::Defines(k) => schema.defines = Some(k.text.clone()),
                SchemaEntryKind::Field { name, ty, default } => {
                    let ty = match self.basic_type(ty) {
                        Ok(t) => t,
                        Err(msg) => {
                            self.error(codes::UNKNOWN_NAME, msg, ty.span);
                            continue;
                        }
                    };
                    if let Some(d) = default {
                        defaults.insert(name.text.clone(), d);
                    }
                    schema.fields.push(FieldSchema {
                        name: name.text.clone(),
                        ty,
                        default: default.as_ref().map(render_default),
                    });
                }
                SchemaEntryKind::Clause { name, kind, scope } => {
                    let scope = scope.as_ref().and_then(|t| self.scope_type(t, "clause"));
                    let kind = match kind {
                        ClauseSchemaKind::Trigger => ClauseKind::Trigger,
                        ClauseSchemaKind::Refs(t) | ClauseSchemaKind::RefsAny(t) => match self
                            .basic_type(t)
                        {
                            Ok(Type::Ref(k)) if matches!(kind, ClauseSchemaKind::RefsAny(_)) => {
                                ClauseKind::RefsAny(k)
                            }
                            Ok(Type::Ref(k)) => ClauseKind::Refs(k),
                            Ok(other) => {
                                self.error(
                                    codes::TYPE_MISMATCH,
                                    format!("`refs` needs a reference kind, found {other}"),
                                    t.span,
                                );
                                continue;
                            }
                            Err(msg) => {
                                self.error(codes::UNKNOWN_NAME, msg, t.span);
                                continue;
                            }
                        },
                    };
                    schema.clauses.push(ClauseSchema {
                        name: name.text.clone(),
                        kind,
                        scope,
                    });
                }
                SchemaEntryKind::Block { name, ctx, scope } => {
                    let scope = scope.as_ref().and_then(|t| self.scope_type(t, "block"));
                    let map = match ctx {
                        Context::Map(k, v) => match self.map_types(k, v) {
                            Some(m) => Some(m),
                            None => continue,
                        },
                        _ => None,
                    };
                    schema.blocks.push(BlockSchema {
                        name: name.text.clone(),
                        ctx: match ctx {
                            Context::Effect => BlockCtx::Effect,
                            Context::Trigger => BlockCtx::Trigger,
                            Context::Modifier => BlockCtx::Modifier,
                            Context::Map(..) => BlockCtx::Map,
                        },
                        scope,
                        map,
                    });
                }
                SchemaEntryKind::Body(b) => {
                    schema.body = match b {
                        BodyContext::Effect => BodyCtx::Effect,
                        BodyContext::Trigger => BodyCtx::Trigger,
                        BodyContext::Decls => BodyCtx::Decls,
                        BodyContext::None => BodyCtx::None,
                        BodyContext::Patch => BodyCtx::Patch,
                        BodyContext::Map(k, v) => {
                            schema.body_map = self.map_types(k, v);
                            BodyCtx::Map
                        }
                    }
                }
                SchemaEntryKind::Section { keyword, ty } => match self.basic_type(ty) {
                    Ok(t) => schema.sections.push(SectionSchema {
                        keyword: keyword.text.clone(),
                        ty: t,
                    }),
                    Err(msg) => self.error(codes::UNKNOWN_NAME, msg, ty.span),
                },
                SchemaEntryKind::Child { keyword, count } => schema.children.push(ChildSchema {
                    keyword: keyword.text.clone(),
                    many: !matches!(count, Some(ChildCount::One)),
                }),
                SchemaEntryKind::Layout => schema.layout = true,
                SchemaEntryKind::From(f) => schema.from_field = Some(f.text.clone()),
                SchemaEntryKind::FormExtend => schema.form = DeclForm::Extend,
                SchemaEntryKind::Lower(l) => {
                    schema.lowering = match l {
                        LowerWith::Hook(s) => {
                            Lowering::Hook(crate::attrs::plain_text(s).unwrap_or_default())
                        }
                        LowerWith::Comptime(path) => Lowering::Comptime(
                            path.iter()
                                .map(|i| i.text.as_str())
                                .collect::<Vec<_>>()
                                .join("."),
                        ),
                    }
                }
            }
        }
        if let Some(span) = scopes_by_object
            && !schema.name_object().is_some_and(|t| self.is_enum_type(t))
        {
            self.error(
                codes::TYPE_MISMATCH,
                "`scopes by object` needs the declaration to be named by an enum value: `name object <Enum>`",
                span,
            );
        }
        if let Some((_, span)) = &adds_numbered
            && schema.name != NameKind::Ident
        {
            self.error(
                codes::TYPE_MISMATCH,
                "`adds object … numbered` needs the declarations to be named by a plain identifier: `name ident`",
                *span,
            );
        }
        SchemaInfo {
            schema,
            defaults,
            module,
            scopes_by_object: scopes_by_object.is_some(),
            adds_numbered: adds_numbered.map(|(k, _)| k),
        }
    }

    /// E0615: a `form extend` schema needs `name object T` (the game
    /// object it changes) and `body: patch` (its entries are changes).
    fn check_form_extend(&mut self, schema: &ConstructSchema) {
        let kw = &schema.keyword;
        if schema.name_object().is_none() {
            self.error(
                codes::BAD_FORM_EXTEND,
                format!(
                    "`form extend` needs `name object T`, the kind of game object `extend {kw}` changes; `{kw}` has none"
                ),
                schema.span,
            );
        }
        if schema.body != BodyCtx::Patch {
            self.error(
                codes::BAD_FORM_EXTEND,
                format!(
                    "`form extend` needs `body: patch`: the entries of `extend {kw}` are changes to the game's object"
                ),
                schema.span,
            );
        }
    }

    /// The schema for a construct keyword (namespace path: the pack id).
    /// Plain schemas only; [`Self::resolve_extend_construct`] for `extend`.
    pub fn resolve_construct(&self, keyword: &str) -> Option<Rc<SchemaInfo<'a>>> {
        let ns = self.pack.id();
        self.schemas.registry.resolve(&[ns], keyword)?;
        self.schemas.info.get(keyword).cloned()
    }

    /// The `form extend` schema of a keyword.
    pub fn resolve_extend_construct(&self, keyword: &str) -> Option<Rc<SchemaInfo<'a>>> {
        let ns = self.pack.id();
        self.schemas.registry.resolve_extend(&[ns], keyword)?;
        self.schemas.extend.get(keyword).cloned()
    }

    /// The schema a declaration uses: its keyword's `form extend` schema
    /// for `extend keyword …`, else the plain one.
    pub fn resolve_decl_construct(
        &self,
        g: &march_syntax::ast::GenericDecl,
    ) -> Option<Rc<SchemaInfo<'a>>> {
        if g.extend {
            self.resolve_extend_construct(&g.keyword.text)
        } else {
            self.resolve_construct(&g.keyword.text)
        }
    }

    /// Keywords that have a `form extend` schema, sorted.
    pub fn extendable_constructs(&self) -> Vec<String> {
        let mut out: Vec<String> = self.schemas.extend.keys().cloned().collect();
        out.sort();
        out
    }

    /// The schema of an overloaded keyword whose `name object` type is
    /// `name_type`.
    pub fn resolve_named_construct(
        &self,
        keyword: &str,
        name_type: &str,
    ) -> Option<Rc<SchemaInfo<'a>>> {
        self.schemas
            .named
            .get(&(keyword.to_owned(), name_type.to_owned()))
            .cloned()
    }

    /// Whether `keyword` has several schemas (`name object T` overloads).
    pub fn is_overloaded(&self, keyword: &str) -> bool {
        self.schemas
            .named
            .keys()
            .filter(|(k, _)| k == keyword)
            .count()
            > 1
    }
}

fn collect_constructs<'a>(
    m: ModId,
    items: &'a [march_syntax::ast::Item],
    out: &mut Vec<(ModId, &'a ConstructDecl)>,
) {
    for item in items {
        match &item.kind {
            ItemKind::Construct(c) => out.push((m, c)),
            ItemKind::CondGroup(g) => collect_constructs(m, &g.contents, out),
            _ => {}
        }
    }
}
