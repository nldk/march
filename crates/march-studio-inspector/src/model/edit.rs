//! Edit operations built from Inspector actions. Values are MARCH text.
//!
//! Named blocks, fields, clauses, attributes and children use the node
//! operations of `march_edit` (`SetBlock` bodies are statements text with
//! 4-space nesting and no base indentation). The loose statements of a
//! body (an event option's effects), the `for` target, child reordering
//! and the advanced code box use `ReplaceText` on spans of the current
//! text, indented like their surroundings.

use super::source::{
    Doc, EntryRole, Node, SourceError, StmtRole, entry_role, loose_region, stmt_role,
};
use super::text::{indent_rest, line_indent};
use march_edit::{DeclPath, EditOp};
use march_ir::construct::ConstructSchema;
use march_syntax::ast::BodyEntryKind;

/// The block name `march-edit` uses for a declaration's loose body statements.
pub const BODY_BLOCK: &str = "body";

pub fn set_field(decl: &DeclPath, field: &str, value: Option<String>) -> EditOp {
    EditOp::SetField {
        decl: decl.clone(),
        field: field.to_owned(),
        value,
    }
}

/// `expr` empty or `None` removes the clause.
pub fn set_clause(decl: &DeclPath, clause: &str, expr: Option<String>) -> EditOp {
    EditOp::SetClause {
        decl: decl.clone(),
        clause: clause.to_owned(),
        expr: expr.filter(|e| !e.trim().is_empty()),
    }
}

/// Empty statements remove the block.
pub fn set_block(decl: &DeclPath, block: &str, stmts: &str) -> EditOp {
    EditOp::SetBlock {
        decl: decl.clone(),
        block: block.to_owned(),
        body: (!stmts.trim().is_empty()).then(|| stmts.to_owned()),
    }
}

pub fn set_attribute(decl: &DeclPath, name: &str, args: Option<String>) -> EditOp {
    EditOp::SetAttribute {
        decl: decl.clone(),
        name: name.to_owned(),
        args,
    }
}

pub fn rename(decl: &DeclPath, new_name: &str) -> EditOp {
    EditOp::RenameDecl {
        decl: decl.clone(),
        new_name: new_name.to_owned(),
    }
}

pub fn add_child(parent: &DeclPath, text: &str) -> EditOp {
    EditOp::AddDecl {
        file: parent.file.clone(),
        parent: Some(parent.clone()),
        text: text.to_owned(),
    }
}

pub fn remove(decl: &DeclPath) -> EditOp {
    EditOp::RemoveDecl { decl: decl.clone() }
}

fn line_start(text: &str, offset: usize) -> usize {
    text[..offset].rfind('\n').map_or(0, |i| i + 1)
}

fn line_end(text: &str, offset: usize) -> usize {
    text[offset..]
        .find('\n')
        .map_or(text.len(), |i| offset + i + 1)
}

fn replace(file: &DeclPath, start: usize, end: usize, text: String) -> EditOp {
    EditOp::ReplaceText {
        file: file.file.clone(),
        start: start as u32,
        end: end as u32,
        text,
    }
}

fn lines_with(prefix: &str, parts: &[String]) -> String {
    parts
        .iter()
        .map(|p| format!("{prefix}{}", indent_rest(p, prefix)))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Replaces the loose statements of a declaration body (see module docs).
pub fn set_body(
    doc: &Doc,
    decl: &DeclPath,
    schema: Option<&ConstructSchema>,
    stmts: &str,
) -> Result<EditOp, SourceError> {
    let text = &doc.orig;
    let node = doc.orig_node(decl).ok_or(SourceError::NotFound)?;
    let base = line_indent(text, node.span().start as usize).to_owned();
    let inner_indent = format!("{base}    ");
    let region = loose_region(text, node, schema);
    let stmts = stmts.trim_matches('\n');
    let mut parts: Vec<String> = Vec::new();
    if region.start < region.end {
        parts.extend(region.others.iter().cloned());
        if !stmts.is_empty() {
            parts.push(stmts.to_owned());
        }
        let own_line = text[line_start(text, region.start)..region.start]
            .trim()
            .is_empty();
        if own_line {
            let ls = line_start(text, region.start);
            if parts.is_empty() {
                return Ok(replace(decl, ls, line_end(text, region.end), String::new()));
            }
            let ind = line_indent(text, region.start).to_owned();
            return Ok(replace(decl, ls, region.end, lines_with(&ind, &parts)));
        }
        if parts.len() <= 1 && !stmts.contains('\n') {
            return Ok(replace(decl, region.start, region.end, parts.join("")));
        }
    }
    // No statements yet, or a one-line body: rewrite the braces' inside.
    let (open, close) = match node {
        Node::Decl { decl: d, .. } if d.body.is_some() => {
            (body_open(text, d), d.span.end as usize - 1)
        }
        Node::Unnamed { span, .. } => {
            let open = text[span.start as usize..].find('{').unwrap_or(0) + span.start as usize;
            (open, span.end as usize - 1)
        }
        Node::Decl { decl: d, .. } => {
            if stmts.is_empty() {
                return Err(SourceError::NotFound);
            }
            let at = d.span.end as usize;
            return Ok(replace(
                decl,
                at,
                at,
                format!(
                    " {{\n{}\n{base}}}",
                    lines_with(&inner_indent, &[stmts.to_owned()])
                ),
            ));
        }
    };
    if let Some(at) = region.insert_at.filter(|_| region.start == region.end) {
        if stmts.is_empty() {
            return Err(SourceError::NotFound);
        }
        return Ok(replace(
            decl,
            at,
            at,
            format!("{}\n", lines_with(&inner_indent, &[stmts.to_owned()])),
        ));
    }
    // One-line body `{ … }`: every entry on its own line.
    let mut all: Vec<String> = Vec::new();
    if let Node::Decl { decl: d, .. } = node
        && let Some(body) = &d.body
    {
        for e in body {
            let role = entry_role(e, schema);
            if role != EntryRole::Loose || matches!(e.kind, BodyEntryKind::CondGroup(_)) {
                all.push(text[e.span.start as usize..e.span.end as usize].to_owned());
            }
        }
    }
    if !stmts.is_empty() {
        all.push(stmts.to_owned());
    }
    let new = if all.is_empty() {
        String::new()
    } else {
        format!("\n{}\n{base}", lines_with(&inner_indent, &all))
    };
    Ok(replace(decl, open + 1, close, new))
}

/// A field, clause or block of an unnamed child (`advisor { … }`).
#[derive(Debug, Clone, Copy)]
pub enum Part<'a> {
    Field(&'a str),
    Clause(&'a str),
    Block(&'a str),
}

/// Sets (`Some`) or removes (`None`) a field, clause or block of the
/// unnamed child `decl` by rewriting its text (march-edit lists these
/// children but has no field edits for them). Values are MARCH text; block values are statements.
pub fn unnamed_set(
    doc: &Doc,
    decl: &DeclPath,
    schema: Option<&ConstructSchema>,
    part: Part,
    value: Option<&str>,
) -> Result<EditOp, SourceError> {
    let text = &doc.orig;
    let Some(Node::Unnamed { stmts, span, .. }) = doc.orig_node(decl) else {
        return Err(SourceError::NotFound);
    };
    let new = value.map(|v| match part {
        Part::Field(k) => format!("{k} = {}", v.trim()),
        Part::Clause(k) => format!("{k} ({})", v.trim()),
        Part::Block(k) => {
            let v = v.trim_matches('\n');
            if v.trim().is_empty() {
                format!("{k} {{}}")
            } else if !v.contains('\n') {
                format!("{k} {{ {} }}", v.trim())
            } else {
                format!("{k} {{\n{}\n}}", lines_with("    ", &[v.to_owned()]))
            }
        }
    });
    let existing = stmts.iter().find(|s| match (stmt_role(s, schema), part) {
        (StmtRole::Field { key, .. }, Part::Field(k)) => key.text == k,
        (StmtRole::Clause { name, .. }, Part::Clause(k)) => name.text == k,
        (StmtRole::Block { name }, Part::Block(k)) => name.text == k,
        _ => false,
    });
    let (s0, s1) = (span.start as usize, span.end as usize);
    match (existing, new) {
        (Some(s), Some(n)) => {
            let (a, b) = (s.span.start as usize, s.span.end as usize);
            Ok(replace(decl, a, b, indent_rest(&n, line_indent(text, a))))
        }
        (Some(s), None) => {
            let (a, b) = (s.span.start as usize, s.span.end as usize);
            let own_line = text[line_start(text, a)..a].trim().is_empty()
                && text[b..line_end(text, b)].trim().is_empty();
            if own_line {
                Ok(replace(
                    decl,
                    line_start(text, a),
                    line_end(text, b),
                    String::new(),
                ))
            } else {
                Ok(replace(decl, a, b, String::new()))
            }
        }
        (None, None) => Err(SourceError::NotFound),
        (None, Some(n)) => {
            let open = text[s0..].find('{').map_or(s0, |i| s0 + i);
            let close = s1 - 1;
            let base = line_indent(text, s0).to_owned();
            let inner_indent = format!("{base}    ");
            if text[open + 1..close].contains('\n') {
                let at = line_start(text, close);
                return Ok(replace(
                    decl,
                    at,
                    at,
                    format!("{}\n", lines_with(&inner_indent, &[n])),
                ));
            }
            let mut all: Vec<String> = stmts
                .iter()
                .map(|s| text[s.span.start as usize..s.span.end as usize].to_owned())
                .collect();
            all.push(n);
            Ok(replace(
                decl,
                open + 1,
                close,
                format!("\n{}\n{base}", lines_with(&inner_indent, &all)),
            ))
        }
    }
}

/// Removes the node `decl` with its lines (and the blank line before it
/// when it leaves two in a row).
pub fn remove_text(doc: &Doc, decl: &DeclPath) -> Result<EditOp, SourceError> {
    let text = &doc.orig;
    let s = doc.orig_node(decl).ok_or(SourceError::NotFound)?.span();
    let (a, b) = (s.start as usize, s.end as usize);
    let own_line = text[line_start(text, a)..a].trim().is_empty()
        && text[b..line_end(text, b)].trim().is_empty();
    if !own_line {
        return Ok(replace(decl, a, b, String::new()));
    }
    let (mut a, b) = (line_start(text, a), line_end(text, b));
    let blank_before = a > 0 && text[line_start(text, a - 1)..a].trim().is_empty();
    let blank_after =
        text[b..line_end(text, b)].trim().is_empty() || text[b..].trim_start().starts_with('}');
    if blank_before && blank_after && a > 0 {
        a = line_start(text, a - 1);
    }
    Ok(replace(decl, a, b, String::new()))
}

/// Offset of the `{` opening a declaration's body.
fn body_open(text: &str, d: &march_syntax::ast::GenericDecl) -> usize {
    let header_end = d
        .clauses
        .iter()
        .map(|c| c.span.end)
        .chain(d.for_clause.as_ref().map(|f| f.span.end))
        .chain(std::iter::once(d.keyword.span.end))
        .chain(d.name.as_ref().map(|n| match n {
            march_syntax::ast::DeclName::Ident(i) => i.span.end,
            march_syntax::ast::DeclName::Str(s) => s.span.end,
        }))
        .max()
        .unwrap_or(d.span.start) as usize;
    text[header_end..]
        .find('{')
        .map_or(header_end, |i| header_end + i)
}

/// Swaps child `index` of `parent` with its neighbour `index + delta`
/// (children with keyword `keyword`, in source order).
pub fn move_child(
    doc: &Doc,
    parent: &DeclPath,
    keyword: &str,
    index: usize,
    up: bool,
) -> Result<EditOp, SourceError> {
    let node = doc.orig_node(parent).ok_or(SourceError::NotFound)?;
    let kw = [keyword.to_owned()];
    let kids: Vec<_> = super::source::children(node, Some(&kw))
        .into_iter()
        .filter(|(n, _)| n.keyword() == keyword)
        .collect();
    let other = if up {
        index.checked_sub(1)
    } else {
        Some(index + 1)
    };
    let (Some(a), Some(b)) = (
        other.and_then(|o| kids.get(index.min(o))),
        other.and_then(|o| kids.get(index.max(o))),
    ) else {
        return Err(SourceError::NotFound);
    };
    let (sa, sb) = (a.0.span(), b.0.span());
    let t = &doc.orig;
    let ta = &t[sa.start as usize..sa.end as usize];
    let tb = &t[sb.start as usize..sb.end as usize];
    let between = &t[sa.end as usize..sb.start as usize];
    Ok(replace(
        parent,
        sa.start as usize,
        sb.end as usize,
        format!("{tb}{between}{ta}"),
    ))
}

/// Replaces the whole declaration (attributes included) with `new_text`
/// (dedented; indented like the declaration). The advanced code box.
pub fn replace_decl(doc: &Doc, decl: &DeclPath, new_text: &str) -> Result<EditOp, SourceError> {
    let node = doc.orig_node(decl).ok_or(SourceError::NotFound)?;
    let s = node.span();
    let ind = line_indent(&doc.orig, s.start as usize);
    Ok(replace(
        decl,
        s.start as usize,
        s.end as usize,
        indent_rest(new_text.trim_matches('\n'), ind),
    ))
}

/// Sets the `for` clause's target (`for Country BEL` → `GER`).
pub fn set_for_target(doc: &Doc, decl: &DeclPath, target: &str) -> Result<EditOp, SourceError> {
    let Some(Node::Decl { decl: d, .. }) = doc.orig_node(decl) else {
        return Err(SourceError::NotFound);
    };
    let f = d.for_clause.as_ref().ok_or(SourceError::NotFound)?;
    match &f.target {
        Some(t) => Ok(replace(
            decl,
            t.span.start as usize,
            t.span.end as usize,
            target.to_owned(),
        )),
        None => Ok(replace(
            decl,
            f.span.end as usize,
            f.span.end as usize,
            format!(" {target}"),
        )),
    }
}

/// A name not used by `taken`: `base`, `base2`, `base3` …
pub fn unique_name(base: &str, taken: &[String]) -> String {
    if !taken.iter().any(|t| t == base) {
        return base.to_owned();
    }
    (2..)
        .map(|n| format!("{base}{n}"))
        .find(|c| !taken.contains(c))
        .unwrap_or_default()
}
