//! Trigger context: conditions, trigger blocks and `trigger` function bodies.

use crate::checker::Checker;
use crate::codes;
use crate::ctx::Ctx;
use crate::symbols::DefKind;
use crate::value::{TExpr, TKind, Value, wrap_trigger};
use march_gamepack::data::Sugar;
use march_ir::ir::{IrArg, IrTrigger};
use march_ir::types::Type;
use march_pdx::PdxValue;
use march_syntax::ast::{Expr, Stmt, StmtKind};

/// `AND` with constant folding and flattening.
pub(crate) fn and_all(items: Vec<IrTrigger>) -> IrTrigger {
    let mut out = Vec::new();
    for t in items {
        match t {
            IrTrigger::Always(true) => {}
            IrTrigger::Always(false) => return IrTrigger::Always(false),
            IrTrigger::And(inner) => out.extend(inner),
            t => out.push(t),
        }
    }
    match out.len() {
        0 => IrTrigger::Always(true),
        1 => out.pop().unwrap(),
        _ => IrTrigger::And(out),
    }
}

/// `OR` with constant folding and flattening.
pub(crate) fn or_all(items: Vec<IrTrigger>) -> IrTrigger {
    let mut out = Vec::new();
    for t in items {
        match t {
            IrTrigger::Always(false) => {}
            IrTrigger::Always(true) => return IrTrigger::Always(true),
            IrTrigger::Or(inner) => out.extend(inner),
            t => out.push(t),
        }
    }
    match out.len() {
        0 => IrTrigger::Always(false),
        1 => out.pop().unwrap(),
        _ => IrTrigger::Or(out),
    }
}

pub(crate) fn not_t(t: IrTrigger) -> IrTrigger {
    match t {
        IrTrigger::Always(b) => IrTrigger::Always(!b),
        IrTrigger::Not(inner) => *inner,
        t => IrTrigger::Not(Box::new(t)),
    }
}

impl<'a> Checker<'a> {
    /// A Bool value as a trigger.
    pub fn cond_of(&mut self, cx: &mut Ctx, v: TExpr) -> IrTrigger {
        let span = v.span;
        match v.kind {
            TKind::Error | TKind::Opaque => IrTrigger::Always(true),
            TKind::Const(Value::Bool(b)) => IrTrigger::Always(b),
            TKind::Cond(t) => t,
            // A Bool variable holds 1 / 0: true when above 0.
            TKind::Var { .. } if v.ty == Type::Bool => {
                let num = TExpr {
                    ty: Type::Int(march_ir::types::UnitKind::None),
                    kind: v.kind,
                    span,
                };
                let zero = TExpr::constant(
                    Value::Int(0),
                    Type::Int(march_ir::types::UnitKind::None),
                    span,
                );
                match self
                    .compare(cx, march_syntax::ast::BinaryOp::Gt, num, zero, span)
                    .kind
                {
                    TKind::Cond(t) => t,
                    _ => IrTrigger::Always(true),
                }
            }
            TKind::Prop { scope, prop } => {
                let pd = &self.data.properties[prop];
                match (&pd.trigger, pd.kinds.contains(&Sugar::BoolProperty)) {
                    (Some(trigger), true) => {
                        let call = IrTrigger::Call {
                            game_name: trigger.clone(),
                            args: vec![(
                                "value".into(),
                                IrArg::Const(PdxValue::Ident("yes".into())),
                            )],
                            span,
                        };
                        wrap_trigger(&scope.chain(cx.depth()), call, span)
                    }
                    _ => {
                        let name = pd.name.clone();
                        self.error(
                            codes::TYPE_MISMATCH,
                            format!("`{name}` is not a condition; compare it: `{name} > …`"),
                            span,
                        );
                        IrTrigger::Always(true)
                    }
                }
            }
            _ => {
                self.error(
                    codes::TYPE_MISMATCH,
                    format!("expected a condition (Bool), found {}", v.ty),
                    span,
                );
                IrTrigger::Always(true)
            }
        }
    }

    /// Evaluates `e` as a condition.
    pub fn cond_expr(&mut self, cx: &mut Ctx, e: &Expr) -> IrTrigger {
        let mark = cx.pre_t.len();
        let saved = cx.cond;
        cx.cond = true;
        let v = self.expr(cx, e, Some(&Type::Bool));
        cx.cond = saved;
        if !v.is_error() && !v.is_opaque() && v.ty != Type::Bool {
            self.error(
                codes::TYPE_MISMATCH,
                format!("expected a condition (Bool), found {}", v.ty),
                e.span,
            );
            cx.pre_t.truncate(mark);
            return IrTrigger::Always(true);
        }
        let t = self.cond_of(cx, v);
        // Setup no comparison took (e.g. a trigger call argument).
        self.with_setup(cx, mark, t)
    }

    /// A condition as a value: constant when foldable, else a trigger.
    pub fn cond_value(&mut self, cx: &mut Ctx, e: &Expr) -> TExpr {
        let saved = cx.cond;
        cx.cond = true;
        let v = self.expr(cx, e, Some(&Type::Bool));
        cx.cond = saved;
        v
    }

    /// Statements of a `block x: trigger` / `body: trigger`: each statement
    /// is a condition; all must hold.
    pub fn trigger_block(&mut self, cx: &mut Ctx, stmts: &[Stmt]) -> IrTrigger {
        let mut parts = Vec::new();
        for s in stmts {
            if !self.attrs_active(cx, &s.attrs) {
                continue;
            }
            match &s.kind {
                StmtKind::Expr(e) => parts.push(self.cond_expr(cx, e)),
                StmtKind::Raw(r) => {
                    let text = self.raw_text(cx, r);
                    parts.push(IrTrigger::Raw { text, span: r.span });
                }
                StmtKind::Let { name, ty, value } => {
                    let ty = ty.as_ref().and_then(|t| self.resolve_type(cx.module, t));
                    let mark = cx.pre_t.len();
                    let v = self.cond_value(cx, value);
                    if let Some(t) = &ty {
                        self.check_assignable(&v, t, value.span);
                    }
                    // Temporaries the value needs, computed at this point.
                    parts.extend(cx.pre_t.drain(mark..));
                    self.bind_local(cx, name, v, false, DefKind::Local { mutable: false });
                }
                StmtKind::CondGroup(g) => {
                    if self.group_active(cx, &g.cond) {
                        parts.push(self.trigger_block(cx, &g.contents));
                    }
                }
                _ => self.error(
                    codes::NOT_ALLOWED,
                    "only conditions are allowed in a trigger block",
                    s.span,
                ),
            }
        }
        and_all(parts)
    }

    /// Lowers a `trigger` function body: `let`, `if`/`else` with `return`,
    /// `return`. `None` when a path ends without `return`.
    pub fn trigger_fn_body(&mut self, cx: &mut Ctx, stmts: &[&Stmt]) -> Option<IrTrigger> {
        let (first, rest) = stmts.split_first()?;
        if !self.attrs_active(cx, &first.attrs) {
            return self.trigger_fn_body(cx, rest);
        }
        match &first.kind {
            StmtKind::Let { name, ty, value } => {
                let ty = ty.as_ref().and_then(|t| self.resolve_type(cx.module, t));
                let mark = cx.pre_t.len();
                let v = self.cond_value(cx, value);
                if let Some(t) = &ty {
                    self.check_assignable(&v, t, value.span);
                }
                // Temporaries the value needs come before the rest.
                let mut setup: Vec<IrTrigger> = cx.pre_t.drain(mark..).collect();
                self.bind_local(cx, name, v, false, DefKind::Local { mutable: false });
                let rest = self.trigger_fn_body(cx, rest)?;
                setup.push(rest);
                Some(and_all(setup))
            }
            StmtKind::Return(Some(e)) => Some(self.cond_expr(cx, e)),
            StmtKind::Return(None) => {
                self.error(
                    codes::MISSING_RETURN,
                    "a trigger function must return a condition: `return …`",
                    first.span,
                );
                Some(IrTrigger::Always(false))
            }
            StmtKind::If { branches, els } => {
                let mut alts = Vec::new();
                let mut negs: Vec<IrTrigger> = Vec::new();
                for (c, block) in branches {
                    let ct = self.cond_expr(cx, c);
                    let mut path: Vec<&Stmt> = block.stmts.iter().collect();
                    path.extend(rest.iter().copied());
                    cx.push_frame();
                    let body = self.trigger_fn_body(cx, &path);
                    cx.pop_frame();
                    let body = body.unwrap_or_else(|| {
                        self.missing_return = true;
                        IrTrigger::Always(false)
                    });
                    let mut conj = negs.clone();
                    conj.push(ct.clone());
                    conj.push(body);
                    alts.push(and_all(conj));
                    negs.push(not_t(ct));
                }
                let mut path: Vec<&Stmt> = els.iter().flat_map(|b| b.stmts.iter()).collect();
                path.extend(rest.iter().copied());
                cx.push_frame();
                let body = self.trigger_fn_body(cx, &path);
                cx.pop_frame();
                let body = body.unwrap_or_else(|| {
                    self.missing_return = true;
                    IrTrigger::Always(false)
                });
                negs.push(body);
                alts.push(and_all(negs));
                Some(or_all(alts))
            }
            StmtKind::CondGroup(g) => {
                let mut path: Vec<&Stmt> = Vec::new();
                if self.group_active(cx, &g.cond) {
                    path.extend(g.contents.iter());
                }
                path.extend(rest.iter().copied());
                self.trigger_fn_body(cx, &path)
            }
            _ => {
                self.error(
                    codes::TRIGGER_STMT,
                    "a trigger function may only contain `let`, `if`/`else` and `return`",
                    first.span,
                );
                self.trigger_fn_body(cx, rest)
            }
        }
    }
}
