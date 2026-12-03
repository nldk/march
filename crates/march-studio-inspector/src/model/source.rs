//! Finds the declaration a [`DeclPath`] names and describes it in
//! **canonical** text (what `march fmt` prints), plus the spans in the
//! original text that edits replace.
//!
//! Path segments: `(keyword, name)` from the top level, named like
//! `march-edit` names them: the identifier, the text of a string name
//! (`option "Good"` → `Good`) or `""` when unnamed; the n-th repeat of the
//! same (keyword, name) under one parent is `name#n` (`#2` for the second
//! unnamed one). `keyword { … }` children of `name none` constructs
//! (`expect`, character roles) are declarations too (march-edit lists
//! them, but has no field edits for them: the Inspector edits them as
//! text). Declarations inside
//! `@if(…) { }` groups are found as if the group were not there.

use super::text::{column, dedent};
use march_diagnostics::{FileId, Span};
use march_edit::DeclPath;
use march_ir::construct::ConstructSchema;
use march_syntax::ast::*;
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

/// How many parsed files [`Doc::parse_with`] remembers (per thread).
const PARSED_KEEP: usize = 8;

/// (text, child keywords, result), least recently used first.
type Parsed = Vec<(String, Vec<String>, Result<Arc<Doc>, SourceError>)>;

thread_local! {
    static PARSED: RefCell<Parsed> = const { RefCell::new(Vec::new()) };
}

/// Construct schemas by keyword ([`schema_key`]).
pub type Schemas = HashMap<String, ConstructSchema>;

/// The key of a schema in [`Schemas`]: its keyword, or `extend <keyword>`
/// for a `form extend` schema (`extend technology infantry_weapons1 { … }`),
/// so it never stands in for the keyword's plain schema.
pub fn schema_key(s: &ConstructSchema) -> String {
    match s.form {
        march_ir::ir::DeclForm::Plain => s.keyword.clone(),
        march_ir::ir::DeclForm::Extend => format!("extend {}", s.keyword),
    }
}

#[cfg(test)]
mod schema_key_tests {
    use super::*;
    use march_ir::construct::{BodyCtx, ForKind, Lowering, NameKind};
    use march_ir::ir::DeclForm;

    fn schema(form: DeclForm) -> ConstructSchema {
        ConstructSchema {
            namespace: "game".into(),
            keyword: "gadget".into(),
            form,
            for_kind: ForKind::None,
            name: NameKind::Object("Gadget".into()),
            defines: None,
            fields: Vec::new(),
            clauses: Vec::new(),
            blocks: Vec::new(),
            body: BodyCtx::Patch,
            body_map: None,
            children: Vec::new(),
            sections: Vec::new(),
            layout: false,
            from_field: None,
            lowering: Lowering::Hook("gadget".into()),
            span: Span::new(FileId(0), 0, 1),
        }
    }

    #[test]
    fn a_form_extend_schema_has_its_own_key() {
        assert_eq!(schema_key(&schema(DeclForm::Plain)), "gadget");
        assert_eq!(schema_key(&schema(DeclForm::Extend)), "extend gadget");
    }
}

/// A parsed document: the original text and its canonical form.
pub struct Doc {
    pub orig: String,
    pub canon: String,
    orig_ast: SourceFile,
    canon_ast: SourceFile,
    /// Keywords of `name none` child constructs (see [`walk`]).
    child_keywords: Vec<String>,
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
    /// The keyword the node's schema goes by in [`Schemas`]: `extend
    /// technology` for `extend technology infantry_weapons1 { … }`
    /// ([`schema_key`], `march_edit::decl_key`).
    pub fn key(&self) -> String {
        match self {
            Node::Decl { decl, .. } => march_edit::decl_key(decl),
            Node::Unnamed { keyword, .. } => keyword.text.clone(),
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
            child_keywords: Vec::new(),
        })
    }

    /// [`Doc::parse`] knowing the construct schemas: `keyword { … }`
    /// blocks of `name none` child constructs are declarations too.
    ///
    /// Remembers the last few results: the Inspector reads the same file
    /// for every list it draws, every frame (parsing and formatting a large
    /// file each time made frames take tens of milliseconds).
    pub fn parse_with(text: &str, schemas: &Schemas) -> Result<Arc<Doc>, SourceError> {
        let mut child_keywords: Vec<String> = schemas
            .values()
            .filter(|s| {
                matches!(
                    s.name,
                    march_ir::construct::NameKind::None
                        | march_ir::construct::NameKind::TextOptional
                )
            })
            .map(|s| s.keyword.clone())
            .collect();
        child_keywords.sort();
        PARSED.with(|cache| {
            let mut cache = cache.borrow_mut();
            if let Some(i) = cache
                .iter()
                .position(|(t, k, _)| t.as_str() == text && *k == child_keywords)
            {
                let hit = cache.remove(i);
                let result = hit.2.clone();
                cache.push(hit);
                return result;
            }
            let result = Doc::parse(text).map(|mut d| {
                d.child_keywords = child_keywords.clone();
                Arc::new(d)
            });
            if cache.len() >= PARSED_KEEP {
                cache.drain(..1);
            }
            cache.push((text.to_owned(), child_keywords, result.clone()));
            result
        })
    }

    /// The node in the original text.
    pub fn orig_node(&self, path: &DeclPath) -> Option<Node<'_>> {
        find(&self.orig, &self.orig_ast, &self.child_keywords, path)
    }

    /// The node in the canonical text.
    pub fn canon_node(&self, path: &DeclPath) -> Option<Node<'_>> {
        find(&self.canon, &self.canon_ast, &self.child_keywords, path)
    }

    /// Every top-level declaration (keyword, segment name).
    pub fn top_level(&self) -> Vec<(String, String)> {
        walk(&self.canon, &self.canon_ast, &self.child_keywords)
            .into_iter()
            .filter(|f| f.segments.len() == 1)
            .map(|f| f.segments[0].clone())
            .collect()
    }

    /// Describes the declaration at `path`.
    pub fn view(&self, path: &DeclPath, schemas: &Schemas) -> Result<DeclView, SourceError> {
        let node = self.canon_node(path).ok_or(SourceError::NotFound)?;
        let mut v = describe(&self.canon, node, schemas);
        v.children = walk(&self.canon, &self.canon_ast, &self.child_keywords)
            .into_iter()
            .filter(|f| {
                f.segments.len() == path.segments.len() + 1
                    && f.segments.starts_with(&path.segments)
            })
            .map(|f| {
                let (keyword, segment) = f.segments.last().cloned().unwrap_or_default();
                let display = if f.name.is_empty() {
                    // `Advisor`, then `Advisor 2`, …
                    let label = super::lexicon::humanize(&keyword);
                    match segment.trim_start_matches('#').parse::<usize>() {
                        Ok(n) if n > 1 => format!("{label} {n}"),
                        _ => label,
                    }
                } else {
                    f.name.clone()
                };
                ChildView {
                    keyword,
                    segment,
                    display,
                }
            })
            .collect();
        Ok(v)
    }
}

/// A string name as `march-edit` names it: its text, or the raw source
/// between the quotes when it interpolates.
fn str_name(text: &str, lit: &StrLit) -> String {
    let mut out = String::new();
    for p in &lit.parts {
        match p {
            StrPart::Text(t) => out.push_str(t),
            StrPart::Interp(_) => {
                let (s, e) = (lit.span.start as usize + 1, lit.span.end as usize - 1);
                return text.get(s..e.max(s)).unwrap_or_default().to_owned();
            }
        }
    }
    out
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

/// One declaration found in a file.
pub struct Found<'a> {
    pub segments: Vec<(String, String)>,
    /// Its name (`""` when unnamed).
    pub name: String,
    pub node: Node<'a>,
}

struct Walker<'t, 'a, 'k> {
    text: &'t str,
    kids: &'k [String],
    out: Vec<Found<'a>>,
    seen: HashMap<(Option<usize>, String, String), usize>,
}

impl<'a> Walker<'_, 'a, '_> {
    fn push(
        &mut self,
        keyword: String,
        name: String,
        node: Node<'a>,
        parent: Option<usize>,
    ) -> usize {
        let n = self
            .seen
            .entry((parent, keyword.clone(), name.clone()))
            .or_insert(0);
        *n += 1;
        let seg = if *n > 1 {
            format!("{name}#{n}")
        } else {
            name.clone()
        };
        let mut segments = parent.map_or(Vec::new(), |p| self.out[p].segments.clone());
        segments.push((keyword, seg));
        self.out.push(Found {
            segments,
            name,
            node,
        });
        self.out.len() - 1
    }

    fn generic(
        &mut self,
        d: &'a GenericDecl,
        attrs: &'a [Attribute],
        span: Span,
        parent: Option<usize>,
    ) {
        let name = match &d.name {
            Some(DeclName::Ident(i)) => i.text.clone(),
            Some(DeclName::Str(s)) => str_name(self.text, s),
            Some(DeclName::Object(e)) => slice(self.text, e.span).to_owned(),
            None => String::new(),
        };
        let node = Node::Decl {
            attrs,
            decl: d,
            span,
        };
        let i = self.push(march_edit::decl_key(d), name, node, parent);
        for e in d.body.iter().flatten() {
            self.entry(e, Some(i));
        }
    }

    fn item(&mut self, it: &'a Item, parent: Option<usize>) {
        match &it.kind {
            ItemKind::Declaration(d) => self.generic(d, &it.attrs, it.span, parent),
            ItemKind::Class(c) => {
                for e in &c.entries {
                    if let ClassEntry::Body(e) = e {
                        self.entry(e, parent);
                    }
                }
            }
            ItemKind::Comptime(b) => self.stmts(&b.stmts, parent),
            ItemKind::CondGroup(g) => {
                for it in &g.contents {
                    self.item(it, parent);
                }
            }
            _ => {}
        }
    }

    fn entry(&mut self, e: &'a BodyEntry, parent: Option<usize>) {
        match &e.kind {
            BodyEntryKind::Nested(d) => self.generic(d, &e.attrs, e.span, parent),
            BodyEntryKind::Block { name, stmts }
                if parent.is_some() && self.kids.contains(&name.text) =>
            {
                let node = Node::Unnamed {
                    attrs: &e.attrs,
                    keyword: name,
                    stmts,
                    span: e.span,
                };
                self.push(name.text.clone(), String::new(), node, parent);
            }
            BodyEntryKind::CondGroup(g) => {
                for e in &g.contents {
                    self.entry(e, parent);
                }
            }
            BodyEntryKind::Comptime(b) => self.stmts(&b.stmts, parent),
            BodyEntryKind::Stmt(s) => self.stmt(s, parent),
            _ => {}
        }
    }

    fn stmts(&mut self, stmts: &'a [Stmt], parent: Option<usize>) {
        for s in stmts {
            self.stmt(s, parent);
        }
    }

    fn stmt(&mut self, s: &'a Stmt, parent: Option<usize>) {
        match &s.kind {
            StmtKind::Decl(d) => self.generic(d, &s.attrs, s.span, parent),
            StmtKind::If { branches, els } => {
                for (_, b) in branches {
                    self.stmts(&b.stmts, parent);
                }
                if let Some(b) = els {
                    self.stmts(&b.stmts, parent);
                }
            }
            StmtKind::For { body, .. } | StmtKind::While { body, .. } => {
                self.stmts(&body.stmts, parent)
            }
            StmtKind::Comptime(b) => self.stmts(&b.stmts, parent),
            StmtKind::CondGroup(g) => self.stmts(&g.contents, parent),
            _ => {}
        }
    }
}

/// Every generic declaration of a file, named like `march-edit` names them
/// (`Workspace::decls`): through `@if` groups, `comptime` code and class
/// bodies; unnamed ones are `""`, and the n-th repeat of a (keyword, name)
/// under one parent is `name#n`. `child_keywords`: keywords of `name none`
/// child constructs, whose `keyword { … }` blocks are children too
/// (`expect`; an addition of the Inspector).
pub fn walk<'a>(text: &str, file: &'a SourceFile, child_keywords: &[String]) -> Vec<Found<'a>> {
    let mut w = Walker {
        text,
        kids: child_keywords,
        out: Vec::new(),
        seen: HashMap::new(),
    };
    for it in &file.items {
        w.item(it, None);
    }
    w.out
}

fn find<'a>(
    text: &str,
    file: &'a SourceFile,
    kids: &[String],
    path: &DeclPath,
) -> Option<Node<'a>> {
    walk(text, file, kids)
        .into_iter()
        .find(|f| f.segments == path.segments)
        .map(|f| f.node)
}

/// Direct child declarations of `node` in source order with their keyword
/// (nested declarations and `keyword { … }` blocks of `child_keywords`).
pub fn children<'a>(node: Node<'a>, child_keywords: Option<&[String]>) -> Vec<(Node<'a>, String)> {
    let Node::Decl { decl, .. } = node else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for e in flat_entries(decl.body.as_deref().unwrap_or_default()) {
        match &e.kind {
            BodyEntryKind::Nested(d) => out.push((
                Node::Decl {
                    attrs: &e.attrs,
                    decl: d,
                    span: e.span,
                },
                d.keyword.text.clone(),
            )),
            BodyEntryKind::Block { name, stmts }
                if child_keywords.is_some_and(|k| k.contains(&name.text)) =>
            {
                out.push((
                    Node::Unnamed {
                        attrs: &e.attrs,
                        keyword: name,
                        stmts,
                        span: e.span,
                    },
                    name.text.clone(),
                ))
            }
            _ => {}
        }
    }
    out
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
        keyword: node.key(),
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
        Node::Unnamed { stmts, .. } => {
            for s in stmts {
                match stmt_role(s, schema) {
                    StmtRole::Field { key, value } => v
                        .fields
                        .push((key.text.clone(), slice(text, value.span).to_owned())),
                    StmtRole::Clause { name, arg } => v
                        .clauses
                        .push((name.text.clone(), slice(text, arg.span).to_owned())),
                    StmtRole::Block { name } => v
                        .blocks
                        .push((name.text.clone(), block_inner(text, s.span))),
                    StmtRole::Loose => {}
                }
            }
            v.body = loose_region(text, node, schema).text;
        }
        Node::Decl { decl, .. } => {
            match &decl.name {
                Some(DeclName::Ident(i)) => v.name = i.text.clone(),
                Some(DeclName::Str(s)) => {
                    v.name = str_name(text, s);
                    v.name_is_str = true;
                }
                Some(DeclName::Object(e)) => v.name = slice(text, e.span).to_owned(),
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
    /// Byte range from the first loose statement to the last (as
    /// `march-edit`'s `body` block; `start == end` when there are none).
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

/// What a statement inside an unnamed child's `{ … }` is to its schema.
pub enum StmtRole<'a> {
    /// `key = value` on a field.
    Field {
        key: &'a Ident,
        value: &'a Expr,
    },
    /// `name (expr)` on a clause.
    Clause {
        name: &'a Ident,
        arg: &'a Expr,
    },
    /// `name { … }` on a block.
    Block {
        name: &'a Ident,
    },
    Loose,
}

/// The role of statement `s` of an unnamed child (like the checker reads
/// it: fields, clauses and blocks of the child's schema; the rest is body).
pub fn stmt_role<'a>(s: &'a Stmt, schema: Option<&ConstructSchema>) -> StmtRole<'a> {
    let Some(schema) = schema else {
        return StmtRole::Loose;
    };
    match &s.kind {
        StmtKind::Assign {
            target: Expr {
                kind: ExprKind::Path(p),
                ..
            },
            op: AssignOp::Assign,
            value,
        } if p.len() == 1 && schema.fields.iter().any(|f| f.name == p[0].text) => {
            StmtRole::Field { key: &p[0], value }
        }
        StmtKind::Expr(Expr {
            kind: ExprKind::Call { callee, args },
            ..
        }) if args.len() == 1 => match &callee.kind {
            ExprKind::Path(p)
                if p.len() == 1 && schema.clauses.iter().any(|c| c.name == p[0].text) =>
            {
                StmtRole::Clause {
                    name: &p[0],
                    arg: &args[0].value,
                }
            }
            _ => StmtRole::Loose,
        },
        StmtKind::Decl(g)
            if g.name.is_none()
                && g.for_clause.is_none()
                && schema.blocks.iter().any(|b| b.name == g.keyword.text) =>
        {
            StmtRole::Block { name: &g.keyword }
        }
        _ => StmtRole::Loose,
    }
}

/// Finds the loose statements of `node` (see [`LooseRegion`]).
pub fn loose_region(text: &str, node: Node, schema: Option<&ConstructSchema>) -> LooseRegion {
    let decl = match node {
        Node::Unnamed { span, stmts, .. }
            if stmts
                .iter()
                .any(|s| !matches!(stmt_role(s, schema), StmtRole::Loose)) =>
        {
            // Fields, clauses or blocks too: the statements from the first
            // loose one to the last.
            let loose: Vec<&Stmt> = stmts
                .iter()
                .filter(|s| matches!(stmt_role(s, schema), StmtRole::Loose))
                .collect();
            let close = span.end as usize - 1;
            let (Some(first), Some(last)) = (loose.first(), loose.last()) else {
                let one_line = !text[span.start as usize..close].contains('\n');
                return LooseRegion {
                    insert_at: (!one_line).then(|| line_start(text, close)),
                    ..LooseRegion::default()
                };
            };
            let (start, end) = (first.span.start as usize, last.span.end as usize);
            let mut others = Vec::new();
            let mut kept = String::new();
            let mut pos = start;
            for s in stmts.iter().filter(|s| {
                s.span.start as usize >= start
                    && (s.span.end as usize) <= end
                    && !matches!(stmt_role(s, schema), StmtRole::Loose)
            }) {
                let (ls, le) = (
                    line_start(text, s.span.start as usize),
                    line_end(text, s.span.end as usize),
                );
                kept.push_str(&text[pos..ls.max(pos)]);
                others.push(slice(text, s.span).to_owned());
                pos = le;
            }
            kept.push_str(&text[pos..end]);
            return LooseRegion {
                start,
                end,
                text: dedent(&kept, column(text, start)),
                others,
                insert_at: None,
            };
        }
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
    // Like march-edit's `body` block: entries that are statements (an
    // `@if` group counts as one), from the first to the last.
    let loose = |e: &BodyEntry| match &e.kind {
        BodyEntryKind::CondGroup(_) => true,
        BodyEntryKind::Comptime(_) => false,
        _ => entry_role(e, schema) == EntryRole::Loose,
    };
    let close = decl.span.end as usize - 1;
    let idx: Vec<usize> = (0..body.len()).filter(|&i| loose(&body[i])).collect();
    let (Some(&first), Some(&last)) = (idx.first(), idx.last()) else {
        let one_line = !text[decl.span.start as usize..close].contains('\n')
            || text[line_start(text, close)..close].trim() != "";
        return LooseRegion {
            insert_at: (!one_line).then(|| line_start(text, close)),
            ..LooseRegion::default()
        };
    };
    let (start, end) = (
        body[first].span.start as usize,
        body[last].span.end as usize,
    );
    // Other entries between them (march-edit refuses to edit these bodies).
    let mut others = Vec::new();
    let mut kept = String::new();
    let mut pos = start;
    for e in body[first..=last].iter().filter(|e| !loose(e)) {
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
