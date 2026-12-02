//! Types as the checker sees them.

use serde::{Deserialize, Serialize};
use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum UnitKind {
    None,
    /// `Fixed(Percent)` is the `Percent` type.
    Percent,
    /// `Int(Days)` is the `Days` type.
    Days,
}

/// Whether a value is known while compiling or only in the game.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Constness {
    Const,
    Runtime,
}

impl Constness {
    /// Combining two values: runtime if either is runtime.
    pub fn and(self, other: Constness) -> Constness {
        if self == Constness::Const && other == Constness::Const {
            Constness::Const
        } else {
            Constness::Runtime
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Type {
    Bool,
    Int(UnitKind),
    Fixed(UnitKind),
    String,
    Ident,
    /// A game date, `1936.1.1` (written as it is).
    Date,
    /// Game pack scope type, e.g. `Country`.
    Scope(String),
    /// Game pack enum, e.g. `Ideology`.
    Enum(String),
    /// Reference kind from a construct's `defines` or `extern`, e.g. `Focus`.
    Ref(String),
    List(Box<Type>),
    Class(String),
    /// No value (effects).
    Unit,
}

impl Type {
    /// `Int(u)` → `Fixed(u)` is allowed; units must match exactly.
    pub fn is_assignable_to(&self, target: &Type) -> bool {
        match (self, target) {
            (Type::Int(a), Type::Fixed(b)) => a == b,
            (Type::List(a), Type::List(b)) => a.is_assignable_to(b),
            (a, b) => a == b,
        }
    }
}

impl fmt::Display for Type {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Type::Bool => f.write_str("Bool"),
            Type::Int(UnitKind::Days) => f.write_str("Days"),
            Type::Int(_) => f.write_str("Int"),
            Type::Fixed(UnitKind::Percent) => f.write_str("Percent"),
            Type::Fixed(_) => f.write_str("Fixed"),
            Type::String => f.write_str("String"),
            Type::Ident => f.write_str("Ident"),
            Type::Date => f.write_str("Date"),
            Type::Scope(n) | Type::Enum(n) | Type::Ref(n) | Type::Class(n) => f.write_str(n),
            Type::List(t) => write!(f, "List<{t}>"),
            Type::Unit => f.write_str("()"),
        }
    }
}
