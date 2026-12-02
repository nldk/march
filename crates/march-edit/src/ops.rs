//! [`EditOp`]s as text changes on one document.
//!
//! Each operation splices new text into the file, then re-prints just the
//! node(s) it touched with `march_syntax::format_node` (re-indented to the
//! node's line, in the file's indent unit and newline style). Inserted
//! entries go on their own line after the anchor's line; in a one-line body
//! (or a declaration without one) the smallest enclosing declaration is
//! re-printed instead. Removals delete whole lines when the node is alone on
//! them. The result must not have more parse errors than before.

use crate::doc::{
    Parse, blank, describe, indent_at, indent_unit, line_start, newline, next_line, reindent,
    rest_of_line_free, splice, with_newlines,
};
use crate::find::{self, Found};
use crate::schema::Schema;
use crate::{DeclPath, EditError, EditOp};
use march_diagnostics::FileId;
use march_syntax::ast::{BodyEntry, BodyEntryKind, Expr, ExprKind, GenericDecl, ItemKind, StrPart};
use std::collections::HashMap;
use std::path::Path;

pub(crate) struct Ctx<'a> {
    pub file: &'a Path,
    pub text: &'a str,
    pub parse: &'a Parse,
    pub schemas: &'a HashMap<String, Schema>,
}

/// Where to insert a body entry.
#[derive(Clone, Copy)]
enum Anchor {
    /// After the node ending at this offset.
    After(usize),
    /// First in the body.
    Start,
    /// Last in the body.
    End,
}

/// The new text of the document after `op`. `refs`: spans of references
/// to a declaration being renamed, when known from the checker.
pub(crate) fn apply(
    cx: &Ctx,
    op: &EditOp,
    refs: Option<Vec<(u32, u32)>>,
) -> Result<String, EditError> {
    let list = find::walk(cx.text, &cx.parse.ast, cx.schemas);
    let new = match op {
        EditOp::ReplaceText {
            start, end, text, ..
        } => return replace_text(cx, *start as usize, *end as usize, text),
        EditOp::SetField { decl, field, value } => {
            let f = cx.target(&list, decl)?;
            cx.set_field(&f, field, value.as_deref())?
        }
        EditOp::SetClause { decl, clause, expr } => {
            let f = cx.target(&list, decl)?;
            cx.set_clause(&f, clause, expr.as_deref())?
        }
        EditOp::SetBlock { decl, block, body } => {
            let f = cx.target(&list, decl)?;
            cx.set_block(&f, block, body.as_deref())?
        }
        EditOp::SetAttribute { decl, name, args } => {
            let f = cx.target(&list, decl)?;
            cx.set_attribute(&f, name, args.as_deref())?
        }
        EditOp::AddDecl { parent, text, .. } => {
            let body = with_newlines(&decl_text(text)?, cx.nl());
            match parent {
                None => cx.append_item(&body)?,
                Some(p) => {
                    let f = cx.target(&list, p)?;
                    let d = cx.generic(&f)?;
                    // Like its siblings: after a declaration that spans
                    // lines, a blank line first (`}` then the new one).
                    let blank = d.body.as_deref().and_then(<[_]>::last).is_some_and(|e| {
                        cx.text[e.span.start as usize..e.span.end as usize].contains('\n')
                    });
                    cx.insert_entry_spaced(&f, d, &body, Anchor::End, blank)?
                }
            }
        }
        EditOp::RemoveDecl { decl } => {
            let f = cx.target(&list, decl)?;
            cx.remove_decl(&f)
        }
        EditOp::RenameDecl { decl, new_name } => {
            let f = cx.target(&list, decl)?;
            cx.rename(&list, &f, new_name, refs)?
        }
    };
    cx.validate(&new)?;
    Ok(new)
}

fn replace_text(cx: &Ctx, start: usize, end: usize, text: &str) -> Result<String, EditError> {
    let t = cx.text;
    if start > end || end > t.len() || !t.is_char_boundary(start) || !t.is_char_boundary(end) {
        return Err(EditError::Invalid(format!(
            "{}: range {start}..{end} is outside the text or splits a character",
            cx.file.display()
        )));
    }
    Ok(splice(t, start, end, text))
}

fn invalid(what: &str, detail: impl std::fmt::Display) -> EditError {
    EditError::Invalid(format!("{what}: {detail}"))
}

fn ident_ok(s: &str) -> bool {
    let mut c = s.chars();
    c.next().is_some_and(|c| c.is_alphabetic() || c == '_')
        && c.all(|c| c.is_alphanumeric() || c == '_')
}

/// The first parse error of `text`, described.
fn first_error(text: &str) -> Option<String> {
    let p = Parse::new(FileId(0), text);
    p.errors.first().map(|d| describe(text, d))
}

/// `v` is one expression: returned trimmed.
fn expr_text(v: &str) -> Result<String, EditError> {
    let v = v.trim();
    let probe = format!("const __march_edit = {v}\n");
    let p = Parse::new(FileId(0), &probe);
    let one = p.ast.items.len() == 1 && matches!(p.ast.items[0].kind, ItemKind::Const(_));
    if v.is_empty() || p.has_errors() || !one {
        return Err(invalid(
            &format!("`{v}` is not a single MARCH expression"),
            first_error(&probe).unwrap_or_else(|| "extra code after it".into()),
        ));
    }
    Ok(v.to_owned())
}

/// `v` is a list of statements (a block body): returned trimmed.
fn stmts_text(v: &str) -> Result<String, EditError> {
    let v = v.trim();
    let probe = format!("effect __march_edit() {{\n{v}\n}}\n");
    let p = Parse::new(FileId(0), &probe);
    if p.has_errors() || p.ast.items.len() != 1 {
        return Err(invalid(
            "the block's code does not parse",
            first_error(&probe).unwrap_or_else(|| "it closes the block early".into()),
        ));
    }
    Ok(v.to_owned())
}

/// `v` is one or more declarations: returned trimmed.
fn decl_text(v: &str) -> Result<String, EditError> {
    let v = v.trim();
    let p = Parse::new(FileId(0), v);
    if p.has_errors() || p.ast.items.is_empty() {
        return Err(invalid(
            "the new declaration does not parse",
            first_error(v).unwrap_or_else(|| "it is empty".into()),
        ));
    }
    Ok(v.to_owned())
}

/// A string literal holding `s`.
fn quote(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '$' => out.push_str("\\$"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Single-identifier paths named `name` in `e`.
fn idents(e: &Expr, name: &str, out: &mut Vec<(u32, u32)>) {
    match &e.kind {
        ExprKind::Path(p) if p.len() == 1 && p[0].text == name => {
            out.push((p[0].span.start, p[0].span.end))
        }
        ExprKind::Field { base, .. } => idents(base, name, out),
        ExprKind::Call { callee, args } => {
            idents(callee, name, out);
            for a in args {
                idents(&a.value, name, out);
            }
        }
        ExprKind::Index { base, index } => {
            idents(base, name, out);
            idents(index, name, out);
        }
        ExprKind::Unary { operand, .. } => idents(operand, name, out),
        ExprKind::Binary { lhs, rhs, .. } => {
            idents(lhs, name, out);
            idents(rhs, name, out);
        }
        ExprKind::List(items) => items.iter().for_each(|i| idents(i, name, out)),
        ExprKind::Duration { amount, .. } => idents(amount, name, out),
        ExprKind::Str(s) => {
            for p in &s.parts {
                if let StrPart::Interp(e) = p {
                    idents(e, name, out);
                }
            }
        }
        _ => {}
    }
}

impl<'a> Ctx<'a> {
    fn nl(&self) -> &'static str {
        newline(self.text)
    }

    /// The editable declaration at `decl`.
    fn target(&self, list: &[Found<'a>], decl: &DeclPath) -> Result<Found<'a>, EditError> {
        let Some(f) = find::resolve(list, &decl.segments) else {
            return Err(match self.parse.errors.first() {
                Some(e) => self.broken(e),
                None => EditError::NotFound(decl.clone()),
            });
        };
        if let Some(e) = self.parse.error_in(f.span.start, f.span.end) {
            return Err(self.broken(e));
        }
        if f.generated {
            return Err(EditError::Invalid(format!(
                "`{} {}` is produced by compile-time code or a class; edit its source code instead",
                f.keyword, f.name
            )));
        }
        Ok(f.clone())
    }

    fn broken(&self, e: &march_diagnostics::Diagnostic) -> EditError {
        EditError::Broken {
            file: self.file.to_owned(),
            message: describe(self.text, e),
        }
    }

    fn generic(&self, f: &Found<'a>) -> Result<&'a GenericDecl, EditError> {
        f.generic().ok_or_else(|| {
            EditError::Invalid(format!(
                "`{} {}` has no fields, clauses or blocks; edit it as code",
                f.keyword, f.name
            ))
        })
    }

    fn schema(&self, keyword: &str) -> Option<&Schema> {
        self.schemas.get(keyword)
    }

    /// The schema a declaration uses: `extend keyword …` takes the
    /// keyword's `form extend` schema ([`crate::schema::load`]).
    fn decl_schema(&self, d: &GenericDecl) -> Option<&Schema> {
        if d.extend {
            self.schemas.get(&format!("extend {}", d.keyword.text))
        } else {
            self.schema(&d.keyword.text)
        }
    }

    /// The edit must not add parse errors.
    fn validate(&self, new: &str) -> Result<(), EditError> {
        let p = Parse::new(FileId(0), new);
        if p.errors.len() > self.parse.errors.len() {
            let msg = p
                .errors
                .first()
                .map(|d| describe(new, d))
                .unwrap_or_default();
            return Err(invalid("the edit would break the file", msg));
        }
        Ok(())
    }

    /// Re-prints the nodes in `start..end` of `text`.
    fn reformat(&self, text: &str, start: usize, end: usize) -> Result<String, EditError> {
        let Some(f) = march_syntax::format_node(text, start as u32, end as u32) else {
            let p = Parse::new(FileId(0), text);
            let msg = match p.error_in(start as u32, end as u32) {
                Some(d) => describe(text, d),
                None => "the new code is not a complete declaration or statement".into(),
            };
            return Err(invalid("the edit does not parse", msg));
        };
        let base = indent_at(text, start).to_owned();
        let r = reindent(&f, &base, &indent_unit(self.text), self.nl());
        Ok(splice(text, start, end, &r))
    }

    /// `{ … }` of `d`: offsets of the braces and whether they are on one line.
    fn braces(&self, d: &GenericDecl) -> Option<(usize, usize, bool)> {
        d.body.as_ref()?;
        let close = d.span.end.checked_sub(1)?;
        let open = *self.parse.braces.get(&close)?;
        let (open, close) = (open as usize, close as usize);
        Some((open, close, !self.text[open..close].contains('\n')))
    }

    /// Inserts `entry` (one or more body entries) into `d`'s body.
    fn insert_entry(
        &self,
        f: &Found,
        d: &GenericDecl,
        entry: &str,
        anchor: Anchor,
    ) -> Result<String, EditError> {
        self.insert_entry_spaced(f, d, entry, anchor, false)
    }

    /// [`Ctx::insert_entry`]; `blank`: an empty line before the entry when
    /// it goes on its own line after another entry.
    fn insert_entry_spaced(
        &self,
        f: &Found,
        d: &GenericDecl,
        entry: &str,
        anchor: Anchor,
        blank: bool,
    ) -> Result<String, EditError> {
        let t = self.text;
        let whole = |pos: usize, ins: String| {
            let new = splice(t, pos, pos, &ins);
            self.reformat(&new, f.span.start as usize, f.span.end as usize + ins.len())
        };
        let Some((open, close, one_line)) = self.braces(d) else {
            return whole(d.span.end as usize, format!(" {{\n{entry}\n}}"));
        };
        let entries = d.body.as_deref().unwrap_or_default();
        let anchor = match anchor {
            Anchor::End => entries
                .last()
                .map_or(Anchor::Start, |e| Anchor::After(e.span.end as usize)),
            a => a,
        };
        if one_line {
            let pos = match anchor {
                Anchor::After(e) => e,
                _ => open + 1,
            };
            return whole(pos, format!("\n{entry}\n"));
        }
        let unit = indent_unit(t);
        let place = match anchor {
            Anchor::After(e) if rest_of_line_free(t, e) => {
                Some((next_line(t, e), indent_at(t, e).to_owned()))
            }
            Anchor::Start if rest_of_line_free(t, open + 1) => {
                let indent = match entries.first() {
                    Some(e) => indent_at(t, e.span.start as usize).to_owned(),
                    None => format!("{}{unit}", indent_at(t, close)),
                };
                Some((next_line(t, open + 1), indent))
            }
            _ => None,
        };
        let Some((pos, indent)) = place else {
            let pos = match anchor {
                Anchor::After(e) => e,
                _ => open + 1,
            };
            return whole(pos, format!("\n{entry}\n"));
        };
        let gap = if blank && matches!(anchor, Anchor::After(_)) {
            self.nl()
        } else {
            ""
        };
        let ins = format!("{gap}{indent}{entry}{}", self.nl());
        let new = splice(t, pos, pos, &ins);
        let s = pos + gap.len() + indent.len();
        self.reformat(&new, s, s + entry.len())
    }

    /// Removes `start..end`: whole lines when nothing else is on them (a
    /// trailing comment goes too), else the span and the spaces after it.
    fn remove_range(&self, start: usize, end: usize) -> String {
        let t = self.text;
        let ls = line_start(t, start);
        if blank(t, ls, start) && rest_of_line_free(t, end) {
            let mut s = ls;
            let mut e = next_line(t, end);
            let line_blank = |a: usize| blank(t, a, crate::doc::line_end(t, a));
            let prev_blank = ls > 0 && line_blank(line_start(t, ls - 1));
            let next_blank = e < t.len() && line_blank(e);
            let next_closes = t[e..].trim_start().starts_with('}') || e >= t.len();
            let prev_opens = ls > 0 && t[..ls].trim_end().ends_with('{');
            if prev_blank && (next_blank || next_closes) {
                s = line_start(t, ls - 1);
            } else if next_blank && (prev_opens || ls == 0) {
                e = next_line(t, e);
            }
            return splice(t, s, e, "");
        }
        let after = t[end..].len() - t[end..].trim_start_matches([' ', '\t']).len();
        if after > 0 {
            splice(t, start, end + after, "")
        } else {
            let before = t[..start].len() - t[..start].trim_end_matches([' ', '\t']).len();
            splice(t, start - before, end, "")
        }
    }

    fn set_field(&self, f: &Found, field: &str, value: Option<&str>) -> Result<String, EditError> {
        let d = self.generic(f)?;
        if !ident_ok(field) {
            return Err(EditError::Invalid(format!("`{field}` is not a field name")));
        }
        let entries = d.body.as_deref().unwrap_or_default();
        let existing = entries
            .iter()
            .find(|e| matches!(&e.kind, BodyEntryKind::Field { key, .. } if key.text == field));
        match (existing, value) {
            (Some(e), Some(v)) => {
                let v = expr_text(v)?;
                let BodyEntryKind::Field { value: old, .. } = &e.kind else {
                    unreachable!()
                };
                let (vs, ve) = (old.span.start as usize, e.span.end as usize);
                let new = splice(self.text, vs, ve, &v);
                let end = e.span.end as usize + v.len() - (ve - vs);
                self.reformat(&new, e.span.start as usize, end)
            }
            (None, Some(v)) => {
                let v = expr_text(v)?;
                let anchor = entries
                    .iter()
                    .rev()
                    .find(|e| matches!(e.kind, BodyEntryKind::Field { .. }))
                    .map_or(Anchor::Start, |e| Anchor::After(e.span.end as usize));
                self.insert_entry(f, d, &format!("{field} = {v}"), anchor)
            }
            (Some(e), None) => Ok(self.remove_range(e.span.start as usize, e.span.end as usize)),
            (None, None) => Ok(self.text.to_owned()),
        }
    }

    /// End of `d`'s header (keyword, name, `for`, clauses).
    fn header_end(d: &GenericDecl) -> u32 {
        Self::header_end_before(d, d.clauses.len())
    }

    /// End of `d`'s header up to (without) its clause `n`.
    fn header_end_before(d: &GenericDecl, n: usize) -> u32 {
        let mut end = d.keyword.span.end;
        if let Some(n) = &d.name {
            end = end.max(n.span().end);
        }
        if let Some(fc) = &d.for_clause {
            end = end.max(fc.span.end);
        }
        d.clauses[..n].iter().fold(end, |e, c| e.max(c.span.end))
    }

    fn set_clause(&self, f: &Found, clause: &str, expr: Option<&str>) -> Result<String, EditError> {
        let d = self.generic(f)?;
        if !ident_ok(clause) {
            return Err(EditError::Invalid(format!(
                "`{clause}` is not a clause name"
            )));
        }
        let entries = d.body.as_deref().unwrap_or_default();
        let header = d.clauses.iter().position(|c| c.name.text == clause);
        let body = entries.iter().find(|e| {
            matches!(&e.kind, BodyEntryKind::ClauseOrCall { name, args }
                if name.text == clause && args.len() == 1 && args[0].name.is_none())
        });
        let expr = expr.map(expr_text).transpose()?;
        let t = self.text;
        match (header, body, expr) {
            (Some(i), _, Some(x)) => {
                let c = &d.clauses[i];
                Ok(splice(
                    t,
                    c.name.span.end as usize,
                    c.span.end as usize,
                    &format!(" ({x})"),
                ))
            }
            (Some(i), _, None) => {
                let c = &d.clauses[i];
                let from = Self::header_end_before(d, i).min(c.span.start) as usize;
                Ok(splice(t, from, c.span.end as usize, ""))
            }
            (None, Some(e), Some(x)) => {
                let BodyEntryKind::ClauseOrCall { name, .. } = &e.kind else {
                    unreachable!()
                };
                let sep = if t[name.span.end as usize..].starts_with([' ', '\t']) {
                    " "
                } else {
                    ""
                };
                let ins = format!("{sep}({x})");
                let (s, end) = (name.span.end as usize, e.span.end as usize);
                let new = splice(t, s, end, &ins);
                self.reformat(&new, e.span.start as usize, s + ins.len())
            }
            (None, Some(e), None) => {
                Ok(self.remove_range(e.span.start as usize, e.span.end as usize))
            }
            (None, None, None) => Ok(t.to_owned()),
            (None, None, Some(x)) => {
                let refs = self
                    .decl_schema(d)
                    .and_then(|s| s.clauses.get(clause))
                    .copied()
                    .unwrap_or(false);
                if refs {
                    let pos = Self::header_end(d) as usize;
                    return Ok(splice(t, pos, pos, &format!(" {clause} ({x})")));
                }
                let anchor = entries
                    .iter()
                    .rev()
                    .find(|e| {
                        matches!(
                            e.kind,
                            BodyEntryKind::Field { .. } | BodyEntryKind::ClauseOrCall { .. }
                        )
                    })
                    .map_or(Anchor::Start, |e| Anchor::After(e.span.end as usize));
                self.insert_entry(f, d, &format!("{clause} ({x})"), anchor)
            }
        }
    }

    fn set_block(&self, f: &Found, block: &str, body: Option<&str>) -> Result<String, EditError> {
        let d = self.generic(f)?;
        if !ident_ok(block) {
            return Err(EditError::Invalid(format!("`{block}` is not a block name")));
        }
        if block == "body"
            && let Some(s) = self.decl_schema(d)
            && s.statement_body()
            && !s.blocks.iter().any(|b| b == "body")
        {
            return self.set_body(f, d, s, body);
        }
        let entries = d.body.as_deref().unwrap_or_default();
        let existing = entries
            .iter()
            .find(|e| matches!(&e.kind, BodyEntryKind::Block { name, .. } if name.text == block));
        let body = body
            .map(|b| stmts_text(b).map(|b| with_newlines(&b, self.nl())))
            .transpose()?;
        let block_text = |b: &str, one_line: bool| {
            if b.is_empty() {
                format!("{block} {{}}")
            } else if one_line && !b.contains('\n') {
                format!("{block} {{ {b} }}")
            } else {
                format!("{block} {{\n{b}\n}}")
            }
        };
        let t = self.text;
        match (existing, body) {
            (Some(e), Some(b)) => {
                let BodyEntryKind::Block { name, .. } = &e.kind else {
                    unreachable!()
                };
                let (s, end) = (name.span.start as usize, e.span.end as usize);
                let one_line = !t[s..end].contains('\n');
                let new_block = block_text(&b, one_line);
                let new = splice(t, s, end, &new_block);
                self.reformat(&new, e.span.start as usize, s + new_block.len())
            }
            (None, Some(b)) => {
                let anchor = entries
                    .iter()
                    .rev()
                    .find(|e| !matches!(e.kind, BodyEntryKind::Nested(_)))
                    .map_or(Anchor::Start, |e| Anchor::After(e.span.end as usize));
                self.insert_entry(f, d, &block_text(&b, false), anchor)
            }
            (Some(e), None) => Ok(self.remove_range(e.span.start as usize, e.span.end as usize)),
            (None, None) => Ok(t.to_owned()),
        }
    }

    /// The loose statements of a `body: effect|trigger` construct.
    fn set_body(
        &self,
        f: &Found,
        d: &GenericDecl,
        s: &Schema,
        body: Option<&str>,
    ) -> Result<String, EditError> {
        let entries = d.body.as_deref().unwrap_or_default();
        let loose = |e: &BodyEntry| match &e.kind {
            BodyEntryKind::Field { key, .. } => !s.fields.contains(&key.text),
            BodyEntryKind::ClauseOrCall { name, .. } => !s.clauses.contains_key(&name.text),
            BodyEntryKind::Block { name, .. } => !s.blocks.contains(&name.text),
            BodyEntryKind::Nested(_) | BodyEntryKind::Comptime(_) => false,
            BodyEntryKind::CondGroup(_) | BodyEntryKind::Stmt(_) => true,
        };
        let idx: Vec<usize> = (0..entries.len()).filter(|&i| loose(&entries[i])).collect();
        if idx.windows(2).any(|w| w[1] != w[0] + 1) {
            return Err(EditError::Invalid(format!(
                "the statements of `{} {}` are mixed with its fields; edit them as code",
                f.keyword, f.name
            )));
        }
        let b = with_newlines(&stmts_text(body.unwrap_or_default())?, self.nl());
        let t = self.text;
        let (Some(&first), Some(&last)) = (idx.first(), idx.last()) else {
            if b.is_empty() {
                return Ok(t.to_owned());
            }
            let anchor = entries
                .iter()
                .rev()
                .find(|e| !matches!(e.kind, BodyEntryKind::Nested(_)))
                .map_or(Anchor::Start, |e| Anchor::After(e.span.end as usize));
            return self.insert_entry(f, d, &b, anchor);
        };
        let (s0, e0) = (
            entries[first].span.start as usize,
            entries[last].span.end as usize,
        );
        if b.is_empty() {
            return Ok(self.remove_range(s0, e0));
        }
        let new = splice(t, s0, e0, &b);
        let one_line = self.braces(d).is_some_and(|(_, _, o)| o);
        if one_line && (b.contains('\n') || Parse::new(FileId(0), &b).ast.items.len() > 1) {
            let end = f.span.end as usize + b.len() - (e0 - s0);
            return self.reformat(&new, f.span.start as usize, end);
        }
        self.reformat(&new, s0, s0 + b.len())
    }

    fn set_attribute(
        &self,
        f: &Found,
        name: &str,
        args: Option<&str>,
    ) -> Result<String, EditError> {
        if !ident_ok(name) {
            return Err(EditError::Invalid(format!(
                "`{name}` is not an attribute name"
            )));
        }
        let new_attr = match args.map(str::trim) {
            None => None,
            Some("") => Some(format!("@{name}")),
            Some(a) => Some(format!("@{name}({a})")),
        };
        if let Some(a) = &new_attr {
            let probe = format!("{a}\nconst __march_edit = 1\n");
            let p = Parse::new(FileId(0), &probe);
            if p.has_errors() || p.ast.items.len() != 1 || p.ast.items[0].attrs.len() != 1 {
                return Err(invalid(
                    &format!("`{a}` is not one attribute"),
                    first_error(&probe).unwrap_or_default(),
                ));
            }
        }
        let t = self.text;
        let existing = f.attrs.iter().find(|a| a.name.text == name);
        match (existing, new_attr) {
            (Some(a), Some(n)) => Ok(splice(t, a.span.start as usize, a.span.end as usize, &n)),
            (Some(a), None) => Ok(self.remove_range(a.span.start as usize, a.span.end as usize)),
            (None, Some(n)) => Ok(self.add_attribute(f, &n)),
            (None, None) => Ok(t.to_owned()),
        }
    }

    /// The edit putting attribute text `attr` on `f` (after its attributes).
    fn attribute_insert(&self, f: &Found, attr: &str) -> (usize, String) {
        let t = self.text;
        if let Some(last) = f.attrs.last() {
            let indent = indent_at(t, last.span.start as usize);
            return (
                last.span.end as usize,
                format!("{}{indent}{attr}", self.nl()),
            );
        }
        let pos = f.span.start as usize;
        if blank(t, line_start(t, pos), pos) {
            (pos, format!("{attr}{}{}", self.nl(), indent_at(t, pos)))
        } else {
            (pos, format!("{attr} "))
        }
    }

    fn add_attribute(&self, f: &Found, attr: &str) -> String {
        let (pos, ins) = self.attribute_insert(f, attr);
        splice(self.text, pos, pos, &ins)
    }

    fn append_item(&self, body: &str) -> Result<String, EditError> {
        let t = self.text;
        let nl = self.nl();
        let mut prefix = String::new();
        if !t.trim().is_empty() {
            if !t.ends_with('\n') {
                prefix.push_str(nl);
            }
            let trimmed = t.trim_end_matches([' ', '\t', '\r']);
            let blank_last = trimmed.ends_with("\n\n") || trimmed.ends_with("\n\r\n");
            if !blank_last {
                prefix.push_str(nl);
            }
        }
        let start = t.len() + prefix.len();
        let new = format!("{t}{prefix}{body}{nl}");
        self.reformat(&new, start, start + body.len())
    }

    fn remove_decl(&self, f: &Found) -> String {
        let t = self.text;
        let mut start = f.span.start as usize;
        // `///` doc lines right above go too.
        loop {
            let ls = line_start(t, start);
            if ls == 0 || !blank(t, ls, start) {
                break;
            }
            let prev = line_start(t, ls - 1);
            if !t[prev..ls].trim_start().starts_with("///") {
                break;
            }
            start = prev;
        }
        self.remove_range(start, f.span.end as usize)
    }

    fn rename(
        &self,
        list: &[Found<'a>],
        f: &Found<'a>,
        new_name: &str,
        refs: Option<Vec<(u32, u32)>>,
    ) -> Result<String, EditError> {
        let Some(ns) = f.name_span else {
            return Err(EditError::Invalid(format!(
                "`{}` has no name to change",
                f.keyword
            )));
        };
        let new_name = new_name.trim();
        if new_name == f.name {
            return Ok(self.text.to_owned());
        }
        let mut edits: Vec<(usize, usize, String)> = Vec::new();
        if f.string_name {
            edits.push((ns.start as usize, ns.end as usize, quote(new_name)));
        } else {
            if !ident_ok(new_name) {
                return Err(EditError::Invalid(format!(
                    "`{new_name}` is not a valid name (letters, digits and `_`, not starting with a digit)"
                )));
            }
            edits.push((ns.start as usize, ns.end as usize, new_name.to_owned()));
            let refs = refs.unwrap_or_else(|| self.sibling_refs(list, f));
            for (s, e) in refs {
                let (s, e) = (s as usize, e as usize);
                if self.text.get(s..e) == Some(f.name.as_str()) && s != ns.start as usize {
                    edits.push((s, e, new_name.to_owned()));
                }
            }
            let keeps_id = f
                .attrs
                .iter()
                .any(|a| a.name.text == "id" || a.name.text == "renamedFrom");
            let id_bearing = f
                .generic()
                .and_then(|d| self.decl_schema(d))
                .is_some_and(Schema::id_bearing);
            if id_bearing && !keeps_id {
                let (pos, ins) = self.attribute_insert(f, &format!("@renamedFrom({})", f.name));
                edits.push((pos, pos, ins));
            }
        }
        edits.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.cmp(&a.1)));
        edits.dedup_by(|a, b| a.0 == b.0 && a.1 == b.1);
        let mut text = self.text.to_owned();
        let mut limit = usize::MAX;
        for (s, e, new) in edits {
            if e > limit {
                continue;
            }
            text = splice(&text, s, e, &new);
            limit = s;
        }
        Ok(text)
    }

    /// References to `f` by name in its siblings' headers, body clauses and
    /// attributes (`requires (X)`, `@layout(below: X)`), when the checker
    /// cannot tell.
    fn sibling_refs(&self, list: &[Found<'a>], f: &Found<'a>) -> Vec<(u32, u32)> {
        let mut out = Vec::new();
        for s in list.iter().filter(|s| s.parent == f.parent) {
            for a in s.attrs {
                for arg in &a.args {
                    idents(&arg.value, &f.name, &mut out);
                }
            }
            let Some(d) = s.generic() else {
                continue;
            };
            for c in &d.clauses {
                idents(&c.value, &f.name, &mut out);
            }
            let clauses = self.decl_schema(d).map(|s| &s.clauses);
            for e in d.body.iter().flatten() {
                if let BodyEntryKind::ClauseOrCall { name, args } = &e.kind
                    && clauses.is_some_and(|c| c.contains_key(&name.text))
                {
                    for a in args {
                        idents(&a.value, &f.name, &mut out);
                    }
                }
            }
        }
        out
    }
}
