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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::tests::{EXAMPLE, FILE, path, read, schemas};
    use march_edit::Workspace;
    use std::sync::Arc;

    /// A workspace whose only file is `src/characters.march` = `text`.
    fn workspace(text: &str) -> (tempfile::TempDir, Workspace) {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("mod.toml"),
            "[mod]\nname = \"T\"\nid = \"t\"\nversion = \"1.0.0\"\ngame = \"hoi4\"\ngame_version = \"1.20.*\"\n",
        )
        .unwrap();
        std::fs::create_dir_all(dir.path().join("src")).unwrap();
        std::fs::write(dir.path().join(FILE), text).unwrap();
        let pack: Arc<dyn march_gamepack::GamePack> =
            Arc::new(march_hoi4::Hoi4Pack::bundled().unwrap());
        let ws = Workspace::open(dir.path(), pack).unwrap();
        (dir, ws)
    }

    fn text(ws: &Workspace) -> String {
        ws.document(FILE.as_ref()).unwrap().text.clone()
    }

    fn apply(text: &str, ops: Vec<EditOp>) -> String {
        let (_dir, mut ws) = workspace(text);
        for op in ops {
            ws.apply(op).unwrap();
        }
        let out = self::text(&ws);
        let (_, diags) = march_syntax::parse(march_diagnostics::FileId(0), &out);
        assert!(diags.is_empty(), "{diags:?}\n{out}");
        out
    }

    fn doc(text: &str) -> Arc<Doc> {
        Doc::parse_with(text, &schemas()).unwrap()
    }

    fn schema(keyword: &str) -> ConstructSchema {
        schemas().get(keyword).unwrap().clone()
    }

    #[test]
    fn toggling_a_role_on_adds_it_with_required_fields() {
        let m = read(EXAMPLE, "PaulVanZeeland");
        let ops = toggle_role(
            &doc(EXAMPLE),
            &m,
            "countryLeader",
            true,
            &[("ideology".into(), "despotism".into())],
        );
        assert_eq!(ops.len(), 1);
        let after = apply(EXAMPLE, ops);
        let m2 = read(&after, "PaulVanZeeland");
        let kinds: Vec<&str> = m2.roles.iter().map(|r| r.keyword.as_str()).collect();
        assert_eq!(kinds, ["advisor", "countryLeader"]);
        assert_eq!(m2.roles[1].field("ideology"), Some("despotism"));
        // Already on: nothing to do.
        assert!(toggle_role(&doc(&after), &m2, "countryLeader", true, &[]).is_empty());
    }

    #[test]
    fn toggling_a_role_off_removes_every_role_of_that_kind() {
        let text = EXAMPLE.replace(
            "        available (stability > 30%)\n    }\n",
            "        available (stability > 30%)\n    }\n    advisor {\n        slot = theorist\n    }\n",
        );
        let m = read(&text, "PaulVanZeeland");
        assert_eq!(m.roles_of("advisor").count(), 2);
        let ops = toggle_role(&doc(&text), &m, "advisor", false, &[]);
        assert_eq!(ops.len(), 2);
        let after = apply(&text, ops);
        let m2 = read(&after, "PaulVanZeeland");
        assert!(m2.roles.is_empty(), "{after}");
        assert_eq!(m2.text("name").as_deref(), Some("Paul van Zeeland"));
        // The other characters are untouched.
        assert_eq!(read(&after, "LeopoldIII"), read(&text, "LeopoldIII"));
        assert!(toggle_role(&doc(&after), &m2, "advisor", false, &[]).is_empty());
    }

    #[test]
    fn role_fields_and_traits() {
        let d = doc(EXAMPLE);
        let m = read(EXAMPLE, "LeopoldIII");
        let general = m.roles_of("corpsCommander").next().unwrap();
        let s = schema("corpsCommander");
        let op = set_role_field(&d, general, Some(&s), "skill", Some("4")).unwrap();
        let after = apply(EXAMPLE, vec![op]);
        let g2 = read(&after, "LeopoldIII");
        let g2 = g2.roles_of("corpsCommander").next().unwrap();
        assert_eq!(g2.field("skill"), Some("4"));
        assert_eq!(g2.field("attack"), Some("2"));
        // The default removes the field; unchanged values do nothing.
        let op = set_role_field(&d, general, Some(&s), "attack", Some("1")).unwrap();
        let after = apply(EXAMPLE, vec![op]);
        let m3 = read(&after, "LeopoldIII");
        assert_eq!(m3.roles[1].field("attack"), None, "{after}");
        assert!(set_role_field(&d, general, Some(&s), "skill", Some("3")).is_none());
        assert!(set_role_field(&d, general, Some(&s), "nope", None).is_none());

        let op = add_trait(&d, general, Some(&s), "traits", "trickster").unwrap();
        let after = apply(EXAMPLE, vec![op]);
        let g = read(&after, "LeopoldIII");
        assert_eq!(
            g.roles[1].list("traits"),
            ["career_officer", "organizer", "trickster"]
        );
        assert!(add_trait(&d, general, Some(&s), "traits", "organizer").is_none());
        let op = remove_trait(&d, general, Some(&s), "traits", "career_officer").unwrap();
        let after = apply(EXAMPLE, vec![op]);
        assert_eq!(
            read(&after, "LeopoldIII").roles[1].list("traits"),
            ["organizer"]
        );
        assert!(remove_trait(&d, general, Some(&s), "traits", "nope").is_none());

        // The last trait removed: the field goes.
        let admiral = read(EXAMPLE, "EmileMuselier");
        let n = &admiral.roles[0];
        let op = remove_trait(&d, n, Some(&schema("navyLeader")), "traits", "seawolf").unwrap();
        let after = apply(EXAMPLE, vec![op]);
        assert_eq!(read(&after, "EmileMuselier").roles[0].field("traits"), None);
    }

    #[test]
    fn trait_added_to_a_role_without_traits() {
        let d = doc(EXAMPLE);
        let m = read(EXAMPLE, "LeopoldIII");
        let leader = &m.roles[0];
        let op = add_trait(&d, leader, Some(&schema("countryLeader")), "traits", "wise").unwrap();
        let after = apply(EXAMPLE, vec![op]);
        let m2 = read(&after, "LeopoldIII");
        assert_eq!(m2.roles[0].list("traits"), ["wise"]);
        assert_eq!(m2.roles[0].field("ideology"), Some("conservatism"));
    }

    #[test]
    fn character_fields() {
        let m = read(EXAMPLE, "LeopoldIII");
        let op = set_text(&m, "name", "Léopold \"III\"").unwrap();
        assert!(set_text(&m, "name", "  ").is_none());
        let op2 = set_portrait(
            &m,
            "portrait",
            "portrait_BEL_leopold_iii",
            Some("portrait_unknown"),
        );
        let op3 = set_value(&m, "recruitAtStart", "false", Some("false"));
        let after = apply(EXAMPLE, vec![op, op2, op3]);
        let m2 = read(&after, "LeopoldIII");
        assert_eq!(m2.text("name").as_deref(), Some("Léopold \"III\""));
        assert_eq!(m2.field("portrait"), Some("portrait_BEL_leopold_iii"));
        assert_eq!(m2.flag("recruitAtStart"), None);
        // Back to the default portrait: the field goes.
        let op = set_portrait(
            &m2,
            "portrait",
            "portrait_unknown",
            Some("portrait_unknown"),
        );
        let after = apply(&after, vec![op]);
        assert_eq!(read(&after, "LeopoldIII").field("portrait"), None);
    }

    #[test]
    fn for_target_is_set_on_a_character_without_one() {
        let m = read(EXAMPLE, "EmileMuselier");
        let op = set_for(&doc(EXAMPLE), &m, "FRA").unwrap();
        let after = apply(EXAMPLE, vec![op]);
        assert!(
            after.contains("character EmileMuselier for FRA {"),
            "{after}"
        );
        assert_eq!(
            read(&after, "EmileMuselier").for_target.as_deref(),
            Some("FRA")
        );
        // Replaced, then removed.
        let m = read(EXAMPLE, "LeopoldIII");
        let op = set_for(&doc(EXAMPLE), &m, "HOL").unwrap();
        let after = apply(EXAMPLE, vec![op]);
        assert!(after.contains("character LeopoldIII for HOL {"), "{after}");
        assert!(set_for(&doc(EXAMPLE), &m, "BEL").is_none());
        let op = set_for(&doc(EXAMPLE), &m, "").unwrap();
        let after = apply(EXAMPLE, vec![op]);
        assert!(after.contains("character LeopoldIII {"), "{after}");
        assert_eq!(read(&after, "LeopoldIII").for_target, None);
        let _ = path("x");
    }
}
