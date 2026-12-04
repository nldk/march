//! Abstract syntax tree for MARCH source files.
//!
//! This is the contract between the parser (track A) and the type checker
//! (track B). Every rule of `docs/contracts/01-language-reference.md` has a
//! node here. Nodes carry no meaning from construct schemas: generic
//! declarations stay generic until the type checker resolves them.

use march_diagnostics::Span;
use serde::{Deserialize, Serialize};

/// An identifier with its source location.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ident {
    pub text: String,
    pub span: Span,
}

/// One parsed `.march` file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SourceFile {
    pub items: Vec<Item>,
    pub span: Span,
}

/// `@name` or `@name(args)`. `@if(...) { ... }` is a [`CondGroup`], not an attribute.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Attribute {
    pub name: Ident,
    pub args: Vec<Arg>,
    pub span: Span,
}

/// A call or attribute argument: positional (`name == None`) or `name: value`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Arg {
    pub name: Option<Ident>,
    pub value: Expr,
}

/// A `///` doc comment. Reserved: kept for tools, no meaning in v1.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DocComment {
    pub text: String,
    pub span: Span,
}

// ---------------------------------------------------------------------------
// Items
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Item {
    pub attrs: Vec<Attribute>,
    /// `pub` modifier.
    pub public: bool,
    pub kind: ItemKind,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ItemKind {
    Import(Import),
    Const(ConstDecl),
    Function(FunctionDecl),
    Class(ClassDecl),
    Extend(ExtendDecl),
    Construct(ConstructDecl),
    Extern(ExternDecl),
    Comptime(Block),
    StaticAssert(StaticAssert),
    Declaration(GenericDecl),
    /// Top-level raw block (requires `@file`).
    Raw(RawBlock),
    CondGroup(CondGroup<Item>),
    DocComment(DocComment),
}

/// `import a.b` or `import a.b.{x, y}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Import {
    pub path: Vec<Ident>,
    /// `Some` for the `.{x, y}` form.
    pub names: Option<Vec<Ident>>,
}

/// `const NAME [: Type] = expr`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ConstDecl {
    pub name: Ident,
    pub ty: Option<TypeExpr>,
    pub value: Expr,
}

/// `@if(cond) { ... }` — compile-time conditional group, generic over what it contains.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CondGroup<T> {
    pub cond: Expr,
    pub contents: Vec<T>,
    pub span: Span,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FnKind {
    Effect,
    Trigger,
    Comptime,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FunctionDecl {
    pub kind: FnKind,
    pub name: Ident,
    pub params: Vec<Param>,
    pub ret: Option<TypeExpr>,
    pub body: Block,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Param {
    pub name: Ident,
    pub ty: TypeExpr,
    pub default: Option<Expr>,
}

/// `class Name(params) [: Base(args)] { entries }`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ClassDecl {
    pub name: Ident,
    pub params: Vec<Param>,
    pub base: Option<ClassBase>,
    pub entries: Vec<ClassEntry>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ClassBase {
    pub name: Ident,
    pub args: Vec<Arg>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ClassEntry {
    Function {
        attrs: Vec<Attribute>,
        decl: FunctionDecl,
        span: Span,
    },
    Const {
        attrs: Vec<Attribute>,
        decl: ConstDecl,
        span: Span,
    },
    Body(BodyEntry),
}

/// `extend Type { var ...; functions }`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExtendDecl {
    pub ty: TypeExpr,
    pub entries: Vec<ExtendEntry>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ExtendEntry {
    Var {
        attrs: Vec<Attribute>,
        /// `pub var x`: public even when the `extend` is not.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        public: bool,
        name: Ident,
        ty: TypeExpr,
        default: Option<Expr>,
        span: Span,
    },
    Function {
        attrs: Vec<Attribute>,
        /// `pub effect f()`: public even when the `extend` is not.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        public: bool,
        decl: FunctionDecl,
        span: Span,
    },
}

/// `extern kind Name [= "game.name"] [: Type]`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExternDecl {
    pub kind: Ident,
    pub name: Ident,
    pub game_name: Option<StrLit>,
    pub ty: Option<TypeExpr>,
}

/// `static assert(cond [, "message"])`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StaticAssert {
    pub cond: Expr,
    pub message: Option<StrLit>,
}

// ---------------------------------------------------------------------------
// Construct schemas (game packs only)
// ---------------------------------------------------------------------------

/// `construct keyword [for scope|Type] { schema entries }`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ConstructDecl {
    pub keyword: Ident,
    pub for_kind: Option<ConstructFor>,
    pub entries: Vec<SchemaEntry>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ConstructFor {
    /// `for scope`: the declaration chooses the scope type.
    AnyScope,
    /// `for Type`: the target must have this type.
    Type(TypeExpr),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum SchemaName {
    IdNumeric,
    IdPrefixed,
    /// `name ident`: a plain identifier, used as written (no prefix, no
    /// event number). With `adds object T numbered` the generated ID is the
    /// object's number.
    Ident,
    Text,
    /// `name text optional`: display text that may be left out
    /// (`division "1e" { }` or `division { }`).
    TextOptional,
    None,
    /// `name object T`: the name is a value of the enum `T` (a game
    /// object, `political_actions`), used as the generated ID.
    Object(Ident),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Context {
    Effect,
    Trigger,
    /// Schema blocks only (`block modifiers: modifier`): `name = value`
    /// modifier entries checked against the pack's `[[modifier]]` data.
    Modifier,
    /// Schema blocks only (`block buildings: map Building -> Int`):
    /// `key = value` entries (also `+=` / `-=`), keys of the first type,
    /// values of the second.
    Map(TypeExpr, TypeExpr),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum BodyContext {
    Effect,
    Trigger,
    Decls,
    None,
    /// `body: patch`: changes to a game file (contract 1 §8.4): `f = v`
    /// replaces, `f += [..]` / `f -= [..]` add or remove list items; no
    /// field is required and none gets its default.
    Patch,
    /// `body: map K -> V`: the body is `key = value` entries.
    Map(TypeExpr, TypeExpr),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ChildCount {
    One,
    Many,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ClauseSchemaKind {
    Trigger,
    Refs(TypeExpr),
    /// `refs any T`: references joined with `||` only.
    RefsAny(TypeExpr),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum LowerWith {
    Comptime(Vec<Ident>),
    Hook(StrLit),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SchemaEntry {
    pub kind: SchemaEntryKind,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum SchemaEntryKind {
    Name(SchemaName),
    Defines(Ident),
    Field {
        name: Ident,
        ty: TypeExpr,
        default: Option<Expr>,
    },
    /// `section at: Date`: a nested `at 1939.1.1 { … }` that takes the
    /// same entries as this construct (contract 1 §8.4).
    Section {
        keyword: Ident,
        ty: TypeExpr,
    },
    Clause {
        name: Ident,
        kind: ClauseSchemaKind,
        /// `clause allowed: trigger in Country`: the scope the condition
        /// is checked in; `None` → the construct's scope.
        scope: Option<TypeExpr>,
    },
    Block {
        name: Ident,
        ctx: Context,
        scope: Option<TypeExpr>,
    },
    Body(BodyContext),
    Child {
        keyword: Ident,
        count: Option<ChildCount>,
    },
    Layout,
    Lower(LowerWith),
    /// `from target`: the value of field `target` (an enum value named like
    /// a scope type) is the scope type of `from` in the declaration.
    From(Ident),
    /// `form extend`: the schema of `extend <keyword> <game object> { … }`
    /// (contract 2 §8).
    FormExtend,
    /// `scopes by object`: the body of a `name object T` declaration is
    /// typed with the scopes the game pack's data gives the named object
    /// (`this`, `root`, `from` and named aliases).
    ScopesByObject,
    /// `adds object T numbered`: each declaration becomes a game object of
    /// kind `T`, numbered after the game's own (contract 2 §5).
    AddsObject {
        kind: Ident,
        numbered: bool,
    },
}

// ---------------------------------------------------------------------------
// Generic declarations
// ---------------------------------------------------------------------------

/// `keyword [name] [for ...] clauses* [{ body }]`. The keyword is resolved
/// against construct schemas by the type checker.
/// Attributes live on the enclosing [`Item`], [`BodyEntry`] or [`Stmt`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GenericDecl {
    /// `pub` written on a nested declaration (`pub focus X` inside a tree).
    /// Top-level declarations carry it on their [`Item`].
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub public: bool,
    /// `extend keyword <game object> { … }` (contract 1 §9.2): a change to
    /// an object of the game, through the keyword's `form extend` schema.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub extend: bool,
    pub keyword: Ident,
    pub name: Option<DeclName>,
    pub for_clause: Option<ForClause>,
    /// Header clauses written before `{`.
    pub clauses: Vec<Clause>,
    /// `None` when the declaration has no `{ }` body.
    pub body: Option<Vec<BodyEntry>>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum DeclName {
    Ident(Ident),
    Str(StrLit),
    /// A value naming a game object or a date: `setup State(6)`,
    /// `provinceBuildings Province(6446)` (a PascalCase name directly
    /// followed by `(`), `at 1939.1.1` (contract 1 §8.1).
    Object(Expr),
}

impl DeclName {
    pub fn span(&self) -> Span {
        match self {
            DeclName::Ident(i) => i.span,
            DeclName::Str(s) => s.span,
            DeclName::Object(e) => e.span,
        }
    }
}

/// `for path [target]`. Whether a single path is a type or a target is decided
/// by the type checker (contract 1 §8.2).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ForClause {
    pub path: Vec<Ident>,
    pub target: Option<Expr>,
    pub span: Span,
}

/// `name(expr)` in a declaration header.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Clause {
    pub name: Ident,
    pub value: Expr,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BodyEntry {
    pub attrs: Vec<Attribute>,
    pub kind: BodyEntryKind,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum BodyEntryKind {
    /// `key = value`
    Field {
        key: Ident,
        value: Expr,
    },
    /// `name(args)` — clause or call, resolved by schema (contract 1 §8.3).
    ClauseOrCall {
        name: Ident,
        args: Vec<Arg>,
    },
    /// `name { stmts }`
    Block {
        name: Ident,
        stmts: Vec<Stmt>,
    },
    Nested(GenericDecl),
    Comptime(Block),
    CondGroup(CondGroup<BodyEntry>),
    Stmt(Stmt),
}

// ---------------------------------------------------------------------------
// Statements
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Block {
    pub stmts: Vec<Stmt>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Stmt {
    pub attrs: Vec<Attribute>,
    pub kind: StmtKind,
    pub span: Span,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AssignOp {
    Assign,
    AddAssign,
    SubAssign,
    MulAssign,
    DivAssign,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum StmtKind {
    Let {
        name: Ident,
        ty: Option<TypeExpr>,
        value: Expr,
    },
    Var {
        name: Ident,
        ty: Option<TypeExpr>,
        value: Expr,
    },
    Assign {
        target: Expr,
        op: AssignOp,
        value: Expr,
    },
    Expr(Expr),
    If {
        branches: Vec<(Expr, Block)>,
        els: Option<Block>,
    },
    For {
        var: Ident,
        iter: Expr,
        filter: Option<Expr>,
        body: Block,
    },
    While {
        cond: Expr,
        body: Block,
    },
    Return(Option<Expr>),
    Raw(RawBlock),
    Decl(GenericDecl),
    Comptime(Block),
    CondGroup(CondGroup<Stmt>),
}

// ---------------------------------------------------------------------------
// Expressions and types
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Expr {
    pub kind: ExprKind,
    pub span: Span,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DurationUnit {
    Days,
    Weeks,
    Months,
    Years,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum UnaryOp {
    Not,
    Neg,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BinaryOp {
    Or,
    And,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    Add,
    Sub,
    Mul,
    Div,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ExprKind {
    Int(i64),
    /// Decimal literal in thousandths (`1.5` → 1500).
    Decimal(i64),
    /// Percent literal in thousandths of the fraction (`5%` → 50, i.e. 0.050).
    Percent(i64),
    Bool(bool),
    Str(StrLit),
    /// A game date, `1936.1.1` (contract 1 §2.4), as written.
    Date {
        year: u32,
        month: u32,
        day: u32,
    },
    Duration {
        amount: Box<Expr>,
        unit: DurationUnit,
    },
    /// `a.b.c` where every segment is a plain identifier.
    Path(Vec<Ident>),
    Field {
        base: Box<Expr>,
        field: Ident,
    },
    Call {
        callee: Box<Expr>,
        args: Vec<Arg>,
    },
    Index {
        base: Box<Expr>,
        index: Box<Expr>,
    },
    Unary {
        op: UnaryOp,
        operand: Box<Expr>,
    },
    Binary {
        op: BinaryOp,
        lhs: Box<Expr>,
        rhs: Box<Expr>,
    },
    List(Vec<Expr>),
    This,
    Raw(RawBlock),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StrLit {
    pub parts: Vec<StrPart>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum StrPart {
    /// Literal text with escapes already resolved.
    Text(String),
    /// `${expr}`
    Interp(Expr),
}

/// `paradox { ... }`. `text` is the raw content between the braces with each
/// `${...}` replaced by nothing; `interpolations` gives the byte offset in
/// `text` where each interpolated expression's value is inserted.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RawBlock {
    pub text: String,
    pub interpolations: Vec<(u32, Expr)>,
    pub span: Span,
}

/// A type as written: `Int`, `State`, `List<Focus>`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TypeExpr {
    pub name: Vec<Ident>,
    pub args: Vec<TypeExpr>,
    pub span: Span,
}
