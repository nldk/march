//! Test helpers: compact S-expression rendering of AST nodes.
#![allow(dead_code)]

use march_diagnostics::{Diagnostic, FileId, Severity};
use march_syntax::ast::*;

pub fn parse(src: &str) -> (SourceFile, Vec<Diagnostic>) {
    march_syntax::parse(FileId(0), src)
}

pub fn parse_ok(src: &str) -> SourceFile {
    let (f, d) = parse(src);
    let errs: Vec<_> = d.iter().filter(|d| d.severity == Severity::Error).collect();
    assert!(
        errs.is_empty(),
        "unexpected diagnostics for {src:?}: {errs:#?}"
    );
    f
}

pub fn codes(src: &str) -> Vec<&'static str> {
    parse(src).1.iter().map(|d| d.code).collect()
}

pub fn expr(e: &Expr) -> String {
    match &e.kind {
        ExprKind::Int(n) => n.to_string(),
        ExprKind::Decimal(n) => format!("dec:{n}"),
        ExprKind::Percent(n) => format!("pct:{n}"),
        ExprKind::Bool(b) => b.to_string(),
        ExprKind::Date { year, month, day } => format!("date:{year}.{month}.{day}"),
        ExprKind::Str(s) => strlit(s),
        ExprKind::Duration { amount, unit } => format!("({unit:?} {})", expr(amount)),
        ExprKind::Path(p) => path(p),
        ExprKind::Field { base, field } => format!("(. {} {})", expr(base), field.text),
        ExprKind::Call { callee, args: a } => {
            let mut s = format!("(call {}", expr(callee));
            for a in a {
                s.push(' ');
                s.push_str(&arg(a));
            }
            s + ")"
        }
        ExprKind::Index { base, index } => format!("([] {} {})", expr(base), expr(index)),
        ExprKind::Unary { op, operand } => {
            let o = match op {
                UnaryOp::Not => "!",
                UnaryOp::Neg => "neg",
            };
            format!("({o} {})", expr(operand))
        }
        ExprKind::Binary { op, lhs, rhs } => {
            let o = match op {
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
            };
            format!("({o} {} {})", expr(lhs), expr(rhs))
        }
        ExprKind::List(items) => {
            let v: Vec<String> = items.iter().map(expr).collect();
            format!("[{}]", v.join(" "))
        }
        ExprKind::This => "this".into(),
        ExprKind::Raw(r) => format!("raw{:?}", r.text),
    }
}

pub fn arg(a: &Arg) -> String {
    match &a.name {
        Some(n) => format!("{}:{}", n.text, expr(&a.value)),
        None => expr(&a.value),
    }
}

pub fn path(p: &[Ident]) -> String {
    p.iter()
        .map(|i| i.text.as_str())
        .collect::<Vec<_>>()
        .join(".")
}

pub fn strlit(s: &StrLit) -> String {
    let mut out = String::from("\"");
    for p in &s.parts {
        match p {
            StrPart::Text(t) => out.push_str(t),
            StrPart::Interp(e) => {
                out.push_str("${");
                out.push_str(&expr(e));
                out.push('}');
            }
        }
    }
    out + "\""
}

pub fn ty(t: &TypeExpr) -> String {
    if t.args.is_empty() {
        path(&t.name)
    } else {
        let a: Vec<String> = t.args.iter().map(ty).collect();
        format!("{}<{}>", path(&t.name), a.join(","))
    }
}

fn attrs(a: &[Attribute]) -> String {
    a.iter()
        .map(|a| {
            let args: Vec<String> = a.args.iter().map(arg).collect();
            format!("@{}({}) ", a.name.text, args.join(","))
        })
        .collect()
}

pub fn block(b: &Block) -> String {
    let v: Vec<String> = b.stmts.iter().map(stmt).collect();
    format!("{{{}}}", v.join("; "))
}

pub fn stmt(s: &Stmt) -> String {
    let body = match &s.kind {
        StmtKind::Let { name, ty: t, value } => format!(
            "let {}{} = {}",
            name.text,
            t.as_ref()
                .map(|t| format!(":{}", ty(t)))
                .unwrap_or_default(),
            expr(value)
        ),
        StmtKind::Var { name, ty: t, value } => format!(
            "var {}{} = {}",
            name.text,
            t.as_ref()
                .map(|t| format!(":{}", ty(t)))
                .unwrap_or_default(),
            expr(value)
        ),
        StmtKind::Assign { target, op, value } => {
            format!("{} {op:?} {}", expr(target), expr(value))
        }
        StmtKind::Expr(e) => expr(e),
        StmtKind::If { branches, els } => {
            let mut s = String::from("if");
            for (c, b) in branches {
                s.push_str(&format!(" {} {}", expr(c), block(b)));
            }
            if let Some(e) = els {
                s.push_str(&format!(" else {}", block(e)));
            }
            s
        }
        StmtKind::For {
            var,
            iter,
            filter,
            body,
        } => format!(
            "for {} in {}{} {}",
            var.text,
            expr(iter),
            filter
                .as_ref()
                .map(|f| format!(" where {}", expr(f)))
                .unwrap_or_default(),
            block(body)
        ),
        StmtKind::While { cond, body } => format!("while {} {}", expr(cond), block(body)),
        StmtKind::Return(e) => match e {
            Some(e) => format!("return {}", expr(e)),
            None => "return".into(),
        },
        StmtKind::Raw(r) => format!("raw{:?}", r.text),
        StmtKind::Decl(d) => decl(d),
        StmtKind::Comptime(b) => format!("comptime {}", block(b)),
        StmtKind::CondGroup(g) => {
            let v: Vec<String> = g.contents.iter().map(stmt).collect();
            format!("@if {} {{{}}}", expr(&g.cond), v.join("; "))
        }
    };
    format!("{}{}", attrs(&s.attrs), body)
}

pub fn decl(d: &GenericDecl) -> String {
    let mut s = format!("decl {}", d.keyword.text);
    match &d.name {
        Some(DeclName::Ident(i)) => s.push_str(&format!(" {}", i.text)),
        Some(DeclName::Str(st)) => s.push_str(&format!(" {}", strlit(st))),
        Some(DeclName::Object(e)) => s.push_str(&format!(" <{}>", expr(e))),
        None => {}
    }
    if let Some(f) = &d.for_clause {
        s.push_str(&format!(" for [{}]", path(&f.path)));
        if let Some(t) = &f.target {
            s.push_str(&format!(" {}", expr(t)));
        }
    }
    for c in &d.clauses {
        s.push_str(&format!(" {}({})", c.name.text, expr(&c.value)));
    }
    if let Some(b) = &d.body {
        let v: Vec<String> = b.iter().map(entry).collect();
        s.push_str(&format!(" {{{}}}", v.join("; ")));
    }
    s
}

pub fn entry(e: &BodyEntry) -> String {
    let body = match &e.kind {
        BodyEntryKind::Field { key, value } => format!("field {} = {}", key.text, expr(value)),
        BodyEntryKind::ClauseOrCall { name, args } => {
            let a: Vec<String> = args.iter().map(arg).collect();
            format!("coc {}({})", name.text, a.join(", "))
        }
        BodyEntryKind::Block { name, stmts } => {
            let v: Vec<String> = stmts.iter().map(stmt).collect();
            format!("block {} {{{}}}", name.text, v.join("; "))
        }
        BodyEntryKind::Nested(d) => decl(d),
        BodyEntryKind::Comptime(b) => format!("comptime {}", block(b)),
        BodyEntryKind::CondGroup(g) => {
            let v: Vec<String> = g.contents.iter().map(entry).collect();
            format!("@if {} {{{}}}", expr(&g.cond), v.join("; "))
        }
        BodyEntryKind::Stmt(s) => format!("stmt {}", stmt(s)),
    };
    format!("{}{}", attrs(&e.attrs), body)
}

/// Statements of the first function in `effect f() { <src> }`.
pub fn stmts(src: &str) -> Vec<String> {
    let f = parse_ok(&format!("effect f() {{\n{src}\n}}"));
    match &f.items[0].kind {
        ItemKind::Function(func) => func.body.stmts.iter().map(stmt).collect(),
        k => panic!("not a function: {k:?}"),
    }
}

/// The value of `const X = <src>`.
pub fn ex(src: &str) -> String {
    let f = parse_ok(&format!("const X = {src}"));
    match &f.items[0].kind {
        ItemKind::Const(c) => expr(&c.value),
        k => panic!("not a const: {k:?}"),
    }
}

/// Body entries of `event E { <src> }`.
pub fn entries(src: &str) -> Vec<String> {
    let f = parse_ok(&format!("event E {{\n{src}\n}}"));
    match &f.items[0].kind {
        ItemKind::Declaration(d) => d.body.as_ref().unwrap().iter().map(entry).collect(),
        k => panic!("not a declaration: {k:?}"),
    }
}
