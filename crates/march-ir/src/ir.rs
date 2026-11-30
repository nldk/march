//! Typed IR. Produced by the type checker, consumed by code generation and
//! lowering hooks. Names here are already game-side (`add_political_power`)
//! and generated IDs are final.

use crate::types::{Constness, Type};
use march_diagnostics::Span;
use march_pdx::{PdxOp, PdxValue};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// A value with its type, constness and source location.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Typed<T> {
    pub node: T,
    pub ty: Type,
    pub constness: Constness,
    pub span: Span,
}

/// An argument to a game effect/trigger.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum IrArg {
    Const(PdxValue),
    /// A Paradox variable reference, written `var:<name>` or as the pack requires.
    Var(String),
    /// `key = { a = 1 b = 2 }` style parameters.
    Block(Vec<(String, IrArg)>),
}

/// A scope target.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum IrScopeRef {
    This,
    Root,
    Prev,
    From,
    /// Country tag or other literal game scope (`GER`, `123` for a state).
    Literal(String),
    /// A scope stored in a variable.
    Var(String),
    /// Chained scope links: `capital`, `owner.capital`.
    Path(Vec<String>),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum IrEffect {
    /// `game_name = arg` (single arg) or `game_name = { args }`.
    Call {
        game_name: String,
        args: Vec<(String, IrArg)>,
        span: Span,
    },
    If {
        cond: IrTrigger,
        then: Vec<IrEffect>,
        els: Vec<IrEffect>,
        span: Span,
    },
    /// Run `body` in another scope.
    Scoped {
        target: IrScopeRef,
        body: Vec<IrEffect>,
        span: Span,
    },
    /// `every_owned_state = { limit = { filter } body }`.
    Iterate {
        effect_form: String,
        filter: Option<IrTrigger>,
        body: Vec<IrEffect>,
        span: Span,
    },
    SetVar {
        name: String,
        value: IrArg,
        span: Span,
    },
    /// `add_to_variable`, `subtract_from_variable`, `multiply_variable`, `divide_variable`.
    VarOp {
        op: VarOp,
        name: String,
        value: IrArg,
        span: Span,
    },
    /// Call to a generated scripted effect.
    CallScripted {
        name: String,
        span: Span,
    },
    Raw {
        text: String,
        span: Span,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum VarOp {
    Add,
    Sub,
    Mul,
    Div,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum IrTrigger {
    Call {
        game_name: String,
        args: Vec<(String, IrArg)>,
        span: Span,
    },
    Compare {
        game_name: String,
        op: PdxOp,
        value: IrArg,
        span: Span,
    },
    /// Compare a Paradox variable (e.g. an `extend` var); the game pack's
    /// variable syntax decides how it is written.
    CompareVar {
        name: String,
        op: PdxOp,
        value: IrArg,
        span: Span,
    },
    And(Vec<IrTrigger>),
    Or(Vec<IrTrigger>),
    Not(Box<IrTrigger>),
    Scoped {
        target: IrScopeRef,
        body: Box<IrTrigger>,
        span: Span,
    },
    /// `any_owned_state = { body }`.
    Any {
        trigger_form: String,
        body: Box<IrTrigger>,
        span: Span,
    },
    /// Call to a generated scripted trigger.
    CallScripted {
        name: String,
        span: Span,
    },
    Always(bool),
    Raw {
        text: String,
        span: Span,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum IrBlock {
    Effect(Vec<IrEffect>),
    Trigger(IrTrigger),
}

/// A resolved generic declaration (one construct instance).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IrDecl {
    /// Construct keyword, e.g. the pack's `focus`.
    pub construct: String,
    /// Final generated ID (`<mod_id>__Name` or `<mod_id>.<n>`).
    pub generated_id: String,
    /// The `for` target/scope, when the construct has one.
    pub for_target: Option<IrScopeRef>,
    pub for_scope: Option<String>,
    pub fields: BTreeMap<String, Typed<IrArg>>,
    /// Clauses with `refs` kind are lowered to triggers over generated IDs by the
    /// checker; the hook decides how to write them.
    pub clauses: BTreeMap<String, IrClause>,
    pub blocks: BTreeMap<String, IrBlock>,
    pub children: Vec<IrDecl>,
    /// `@layout(...)` arguments, when the construct enables layout.
    pub layout: Option<LayoutHint>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum IrClause {
    Trigger(IrTrigger),
    /// Boolean combination of generated IDs: `requires (A && (B || C))`.
    Refs(RefExpr),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum RefExpr {
    Id(String),
    And(Vec<RefExpr>),
    Or(Vec<RefExpr>),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum LayoutHint {
    Below(String),
    RightOf(String),
    LeftOf(String),
    At { x: i32, y: i32 },
}

/// One localisation entry.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IrLoc {
    pub key: String,
    pub text: String,
    pub span: Span,
}

/// Whether a generated function holds effects or a trigger.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FnKind {
    Effect,
    Trigger,
}

/// How a generated function must be emitted (contract 1 §6).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Emission {
    /// Code generation decides (small or single-use → inline, else scripted).
    Auto,
    /// `@inline`: always paste the body at each call site.
    Inline,
    /// `@scriptedEffect`: always one scripted effect/trigger.
    Scripted,
}

/// One specialisation of an `effect`/`trigger` function (or `extend`
/// method) produced by the checker. Each call site is an
/// `IrEffect::CallScripted { name }` / `IrTrigger::CallScripted { name }`;
/// code generation either replaces it by `body` (inline) or emits `body` as a
/// scripted effect/trigger named `name`. Functions nobody calls have no
/// specialisation and are therefore dropped.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GeneratedFn {
    /// Final game-side name (`<mod_id>__giveFactories`, `…_2` for further
    /// specialisations).
    pub name: String,
    /// Name in MARCH source, for messages and source maps.
    pub march_name: String,
    pub kind: FnKind,
    /// `IrBlock::Effect` for effects, `IrBlock::Trigger` for triggers.
    pub body: IrBlock,
    pub emission: Emission,
    /// Number of call sites using this specialisation.
    pub call_count: u32,
    /// Number of IR nodes in `body` (rough size for the inline decision).
    pub size: u32,
    pub span: Span,
}

/// A persistent Paradox variable declared with `extend Type { var … }`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IrVar {
    /// Generated name, `<mod_id>__<var>`.
    pub name: String,
    /// Scope type it lives on.
    pub scope: String,
    pub ty: Type,
    /// Value when never set (contract 1 §9.2).
    pub default: IrArg,
    pub span: Span,
}

/// Text of a top-level `@file("path") paradox { … }` item, interpolations
/// already substituted. Several raw files may name the same path; they are
/// appended in source order.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RawFile {
    /// Relative to the mod folder, as written in `@file`.
    pub path: String,
    pub text: String,
    pub span: Span,
}

/// One output file's content from a lowering. Several lowerings may target
/// the same path; the build tool concatenates them in source order.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OutputFile {
    /// Relative to the mod folder, forward slashes.
    pub path: String,
    pub nodes: Vec<march_pdx::PdxNode>,
}

/// What a lowering (hook or comptime fn) produces.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct LoweringOutput {
    pub files: Vec<OutputFile>,
    /// Extra localisation entries beyond those in `LoweringInput::loc`.
    pub loc: Vec<IrLoc>,
}

/// What a lowering hook receives.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LoweringInput {
    pub decl: IrDecl,
    pub loc: Vec<IrLoc>,
    pub mod_id: String,
}
