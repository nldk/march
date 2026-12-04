//! Construct schemas: what a generic declaration keyword means. Declared in
//! game pack MARCH code (`construct …`), registered here by namespace.

use crate::ir::DeclForm;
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
    /// `name ident`: a plain identifier, the generated ID as written; for a
    /// construct that `adds object T numbered`, the object's number.
    Ident,
    Text,
    /// `name text optional`: like `Text`, but the name may be left out.
    TextOptional,
    None,
    /// `name object T`: the name is a value of `T` — an enum (an object
    /// of the installed game), a scope type (`setup BEL`, `setup
    /// State(6)`) or `Date` (`at 1939.1.1`); its game name (`BEL`, `6`,
    /// `1939.1.1`) is the generated ID.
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
    /// A trigger clause's scope (`clause allowed: trigger in Country`);
    /// `None` → the construct's scope.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BlockCtx {
    Effect,
    Trigger,
    /// `name = value` modifier entries (pack `[[modifier]]` data).
    Modifier,
    /// `key = value` entries (`block x: map K -> V`); the types are
    /// [`BlockSchema::map`]. IR: [`crate::ir::IrBlock::Entries`].
    Map,
}

/// Key and value types of a `map K -> V` block or body.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MapTypes {
    pub key: Type,
    pub value: Type,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BlockSchema {
    pub name: String,
    pub ctx: BlockCtx,
    /// Scope inside the block; `None` → the construct's scope.
    pub scope: Option<String>,
    /// [`BlockCtx::Map`]: the key and value types.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub map: Option<MapTypes>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BodyCtx {
    Effect,
    Trigger,
    Decls,
    None,
    /// `body: patch`: changes to a game file. `f = v` sets a field, `f +=
    /// [..]` / `f -= [..]` add or remove items of a `List` field
    /// ([`crate::ir::IrBlock::Entries`] under the field's name); fields are
    /// never required and get no defaults (unset = the game's value).
    Patch,
    /// `body: map K -> V` ([`ConstructSchema::body_map`]): `key = value`
    /// entries, in the block [`crate::ir::IrBlock::Entries`] `"body"`.
    Map,
}

/// `section at: Date`: a nested `at 1939.1.1 { … }` that takes the same
/// entries as its construct. IR: a child [`crate::ir::IrDecl`] whose
/// `construct` is the section keyword and whose `generated_id` is the
/// section's name (`1939.1.1`, `By Blood Alone`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SectionSchema {
    pub keyword: String,
    /// What names it: `Date`, an enum, `String`.
    pub ty: Type,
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
    /// `form extend`: the schema of `extend <keyword> <game object> { … }`
    /// (needs `name object T` and `body: patch`). A keyword has at most one
    /// schema of each form besides `name object` overloads.
    #[serde(default, skip_serializing_if = "DeclForm::is_plain")]
    pub form: DeclForm,
    pub for_kind: ForKind,
    pub name: NameKind,
    /// Reference kind this construct defines (`Focus`), usable as a type.
    pub defines: Option<String>,
    pub fields: Vec<FieldSchema>,
    pub clauses: Vec<ClauseSchema>,
    pub blocks: Vec<BlockSchema>,
    pub body: BodyCtx,
    /// [`BodyCtx::Map`]: the key and value types.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body_map: Option<MapTypes>,
    pub children: Vec<ChildSchema>,
    /// `section kw: T` entries.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sections: Vec<SectionSchema>,
    /// Enables `@layout`.
    pub layout: bool,
    /// `from target`: the field whose value (an enum value named like a
    /// scope type, `State`) types `from` in the declaration and its children.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from_field: Option<String>,
    pub lowering: Lowering,
    pub span: Span,
}

impl ConstructSchema {
    /// `name object T`: `T`.
    pub fn name_object(&self) -> Option<&str> {
        match &self.name {
            NameKind::Object(t) => Some(t),
            _ => None,
        }
    }
}

/// Construct keywords by `(namespace, keyword)`. One keyword may have
/// several schemas when each is `name object T` with a different `T`
/// (`setup BEL` and `setup State(6)`): a declaration takes the one whose
/// `T` is the type of its name. A keyword may also have one `form extend`
/// schema besides its plain one(s) (`technology X { … }` and `extend
/// technology infantry_weapons1 { … }`); lookups other than
/// [`ConstructRegistry::resolve_extend`] see only plain schemas.
#[derive(Debug, Default)]
pub struct ConstructRegistry {
    schemas: HashMap<(String, String), Vec<ConstructSchema>>,
}

impl ConstructRegistry {
    pub fn register(&mut self, schema: ConstructSchema) -> Result<(), Diagnostic> {
        let key = (schema.namespace.clone(), schema.keyword.clone());
        let existing = self.schemas.entry(key.clone()).or_default();
        let clash = existing.iter().find(|e| {
            e.form == schema.form
                && !(e.name_object().is_some()
                    && schema.name_object().is_some()
                    && e.name_object() != schema.name_object())
        });
        if let Some(first) = clash {
            return Err(Diagnostic::error(
                "E0801",
                format!("construct `{}` is declared twice in `{}`", key.1, key.0),
                schema.span,
            )
            .with_label(first.span, "first declared here")
            .with_help(
                "one keyword has several constructs only when each is \
                 `name object T` with a different `T`, or one is `form extend`",
            ));
        }
        // Plain schemas first, so a lookup of the keyword finds one.
        let at = match schema.form {
            DeclForm::Plain => existing
                .iter()
                .position(|e| e.form != DeclForm::Plain)
                .unwrap_or(existing.len()),
            DeclForm::Extend => existing.len(),
        };
        existing.insert(at, schema);
        Ok(())
    }

    /// All schemas, ordered by (namespace, keyword); an overloaded
    /// keyword's schemas in declaration order, a `form extend` schema
    /// after its keyword's plain ones.
    pub fn iter(&self) -> impl Iterator<Item = &ConstructSchema> {
        let mut all: Vec<_> = self.schemas.iter().collect();
        all.sort_by(|a, b| a.0.cmp(b.0));
        all.into_iter().flat_map(|(_, s)| s.iter())
    }

    /// Looks the keyword up in each namespace of the search path, in order
    /// (an overloaded keyword: its first schema; plain schemas only).
    pub fn resolve(&self, namespace_path: &[&str], keyword: &str) -> Option<&ConstructSchema> {
        namespace_path.iter().find_map(|ns| {
            self.schemas
                .get(&(ns.to_string(), keyword.to_string()))
                .and_then(|v| v.iter().find(|s| s.form == DeclForm::Plain))
        })
    }

    /// The `form extend` schema of `keyword` (`extend keyword <object>`).
    pub fn resolve_extend(
        &self,
        namespace_path: &[&str],
        keyword: &str,
    ) -> Option<&ConstructSchema> {
        namespace_path.iter().find_map(|ns| {
            self.schemas
                .get(&(ns.to_string(), keyword.to_string()))
                .and_then(|v| v.iter().find(|s| s.form == DeclForm::Extend))
        })
    }

    /// The schema a declaration of `form` uses.
    pub fn resolve_form(
        &self,
        namespace_path: &[&str],
        keyword: &str,
        form: DeclForm,
    ) -> Option<&ConstructSchema> {
        match form {
            DeclForm::Plain => self.resolve(namespace_path, keyword),
            DeclForm::Extend => self.resolve_extend(namespace_path, keyword),
        }
    }

    /// The schema of `keyword` whose `name object` type is `name_type`,
    /// else the keyword's first schema.
    pub fn resolve_named(
        &self,
        namespace_path: &[&str],
        keyword: &str,
        name_type: &str,
    ) -> Option<&ConstructSchema> {
        namespace_path.iter().find_map(|ns| {
            let all = self.schemas.get(&(ns.to_string(), keyword.to_string()))?;
            let mut plain = all.iter().filter(|s| s.form == DeclForm::Plain);
            plain
                .clone()
                .find(|s| s.name_object() == Some(name_type))
                .or_else(|| plain.next())
        })
    }
}
