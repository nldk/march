//! Construct schemas: what a generic declaration keyword means. Declared in
//! game pack MARCH code (`construct …`), registered here by namespace.

use crate::types::Type;
use march_diagnostics::{Diagnostic, Span};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ForKind {
    /// No `for` clause allowed.
    None,
    /// `for scope`: the declaration picks the scope type.
    AnyScope,
    /// `for Type`: target must be this type.
    Target(Type),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum NameKind {
    IdNumeric,
    IdPrefixed,
    Text,
    /// `name text optional`: like `Text`, but the name may be left out.
    TextOptional,
    None,
    /// `name object T`: the name is a value of enum `T` (an object of the
    /// installed game); its game name is the generated ID.
    Object(String),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FieldSchema {
    pub name: String,
    pub ty: Type,
    /// Default value as written in the schema source, `None` → required.
    pub default: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ClauseKind {
    Trigger,
    /// Boolean combination of references of this kind.
    Refs(String),
    /// Alternatives (`||` only) of references of this kind (`refs any`).
    RefsAny(String),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ClauseSchema {
    pub name: String,
    pub kind: ClauseKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BlockCtx {
    Effect,
    Trigger,
    /// `name = value` modifier entries (pack `[[modifier]]` data).
    Modifier,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BlockSchema {
    pub name: String,
    pub ctx: BlockCtx,
    /// Scope inside the block; `None` → the construct's scope.
    pub scope: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BodyCtx {
    Effect,
    Trigger,
    Decls,
    None,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChildSchema {
    pub keyword: String,
    pub many: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Lowering {
    /// Comptime function path in the pack's MARCH code.
    Comptime(String),
    /// Rust hook registered by the game pack.
    Hook(String),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ConstructSchema {
    /// Game pack id in v1 (spec §15: future library namespaces).
    pub namespace: String,
    pub keyword: String,
    pub for_kind: ForKind,
    pub name: NameKind,
    /// Reference kind this construct defines (`Focus`), usable as a type.
    pub defines: Option<String>,
    pub fields: Vec<FieldSchema>,
    pub clauses: Vec<ClauseSchema>,
    pub blocks: Vec<BlockSchema>,
    pub body: BodyCtx,
    pub children: Vec<ChildSchema>,
    /// Enables `@layout`.
    pub layout: bool,
    /// `from target`: the field whose value (an enum value named like a
    /// scope type, `State`) types `from` in the declaration and its children.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from_field: Option<String>,
    pub lowering: Lowering,
    pub span: Span,
}

/// Construct keywords by `(namespace, keyword)`.
#[derive(Debug, Default)]
pub struct ConstructRegistry {
    schemas: HashMap<(String, String), ConstructSchema>,
}

impl ConstructRegistry {
    pub fn register(&mut self, schema: ConstructSchema) -> Result<(), Diagnostic> {
        let key = (schema.namespace.clone(), schema.keyword.clone());
        if let Some(existing) = self.schemas.get(&key) {
            return Err(Diagnostic::error(
                "E0801",
                format!("construct `{}` is declared twice in `{}`", key.1, key.0),
                schema.span,
            )
            .with_label(existing.span, "first declared here"));
        }
        self.schemas.insert(key, schema);
        Ok(())
    }

    /// All schemas, ordered by (namespace, keyword).
    pub fn iter(&self) -> impl Iterator<Item = &ConstructSchema> {
        let mut all: Vec<_> = self.schemas.iter().collect();
        all.sort_by(|a, b| a.0.cmp(b.0));
        all.into_iter().map(|(_, s)| s)
    }

    /// Looks the keyword up in each namespace of the search path, in order.
    pub fn resolve(&self, namespace_path: &[&str], keyword: &str) -> Option<&ConstructSchema> {
        namespace_path
            .iter()
            .find_map(|ns| self.schemas.get(&(ns.to_string(), keyword.to_string())))
    }
}
