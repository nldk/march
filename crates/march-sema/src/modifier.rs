//! Modifier blocks (`block x: modifier` in a construct schema): `name =
//! value` entries checked against the pack's `[[modifier]]` data
//! (contract 2 §4.8) and written with their game names.

use crate::checker::Checker;
use crate::codes;
use crate::ctx::{Ctx, Mode};
use march_gamepack::data::{ModifierDef, ParamType, ParamUnit, camel_case};
use march_ir::ir::{IrArg, IrModifier};
use march_ir::types::{Type, UnitKind};
use march_pdx::PdxValue;
use march_syntax::ast::{AssignOp, ExprKind, Stmt, StmtKind};
use std::collections::HashSet;

/// The MARCH type a modifier's value must have.
pub(crate) fn modifier_type(m: &ModifierDef) -> Type {
    let unit = match m.unit {
        Some(ParamUnit::Percent) => UnitKind::Percent,
        Some(ParamUnit::Days) => UnitKind::Days,
        None => UnitKind::None,
    };
    match m.ty {
        Some(ParamType::Bool) => Type::Bool,
        Some(ParamType::Int) => Type::Int(unit),
        _ => Type::Fixed(unit),
    }
}

impl<'a> Checker<'a> {
    /// The entries of a modifier block, in source order.
    pub(crate) fn modifier_block(&mut self, cx: &mut Ctx, stmts: &[Stmt]) -> Vec<IrModifier> {
        let mut out = Vec::new();
        let mut seen = HashSet::new();
        self.modifier_stmts(cx, stmts, &mut out, &mut seen);
        out
    }

    fn modifier_stmts(
        &mut self,
        cx: &mut Ctx,
        stmts: &[Stmt],
        out: &mut Vec<IrModifier>,
        seen: &mut HashSet<String>,
    ) {
        for s in stmts {
            if !self.attrs_active(cx, &s.attrs) {
                continue;
            }
            match &s.kind {
                StmtKind::Assign {
                    target,
                    op: AssignOp::Assign,
                    value,
                } => {
                    let ExprKind::Path(path) = &target.kind else {
                        self.not_a_modifier_entry(s);
                        continue;
                    };
                    let [name] = path.as_slice() else {
                        self.not_a_modifier_entry(s);
                        continue;
                    };
                    let Some(def) = self.modifier_def(&name.text, name.span) else {
                        continue;
                    };
                    if !seen.insert(def.game_name.clone()) {
                        self.error(
                            codes::NOT_ALLOWED,
                            format!("modifier `{}` is set twice", name.text),
                            s.span,
                        );
                        continue;
                    }
                    let ty = modifier_type(&def);
                    let saved = cx.enter_mode(Mode::Comptime);
                    let v = self.expr(cx, value, Some(&ty));
                    cx.leave(saved);
                    if !self.check_assignable(&v, &ty, value.span) {
                        continue;
                    }
                    let Some(IrArg::Const(value)) = self.const_arg(cx, &v, "a modifier value")
                    else {
                        continue;
                    };
                    let value = match (&ty, value) {
                        (Type::Bool, PdxValue::Ident(b)) => PdxValue::Int((b == "yes").into()),
                        (_, v) => v,
                    };
                    out.push(IrModifier::Set {
                        game_name: def.game_name.clone(),
                        value,
                        span: s.span,
                    });
                }
                StmtKind::Raw(r) => {
                    let text = self.raw_text(cx, r);
                    out.push(IrModifier::Raw { text, span: s.span });
                }
                StmtKind::CondGroup(g) => {
                    if self.group_active(cx, &g.cond) {
                        self.modifier_stmts(cx, &g.contents, out, seen);
                    }
                }
                _ => self.not_a_modifier_entry(s),
            }
        }
    }

    fn not_a_modifier_entry(&mut self, s: &Stmt) {
        self.error(
            codes::NOT_ALLOWED,
            "a modifier block takes only `modifier = value` entries",
            s.span,
        );
    }

    /// The `[[modifier]]` named `name` in MARCH; E0611 otherwise.
    pub(crate) fn modifier_def(
        &mut self,
        name: &str,
        span: march_diagnostics::Span,
    ) -> Option<ModifierDef> {
        let mods = &self.data.modifiers;
        if let Some(m) = mods.iter().find(|m| m.march_name == name) {
            return Some(m.clone());
        }
        let similar = mods
            .iter()
            .find(|m| m.game_name == name || camel_case(&m.game_name) == name)
            .map(|m| m.march_name.clone());
        let mut d = march_diagnostics::Diagnostic::error(
            codes::UNKNOWN_MODIFIER,
            format!("unknown modifier `{name}`"),
            span,
        );
        d = match similar {
            Some(m) => d.with_help(format!("in MARCH this modifier is written `{m}`")),
            None => d.with_help(
                "modifiers come from the game pack data; run `march pack sync` to load \
                 every modifier of the installed game, or write it in `paradox { … }`",
            ),
        };
        self.push(d);
        None
    }
}
