//! Type names, pack parameter types and arithmetic typing (contract 1 §5).

use crate::checker::Checker;
use crate::codes;
use crate::items::{Def, ModId};
use crate::value::{Value, is_numeric, thousandths, unit_of};
use march_gamepack::data::{ParamDef, ParamType, ParamUnit, PropertyDef, Sugar};
use march_ir::types::{Type, UnitKind};
use march_syntax::ast::{BinaryOp, TypeExpr};

pub(crate) fn unit(u: Option<ParamUnit>) -> UnitKind {
    match u {
        Some(ParamUnit::Percent) => UnitKind::Percent,
        Some(ParamUnit::Days) => UnitKind::Days,
        None => UnitKind::None,
    }
}

/// MARCH type of a pack parameter type; `None` for `raw` (anything goes).
pub(crate) fn param_type(ty: &ParamType, u: Option<ParamUnit>) -> Option<Type> {
    let u = unit(u);
    Some(match ty {
        ParamType::Int => Type::Int(u),
        ParamType::Fixed => Type::Fixed(u),
        ParamType::Bool => Type::Bool,
        ParamType::Ident => Type::Ident,
        ParamType::String => Type::String,
        ParamType::Scope(s) => Type::Scope(s.clone()),
        ParamType::Enum(e) => Type::Enum(e.clone()),
        ParamType::Ref(k) => Type::Ref(k.clone()),
        ParamType::Raw => return None,
    })
}

pub(crate) fn param_def_type(p: &ParamDef) -> Option<Type> {
    param_type(&p.ty, p.unit)
}

/// Result type of `l op r` for `+ - * /`, or the error code.
pub(crate) fn arith_type(op: BinaryOp, l: &Type, r: &Type) -> Result<Type, &'static str> {
    use UnitKind::*;
    if op == BinaryOp::Add {
        match (l, r) {
            (Type::String, Type::String) => return Ok(Type::String),
            (Type::Class(a), Type::Class(b)) if a == crate::lowering::LOWERED_TYPE && a == b => {
                return Ok(l.clone());
            }
            (Type::List(a), Type::List(b)) if a.is_assignable_to(b) || b.is_assignable_to(a) => {
                return Ok(l.clone());
            }
            _ => {}
        }
    }
    if !is_numeric(l) || !is_numeric(r) {
        return Err(codes::TYPE_MISMATCH);
    }
    let both_int = matches!((l, r), (Type::Int(_), Type::Int(_)));
    let (ul, ur) = (unit_of(l), unit_of(r));
    let u = match op {
        BinaryOp::Add | BinaryOp::Sub => {
            if ul != ur {
                return Err(codes::UNIT_MISMATCH);
            }
            ul
        }
        BinaryOp::Mul => match (ul, ur) {
            (None, x) | (x, None) => x,
            // `5% * 5%` (contract 1 §5.2): the unit of a product of
            // percentages is not a percentage.
            _ => return Err(codes::UNIT_MISMATCH),
        },
        BinaryOp::Div => match (ul, ur) {
            (x, None) => x,
            (a, b) if a == b => None,
            _ => return Err(codes::UNIT_MISMATCH),
        },
        _ => return Err(codes::TYPE_MISMATCH),
    };
    match (u, both_int) {
        (Days, false) => Err(codes::UNIT_MISMATCH),
        (Percent, _) => Ok(Type::Fixed(Percent)),
        (u, true) => Ok(Type::Int(u)),
        (u, false) => Ok(Type::Fixed(u)),
    }
}

/// Longest compile-time string (bytes) and list.
pub(crate) const MAX_STRING: usize = 1 << 20;
pub(crate) const MAX_LIST: usize = 1_000_000;

/// Folds `l op r` for compile-time numbers/strings/lists.
pub(crate) fn fold_arith(op: BinaryOp, l: &Value, r: &Value, ty: &Type) -> Result<Value, String> {
    match (l, r) {
        (Value::Str(a), Value::Str(b)) => {
            if a.len() + b.len() > MAX_STRING {
                return Err(format!(
                    "string too long (more than {} KiB) at compile time",
                    MAX_STRING / 1024
                ));
            }
            return Ok(Value::Str(format!("{a}{b}")));
        }
        (Value::Lowered(a), Value::Lowered(b)) => {
            let mut out = (**a).clone();
            out.files.extend(b.files.iter().cloned());
            out.loc.extend(b.loc.iter().cloned());
            return Ok(Value::Lowered(std::rc::Rc::new(out)));
        }
        (Value::List(a), Value::List(b)) => {
            if a.len() + b.len() > MAX_LIST {
                return Err(format!(
                    "list too long (more than {MAX_LIST} values) at compile time"
                ));
            }
            let mut v = a.clone();
            v.extend(b.iter().cloned());
            return Ok(Value::List(v));
        }
        _ => {}
    }
    let overflow = || "number too large".to_string();
    if let (Value::Int(a), Value::Int(b), Type::Int(_)) = (l, r, ty) {
        return match op {
            BinaryOp::Add => a.checked_add(*b).map(Value::Int).ok_or_else(overflow),
            BinaryOp::Sub => a.checked_sub(*b).map(Value::Int).ok_or_else(overflow),
            BinaryOp::Mul => a.checked_mul(*b).map(Value::Int).ok_or_else(overflow),
            BinaryOp::Div if *b == 0 => Err("division by zero".into()),
            BinaryOp::Div => a.checked_div(*b).map(Value::Int).ok_or_else(overflow),
            _ => Err("not an arithmetic operator".into()),
        };
    }
    let (Some(a), Some(b)) = (thousandths(l), thousandths(r)) else {
        return Err("not a number".into());
    };
    let v = match op {
        BinaryOp::Add => a + b,
        BinaryOp::Sub => a - b,
        BinaryOp::Mul => a * b / 1000,
        BinaryOp::Div if b == 0 => return Err("division by zero".into()),
        BinaryOp::Div => a * 1000 / b,
        _ => return Err("not an arithmetic operator".into()),
    };
    let v = i64::try_from(v).map_err(|_| overflow())?;
    Ok(match ty {
        Type::Int(_) => Value::Int(v / 1000),
        _ => Value::Fixed(v),
    })
}

impl<'a> Checker<'a> {
    pub fn is_scope_type(&self, name: &str) -> bool {
        self.data.scopes.iter().any(|s| s.name == name)
    }

    /// A scope type whose objects are values only (`ScopeDef::reference_only`).
    pub fn is_reference_only(&self, name: Option<&str>) -> bool {
        name.is_some_and(|n| {
            self.data
                .scopes
                .iter()
                .any(|s| s.name == n && s.reference_only)
        })
    }

    /// E0301 for using a value-only object (a Province) as a scope.
    pub fn not_a_scope(&mut self, ty: &str, span: march_diagnostics::Span) {
        self.error(
            crate::codes::WRONG_SCOPE,
            format!(
                "a {ty} is a value, not a scope the game can enter; pass it to a parameter instead"
            ),
            span,
        );
    }

    pub fn is_enum_type(&self, name: &str) -> bool {
        self.data.enums.iter().any(|e| e.name == name)
    }

    /// Resolves a type without classes (schemas, pack data).
    pub fn basic_type(&self, te: &TypeExpr) -> Result<Type, String> {
        let name = te
            .name
            .iter()
            .map(|i| i.text.as_str())
            .collect::<Vec<_>>()
            .join(".");
        let arg = |i: usize| -> Result<Type, String> {
            match te.args.get(i) {
                Some(a) => self.basic_type(a),
                None => Err(format!("`{name}` needs a type argument: `{name}<T>`")),
            }
        };
        Ok(match name.as_str() {
            "Bool" => Type::Bool,
            "Int" => Type::Int(UnitKind::None),
            "Fixed" => Type::Fixed(UnitKind::None),
            "Percent" => Type::Fixed(UnitKind::Percent),
            "Days" => Type::Int(UnitKind::Days),
            "String" => Type::String,
            "Ident" => Type::Ident,
            "Date" => Type::Date,
            "List" => Type::List(Box::new(arg(0)?)),
            n if self.is_scope_type(n) => Type::Scope(n.to_owned()),
            n if self.is_enum_type(n) => Type::Enum(n.to_owned()),
            n if self.ref_kinds.contains(n) => Type::Ref(n.to_owned()),
            n => return Err(format!("unknown type `{n}`")),
        })
    }

    /// Resolves a type, including class names visible in `module`.
    pub fn resolve_type(&mut self, module: ModId, te: &TypeExpr) -> Option<Type> {
        match self.basic_type(te) {
            Ok(t) => Some(t),
            Err(msg) => {
                let n = te.name[0].text.as_str();
                if te.name.len() == 1
                    && self.modules[module].is_pack
                    && (n == crate::lowering::DECL_TYPE || n == crate::lowering::LOWERED_TYPE)
                {
                    return Some(Type::Class(n.to_owned()));
                }
                if te.name.len() == 1
                    && let Some(id) = self.lookup_item(module, &te.name[0].text)
                    && matches!(self.items[id].def, Def::Class(_))
                {
                    return Some(Type::Class(self.items[id].name.clone()));
                }
                self.error(codes::UNKNOWN_NAME, msg, te.span);
                None
            }
        }
    }

    /// A type expression that must name a scope type.
    pub fn scope_type_name(&mut self, te: &TypeExpr) -> Option<String> {
        match self.basic_type(te) {
            Ok(Type::Scope(s)) => Some(s),
            Ok(other) => {
                self.error(
                    codes::TYPE_MISMATCH,
                    format!("expected a scope type, found {other}"),
                    te.span,
                );
                None
            }
            Err(msg) => {
                self.error(codes::UNKNOWN_NAME, msg, te.span);
                None
            }
        }
    }

    /// Value type of a property (contract 2 §4.3).
    pub fn prop_type(&self, p: &PropertyDef) -> Type {
        if p.kinds.contains(&Sugar::BoolProperty) && p.kinds.len() == 1 {
            return Type::Bool;
        }
        let mut ty = p.ty.as_ref().and_then(|t| param_type(t, p.unit));
        if ty.is_none() {
            let from_call = |def: Option<&march_gamepack::data::CallDef>| {
                let def = def?;
                let param = match &p.value_param {
                    Some(vp) => def.params.iter().find(|x| &x.name == vp),
                    None => def
                        .params
                        .iter()
                        .find(|x| x.name == "value")
                        .or(def.params.first()),
                }?;
                param_def_type(param)
            };
            ty = from_call(p.effect.as_deref().and_then(|e| self.data.effect(e)))
                .or_else(|| from_call(p.trigger.as_deref().and_then(|t| self.data.trigger(t))));
        }
        let ty = ty.unwrap_or(Type::Int(UnitKind::None));
        match (ty, p.unit) {
            (Type::Int(_), Some(ParamUnit::Percent))
            | (Type::Fixed(_), Some(ParamUnit::Percent)) => Type::Fixed(UnitKind::Percent),
            (Type::Int(_), Some(ParamUnit::Days)) => Type::Int(UnitKind::Days),
            (t, _) => t,
        }
    }
}

/// MARCH type of a game value: `Int` or `Fixed` (the default), with its unit.
pub(crate) fn value_type(v: &march_gamepack::data::ValueDef) -> Type {
    match v.ty {
        Some(ParamType::Int) => Type::Int(unit(v.unit)),
        _ => Type::Fixed(unit(v.unit)),
    }
}
