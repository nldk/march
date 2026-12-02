//! Values the checker computes: compile-time values, scope references and
//! typed expressions (`TExpr`), plus their renderings (interpolation, IDs,
//! Paradox values).

use crate::items::ItemId;
use march_diagnostics::Span;
use march_ir::ir::{IrEffect, IrScopeRef, IrTrigger};
use march_ir::types::{Type, UnitKind};
use march_pdx::{Fixed, PdxNode, PdxValue};
use std::collections::BTreeMap;
use std::rc::Rc;

/// A value known while compiling.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Value {
    Bool(bool),
    Int(i64),
    /// Thousandths (`1.5` → 1500, `5%` → 50).
    Fixed(i64),
    Str(String),
    Ident(String),
    List(Vec<Value>),
    Enum {
        ty: String,
        march: String,
        game: String,
    },
    /// A reference to a declaration (`Focus`) or an extern: its game-side id.
    Ref {
        kind: String,
        id: String,
        /// What is known about the referenced declaration, for pack data
        /// `ref_match` (contract 2 §4.2): `scope` = its `for` scope type,
        /// and each `Bool` field as `yes`/`no`. Externs: `scope` from
        /// `: Type`. Missing keys match anything.
        attrs: BTreeMap<String, String>,
    },
    Scope(ScopeVal),
    Instance(Rc<Instance>),
    /// A declaration handed to a comptime lowering function.
    Decl(Rc<DeclVal>),
    /// Output of a comptime lowering function.
    Lowered(Rc<march_ir::LoweringOutput>),
    Unit,
}

/// Where a scope reference starts.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) enum ScopeBase {
    /// The current scope at the given depth (`this` at depth d). Used at a
    /// deeper depth D it becomes `PREV` repeated D − d times.
    Current(i32),
    Root,
    From,
    /// The game's `FROM.FROM` (a `scopes by object` alias, contract 2
    /// §4.10).
    FromFrom,
    /// A game object (`BEL`, state `6`).
    Literal(String),
    /// Unknown scope of a known type (parameters during a generic check).
    Opaque,
}

/// A scope: a base plus scope links (`capital_scope`), with its scope type.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct ScopeVal {
    pub base: ScopeBase,
    pub links: Vec<String>,
    /// `None` when unknown (generic check of a free function).
    pub ty: Option<String>,
}

impl ScopeVal {
    pub fn current(depth: i32, ty: Option<String>) -> ScopeVal {
        ScopeVal {
            base: ScopeBase::Current(depth),
            links: Vec::new(),
            ty,
        }
    }

    pub fn literal(id: &str, ty: &str) -> ScopeVal {
        ScopeVal {
            base: ScopeBase::Literal(id.into()),
            links: Vec::new(),
            ty: Some(ty.into()),
        }
    }

    /// The `IrScopeRef`s to nest into, outermost first, when used at `depth`.
    /// Empty when this is the current scope.
    pub fn chain(&self, depth: i32) -> Vec<IrScopeRef> {
        let mut out = Vec::new();
        match &self.base {
            ScopeBase::Current(d) => {
                for _ in 0..(depth - d).max(0) {
                    out.push(IrScopeRef::Prev);
                }
            }
            ScopeBase::Root => out.push(IrScopeRef::Root),
            ScopeBase::From => out.push(IrScopeRef::From),
            ScopeBase::FromFrom => out.push(from_from()),
            ScopeBase::Literal(id) => out.push(IrScopeRef::Literal(id.clone())),
            ScopeBase::Opaque => {}
        }
        if !self.links.is_empty() {
            out.push(IrScopeRef::Path(self.links.clone()));
        }
        out
    }

    /// The same scope seen from inside a function body called at
    /// `call_depth` (the body starts at depth 0).
    pub fn rebase(&self, call_depth: i32) -> ScopeVal {
        let mut s = self.clone();
        if let ScopeBase::Current(d) = s.base {
            s.base = ScopeBase::Current(d - call_depth);
        }
        s
    }

    /// Paradox-generic scope keyword for a plain base (`THIS`, `ROOT`,
    /// `PREV`, `FROM`, a tag). `None` with links or deeper `PREV` chains.
    pub fn keyword(&self, depth: i32) -> Option<String> {
        if !self.links.is_empty() {
            return None;
        }
        match &self.base {
            ScopeBase::Current(d) if *d == depth => Some("THIS".into()),
            ScopeBase::Current(d) if *d == depth - 1 => Some("PREV".into()),
            ScopeBase::Root => Some("ROOT".into()),
            ScopeBase::From => Some("FROM".into()),
            ScopeBase::FromFrom => Some(FROM_FROM.into()),
            ScopeBase::Literal(id) => Some(id.clone()),
            _ => None,
        }
    }
}

/// The game's `FROM.FROM` keyword chain.
pub(crate) const FROM_FROM: &str = "FROM.FROM";

/// `FROM.FROM` as a scope target (written `FROM.FROM = { … }`).
pub(crate) fn from_from() -> IrScopeRef {
    IrScopeRef::Path(vec![FROM_FROM.into()])
}

/// A declaration as seen by a comptime lowering function.
#[derive(Debug, PartialEq)]
pub(crate) struct DeclVal {
    pub decl: march_ir::ir::IrDecl,
    pub loc: Vec<march_ir::ir::IrLoc>,
}

/// One instantiated class: per inheritance level (base first) the class item
/// and its bound parameters and constants.
#[derive(Debug, PartialEq)]
pub(crate) struct Instance {
    pub class: ItemId,
    pub name: String,
    /// Canonical text of class + arguments (specialisation keys).
    pub key: String,
    /// `<Class>`, then rendered arguments (contract 3 §5).
    pub id_parts: Vec<String>,
    pub levels: Vec<Level>,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Level {
    pub class: ItemId,
    pub bindings: Vec<(String, TExpr)>,
}

/// What an expression evaluated to.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum TKind {
    Const(Value),
    /// A runtime value held in a Paradox variable; `scope` is where it lives
    /// (`None` = current scope).
    Var {
        name: String,
        scope: Option<ScopeVal>,
    },
    /// A runtime boolean: a trigger.
    Cond(IrTrigger),
    /// A runtime property read (`stability`), index into `PackData::properties`.
    Prop {
        scope: ScopeVal,
        prop: usize,
    },
    /// A read-only game value (`armyExperience`), index into
    /// `PackData::values`.
    GameValue {
        scope: ScopeVal,
        value: usize,
    },
    /// A scope iterator (`ownedStates`), index into `PackData::iterators`.
    Iter {
        scope: ScopeVal,
        iter: usize,
    },
    /// Unknown value of a known type (generic checks). Counts as const.
    Opaque,
    /// Already reported; suppresses follow-up errors.
    Error,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct TExpr {
    pub ty: Type,
    pub kind: TKind,
    pub span: Span,
}

impl TExpr {
    pub fn constant(value: Value, ty: Type, span: Span) -> TExpr {
        TExpr {
            ty,
            kind: TKind::Const(value),
            span,
        }
    }
    pub fn error(span: Span) -> TExpr {
        TExpr {
            ty: Type::Unit,
            kind: TKind::Error,
            span,
        }
    }
    pub fn opaque(ty: Type, span: Span) -> TExpr {
        TExpr {
            ty,
            kind: TKind::Opaque,
            span,
        }
    }
    pub fn unit(span: Span) -> TExpr {
        TExpr::constant(Value::Unit, Type::Unit, span)
    }
    pub fn cond(t: IrTrigger, span: Span) -> TExpr {
        TExpr {
            ty: Type::Bool,
            kind: TKind::Cond(t),
            span,
        }
    }
    pub fn is_error(&self) -> bool {
        matches!(self.kind, TKind::Error)
    }
    pub fn is_opaque(&self) -> bool {
        matches!(self.kind, TKind::Opaque)
    }
    pub fn value(&self) -> Option<&Value> {
        match &self.kind {
            TKind::Const(v) => Some(v),
            _ => None,
        }
    }
    pub fn with_span(mut self, span: Span) -> TExpr {
        self.span = span;
        self
    }
}

/// Text of a value inside `"${…}"` or `paradox { ${…} }` (contract 1 §11).
/// `None` for values with no compile-time rendering.
pub(crate) fn render_interp(v: &Value) -> Option<String> {
    Some(match v {
        Value::Bool(b) => if *b { "yes" } else { "no" }.into(),
        Value::Int(i) => i.to_string(),
        Value::Fixed(f) => Fixed(*f).to_string(),
        Value::Str(s) | Value::Ident(s) => s.clone(),
        Value::Enum { game, .. } => game.clone(),
        Value::Ref { id, .. } => id.clone(),
        Value::Scope(sv) => match &sv.base {
            ScopeBase::Literal(id) if sv.links.is_empty() => id.clone(),
            _ => return None,
        },
        Value::Instance(i) => i.name.clone(),
        Value::Decl(d) => d.decl.generated_id.clone(),
        Value::Lowered(_) => return None,
        Value::List(_) | Value::Unit => return None,
    })
}

/// A class argument in a generated ID (contract 3 §5); `None` = skipped.
pub(crate) fn render_id_part(v: &Value) -> Option<String> {
    match v {
        Value::Scope(sv) => match &sv.base {
            ScopeBase::Literal(id) if sv.links.is_empty() => Some(id.clone()),
            _ => None,
        },
        Value::Str(s) => Some(s.clone()),
        Value::Enum { march, .. } => Some(march.clone()),
        Value::Int(i) => Some(i.to_string()),
        Value::Fixed(f) => Some(Fixed(*f).to_string()),
        _ => None,
    }
}

/// Paradox value of a compile-time value. `None` for values with no
/// script form (relative scopes with links, class instances).
pub(crate) fn to_pdx(v: &Value, depth: i32) -> Option<PdxValue> {
    Some(match v {
        Value::Bool(b) => PdxValue::Ident(if *b { "yes" } else { "no" }.into()),
        Value::Int(i) => PdxValue::Int(*i),
        Value::Fixed(f) => PdxValue::Fixed(Fixed(*f)),
        Value::Str(s) => PdxValue::Str(s.clone()),
        Value::Ident(s) => PdxValue::Ident(s.clone()),
        Value::Enum { game, .. } => PdxValue::Ident(game.clone()),
        Value::Ref { id, .. } => PdxValue::Ident(id.clone()),
        Value::Scope(sv) => PdxValue::Ident(sv.keyword(depth)?),
        Value::List(items) => PdxValue::Block(
            items
                .iter()
                .map(|i| to_pdx(i, depth).map(PdxNode::bare))
                .collect::<Option<Vec<_>>>()?,
        ),
        Value::Instance(_) | Value::Decl(_) | Value::Lowered(_) | Value::Unit => return None,
    })
}

/// Canonical text of a value for specialisation keys (no spans).
pub(crate) fn value_key(v: &Value) -> String {
    match v {
        Value::Instance(i) => format!("inst({})", i.key),
        Value::List(items) => format!(
            "[{}]",
            items.iter().map(value_key).collect::<Vec<_>>().join(",")
        ),
        other => format!("{other:?}"),
    }
}

/// Numeric value in thousandths.
pub(crate) fn thousandths(v: &Value) -> Option<i128> {
    match v {
        Value::Int(i) => Some(*i as i128 * 1000),
        Value::Fixed(f) => Some(*f as i128),
        _ => None,
    }
}

pub(crate) fn is_numeric(t: &Type) -> bool {
    matches!(t, Type::Int(_) | Type::Fixed(_))
}

pub(crate) fn unit_of(t: &Type) -> UnitKind {
    match t {
        Type::Int(u) | Type::Fixed(u) => *u,
        _ => UnitKind::None,
    }
}

/// Nests effects into the scope chain, outermost first.
pub(crate) fn wrap_effects(chain: &[IrScopeRef], body: Vec<IrEffect>, span: Span) -> Vec<IrEffect> {
    chain.iter().rev().fold(body, |body, target| {
        vec![IrEffect::Scoped {
            target: target.clone(),
            body,
            span,
        }]
    })
}

/// Nests a trigger into the scope chain, outermost first.
pub(crate) fn wrap_trigger(chain: &[IrScopeRef], body: IrTrigger, span: Span) -> IrTrigger {
    chain
        .iter()
        .rev()
        .fold(body, |body, target| IrTrigger::Scoped {
            target: target.clone(),
            body: Box::new(body),
            span,
        })
}
