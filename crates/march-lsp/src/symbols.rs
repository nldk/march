//! Declarations found syntactically: the outline of a file and the index
//! go-to-definition searches.

use crate::pack::type_text;
use march_diagnostics::Span;
use march_syntax::ast::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SymKind {
    Function,
    Class,
    Const,
    Construct,
    Declaration,
    Extern,
    Extend,
    ExtendVar,
}

#[derive(Debug, Clone)]
pub struct Symbol {
    pub name: String,
    /// The keyword or header: `focus`, `effect a(x: Int)`.
    pub detail: String,
    pub kind: SymKind,
    pub span: Span,
    pub name_span: Span,
    /// The name is an identifier code can refer to (not display text such
    /// as `option "Good"`, not an unnamed declaration).
    pub referable: bool,
    pub children: Vec<Symbol>,
}

/// The outline of `file`, in source order.
pub fn collect(file: &SourceFile, text: &str) -> Vec<Symbol> {
    let mut out = Vec::new();
    for item in &file.items {
        item_symbols(item, text, &mut out);
    }
    out
}

/// Every symbol of a tree, parents before children.
pub fn flatten(symbols: &[Symbol]) -> Vec<&Symbol> {
    let mut out = Vec::new();
    fn go<'a>(s: &'a [Symbol], out: &mut Vec<&'a Symbol>) {
        for sym in s {
            out.push(sym);
            go(&sym.children, out);
        }
    }
    go(symbols, &mut out);
    out
}

/// Source text of a function header (`effect a(x: Int) -> Bool`), from its
/// keyword to its body, on one line.
fn fn_header(text: &str, start: u32, f: &FunctionDecl) -> String {
    let raw = text
        .get(start as usize..f.body.span.start as usize)
        .unwrap_or("");
    let raw = raw.trim_start().strip_prefix("pub ").unwrap_or(raw).trim();
    raw.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Where an item's own text starts: after its attributes.
fn after_attrs(attrs: &[Attribute], start: u32) -> u32 {
    attrs.last().map_or(start, |a| a.span.end)
}

fn function(f: &FunctionDecl, text: &str, start: u32, span: Span) -> Symbol {
    let mut children = Vec::new();
    block_decls(&f.body, text, &mut children);
    Symbol {
        name: f.name.text.clone(),
        detail: fn_header(text, start, f),
        kind: SymKind::Function,
        span,
        name_span: f.name.span,
        referable: true,
        children,
    }
}

fn simple(name: &Ident, detail: String, kind: SymKind, span: Span) -> Symbol {
    Symbol {
        name: name.text.clone(),
        detail,
        kind,
        span,
        name_span: name.span,
        referable: true,
        children: Vec::new(),
    }
}

fn item_symbols(item: &Item, text: &str, out: &mut Vec<Symbol>) {
    let span = item.span;
    match &item.kind {
        ItemKind::Function(f) => out.push(function(
            f,
            text,
            after_attrs(&item.attrs, span.start),
            span,
        )),
        ItemKind::Const(c) => out.push(simple(&c.name, "const".into(), SymKind::Const, span)),
        ItemKind::Extern(e) => out.push(simple(
            &e.name,
            format!("extern {}", e.kind.text),
            SymKind::Extern,
            span,
        )),
        ItemKind::Construct(c) => out.push(simple(
            &c.keyword,
            "construct".into(),
            SymKind::Construct,
            span,
        )),
        ItemKind::Declaration(d) => out.push(decl(d, text, span)),
        ItemKind::Class(c) => {
            let mut children = Vec::new();
            for e in &c.entries {
                match e {
                    ClassEntry::Function {
                        attrs,
                        decl: f,
                        span,
                    } => children.push(function(f, text, after_attrs(attrs, span.start), *span)),
                    ClassEntry::Const { decl: k, span, .. } => {
                        children.push(simple(&k.name, "const".into(), SymKind::Const, *span))
                    }
                    ClassEntry::Body(b) => body_entry(b, text, &mut children),
                }
            }
            out.push(Symbol {
                children,
                ..simple(&c.name, "class".into(), SymKind::Class, span)
            });
        }
        ItemKind::Extend(e) => {
            let mut children = Vec::new();
            for entry in &e.entries {
                match entry {
                    ExtendEntry::Var { name, ty, span, .. } => children.push(simple(
                        name,
                        format!("var {}: {}", name.text, type_text(ty)),
                        SymKind::ExtendVar,
                        *span,
                    )),
                    ExtendEntry::Function {
                        attrs,
                        decl: f,
                        span,
                        ..
                    } => children.push(function(f, text, after_attrs(attrs, span.start), *span)),
                }
            }
            let ty = type_text(&e.ty);
            out.push(Symbol {
                name: ty.clone(),
                detail: format!("extend {ty}"),
                kind: SymKind::Extend,
                span,
                name_span: e.ty.span,
                referable: false,
                children,
            });
        }
        ItemKind::CondGroup(g) => g.contents.iter().for_each(|i| item_symbols(i, text, out)),
        ItemKind::Comptime(b) => block_decls(b, text, out),
        ItemKind::Import(_)
        | ItemKind::StaticAssert(_)
        | ItemKind::Raw(_)
        | ItemKind::DocComment(_) => {}
    }
}

fn decl(d: &GenericDecl, text: &str, span: Span) -> Symbol {
    let (name, name_span, referable) = match &d.name {
        Some(DeclName::Ident(i)) => (i.text.clone(), i.span, true),
        Some(DeclName::Str(s)) => {
            let t: String = s
                .parts
                .iter()
                .map(|p| match p {
                    StrPart::Text(t) => t.as_str(),
                    StrPart::Interp(_) => "…",
                })
                .collect();
            (t, s.span, false)
        }
        Some(DeclName::Object(e)) => (
            text[e.span.start as usize..e.span.end as usize].to_owned(),
            e.span,
            false,
        ),
        None => (d.keyword.text.clone(), d.keyword.span, false),
    };
    let mut children = Vec::new();
    for e in d.body.iter().flatten() {
        body_entry(e, text, &mut children);
    }
    Symbol {
        name,
        detail: d.keyword.text.clone(),
        kind: SymKind::Declaration,
        span: span.join(d.span),
        name_span,
        referable,
        children,
    }
}

fn body_entry(e: &BodyEntry, text: &str, out: &mut Vec<Symbol>) {
    match &e.kind {
        BodyEntryKind::Nested(d) => out.push(decl(d, text, e.span)),
        BodyEntryKind::Block { stmts, .. } => stmts.iter().for_each(|s| stmt(s, text, out)),
        BodyEntryKind::Comptime(b) => block_decls(b, text, out),
        BodyEntryKind::CondGroup(g) => g.contents.iter().for_each(|e| body_entry(e, text, out)),
        BodyEntryKind::Stmt(s) => stmt(s, text, out),
        BodyEntryKind::Field { .. } | BodyEntryKind::ClauseOrCall { .. } => {}
    }
}

fn block_decls(b: &Block, text: &str, out: &mut Vec<Symbol>) {
    b.stmts.iter().for_each(|s| stmt(s, text, out));
}

fn stmt(s: &Stmt, text: &str, out: &mut Vec<Symbol>) {
    match &s.kind {
        StmtKind::Decl(d) => out.push(decl(d, text, s.span)),
        StmtKind::If { branches, els } => {
            branches.iter().for_each(|(_, b)| block_decls(b, text, out));
            if let Some(b) = els {
                block_decls(b, text, out);
            }
        }
        StmtKind::For { body, .. } | StmtKind::While { body, .. } => block_decls(body, text, out),
        StmtKind::Comptime(b) => block_decls(b, text, out),
        StmtKind::CondGroup(g) => g.contents.iter().for_each(|s| stmt(s, text, out)),
        _ => {}
    }
}
