//! Canonical formatter (`march fmt`).
//!
//! Prints the AST with 4-space indentation, one statement per line, `{` on
//! the header's line and attributes on their own lines. Literal tokens
//! (numbers, strings, raw blocks) are copied verbatim from the source, as are
//! comments, which are re-attached by position. Parentheses the user wrote
//! are kept. One blank line is kept where the source had one or more. A
//! block stays on one line (`{ x }`) when it was on one line in the source
//! and holds at most one entry and no comments.
//!
//! The output keeps the input's BOM and its line-ending style (CRLF if the
//! first line ending is CRLF).

use std::cell::Cell;
use std::collections::HashMap;

use march_diagnostics::{Diagnostic, FileId, Severity, Span};

use crate::ast::*;
use crate::parser::parse_full;

/// Format MARCH source. Returns the parser's diagnostics if it has errors.
pub fn format(text: &str) -> Result<String, Vec<Diagnostic>> {
    let parsed = parse_full(FileId(0), text);
    if parsed.diags.iter().any(|d| d.severity == Severity::Error) {
        return Err(parsed.diags);
    }
    let mut f = Formatter {
        src: text,
        comments: parsed
            .comments
            .into_iter()
            .map(|s| (s, Cell::new(UNPRINTED)))
            .collect(),
        parens: parsed.parens,
        brace_open: parsed.brace_open,
    };
    let bom = text.starts_with('\u{feff}');
    let start = if bom { 3 } else { 0 };
    let nodes: Vec<Node> = parsed.file.items.iter().map(Node::Item).collect();
    let (lines, _) = f.list(start, text.len() as u32, &nodes, false);
    let nl = match text.find('\n') {
        Some(i) if i > 0 && text.as_bytes()[i - 1] == b'\r' => "\r\n",
        _ => "\n",
    };
    let mut out = String::new();
    if bom {
        out.push('\u{feff}');
    }
    for l in &lines {
        out.push_str(l.trim_end_matches([' ', '\t']));
        out.push_str(nl);
    }
    Ok(out)
}

/// Print one node, or consecutive sibling nodes, of `text` with the
/// formatter's rules: the items, body entries, statements or class /
/// `extend` / schema entries lying inside `start..end`, with the comments in
/// that range. Indentation is relative to the first node (nested lines get
/// four spaces per level); lines are joined with `\n`, without a trailing
/// newline. For editors that rewrite one node and keep the rest of the file
/// byte-identical.
///
/// `None` when the range is out of bounds, holds no node, cuts through a
/// node, or contains a parse error (errors elsewhere in `text` are fine).
pub fn format_node(text: &str, start: u32, end: u32) -> Option<String> {
    if start > end || end as usize > text.len() {
        return None;
    }
    let parsed = parse_full(FileId(0), text);
    let broken = parsed.diags.iter().any(|d| {
        d.severity == Severity::Error
            && d.primary.span.start < end
            && d.primary.span.end.max(d.primary.span.start + 1) > start
    });
    if broken {
        return None;
    }
    let top: Vec<Node> = parsed.file.items.iter().map(Node::Item).collect();
    let nodes = find_list(vec![top], start, end)?;
    let mut f = Formatter {
        src: text,
        comments: parsed
            .comments
            .into_iter()
            .map(|s| (s, Cell::new(UNPRINTED)))
            .collect(),
        parens: parsed.parens,
        brace_open: parsed.brace_open,
    };
    let (lines, _) = f.list(start, end, &nodes, false);
    let lines: Vec<&str> = lines
        .iter()
        .map(|l| l.trim_end_matches([' ', '\t']))
        .collect();
    Some(lines.join("\n"))
}

/// The nodes of one list (among `lists`, descending into the node that
/// contains the range) lying inside `start..end`.
fn find_list<'a>(lists: Vec<Vec<Node<'a>>>, start: u32, end: u32) -> Option<Vec<Node<'a>>> {
    for nodes in lists {
        let inside: Vec<Node> = nodes
            .iter()
            .copied()
            .filter(|n| n.span().start >= start && n.span().end <= end)
            .collect();
        if !inside.is_empty() {
            let cut = nodes.iter().any(|n| {
                let s = n.span();
                let overlaps = s.start < end && s.end > start;
                let within = s.start >= start && s.end <= end;
                overlaps && !within
            });
            return if cut { None } else { Some(inside) };
        }
        if let Some(n) = nodes
            .iter()
            .find(|n| n.span().start <= start && end <= n.span().end)
        {
            return find_list(n.children(), start, end);
        }
    }
    None
}

type Lines = Vec<String>;

#[derive(Clone, Copy)]
enum Node<'a> {
    Item(&'a Item),
    Stmt(&'a Stmt),
    Entry(&'a BodyEntry),
    Class(&'a ClassEntry),
    Extend(&'a ExtendEntry),
    Schema(&'a SchemaEntry),
}

impl<'a> Node<'a> {
    fn span(&self) -> Span {
        match self {
            Node::Item(i) => i.span,
            Node::Stmt(s) => s.span,
            Node::Entry(e) => e.span,
            Node::Class(ClassEntry::Function { span, .. } | ClassEntry::Const { span, .. }) => {
                *span
            }
            Node::Class(ClassEntry::Body(e)) => e.span,
            Node::Extend(ExtendEntry::Var { span, .. } | ExtendEntry::Function { span, .. }) => {
                *span
            }
            Node::Schema(s) => s.span,
        }
    }

    /// The node lists directly inside this node.
    fn children(&self) -> Vec<Vec<Node<'a>>> {
        fn stmts(b: &Block) -> Vec<Node<'_>> {
            b.stmts.iter().map(Node::Stmt).collect()
        }
        fn decl(d: &GenericDecl) -> Vec<Vec<Node<'_>>> {
            d.body
                .iter()
                .map(|b| b.iter().map(Node::Entry).collect())
                .collect()
        }
        fn entry(e: &BodyEntry) -> Vec<Vec<Node<'_>>> {
            match &e.kind {
                BodyEntryKind::Block { stmts, .. } => vec![stmts.iter().map(Node::Stmt).collect()],
                BodyEntryKind::Nested(d) => decl(d),
                BodyEntryKind::Comptime(b) => vec![stmts(b)],
                BodyEntryKind::CondGroup(g) => vec![g.contents.iter().map(Node::Entry).collect()],
                BodyEntryKind::Stmt(s) => stmt(s),
                BodyEntryKind::Field { .. } | BodyEntryKind::ClauseOrCall { .. } => Vec::new(),
            }
        }
        fn stmt(s: &Stmt) -> Vec<Vec<Node<'_>>> {
            match &s.kind {
                StmtKind::If { branches, els } => branches
                    .iter()
                    .map(|(_, b)| stmts(b))
                    .chain(els.iter().map(stmts))
                    .collect(),
                StmtKind::For { body, .. } | StmtKind::While { body, .. } => vec![stmts(body)],
                StmtKind::Decl(d) => decl(d),
                StmtKind::Comptime(b) => vec![stmts(b)],
                StmtKind::CondGroup(g) => vec![g.contents.iter().map(Node::Stmt).collect()],
                _ => Vec::new(),
            }
        }
        match *self {
            Node::Item(it) => match &it.kind {
                ItemKind::Function(f) => vec![stmts(&f.body)],
                ItemKind::Class(c) => vec![c.entries.iter().map(Node::Class).collect()],
                ItemKind::Extend(e) => vec![e.entries.iter().map(Node::Extend).collect()],
                ItemKind::Construct(c) => vec![c.entries.iter().map(Node::Schema).collect()],
                ItemKind::Comptime(b) => vec![stmts(b)],
                ItemKind::Declaration(d) => decl(d),
                ItemKind::CondGroup(g) => vec![g.contents.iter().map(Node::Item).collect()],
                _ => Vec::new(),
            },
            Node::Stmt(s) => stmt(s),
            Node::Entry(e) => entry(e),
            Node::Class(ClassEntry::Function { decl, .. })
            | Node::Extend(ExtendEntry::Function { decl, .. }) => vec![stmts(&decl.body)],
            Node::Class(ClassEntry::Body(e)) => entry(e),
            Node::Class(ClassEntry::Const { .. })
            | Node::Extend(ExtendEntry::Var { .. })
            | Node::Schema(_) => Vec::new(),
        }
    }
}

/// How a comment was printed.
const UNPRINTED: u8 = 0;
const PRINTED: u8 = 1;
/// After the value it follows, on the same line.
const INLINE: u8 = 2;

struct Formatter<'a> {
    src: &'a str,
    /// Comment spans with how they were printed ([`UNPRINTED`], …).
    comments: Vec<(Span, Cell<u8>)>,
    parens: HashMap<(u32, u32), (u32, u32)>,
    brace_open: HashMap<u32, u32>,
}

fn indent(lines: Lines) -> Lines {
    lines
        .into_iter()
        .map(|l| if l.is_empty() { l } else { format!("    {l}") })
        .collect()
}

fn newlines(s: &str) -> usize {
    let b = s.as_bytes();
    b.iter()
        .enumerate()
        .filter(|&(i, &c)| c == b'\n' || (c == b'\r' && b.get(i + 1) != Some(&b'\n')))
        .count()
}

impl<'a> Formatter<'a> {
    fn text(&self, span: Span) -> &'a str {
        &self.src[span.start as usize..span.end as usize]
    }

    fn slice(&self, a: u32, b: u32) -> &'a str {
        &self.src[a as usize..b.max(a) as usize]
    }

    /// Indices of unprinted comments starting in `[a, b)`.
    fn comments_in(&self, a: u32, b: u32) -> Vec<usize> {
        let first = self.comments.partition_point(|(s, _)| s.start < a);
        (first..self.comments.len())
            .take_while(|&i| self.comments[i].0.start < b)
            .filter(|&i| self.comments[i].1.get() == UNPRINTED)
            .collect()
    }

    fn take_comment(&mut self, i: usize) -> String {
        self.comments[i].1.set(PRINTED);
        self.text(self.comments[i].0).trim_end().to_owned()
    }

    fn mark_comment(&mut self, span: Span) {
        if let Some(c) = self.comments.iter().find(|(s, _)| *s == span) {
            c.1.set(PRINTED);
        }
    }

    // --- lists -------------------------------------------------------------

    /// Print `nodes` found between `start` and `end` with the comments in
    /// that region. With `braced`, a comment on the `{` line is returned
    /// separately (it goes after the `{`).
    fn list(
        &mut self,
        start: u32,
        end: u32,
        nodes: &[Node],
        braced: bool,
    ) -> (Lines, Option<String>) {
        let mut out: Lines = Vec::new();
        let mut opener = None;
        let mut prev = start;
        for (k, n) in nodes.iter().enumerate() {
            let span = n.span();
            self.gap_comments(&mut out, &mut opener, &mut prev, span.start, braced);
            if !out.is_empty() && newlines(self.slice(prev, span.start)) >= 2 {
                out.push(String::new());
            }
            let mut lines = self.node(*n);
            prev = span.end;
            // A comment on the node's last line trails it.
            let limit = nodes.get(k + 1).map_or(end, |n| n.span().start);
            if let Some(&i) = self.comments_in(span.end, limit).first()
                && newlines(self.slice(span.end, self.comments[i].0.start)) == 0
            {
                let c = self.take_comment(i);
                prev = self.comments[i].0.end;
                match lines.last_mut() {
                    Some(l) => {
                        l.push(' ');
                        l.push_str(&c);
                    }
                    None => lines.push(c),
                }
            }
            out.extend(lines);
        }
        self.gap_comments(&mut out, &mut opener, &mut prev, end, braced);
        (out, opener)
    }

    fn gap_comments(
        &mut self,
        out: &mut Lines,
        opener: &mut Option<String>,
        prev: &mut u32,
        until: u32,
        braced: bool,
    ) {
        for i in self.comments_in(*prev, until) {
            let cstart = self.comments[i].0.start;
            let gap = newlines(self.slice(*prev, cstart));
            let c = self.take_comment(i);
            if braced && out.is_empty() && opener.is_none() && gap == 0 {
                *opener = Some(c);
            } else {
                if !out.is_empty() && gap >= 2 {
                    out.push(String::new());
                }
                out.push(c);
            }
            *prev = self.comments[i].0.end;
        }
    }

    /// Print one node; comments inside it that nothing else printed go on
    /// their own lines before it.
    fn node(&mut self, n: Node) -> Lines {
        let lines = match n {
            Node::Item(i) => self.item(i),
            Node::Stmt(s) => self.stmt(s),
            Node::Entry(e) => self.entry(e),
            Node::Class(c) => match c {
                ClassEntry::Function { attrs, decl, .. } => {
                    let l = self.function(decl);
                    self.with_attrs(attrs, l)
                }
                ClassEntry::Const { attrs, decl, .. } => {
                    let l = vec![self.const_decl(decl)];
                    self.with_attrs(attrs, l)
                }
                ClassEntry::Body(e) => self.entry(e),
            },
            Node::Extend(e) => match e {
                ExtendEntry::Var {
                    attrs,
                    public,
                    name,
                    ty,
                    default,
                    ..
                } => {
                    let vis = if *public { "pub " } else { "" };
                    let mut s = format!("{vis}var {}: {}", name.text, self.ty(ty));
                    if let Some(d) = default {
                        s.push_str(" = ");
                        s.push_str(&self.expr(d));
                    }
                    self.with_attrs(attrs, vec![s])
                }
                ExtendEntry::Function {
                    attrs,
                    public,
                    decl,
                    ..
                } => {
                    let mut l = self.function(decl);
                    if *public && let Some(first) = l.first_mut() {
                        first.insert_str(0, "pub ");
                    }
                    self.with_attrs(attrs, l)
                }
            },
            Node::Schema(s) => vec![self.schema_entry(s)],
        };
        let span = n.span();
        let orphans = self.comments_in(span.start, span.end);
        if orphans.is_empty() {
            return lines;
        }
        let mut out: Lines = orphans.into_iter().map(|i| self.take_comment(i)).collect();
        out.extend(lines);
        out
    }

    fn with_attrs(&mut self, attrs: &[Attribute], lines: Lines) -> Lines {
        let mut out: Lines = attrs.iter().map(|a| self.attribute(a)).collect();
        out.extend(lines);
        out
    }

    /// `header { nodes }` where `close` is the offset of the `}`.
    fn braces(&mut self, header: String, close: u32, nodes: &[Node]) -> Lines {
        let open = self.brace_open.get(&close).copied().unwrap_or(close);
        let (inner, opener) = self.list(open + 1, close, nodes, true);
        let sep = if header.is_empty() { "" } else { " " };
        let one_line = newlines(self.slice(open, close)) == 0;
        // Comments printed inline after a value (`f(x /* note */)`) keep
        // the block on one line.
        let has_comments = self
            .comments
            .iter()
            .any(|(s, how)| s.start > open && s.start < close && how.get() != INLINE);
        if inner.is_empty() && opener.is_none() {
            return vec![format!("{header}{sep}{{}}")];
        }
        if one_line
            && opener.is_none()
            && !has_comments
            && nodes.len() == 1
            && inner.len() == 1
            && !inner[0].contains(['\n', '\r'])
        {
            return vec![format!("{header}{sep}{{ {} }}", inner[0])];
        }
        let mut first = format!("{header}{sep}{{");
        if let Some(c) = opener {
            first.push(' ');
            first.push_str(&c);
        }
        let mut out = vec![first];
        out.extend(indent(inner));
        out.push("}".into());
        out
    }

    fn block(&mut self, header: String, b: &Block) -> Lines {
        let nodes: Vec<Node> = b.stmts.iter().map(Node::Stmt).collect();
        self.braces(header, b.span.end - 1, &nodes)
    }

    // --- items -------------------------------------------------------------

    fn item(&mut self, it: &Item) -> Lines {
        let mut lines = match &it.kind {
            ItemKind::Import(i) => {
                let mut s = format!("import {}", path(&i.path));
                if let Some(names) = &i.names {
                    let n: Vec<&str> = names.iter().map(|n| n.text.as_str()).collect();
                    s.push_str(&format!(".{{{}}}", n.join(", ")));
                }
                vec![s]
            }
            ItemKind::Const(c) => vec![self.const_decl(c)],
            ItemKind::Function(f) => self.function(f),
            ItemKind::Class(c) => {
                let mut h = format!("class {}({})", c.name.text, self.params(&c.params));
                if let Some(b) = &c.base {
                    h.push_str(&format!(" : {}({})", b.name.text, self.args(&b.args)));
                }
                let nodes: Vec<Node> = c.entries.iter().map(Node::Class).collect();
                self.braces(h, it.span.end - 1, &nodes)
            }
            ItemKind::Extend(e) => {
                let h = format!("extend {}", self.ty(&e.ty));
                let nodes: Vec<Node> = e.entries.iter().map(Node::Extend).collect();
                self.braces(h, it.span.end - 1, &nodes)
            }
            ItemKind::Construct(c) => {
                let mut h = format!("construct {}", c.keyword.text);
                match &c.for_kind {
                    Some(ConstructFor::AnyScope) => h.push_str(" for scope"),
                    Some(ConstructFor::Type(t)) => h.push_str(&format!(" for {}", self.ty(t))),
                    None => {}
                }
                let nodes: Vec<Node> = c.entries.iter().map(Node::Schema).collect();
                self.braces(h, it.span.end - 1, &nodes)
            }
            ItemKind::Extern(e) => {
                let mut s = format!("extern {} {}", e.kind.text, e.name.text);
                if let Some(g) = &e.game_name {
                    s.push_str(&format!(" = {}", self.text(g.span)));
                }
                if let Some(t) = &e.ty {
                    s.push_str(&format!(": {}", self.ty(t)));
                }
                vec![s]
            }
            ItemKind::Comptime(b) => self.block("comptime".into(), b),
            ItemKind::StaticAssert(a) => {
                let mut s = format!("static assert({}", self.expr(&a.cond));
                if let Some(m) = &a.message {
                    s.push_str(&format!(", {}", self.text(m.span)));
                }
                s.push(')');
                vec![s]
            }
            ItemKind::Declaration(d) => self.decl(d),
            ItemKind::Raw(r) => vec![self.text(r.span).to_owned()],
            ItemKind::CondGroup(g) => {
                let nodes: Vec<Node> = g.contents.iter().map(Node::Item).collect();
                let h = format!("@if({})", self.expr(&g.cond));
                self.braces(h, g.span.end - 1, &nodes)
            }
            ItemKind::DocComment(d) => {
                self.mark_comment(d.span);
                vec![self.text(d.span).trim_end().to_owned()]
            }
        };
        if it.public
            && let Some(first) = lines.first_mut()
        {
            first.insert_str(0, "pub ");
        }
        self.with_attrs(&it.attrs, lines)
    }

    fn const_decl(&self, c: &ConstDecl) -> String {
        let mut s = format!("const {}", c.name.text);
        if let Some(t) = &c.ty {
            s.push_str(&format!(": {}", self.ty(t)));
        }
        s.push_str(&format!(" = {}", self.expr(&c.value)));
        s
    }

    fn function(&mut self, f: &FunctionDecl) -> Lines {
        let kw = match f.kind {
            FnKind::Effect => "effect",
            FnKind::Trigger => "trigger",
            FnKind::Comptime => "comptime fn",
        };
        let mut h = format!("{kw} {}({})", f.name.text, self.params(&f.params));
        if let Some(r) = &f.ret {
            h.push_str(&format!(" -> {}", self.ty(r)));
        }
        self.block(h, &f.body)
    }

    fn params(&self, ps: &[Param]) -> String {
        ps.iter()
            .map(|p| {
                let mut s = format!("{}: {}", p.name.text, self.ty(&p.ty));
                if let Some(d) = &p.default {
                    s.push_str(&format!(" = {}", self.expr(d)));
                }
                s
            })
            .collect::<Vec<_>>()
            .join(", ")
    }

    fn schema_entry(&self, e: &SchemaEntry) -> String {
        match &e.kind {
            SchemaEntryKind::Name(n) => match n {
                SchemaName::IdNumeric => "name id numeric".into(),
                SchemaName::IdPrefixed => "name id prefixed".into(),
                SchemaName::Ident => "name ident".into(),
                SchemaName::Text => "name text".into(),
                SchemaName::TextOptional => "name text optional".into(),
                SchemaName::None => "name none".into(),
                SchemaName::Object(t) => format!("name object {}", t.text),
            },
            SchemaEntryKind::Defines(i) => format!("defines {}", i.text),
            SchemaEntryKind::Field { name, ty, default } => {
                let mut s = format!("field {}: {}", name.text, self.ty(ty));
                if let Some(d) = default {
                    s.push_str(&format!(" = {}", self.expr(d)));
                }
                s
            }
            SchemaEntryKind::Clause { name, kind, scope } => match kind {
                ClauseSchemaKind::Trigger => match scope {
                    Some(t) => format!("clause {}: trigger in {}", name.text, self.ty(t)),
                    None => format!("clause {}: trigger", name.text),
                },
                ClauseSchemaKind::Refs(t) => format!("clause {}: refs {}", name.text, self.ty(t)),
                ClauseSchemaKind::RefsAny(t) => {
                    format!("clause {}: refs any {}", name.text, self.ty(t))
                }
            },
            SchemaEntryKind::Section { keyword, ty } => {
                format!("section {}: {}", keyword.text, self.ty(ty))
            }
            SchemaEntryKind::Block { name, ctx, scope } => {
                let c = match ctx {
                    Context::Effect => "effect".to_owned(),
                    Context::Trigger => "trigger".to_owned(),
                    Context::Modifier => "modifier".to_owned(),
                    Context::Map(k, v) => format!("map {} -> {}", self.ty(k), self.ty(v)),
                };
                let mut s = format!("block {}: {c}", name.text);
                if let Some(t) = scope {
                    s.push_str(&format!(" in {}", self.ty(t)));
                }
                s
            }
            SchemaEntryKind::Body(b) => format!(
                "body: {}",
                match b {
                    BodyContext::Effect => "effect".to_owned(),
                    BodyContext::Trigger => "trigger".to_owned(),
                    BodyContext::Decls => "decls".to_owned(),
                    BodyContext::None => "none".to_owned(),
                    BodyContext::Patch => "patch".to_owned(),
                    BodyContext::Map(k, v) => format!("map {} -> {}", self.ty(k), self.ty(v)),
                }
            ),
            SchemaEntryKind::Child { keyword, count } => {
                let mut s = format!("child {}", keyword.text);
                match count {
                    Some(ChildCount::Many) => s.push_str(" many"),
                    Some(ChildCount::One) => s.push_str(" one"),
                    None => {}
                }
                s
            }
            SchemaEntryKind::Layout => "layout".into(),
            SchemaEntryKind::From(f) => format!("from {}", f.text),
            SchemaEntryKind::FormExtend => "form extend".into(),
            SchemaEntryKind::ScopesByObject => "scopes by object".into(),
            SchemaEntryKind::AddsObject { kind, numbered } => {
                let mut s = format!("adds object {}", kind.text);
                if *numbered {
                    s.push_str(" numbered");
                }
                s
            }
            SchemaEntryKind::Lower(LowerWith::Comptime(p)) => {
                format!("lower with comptime fn {}", path(p))
            }
            SchemaEntryKind::Lower(LowerWith::Hook(s)) => {
                format!("lower with hook {}", self.text(s.span))
            }
        }
    }

    // --- declarations, entries, statements ---------------------------------

    fn decl(&mut self, d: &GenericDecl) -> Lines {
        let mut h = if d.public {
            format!("pub {}", d.keyword.text)
        } else {
            d.keyword.text.clone()
        };
        if d.extend {
            h = format!("extend {h}");
        }
        match &d.name {
            Some(DeclName::Ident(i)) => h.push_str(&format!(" {}", i.text)),
            Some(DeclName::Str(s)) => h.push_str(&format!(" {}", self.text(s.span))),
            Some(DeclName::Object(e)) => h.push_str(&format!(" {}", self.expr(e))),
            None => {}
        }
        if let Some(f) = &d.for_clause {
            h.push_str(" for");
            if !f.path.is_empty() {
                h.push_str(&format!(" {}", path(&f.path)));
            }
            if let Some(t) = &f.target {
                h.push_str(&format!(" {}", self.expr(t)));
            }
        }
        for c in &d.clauses {
            h.push_str(&format!(" {} ({})", c.name.text, self.expr(&c.value)));
        }
        match &d.body {
            Some(entries) => {
                let nodes: Vec<Node> = entries.iter().map(Node::Entry).collect();
                self.braces(h, d.span.end - 1, &nodes)
            }
            None => vec![h],
        }
    }

    fn entry(&mut self, e: &BodyEntry) -> Lines {
        let lines = match &e.kind {
            BodyEntryKind::Field { key, value } => {
                vec![format!("{} = {}", key.text, self.expr(value))]
            }
            BodyEntryKind::ClauseOrCall { name, args } => {
                // Keep the author's `name (x)` (clause style) vs `name(x)` (call style).
                let rest = &self.src[name.span.end as usize..];
                let sep = if rest.starts_with([' ', '\t']) {
                    " "
                } else {
                    ""
                };
                vec![format!("{}{sep}({})", name.text, self.args(args))]
            }
            BodyEntryKind::Block { name, stmts } => {
                let nodes: Vec<Node> = stmts.iter().map(Node::Stmt).collect();
                self.braces(name.text.clone(), e.span.end - 1, &nodes)
            }
            BodyEntryKind::Nested(d) => self.decl(d),
            BodyEntryKind::Comptime(b) => self.block("comptime".into(), b),
            BodyEntryKind::CondGroup(g) => {
                let nodes: Vec<Node> = g.contents.iter().map(Node::Entry).collect();
                let h = format!("@if({})", self.expr(&g.cond));
                self.braces(h, g.span.end - 1, &nodes)
            }
            BodyEntryKind::Stmt(s) => self.stmt(s),
        };
        self.with_attrs(&e.attrs, lines)
    }

    fn stmt(&mut self, s: &Stmt) -> Lines {
        let lines = match &s.kind {
            StmtKind::Let { name, ty, value } | StmtKind::Var { name, ty, value } => {
                let kw = if matches!(s.kind, StmtKind::Let { .. }) {
                    "let"
                } else {
                    "var"
                };
                let mut l = format!("{kw} {}", name.text);
                if let Some(t) = ty {
                    l.push_str(&format!(": {}", self.ty(t)));
                }
                l.push_str(&format!(" = {}", self.expr(value)));
                vec![l]
            }
            StmtKind::Assign { target, op, value } => {
                let o = match op {
                    AssignOp::Assign => "=",
                    AssignOp::AddAssign => "+=",
                    AssignOp::SubAssign => "-=",
                    AssignOp::MulAssign => "*=",
                    AssignOp::DivAssign => "/=",
                };
                vec![format!("{} {o} {}", self.expr(target), self.expr(value))]
            }
            StmtKind::Expr(e) => vec![self.expr(e)],
            StmtKind::If { branches, els } => {
                let mut out: Lines = Vec::new();
                for (k, (cond, body)) in branches.iter().enumerate() {
                    let kw = if k == 0 { "if" } else { "else if" };
                    let h = format!("{kw} ({})", self.expr(cond));
                    let b = self.block(h, body);
                    join_else(&mut out, b);
                }
                if let Some(b) = els {
                    let b = self.block("else".into(), b);
                    join_else(&mut out, b);
                }
                out
            }
            StmtKind::For {
                var,
                iter,
                filter,
                body,
            } => {
                let mut h = format!("for ({} in {}", var.text, self.expr(iter));
                if let Some(f) = filter {
                    h.push_str(&format!(" where ({})", self.expr(f)));
                }
                h.push(')');
                self.block(h, body)
            }
            StmtKind::While { cond, body } => {
                let h = format!("while ({})", self.expr(cond));
                self.block(h, body)
            }
            StmtKind::Return(e) => vec![match e {
                Some(e) => format!("return {}", self.expr(e)),
                None => "return".into(),
            }],
            StmtKind::Raw(r) => vec![self.text(r.span).to_owned()],
            StmtKind::Decl(d) => self.decl(d),
            StmtKind::Comptime(b) => self.block("comptime".into(), b),
            StmtKind::CondGroup(g) => {
                let nodes: Vec<Node> = g.contents.iter().map(Node::Stmt).collect();
                let h = format!("@if({})", self.expr(&g.cond));
                self.braces(h, g.span.end - 1, &nodes)
            }
        };
        self.with_attrs(&s.attrs, lines)
    }

    fn attribute(&self, a: &Attribute) -> String {
        if a.args.is_empty() {
            format!("@{}", a.name.text)
        } else {
            format!("@{}({})", a.name.text, self.args(&a.args))
        }
    }

    // --- expressions -------------------------------------------------------

    fn args(&self, args: &[Arg]) -> String {
        args.iter()
            .map(|a| match &a.name {
                Some(n) => format!("{}: {}", n.text, self.expr(&a.value)),
                None => self.expr(&a.value),
            })
            .collect::<Vec<_>>()
            .join(", ")
    }

    fn ty(&self, t: &TypeExpr) -> String {
        if t.args.is_empty() {
            path(&t.name)
        } else {
            let a: Vec<String> = t.args.iter().map(|t| self.ty(t)).collect();
            format!("{}<{}>", path(&t.name), a.join(", "))
        }
    }

    /// The span inside the user's parentheses, if `span` is parenthesised.
    fn unparen(&self, span: Span) -> Option<Span> {
        let mut key = (span.start, span.end);
        let mut found = None;
        while let Some(&inner) = self.parens.get(&key) {
            found = Some(Span::new(span.file, inner.0, inner.1));
            key = inner;
        }
        found
    }

    fn expr(&self, e: &Expr) -> String {
        let mut s = match self.unparen(e.span) {
            Some(inner) => format!("({})", self.expr_kind(e, inner)),
            None => self.expr_kind(e, e.span),
        };
        if let Some(c) = self.inline_comment(e.span.end) {
            s.push(' ');
            s.push_str(c);
        }
        s
    }

    /// A `/* … */` comment on one line right after a value ending at `end`
    /// (spaces between): it stays after the value, e.g. a name written by
    /// the map picker (`State(6) /* Flanders */`). Marked printed.
    fn inline_comment(&self, end: u32) -> Option<&'a str> {
        let i = self.comments.partition_point(|(s, _)| s.start < end);
        let (span, how) = self.comments.get(i)?;
        let text = self.text(*span);
        let gap = self.slice(end, span.start);
        if how.get() != UNPRINTED
            || !gap.chars().all(|c| c == ' ' || c == '\t')
            || !text.starts_with("/*")
            || text.contains(['\n', '\r'])
        {
            return None;
        }
        how.set(INLINE);
        Some(text)
    }

    /// An operand that needs parentheses at precedence `min` gets them even
    /// if the source had none (only relevant for synthesised trees).
    fn operand(&self, e: &Expr, min: u8) -> String {
        if self.unparen(e.span).is_none() && prec(e) < min {
            format!("({})", self.expr(e))
        } else {
            self.expr(e)
        }
    }

    fn expr_kind(&self, e: &Expr, span: Span) -> String {
        match &e.kind {
            ExprKind::Int(_)
            | ExprKind::Decimal(_)
            | ExprKind::Percent(_)
            | ExprKind::Date { .. }
            | ExprKind::Str(_)
            | ExprKind::Raw(_) => self.text(span).to_owned(),
            ExprKind::Bool(b) => b.to_string(),
            ExprKind::This => "this".into(),
            ExprKind::Duration { amount, .. } => {
                // The unit word as written (`month` vs `months`).
                let t = self.text(span);
                let word_start = t.trim_end_matches(|c: char| c.is_ascii_alphabetic()).len();
                format!("{} {}", self.operand(amount, POSTFIX), &t[word_start..])
            }
            ExprKind::Path(p) => path(p),
            ExprKind::Field { base, field } => {
                format!("{}.{}", self.operand(base, POSTFIX + 1), field.text)
            }
            ExprKind::Call { callee, args } => {
                format!("{}({})", self.operand(callee, POSTFIX + 1), self.args(args))
            }
            ExprKind::Index { base, index } => {
                format!("{}[{}]", self.operand(base, POSTFIX + 1), self.expr(index))
            }
            ExprKind::Unary { op, operand } => {
                let o = match op {
                    UnaryOp::Not => "!",
                    UnaryOp::Neg => "-",
                };
                format!("{o}{}", self.operand(operand, UNARY))
            }
            ExprKind::Binary { op, lhs, rhs } => {
                let p = binary_prec(*op);
                // Left-associative; comparisons do not chain.
                let lmin = if p == 3 { p + 1 } else { p };
                format!(
                    "{} {} {}",
                    self.operand(lhs, lmin),
                    binary_str(*op),
                    self.operand(rhs, p + 1)
                )
            }
            ExprKind::List(items) => {
                let v: Vec<String> = items.iter().map(|i| self.expr(i)).collect();
                format!("[{}]", v.join(", "))
            }
        }
    }
}

const UNARY: u8 = 6;
const POSTFIX: u8 = 7;

fn prec(e: &Expr) -> u8 {
    match &e.kind {
        ExprKind::Binary { op, .. } => binary_prec(*op),
        ExprKind::Unary { .. } => UNARY,
        ExprKind::Duration { .. } => POSTFIX,
        _ => POSTFIX + 1,
    }
}

fn binary_prec(op: BinaryOp) -> u8 {
    match op {
        BinaryOp::Or => 1,
        BinaryOp::And => 2,
        BinaryOp::Eq | BinaryOp::Ne | BinaryOp::Lt | BinaryOp::Le | BinaryOp::Gt | BinaryOp::Ge => {
            3
        }
        BinaryOp::Add | BinaryOp::Sub => 4,
        BinaryOp::Mul | BinaryOp::Div => 5,
    }
}

fn binary_str(op: BinaryOp) -> &'static str {
    match op {
        BinaryOp::Or => "||",
        BinaryOp::And => "&&",
        BinaryOp::Eq => "==",
        BinaryOp::Ne => "!=",
        BinaryOp::Lt => "<",
        BinaryOp::Le => "<=",
        BinaryOp::Gt => ">",
        BinaryOp::Ge => ">=",
        BinaryOp::Add => "+",
        BinaryOp::Sub => "-",
        BinaryOp::Mul => "*",
        BinaryOp::Div => "/",
    }
}

fn path(p: &[Ident]) -> String {
    p.iter()
        .map(|i| i.text.as_str())
        .collect::<Vec<_>>()
        .join(".")
}

/// Append an `else …` block to an `if` chain: `} else … {` on one line.
fn join_else(out: &mut Lines, next: Lines) {
    match out.pop() {
        None => out.extend(next),
        Some(last) => {
            let mut next = next.into_iter();
            out.push(format!("{last} {}", next.next().unwrap_or_default()));
            out.extend(next);
        }
    }
}
