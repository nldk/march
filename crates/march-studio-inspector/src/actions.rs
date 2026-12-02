//! Inspector actions: read the declaration, build the edit operations,
//! apply them through the [`InspectorEnv`]. Refused (with a message, no
//! operation) for generated declarations and files with syntax errors.

use crate::env::{Capture, InspectorEnv};
use crate::model::rows::{Item, print_block};
use crate::model::source::{DeclView, Doc, Node, SourceError};
use crate::model::{edit, pick};
use march_edit::{DeclPath, EditOp};
use march_studio_ui::{PickKind, PickRequest, Picked};

/// The document holding `decl` and its view.
pub fn load(
    env: &dyn InspectorEnv,
    decl: &DeclPath,
) -> Result<(std::sync::Arc<Doc>, DeclView), SourceError> {
    let text = env.text(&decl.file).ok_or(SourceError::NotFound)?;
    let doc = Doc::parse_with(&text, &env.schemas())?;
    let view = doc.view(decl, &env.schemas())?;
    Ok((doc, view))
}

/// Why `decl` cannot be edited now, if it cannot.
pub fn refusal(env: &dyn InspectorEnv, decl: &DeclPath) -> Option<String> {
    if let Some(why) = env.read_only(decl) {
        return Some(why);
    }
    let text = env.text(&decl.file)?;
    match Doc::parse_with(&text, &env.schemas()) {
        Err(SourceError::Broken(m)) => Some(format!("Fix the syntax error first: {m}")),
        _ => None,
    }
}

/// Applies `op` unless editing is refused; reports failures. `true` if applied.
pub fn apply(env: &mut dyn InspectorEnv, decl: &DeclPath, op: EditOp) -> bool {
    if let Some(why) = refusal(env, decl) {
        env.error(why);
        return false;
    }
    match env.apply(op) {
        Ok(()) => true,
        Err(e) => {
            env.error(e.to_string());
            false
        }
    }
}

/// `Some(result)` when `decl` is an unnamed child (`advisor { … }`),
/// which march-edit has no field edits for: the edit is a text rewrite, checked to
/// parse before it is applied.
fn unnamed_edit(
    env: &mut dyn InspectorEnv,
    decl: &DeclPath,
    part: edit::Part,
    value: Option<&str>,
) -> Option<bool> {
    let text = env.text(&decl.file)?;
    let schemas = env.schemas();
    let doc = Doc::parse_with(&text, &schemas).ok()?;
    let node = doc.orig_node(decl)?;
    if !matches!(node, Node::Unnamed { .. }) {
        return None;
    }
    let op = match edit::unnamed_set(&doc, decl, schemas.get(node.keyword()), part, value) {
        Ok(op) => op,
        Err(_) if value.is_none() => return Some(false),
        Err(e) => {
            env.error(format!("Cannot edit this: {e:?}"));
            return Some(false);
        }
    };
    if let EditOp::ReplaceText {
        start,
        end,
        text: t,
        ..
    } = &op
    {
        let mut new = text.clone();
        new.replace_range(*start as usize..*end as usize, t);
        if let Err(SourceError::Broken(m)) = Doc::parse(&new) {
            env.error(format!("That value is not valid MARCH: {m}"));
            return Some(false);
        }
    }
    Some(apply(env, decl, op))
}

/// What a 🗺️ button asks the map picker for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PickAsk {
    pub kind: PickKind,
    /// The value as it is, preselected.
    pub current: Option<Picked>,
}

/// Asks the map picker for a value of `decl`. `write` makes the edit with
/// [`pick::SENTINEL`] as the value — through the usual actions, on an env
/// that records instead of applying; the request's `on_pick` returns that
/// edit with the picked value (and its name comment) in place. `true` if a
/// request was made.
pub fn request_pick(
    env: &mut dyn InspectorEnv,
    decl: &DeclPath,
    ask: PickAsk,
    write: impl FnOnce(&mut dyn InspectorEnv) -> bool,
) -> bool {
    if let Some(why) = refusal(env, decl) {
        env.error(why);
        return false;
    }
    let (ops, errors) = {
        let mut cap = Capture::new(&*env);
        write(&mut cap);
        (cap.ops, cap.errors)
    };
    if let Some(e) = errors.into_iter().next() {
        env.error(e);
        return false;
    }
    if !ops.iter().any(pick::has_sentinel) {
        return false;
    }
    let text = env.text(&decl.file);
    env.pick(PickRequest {
        kind: ask.kind,
        current: ask.current,
        constraint: None,
        on_pick: pick::on_pick(ops, text),
    });
    true
}

pub fn set_field(
    env: &mut dyn InspectorEnv,
    decl: &DeclPath,
    field: &str,
    value: Option<String>,
) -> bool {
    if let Some(r) = unnamed_edit(env, decl, edit::Part::Field(field), value.as_deref()) {
        return r;
    }
    apply(env, decl, edit::set_field(decl, field, value))
}

pub fn set_clause(env: &mut dyn InspectorEnv, decl: &DeclPath, clause: &str, expr: &str) -> bool {
    let value = (!expr.trim().is_empty()).then_some(expr);
    if let Some(r) = unnamed_edit(env, decl, edit::Part::Clause(clause), value) {
        return r;
    }
    apply(
        env,
        decl,
        edit::set_clause(decl, clause, Some(expr.to_owned())),
    )
}

pub fn set_attribute(
    env: &mut dyn InspectorEnv,
    decl: &DeclPath,
    name: &str,
    args: Option<String>,
) -> bool {
    apply(env, decl, edit::set_attribute(decl, name, args))
}

/// Replaces a block (or the body, [`crate::BODY`]) with statements text.
pub fn set_statements(
    env: &mut dyn InspectorEnv,
    decl: &DeclPath,
    block: &str,
    stmts: &str,
) -> bool {
    if !crate::is_body(block) {
        if let Some(r) = unnamed_edit(env, decl, edit::Part::Block(block), Some(stmts)) {
            return r;
        }
        return apply(env, decl, edit::set_block(decl, block, stmts));
    }
    if let Some(why) = refusal(env, decl) {
        env.error(why);
        return false;
    }
    let Some(text) = env.text(&decl.file) else {
        return false;
    };
    let schemas = env.schemas();
    let op = Doc::parse_with(&text, &schemas).and_then(|doc| match doc.orig_node(decl) {
        // `expect { … }`-style children are not declarations to march-edit:
        // rewrite their text.
        Some(node @ Node::Unnamed { .. }) => {
            edit::set_body(&doc, decl, schemas.get(node.keyword()), stmts)
        }
        Some(_) => Ok(edit::set_block(decl, edit::BODY_BLOCK, stmts)),
        None => Err(SourceError::NotFound),
    });
    match op {
        Ok(op) => apply(env, decl, op),
        Err(e) => {
            env.error(format!("Cannot edit the statements: {e:?}"));
            false
        }
    }
}

/// Replaces a block with rows.
pub fn set_rows(env: &mut dyn InspectorEnv, decl: &DeclPath, block: &str, items: &[Item]) -> bool {
    set_statements(env, decl, block, &print_block(items))
}

pub fn move_child(
    env: &mut dyn InspectorEnv,
    parent: &DeclPath,
    keyword: &str,
    index: usize,
    up: bool,
) -> bool {
    let Some(text) = env.text(&parent.file) else {
        return false;
    };
    match Doc::parse_with(&text, &env.schemas())
        .and_then(|d| edit::move_child(&d, parent, keyword, index, up))
    {
        Ok(op) => apply(env, parent, op),
        Err(e) => {
            env.error(format!("Cannot move: {e:?}"));
            false
        }
    }
}

pub fn replace_decl(env: &mut dyn InspectorEnv, decl: &DeclPath, new_text: &str) -> bool {
    let Some(text) = env.text(&decl.file) else {
        return false;
    };
    match Doc::parse_with(&text, &env.schemas())
        .and_then(|d| edit::replace_decl(&d, decl, new_text))
    {
        Ok(op) => apply(env, decl, op),
        Err(e) => {
            env.error(format!("Cannot replace: {e:?}"));
            false
        }
    }
}

pub fn set_for_target(env: &mut dyn InspectorEnv, decl: &DeclPath, target: &str) -> bool {
    let Some(text) = env.text(&decl.file) else {
        return false;
    };
    match Doc::parse_with(&text, &env.schemas())
        .and_then(|d| edit::set_for_target(&d, decl, target))
    {
        Ok(op) => apply(env, decl, op),
        Err(e) => {
            env.error(format!("Cannot set the target: {e:?}"));
            false
        }
    }
}

/// Sets the `for` target to [`pick::SENTINEL`] (see [`request_pick`]),
/// replacing a name comment right after the old target too.
/// `path_is_target`: `for BEL` — the single path is the target.
pub fn set_for_target_to_pick(
    env: &mut dyn InspectorEnv,
    decl: &DeclPath,
    path_is_target: bool,
) -> bool {
    let Some(text) = env.text(&decl.file) else {
        return false;
    };
    let Ok(doc) = Doc::parse(&text) else {
        return false;
    };
    let Some(Node::Decl { decl: d, .. }) = doc.orig_node(decl) else {
        return false;
    };
    let Some(f) = &d.for_clause else {
        return false;
    };
    let (start, end, lead) = match (&f.target, f.path.last()) {
        (_, Some(last)) if path_is_target => (last.span.start, last.span.end, ""),
        (Some(t), _) => (t.span.start, t.span.end, ""),
        _ => (f.span.end, f.span.end, " "),
    };
    let end = crate::model::conds::value_end(&text, end as usize, text.len()) as u32;
    let op = EditOp::ReplaceText {
        file: decl.file.clone(),
        start,
        end,
        text: format!("{lead}{}", pick::SENTINEL),
    };
    apply(env, decl, op)
}

/// Adds a child declaration with the construct's required fields filled.
pub fn add_child(env: &mut dyn InspectorEnv, parent: &DeclPath, keyword: &str) -> Option<DeclPath> {
    let (_, view) = load(env, parent).ok()?;
    let schemas = env.schemas();
    let schema = schemas.get(keyword);
    let taken: Vec<String> = view
        .children
        .iter()
        .filter(|c| c.keyword == keyword)
        .map(|c| c.segment.clone())
        .collect();
    let name_kind = schema.map(|s| s.name.clone());
    use march_ir::construct::NameKind;
    let (header, segment) = match name_kind {
        Some(NameKind::Text) => {
            let n = edit::unique_name("New option", &taken);
            (format!("{keyword} {}", crate::model::text::quote(&n)), n)
        }
        Some(NameKind::None | NameKind::TextOptional) => {
            let segment = match taken.len() {
                0 => String::new(),
                n => format!("#{}", n + 1),
            };
            (keyword.to_owned(), segment)
        }
        _ => {
            let base: String = {
                let mut c = keyword.chars();
                match c.next() {
                    Some(f) => format!("New{}{}", f.to_uppercase(), c.as_str()),
                    None => "New".into(),
                }
            };
            let n = edit::unique_name(&base, &taken);
            (format!("{keyword} {n}"), n)
        }
    };
    let mut body = Vec::new();
    if let Some(s) = schema {
        for f in s.fields.iter().filter(|f| f.default.is_none()) {
            let kind = crate::model::values::kind_of_type(&f.ty);
            let v = match kind {
                crate::model::values::ValueKind::Text => crate::model::text::quote(&segment),
                k => crate::model::values::default_value(&k, env.data()),
            };
            body.push(format!("    {} = {v}", f.name));
        }
    }
    let text = if body.is_empty() {
        format!("{header} {{}}")
    } else {
        format!("{header} {{\n{}\n}}", body.join("\n"))
    };
    if !apply(env, parent, edit::add_child(parent, &text)) {
        return None;
    }
    let mut p = parent.clone();
    p.segments.push((keyword.to_owned(), segment));
    Some(p)
}

pub fn remove(env: &mut dyn InspectorEnv, decl: &DeclPath) -> bool {
    // Unnamed children (`advisor { … }`) are removed as text.
    if let Some(text) = env.text(&decl.file)
        && let Ok(doc) = Doc::parse_with(&text, &env.schemas())
        && let Some(Node::Unnamed { .. }) = doc.orig_node(decl)
        && let Ok(op) = edit::remove_text(&doc, decl)
    {
        return apply(env, decl, op);
    }
    apply(env, decl, edit::remove(decl))
}

pub fn rename(env: &mut dyn InspectorEnv, decl: &DeclPath, new_name: &str) -> bool {
    apply(env, decl, edit::rename(decl, new_name))
}
