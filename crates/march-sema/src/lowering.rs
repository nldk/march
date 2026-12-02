//! `lower with comptime fn path`: the pack's lowering function receives the
//! declaration as a `Decl` value and returns `Lowered` (contract 1 §8.4).
//!
//! In pack `lib/` code:
//! - `decl.id`, `decl.keyword`, `decl.scope`, `decl.target` (Strings; empty
//!   when absent), `decl.children` (`List<Decl>`);
//! - `decl.field("name")` the field's Paradox text (String fields: their
//!   localisation key), `decl.has("name")` whether a field/clause/block is
//!   set, `decl.block("name")` a block's Paradox script, `decl.clause("name")`
//!   a trigger clause's script (refs clauses: the IDs, space-separated);
//! - `Lowered(path, text)` one output file; `a + b` combines outputs;
//! - `paradox { … }` evaluates to its text (a String) in compile-time code.

use crate::checker::Checker;
use crate::codes;
use crate::ctx::{Ctx, Mode};
use crate::items::Owner;
use crate::value::{DeclVal, TExpr, TKind, Value};
use march_codegen::{Item, LowerCtx, lower_arg, lower_effects, lower_trigger};
use march_diagnostics::Span;
use march_ir::ir::{IrBlock, IrClause, IrDecl, IrEffect, IrLoc, IrTrigger, RefExpr};
use march_ir::types::Type;
use march_ir::{LoweringOutput, OutputFile};
use march_pdx::{PdxNode, PdxValue, write_script};
use std::rc::Rc;

pub(crate) const DECL_TYPE: &str = "Decl";
pub(crate) const LOWERED_TYPE: &str = "Lowered";

fn str_val(s: String, span: Span) -> TExpr {
    TExpr::constant(Value::Str(s), Type::String, span)
}

fn refs_text(r: &RefExpr, out: &mut Vec<String>) {
    match r {
        RefExpr::Id(id) => out.push(id.clone()),
        RefExpr::And(v) | RefExpr::Or(v) => v.iter().for_each(|x| refs_text(x, out)),
    }
}

fn value_text(v: &PdxValue) -> String {
    match v {
        PdxValue::Block(_) | PdxValue::Raw(_) => {
            write_script(&[PdxNode::bare(v.clone())]).trim().to_owned()
        }
        PdxValue::Ident(s) => s.clone(),
        PdxValue::Str(s) => march_pdx::quote(s),
        PdxValue::Int(i) => i.to_string(),
        PdxValue::Fixed(f) => f.to_string(),
    }
}

impl<'a> Checker<'a> {
    /// `decl.<field>` on a `Decl` value.
    pub fn decl_member(&mut self, d: &DeclVal, name: &str, span: Span) -> TExpr {
        let decl = &d.decl;
        match name {
            "id" => str_val(decl.generated_id.clone(), span),
            "keyword" => str_val(decl.construct.clone(), span),
            "scope" => str_val(decl.for_scope.clone().unwrap_or_default(), span),
            "target" => str_val(
                match &decl.for_target {
                    Some(march_ir::ir::IrScopeRef::Literal(t)) => t.clone(),
                    _ => String::new(),
                },
                span,
            ),
            "children" => TExpr::constant(
                Value::List(
                    decl.children
                        .iter()
                        .map(|c| {
                            Value::Decl(Rc::new(DeclVal {
                                decl: c.clone(),
                                loc: d.loc.clone(),
                            }))
                        })
                        .collect(),
                ),
                Type::List(Box::new(Type::Class(DECL_TYPE.into()))),
                span,
            ),
            other => {
                self.error(
                    codes::UNKNOWN_NAME,
                    format!("`Decl` has no field `{other}` (fields: id, keyword, scope, target, children)"),
                    span,
                );
                TExpr::error(span)
            }
        }
    }

    /// `decl.field(…)`, `has`, `block`, `clause`.
    pub fn decl_method(&mut self, d: &DeclVal, name: &str, arg: &str, span: Span) -> TExpr {
        let decl = &d.decl;
        let ctx = LowerCtx::from_pack(self.pack);
        match name {
            "has" => TExpr::constant(
                Value::Bool(
                    decl.fields.contains_key(arg)
                        || decl.clauses.contains_key(arg)
                        || decl.blocks.contains_key(arg),
                ),
                Type::Bool,
                span,
            ),
            "field" => match decl.fields.get(arg) {
                Some(t) => str_val(value_text(&lower_arg(&t.node, &ctx)), span),
                None => str_val(String::new(), span),
            },
            "block" => {
                let text = match decl.blocks.get(arg) {
                    Some(IrBlock::Effect(e)) => {
                        self.mark_external_effects(e);
                        write_script(&lower_effects(e, &ctx))
                    }
                    Some(IrBlock::Trigger(t)) => {
                        self.mark_external_trigger(t);
                        write_script(&lower_trigger(t, &ctx))
                    }
                    Some(IrBlock::Modifiers(m)) => write_script(&march_codegen::lower_modifiers(m)),
                    Some(IrBlock::Entries(e)) => {
                        write_script(&march_codegen::lower_entries(e, &ctx))
                    }
                    None => String::new(),
                };
                str_val(text.trim_end().to_owned(), span)
            }
            "clause" => {
                let text = match decl.clauses.get(arg) {
                    Some(IrClause::Trigger(t)) => {
                        self.mark_external_trigger(t);
                        write_script(&lower_trigger(t, &ctx)).trim_end().to_owned()
                    }
                    Some(IrClause::Refs(r)) => {
                        let mut ids = Vec::new();
                        refs_text(r, &mut ids);
                        ids.join(" ")
                    }
                    None => String::new(),
                };
                str_val(text, span)
            }
            other => {
                self.error(
                    codes::UNKNOWN_NAME,
                    format!("`Decl` has no method `{other}` (methods: field, has, block, clause)"),
                    span,
                );
                TExpr::error(span)
            }
        }
    }

    /// Functions referenced from text code generation cannot see must be
    /// emitted as scripted effects/triggers.
    fn mark_external(&mut self, name: &str) {
        if let Some(f) = self.out_fns.iter_mut().find(|f| f.name == name) {
            f.external_uses += 1;
        }
    }

    fn mark_external_effects(&mut self, effects: &[IrEffect]) {
        for e in effects {
            match e {
                IrEffect::CallScripted { name, .. } => self.mark_external(&name.clone()),
                IrEffect::If {
                    cond, then, els, ..
                } => {
                    self.mark_external_trigger(cond);
                    self.mark_external_effects(then);
                    self.mark_external_effects(els);
                }
                IrEffect::Scoped { body, .. } => self.mark_external_effects(body),
                IrEffect::Iterate { filter, body, .. } => {
                    if let Some(f) = filter {
                        self.mark_external_trigger(f);
                    }
                    self.mark_external_effects(body);
                }
                _ => {}
            }
        }
    }

    fn mark_external_trigger(&mut self, t: &IrTrigger) {
        match t {
            IrTrigger::CallScripted { name, .. } => self.mark_external(&name.clone()),
            IrTrigger::And(v) | IrTrigger::Or(v) => {
                for x in v {
                    self.mark_external_trigger(x);
                }
            }
            IrTrigger::Not(x)
            | IrTrigger::Scoped { body: x, .. }
            | IrTrigger::Any { body: x, .. } => self.mark_external_trigger(x),
            _ => {}
        }
    }

    /// Runs `lower with comptime fn path` for a top-level declaration.
    pub fn comptime_lower(&mut self, path: &str, decl: IrDecl, loc: Vec<IrLoc>) {
        let span = decl.span;
        let name = path.rsplit('.').next().unwrap_or(path);
        let module_part = path.rsplit_once('.').map(|(m, _)| m);
        let fid = (0..self.fns.len()).find(|&i| {
            let f = &self.fns[i];
            let m = &self.modules[f.module];
            f.name == name
                && f.owner == Owner::Free
                && m.is_pack
                && module_part.is_none_or(|p| m.path == p || m.path.ends_with(&format!(".{p}")))
        });
        let Some(fid) = fid else {
            self.error(
                codes::LOWERING,
                format!("the game pack has no lowering function `{path}`"),
                span,
            );
            return;
        };
        let f = &self.fns[fid];
        if f.decl.params.len() != 1 || f.decl.kind != march_syntax::ast::FnKind::Comptime {
            let fspan = f.decl.name.span;
            self.error(
                codes::LOWERING,
                format!(
                    "lowering function `{path}` must be `comptime fn {name}(decl: Decl) -> Lowered`"
                ),
                fspan,
            );
            return;
        }
        let param = f.decl.params[0].name.text.clone();
        let arg = TExpr::constant(
            Value::Decl(Rc::new(DeclVal {
                decl,
                loc: loc.clone(),
            })),
            Type::Class(DECL_TYPE.into()),
            span,
        );
        let module = f.module;
        let mut cx = Ctx::new(module, Mode::Comptime);
        let v = self.eval_comptime_fn(&mut cx, fid, vec![(param, arg)], None, span);
        match v.kind {
            TKind::Const(Value::Lowered(out)) => self.out_items.push(Item::Lowered {
                output: (*out).clone(),
                loc,
                span,
            }),
            TKind::Error => {}
            _ => self.error(
                codes::LOWERING,
                format!(
                    "lowering function `{path}` must return `Lowered`, returned {}",
                    v.ty
                ),
                span,
            ),
        }
    }

    /// `Lowered(path, text)`.
    pub fn builtin_lowered(
        &mut self,
        cx: &mut Ctx,
        args: &[march_syntax::ast::Arg],
        span: Span,
    ) -> TExpr {
        if args.len() != 2 || args.iter().any(|a| a.name.is_some()) {
            self.error(
                codes::BAD_ARGS,
                "`Lowered(path, text)` takes an output path and the script text",
                span,
            );
            return TExpr::error(span);
        }
        let saved = cx.enter_mode(Mode::Comptime);
        let p = self.expr(cx, &args[0].value, Some(&Type::String));
        let t = self.expr(cx, &args[1].value, Some(&Type::String));
        cx.leave(saved);
        match (&p.kind, &t.kind) {
            (TKind::Const(Value::Str(path)), TKind::Const(Value::Str(text))) => {
                let out = LoweringOutput {
                    files: vec![OutputFile {
                        path: path.clone(),
                        nodes: vec![PdxNode::raw(text.clone())],
                    }],
                    loc: Vec::new(),
                    patches: Vec::new(),
                };
                TExpr::constant(
                    Value::Lowered(Rc::new(out)),
                    Type::Class(LOWERED_TYPE.into()),
                    span,
                )
            }
            (TKind::Opaque, _) | (_, TKind::Opaque) => {
                TExpr::opaque(Type::Class(LOWERED_TYPE.into()), span)
            }
            (TKind::Error, _) | (_, TKind::Error) => TExpr::error(span),
            _ => {
                self.error(
                    codes::TYPE_MISMATCH,
                    "`Lowered` takes two compile-time Strings",
                    span,
                );
                TExpr::error(span)
            }
        }
    }
}
