//! Visiting every generic declaration in a syntax tree.

use march_syntax::ast::*;

/// Calls `f` for every generic declaration, outer before inner.
pub fn visit_decls<'a>(file: &'a SourceFile, f: &mut dyn FnMut(&'a GenericDecl)) {
    for item in &file.items {
        item_decls(item, f);
    }
}

fn item_decls<'a>(item: &'a Item, f: &mut dyn FnMut(&'a GenericDecl)) {
    match &item.kind {
        ItemKind::Declaration(d) => decl(d, f),
        ItemKind::Function(func) => block(&func.body, f),
        ItemKind::Comptime(b) => block(b, f),
        ItemKind::CondGroup(g) => g.contents.iter().for_each(|i| item_decls(i, f)),
        ItemKind::Class(c) => {
            for e in &c.entries {
                match e {
                    ClassEntry::Function { decl: func, .. } => block(&func.body, f),
                    ClassEntry::Body(b) => body_entry(b, f),
                    ClassEntry::Const { .. } => {}
                }
            }
        }
        ItemKind::Extend(e) => {
            for entry in &e.entries {
                if let ExtendEntry::Function { decl: func, .. } = entry {
                    block(&func.body, f);
                }
            }
        }
        _ => {}
    }
}

fn decl<'a>(d: &'a GenericDecl, f: &mut dyn FnMut(&'a GenericDecl)) {
    f(d);
    for e in d.body.iter().flatten() {
        body_entry(e, f);
    }
}

fn body_entry<'a>(e: &'a BodyEntry, f: &mut dyn FnMut(&'a GenericDecl)) {
    match &e.kind {
        BodyEntryKind::Block { stmts, .. } => stmts.iter().for_each(|s| stmt(s, f)),
        BodyEntryKind::Nested(d) => decl(d, f),
        BodyEntryKind::Comptime(b) => block(b, f),
        BodyEntryKind::CondGroup(g) => g.contents.iter().for_each(|e| body_entry(e, f)),
        BodyEntryKind::Stmt(s) => stmt(s, f),
        BodyEntryKind::Field { .. } | BodyEntryKind::ClauseOrCall { .. } => {}
    }
}

fn block<'a>(b: &'a Block, f: &mut dyn FnMut(&'a GenericDecl)) {
    b.stmts.iter().for_each(|s| stmt(s, f));
}

fn stmt<'a>(s: &'a Stmt, f: &mut dyn FnMut(&'a GenericDecl)) {
    match &s.kind {
        StmtKind::Decl(d) => decl(d, f),
        StmtKind::If { branches, els } => {
            branches.iter().for_each(|(_, b)| block(b, f));
            if let Some(b) = els {
                block(b, f);
            }
        }
        StmtKind::For { body, .. } | StmtKind::While { body, .. } => block(body, f),
        StmtKind::Comptime(b) => block(b, f),
        StmtKind::CondGroup(g) => g.contents.iter().for_each(|s| stmt(s, f)),
        _ => {}
    }
}

/// Declarations whose span contains `offset`, outermost first.
pub fn decl_chain(file: &SourceFile, offset: u32) -> Vec<&GenericDecl> {
    let mut out = Vec::new();
    visit_decls(file, &mut |d| {
        if d.span.start < offset && offset < d.span.end {
            out.push(d);
        }
    });
    out
}
