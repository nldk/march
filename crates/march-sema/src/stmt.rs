//! Statements. One executor with two modes: in effect mode statements become
//! IR effects; in comptime mode control flow runs while compiling and
//! anything else (effects, declarations) is emitted into the enclosing
//! [`Sink`].

use crate::checker::Checker;
use crate::codes;
use crate::ctx::{Ctx, Mode};
use crate::decl::BodyAcc;
use crate::filter::FilterRun;
use crate::symbols::DefKind;
use crate::types::fold_arith;
use crate::value::{ScopeVal, TExpr, TKind, Value, wrap_effects};
use march_codegen::negate_arg;
use march_gamepack::data::Sugar;
use march_ir::construct::BodyCtx;
use march_ir::ir::{IrArg, IrEffect, VarOp};
use march_ir::types::{Type, UnitKind};
use march_pdx::PdxValue;
use march_syntax::ast::{AssignOp, BinaryOp, Block, Expr, ExprKind, Ident, Stmt, StmtKind};

/// Iteration limit of compile-time loops.
const LOOP_LIMIT: u32 = 100_000;

/// Where emitted things go.
pub(crate) enum Sink<'s, 'a> {
    /// Nothing may be emitted (comptime fn bodies).
    None,
    Effects(&'s mut Vec<IrEffect>),
    /// A declaration body being built.
    Body(&'s mut BodyAcc<'a>),
    /// Top level: declarations become top-level items.
    Top,
}

pub(crate) enum Flow {
    Next,
    Return(Option<TExpr>, march_diagnostics::Span),
}

fn flush(cx: &mut Ctx, out: &mut Vec<IrEffect>) {
    out.append(&mut cx.pre);
}

impl<'a> Checker<'a> {
    pub fn exec_block(&mut self, cx: &mut Ctx, stmts: &[Stmt], sink: &mut Sink<'_, 'a>) -> Flow {
        cx.push_frame();
        for s in stmts {
            if let Flow::Return(v, sp) = self.exec_stmt(cx, s, sink) {
                cx.pop_frame();
                return Flow::Return(v, sp);
            }
        }
        cx.pop_frame();
        Flow::Next
    }

    /// Runs statements in effect mode into a new list.
    pub fn effect_block(&mut self, cx: &mut Ctx, stmts: &[Stmt]) -> Vec<IrEffect> {
        let mut out = Vec::new();
        self.exec_block(cx, stmts, &mut Sink::Effects(&mut out));
        out
    }

    pub fn exec_comptime_top(&mut self, cx: &mut Ctx, stmts: &[Stmt]) {
        let saved = cx.enter_mode(Mode::Comptime);
        self.exec_block(cx, stmts, &mut Sink::Top);
        cx.leave(saved);
    }

    pub fn exec_stmt(&mut self, cx: &mut Ctx, s: &Stmt, sink: &mut Sink<'_, 'a>) -> Flow {
        if !self.attrs_active(cx, &s.attrs) {
            return Flow::Next;
        }
        match cx.mode {
            Mode::Comptime => self.comptime_stmt(cx, s, sink),
            Mode::Effect => match sink {
                Sink::Effects(out) => self.effect_stmt(cx, s, out),
                Sink::Body(acc) => {
                    let mut out = std::mem::take(&mut acc.body_effects);
                    let f = self.effect_stmt(cx, s, &mut out);
                    acc.body_effects = out;
                    f
                }
                _ => {
                    self.error(
                        codes::NOT_ALLOWED,
                        "statements are not allowed here",
                        s.span,
                    );
                    Flow::Next
                }
            },
            Mode::Trigger => {
                self.error(
                    codes::TRIGGER_STMT,
                    "only conditions are allowed in a trigger context",
                    s.span,
                );
                Flow::Next
            }
        }
    }

    // ---- effect mode ------------------------------------------------------

    fn effect_stmt(&mut self, cx: &mut Ctx, s: &Stmt, out: &mut Vec<IrEffect>) -> Flow {
        match &s.kind {
            StmtKind::Let { name, ty, value } => {
                let ty = ty.as_ref().and_then(|t| self.resolve_type(cx.module, t));
                let mut v = self.expr(cx, value, ty.as_ref());
                if let Some(t) = &ty {
                    self.check_assignable(&v, t, value.span);
                }
                // `let` holds the value of now: a game value is copied.
                if matches!(v.kind, TKind::Prop { .. } | TKind::GameValue { .. })
                    && crate::value::is_numeric(&v.ty)
                    && let Some(Ok(_)) = self.game_read(&v)
                {
                    let name = match self.var_value(cx, &v, value.span) {
                        Some((IrArg::Var(tmp), true)) => Some(tmp),
                        Some((arg, _)) => {
                            let tmp = self.new_temp(cx);
                            self.emit_set(cx, &[], &tmp, arg, value.span);
                            Some(tmp)
                        }
                        None => None,
                    };
                    v = match name {
                        Some(name) => TExpr {
                            ty: v.ty.clone(),
                            kind: TKind::Var { name, scope: None },
                            span: v.span,
                        },
                        None => TExpr::error(v.span),
                    };
                }
                flush(cx, out);
                self.bind_local(cx, name, v, false, DefKind::Local { mutable: false });
            }
            StmtKind::Var { name, ty, value } => {
                let ty = ty.as_ref().and_then(|t| self.resolve_type(cx.module, t));
                let v = self.expr(cx, value, ty.as_ref());
                if let Some(t) = &ty {
                    self.check_assignable(&v, t, value.span);
                }
                let var_ty = ty.unwrap_or_else(|| v.ty.clone());
                let bound = match &v.kind {
                    TKind::Const(_)
                    | TKind::Var { .. }
                    | TKind::Prop { .. }
                    | TKind::GameValue { .. } => {
                        let var = format!("{}_{}", self.temp(), name.text);
                        self.temporaries.insert(var.clone());
                        match self.var_value(cx, &v, value.span).map(|(a, _)| a) {
                            Some(arg) => {
                                let arg = match arg {
                                    IrArg::Const(PdxValue::Ident(b)) if var_ty == Type::Bool => {
                                        IrArg::Const(PdxValue::Int(i64::from(b == "yes")))
                                    }
                                    other => other,
                                };
                                flush(cx, out);
                                out.push(self.effect_set(var.clone(), arg, s.span));
                                TExpr {
                                    ty: var_ty,
                                    kind: TKind::Var {
                                        name: var,
                                        scope: None,
                                    },
                                    span: name.span,
                                }
                            }
                            None => TExpr::error(name.span),
                        }
                    }
                    TKind::Opaque => TExpr::opaque(var_ty, name.span),
                    TKind::Error => TExpr::error(name.span),
                    _ => {
                        self.error(
                            codes::RUNTIME_MATH,
                            "only numbers and Bools can be stored in a `var`",
                            value.span,
                        );
                        TExpr::error(name.span)
                    }
                };
                flush(cx, out);
                self.bind_local(cx, name, bound, true, DefKind::Local { mutable: true });
            }
            StmtKind::Assign { target, op, value } => {
                self.assign(cx, target, *op, value, s.span);
                flush(cx, out);
            }
            StmtKind::Expr(e) => {
                if let Some(class) = self.class_callee(cx, e) {
                    let ExprKind::Call { args, .. } = &e.kind else {
                        unreachable!()
                    };
                    self.paste_class(cx, class, args, e.span, &mut Sink::Effects(out));
                    return Flow::Next;
                }
                let v = self.expr(cx, e, None);
                flush(cx, out);
                if matches!(v.kind, TKind::Cond(_)) {
                    self.error(
                        codes::WRONG_CONTEXT,
                        "a condition is not a statement; use it in `if (…)` or a trigger block",
                        e.span,
                    );
                }
            }
            StmtKind::If { branches, els } => self.effect_if(cx, branches, els.as_ref(), out),
            StmtKind::For {
                var,
                iter,
                filter,
                body,
            } => self.effect_for(cx, var, iter, filter.as_ref(), body, out, s.span),
            StmtKind::While { .. } => self.error(
                codes::COMPTIME_ONLY,
                "`while` only runs at compile time; use it inside `comptime { }` or a `comptime fn`",
                s.span,
            ),
            StmtKind::Return(v) => {
                if let Some(v) = v {
                    self.error(
                        codes::EFFECT_RETURNS,
                        "effects cannot return a value (the game has no return values)",
                        v.span,
                    );
                }
                return Flow::Return(None, s.span);
            }
            StmtKind::Raw(r) => {
                let text = self.raw_text(cx, r);
                out.push(IrEffect::Raw { text, span: r.span });
            }
            StmtKind::Decl(g) => self.error(
                codes::NOT_ALLOWED,
                format!("a `{}` declaration is not allowed in an effect block", g.keyword.text),
                g.span,
            ),
            StmtKind::Comptime(b) => {
                let saved = cx.enter_mode(Mode::Comptime);
                self.exec_block(cx, &b.stmts, &mut Sink::Effects(out));
                cx.leave(saved);
            }
            StmtKind::CondGroup(g) => {
                if self.group_active(cx, &g.cond) {
                    for s in &g.contents {
                        if let Flow::Return(v, sp) = self.exec_stmt(cx, s, &mut Sink::Effects(out)) {
                            return Flow::Return(v, sp);
                        }
                    }
                }
            }
        }
        Flow::Next
    }

    fn effect_if(
        &mut self,
        cx: &mut Ctx,
        branches: &[(Expr, Block)],
        els: Option<&Block>,
        out: &mut Vec<IrEffect>,
    ) {
        let mut chain = Vec::new();
        let mut else_body = None;
        for (c, block) in branches {
            let mark = cx.pre_t.len();
            let v = self.cond_value(cx, c);
            flush(cx, out);
            match &v.kind {
                TKind::Const(Value::Bool(true)) => {
                    cx.pre_t.truncate(mark);
                    else_body = Some(self.effect_block(cx, &block.stmts));
                    break;
                }
                TKind::Const(Value::Bool(false)) => cx.pre_t.truncate(mark),
                _ => {
                    // Temporaries the condition computes come first in it.
                    let t = self.cond_of(cx, v);
                    let t = self.with_setup(cx, mark, t);
                    let body = self.effect_block(cx, &block.stmts);
                    chain.push((t, body, c.span));
                }
            }
        }
        if else_body.is_none()
            && let Some(b) = els
        {
            else_body = Some(self.effect_block(cx, &b.stmts));
        }
        let mut acc = else_body.unwrap_or_default();
        for (cond, then, span) in chain.into_iter().rev() {
            acc = vec![IrEffect::If {
                cond,
                then,
                els: acc,
                span,
            }];
        }
        out.extend(acc);
    }

    #[allow(clippy::too_many_arguments)]
    fn effect_for(
        &mut self,
        cx: &mut Ctx,
        var: &Ident,
        iter: &Expr,
        filter: Option<&Expr>,
        body: &Block,
        out: &mut Vec<IrEffect>,
        span: march_diagnostics::Span,
    ) {
        let it = self.expr(cx, iter, None);
        flush(cx, out);
        match it.kind {
            TKind::Iter { scope, iter: idx } => {
                let def = self.data.iterators[idx].clone();
                let chain = scope.chain(cx.depth());
                let saved = cx.scopes.clone();
                for _ in &chain {
                    cx.scopes.push(scope.ty.clone());
                }
                cx.scopes.push(Some(def.to_scope.clone()));
                cx.push_frame();
                let sv = ScopeVal::current(cx.depth(), Some(def.to_scope.clone()));
                self.bind_local(
                    cx,
                    var,
                    crate::expr::scope_texpr(sv, var.span),
                    false,
                    DefKind::Local { mutable: false },
                );
                let filter = filter.map(|f| self.cond_expr(cx, f));
                self.note_region(cx, body.span);
                let body = self.effect_block(cx, &body.stmts);
                cx.pop_frame();
                cx.scopes = saved;
                out.extend(wrap_effects(
                    &chain,
                    vec![IrEffect::Iterate {
                        effect_form: def.effect_form,
                        filter,
                        body,
                        span,
                    }],
                    span,
                ));
            }
            TKind::Const(Value::List(items)) => {
                let elem = match &it.ty {
                    Type::List(t) => (**t).clone(),
                    _ => Type::Unit,
                };
                let mut run = FilterRun::start(cx, span, var, filter, &elem);
                for v in items {
                    cx.push_frame();
                    self.bind_local(
                        cx,
                        var,
                        TExpr::constant(v.clone(), elem.clone(), var.span),
                        false,
                        DefKind::Local { mutable: false },
                    );
                    // A filter over a compile-time list is evaluated while
                    // compiling (`s.owner` is the owner in the game files).
                    let keep = match filter {
                        Some(f) => {
                            let saved = cx.enter_mode(Mode::Comptime);
                            let keep = self.where_keeps(cx, f, "a `where` filter over a list");
                            cx.leave(saved);
                            run.note(&v, keep);
                            keep.unwrap_or(false)
                        }
                        None => true,
                    };
                    if keep {
                        let b = self.effect_block(cx, &body.stmts);
                        out.extend(b);
                    }
                    cx.pop_frame();
                }
                run.finish(self);
            }
            TKind::Opaque => {
                let elem = match &it.ty {
                    Type::List(t) => (**t).clone(),
                    _ => Type::Unit,
                };
                cx.push_frame();
                self.bind_local(
                    cx,
                    var,
                    TExpr::opaque(elem, var.span),
                    false,
                    DefKind::Local { mutable: false },
                );
                let b = self.effect_block(cx, &body.stmts);
                out.extend(b);
                cx.pop_frame();
            }
            TKind::Error => {}
            _ => self.error(
                codes::TYPE_MISMATCH,
                format!("cannot iterate over a value of type {}", it.ty),
                iter.span,
            ),
        }
    }

    // ---- assignment -------------------------------------------------------

    pub fn assign(
        &mut self,
        cx: &mut Ctx,
        target: &Expr,
        op: AssignOp,
        value: &Expr,
        span: march_diagnostics::Span,
    ) {
        if let ExprKind::Path(p) = &target.kind
            && p.len() == 1
            && let Some(local) = cx.lookup(&p[0].text).cloned()
        {
            self.note_local_use(&p[0], local.def);
            match (&local.value.kind, local.mutable) {
                (TKind::Var { name, scope: None }, true) => {
                    let name = name.clone();
                    self.var_assign(cx, &name, None, &local.value.ty, op, value, span);
                }
                (TKind::Opaque | TKind::Error, _) => {
                    self.expr(cx, value, Some(&local.value.ty));
                }
                _ => self.error(
                    codes::BAD_ASSIGN,
                    format!("cannot assign to `{}`: it is not a `var`", p[0].text),
                    target.span,
                ),
            }
            return;
        }
        let t = self.expr(cx, target, None);
        match t.kind {
            TKind::Prop { scope, prop } => self.prop_assign(cx, &scope, prop, op, value, span),
            TKind::Var { name, scope } => {
                self.var_assign(cx, &name, scope.as_ref(), &t.ty, op, value, span)
            }
            TKind::Error => {}
            TKind::Opaque => {
                self.expr(cx, value, None);
            }
            TKind::GameValue { value: i, .. } => self.error(
                codes::BAD_ASSIGN,
                format!(
                    "`{}` is a game value: it can only be read",
                    self.data.values[i].march_name
                ),
                target.span,
            ),
            _ => self.error(
                codes::BAD_ASSIGN,
                "only properties and variables can be assigned to",
                target.span,
            ),
        }
    }

    fn prop_assign(
        &mut self,
        cx: &mut Ctx,
        scope: &ScopeVal,
        prop: usize,
        op: AssignOp,
        value: &Expr,
        span: march_diagnostics::Span,
    ) {
        let pd = self.data.properties[prop].clone();
        let need = match op {
            AssignOp::Assign => Some(Sugar::Assign),
            AssignOp::AddAssign | AssignOp::SubAssign => Some(Sugar::AddAssign),
            _ => None,
        };
        let op_text = match op {
            AssignOp::Assign => "=",
            AssignOp::AddAssign => "+=",
            AssignOp::SubAssign => "-=",
            AssignOp::MulAssign => "*=",
            AssignOp::DivAssign => "/=",
        };
        let Some(effect) = pd.effect.clone() else {
            self.error(
                codes::BAD_ASSIGN,
                format!("`{}` can only be read, not changed", pd.name),
                span,
            );
            return;
        };
        if !need.is_some_and(|n| pd.kinds.contains(&n)) {
            self.error(
                codes::BAD_ASSIGN,
                format!("`{}` does not support `{op_text}`", pd.name),
                span,
            );
            return;
        }
        let ty = self.prop_type(&pd);
        let v = self.expr(cx, value, Some(&ty));
        if !self.check_assignable(&v, &ty, value.span) || v.is_error() {
            return;
        }
        if pd.add_only {
            let negative = matches!(v.value(), Some(Value::Int(i)) if *i < 0)
                || matches!(v.value(), Some(Value::Fixed(f)) if *f < 0);
            if op == AssignOp::SubAssign || (op == AssignOp::AddAssign && negative) {
                self.error(
                    codes::ADD_ONLY,
                    format!("`{}` can only be increased", pd.name),
                    span,
                );
                return;
            }
        }
        let edef = self.data.effect(&effect);
        let accepts = edef
            .and_then(|d| match &pd.value_param {
                Some(vp) => d.params.iter().find(|p| &p.name == vp),
                None => d.params.first(),
            })
            .is_some_and(|p| p.accepts_variable);
        let Some(mut arg) = self.arg_of(cx, &v, accepts, value.span) else {
            return;
        };
        let chain = scope.chain(cx.depth());
        if !chain.is_empty() {
            // Read here, used inside the property's scope.
            arg = self.scope_safe(cx, arg, value.span);
        }
        if op == AssignOp::SubAssign {
            arg = match negate_arg(&arg) {
                Some(a) => a,
                None => match self.negate_runtime(cx, arg, span) {
                    Some(a) => a,
                    None => return,
                },
            };
        }
        let args = match &pd.value_param {
            Some(vp) => {
                let mut a = vec![(vp.clone(), arg)];
                for (k, val) in &pd.fixed {
                    a.push((k.clone(), IrArg::Const(PdxValue::Ident(val.clone()))));
                }
                a
            }
            None => vec![("value".into(), arg)],
        };
        let call = IrEffect::Call {
            game_name: effect,
            args,
            span,
        };
        cx.pre.extend(wrap_effects(&chain, vec![call], span));
    }

    fn negate_runtime(
        &mut self,
        cx: &mut Ctx,
        arg: IrArg,
        span: march_diagnostics::Span,
    ) -> Option<IrArg> {
        if cx.mode != Mode::Effect {
            self.error(codes::RUNTIME_MATH, "cannot negate a game value here", span);
            return None;
        }
        let tmp = self.temp();
        let set = self.effect_set(tmp.clone(), arg, span);
        cx.pre.push(set);
        let neg = self.effect_op(
            VarOp::Mul,
            tmp.clone(),
            IrArg::Const(PdxValue::Int(-1)),
            span,
        );
        cx.pre.push(neg);
        Some(IrArg::Var(tmp))
    }

    #[allow(clippy::too_many_arguments)]
    fn var_assign(
        &mut self,
        cx: &mut Ctx,
        name: &str,
        scope: Option<&ScopeVal>,
        ty: &Type,
        op: AssignOp,
        value: &Expr,
        span: march_diagnostics::Span,
    ) {
        let expect = match op {
            AssignOp::MulAssign | AssignOp::DivAssign => Type::Fixed(UnitKind::None),
            _ => ty.clone(),
        };
        let v = self.expr(cx, value, Some(&expect));
        let ok = match op {
            AssignOp::MulAssign | AssignOp::DivAssign => {
                crate::types::arith_type(
                    if op == AssignOp::MulAssign {
                        BinaryOp::Mul
                    } else {
                        BinaryOp::Div
                    },
                    ty,
                    &v.ty,
                )
                .is_ok()
                    || v.is_error()
            }
            _ => self.check_assignable(&v, ty, value.span),
        };
        if !ok {
            self.error(
                codes::UNIT_MISMATCH,
                format!("cannot combine {ty} with {}", v.ty),
                value.span,
            );
            return;
        }
        let Some((mut arg, _)) = self.var_value(cx, &v, value.span) else {
            return;
        };
        // Variables are numbers: a Bool is stored as 1 / 0.
        if let IrArg::Const(PdxValue::Ident(b)) = &arg
            && *ty == Type::Bool
        {
            arg = IrArg::Const(PdxValue::Int(i64::from(b == "yes")));
        }
        let chain = scope.map(|s| s.chain(cx.depth())).unwrap_or_default();
        if !chain.is_empty() {
            // Read here, used inside the variable's scope.
            arg = self.scope_safe(cx, arg, value.span);
        }
        let name = name.to_owned();
        let eff = match op {
            AssignOp::Assign => self.effect_set(name, arg, span),
            other => self.effect_op(
                match other {
                    AssignOp::AddAssign => VarOp::Add,
                    AssignOp::SubAssign => VarOp::Sub,
                    AssignOp::MulAssign => VarOp::Mul,
                    _ => VarOp::Div,
                },
                name,
                arg,
                span,
            ),
        };
        cx.pre.extend(wrap_effects(&chain, vec![eff], span));
    }

    // ---- comptime mode ----------------------------------------------------

    /// Runs `s` in effect mode, emitting into `sink`.
    fn emit_stmt(&mut self, cx: &mut Ctx, s: &Stmt, sink: &mut Sink<'_, 'a>) -> Flow {
        match sink {
            Sink::Effects(out) => {
                let saved = cx.enter_mode(Mode::Effect);
                let f = self.effect_stmt(cx, s, out);
                cx.leave(saved);
                f
            }
            Sink::Body(acc) if acc.info.schema.body == BodyCtx::Effect => {
                let saved = cx.enter_mode(Mode::Effect);
                let mut out = std::mem::take(&mut acc.body_effects);
                let f = self.effect_stmt(cx, s, &mut out);
                acc.body_effects = out;
                cx.leave(saved);
                f
            }
            _ => {
                self.error(
                    codes::EFFECT_AT_COMPTIME,
                    "this statement changes the game; it cannot run at compile time here",
                    s.span,
                );
                Flow::Next
            }
        }
    }

    fn sink_takes_effects(sink: &Sink<'_, 'a>) -> bool {
        match sink {
            Sink::Effects(_) => true,
            Sink::Body(acc) => acc.info.schema.body == BodyCtx::Effect,
            _ => false,
        }
    }

    fn comptime_stmt(&mut self, cx: &mut Ctx, s: &Stmt, sink: &mut Sink<'_, 'a>) -> Flow {
        match &s.kind {
            StmtKind::Let { name, ty, value } | StmtKind::Var { name, ty, value } => {
                let ty = ty.as_ref().and_then(|t| self.resolve_type(cx.module, t));
                let mut v = self.expr(cx, value, ty.as_ref());
                if let Some(t) = &ty
                    && self.check_assignable(&v, t, value.span)
                    && !v.is_error()
                {
                    v.ty = t.clone();
                }
                if !self.require_const(&v, "a compile-time variable") {
                    v = TExpr::error(v.span);
                }
                let mutable = matches!(s.kind, StmtKind::Var { .. });
                self.bind_local(cx, name, v, mutable, DefKind::Local { mutable });
            }
            StmtKind::Assign { target, op, value } => {
                if let ExprKind::Path(p) = &target.kind
                    && p.len() == 1
                    && let Some(local) = cx.lookup(&p[0].text).cloned()
                {
                    self.note_local_use(&p[0], local.def);
                    if !local.mutable {
                        self.error(
                            codes::BAD_ASSIGN,
                            format!("cannot assign to `{}`: it is not a `var`", p[0].text),
                            target.span,
                        );
                        return Flow::Next;
                    }
                    let v = self.expr(cx, value, Some(&local.value.ty));
                    if !self.require_const(&v, "a compile-time variable") {
                        return Flow::Next;
                    }
                    let new = self.comptime_update(&local.value, *op, v, s.span);
                    if let Some(l) = cx.lookup_mut(&p[0].text) {
                        l.value = new;
                    }
                    return Flow::Next;
                }
                return self.emit_stmt(cx, s, sink);
            }
            StmtKind::Expr(e) => {
                if let Some(class) = self.class_callee(cx, e) {
                    let ExprKind::Call { args, .. } = &e.kind else {
                        unreachable!()
                    };
                    self.paste_class(cx, class, args, e.span, sink);
                    return Flow::Next;
                }
                if Self::sink_takes_effects(sink) {
                    return self.emit_stmt(cx, s, sink);
                }
                self.expr(cx, e, None);
            }
            StmtKind::If { branches, els } => {
                for (c, block) in branches {
                    let v = self.expr(cx, c, Some(&Type::Bool));
                    match &v.kind {
                        TKind::Const(Value::Bool(true)) => {
                            return self.exec_block(cx, &block.stmts, sink);
                        }
                        TKind::Const(Value::Bool(false)) | TKind::Error => {}
                        TKind::Opaque => {
                            // Unknown in a generic check: check every branch.
                            if let Flow::Return(v, sp) = self.exec_block(cx, &block.stmts, sink) {
                                return Flow::Return(v, sp);
                            }
                        }
                        TKind::Const(_) => self.error(
                            codes::TYPE_MISMATCH,
                            format!("expected a Bool, found {}", v.ty),
                            c.span,
                        ),
                        _ => self.not_const("an `if` condition at compile time", c.span),
                    }
                }
                if let Some(b) = els {
                    return self.exec_block(cx, &b.stmts, sink);
                }
            }
            StmtKind::For {
                var,
                iter,
                filter,
                body,
            } => {
                let it = self.expr(cx, iter, None);
                let elem = match &it.ty {
                    Type::List(t) => (**t).clone(),
                    _ => Type::Unit,
                };
                match it.kind {
                    TKind::Const(Value::List(items)) => {
                        let mut run = FilterRun::start(cx, s.span, var, filter.as_ref(), &elem);
                        for v in items {
                            cx.push_frame();
                            self.bind_local(
                                cx,
                                var,
                                TExpr::constant(v.clone(), elem.clone(), var.span),
                                false,
                                DefKind::Local { mutable: false },
                            );
                            let keep = match filter {
                                Some(f) => {
                                    let keep =
                                        self.where_keeps(cx, f, "a `where` filter at compile time");
                                    run.note(&v, keep);
                                    keep.unwrap_or(false)
                                }
                                None => true,
                            };
                            let flow = if keep {
                                self.exec_block(cx, &body.stmts, sink)
                            } else {
                                Flow::Next
                            };
                            cx.pop_frame();
                            if let Flow::Return(v, sp) = flow {
                                run.finish(self);
                                return Flow::Return(v, sp);
                            }
                        }
                        run.finish(self);
                    }
                    TKind::Opaque => {
                        cx.push_frame();
                        self.bind_local(
                            cx,
                            var,
                            TExpr::opaque(elem, var.span),
                            false,
                            DefKind::Local { mutable: false },
                        );
                        let flow = self.exec_block(cx, &body.stmts, sink);
                        cx.pop_frame();
                        if let Flow::Return(v, sp) = flow {
                            return Flow::Return(v, sp);
                        }
                    }
                    TKind::Error => {}
                    TKind::Iter { .. } if Self::sink_takes_effects(sink) => {
                        return self.emit_stmt(cx, s, sink);
                    }
                    TKind::Const(_) => self.error(
                        codes::TYPE_MISMATCH,
                        format!("cannot iterate over a value of type {}", it.ty),
                        iter.span,
                    ),
                    _ => self.not_const("a compile-time `for` list", iter.span),
                }
            }
            StmtKind::While { cond, body } => {
                let mut n = 0;
                loop {
                    let v = self.expr(cx, cond, Some(&Type::Bool));
                    match &v.kind {
                        TKind::Const(Value::Bool(true)) => {}
                        TKind::Opaque => {
                            return self.exec_block(cx, &body.stmts, sink);
                        }
                        TKind::Const(Value::Bool(false)) | TKind::Error => break,
                        TKind::Const(_) => {
                            self.error(
                                codes::TYPE_MISMATCH,
                                format!("expected a Bool, found {}", v.ty),
                                cond.span,
                            );
                            break;
                        }
                        _ => {
                            self.not_const("a `while` condition", cond.span);
                            break;
                        }
                    }
                    n += 1;
                    if n > LOOP_LIMIT {
                        self.error(
                            codes::EVAL,
                            format!("`while` loop ran more than {LOOP_LIMIT} times"),
                            s.span,
                        );
                        break;
                    }
                    if let Flow::Return(v, sp) = self.exec_block(cx, &body.stmts, sink) {
                        return Flow::Return(v, sp);
                    }
                }
            }
            StmtKind::Return(v) => {
                let v = v.as_ref().map(|e| {
                    let v = self.expr(cx, e, None);
                    if self.require_const(&v, "a compile-time return value") {
                        v
                    } else {
                        TExpr::error(e.span)
                    }
                });
                return Flow::Return(v, s.span);
            }
            StmtKind::Raw(_) => return self.emit_stmt(cx, s, sink),
            StmtKind::Decl(g) => match sink {
                Sink::Body(acc) => self.nested_decl(cx, &s.attrs, g, Some(acc)),
                Sink::Top => self.nested_decl(cx, &s.attrs, g, None),
                _ => self.error(
                    codes::NOT_ALLOWED,
                    format!("a `{}` declaration is not allowed here", g.keyword.text),
                    g.span,
                ),
            },
            StmtKind::Comptime(b) => return self.exec_block(cx, &b.stmts, sink),
            StmtKind::CondGroup(g) => {
                if self.group_active(cx, &g.cond) {
                    for s in &g.contents {
                        if let Flow::Return(v, sp) = self.exec_stmt(cx, s, sink) {
                            return Flow::Return(v, sp);
                        }
                    }
                }
            }
        }
        Flow::Next
    }

    fn comptime_update(
        &mut self,
        cur: &TExpr,
        op: AssignOp,
        v: TExpr,
        span: march_diagnostics::Span,
    ) -> TExpr {
        let bop = match op {
            AssignOp::Assign => {
                if self.check_assignable(&v, &cur.ty, span) {
                    let mut v = v;
                    if !v.is_error() {
                        v.ty = cur.ty.clone();
                    }
                    return v;
                }
                return cur.clone();
            }
            AssignOp::AddAssign => BinaryOp::Add,
            AssignOp::SubAssign => BinaryOp::Sub,
            AssignOp::MulAssign => BinaryOp::Mul,
            AssignOp::DivAssign => BinaryOp::Div,
        };
        if cur.is_error() || v.is_error() {
            return cur.clone();
        }
        let ty = match crate::types::arith_type(bop, &cur.ty, &v.ty) {
            Ok(t) => t,
            Err(code) => {
                self.error(
                    code,
                    format!("cannot combine {} with {}", cur.ty, v.ty),
                    span,
                );
                return cur.clone();
            }
        };
        match (&cur.kind, &v.kind) {
            (TKind::Const(a), TKind::Const(b)) => match fold_arith(bop, a, b, &ty) {
                Ok(val) => TExpr::constant(val, ty, cur.span),
                Err(msg) => {
                    self.error(codes::EVAL, msg, span);
                    cur.clone()
                }
            },
            _ => TExpr::opaque(ty, cur.span),
        }
    }
}
