//! Classes: compile-time instantiation, single inheritance and pasting an
//! instance's body entries into a declaration body (contract 1 §9.1).

use crate::calls::ParamSpec;
use crate::checker::Checker;
use crate::codes;
use crate::ctx::{Ctx, Mode};
use crate::ids::Register;
use crate::items::{Def, ItemId};
use crate::stmt::Sink;
use crate::value::{Instance, Level, TExpr, render_id_part, value_key};

/// Nesting limit of pasted class instances (contract 1 §9.1).
const MAX_PASTE_DEPTH: usize = 256;
use march_diagnostics::Span;
use march_ir::ir::IrEffect;
use march_syntax::ast::{
    Arg, AssignOp, BodyEntry, BodyEntryKind, ClassEntry, Expr, ExprKind, Stmt, StmtKind,
};
use std::rc::Rc;

impl<'a> Checker<'a> {
    /// Evaluates class arguments (all compile-time) into an instance.
    pub fn instantiate(
        &mut self,
        cx: &mut Ctx,
        class: ItemId,
        args: &[Arg],
        span: Span,
    ) -> Option<Rc<Instance>> {
        let Def::Class(decl) = self.items[class].def else {
            return None;
        };
        let module = self.items[class].module;
        if self.comptime_depth >= 256 {
            self.error(
                codes::COMPTIME_DEPTH,
                "classes nest too deeply (inheritance cycle?)",
                span,
            );
            return None;
        }
        let specs: Vec<ParamSpec> = decl
            .params
            .iter()
            .map(|p| ParamSpec {
                names: vec![p.name.text.clone()],
                required: p.default.is_none(),
            })
            .collect();
        let bound = self.bind_args(&specs, args, &format!("class `{}`", decl.name.text), span)?;
        let saved = cx.enter_mode(Mode::Comptime);
        let mut bindings = Vec::new();
        let mut ok = true;
        for (p, e) in decl.params.iter().zip(bound) {
            let ty = self.resolve_type(module, &p.ty);
            let mut v = match (e, &p.default) {
                (Some(e), _) => self.expr(cx, e, ty.as_ref()),
                (None, Some(d)) => {
                    let mut dcx = Ctx::new(module, Mode::Comptime);
                    self.expr(&mut dcx, d, ty.as_ref())
                }
                (None, None) => TExpr::error(span),
            };
            if let Some(t) = &ty {
                if !self.check_assignable(&v, t, v.span) {
                    ok = false;
                } else if !v.is_error() {
                    v.ty = t.clone();
                }
            }
            if !self.require_const(&v, "a class argument") || v.is_error() {
                ok = false;
            }
            bindings.push((p.name.text.clone(), v));
        }
        cx.leave(saved);
        if !ok {
            return None;
        }
        self.comptime_depth += 1;
        let mut levels = Vec::new();
        if let Some(b) = &decl.base {
            let base = self.lookup_item(module, &b.name.text);
            match base {
                Some(bid) if matches!(self.items[bid].def, Def::Class(_)) => {
                    let mut bcx = Ctx::new(module, Mode::Comptime);
                    for (n, v) in &bindings {
                        bcx.bind(n, v.clone(), false);
                    }
                    match self.instantiate(&mut bcx, bid, &b.args, b.span) {
                        Some(inst) => levels.extend(inst.levels.iter().cloned()),
                        None => {
                            self.comptime_depth -= 1;
                            return None;
                        }
                    }
                }
                _ => {
                    self.error(
                        codes::UNKNOWN_NAME,
                        format!("unknown base class `{}`", b.name.text),
                        b.name.span,
                    );
                    self.comptime_depth -= 1;
                    return None;
                }
            }
        }
        self.comptime_depth -= 1;
        // Class constants see the parameters.
        let mut ccx = Ctx::new(module, Mode::Comptime);
        for (n, v) in &bindings {
            ccx.bind(n, v.clone(), false);
        }
        for e in &decl.entries {
            if let ClassEntry::Const { decl: c, .. } = e {
                let ty = c.ty.as_ref().and_then(|t| self.resolve_type(module, t));
                let v = self.expr(&mut ccx, &c.value, ty.as_ref());
                if let Some(t) = &ty {
                    self.check_assignable(&v, t, c.value.span);
                }
                let v = if self.require_const(&v, "a class constant") {
                    v
                } else {
                    TExpr::error(c.value.span)
                };
                ccx.bind(&c.name.text, v.clone(), false);
                bindings.push((c.name.text.clone(), v));
            }
        }
        let mut id_parts = vec![decl.name.text.clone()];
        let mut key = format!("{class}(");
        for (p, (_, v)) in decl.params.iter().zip(&bindings) {
            let _ = p;
            if let Some(val) = v.value() {
                if let Some(part) = render_id_part(val) {
                    id_parts.push(part);
                }
                key.push_str(&value_key(val));
                key.push(',');
            }
        }
        key.push(')');
        levels.push(Level { class, bindings });
        Some(Rc::new(Instance {
            class,
            name: decl.name.text.clone(),
            key,
            id_parts,
            levels,
        }))
    }

    /// `Class(args)` where body entries are allowed: pastes the instance's
    /// entries (base class first) into `sink`.
    pub fn paste_class(
        &mut self,
        cx: &mut Ctx,
        class: ItemId,
        args: &[Arg],
        span: Span,
        sink: &mut Sink<'_, 'a>,
    ) {
        if let Some(msg) = self.items[class].deprecated.clone() {
            let name = self.items[class].name.clone();
            self.deprecated_use(&name, &msg, span);
        }
        let Some(inst) = self.instantiate(cx, class, args, span) else {
            return;
        };
        // An instance pasting itself (directly or through other classes)
        // with the same arguments never ends.
        if let Some(start) = self
            .pasting
            .iter()
            .position(|(c, k)| *c == inst.class && *k == inst.key)
        {
            let mut names: Vec<String> = self.pasting[start..]
                .iter()
                .map(|(c, _)| self.items[*c].name.clone())
                .collect();
            names.push(inst.name.clone());
            self.push(
                march_diagnostics::Diagnostic::error(
                    codes::CLASS_CYCLE,
                    format!(
                        "class `{}` instantiates itself with the same arguments: {}",
                        inst.name,
                        names.join(" → ")
                    ),
                    span,
                )
                .with_help("instantiate it with other arguments, behind a condition that ends the recursion (`@if(n > 1) { … }`)"),
            );
            return;
        }
        if self.pasting.len() >= MAX_PASTE_DEPTH {
            self.error(
                codes::COMPTIME_DEPTH,
                format!("class instances nest deeper than {MAX_PASTE_DEPTH} (endless recursion?)"),
                span,
            );
            return;
        }
        self.pasting.push((inst.class, inst.key.clone()));
        self.paste_instance(cx, &inst, span, sink);
        self.pasting.pop();
    }

    fn paste_instance(
        &mut self,
        cx: &mut Ctx,
        inst: &Instance,
        span: Span,
        sink: &mut Sink<'_, 'a>,
    ) {
        let saved_module = cx.module;
        let saved_id_module = cx.id_module;
        let saved_inst = cx.instance.len();
        if cx.instance.is_empty() {
            cx.id_module = cx.module;
        }
        cx.instance.extend(inst.id_parts.iter().cloned());
        cx.push_frame();
        let siblings = cx.frames.len() - 1;
        // Sibling declaration names first, so entries can refer to later ones.
        for level in &inst.levels {
            let Def::Class(decl) = self.items[level.class].def else {
                continue;
            };
            cx.module = self.items[level.class].module;
            cx.push_frame();
            for (n, v) in &level.bindings {
                crate::symbols::bind_class_value(cx, decl, n, v.clone());
            }
            for e in &decl.entries {
                if let ClassEntry::Body(b) = e {
                    self.precollect_entry(cx, b, Register::Frame(siblings));
                }
            }
            cx.pop_frame();
        }
        for level in &inst.levels {
            let Def::Class(decl) = self.items[level.class].def else {
                continue;
            };
            cx.module = self.items[level.class].module;
            cx.push_frame();
            for (n, v) in &level.bindings {
                crate::symbols::bind_class_value(cx, decl, n, v.clone());
            }
            for e in &decl.entries {
                if let ClassEntry::Body(b) = e {
                    match sink {
                        Sink::Body(acc) => self.body_entry(cx, b, Some(acc)),
                        Sink::Top => self.body_entry(cx, b, None),
                        Sink::Effects(out) => self.entry_into_effects(cx, b, out),
                        Sink::None => self.error(
                            codes::NOT_ALLOWED,
                            "a class with declarations cannot be used here",
                            span,
                        ),
                    }
                }
            }
            cx.pop_frame();
        }
        cx.pop_frame();
        cx.instance.truncate(saved_inst);
        cx.module = saved_module;
        cx.id_module = saved_id_module;
    }

    /// A class body entry pasted into an effect block.
    fn entry_into_effects(&mut self, cx: &mut Ctx, e: &BodyEntry, out: &mut Vec<IrEffect>) {
        if !self.attrs_active(cx, &e.attrs) {
            return;
        }
        let stmt = match &e.kind {
            BodyEntryKind::Stmt(s) => s.clone(),
            BodyEntryKind::Field { key, value } => Stmt {
                attrs: Vec::new(),
                kind: StmtKind::Assign {
                    target: Expr {
                        kind: ExprKind::Path(vec![key.clone()]),
                        span: key.span,
                    },
                    op: AssignOp::Assign,
                    value: value.clone(),
                },
                span: e.span,
            },
            BodyEntryKind::ClauseOrCall { name, args } => Stmt {
                attrs: Vec::new(),
                kind: StmtKind::Expr(Expr {
                    kind: ExprKind::Call {
                        callee: Box::new(Expr {
                            kind: ExprKind::Path(vec![name.clone()]),
                            span: name.span,
                        }),
                        args: args.clone(),
                    },
                    span: e.span,
                }),
                span: e.span,
            },
            BodyEntryKind::CondGroup(g) => {
                if self.group_active(cx, &g.cond) {
                    for c in &g.contents {
                        self.entry_into_effects(cx, c, out);
                    }
                }
                return;
            }
            _ => {
                self.error(
                    codes::NOT_ALLOWED,
                    "only statements can be pasted into an effect block",
                    e.span,
                );
                return;
            }
        };
        let saved = cx.enter_mode(Mode::Effect);
        self.exec_stmt(cx, &stmt, &mut Sink::Effects(out));
        cx.leave(saved);
    }
}
