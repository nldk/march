//! Typed value inputs: what kind of input a field / parameter gets, and
//! converting between MARCH literal text and editor values.

use super::text::{quote, unquote};
use march_gamepack::data::{PackData, ParamDef, ParamType, ParamUnit, PropertyDef};
use march_ir::types::{Type, UnitKind};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unit {
    None,
    Percent,
    Days,
}

/// The input a value gets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ValueKind {
    Int(Unit),
    Fixed(Unit),
    Bool,
    /// A string literal (shown unquoted).
    Text,
    /// An identifier (GFX names, keys).
    Ident,
    /// A scope object (`BEL`, `State(6)`); the map button is reserved.
    Scope(String),
    Enum(String),
    /// A reference of a kind (`Focus`, `Event`, `Flag`).
    Ref(String),
    /// `[a, b]`: a list of values of one kind (trait lists).
    List(Box<ValueKind>),
    /// Free MARCH expression.
    Raw,
}

impl ValueKind {
    pub fn unit(&self) -> Unit {
        match self {
            ValueKind::Int(u) | ValueKind::Fixed(u) => *u,
            _ => Unit::None,
        }
    }
    pub fn is_number(&self) -> bool {
        matches!(self, ValueKind::Int(_) | ValueKind::Fixed(_))
    }
}

fn unit_of(u: Option<ParamUnit>) -> Unit {
    match u {
        Some(ParamUnit::Percent) => Unit::Percent,
        Some(ParamUnit::Days) => Unit::Days,
        None => Unit::None,
    }
}

pub fn kind_of_param_type(ty: &ParamType, unit: Option<ParamUnit>) -> ValueKind {
    match ty {
        ParamType::Int => ValueKind::Int(unit_of(unit)),
        ParamType::Fixed => ValueKind::Fixed(unit_of(unit)),
        ParamType::Bool => ValueKind::Bool,
        ParamType::Ident => ValueKind::Ident,
        ParamType::String => ValueKind::Text,
        ParamType::Scope(s) => ValueKind::Scope(s.clone()),
        ParamType::Enum(e) => ValueKind::Enum(e.clone()),
        ParamType::Ref(r) => ValueKind::Ref(r.clone()),
        ParamType::Raw => ValueKind::Raw,
    }
}

pub fn kind_of_param(p: &ParamDef) -> ValueKind {
    kind_of_param_type(&p.ty, p.unit)
}

/// The value kind of a property's right-hand side.
pub fn kind_of_property(p: &PropertyDef, data: &PackData) -> ValueKind {
    if let Some(ty) = &p.ty {
        return kind_of_param_type(ty, p.unit);
    }
    // Typed by its effect's value parameter, else a number.
    let from_effect = p
        .effect
        .as_ref()
        .and_then(|e| data.effect(e))
        .and_then(|e| {
            let name = p.value_param.as_deref().unwrap_or("value");
            e.params.iter().find(|x| x.name == name)
        });
    match from_effect {
        Some(param) => {
            let mut k = kind_of_param(param);
            if p.unit.is_some() {
                k = match k {
                    ValueKind::Int(_) => ValueKind::Int(unit_of(p.unit)),
                    ValueKind::Fixed(_) | ValueKind::Raw => ValueKind::Fixed(unit_of(p.unit)),
                    k => k,
                };
            }
            k
        }
        None => ValueKind::Fixed(unit_of(p.unit)),
    }
}

/// The value kind of a modifier's value.
pub fn kind_of_modifier(m: &march_gamepack::data::ModifierDef) -> ValueKind {
    kind_of_param_type(m.ty.as_ref().unwrap_or(&ParamType::Fixed), m.unit)
}

/// The value kind of a construct field type.
pub fn kind_of_type(t: &Type) -> ValueKind {
    let unit = |u: &UnitKind| match u {
        UnitKind::None => Unit::None,
        UnitKind::Percent => Unit::Percent,
        UnitKind::Days => Unit::Days,
    };
    match t {
        Type::Bool => ValueKind::Bool,
        Type::Int(u) => ValueKind::Int(unit(u)),
        Type::Fixed(u) => ValueKind::Fixed(unit(u)),
        Type::String => ValueKind::Text,
        Type::Ident => ValueKind::Ident,
        Type::Scope(s) => ValueKind::Scope(s.clone()),
        Type::Enum(e) => ValueKind::Enum(e.clone()),
        Type::Ref(r) => ValueKind::Ref(r.clone()),
        Type::List(t) => ValueKind::List(Box::new(kind_of_type(t))),
        _ => ValueKind::Raw,
    }
}

/// The number a literal stands for, in the unit shown to the user:
/// `5%` → 5, `30 days` → 30, `2 weeks` → 14, `-1.5` → -1.5.
pub fn number_of(text: &str) -> Option<f64> {
    let t = text.trim();
    let (neg, t) = match t.strip_prefix('-') {
        Some(r) => (true, r.trim_start()),
        None => (false, t),
    };
    let mut parts = t.split_whitespace();
    let num = parts.next()?;
    let word = parts.next();
    if parts.next().is_some() {
        return None;
    }
    let (num, percent) = match num.strip_suffix('%') {
        Some(n) => (n, true),
        None => (num, false),
    };
    let v: f64 = num.replace('_', "").parse().ok()?;
    let factor = match word {
        None => 1.0,
        Some("day" | "days") => 1.0,
        Some("week" | "weeks") => 7.0,
        Some("month" | "months") => 30.0,
        Some("year" | "years") => 365.0,
        Some(_) => return None,
    };
    if percent && word.is_some() {
        return None;
    }
    Some(if neg { -v * factor } else { v * factor })
}

fn trim_number(v: f64, decimals: usize) -> String {
    let s = format!("{v:.decimals$}");
    if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.').to_owned()
    } else {
        s
    }
}

/// MARCH literal for a number in a value kind (`5` percent → `5%`).
pub fn number_text(v: f64, kind: &ValueKind) -> String {
    match kind {
        ValueKind::Int(Unit::Days) | ValueKind::Fixed(Unit::Days) => {
            format!("{} days", v.round() as i64)
        }
        ValueKind::Int(Unit::Percent) | ValueKind::Fixed(Unit::Percent) => {
            format!("{}%", trim_number(v, 1))
        }
        ValueKind::Int(_) => format!("{}", v.round() as i64),
        _ => trim_number(v, 3),
    }
}

/// A sensible starting value for a new row or field.
pub fn default_value(kind: &ValueKind, data: &PackData) -> String {
    match kind {
        ValueKind::Int(Unit::Days) | ValueKind::Fixed(Unit::Days) => "30 days".into(),
        ValueKind::Int(Unit::Percent) | ValueKind::Fixed(Unit::Percent) => "5%".into(),
        ValueKind::Int(_) | ValueKind::Fixed(_) => "1".into(),
        ValueKind::Bool => "true".into(),
        ValueKind::Text => "\"\"".into(),
        ValueKind::Enum(e) => data
            .enums
            .iter()
            .find(|x| &x.name == e)
            .and_then(|x| x.values.first())
            .map(|v| v.0.clone())
            .unwrap_or_else(|| "this".into()),
        ValueKind::Scope(_) => "this".into(),
        ValueKind::List(_) => "[]".into(),
        ValueKind::Ident | ValueKind::Ref(_) | ValueKind::Raw => "todo".into(),
    }
}

/// The text shown in a text input for a value: strings unquoted.
pub fn display_text(text: &str, kind: &ValueKind) -> String {
    match kind {
        ValueKind::Text => unquote(text).unwrap_or_else(|| text.to_owned()),
        _ => text.to_owned(),
    }
}

/// The MARCH text for what the user typed.
pub fn source_text(input: &str, kind: &ValueKind) -> String {
    match kind {
        ValueKind::Text => quote(input),
        _ => input.trim().to_owned(),
    }
}

/// Values an enum offers: (MARCH name, game name).
/// The items of a list literal `[a, b]` as written (`None`: not a list
/// literal of plain items).
pub fn list_items(text: &str) -> Option<Vec<String>> {
    let inner = text.trim().strip_prefix('[')?.strip_suffix(']')?;
    if inner.contains(['[', '(', '{', '"']) {
        return None;
    }
    Some(
        inner
            .split(',')
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty())
            .collect(),
    )
}

/// A list literal of `items`.
pub fn list_text(items: &[String]) -> String {
    format!("[{}]", items.join(", "))
}

pub fn enum_values<'a>(data: &'a PackData, name: &str) -> Vec<&'a (String, String)> {
    data.enums
        .iter()
        .find(|e| e.name == name)
        .map(|e| e.values.iter().collect())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_with_units() {
        assert_eq!(number_of("5%"), Some(5.0));
        assert_eq!(number_of("12.5%"), Some(12.5));
        assert_eq!(number_of("70 days"), Some(70.0));
        assert_eq!(number_of("2 weeks"), Some(14.0));
        assert_eq!(number_of("-2%"), Some(-2.0));
        assert_eq!(number_of("x * 2"), None);
        let pct = ValueKind::Fixed(Unit::Percent);
        assert_eq!(number_text(5.0, &pct), "5%");
        assert_eq!(number_text(12.5, &pct), "12.5%");
        assert_eq!(number_text(35.0, &ValueKind::Int(Unit::Days)), "35 days");
        assert_eq!(number_text(1.5, &ValueKind::Fixed(Unit::None)), "1.5");
        assert_eq!(number_text(100.0, &ValueKind::Fixed(Unit::None)), "100");
    }
}
