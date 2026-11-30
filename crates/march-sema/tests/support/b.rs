//! Concise AST builders. Every node gets a fresh, unique span so diagnostics
//! can be told apart.
#![allow(dead_code)]

use march_diagnostics::{FileId, Span};
use march_syntax::ast::*;
use std::cell::Cell;

thread_local! {
    static NEXT: Cell<u32> = const { Cell::new(0) };
}

pub fn sp() -> Span {
    NEXT.with(|n| {
        let s = n.get();
        n.set(s + 2);
        Span::new(FileId(0), s, s + 1)
    })
}

pub fn id(s: &str) -> Ident {
    Ident {
        text: s.into(),
        span: sp(),
    }
}

fn ex(kind: ExprKind) -> Expr {
    Expr { kind, span: sp() }
}

// ---- expressions ----------------------------------------------------------

/// `a.b.c`
pub fn p(path: &str) -> Expr {
    ex(ExprKind::Path(path.split('.').map(id).collect()))
}
pub fn int(i: i64) -> Expr {
    ex(ExprKind::Int(i))
}
/// Decimal in thousandths: `dec(1500)` is `1.5`.
pub fn dec(thousandths: i64) -> Expr {
    ex(ExprKind::Decimal(thousandths))
}
/// Percent: `pct(5)` is `5%`.
pub fn pct(percent: i64) -> Expr {
    ex(ExprKind::Percent(percent * 10))
}
pub fn boolean(b: bool) -> Expr {
    ex(ExprKind::Bool(b))
}
pub fn strlit(text: &str) -> StrLit {
    StrLit {
        parts: vec![StrPart::Text(text.into())],
        span: sp(),
    }
}
pub fn s(text: &str) -> Expr {
    ex(ExprKind::Str(strlit(text)))
}
pub enum Part {
    T(&'static str),
    E(Expr),
}
pub fn istrlit(parts: Vec<Part>) -> StrLit {
    StrLit {
        parts: parts
            .into_iter()
            .map(|p| match p {
                Part::T(t) => StrPart::Text(t.into()),
                Part::E(e) => StrPart::Interp(e),
            })
            .collect(),
        span: sp(),
    }
}
/// Interpolated string: `is(vec![T("a "), E(p("x"))])`.
pub fn is(parts: Vec<Part>) -> Expr {
    ex(ExprKind::Str(istrlit(parts)))
}
pub fn dur(amount: Expr, unit: DurationUnit) -> Expr {
    ex(ExprKind::Duration {
        amount: Box::new(amount),
        unit,
    })
}
pub fn days(n: i64) -> Expr {
    dur(int(n), DurationUnit::Days)
}
pub fn field(base: Expr, name: &str) -> Expr {
    ex(ExprKind::Field {
        base: Box::new(base),
        field: id(name),
    })
}
pub fn call(callee: Expr, args: Vec<Arg>) -> Expr {
    ex(ExprKind::Call {
        callee: Box::new(callee),
        args,
    })
}
/// `name(args)` with a path callee.
pub fn callp(path: &str, args: Vec<Arg>) -> Expr {
    call(p(path), args)
}
pub fn a(value: Expr) -> Arg {
    Arg { name: None, value }
}
pub fn na(name: &str, value: Expr) -> Arg {
    Arg {
        name: Some(id(name)),
        value,
    }
}
pub fn index(base: Expr, i: Expr) -> Expr {
    ex(ExprKind::Index {
        base: Box::new(base),
        index: Box::new(i),
    })
}
pub fn bin(op: BinaryOp, l: Expr, r: Expr) -> Expr {
    ex(ExprKind::Binary {
        op,
        lhs: Box::new(l),
        rhs: Box::new(r),
    })
}
pub fn and(l: Expr, r: Expr) -> Expr {
    bin(BinaryOp::And, l, r)
}
pub fn or(l: Expr, r: Expr) -> Expr {
    bin(BinaryOp::Or, l, r)
}
pub fn eq(l: Expr, r: Expr) -> Expr {
    bin(BinaryOp::Eq, l, r)
}
pub fn lt(l: Expr, r: Expr) -> Expr {
    bin(BinaryOp::Lt, l, r)
}
pub fn gt(l: Expr, r: Expr) -> Expr {
    bin(BinaryOp::Gt, l, r)
}
pub fn le(l: Expr, r: Expr) -> Expr {
    bin(BinaryOp::Le, l, r)
}
pub fn ge(l: Expr, r: Expr) -> Expr {
    bin(BinaryOp::Ge, l, r)
}
pub fn add(l: Expr, r: Expr) -> Expr {
    bin(BinaryOp::Add, l, r)
}
pub fn sub(l: Expr, r: Expr) -> Expr {
    bin(BinaryOp::Sub, l, r)
}
pub fn mul(l: Expr, r: Expr) -> Expr {
    bin(BinaryOp::Mul, l, r)
}
pub fn div(l: Expr, r: Expr) -> Expr {
    bin(BinaryOp::Div, l, r)
}
pub fn not(e: Expr) -> Expr {
    ex(ExprKind::Unary {
        op: UnaryOp::Not,
        operand: Box::new(e),
    })
}
pub fn neg(e: Expr) -> Expr {
    ex(ExprKind::Unary {
        op: UnaryOp::Neg,
        operand: Box::new(e),
    })
}
pub fn list(items: Vec<Expr>) -> Expr {
    ex(ExprKind::List(items))
}
pub fn this() -> Expr {
    ex(ExprKind::This)
}
/// Raw block; `interps` are (byte offset in `text`, expr).
pub fn raw(text: &str, interps: Vec<(u32, Expr)>) -> RawBlock {
    RawBlock {
        text: text.into(),
        interpolations: interps,
        span: sp(),
    }
}
/// Raw block where each `$` in `marked` is replaced by the next expression.
pub fn raw_m(marked: &str, exprs: Vec<Expr>) -> RawBlock {
    let mut text = String::new();
    let mut interps = Vec::new();
    let mut exprs = exprs.into_iter();
    for c in marked.chars() {
        if c == '$' {
            interps.push((text.len() as u32, exprs.next().expect("expr per $")));
        } else {
            text.push(c);
        }
    }
    raw(&text, interps)
}
pub fn raw_expr(text: &str) -> Expr {
    ex(ExprKind::Raw(raw(text, vec![])))
}

// ---- statements -----------------------------------------------------------

fn st(kind: StmtKind) -> Stmt {
    Stmt {
        attrs: vec![],
        kind,
        span: sp(),
    }
}
pub fn with_attrs(mut s: Stmt, attrs: Vec<Attribute>) -> Stmt {
    s.attrs = attrs;
    s
}
pub fn assign_op(target: Expr, op: AssignOp, value: Expr) -> Stmt {
    st(StmtKind::Assign { target, op, value })
}
pub fn set(target: Expr, value: Expr) -> Stmt {
    assign_op(target, AssignOp::Assign, value)
}
pub fn add_to(target: Expr, value: Expr) -> Stmt {
    assign_op(target, AssignOp::AddAssign, value)
}
pub fn sub_from(target: Expr, value: Expr) -> Stmt {
    assign_op(target, AssignOp::SubAssign, value)
}
pub fn es(e: Expr) -> Stmt {
    st(StmtKind::Expr(e))
}
pub fn let_(name: &str, value: Expr) -> Stmt {
    st(StmtKind::Let {
        name: id(name),
        ty: None,
        value,
    })
}
pub fn var_(name: &str, value: Expr) -> Stmt {
    st(StmtKind::Var {
        name: id(name),
        ty: None,
        value,
    })
}
pub fn block(stmts: Vec<Stmt>) -> Block {
    Block { stmts, span: sp() }
}
pub fn if_(cond: Expr, then: Vec<Stmt>, els: Option<Vec<Stmt>>) -> Stmt {
    st(StmtKind::If {
        branches: vec![(cond, block(then))],
        els: els.map(block),
    })
}
pub fn if_chain(branches: Vec<(Expr, Vec<Stmt>)>, els: Option<Vec<Stmt>>) -> Stmt {
    st(StmtKind::If {
        branches: branches.into_iter().map(|(c, b)| (c, block(b))).collect(),
        els: els.map(block),
    })
}
pub fn for_(var: &str, iter: Expr, filter: Option<Expr>, body: Vec<Stmt>) -> Stmt {
    st(StmtKind::For {
        var: id(var),
        iter,
        filter,
        body: block(body),
    })
}
pub fn while_(cond: Expr, body: Vec<Stmt>) -> Stmt {
    st(StmtKind::While {
        cond,
        body: block(body),
    })
}
pub fn ret(e: Option<Expr>) -> Stmt {
    st(StmtKind::Return(e))
}
pub fn stmt_raw(r: RawBlock) -> Stmt {
    st(StmtKind::Raw(r))
}
pub fn stmt_decl(g: GenericDecl) -> Stmt {
    st(StmtKind::Decl(g))
}
pub fn stmt_comptime(stmts: Vec<Stmt>) -> Stmt {
    st(StmtKind::Comptime(block(stmts)))
}
pub fn stmt_if_group(cond: Expr, stmts: Vec<Stmt>) -> Stmt {
    st(StmtKind::CondGroup(CondGroup {
        cond,
        contents: stmts,
        span: sp(),
    }))
}

// ---- attributes -----------------------------------------------------------

pub fn attr(name: &str, args: Vec<Arg>) -> Attribute {
    Attribute {
        name: id(name),
        args,
        span: sp(),
    }
}

// ---- generic declarations -------------------------------------------------

pub fn nm(name: &str) -> Option<DeclName> {
    Some(DeclName::Ident(id(name)))
}
pub fn nms(text: &str) -> Option<DeclName> {
    Some(DeclName::Str(strlit(text)))
}
pub fn nmi(parts: Vec<Part>) -> Option<DeclName> {
    Some(DeclName::Str(istrlit(parts)))
}
/// `for Country BEL` → `for_ty("Country", Some(p("BEL")))`; `for BEL` → `for_ty("BEL", None)`.
pub fn for_ty(path: &str, target: Option<Expr>) -> Option<ForClause> {
    Some(ForClause {
        path: path.split('.').map(id).collect(),
        target,
        span: sp(),
    })
}
pub fn clause(name: &str, value: Expr) -> Clause {
    Clause {
        name: id(name),
        value,
        span: sp(),
    }
}
pub fn gdecl(
    keyword: &str,
    name: Option<DeclName>,
    for_clause: Option<ForClause>,
    clauses: Vec<Clause>,
    body: Option<Vec<BodyEntry>>,
) -> GenericDecl {
    GenericDecl {
        keyword: id(keyword),
        name,
        for_clause,
        clauses,
        body,
        span: sp(),
    }
}

fn be(kind: BodyEntryKind) -> BodyEntry {
    BodyEntry {
        attrs: vec![],
        kind,
        span: sp(),
    }
}
pub fn with_entry_attrs(mut e: BodyEntry, attrs: Vec<Attribute>) -> BodyEntry {
    e.attrs = attrs;
    e
}
pub fn fld(key: &str, value: Expr) -> BodyEntry {
    be(BodyEntryKind::Field {
        key: id(key),
        value,
    })
}
pub fn coc(name: &str, args: Vec<Arg>) -> BodyEntry {
    be(BodyEntryKind::ClauseOrCall {
        name: id(name),
        args,
    })
}
pub fn blk(name: &str, stmts: Vec<Stmt>) -> BodyEntry {
    be(BodyEntryKind::Block {
        name: id(name),
        stmts,
    })
}
pub fn nested(g: GenericDecl) -> BodyEntry {
    be(BodyEntryKind::Nested(g))
}
pub fn entry_stmt(s: Stmt) -> BodyEntry {
    be(BodyEntryKind::Stmt(s))
}
pub fn entry_comptime(stmts: Vec<Stmt>) -> BodyEntry {
    be(BodyEntryKind::Comptime(block(stmts)))
}
pub fn entry_if(cond: Expr, entries: Vec<BodyEntry>) -> BodyEntry {
    be(BodyEntryKind::CondGroup(CondGroup {
        cond,
        contents: entries,
        span: sp(),
    }))
}

/// `option "text" { stmts }` as the parser produces it (statements as `Stmt` entries).
pub fn option(text: &str, stmts: Vec<Stmt>) -> BodyEntry {
    nested(gdecl(
        "option",
        nms(text),
        None,
        vec![],
        Some(stmts.into_iter().map(entry_stmt).collect()),
    ))
}

/// `event Name for Country BEL { title, desc, entries… }`.
pub fn event(name: &str, extra: Vec<BodyEntry>) -> GenericDecl {
    let mut body = vec![fld("title", s("T")), fld("desc", s("D"))];
    body.extend(extra);
    gdecl(
        "event",
        nm(name),
        for_ty("Country", Some(p("BEL"))),
        vec![],
        Some(body),
    )
}

/// `focus Name clauses { name = "Name" reward { stmts } }`.
pub fn focus(name: &str, clauses: Vec<Clause>, reward: Vec<Stmt>) -> GenericDecl {
    gdecl(
        "focus",
        nm(name),
        None,
        clauses,
        Some(vec![fld("name", s(name)), blk("reward", reward)]),
    )
}

pub fn focus_tree(name: &str, target: &str, entries: Vec<BodyEntry>) -> GenericDecl {
    gdecl("focusTree", nm(name), for_ty(target, None), vec![], Some(entries))
}

// ---- types, params, items -------------------------------------------------

pub fn ty(name: &str) -> TypeExpr {
    TypeExpr {
        name: name.split('.').map(id).collect(),
        args: vec![],
        span: sp(),
    }
}
pub fn ty_list(elem: TypeExpr) -> TypeExpr {
    TypeExpr {
        name: vec![id("List")],
        args: vec![elem],
        span: sp(),
    }
}
pub fn param(name: &str, t: TypeExpr, default: Option<Expr>) -> Param {
    Param {
        name: id(name),
        ty: t,
        default,
    }
}

pub fn item(kind: ItemKind) -> Item {
    Item {
        attrs: vec![],
        public: false,
        kind,
        span: sp(),
    }
}
pub fn pub_item(mut i: Item) -> Item {
    i.public = true;
    i
}
pub fn with_item_attrs(mut i: Item, attrs: Vec<Attribute>) -> Item {
    i.attrs = attrs;
    i
}
pub fn decl_item(g: GenericDecl) -> Item {
    item(ItemKind::Declaration(g))
}
pub fn fn_decl(
    kind: FnKind,
    name: &str,
    params: Vec<Param>,
    ret: Option<TypeExpr>,
    stmts: Vec<Stmt>,
) -> FunctionDecl {
    FunctionDecl {
        kind,
        name: id(name),
        params,
        ret,
        body: block(stmts),
    }
}
pub fn fn_item(
    kind: FnKind,
    name: &str,
    params: Vec<Param>,
    ret: Option<TypeExpr>,
    stmts: Vec<Stmt>,
) -> Item {
    item(ItemKind::Function(fn_decl(kind, name, params, ret, stmts)))
}
pub fn effect_fn(name: &str, params: Vec<Param>, stmts: Vec<Stmt>) -> Item {
    fn_item(FnKind::Effect, name, params, None, stmts)
}
pub fn trigger_fn(name: &str, params: Vec<Param>, stmts: Vec<Stmt>) -> Item {
    fn_item(FnKind::Trigger, name, params, Some(ty("Bool")), stmts)
}
pub fn comptime_fn(name: &str, params: Vec<Param>, ret: TypeExpr, stmts: Vec<Stmt>) -> Item {
    fn_item(FnKind::Comptime, name, params, Some(ret), stmts)
}
pub fn const_item(name: &str, t: Option<TypeExpr>, value: Expr) -> Item {
    item(ItemKind::Const(ConstDecl {
        name: id(name),
        ty: t,
        value,
    }))
}
pub fn import(path: &str, names: Option<Vec<&str>>) -> Item {
    item(ItemKind::Import(Import {
        path: path.split('.').map(id).collect(),
        names: names.map(|n| n.into_iter().map(id).collect()),
    }))
}
pub fn static_assert(cond: Expr, msg: Option<&str>) -> Item {
    item(ItemKind::StaticAssert(StaticAssert {
        cond,
        message: msg.map(strlit),
    }))
}
pub fn comptime_item(stmts: Vec<Stmt>) -> Item {
    item(ItemKind::Comptime(block(stmts)))
}
pub fn raw_item(text: &str, interps: Vec<(u32, Expr)>) -> Item {
    item(ItemKind::Raw(raw(text, interps)))
}
pub fn if_items(cond: Expr, items: Vec<Item>) -> Item {
    item(ItemKind::CondGroup(CondGroup {
        cond,
        contents: items,
        span: sp(),
    }))
}
pub fn extern_item(kind: &str, name: &str, game: Option<&str>, t: Option<TypeExpr>) -> Item {
    item(ItemKind::Extern(ExternDecl {
        kind: id(kind),
        name: id(name),
        game_name: game.map(strlit),
        ty: t,
    }))
}
pub enum Ext {
    Var(&'static str, TypeExpr, Option<Expr>),
    Fn(FunctionDecl),
}
pub fn extend_item(t: &str, entries: Vec<Ext>) -> Item {
    item(ItemKind::Extend(ExtendDecl {
        ty: ty(t),
        entries: entries
            .into_iter()
            .map(|e| match e {
                Ext::Var(n, t, d) => ExtendEntry::Var {
                    attrs: vec![],
                    name: id(n),
                    ty: t,
                    default: d,
                    span: sp(),
                },
                Ext::Fn(decl) => ExtendEntry::Function {
                    attrs: vec![],
                    decl,
                    span: sp(),
                },
            })
            .collect(),
    }))
}
pub enum CE {
    Fn(FunctionDecl),
    Const(&'static str, Expr),
    Entry(BodyEntry),
}
pub fn class_item(
    name: &str,
    params: Vec<Param>,
    base: Option<(&str, Vec<Arg>)>,
    entries: Vec<CE>,
) -> Item {
    item(ItemKind::Class(ClassDecl {
        name: id(name),
        params,
        base: base.map(|(n, args)| ClassBase {
            name: id(n),
            args,
            span: sp(),
        }),
        entries: entries
            .into_iter()
            .map(|e| match e {
                CE::Fn(decl) => ClassEntry::Function {
                    attrs: vec![],
                    decl,
                    span: sp(),
                },
                CE::Const(n, v) => ClassEntry::Const {
                    attrs: vec![],
                    decl: ConstDecl {
                        name: id(n),
                        ty: None,
                        value: v,
                    },
                    span: sp(),
                },
                CE::Entry(b) => ClassEntry::Body(b),
            })
            .collect(),
    }))
}
pub fn file(items: Vec<Item>) -> SourceFile {
    SourceFile { items, span: sp() }
}

// ---- construct schemas ----------------------------------------------------

fn se(kind: SchemaEntryKind) -> SchemaEntry {
    SchemaEntry { kind, span: sp() }
}
pub fn construct(keyword: &str, for_kind: Option<ConstructFor>, entries: Vec<SchemaEntry>) -> ConstructDecl {
    ConstructDecl {
        keyword: id(keyword),
        for_kind,
        entries,
    }
}
pub fn sname(n: SchemaName) -> SchemaEntry {
    se(SchemaEntryKind::Name(n))
}
pub fn sdefines(kind: &str) -> SchemaEntry {
    se(SchemaEntryKind::Defines(id(kind)))
}
pub fn sfield(name: &str, t: TypeExpr, default: Option<Expr>) -> SchemaEntry {
    se(SchemaEntryKind::Field {
        name: id(name),
        ty: t,
        default,
    })
}
pub fn sclause_trigger(name: &str) -> SchemaEntry {
    se(SchemaEntryKind::Clause {
        name: id(name),
        kind: ClauseSchemaKind::Trigger,
    })
}
pub fn sclause_refs(name: &str, kind: &str) -> SchemaEntry {
    se(SchemaEntryKind::Clause {
        name: id(name),
        kind: ClauseSchemaKind::Refs(ty(kind)),
    })
}
pub fn sblock(name: &str, ctx: Context, scope: Option<TypeExpr>) -> SchemaEntry {
    se(SchemaEntryKind::Block {
        name: id(name),
        ctx,
        scope,
    })
}
pub fn sbody(ctx: BodyContext) -> SchemaEntry {
    se(SchemaEntryKind::Body(ctx))
}
pub fn schild(keyword: &str, count: Option<ChildCount>) -> SchemaEntry {
    se(SchemaEntryKind::Child {
        keyword: id(keyword),
        count,
    })
}
pub fn slayout() -> SchemaEntry {
    se(SchemaEntryKind::Layout)
}
pub fn shook(name: &str) -> SchemaEntry {
    se(SchemaEntryKind::Lower(LowerWith::Hook(strlit(name))))
}
