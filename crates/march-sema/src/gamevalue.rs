//! Game values read like variables (contract 1 §5.3, contract 2 §4.7):
//! properties linked to a game value (`stability`) and `[[value]]` members
//! (`armyExperience`), in arithmetic, variables and comparisons.
//!
//! Where the game reads a variable (variable effects, variable comparisons)
//! a game value is written as it is (`IrArg::GameValue`): `stability`,
//! `BEL.stability`, `PREV.industrial_complex_level`. A scope that needs
//! links (`capital.…`) or a deep `PREV` chain is entered and the value
//! copied into a temporary there. Effect parameters always get a copy.
//!
//! Temporaries: in effect context, global variables set before the
//! statement (`cx.pre`); in a condition, trigger-side temporary variables
//! (`IrTrigger::SetTemp`/`TempOp`, collected in `cx.pre_t`) that the
//! comparison consuming them puts in front of itself, so the game computes
//! them in order inside the same trigger.

use crate::checker::Checker;
use crate::codes;
use crate::cond::and_all;
use crate::ctx::{Ctx, Mode};
use crate::value::{ScopeBase, ScopeVal, TExpr, TKind, wrap_effects, wrap_trigger};
use march_diagnostics::Span;
use march_ir::ir::{IrArg, IrEffect, IrScopeRef, IrTrigger, VarOp};
use march_pdx::PdxOp;

/// `sv` as the scope part of a game value read at `depth`: `Some(None)` for
/// the current scope, `Some(Some(keyword))` for `PREV`/`ROOT`/`FROM`/a
/// literal, `None` when the scope must be entered (links, deeper `PREV`).
pub(crate) fn value_scope(sv: &ScopeVal, depth: i32) -> Option<Option<IrScopeRef>> {
    if !sv.links.is_empty() {
        return None;
    }
    match &sv.base {
        ScopeBase::Current(d) if *d == depth => Some(None),
        ScopeBase::Current(d) if *d == depth - 1 => Some(Some(IrScopeRef::Prev)),
        ScopeBase::Current(_) => None,
        ScopeBase::Root => Some(Some(IrScopeRef::Root)),
        ScopeBase::From => Some(Some(IrScopeRef::From)),
        ScopeBase::Literal(id) => Some(Some(IrScopeRef::Literal(id.clone()))),
        ScopeBase::Opaque => Some(None),
    }
}

impl<'a> Checker<'a> {
    /// Conditions compute with trigger-side temporaries.
    pub(crate) fn in_condition(cx: &Ctx) -> bool {
        cx.mode == Mode::Trigger || cx.cond
    }

    /// A temporary for the current context (registered as a temporary).
    pub(crate) fn new_temp(&mut self, cx: &Ctx) -> String {
        if Self::in_condition(cx) {
            self.temp_local()
        } else {
            self.temp()
        }
    }

    /// `name = value` in `chain`: an effect before the statement, or a
    /// trigger in front of the condition.
    pub(crate) fn emit_set(
        &mut self,
        cx: &mut Ctx,
        chain: &[IrScopeRef],
        name: &str,
        value: IrArg,
        span: Span,
    ) {
        let name = name.to_owned();
        if Self::in_condition(cx) {
            let t = IrTrigger::SetTemp { name, value, span };
            cx.pre_t.push(wrap_trigger(chain, t, span));
        } else {
            let e = IrEffect::SetVar { name, value, span };
            cx.pre.extend(wrap_effects(chain, vec![e], span));
        }
    }

    /// `name op= value` in the current scope.
    pub(crate) fn emit_op(
        &mut self,
        cx: &mut Ctx,
        op: VarOp,
        name: &str,
        value: IrArg,
        span: Span,
    ) {
        let name = name.to_owned();
        if Self::in_condition(cx) {
            cx.pre_t.push(IrTrigger::TempOp {
                op,
                name,
                value,
                span,
            });
        } else {
            cx.pre.push(IrEffect::VarOp {
                op,
                name,
                value,
                span,
            });
        }
    }

    /// The game value behind a property or value read, with its scope.
    /// `None` for other values; E0309 (`Some(Err)`) for a property with no
    /// game value.
    pub(crate) fn game_read(&mut self, v: &TExpr) -> Option<Result<(ScopeVal, String), ()>> {
        match &v.kind {
            TKind::Prop { scope, prop } => {
                let pd = &self.data.properties[*prop];
                Some(match &pd.value {
                    Some(g) => Ok((scope.clone(), g.clone())),
                    None => {
                        let name = pd.name.clone();
                        self.error(
                            codes::RUNTIME_MATH,
                            format!(
                                "`{name}` has no game value MARCH can read: the game pack links none \
                                 to this property, so it can only be used where its effect or \
                                 trigger works (`{name} += …`, comparisons with a constant)"
                            ),
                            v.span,
                        );
                        Err(())
                    }
                })
            }
            TKind::GameValue { scope, value } => Some(Ok((
                scope.clone(),
                self.data.values[*value].game_name.clone(),
            ))),
            _ => None,
        }
    }

    /// `v` where the game reads a variable: game values as they are (or a
    /// copy made in their scope), anything else as an argument. The flag
    /// tells whether the result is a fresh temporary nothing else reads.
    pub(crate) fn var_value(
        &mut self,
        cx: &mut Ctx,
        v: &TExpr,
        span: Span,
    ) -> Option<(IrArg, bool)> {
        if let TKind::Var {
            name,
            scope: Some(sv),
        } = &v.kind
            && !sv.chain(cx.depth()).is_empty()
        {
            return Some(self.scoped_var_read(cx, name, sv, span));
        }
        match self.game_read(v) {
            None => self.arg_of(cx, v, true, span).map(|a| (a, false)),
            Some(Err(())) => None,
            Some(Ok((sv, name))) => match value_scope(&sv, cx.depth()) {
                Some(scope) => Some((IrArg::GameValue { name, scope }, false)),
                None => {
                    let tmp = self.new_temp(cx);
                    let chain = sv.chain(cx.depth());
                    let value = IrArg::GameValue { name, scope: None };
                    self.emit_set(cx, &chain, &tmp, value, span);
                    Some((IrArg::Var(tmp), true))
                }
            },
        }
    }

    /// The variable `name` of the scope `sv` (not the current one) where
    /// the game reads a variable: `BEL.m__x` / `ROOT.m__x` (as vanilla
    /// reads other scopes' variables), or, behind links or a deep `PREV`
    /// chain, a copy made inside that scope (`capital_scope = {
    /// set_variable = { t = m__x } }`). The flag is as in
    /// [`Checker::var_value`].
    pub(crate) fn scoped_var_read(
        &mut self,
        cx: &mut Ctx,
        name: &str,
        sv: &ScopeVal,
        span: Span,
    ) -> (IrArg, bool) {
        let name = name.to_owned();
        match value_scope(sv, cx.depth()) {
            Some(Some(scope)) => (IrArg::ScopedVar { name, scope }, false),
            Some(None) => (IrArg::Var(name), false),
            None => {
                let tmp = self.new_temp(cx);
                let chain = sv.chain(cx.depth());
                self.emit_set(cx, &chain, &tmp, IrArg::Var(name), span);
                (IrArg::Var(tmp), true)
            }
        }
    }

    /// `arg` made readable in another scope: constants, global variables
    /// (temporaries, runtime function arguments) and trigger-side
    /// temporaries (never tied to a scope) as they are, game values and
    /// scope variables copied into a temporary.
    pub(crate) fn scope_safe(&mut self, cx: &mut Ctx, arg: IrArg, span: Span) -> IrArg {
        let global = |name: &str| {
            self.pack
                .global_variable_prefix()
                .is_some_and(|p| name.starts_with(p))
        };
        match &arg {
            IrArg::Const(_) | IrArg::Block(_) => arg,
            IrArg::Var(name) if global(name) || self.temporaries.contains(name) => arg,
            _ => {
                let tmp = self.new_temp(cx);
                self.emit_set(cx, &[], &tmp, arg, span);
                IrArg::Var(tmp)
            }
        }
    }

    /// Takes the setup triggers collected since `mark` and puts them in
    /// front of `t`.
    pub(crate) fn with_setup(&mut self, cx: &mut Ctx, mark: usize, t: IrTrigger) -> IrTrigger {
        if cx.pre_t.len() <= mark {
            return t;
        }
        let mut parts: Vec<IrTrigger> = cx.pre_t.drain(mark..).collect();
        parts.push(t);
        and_all(parts)
    }

    /// `l op r` where `l` is a game value read and the pack's trigger cannot
    /// be used: the game's variable comparison on the value.
    pub(crate) fn game_compare(
        &mut self,
        cx: &mut Ctx,
        sv: &ScopeVal,
        name: String,
        op: PdxOp,
        r: &TExpr,
        span: Span,
    ) -> Option<IrTrigger> {
        let depth = cx.depth();
        let constant = matches!(r.kind, TKind::Const(_) | TKind::Opaque);
        match value_scope(sv, depth) {
            Some(scope) => {
                let (value, _) = self.var_value(cx, r, span)?;
                Some(IrTrigger::CompareGameValue {
                    name,
                    scope,
                    op,
                    value,
                    span,
                })
            }
            // A constant can be compared inside the scope.
            None if constant => {
                let (value, _) = self.var_value(cx, r, span)?;
                let t = IrTrigger::CompareGameValue {
                    name,
                    scope: None,
                    op,
                    value,
                    span,
                };
                Some(wrap_trigger(&sv.chain(depth), t, span))
            }
            // A runtime right side is read here: copy the left side out.
            None => {
                let (value, _) = self.var_value(cx, r, span)?;
                let tmp = self.new_temp(cx);
                let read = IrArg::GameValue { name, scope: None };
                self.emit_set(cx, &sv.chain(depth), &tmp, read, span);
                Some(IrTrigger::CompareVar {
                    name: tmp,
                    op,
                    value,
                    span,
                })
            }
        }
    }
}
