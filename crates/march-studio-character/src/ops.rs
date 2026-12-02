//! What each editor gesture writes: user intents → `march_edit::EditOp`s.
//! Pure functions over a [`CharacterModel`] (and the parsed document for
//! roles, which march-edit edits as text) read from the current text, so
//! spans always match the document.
//!
//! Values are MARCH source text; a value equal to the schema default
//! removes the field, keeping the source short.

use crate::model::{CharacterModel, RoleModel};
use march_edit::{DeclPath, EditOp};
use march_ir::construct::ConstructSchema;
use march_studio_inspector::model::edit::{self, Part};
use march_studio_inspector::model::source::{Doc, Node};
use march_studio_inspector::model::text::quote;
use march_studio_inspector::model::values::list_text;
use march_syntax::ast::DeclName;

/// A character field set from a typed input (bool, identifier, …).
pub fn set_value(m: &CharacterModel, field: &str, value: &str, default: Option<&str>) -> EditOp {
    let value = value.trim();
    EditOp::SetField {
        decl: m.path.clone(),
        field: field.to_owned(),
        value: (!value.is_empty() && default != Some(value)).then(|| value.to_owned()),
    }
}

/// A string field (the name) was edited. `None` for empty text: the name
/// is required.
pub fn set_text(m: &CharacterModel, field: &str, text: &str) -> Option<EditOp> {
    (!text.trim().is_empty()).then(|| EditOp::SetField {
        decl: m.path.clone(),
        field: field.to_owned(),
        value: Some(quote(text)),
    })
}

/// The portrait was picked (`portrait_BEL_x`, or a mod portrait's key).
pub fn set_portrait(m: &CharacterModel, field: &str, value: &str, default: Option<&str>) -> EditOp {
    set_value(m, field, value, default)
}

/// The character's country (`character X for BEL`): replaced, inserted
/// after the name, or (empty `target`) removed. `None`: nothing to do.
pub fn set_for(doc: &Doc, m: &CharacterModel, target: &str) -> Option<EditOp> {
    let target = target.trim();
    let Some(Node::Decl { decl: d, .. }) = doc.orig_node(&m.path) else {
        return None;
    };
    let name_end = match d.name.as_ref()? {
        DeclName::Ident(i) => i.span.end,
        DeclName::Str(s) => s.span.end,
    };
    let (start, end, text) = match (&d.for_clause, target.is_empty()) {
        (None, true) => return None,
        (None, false) => (name_end, name_end, format!(" for {target}")),
        (Some(f), true) => (name_end, f.span.end, String::new()),
        (Some(f), false) => match (&f.target, f.path.as_slice()) {
            (Some(t), _) => (t.span.start, t.span.end, target.to_owned()),
            (None, [tag]) => (tag.span.start, tag.span.end, target.to_owned()),
            _ => (f.span.end, f.span.end, format!(" {target}")),
        },
    };
    let current = doc.orig.get(start as usize..end as usize)?;
    (current != text).then(|| EditOp::ReplaceText {
        file: m.path.file.clone(),
        start,
        end,
        text,
    })
}

/// The text of a new role: `keyword { … }` with `required` fields
/// (`(name, value)`) filled in.
pub fn role_text(keyword: &str, required: &[(String, String)]) -> String {
    if required.is_empty() {
        return format!("{keyword} {{\n}}");
    }
    let body: Vec<String> = required
        .iter()
        .map(|(k, v)| format!("    {k} = {v}"))
        .collect();
    format!("{keyword} {{\n{}\n}}", body.join("\n"))
}

/// Adds a role (`advisor { slot = politicalAdvisor }`) at the end of the
/// character.
pub fn add_role(m: &CharacterModel, keyword: &str, required: &[(String, String)]) -> EditOp {
    EditOp::AddDecl {
        file: m.path.file.clone(),
        parent: Some(m.path.clone()),
        text: role_text(keyword, required),
    }
}

/// Removes every role with construct `keyword`, last first so the spans of
/// the earlier ones stay valid while the edits are applied in order.
pub fn remove_roles(doc: &Doc, m: &CharacterModel, keyword: &str) -> Vec<EditOp> {
    let mut paths: Vec<&DeclPath> = m.roles_of(keyword).map(|r| &r.path).collect();
    paths.reverse();
    paths
        .into_iter()
        .filter_map(|p| edit::remove_text(doc, p).ok())
        .collect()
}

/// Removes one role.
pub fn remove_role(doc: &Doc, role: &RoleModel) -> Option<EditOp> {
    edit::remove_text(doc, &role.path).ok()
}

/// A role toggle: on adds the role (with `required` fields) when the
/// character has none of it; off removes every role of that kind.
pub fn toggle_role(
    doc: &Doc,
    m: &CharacterModel,
    keyword: &str,
    on: bool,
    required: &[(String, String)],
) -> Vec<EditOp> {
    match (on, m.has_role(keyword)) {
        (true, false) => vec![add_role(m, keyword, required)],
        (false, true) => remove_roles(doc, m, keyword),
        _ => Vec::new(),
    }
}

/// Sets a field of a role (`skill = 3`); `None`, empty or the default
/// removes it. `None` when there is nothing to do.
pub fn set_role_field(
    doc: &Doc,
    role: &RoleModel,
    schema: Option<&ConstructSchema>,
    field: &str,
    value: Option<&str>,
) -> Option<EditOp> {
    let default = schema
        .and_then(|s| s.fields.iter().find(|f| f.name == field))
        .and_then(|f| f.default.as_deref());
    let value = value.map(str::trim).filter(|v| !v.is_empty());
    let value = value.filter(|v| Some(*v) != default);
    if value.is_none() && role.field(field).is_none() {
        return None;
    }
    if value.is_some() && value == role.field(field) {
        return None;
    }
    edit::unnamed_set(doc, &role.path, schema, Part::Field(field), value).ok()
}

/// Sets a clause of a role (`available (stability > 30%)`); empty removes.
pub fn set_role_clause(
    doc: &Doc,
    role: &RoleModel,
    schema: Option<&ConstructSchema>,
    clause: &str,
    expr: &str,
) -> Option<EditOp> {
    let expr = expr.trim();
    if expr.is_empty() && !role.clauses.contains_key(clause) {
        return None;
    }
    edit::unnamed_set(
        doc,
        &role.path,
        schema,
        Part::Clause(clause),
        (!expr.is_empty()).then_some(expr),
    )
    .ok()
}

/// The role's traits become `traits` (an empty list removes the field).
pub fn set_traits(
    doc: &Doc,
    role: &RoleModel,
    schema: Option<&ConstructSchema>,
    field: &str,
    traits: &[String],
) -> Option<EditOp> {
    let value = (!traits.is_empty()).then(|| list_text(traits));
    set_role_field(doc, role, schema, field, value.as_deref())
}

/// Adds trait `id` to the role (no change when it has it).
pub fn add_trait(
    doc: &Doc,
    role: &RoleModel,
    schema: Option<&ConstructSchema>,
    field: &str,
    id: &str,
) -> Option<EditOp> {
    let mut traits = role.list(field);
    if traits.iter().any(|t| t == id) {
        return None;
    }
    traits.push(id.to_owned());
    set_traits(doc, role, schema, field, &traits)
}

/// Removes trait `id` from the role.
pub fn remove_trait(
    doc: &Doc,
    role: &RoleModel,
    schema: Option<&ConstructSchema>,
    field: &str,
    id: &str,
) -> Option<EditOp> {
    let mut traits = role.list(field);
    let before = traits.len();
    traits.retain(|t| t != id);
    (traits.len() != before)
        .then(|| set_traits(doc, role, schema, field, &traits))
        .flatten()
}
