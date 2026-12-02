//! Declarations of a parsed file: the listing behind `Workspace::decls` and
//! `DeclPath` resolution (by the chain of (keyword, name) from the top).
//!
//! Generic declarations are found at every depth (through `@if` groups,
//! `comptime` code and class bodies); functions, classes, constants,
//! externs and `extend` blocks at the top level. A segment's name is the
//! identifier, the string's text (raw source between the quotes when it
//! interpolates) or `""` for unnamed declarations; the n-th repeat of the
//! same (keyword, name) under one parent is `name#n`. A `keyword { … }`
//! block inside a declaration is an unnamed child declaration (character
//! roles) when `keyword` is a `name none` construct and not a block of the
//! parent's construct.

use crate::schema::Schema;
use march_diagnostics::Span;
use march_syntax::ast::{
    Attribute, BodyEntry, BodyEntryKind, ClassEntry, DeclName, FnKind, GenericDecl, Item, ItemKind,
    SchemaName, SourceFile, Stmt, StmtKind, StrLit, StrPart, TypeExpr,
};
use std::collections::HashMap;

/// A declaration's syntax.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Node<'a> {
    Generic(&'a GenericDecl),
    /// Function, class, const, extern, extend.
    Item,
    /// `role { … }` child of a `name none` construct (edited as text).
    Unnamed,
}

#[derive(Debug, Clone)]
pub(crate) struct Found<'a> {
    pub segments: Vec<(String, String)>,
    pub keyword: String,
    pub name: String,
    pub node: Node<'a>,
    pub attrs: &'a [Attribute],
    /// The whole declaration, attributes included.
    pub span: Span,
    pub name_span: Option<Span>,
    /// The name is a string literal.
    pub string_name: bool,
    /// Inside `comptime` code or a class body.
    pub generated: bool,
    /// Index of the enclosing declaration in the list.
    pub parent: Option<usize>,
}

impl<'a> Found<'a> {
    pub fn generic(&self) -> Option<&'a GenericDecl> {
        match self.node {
            Node::Generic(d) => Some(d),
            Node::Item | Node::Unnamed => None,
        }
    }
}

/// Every declaration of `file` (whose text is `text`) in source order;
/// `schemas` (construct keyword → schema) tell unnamed children from blocks.
pub(crate) fn walk<'a>(
    text: &str,
    file: &'a SourceFile,
    schemas: &HashMap<String, Schema>,
) -> Vec<Found<'a>> {
    let mut w = Walker {
        text,
        schemas,
        out: Vec::new(),
        seen: HashMap::new(),
    };
    for it in &file.items {
        w.item(it, None, false);
    }
    w.out
}

/// The declaration at `segments`.
pub(crate) fn resolve<'l, 'a>(
    list: &'l [Found<'a>],
    segments: &[(String, String)],
) -> Option<&'l Found<'a>> {
    list.iter().find(|f| f.segments == segments)
}

pub(crate) fn type_text(t: &TypeExpr) -> String {
    let name: Vec<&str> = t.name.iter().map(|i| i.text.as_str()).collect();
    let mut s = name.join(".");
    if !t.args.is_empty() {
        let args: Vec<String> = t.args.iter().map(type_text).collect();
        s.push_str(&format!("<{}>", args.join(", ")));
    }
    s
}

/// A string name as shown: its text, or the raw source between the quotes
/// when it interpolates.
pub(crate) fn str_name(text: &str, lit: &StrLit) -> String {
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

struct Walker<'t, 'a> {
    text: &'t str,
    schemas: &'t HashMap<String, Schema>,
    out: Vec<Found<'a>>,
    seen: HashMap<(Option<usize>, String, String), usize>,
}

struct Head<'a> {
    keyword: String,
    name: String,
    name_span: Option<Span>,
    string_name: bool,
    node: Node<'a>,
    attrs: &'a [Attribute],
    span: Span,
}

impl<'a> Walker<'_, 'a> {
    fn push(&mut self, h: Head<'a>, parent: Option<usize>, generated: bool) -> usize {
        let n = self
            .seen
            .entry((parent, h.keyword.clone(), h.name.clone()))
            .or_insert(0);
        *n += 1;
        let seg = if *n > 1 {
            format!("{}#{n}", h.name)
        } else {
            h.name.clone()
        };
        let mut segments = parent.map_or(Vec::new(), |p| self.out[p].segments.clone());
        segments.push((h.keyword.clone(), seg));
        self.out.push(Found {
            segments,
            keyword: h.keyword,
            name: h.name,
            node: h.node,
            attrs: h.attrs,
            span: h.span,
            name_span: h.name_span,
            string_name: h.string_name,
            generated,
            parent,
        });
        self.out.len() - 1
    }

    fn generic(
        &mut self,
        d: &'a GenericDecl,
        attrs: &'a [Attribute],
        span: Span,
        parent: Option<usize>,
        generated: bool,
    ) {
        let (name, name_span, string_name) = match &d.name {
            Some(DeclName::Ident(i)) => (i.text.clone(), Some(i.span), false),
            Some(DeclName::Str(s)) => (str_name(self.text, s), Some(s.span), true),
            Some(DeclName::Object(e)) => (
                self.text[e.span.start as usize..e.span.end as usize].to_owned(),
                Some(e.span),
                false,
            ),
            None => (String::new(), None, false),
        };
        let head = Head {
            keyword: d.keyword.text.clone(),
            name,
            name_span,
            string_name,
            node: Node::Generic(d),
            attrs,
            span,
        };
        let i = self.push(head, parent, generated);
        for e in d.body.iter().flatten() {
            self.entry(e, Some(i), generated);
        }
    }

    fn item(&mut self, it: &'a Item, parent: Option<usize>, generated: bool) {
        let named = |keyword: &str, name: &march_syntax::ast::Ident| Head {
            keyword: keyword.to_owned(),
            name: name.text.clone(),
            name_span: Some(name.span),
            string_name: false,
            node: Node::Item,
            attrs: &it.attrs,
            span: it.span,
        };
        match &it.kind {
            ItemKind::Declaration(d) => self.generic(d, &it.attrs, it.span, parent, generated),
            ItemKind::Function(f) => {
                let kw = match f.kind {
                    FnKind::Effect => "effect",
                    FnKind::Trigger => "trigger",
                    FnKind::Comptime => "comptime fn",
                };
                self.push(named(kw, &f.name), parent, generated);
            }
            ItemKind::Class(c) => {
                let i = self.push(named("class", &c.name), parent, generated);
                for e in &c.entries {
                    if let ClassEntry::Body(e) = e {
                        self.entry(e, Some(i), true);
                    }
                }
            }
            ItemKind::Const(c) => {
                self.push(named("const", &c.name), parent, generated);
            }
            ItemKind::Extern(e) => {
                self.push(named("extern", &e.name), parent, generated);
            }
            ItemKind::Extend(e) => {
                let head = Head {
                    keyword: "extend".into(),
                    name: type_text(&e.ty),
                    name_span: None,
                    string_name: false,
                    node: Node::Item,
                    attrs: &it.attrs,
                    span: it.span,
                };
                self.push(head, parent, generated);
            }
            ItemKind::Comptime(b) => self.stmts(&b.stmts, parent, true),
            ItemKind::CondGroup(g) => {
                for it in &g.contents {
                    self.item(it, parent, generated);
                }
            }
            _ => {}
        }
    }

    fn entry(&mut self, e: &'a BodyEntry, parent: Option<usize>, generated: bool) {
        match &e.kind {
            BodyEntryKind::Nested(d) => self.generic(d, &e.attrs, e.span, parent, generated),
            BodyEntryKind::CondGroup(g) => {
                for e in &g.contents {
                    self.entry(e, parent, generated);
                }
            }
            BodyEntryKind::Comptime(b) => self.stmts(&b.stmts, parent, true),
            BodyEntryKind::Stmt(s) => self.stmt(s, parent, generated),
            BodyEntryKind::Block { name, .. } if self.unnamed_child(parent, &name.text) => {
                let head = Head {
                    keyword: name.text.clone(),
                    name: String::new(),
                    name_span: None,
                    string_name: false,
                    node: Node::Unnamed,
                    attrs: &e.attrs,
                    span: e.span,
                };
                self.push(head, parent, generated);
            }
            _ => {}
        }
    }

    /// `keyword { … }` under `parent` is a child declaration: a `name none`
    /// construct that is not one of the parent construct's blocks.
    fn unnamed_child(&self, parent: Option<usize>, keyword: &str) -> bool {
        let Some(p) = parent else {
            return false;
        };
        let is_block = self
            .schemas
            .get(&self.out[p].keyword)
            .is_some_and(|s| s.blocks.iter().any(|b| b == keyword));
        !is_block
            && self
                .schemas
                .get(keyword)
                .is_some_and(|s| s.name == SchemaName::None)
    }

    fn stmts(&mut self, stmts: &'a [Stmt], parent: Option<usize>, generated: bool) {
        for s in stmts {
            self.stmt(s, parent, generated);
        }
    }

    fn stmt(&mut self, s: &'a Stmt, parent: Option<usize>, generated: bool) {
        match &s.kind {
            StmtKind::Decl(d) => self.generic(d, &s.attrs, s.span, parent, generated),
            StmtKind::If { branches, els } => {
                for (_, b) in branches {
                    self.stmts(&b.stmts, parent, generated);
                }
                if let Some(b) = els {
                    self.stmts(&b.stmts, parent, generated);
                }
            }
            StmtKind::For { body, .. } | StmtKind::While { body, .. } => {
                self.stmts(&body.stmts, parent, generated)
            }
            StmtKind::Comptime(b) => self.stmts(&b.stmts, parent, true),
            StmtKind::CondGroup(g) => self.stmts(&g.contents, parent, generated),
            _ => {}
        }
    }
}
