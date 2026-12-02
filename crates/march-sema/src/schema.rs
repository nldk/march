//! Construct schemas: `construct` declarations of the game pack's `lib/`
//! files → `ConstructSchema`, registered under the pack id namespace.

use crate::checker::Checker;
use crate::codes;
use crate::items::ModId;
use march_ir::construct::{
    BlockCtx, BlockSchema, BodyCtx, ChildSchema, ClauseKind, ClauseSchema, ConstructRegistry,
    ConstructSchema, FieldSchema, ForKind, Lowering, NameKind,
};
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
}

#[derive(Default)]
pub(crate) struct SchemaSet<'a> {
    pub registry: ConstructRegistry,
    pub info: HashMap<String, Rc<SchemaInfo<'a>>>,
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
                Ok(()) => {
                    self.schemas.info.insert(keyword, Rc::new(info));
                }
                Err(d) => self.push(d),
            }
        }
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
            for_kind,
            name: NameKind::None,
            defines: None,
            fields: Vec::new(),
            clauses: Vec::new(),
            blocks: Vec::new(),
            body: BodyCtx::Decls,
            children: Vec::new(),
            layout: false,
            from_field: None,
            lowering: Lowering::Hook(c.keyword.text.clone()),
            span: c.keyword.span,
        };
        let mut defaults = HashMap::new();
        for e in &c.entries {
            match &e.kind {
                SchemaEntryKind::Name(n) => {
                    schema.name = match n {
                        SchemaName::IdNumeric => NameKind::IdNumeric,
                        SchemaName::IdPrefixed => NameKind::IdPrefixed,
                        SchemaName::Text => NameKind::Text,
                        SchemaName::TextOptional => NameKind::TextOptional,
                        SchemaName::None => NameKind::None,
                        SchemaName::Object(t) => {
                            if !self.is_enum_type(&t.text) {
                                self.error(
                                    codes::UNKNOWN_NAME,
                                    format!("`name object` needs an enum, `{}` is none", t.text),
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
                SchemaEntryKind::Clause { name, kind } => {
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
                    });
                }
                SchemaEntryKind::Block { name, ctx, scope } => {
                    let scope = match scope {
                        Some(t) => {
                            match self.basic_type(t) {
                                Ok(Type::Scope(s)) => Some(s),
                                Ok(other) => {
                                    self.error(
                                    codes::TYPE_MISMATCH,
                                    format!("a block's `in` type must be a scope type, found {other}"),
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
                        None => None,
                    };
                    schema.blocks.push(BlockSchema {
                        name: name.text.clone(),
                        ctx: match ctx {
                            Context::Effect => BlockCtx::Effect,
                            Context::Trigger => BlockCtx::Trigger,
                            Context::Modifier => BlockCtx::Modifier,
                        },
                        scope,
                    });
                }
                SchemaEntryKind::Body(b) => {
                    schema.body = match b {
                        BodyContext::Effect => BodyCtx::Effect,
                        BodyContext::Trigger => BodyCtx::Trigger,
                        BodyContext::Decls => BodyCtx::Decls,
                        BodyContext::None => BodyCtx::None,
                    }
                }
                SchemaEntryKind::Child { keyword, count } => schema.children.push(ChildSchema {
                    keyword: keyword.text.clone(),
                    many: !matches!(count, Some(ChildCount::One)),
                }),
                SchemaEntryKind::Layout => schema.layout = true,
                SchemaEntryKind::From(f) => schema.from_field = Some(f.text.clone()),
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
        SchemaInfo {
            schema,
            defaults,
            module,
        }
    }

    /// The schema for a construct keyword (namespace path: the pack id).
    pub fn resolve_construct(&self, keyword: &str) -> Option<Rc<SchemaInfo<'a>>> {
        let ns = self.pack.id();
        self.schemas.registry.resolve(&[ns], keyword)?;
        self.schemas.info.get(keyword).cloned()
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
