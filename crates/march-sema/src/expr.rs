//! Expressions: constant folding, names, scopes, properties, comparisons and
//! runtime arithmetic (lowered to temporary variables).

use crate::checker::Checker;
use crate::codes;
use crate::ctx::{Ctx, Mode};
use crate::types::{arith_type, fold_arith};
use crate::value::{
    ScopeBase, ScopeVal, TExpr, TKind, Value, is_numeric, render_interp, thousandths, to_pdx,
    unit_of, wrap_trigger,
};
use march_diagnostics::{Diagnostic, Span};
use march_gamepack::data::Sugar;
use march_ir::ir::{IrArg, IrScopeRef, IrTrigger, VarOp};
use march_ir::types::{Type, UnitKind};
use march_pdx::{PdxOp, PdxValue};
use march_syntax::ast::{
    BinaryOp, DurationUnit, Expr, ExprKind, Ident, RawBlock, StrLit, StrPart, UnaryOp,
};

/// Compile-time evaluation steps (expressions evaluated at compile time)
/// one check may take; keeps the language server responsive (contract 1 §6).
pub(crate) const MAX_STEPS: u64 = 2_000_000;

pub(crate) fn pdx_op(op: BinaryOp) -> PdxOp {
    match op {
        BinaryOp::Eq => PdxOp::Eq,
        BinaryOp::Ne => PdxOp::Ne,
        BinaryOp::Lt => PdxOp::Lt,
        BinaryOp::Le => PdxOp::Le,
        BinaryOp::Gt => PdxOp::Gt,
        _ => PdxOp::Ge,
    }
}

fn flip(op: BinaryOp) -> BinaryOp {
    match op {
        BinaryOp::Lt => BinaryOp::Gt,
        BinaryOp::Gt => BinaryOp::Lt,
        BinaryOp::Le => BinaryOp::Ge,
        BinaryOp::Ge => BinaryOp::Le,
        o => o,
    }
}

fn is_compare(op: BinaryOp) -> bool {
    matches!(
        op,
        BinaryOp::Eq | BinaryOp::Ne | BinaryOp::Lt | BinaryOp::Le | BinaryOp::Gt | BinaryOp::Ge
    )
}

/// A scope value (or an unknown value of a scope type).
fn is_scope(v: &TExpr) -> bool {
    matches!(v.kind, TKind::Const(Value::Scope(_)))
        || (v.is_opaque() && matches!(v.ty, Type::Scope(_)))
}

fn is_runtime_operand(k: &TKind) -> bool {
    matches!(
        k,
        TKind::Prop { .. } | TKind::Var { .. } | TKind::GameValue { .. }
    )
}

/// Help for a unit mistake in arithmetic (`stability + 5`): the literal
/// side with the other side's unit.
fn arith_unit_help(l: &TExpr, r: &TExpr) -> Option<String> {
    let (lit, other) = if r.value().is_some() { (r, l) } else { (l, r) };
    if matches!(lit.value(), Some(Value::Int(1))) && other.ty == Type::Fixed(UnitKind::Percent) {
        return Some("did you mean `100%` (all of it) or `1%`?".into());
    }
    unit_help(lit, &other.ty)
}

/// `5` → `5%` style help for unit mistakes on literals.
fn unit_help(v: &TExpr, target: &Type) -> Option<String> {
    let text = match v.value()? {
        Value::Int(i) if v.ty == Type::Int(UnitKind::None) => i.to_string(),
        Value::Fixed(f) if v.ty == Type::Fixed(UnitKind::None) => march_pdx::Fixed(*f).to_string(),
        _ => return None,
    };
    match target {
        Type::Fixed(UnitKind::Percent) => {
            let pct = match v.value()? {
                Value::Fixed(f) => march_pdx::Fixed(*f * 100).to_string(),
                _ => text,
            };
            Some(format!("did you mean `{pct}%`?"))
        }
        Type::Int(UnitKind::Days) => Some(format!("did you mean `{text} days`?")),
        _ => None,
    }
}

/// Whether a value of type `from` may be used where `to` is expected.
pub(crate) fn assignable(from: &Type, to: &Type) -> bool {
    from.is_assignable_to(to)
        || (*to == Type::Ident && matches!(from, Type::Ref(_) | Type::Enum(_)))
        || matches!((from, to), (Type::List(a), Type::List(b)) if **a == Type::Unit || assignable(a, b))
}

impl<'a> Checker<'a> {
    pub(crate) fn expr_raw(&mut self, cx: &mut Ctx, e: &Expr, expect: Option<&Type>) -> TExpr {
        let span = e.span;
        if cx.mode == Mode::Comptime && !self.comptime_step(span) {
            return TExpr::error(span);
        }
        match &e.kind {
            ExprKind::Int(i) => TExpr::constant(Value::Int(*i), Type::Int(UnitKind::None), span),
            ExprKind::Decimal(t) => {
                TExpr::constant(Value::Fixed(*t), Type::Fixed(UnitKind::None), span)
            }
            ExprKind::Percent(t) => {
                TExpr::constant(Value::Fixed(*t), Type::Fixed(UnitKind::Percent), span)
            }
            ExprKind::Bool(b) => TExpr::constant(Value::Bool(*b), Type::Bool, span),
            ExprKind::Date { year, month, day } => self.date(*year, *month, *day, span),
            ExprKind::Str(s) => self.string_lit(cx, s).with_span(span),
            ExprKind::Duration { amount, unit } => self.duration(cx, amount, *unit, span),
            ExprKind::Path(segs) => self.path_expr(cx, segs, expect, span),
            ExprKind::Field { base, field } => {
                let b = self.expr(cx, base, None);
                self.member(cx, b, field)
            }
            ExprKind::Call { callee, args } => self.call_expr(cx, callee, args, expect, span),
            ExprKind::Index { base, index } => self.index(cx, base, index, span),
            ExprKind::Unary { op, operand } => self.unary(cx, *op, operand, expect, span),
            ExprKind::Binary { op, lhs, rhs } => self.binary(cx, *op, lhs, rhs, span),
            ExprKind::List(items) => self.list(cx, items, expect, span),
            ExprKind::This => match self.this_scope(cx, span) {
                Some(sv) => {
                    let ty = sv.ty.clone();
                    TExpr::constant(
                        Value::Scope(sv),
                        ty.map(Type::Scope).unwrap_or(Type::Unit),
                        span,
                    )
                }
                None => TExpr::error(span),
            },
            ExprKind::Raw(r) => {
                let text = self.raw_text(cx, r);
                if cx.mode == Mode::Comptime {
                    TExpr::constant(Value::Str(text), Type::String, span)
                } else {
                    TExpr::cond(IrTrigger::Raw { text, span }, span)
                }
            }
        }
    }

    /// Counts one compile-time evaluation step; `false` (after reporting
    /// E0404 once) when the whole check has used [`MAX_STEPS`].
    fn comptime_step(&mut self, span: Span) -> bool {
        if self.out_of_budget {
            return false;
        }
        self.steps += 1;
        if self.steps > MAX_STEPS {
            self.out_of_budget = true;
            self.push(
                Diagnostic::error(
                    codes::EVAL,
                    format!("compile-time work limit reached ({MAX_STEPS} evaluation steps)"),
                    span,
                )
                .with_help(
                    "compile-time code here grows too fast (endless or exponential recursion?)",
                ),
            );
            return false;
        }
        true
    }

    fn this_scope(&mut self, cx: &Ctx, span: Span) -> Option<ScopeVal> {
        if !cx.has_scope()
            && let Some(sv) = &self.subject
        {
            return Some(sv.clone());
        }
        if !cx.has_scope() {
            self.error(
                codes::WRONG_SCOPE,
                "`this` is only available inside a scope (an effect or trigger block)",
                span,
            );
            return None;
        }
        Some(ScopeVal::current(cx.depth(), cx.scope_ty()))
    }

    fn duration(&mut self, cx: &mut Ctx, amount: &Expr, unit: DurationUnit, span: Span) -> TExpr {
        let factor = match unit {
            DurationUnit::Days => 1,
            DurationUnit::Weeks => 7,
            DurationUnit::Months => 30,
            DurationUnit::Years => 365,
        };
        let days = Type::Int(UnitKind::Days);
        let a = self.expr(cx, amount, Some(&Type::Int(UnitKind::None)));
        if a.is_error() {
            return TExpr::error(span);
        }
        if a.ty != Type::Int(UnitKind::None) {
            self.error(
                codes::TYPE_MISMATCH,
                format!("a duration needs a whole number of units, found {}", a.ty),
                amount.span,
            );
            return TExpr::error(span);
        }
        match &a.kind {
            TKind::Const(Value::Int(n)) => match n.checked_mul(factor) {
                Some(d) => TExpr::constant(Value::Int(d), days, span),
                None => {
                    self.error(codes::EVAL, "duration too large", span);
                    TExpr::error(span)
                }
            },
            TKind::Opaque => TExpr::opaque(days, span),
            _ => {
                let f = TExpr::constant(Value::Int(factor), Type::Int(UnitKind::None), span);
                self.runtime_arith(cx, BinaryOp::Mul, a, f, days, span)
            }
        }
    }

    // ---- names ------------------------------------------------------------

    fn path_expr(
        &mut self,
        cx: &mut Ctx,
        segs: &[Ident],
        expect: Option<&Type>,
        span: Span,
    ) -> TExpr {
        let single_expect = if segs.len() == 1 { expect } else { None };
        let (mut cur, used) = self.name_value(cx, &segs[0], segs.get(1), single_expect);
        for seg in &segs[used..] {
            cur = self.member(cx, cur, seg);
        }
        cur.with_span(span)
    }

    /// Resolves the first segment of a path; returns the value and how many
    /// segments it consumed (module aliases and enum types take two).
    pub(crate) fn name_value_raw(
        &mut self,
        cx: &mut Ctx,
        name: &Ident,
        next: Option<&Ident>,
        expect: Option<&Type>,
    ) -> (TExpr, usize) {
        let span = name.span;
        let n = name.text.as_str();
        if let Some(l) = cx.lookup(n) {
            return (l.value.clone().with_span(span), 1);
        }
        match n {
            "root" => {
                let sv = ScopeVal {
                    base: ScopeBase::Root,
                    links: vec![],
                    ty: cx.root_ty.clone(),
                };
                return (scope_texpr(sv, span), 1);
            }
            "prev" if cx.has_scope() => {
                let d = cx.depth();
                let ty = if d >= 1 {
                    cx.scopes[(d - 1) as usize].clone()
                } else {
                    None
                };
                return (scope_texpr(ScopeVal::current(d - 1, ty), span), 1);
            }
            "from" => {
                let sv = ScopeVal {
                    base: ScopeBase::From,
                    links: vec![],
                    ty: cx.from_ty.clone(),
                };
                return (scope_texpr(sv, span), 1);
            }
            _ => {}
        }
        if let (Some(m), Some(next)) = (self.lookup_module_alias(cx.module, n), next) {
            return match self.lookup_in_module(m, &next.text, next.span) {
                Some(id) => (self.item_value(id, next.span), 2),
                None => (TExpr::error(span), 2),
            };
        }
        if let Some(id) = self.lookup_item(cx.module, n) {
            let v = self.item_value(id, span);
            if let Some(Type::Enum(e)) = expect
                && let Some(v) = self.declared_enum_value(e, n, &v, span)
            {
                return (v, 1);
            }
            return (v, 1);
        }
        if n == "debug" {
            return (
                TExpr::constant(Value::Bool(self.input.variant.debug), Type::Bool, span),
                1,
            );
        }
        if let Some(v) = self.comptime_list(n, span) {
            return (v, 1);
        }
        if let Some(next) = next
            && self.is_enum_type(n)
        {
            return match self.enum_value(n, &next.text) {
                Some((v, t)) => (TExpr::constant(v, t, next.span), 2),
                None => {
                    self.error(
                        codes::UNKNOWN_NAME,
                        format!("enum `{n}` has no value `{}`", next.text),
                        next.span,
                    );
                    (TExpr::error(span), 2)
                }
            };
        }
        // Where an enum is expected its values win over scope members of
        // the same name (`slot = politicalAdvisor` vs the game value
        // `political_advisor`).
        if let Some(Type::Enum(e)) = expect
            && let Some((v, t)) = self.enum_value(e, n)
        {
            return (TExpr::constant(v, t, span), 1);
        }
        if cx.has_scope() {
            let this = ScopeVal::current(cx.depth(), cx.scope_ty());
            if let Some(v) = self.scope_member(cx, &this, n, span) {
                return (v, 1);
            }
        } else if let Some(v) = self.subject_member(cx, n, span) {
            return (v, 1);
        }
        match expect {
            Some(Type::Enum(e)) => {
                if let Some((v, t)) = self.enum_value(e, n) {
                    return (TExpr::constant(v, t, span), 1);
                }
                if let Some(v) = self.game_enum_value(e, n, span) {
                    return (v, 1);
                }
            }
            Some(Type::Ident) => {
                let icon = format!("{}__{n}", self.input.mod_id);
                let name = if self.input.icons.contains(&icon) {
                    icon
                } else {
                    n.to_owned()
                };
                return (TExpr::constant(Value::Ident(name), Type::Ident, span), 1);
            }
            _ => {}
        }
        if let Some((v, t)) = self.unique_enum_value(n) {
            return (TExpr::constant(v, t, span), 1);
        }
        if let Some(v) = self.bare_object(n, span) {
            return (v, 1);
        }
        let elsewhere = self.member_scopes(n);
        if !elsewhere.is_empty() {
            let msg = match cx.scope_ty() {
                Some(t) if cx.has_scope() => format!(
                    "`{n}` is not valid in a {t} scope (valid in: {})",
                    elsewhere.join(", ")
                ),
                _ => format!(
                    "`{n}` needs a scope (valid in: {}); use it inside an effect or trigger block",
                    elsewhere.join(", ")
                ),
            };
            self.error(codes::WRONG_SCOPE, msg, span);
        } else {
            self.error(codes::UNKNOWN_NAME, format!("unknown name `{n}`"), span);
        }
        (TExpr::error(span), 1)
    }

    /// `name` as a member of the standalone condition's subject
    /// ([`Checker::subject`]): a property of the game object, or a member
    /// of its scope type. Never reports an error (the name may mean
    /// something else).
    fn subject_member(&mut self, cx: &Ctx, name: &str, span: Span) -> Option<TExpr> {
        let sv = self.subject.clone()?;
        let ty = sv.ty.clone()?;
        if let ScopeBase::Literal(id) = &sv.base
            && let Some(v) = self.game_prop(&ty, id, name, span)
        {
            return Some(v);
        }
        if self.is_reference_only(Some(&ty)) || !self.member_scopes(name).contains(&ty) {
            return None;
        }
        self.scope_member(cx, &sv, name, span)
    }

    /// Scope types where `name` is a property, link, iterator, variable or
    /// effect/trigger.
    pub fn member_scopes(&self, name: &str) -> Vec<String> {
        let d = self.data;
        let mut out: Vec<String> = Vec::new();
        let mut add = |s: &str| {
            if !out.iter().any(|x| x == s) {
                out.push(s.to_owned());
            }
        };
        for p in d.properties.iter().filter(|p| p.name == name) {
            add(&p.scope);
        }
        for l in d.links.iter().filter(|l| l.march_name == name) {
            add(&l.from_scope);
        }
        for i in d.iterators.iter().filter(|i| i.march_name == name) {
            add(&i.from_scope);
        }
        for v in self.ext_vars.iter().filter(|v| v.name == name) {
            add(&v.scope);
        }
        for v in d.values.iter().filter(|v| v.march_name == name) {
            for s in &v.scopes {
                add(s);
            }
        }
        for c in d
            .effects
            .iter()
            .chain(&d.triggers)
            .filter(|c| c.march_name == name)
        {
            for s in &c.scopes {
                add(s);
            }
        }
        out
    }

    pub fn enum_value(&self, ty: &str, name: &str) -> Option<(Value, Type)> {
        let e = self.data.enums.iter().find(|e| e.name == ty)?;
        let (m, g) = e.values.iter().find(|(m, _)| m == name)?;
        Some((
            Value::Enum {
                ty: ty.to_owned(),
                march: m.clone(),
                game: g.clone(),
            },
            Type::Enum(ty.to_owned()),
        ))
    }

    /// A value of an enum backed by game data (`[[enum]] objects`): an
    /// object of that kind, named as in the game. No objects of the kind
    /// (degraded mode): accepted with W0301. Unknown with data: E0201.
    pub(crate) fn game_enum_value(&mut self, ty: &str, name: &str, span: Span) -> Option<TExpr> {
        let def = self.data.enums.iter().find(|e| e.name == ty)?;
        let kind = def.objects.clone()?;
        let with = def.objects_with.clone();
        let objs = self.input.game.objects.get(&kind);
        let fits = |o: &march_gamepack::GameObject| match &with {
            Some((prop, word)) => o
                .props
                .get(prop)
                .is_none_or(|v| v.split_whitespace().any(|w| w == word)),
            None => true,
        };
        match objs {
            Some(v) if !v.is_empty() => {
                if !v.iter().any(|o| o.id == name && fits(o)) {
                    let mut d = march_diagnostics::Diagnostic::error(
                        codes::UNKNOWN_NAME,
                        format!("the game has no {ty} `{name}`"),
                        span,
                    );
                    // The mod's own declaration in another file, not
                    // imported here (`spirits += [RecoveryPlanSpirit]`).
                    if def.declared.is_some()
                        && let Some(m) = self
                            .modules
                            .iter()
                            .find(|m| !m.is_pack && m.items.contains_key(name))
                    {
                        d = d.with_help(format!(
                            "`{name}` is declared in `{}`: add `import {}.{{{name}}}`",
                            m.path, m.path
                        ));
                    }
                    self.push(d);
                    return Some(TExpr::error(span));
                }
            }
            _ => self.degraded(ty, name, span),
        }
        let value = Value::Enum {
            ty: ty.to_owned(),
            march: name.to_owned(),
            game: name.to_owned(),
        };
        Some(TExpr::constant(value, Type::Enum(ty.to_owned()), span))
    }

    /// A reference to one of the mod's declarations used where enum `ty`
    /// is expected, when the enum takes such declarations (`[[enum]]
    /// declared`, contract 2 §4.6): the enum value named by its generated
    /// ID, or E0302 when its deciding field is not one the enum takes (a
    /// country leader trait on a general). `None`: not such a reference.
    fn declared_enum_value(
        &mut self,
        ty: &str,
        name: &str,
        v: &TExpr,
        span: Span,
    ) -> Option<TExpr> {
        let declared = self
            .data
            .enums
            .iter()
            .find(|e| e.name == ty)?
            .declared
            .clone()?;
        let TKind::Const(Value::Ref { kind, id, attrs }) = &v.kind else {
            return None;
        };
        if *kind != declared.kind {
            return None;
        }
        let actual = attrs.get(&declared.field).cloned().unwrap_or_default();
        if !declared.field.is_empty() && !declared.values.contains(&actual) {
            let takes = match declared.values.as_slice() {
                [one] => format!("`{one}`"),
                [rest @ .., last] => format!(
                    "{} or `{last}`",
                    rest.iter()
                        .map(|v| format!("`{v}`"))
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
                [] => "none".into(),
            };
            let field = &declared.field;
            self.push(
                march_diagnostics::Diagnostic::error(
                    codes::TYPE_MISMATCH,
                    format!(
                        "`{name}` is a {kind} with `{field} = {actual}`, but {ty} takes {field} {takes}"
                    ),
                    span,
                )
                .with_help(format!(
                    "use a {kind} whose `{field}` is {takes}, or one of the game's"
                )),
            );
            return Some(TExpr::error(span));
        }
        Some(TExpr::constant(
            Value::Enum {
                ty: ty.to_owned(),
                march: name.to_owned(),
                game: id.clone(),
            },
            Type::Enum(ty.to_owned()),
            span,
        ))
    }

    fn unique_enum_value(&self, name: &str) -> Option<(Value, Type)> {
        let mut found = self
            .data
            .enums
            .iter()
            .filter(|e| e.values.iter().any(|(m, _)| m == name));
        let e = found.next()?;
        if found.next().is_some() {
            return None;
        }
        self.enum_value(&e.name, name)
    }

    /// Compile-time lists of game objects (`states`, `countries`).
    pub(crate) fn comptime_list(&mut self, name: &str, span: Span) -> Option<TExpr> {
        let kind = self.comptime_list_kind(name)?;
        Some(self.game_list(&kind, span))
    }

    /// The game object kind of the compile-time list `name` (`State`).
    pub(crate) fn comptime_list_kind(&self, name: &str) -> Option<String> {
        let mut kind = self
            .pack
            .comptime_lists()
            .into_iter()
            .find(|(n, _)| n == name)
            .map(|(_, k)| k);
        if kind.is_none() {
            kind = self
                .data
                .scopes
                .iter()
                .find(|s| s.list.as_deref() == Some(name))
                .map(|s| s.name.clone());
        }
        kind
    }

    /// Every game object of `kind` as a compile-time list, in game order:
    /// scope values for scope types, else identifiers.
    pub(crate) fn game_list(&self, kind: &str, span: Span) -> TExpr {
        let kind = kind.to_owned();
        let objs = self.game.list(&kind);
        let (items, elem) = if self.is_scope_type(&kind) {
            (
                objs.iter()
                    .map(|o| Value::Scope(ScopeVal::literal(&o.id, &kind)))
                    .collect(),
                Type::Scope(kind),
            )
        } else {
            (
                objs.iter().map(|o| Value::Ident(o.id.clone())).collect(),
                Type::Ident,
            )
        };
        TExpr::constant(Value::List(items), Type::List(Box::new(elem)), span)
    }

    /// `State(6)`: a game object of a scope type.
    pub fn literal_scope(&mut self, ty: &str, id: &str, span: Span) -> TExpr {
        if !self.game.has_kind(ty) {
            self.degraded(ty, id, span);
        } else if self.game.get(ty, id).is_none() {
            self.error(
                codes::UNKNOWN_NAME,
                format!("the game has no {ty} `{id}`"),
                span,
            );
            return TExpr::error(span);
        }
        scope_texpr(ScopeVal::literal(id, ty), span)
    }

    fn degraded(&mut self, ty: &str, id: &str, span: Span) {
        if self.degraded_warned.insert((ty.to_owned(), id.to_owned())) {
            self.warn(
                codes::UNCHECKED_OBJECT,
                format!("{ty} `{id}` is not checked: no game data (game not installed?)"),
                span,
            );
        }
    }

    /// A bare identifier naming a game object: a tag (`BEL`) or a
    /// predeclared object name (`Brabant`).
    fn bare_object(&mut self, name: &str, span: Span) -> Option<TExpr> {
        for s in self.data.scopes.iter().filter(|s| s.bare_literal) {
            if self.game.get(&s.name, name).is_some() {
                return Some(scope_texpr(ScopeVal::literal(name, &s.name), span));
            }
        }
        if let [(kind, id)] = self.game.named(name)
            && self.is_scope_type(kind)
        {
            return Some(scope_texpr(ScopeVal::literal(id, kind), span));
        }
        let looks_like_tag = name.len() >= 2
            && name.chars().next().is_some_and(|c| c.is_ascii_uppercase())
            && name
                .chars()
                .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit());
        if looks_like_tag {
            let scope = self
                .data
                .scopes
                .iter()
                .find(|s| s.bare_literal && !self.game.has_kind(&s.name))
                .map(|s| s.name.clone());
            if let Some(scope) = scope {
                self.degraded(&scope, name, span);
                return Some(scope_texpr(ScopeVal::literal(name, &scope), span));
            }
        }
        None
    }

    /// A property of a game object read at compile time (`state.owner`).
    fn game_prop(&mut self, ty: &str, id: &str, name: &str, span: Span) -> Option<TExpr> {
        let str_val = |s: &str| TExpr::constant(Value::Str(s.to_owned()), Type::String, span);
        // Numeric ids (states, provinces) are numbers; tags are Strings.
        let id_val = |s: &str| match s.parse::<i64>() {
            Ok(i) => TExpr::constant(Value::Int(i), Type::Int(UnitKind::None), span),
            Err(_) => str_val(s),
        };
        match self.game.get(ty, id) {
            Some(o) => match name {
                "name" => Some(str_val(if o.name.is_empty() { &o.id } else { &o.name })),
                "id" => Some(id_val(&o.id)),
                p => Some(self.parse_prop(p, o.props.get(p)?, span)),
            },
            None if !self.game.has_kind(ty) => match name {
                "name" => Some(str_val(id)),
                "id" => Some(id_val(id)),
                _ => None,
            },
            None => None,
        }
    }

    /// A prop value: an object when it names one (a tag; a number only
    /// when the prop is named after the scope type, `state = 6` → State),
    /// else a number, `yes`/`no` as a Bool, else an Ident.
    fn parse_prop(&self, prop: &str, raw: &str, span: Span) -> TExpr {
        if raw.parse::<i64>().is_ok() {
            let mut chars = prop.chars();
            let kind: String = match chars.next() {
                Some(c) => c.to_uppercase().chain(chars).collect(),
                None => String::new(),
            };
            if self.is_scope_type(&kind) && self.game.get(&kind, raw).is_some() {
                return scope_texpr(ScopeVal::literal(raw, &kind), span);
            }
        } else if let Some(kind) = self.game.scope_of(raw) {
            return scope_texpr(ScopeVal::literal(raw, kind), span);
        }
        match raw {
            "yes" => return TExpr::constant(Value::Bool(true), Type::Bool, span),
            "no" => return TExpr::constant(Value::Bool(false), Type::Bool, span),
            _ => {}
        }
        if let Ok(i) = raw.parse::<i64>() {
            return TExpr::constant(Value::Int(i), Type::Int(UnitKind::None), span);
        }
        if let Some(f) = march_pdx::Fixed::parse(raw) {
            return TExpr::constant(Value::Fixed(f.0), Type::Fixed(UnitKind::None), span);
        }
        TExpr::constant(Value::Ident(raw.to_owned()), Type::Ident, span)
    }

    /// `name` on a scope: link, property, `extend` variable or iterator. In
    /// compile-time code, properties of game objects come first.
    pub fn scope_member(
        &mut self,
        cx: &Ctx,
        sv: &ScopeVal,
        name: &str,
        span: Span,
    ) -> Option<TExpr> {
        let ty = sv.ty.clone();
        let fits = |s: &str| ty.as_deref().is_none_or(|t| t == s);
        let literal = match (&sv.base, sv.links.is_empty(), &ty) {
            (ScopeBase::Literal(id), true, Some(t)) => Some((t.clone(), id.clone())),
            _ => None,
        };
        if cx.mode == Mode::Comptime
            && let Some((t, id)) = &literal
            && let Some(v) = self.game_prop(t, id, name, span)
        {
            return Some(v);
        }
        if self.is_reference_only(ty.as_deref()) {
            if let Some((t, id)) = &literal
                && let Some(v) = self.game_prop(t, id, name, span)
            {
                return Some(v);
            }
            self.not_a_scope(ty.as_deref().unwrap_or_default(), span);
            return Some(TExpr::error(span));
        }
        let d = self.data;
        if let Some(l) = d
            .links
            .iter()
            .find(|l| l.march_name == name && fits(&l.from_scope))
        {
            let mut links = sv.links.clone();
            links.push(l.game_name.clone());
            let s = ScopeVal {
                base: sv.base.clone(),
                links,
                ty: Some(l.to_scope.clone()),
            };
            return Some(scope_texpr(s, span));
        }
        if let Some(i) = d
            .properties
            .iter()
            .position(|p| p.name == name && fits(&p.scope))
        {
            let mut scope = sv.clone();
            scope.ty = Some(d.properties[i].scope.clone());
            return Some(TExpr {
                ty: self.prop_type(&d.properties[i]),
                kind: TKind::Prop { scope, prop: i },
                span,
            });
        }
        let var = (0..self.ext_vars.len()).find(|&i| {
            let v = &self.ext_vars[i];
            v.name == name && fits(&v.scope) && (v.public || v.module == cx.module)
        });
        if var.is_none()
            && let Some(m) = self
                .ext_vars
                .iter()
                .find(|v| v.name == name && fits(&v.scope) && !v.public && v.module != cx.module)
                .map(|v| v.module)
        {
            self.private_error(name, m, span);
            return Some(TExpr::error(span));
        }
        if let Some(i) = var {
            let conds = self.ext_vars[i].conds.clone();
            if self.conds_active(&conds) {
                let v = &self.ext_vars[i];
                return Some(TExpr {
                    ty: v.ty.clone(),
                    kind: TKind::Var {
                        name: v.game.clone(),
                        scope: Some(sv.clone()),
                    },
                    span,
                });
            }
        }
        if let Some(i) = d
            .iterators
            .iter()
            .position(|it| it.march_name == name && fits(&it.from_scope))
        {
            return Some(TExpr {
                ty: Type::List(Box::new(Type::Scope(d.iterators[i].to_scope.clone()))),
                kind: TKind::Iter {
                    scope: sv.clone(),
                    iter: i,
                },
                span,
            });
        }
        if let Some(i) = d.values.iter().position(|v| {
            v.march_name == name && (v.scopes.is_empty() || v.scopes.iter().any(|s| fits(s)))
        }) {
            let v = &d.values[i];
            let mut scope = sv.clone();
            if scope.ty.is_none() && v.scopes.len() == 1 {
                scope.ty = Some(v.scopes[0].clone());
            }
            return Some(TExpr {
                ty: crate::types::value_type(v),
                kind: TKind::GameValue { scope, value: i },
                span,
            });
        }
        if let Some((t, id)) = &literal
            && let Some(v) = self.game_prop(t, id, name, span)
        {
            return Some(v);
        }
        None
    }

    /// `base.field`.
    pub(crate) fn member_raw(&mut self, cx: &mut Ctx, base: TExpr, field: &Ident) -> TExpr {
        let span = base.span.join_or(field.span);
        let name = field.text.as_str();
        match &base.kind {
            TKind::Error => TExpr::error(span),
            TKind::Const(Value::Scope(sv)) => {
                let sv = sv.clone();
                match self.scope_member(cx, &sv, name, field.span) {
                    Some(v) => v.with_span(span),
                    None => {
                        let elsewhere = self.member_scopes(name);
                        match (&sv.ty, elsewhere.is_empty()) {
                            (Some(t), false) => self.error(
                                codes::WRONG_SCOPE,
                                format!(
                                    "`{name}` is not valid in a {t} scope (valid in: {})",
                                    elsewhere.join(", ")
                                ),
                                field.span,
                            ),
                            (Some(t), true) => self.error(
                                codes::UNKNOWN_NAME,
                                format!("{t} has no property, link or variable `{name}`"),
                                field.span,
                            ),
                            (None, _) => self.error(
                                codes::UNKNOWN_NAME,
                                format!("no scope has a property, link or variable `{name}`"),
                                field.span,
                            ),
                        }
                        TExpr::error(span)
                    }
                }
            }
            TKind::Const(Value::Instance(inst)) => {
                let found = inst
                    .levels
                    .iter()
                    .rev()
                    .find_map(|l| l.bindings.iter().rev().find(|(n, _)| n == name))
                    .map(|(_, v)| v.clone());
                match found {
                    Some(v) => v.with_span(span),
                    None => {
                        self.error(
                            codes::UNKNOWN_NAME,
                            format!(
                                "class `{}` has no parameter or constant `{name}`",
                                inst.name
                            ),
                            field.span,
                        );
                        TExpr::error(span)
                    }
                }
            }
            TKind::Const(Value::Decl(d)) => {
                let d = d.clone();
                self.decl_member(&d, name, span)
            }
            TKind::Const(Value::List(items)) if name == "len" => TExpr::constant(
                Value::Int(items.len() as i64),
                Type::Int(UnitKind::None),
                span,
            ),
            // `x.value`: a Percent or Days as a plain number (`5%.value` is
            // 0.05, `2 weeks.value` is 14), compile time or runtime.
            _ if name == "value"
                && matches!(
                    base.ty,
                    Type::Fixed(UnitKind::Percent) | Type::Int(UnitKind::Days)
                ) =>
            {
                let mut v = base.clone().with_span(span);
                v.ty = match base.ty {
                    Type::Fixed(_) => Type::Fixed(UnitKind::None),
                    _ => Type::Int(UnitKind::None),
                };
                v
            }
            TKind::Opaque => match &base.ty {
                Type::Scope(t) => {
                    let sv = ScopeVal {
                        base: ScopeBase::Opaque,
                        links: vec![],
                        ty: Some(t.clone()),
                    };
                    self.member(cx, scope_texpr(sv, base.span), field)
                }
                _ => TExpr::error(span),
            },
            _ => {
                self.error(
                    codes::TYPE_MISMATCH,
                    format!("a value of type {} has no field `{name}`", base.ty),
                    field.span,
                );
                TExpr::error(span)
            }
        }
    }

    // ---- strings ----------------------------------------------------------

    /// Text of `${expr}`; `None` after an error. Opaque values render as `?`.
    fn interp_text(&mut self, cx: &mut Ctx, e: &Expr, opaque: &mut bool) -> Option<String> {
        let v = self.expr(cx, e, None);
        match &v.kind {
            TKind::Error => None,
            TKind::Opaque => {
                *opaque = true;
                Some("?".into())
            }
            TKind::Const(val) => match render_interp(val) {
                Some(s) => Some(s),
                None => {
                    if matches!(val, Value::Scope(_)) {
                        self.not_const("an interpolated scope", e.span);
                    } else {
                        self.error(
                            codes::TYPE_MISMATCH,
                            format!("a value of type {} cannot be put into text", v.ty),
                            e.span,
                        );
                    }
                    None
                }
            },
            _ => {
                self.not_const("an interpolated value", e.span);
                None
            }
        }
    }

    pub fn string_lit(&mut self, cx: &mut Ctx, s: &StrLit) -> TExpr {
        let mut out = String::new();
        let mut opaque = false;
        let mut failed = false;
        for p in &s.parts {
            match p {
                StrPart::Text(t) => out.push_str(t),
                StrPart::Interp(e) => match self.interp_text(cx, e, &mut opaque) {
                    Some(t) => out.push_str(&t),
                    None => failed = true,
                },
            }
        }
        if out.len() > crate::types::MAX_STRING && !failed {
            self.error(
                codes::EVAL,
                format!(
                    "string too long (more than {} KiB) at compile time",
                    crate::types::MAX_STRING / 1024
                ),
                s.span,
            );
            failed = true;
        }
        if failed {
            TExpr::error(s.span)
        } else if opaque {
            TExpr::opaque(Type::String, s.span)
        } else {
            TExpr::constant(Value::Str(out), Type::String, s.span)
        }
    }

    /// Raw block text with interpolations substituted (contract 1 §11).
    pub fn raw_text(&mut self, cx: &mut Ctx, r: &RawBlock) -> String {
        let saved = cx.enter_mode(Mode::Comptime);
        let mut pieces = Vec::new();
        let mut opaque = false;
        for (off, e) in &r.interpolations {
            let t = self.interp_text(cx, e, &mut opaque).unwrap_or_default();
            pieces.push((*off as usize, t));
        }
        cx.leave(saved);
        let mut text = r.text.clone();
        pieces.sort_by_key(|(o, _)| std::cmp::Reverse(*o));
        for (off, t) in pieces {
            let mut off = off.min(text.len());
            while !text.is_char_boundary(off) {
                off -= 1;
            }
            text.insert_str(off, &t);
        }
        text
    }

    // ---- operators --------------------------------------------------------

    fn unary(
        &mut self,
        cx: &mut Ctx,
        op: UnaryOp,
        operand: &Expr,
        expect: Option<&Type>,
        span: Span,
    ) -> TExpr {
        match op {
            UnaryOp::Not => {
                let v = self.expr(cx, operand, Some(&Type::Bool));
                match &v.kind {
                    TKind::Error => TExpr::error(span),
                    TKind::Opaque => TExpr::opaque(Type::Bool, span),
                    TKind::Const(Value::Bool(b)) => {
                        TExpr::constant(Value::Bool(!b), Type::Bool, span)
                    }
                    _ => {
                        let t = self.cond_of(cx, v);
                        TExpr::cond(crate::cond::not_t(t), span)
                    }
                }
            }
            UnaryOp::Neg => {
                let v = self.expr(cx, operand, expect);
                if v.is_error() {
                    return v;
                }
                if !is_numeric(&v.ty) {
                    self.error(
                        codes::TYPE_MISMATCH,
                        format!("cannot negate a value of type {}", v.ty),
                        span,
                    );
                    return TExpr::error(span);
                }
                match &v.kind {
                    TKind::Const(Value::Int(i)) => {
                        TExpr::constant(Value::Int(-i), v.ty.clone(), span)
                    }
                    TKind::Const(Value::Fixed(f)) => {
                        TExpr::constant(Value::Fixed(-f), v.ty.clone(), span)
                    }
                    TKind::Opaque => TExpr::opaque(v.ty.clone(), span),
                    _ => {
                        let ty = v.ty.clone();
                        let m = TExpr::constant(Value::Int(-1), Type::Int(UnitKind::None), span);
                        self.runtime_arith(cx, BinaryOp::Mul, v, m, ty, span)
                    }
                }
            }
        }
    }

    fn binary(&mut self, cx: &mut Ctx, op: BinaryOp, lhs: &Expr, rhs: &Expr, span: Span) -> TExpr {
        match op {
            BinaryOp::And | BinaryOp::Or => {
                let l = self.expr(cx, lhs, Some(&Type::Bool));
                let r = self.expr(cx, rhs, Some(&Type::Bool));
                for v in [&l, &r] {
                    if !v.is_error() && v.ty != Type::Bool && !v.is_opaque() {
                        self.error(
                            codes::TYPE_MISMATCH,
                            format!("expected a Bool, found {}", v.ty),
                            v.span,
                        );
                        return TExpr::error(span);
                    }
                }
                if l.is_error() || r.is_error() {
                    return TExpr::error(span);
                }
                match (&l.kind, &r.kind) {
                    (TKind::Const(Value::Bool(a)), TKind::Const(Value::Bool(b))) => {
                        let v = if op == BinaryOp::And {
                            *a && *b
                        } else {
                            *a || *b
                        };
                        TExpr::constant(Value::Bool(v), Type::Bool, span)
                    }
                    (TKind::Opaque, _) | (_, TKind::Opaque) => TExpr::opaque(Type::Bool, span),
                    _ => {
                        let a = self.cond_of(cx, l);
                        let b = self.cond_of(cx, r);
                        let t = if op == BinaryOp::And {
                            crate::cond::and_all(vec![a, b])
                        } else {
                            crate::cond::or_all(vec![a, b])
                        };
                        TExpr::cond(t, span)
                    }
                }
            }
            op if is_compare(op) => {
                let mark = cx.pre_t.len();
                let l = self.expr(cx, lhs, None);
                let r = self.expr(cx, rhs, Some(&l.ty));
                let v = self.compare(cx, op, l, r, span);
                match v.kind {
                    TKind::Cond(t) => TExpr::cond(self.with_setup(cx, mark, t), span),
                    _ => {
                        cx.pre_t.truncate(mark);
                        v
                    }
                }
            }
            _ => {
                let l = self.expr(cx, lhs, None);
                let r = self.expr(cx, rhs, None);
                if l.is_error() || r.is_error() {
                    return TExpr::error(span);
                }
                let ty = match arith_type(op, &l.ty, &r.ty) {
                    Ok(t) => t,
                    Err(code) => {
                        let mut d = Diagnostic::error(
                            code,
                            format!("cannot apply `{}` to {} and {}", op_text(op), l.ty, r.ty),
                            span,
                        );
                        if code == codes::UNIT_MISMATCH
                            && let Some(h) = arith_unit_help(&l, &r)
                        {
                            d = d.with_help(h);
                        }
                        self.push(d);
                        return TExpr::error(span);
                    }
                };
                match (&l.kind, &r.kind) {
                    (TKind::Const(a), TKind::Const(b)) => match fold_arith(op, a, b, &ty) {
                        Ok(v) => TExpr::constant(v, ty, span),
                        Err(msg) => {
                            self.error(codes::EVAL, msg, span);
                            TExpr::error(span)
                        }
                    },
                    (TKind::Opaque, _) | (_, TKind::Opaque) => TExpr::opaque(ty, span),
                    _ => self.runtime_arith(cx, op, l, r, ty, span),
                }
            }
        }
    }

    pub(crate) fn compare(
        &mut self,
        cx: &mut Ctx,
        op: BinaryOp,
        l: TExpr,
        r: TExpr,
        span: Span,
    ) -> TExpr {
        if l.is_error() || r.is_error() {
            return TExpr::error(span);
        }
        if matches!(op, BinaryOp::Eq | BinaryOp::Ne) && is_scope(&l) && is_scope(&r) {
            return self.scope_compare(cx, op, &l, &r, span);
        }
        let numeric = is_numeric(&l.ty) && is_numeric(&r.ty);
        if numeric {
            if unit_of(&l.ty) != unit_of(&r.ty) {
                let mut d = Diagnostic::error(
                    codes::UNIT_MISMATCH,
                    format!("cannot compare {} with {}", l.ty, r.ty),
                    span,
                );
                if let Some(h) = unit_help(&r, &l.ty) {
                    d = d.with_help(h);
                }
                self.push(d);
                return TExpr::error(span);
            }
        } else if !matches!(op, BinaryOp::Eq | BinaryOp::Ne) {
            if !(l.is_opaque() || r.is_opaque()) {
                self.error(
                    codes::TYPE_MISMATCH,
                    format!("cannot order values of type {} and {}", l.ty, r.ty),
                    span,
                );
                return TExpr::error(span);
            }
        } else if !assignable(&l.ty, &r.ty) && !assignable(&r.ty, &l.ty) {
            self.error(
                codes::TYPE_MISMATCH,
                format!("cannot compare {} with {}", l.ty, r.ty),
                span,
            );
            return TExpr::error(span);
        }
        match (&l.kind, &r.kind) {
            (TKind::Const(a), TKind::Const(b)) => {
                let res = match (thousandths(a), thousandths(b)) {
                    (Some(x), Some(y)) => match op {
                        BinaryOp::Eq => x == y,
                        BinaryOp::Ne => x != y,
                        BinaryOp::Lt => x < y,
                        BinaryOp::Le => x <= y,
                        BinaryOp::Gt => x > y,
                        _ => x >= y,
                    },
                    _ => {
                        let eq = a == b;
                        if op == BinaryOp::Eq { eq } else { !eq }
                    }
                };
                TExpr::constant(Value::Bool(res), Type::Bool, span)
            }
            (TKind::Opaque, _) | (_, TKind::Opaque) => TExpr::opaque(Type::Bool, span),
            _ => {
                let (l, r, op) = if !is_runtime_operand(&l.kind) && is_runtime_operand(&r.kind) {
                    (r, l, flip(op))
                } else {
                    (l, r, op)
                };
                match self.compare_trigger(cx, op, &l, &r, span) {
                    Some(t) => TExpr::cond(t, span),
                    None => TExpr::error(span),
                }
            }
        }
    }

    /// `a == b` / `a != b` on scopes. Folded only for two game objects
    /// (`BEL == GER`); anything else is decided in the game with the pack's
    /// equality triggers (contract 1 §10, contract 2 §4.1/§4.4).
    fn scope_compare(
        &mut self,
        cx: &mut Ctx,
        op: BinaryOp,
        l: &TExpr,
        r: &TExpr,
        span: Span,
    ) -> TExpr {
        let (TKind::Const(Value::Scope(a)), TKind::Const(Value::Scope(b))) = (&l.kind, &r.kind)
        else {
            return TExpr::opaque(Type::Bool, span);
        };
        let ty = match (&a.ty, &b.ty) {
            (Some(x), Some(y)) if x != y => {
                self.error(
                    codes::TYPE_MISMATCH,
                    format!("cannot compare {x} with {y}"),
                    span,
                );
                return TExpr::error(span);
            }
            (Some(x), _) | (_, Some(x)) => x.clone(),
            (None, None) => {
                self.push(
                    Diagnostic::error(
                        codes::NO_COMPARE_TRIGGER,
                        "cannot compare two scopes whose types are unknown here",
                        span,
                    )
                    .with_help(
                        "compare one of them with a scope of known type (`this`, `root`, a tag, `State(6)`)",
                    ),
                );
                return TExpr::error(span);
            }
        };
        let literal = |s: &ScopeVal| matches!(s.base, ScopeBase::Literal(_)) && s.links.is_empty();
        if literal(a) && literal(b) {
            let eq = a.base == b.base;
            return TExpr::constant(Value::Bool(eq == (op == BinaryOp::Eq)), Type::Bool, span);
        }
        if cx.mode == Mode::Comptime {
            self.not_const("a comparison of scopes", span);
            return TExpr::error(span);
        }
        if a.base == ScopeBase::Opaque || b.base == ScopeBase::Opaque {
            return TExpr::opaque(Type::Bool, span);
        }
        let depth = cx.depth();
        let best = [(a, b), (b, a)]
            .into_iter()
            .filter_map(|(chain, target)| self.scope_eq_trigger(chain, target, &ty, depth, span))
            .min_by_key(|(cost, _)| *cost);
        match best {
            Some((_, t)) => {
                let t = if op == BinaryOp::Ne {
                    crate::cond::not_t(t)
                } else {
                    t
                };
                TExpr::cond(t, span)
            }
            None => {
                self.push(
                    Diagnostic::error(
                        codes::NO_COMPARE_TRIGGER,
                        format!("no trigger can check whether two {ty} scopes are the same"),
                        span,
                    )
                    .with_help(
                        "the game pack has no equality trigger for this scope type, or neither side can be written as a target",
                    ),
                );
                TExpr::error(span)
            }
        }
    }

    /// `chain` checked against `target`: nest into `chain`'s scope, then
    /// `<equality trigger> = <target>`. The cost (scope changes + target
    /// links) picks the simpler orientation.
    fn scope_eq_trigger(
        &self,
        chain: &ScopeVal,
        target: &ScopeVal,
        ty: &str,
        depth: i32,
        span: Span,
    ) -> Option<(usize, IrTrigger)> {
        let d = self.data;
        let mut sv = chain.clone();
        let shortcut = sv
            .links
            .last()
            .and_then(|g| d.links.iter().find(|l| &l.game_name == g))
            .and_then(|l| l.equals_trigger.clone());
        let trigger = match shortcut {
            Some(t) => {
                sv.links.pop();
                t
            }
            None => d
                .scopes
                .iter()
                .find(|s| s.name == ty)?
                .equals_trigger
                .clone()?,
        };
        let refs = sv.chain(depth);
        let levels: usize = refs
            .iter()
            .map(|r| match r {
                IrScopeRef::Path(p) => p.len(),
                _ => 1,
            })
            .sum();
        let text = self.target_text(target, depth + levels as i32)?;
        let cost = levels + text.matches('.').count();
        let call = IrTrigger::Call {
            game_name: trigger,
            args: vec![("value".into(), IrArg::Const(PdxValue::Ident(text)))],
            span,
        };
        Some((cost, wrap_trigger(&refs, call, span)))
    }

    /// A scope written as a Paradox target value at `depth`: `THIS`,
    /// `PREV.PREV`, `ROOT`, `FROM`, a tag or state id, then each link's
    /// `target` form (`PREV.OWNER`; `OWNER` for one link from the current
    /// scope).
    fn target_text(&self, sv: &ScopeVal, depth: i32) -> Option<String> {
        let mut parts: Vec<String> = Vec::new();
        match &sv.base {
            ScopeBase::Current(d) => {
                let k = depth - d;
                if k < 0 {
                    return None;
                }
                parts.extend(std::iter::repeat_n("PREV".to_string(), k as usize));
                // `OWNER` alone, but `THIS.OWNER.CAPITAL` (as vanilla writes
                // longer chains from an explicit base).
                if k == 0 && sv.links.len() != 1 {
                    parts.push("THIS".into());
                }
            }
            ScopeBase::Root => parts.push("ROOT".into()),
            ScopeBase::From => parts.push("FROM".into()),
            ScopeBase::FromFrom => parts.push(crate::value::FROM_FROM.into()),
            ScopeBase::Literal(id) => parts.push(id.clone()),
            ScopeBase::Opaque => return None,
        }
        for g in &sv.links {
            let link = self.data.links.iter().find(|l| &l.game_name == g)?;
            parts.push(link.target.clone()?);
        }
        Some(parts.join("."))
    }

    fn compare_trigger(
        &mut self,
        cx: &mut Ctx,
        op: BinaryOp,
        l: &TExpr,
        r: &TExpr,
        span: Span,
    ) -> Option<IrTrigger> {
        let depth = cx.depth();
        match &l.kind {
            TKind::Prop { scope, prop } => {
                let pd = self.data.properties[*prop].clone();
                let chain = scope.chain(depth);
                // The pack's trigger takes constants (and variables when it
                // accepts them); anything else compares the game value.
                let runtime_r = !matches!(r.kind, TKind::Const(_) | TKind::Opaque);
                let trigger_ok = pd.trigger.as_ref().is_some_and(|t| {
                    pd.kinds.contains(&Sugar::Compare)
                        && (!runtime_r
                            || (matches!(r.kind, TKind::Var { .. }) && self.trigger_accepts_var(t)))
                });
                if is_numeric(&l.ty)
                    && !trigger_ok
                    && let Some(g) = pd.value.clone()
                {
                    return self.game_compare(cx, scope, g, pdx_op(op), r, span);
                }
                let Some(trigger) = pd.trigger.clone() else {
                    self.error(
                        codes::NO_COMPARE_TRIGGER,
                        format!("`{}` cannot be read in a condition (no trigger)", pd.name),
                        span,
                    );
                    return None;
                };
                let eq = matches!(op, BinaryOp::Eq | BinaryOp::Ne);
                let t = if eq && pd.kinds.contains(&Sugar::Equals) {
                    let arg = self.arg_of(cx, r, true, span)?;
                    let call = IrTrigger::Call {
                        game_name: trigger,
                        args: vec![("value".into(), arg)],
                        span,
                    };
                    if op == BinaryOp::Ne {
                        IrTrigger::Not(Box::new(call))
                    } else {
                        call
                    }
                } else if pd.kinds.contains(&Sugar::Compare) {
                    let accepts = self.trigger_accepts_var(&trigger);
                    let value = self.arg_of(cx, r, accepts, span)?;
                    let cmp = |op: PdxOp| IrTrigger::Compare {
                        game_name: trigger.clone(),
                        op,
                        value: value.clone(),
                        span,
                    };
                    // `trigger = v` does not mean "equal" for game value
                    // triggers (unused in the game's own script): `==` is
                    // neither below nor above, `!=` is either.
                    match op {
                        BinaryOp::Eq => IrTrigger::And(vec![
                            IrTrigger::Not(Box::new(cmp(PdxOp::Lt))),
                            IrTrigger::Not(Box::new(cmp(PdxOp::Gt))),
                        ]),
                        BinaryOp::Ne => IrTrigger::Or(vec![cmp(PdxOp::Lt), cmp(PdxOp::Gt)]),
                        _ => cmp(pdx_op(op)),
                    }
                } else if eq
                    && pd.kinds.contains(&Sugar::BoolProperty)
                    && let Some(Value::Bool(b)) = r.value()
                {
                    let call = IrTrigger::Call {
                        game_name: trigger,
                        args: vec![("value".into(), IrArg::Const(PdxValue::Ident("yes".into())))],
                        span,
                    };
                    if *b == (op == BinaryOp::Eq) {
                        call
                    } else {
                        IrTrigger::Not(Box::new(call))
                    }
                } else {
                    self.error(
                        codes::NO_COMPARE_TRIGGER,
                        format!("`{}` has no trigger for `{}`", pd.name, op_text(op)),
                        span,
                    );
                    return None;
                };
                Some(wrap_trigger(&chain, t, span))
            }
            TKind::GameValue { scope, value } => {
                let g = self.data.values[*value].game_name.clone();
                self.game_compare(cx, scope, g, pdx_op(op), r, span)
            }
            TKind::Var { name, scope } => {
                let chain = scope.as_ref().map(|s| s.chain(depth)).unwrap_or_default();
                let (mut value, _) = self.var_value(cx, r, span)?;
                if !chain.is_empty() {
                    // Read here, compared inside the variable's scope.
                    value = self.scope_safe(cx, value, span);
                }
                Some(wrap_trigger(
                    &chain,
                    IrTrigger::CompareVar {
                        name: name.clone(),
                        op: pdx_op(op),
                        value,
                        span,
                    },
                    span,
                ))
            }
            _ => {
                self.error(
                    codes::NO_COMPARE_TRIGGER,
                    format!("no trigger can compare {} with {} in the game", l.ty, r.ty),
                    span,
                );
                None
            }
        }
    }

    fn trigger_accepts_var(&self, trigger: &str) -> bool {
        self.data
            .trigger(trigger)
            .and_then(|t| t.params.first())
            .is_some_and(|p| p.accepts_variable)
    }

    /// `l op r` at runtime: `SetVar tmp = l; VarOp op tmp r` (effect context only).
    pub fn runtime_arith(
        &mut self,
        cx: &mut Ctx,
        op: BinaryOp,
        l: TExpr,
        r: TExpr,
        ty: Type,
        span: Span,
    ) -> TExpr {
        if cx.mode == Mode::Comptime {
            self.error(
                codes::RUNTIME_MATH,
                "game values are only known in the game; this arithmetic cannot run at compile time",
                span,
            );
            return TExpr::error(span);
        }
        let la = self.var_value(cx, &l, l.span);
        let ra = self.var_value(cx, &r, r.span);
        let (Some((la, fresh)), Some((ra, _))) = (la, ra) else {
            return TExpr::error(span);
        };
        let vop = match op {
            BinaryOp::Add => VarOp::Add,
            BinaryOp::Sub => VarOp::Sub,
            BinaryOp::Mul => VarOp::Mul,
            _ => VarOp::Div,
        };
        // A copy made for this expression alone is computed in place.
        let tmp = match la {
            IrArg::Var(name) if fresh => name,
            la => {
                let tmp = self.new_temp(cx);
                self.emit_set(cx, &[], &tmp, la, span);
                tmp
            }
        };
        self.emit_op(cx, vop, &tmp, ra, span);
        TExpr {
            ty,
            kind: TKind::Var {
                name: tmp,
                scope: None,
            },
            span,
        }
    }

    fn list(&mut self, cx: &mut Ctx, items: &[Expr], expect: Option<&Type>, span: Span) -> TExpr {
        let mut elem = match expect {
            Some(Type::List(t)) => Some((**t).clone()),
            _ => None,
        };
        let mut values = Vec::new();
        let mut opaque = false;
        for it in items {
            let v = self.expr(cx, it, elem.as_ref());
            if v.is_error() {
                return TExpr::error(span);
            }
            match &elem {
                None => elem = Some(v.ty.clone()),
                Some(t) => {
                    if !self.check_assignable(&v, t, it.span) {
                        return TExpr::error(span);
                    }
                }
            }
            match v.kind {
                TKind::Const(val) => values.push(val),
                TKind::Opaque => opaque = true,
                _ => {
                    self.not_const("a list element", it.span);
                    return TExpr::error(span);
                }
            }
        }
        let ty = Type::List(Box::new(elem.unwrap_or(Type::Unit)));
        if opaque {
            TExpr::opaque(ty, span)
        } else {
            TExpr::constant(Value::List(values), ty, span)
        }
    }

    fn index(&mut self, cx: &mut Ctx, base: &Expr, index: &Expr, span: Span) -> TExpr {
        let b = self.expr(cx, base, None);
        let i = self.expr(cx, index, Some(&Type::Int(UnitKind::None)));
        if b.is_error() || i.is_error() {
            return TExpr::error(span);
        }
        let Type::List(elem) = b.ty.clone() else {
            self.error(
                codes::TYPE_MISMATCH,
                format!("cannot index a value of type {}", b.ty),
                span,
            );
            return TExpr::error(span);
        };
        match (&b.kind, &i.kind) {
            (TKind::Const(Value::List(items)), TKind::Const(Value::Int(n))) => {
                match usize::try_from(*n).ok().and_then(|n| items.get(n)) {
                    Some(v) => TExpr::constant(v.clone(), *elem, span),
                    None => {
                        self.error(
                            codes::EVAL,
                            format!("index {n} is out of range (length {})", items.len()),
                            span,
                        );
                        TExpr::error(span)
                    }
                }
            }
            (TKind::Opaque, _) | (_, TKind::Opaque) => TExpr::opaque(*elem, span),
            _ => {
                self.not_const("a list index", span);
                TExpr::error(span)
            }
        }
    }

    // ---- conversions ------------------------------------------------------

    /// Reports E0302/E0303 unless `v` fits `ty`.
    pub fn check_assignable(&mut self, v: &TExpr, ty: &Type, span: Span) -> bool {
        if v.is_error() || (v.is_opaque() && v.ty == Type::Unit) || assignable(&v.ty, ty) {
            return true;
        }
        // A whole number where an enum that takes them is expected
        // (`[[enum]] ints`).
        if let (Type::Int(UnitKind::None), Type::Enum(e)) = (&v.ty, ty)
            && self.data.enums.iter().any(|d| d.name == *e && d.ints)
        {
            return true;
        }
        if is_numeric(&v.ty) && is_numeric(ty) && unit_of(&v.ty) != unit_of(ty) {
            let mut d = Diagnostic::error(
                codes::UNIT_MISMATCH,
                format!("expected {ty}, found {}", v.ty),
                span,
            );
            if let Some(h) = unit_help(v, ty) {
                d = d.with_help(h);
            }
            self.push(d);
        } else {
            self.error(
                codes::TYPE_MISMATCH,
                format!("expected {ty}, found {}", v.ty),
                span,
            );
        }
        false
    }

    /// A value as an effect/trigger argument.
    pub fn arg_of(
        &mut self,
        cx: &mut Ctx,
        v: &TExpr,
        accepts_var: bool,
        span: Span,
    ) -> Option<IrArg> {
        match &v.kind {
            TKind::Error => None,
            TKind::Opaque => Some(IrArg::Const(PdxValue::Ident("?".into()))),
            // A scope parameter while a function body is checked generically.
            TKind::Const(Value::Scope(ScopeVal {
                base: ScopeBase::Opaque,
                ..
            })) => Some(IrArg::Const(PdxValue::Ident("?".into()))),
            TKind::Const(val) => match to_pdx(val, cx.depth()) {
                Some(p) => Some(IrArg::Const(p)),
                None => {
                    self.error(
                        codes::NOT_CONST,
                        format!("a value of type {} cannot be written here", v.ty),
                        span,
                    );
                    None
                }
            },
            TKind::Var { name, scope } => {
                if !accepts_var {
                    self.error(
                        codes::NOT_CONST,
                        "this parameter only accepts a value known at compile time, not a game variable",
                        span,
                    );
                    return None;
                }
                match scope {
                    // Another scope's variable: a parameter reads `var:`
                    // references of the current scope, so it gets a copy.
                    Some(sv) if !sv.chain(cx.depth()).is_empty() => {
                        match self.scoped_var_read(cx, name, sv, span) {
                            (arg @ IrArg::ScopedVar { .. }, _) => {
                                let tmp = self.new_temp(cx);
                                self.emit_set(cx, &[], &tmp, arg, span);
                                Some(IrArg::Var(tmp))
                            }
                            (arg, _) => Some(arg),
                        }
                    }
                    _ => Some(IrArg::Var(name.clone())),
                }
            }
            TKind::Prop { .. } | TKind::GameValue { .. } => {
                if let Some(Err(())) = self.game_read(v) {
                    return None;
                }
                if !accepts_var {
                    self.error(
                        codes::NOT_CONST,
                        "this parameter only accepts a value known at compile time, not a game value",
                        span,
                    );
                    return None;
                }
                // A parameter reads a variable: copy the game value.
                match self.var_value(cx, v, span)? {
                    (arg @ IrArg::GameValue { .. }, _) => {
                        let tmp = self.new_temp(cx);
                        self.emit_set(cx, &[], &tmp, arg, span);
                        Some(IrArg::Var(tmp))
                    }
                    (arg, _) => Some(arg),
                }
            }
            TKind::Cond(_) | TKind::Iter { .. } => {
                self.error(
                    codes::TYPE_MISMATCH,
                    format!("a {} condition cannot be used as a value here", v.ty),
                    span,
                );
                None
            }
        }
    }

    /// A compile-time value as an argument (fields, defaults); E0401 for runtime.
    /// A date literal (`1936.1.1`): its text, of type `Date`; a month or
    /// day out of range is E0613.
    fn date(&mut self, year: u32, month: u32, day: u32, span: Span) -> TExpr {
        if !(1..=9999).contains(&year) || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
            self.error(
                codes::BAD_DATE,
                format!(
                    "`{year}.{month}.{day}` is not a date: write year.month.day, e.g. `1936.1.1`"
                ),
                span,
            );
            return TExpr::error(span);
        }
        TExpr::constant(
            Value::Ident(format!("{year}.{month}.{day}")),
            Type::Date,
            span,
        )
    }

    pub fn const_arg(&mut self, cx: &mut Ctx, v: &TExpr, what: &str) -> Option<IrArg> {
        match &v.kind {
            TKind::Const(_) | TKind::Opaque | TKind::Error => self.arg_of(cx, v, false, v.span),
            _ => {
                self.not_const(what, v.span);
                None
            }
        }
    }

    /// `true` when `v` is compile-time; reports E0401 otherwise.
    pub fn require_const(&mut self, v: &TExpr, what: &str) -> bool {
        match v.kind {
            TKind::Const(_) | TKind::Opaque | TKind::Error => true,
            _ => {
                self.not_const(what, v.span);
                false
            }
        }
    }
}

pub(crate) fn scope_texpr(sv: ScopeVal, span: Span) -> TExpr {
    let ty = sv.ty.clone().map(Type::Scope).unwrap_or(Type::Unit);
    TExpr::constant(Value::Scope(sv), ty, span)
}

pub(crate) fn op_text(op: BinaryOp) -> &'static str {
    match op {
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
    }
}

trait JoinOr {
    fn join_or(self, other: Span) -> Span;
}

impl JoinOr for Span {
    /// Joins spans of the same file; otherwise keeps `other`.
    fn join_or(self, other: Span) -> Span {
        if self.file == other.file {
            self.join(other)
        } else {
            other
        }
    }
}
