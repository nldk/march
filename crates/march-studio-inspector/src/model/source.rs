//! Finds the declaration a [`DeclPath`] names and describes it in
//! **canonical** text (what `march fmt` prints), plus the spans in the
//! original text that edits replace.
//!
//! Path segments: `(keyword, name)` from the top level, where `name` is the
//! identifier, the plain text of a string name (`option "Good"` → `Good`),
//! or `#<n>` (1-based among siblings with that keyword) for unnamed
//! children (`expect { … }`). Declarations inside `@if(…) { }` groups are
//! found as if the group were not there.

use super::text::{column, dedent};
use march_diagnostics::{FileId, Span};
use march_edit::DeclPath;
use march_ir::construct::ConstructSchema;
use march_syntax::ast::*;
use std::collections::HashMap;

/// Construct schemas by keyword.
pub type Schemas = HashMap<String, ConstructSchema>;

/// A parsed document: the original text and its canonical form.
pub struct Doc {
    pub orig: String,
    pub canon: String,
    orig_ast: SourceFile,
    canon_ast: SourceFile,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SourceError {
    /// The file has syntax errors (first message).
    Broken(String),
    NotFound,
}

/// A located declaration node.
#[derive(Clone, Copy)]
pub enum Node<'a> {
    Decl {
        attrs: &'a [Attribute],
        decl: &'a GenericDecl,
        /// Item / entry span, attributes included.
        span: Span,
    },
    /// `keyword { stmts }` child of a `name none` construct.
    Unnamed {
        attrs: &'a [Attribute],
        keyword: &'a Ident,
        stmts: &'a [Stmt],
        span: Span,
    },
}

impl<'a> Node<'a> {
    pub fn span(&self) -> Span {
        match self {
            Node::Decl { span, .. } | Node::Unnamed { span, .. } => *span,
        }
    }
    pub fn attrs(&self) -> &'a [Attribute] {
        match self {
            Node::Decl { attrs, .. } | Node::Unnamed { attrs, .. } => attrs,
        }
    }
    pub fn keyword(&self) -> &'a str {
        match self {
            Node::Decl { decl, .. } => &decl.keyword.text,
            Node::Unnamed { keyword, .. } => &keyword.text,
        }
    }
}

/// One attribute: `@name` (args `None`) or `@name(args)`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AttrView {
    pub name: String,
    pub args: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChildView {
    pub keyword: String,
    /// The path segment name (see the module docs).
    pub segment: String,
    /// Display name (`#2` for unnamed children).
    pub display: String,
}

/// A declaration in canonical text.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DeclView {
    pub keyword: String,
    pub name: String,
    /// The name was written as a string (`option "Good"`).
    pub name_is_str: bool,
    pub for_path: Vec<String>,
    pub for_target: Option<String>,
    pub attrs: Vec<AttrView>,
    /// Schema fields as written: (key, value text).
    pub fields: Vec<(String, String)>,
    /// Schema clauses (header or body): (name, expression text).
    pub clauses: Vec<(String, String)>,
    /// Schema blocks: (name, statements text, dedented).
    pub blocks: Vec<(String, String)>,
    /// Loose statements of the body (effect/trigger bodies), dedented,
    /// blank lines kept. Empty when there are none.
    pub body: String,
    pub children: Vec<ChildView>,
    /// Canonical text of the whole declaration (attributes included).
    pub text: String,
}

impl DeclView {
    pub fn field(&self, name: &str) -> Option<&str> {
        self.fields
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    }
    pub fn clause(&self, name: &str) -> Option<&str> {
        self.clauses
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    }
    pub fn block(&self, name: &str) -> Option<&str> {
        self.blocks
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    }
    pub fn attr(&self, name: &str) -> Option<&AttrView> {
        self.attrs.iter().find(|a| a.name == name)
    }
}

fn first_error(diags: &[march_diagnostics::Diagnostic]) -> Option<String> {
    diags
        .iter()
        .find(|d| d.severity == march_diagnostics::Severity::Error)
        .map(|d| d.message.clone())
}

impl Doc {
    pub fn parse(text: &str) -> Result<Doc, SourceError> {
        let (orig_ast, diags) = march_syntax::parse(FileId(0), text);
        if let Some(m) = first_error(&diags) {
            return Err(SourceError::Broken(m));
        }
        let canon = march_syntax::format(text)
            .map_err(|d| SourceError::Broken(first_error(&d).unwrap_or_default()))?;
        let (canon_ast, _) = march_syntax::parse(FileId(0), &canon);
        Ok(Doc {
            orig: text.to_owned(),
            canon,
            orig_ast,
            canon_ast,
        })
    }

    /// The node in the original text.
    pub fn orig_node(&self, path: &DeclPath) -> Option<Node<'_>> {
        find(&self.orig_ast, path)
    }

    /// The node in the canonical text.
    pub fn canon_node(&self, path: &DeclPath) -> Option<Node<'_>> {
        find(&self.canon_ast, path)
    }

    /// Every top-level declaration (keyword, segment name).
    pub fn top_level(&self) -> Vec<(String, String)> {
        let mut out = Vec::new();
        let mut counts = HashMap::new();
        fn walk(
            items: &[Item],
            out: &mut Vec<(String, String)>,
            counts: &mut HashMap<String, usize>,
        ) {
            for it in items {
                match &it.kind {
                    ItemKind::Declaration(d) => {
                        let n = counts.entry(d.keyword.text.clone()).or_insert(0);
                        *n += 1;
                        out.push((d.keyword.text.clone(), segment_name(d, *n)));
                    }
                    ItemKind::CondGroup(g) => walk(&g.contents, out, counts),
                    _ => {}
                }
            }
        }
        walk(&self.canon_ast.items, &mut out, &mut counts);
        out
    }

    /// Describes the declaration at `path`.
    pub fn view(&self, path: &DeclPath, schemas: &Schemas) -> Result<DeclView, SourceError> {
        let node = self.canon_node(path).ok_or(SourceError::NotFound)?;
        Ok(describe(&self.canon, node, schemas))
    }
}

fn str_plain(s: &StrLit) -> String {
    s.parts
        .iter()
        .map(|p| match p {
            StrPart::Text(t) => t.clone(),
            StrPart::Interp(_) => "${…}".into(),
        })
        .collect()
}

fn segment_name(d: &GenericDecl, nth: usize) -> String {
    match &d.name {
        Some(DeclName::Ident(i)) => i.text.clone(),
        Some(DeclName::Str(s)) => str_plain(s),
        None => format!("#{nth}"),
    }
}

/// Entries of a body with `@if` groups flattened.
fn flat_entries(entries: &[BodyEntry]) -> Vec<&BodyEntry> {
    let mut out = Vec::new();
    for e in entries {
        match &e.kind {
            BodyEntryKind::CondGroup(g) => out.extend(flat_entries(&g.contents)),
            _ => out.push(e),
        }
    }
    out
}

fn find<'a>(file: &'a SourceFile, path: &DeclPath) -> Option<Node<'a>> {
    let (first, rest) = path.segments.split_first()?;
    let mut node = find_item(&file.items, first, &mut 0)?;
    for seg in rest {
        node = find_child(node, seg)?;
    }
    Some(node)
}

fn find_item<'a>(items: &'a [Item], seg: &(String, String), nth: &mut usize) -> Option<Node<'a>> {
    for it in items {
        match &it.kind {
            ItemKind::Declaration(d) if d.keyword.text == seg.0 => {
                *nth += 1;
                if segment_name(d, *nth) == seg.1 {
                    return Some(Node::Decl {
                        attrs: &it.attrs,
                        decl: d,
                        span: it.span,
                    });
                }
            }
            ItemKind::CondGroup(g) => {
                if let Some(n) = find_item(&g.contents, seg, nth) {
                    return Some(n);
                }
            }
            _ => {}
        }
    }
    None
}

/// Child nodes of a declaration (nested declarations and unnamed blocks
/// whose keyword is in `child_keywords`; all nested declarations when
/// `None`).
pub fn children<'a>(node: Node<'a>, child_keywords: Option<&[String]>) -> Vec<(Node<'a>, String)> {
    let Node::Decl { decl, .. } = node else {
        return Vec::new();
    };
    let Some(body) = &decl.body else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut counts: HashMap<&str, usize> = HashMap::new();
    for e in flat_entries(body) {
        match &e.kind {
            BodyEntryKind::Nested(d) => {
                let n = counts.entry(&d.keyword.text).or_insert(0);
                *n += 1;
                out.push((
                    Node::Decl {
                        attrs: &e.attrs,
                        decl: d,
                        span: e.span,
                    },
                    segment_name(d, *n),
                ));
            }
            BodyEntryKind::Block { name, stmts }
                if child_keywords.is_some_and(|k| k.contains(&name.text)) =>
            {
                let n = counts.entry(&name.text).or_insert(0);
                *n += 1;
                out.push((
                    Node::Unnamed {
                        attrs: &e.attrs,
                        keyword: name,
                        stmts,
                        span: e.span,
                    },
                    format!("#{n}"),
                ));
            }
            _ => {}
        }
    }
    out
}

fn find_child<'a>(node: Node<'a>, seg: &(String, String)) -> Option<Node<'a>> {
    // Unnamed children are matched by keyword whatever the schema says.
    let kw = [seg.0.clone()];
    children(node, Some(&kw))
        .into_iter()
        .find(|(n, name)| n.keyword() == seg.0 && name == &seg.1)
        .map(|(n, _)| n)
}

/// Kind of one body entry for a schema.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryRole {
    Field,
    Clause,
    Block,
    Child,
    /// A statement of the effect/trigger body.
    Loose,
}

pub fn entry_role(e: &BodyEntry, schema: Option<&ConstructSchema>) -> EntryRole {
    let is_field = |k: &str| schema.is_none_or(|s| s.fields.iter().any(|f| f.name == k));
    let is_clause = |k: &str| schema.is_some_and(|s| s.clauses.iter().any(|c| c.name == k));
    let is_block = |k: &str| schema.is_none_or(|s| s.blocks.iter().any(|b| b.name == k));
    let is_child = |k: &str| schema.is_some_and(|s| s.children.iter().any(|c| c.keyword == k));
    match &e.kind {
        BodyEntryKind::Field { key, .. } if is_field(&key.text) => EntryRole::Field,
        BodyEntryKind::ClauseOrCall { name, args } if is_clause(&name.text) && args.len() == 1 => {
            EntryRole::Clause
        }
        BodyEntryKind::Block { name, .. } if is_child(&name.text) => EntryRole::Child,
        BodyEntryKind::Block { name, .. } if is_block(&name.text) => EntryRole::Block,
        BodyEntryKind::Nested(_) => EntryRole::Child,
        _ => EntryRole::Loose,
    }
}

fn slice(text: &str, s: Span) -> &str {
    &text[s.start as usize..s.end as usize]
}

/// The statements of a `{ … }` block, dedented: everything between the
/// braces (comments included), without the surrounding blank space.
pub fn block_inner(text: &str, block_span: Span) -> String {
    let open = text[block_span.start as usize..block_span.end as usize]
        .find('{')
        .map_or(block_span.start as usize, |i| block_span.start as usize + i);
    let close = block_span.end as usize - 1;
    inner_between(text, open + 1, close)
}

fn inner_between(text: &str, start: usize, end: usize) -> String {
    let inner = &text[start..end];
    let trimmed = inner.trim_matches([' ', '\t', '\n', '\r']);
    if trimmed.is_empty() {
        return String::new();
    }
    let off = start + inner.find(trimmed).unwrap_or(0);
    dedent(trimmed, column(text, off))
}

fn describe(text: &str, node: Node, schemas: &Schemas) -> DeclView {
    let mut v = DeclView {
        keyword: node.keyword().to_owned(),
        text: dedent(
            slice(text, node.span()),
            column(text, node.span().start as usize),
        ),
        ..DeclView::default()
    };
    for a in node.attrs() {
        let s = slice(text, a.span);
        let args = s.find('(').map(|i| s[i + 1..s.len() - 1].to_owned());
        v.attrs.push(AttrView {
            name: a.name.text.clone(),
            args,
        });
    }
    let schema = schemas.get(&v.keyword);
    match node {
        Node::Unnamed { stmts, span, .. } => {
            let _ = stmts;
            v.body = block_inner(text, span);
        }
        Node::Decl { decl, .. } => {
            match &decl.name {
                Some(DeclName::Ident(i)) => v.name = i.text.clone(),
                Some(DeclName::Str(s)) => {
                    v.name = str_plain(s);
                    v.name_is_str = true;
                }
                None => {}
            }
            if let Some(f) = &decl.for_clause {
                v.for_path = f.path.iter().map(|i| i.text.clone()).collect();
                v.for_target = f.target.as_ref().map(|t| slice(text, t.span).to_owned());
            }
            for c in &decl.clauses {
                v.clauses
                    .push((c.name.text.clone(), slice(text, c.value.span).to_owned()));
            }
            let keywords: Vec<String> = schema
                .map(|s| s.children.iter().map(|c| c.keyword.clone()).collect())
                .unwrap_or_default();
            for (child, seg) in children(node, Some(&keywords)) {
                let display = match child {
                    Node::Unnamed { .. } => format!("{} {seg}", child.keyword()),
                    _ => seg.clone(),
                };
                v.children.push(ChildView {
                    keyword: child.keyword().to_owned(),
                    segment: seg,
                    display,
                });
            }
            if let Some(body) = &decl.body {
                for e in flat_entries(body) {
                    match (entry_role(e, schema), &e.kind) {
                        (EntryRole::Field, BodyEntryKind::Field { key, value }) => v
                            .fields
                            .push((key.text.clone(), slice(text, value.span).to_owned())),
                        (EntryRole::Clause, BodyEntryKind::ClauseOrCall { name, args }) => {
                            v.clauses.push((
                                name.text.clone(),
                                slice(text, args[0].value.span).to_owned(),
                            ))
                        }
                        (EntryRole::Block, BodyEntryKind::Block { name, .. }) => v
                            .blocks
                            .push((name.text.clone(), block_inner(text, e.span))),
                        _ => {}
                    }
                }
            }
            v.body = loose_region(text, node, schema).text;
        }
    }
    v
}

/// The loose statements of a declaration body (effect / trigger bodies,
/// e.g. an event option's effects).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LooseRegion {
    /// Byte range covering every loose statement and the comment lines
    /// right before the first one (`start == end` when there are none).
    pub start: usize,
    pub end: usize,
    /// The statements text, dedented; blank lines and comments kept.
    pub text: String,
    /// Other entries (fields, clauses…) inside the range, as written.
    pub others: Vec<String>,
    /// Where new statements go when there are none: just before the
    /// body's `}` (`None`: the declaration has no body or a one-line one).
    pub insert_at: Option<usize>,
}

/// Start of the line containing `offset`.
fn line_start(text: &str, offset: usize) -> usize {
    text[..offset].rfind('\n').map_or(0, |i| i + 1)
}

/// End of the line containing `offset` (after its `\n`, if any).
fn line_end(text: &str, offset: usize) -> usize {
    text[offset..]
        .find('\n')
        .map_or(text.len(), |i| offset + i + 1)
}

/// Finds the loose statements of `node` (see [`LooseRegion`]).
pub fn loose_region(text: &str, node: Node, schema: Option<&ConstructSchema>) -> LooseRegion {
    let decl = match node {
        Node::Unnamed { span, .. } => {
            let inner = block_inner(text, span);
            let open = text[span.start as usize..].find('{').unwrap_or(0) + span.start as usize;
            let close = span.end as usize - 1;
            let body = &text[open + 1..close];
            let tr = body.trim_matches([' ', '\t', '\n', '\r']);
            let start = open + 1 + body.find(tr).unwrap_or(0);
            return LooseRegion {
                start,
                end: start + tr.len(),
                text: inner,
                others: Vec::new(),
                insert_at: (!tr.is_empty() || body.contains('\n')).then(|| line_start(text, close)),
            };
        }
        Node::Decl { decl, .. } => decl,
    };
    let Some(body) = &decl.body else {
        return LooseRegion::default();
    };
    let entries = flat_entries(body);
    let close = decl.span.end as usize - 1;
    let loose: Vec<&&BodyEntry> = entries
        .iter()
        .filter(|e| entry_role(e, schema) == EntryRole::Loose)
        .collect();
    let (Some(first), Some(last)) = (loose.first(), loose.last()) else {
        let one_line = !text[decl.span.start as usize..close].contains('\n')
            || text[line_start(text, close)..close].trim() != "";
        return LooseRegion {
            insert_at: (!one_line).then(|| line_start(text, close)),
            ..LooseRegion::default()
        };
    };
    let comments = super::text::comments(text);
    // Comment lines directly above the first statement belong to it.
    let prev_end = entries
        .iter()
        .take_while(|e| e.span.start < first.span.start)
        .map(|e| e.span.end as usize)
        .last()
        .unwrap_or(decl.span.start as usize);
    let mut start = first.span.start as usize;
    for c in comments.iter().rev() {
        let (cs, ce) = (c.start as usize, c.end as usize);
        if ce <= start && cs >= prev_end && text[ce..start].trim().is_empty() {
            let own_line = text[line_start(text, cs)..cs].trim().is_empty();
            if own_line {
                start = cs;
                continue;
            }
        }
        if ce <= start {
            break;
        }
    }
    // A comment on the last statement's line trails it.
    let mut end = last.span.end as usize;
    if let Some(c) = comments.iter().find(|c| {
        c.start as usize >= end && text[end..c.start as usize].trim().is_empty() && {
            !text[end..c.start as usize].contains('\n')
        }
    }) {
        end = c.end as usize;
    }
    // Cut the lines of other entries out of the range.
    let mut others = Vec::new();
    let mut kept = String::new();
    let mut pos = start;
    for e in entries.iter().filter(|e| {
        entry_role(e, schema) != EntryRole::Loose
            && e.span.start as usize > start
            && (e.span.end as usize) < end
    }) {
        let (ls, le) = (
            line_start(text, e.span.start as usize),
            line_end(text, e.span.end as usize),
        );
        kept.push_str(&text[pos..ls.max(pos)]);
        others.push(slice(text, e.span).to_owned());
        pos = le;
    }
    kept.push_str(&text[pos..end]);
    LooseRegion {
        start,
        end,
        text: dedent(&kept, column(text, start)),
        others,
        insert_at: None,
    }
}
