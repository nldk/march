//! Phase 4: every function body is checked once without knowing its
//! arguments ("generic" check: parameters are opaque values), which reports
//! errors in unused functions too and records the call graph; cycles between
//! `effect`/`trigger` functions are E0501.

use crate::checker::Checker;
use crate::codes;
use crate::ctx::{Ctx, Mode};
use crate::expr::scope_texpr;
use crate::items::{Def, FnId, Owner};
use crate::stmt::Sink;
use crate::symbols::DefKind;
use crate::value::{ScopeBase, ScopeVal, TExpr};
use march_diagnostics::Diagnostic;
use march_ir::types::Type;
use march_syntax::ast::FnKind;

pub(crate) fn opaque_of(ty: Type, span: march_diagnostics::Span) -> TExpr {
    match ty {
        Type::Scope(t) => scope_texpr(
            ScopeVal {
                base: ScopeBase::Opaque,
                links: vec![],
                ty: Some(t),
            },
            span,
        ),
        t => TExpr::opaque(t, span),
    }
}

impl<'a> Checker<'a> {
    pub fn check_functions(&mut self) {
        for fid in 0..self.fns.len() {
            let conds = self.fns[fid].conds.clone();
            if !self.conds_active(&conds) {
                continue;
            }
            let (attrs, decl) = (self.fns[fid].attrs, self.fns[fid].decl);
            self.record_allow(attrs, decl.name.span.join(decl.body.span));
            self.check_function(fid);
        }
        self.check_recursion();
    }

    fn check_function(&mut self, fid: FnId) {
        let (decl, module, owner) = {
            let f = &self.fns[fid];
            (f.decl, f.module, f.owner.clone())
        };
        let mode = match decl.kind {
            FnKind::Effect => Mode::Effect,
            FnKind::Trigger => Mode::Trigger,
            FnKind::Comptime => Mode::Comptime,
        };
        let mut cx = Ctx::new(module, mode);
        cx.generic = true;
        cx.func = Some(fid);
        match &owner {
            Owner::Extend(t) => cx.scopes = vec![Some(t.clone())],
            _ if decl.kind != FnKind::Comptime => cx.scopes = vec![None],
            _ => {}
        }
        if let Owner::Class(c) = owner
            && let Def::Class(class) = self.items[c].def
        {
            let cmod = self.items[c].module;
            for p in &class.params {
                let v = match self.resolve_type(cmod, &p.ty) {
                    Some(t) => opaque_of(t, p.name.span),
                    None => TExpr::error(p.name.span),
                };
                self.bind_local(&mut cx, &p.name, v, false, DefKind::Param);
            }
            for e in &class.entries {
                if let march_syntax::ast::ClassEntry::Const { decl: k, .. } = e {
                    cx.bind(&k.name.text, TExpr::error(k.name.span), false);
                }
            }
        }
        for p in &decl.params {
            let ty = self.resolve_type(module, &p.ty);
            if let (Some(t), Some(d)) = (&ty, &p.default) {
                let mut dcx = Ctx::new(module, Mode::Comptime);
                let v = self.expr(&mut dcx, d, Some(t));
                self.check_assignable(&v, t, d.span);
                self.require_const(&v, "a default value");
            }
            let v = match ty {
                Some(t) => opaque_of(t, p.name.span),
                None => TExpr::error(p.name.span),
            };
            self.bind_local(&mut cx, &p.name, v, false, DefKind::Param);
        }
        self.note_region(&cx, decl.body.span);
        match decl.kind {
            FnKind::Effect => {
                if let Some(r) = &decl.ret {
                    self.error(
                        codes::EFFECT_RETURNS,
                        "effect functions cannot return a value (the game has no return values)",
                        r.span,
                    );
                }
                self.effect_block(&mut cx, &decl.body.stmts);
            }
            FnKind::Trigger => {
                if let Some(r) = &decl.ret
                    && let Some(t) = self.resolve_type(module, r)
                    && t != Type::Bool
                {
                    self.error(
                        codes::TYPE_MISMATCH,
                        format!("trigger functions return Bool, not {t}"),
                        r.span,
                    );
                }
                self.missing_return = false;
                let stmts: Vec<_> = decl.body.stmts.iter().collect();
                let body = self.trigger_fn_body(&mut cx, &stmts);
                if body.is_none() || self.missing_return {
                    self.error(
                        codes::MISSING_RETURN,
                        format!(
                            "trigger function `{}` must end with `return …`",
                            decl.name.text
                        ),
                        decl.name.span,
                    );
                }
            }
            FnKind::Comptime => {
                if let Some(r) = &decl.ret {
                    self.resolve_type(module, r);
                }
                self.exec_block(&mut cx, &decl.body.stmts, &mut Sink::None);
            }
        }
    }

    fn check_recursion(&mut self) {
        let n = self.fns.len();
        let runtime = |c: &Checker, i: FnId| c.fns[i].decl.kind != FnKind::Comptime;
        let mut edges: Vec<Vec<(FnId, march_diagnostics::Span)>> = vec![Vec::new(); n];
        for &(a, b, span) in &self.call_edges {
            if runtime(self, a) && runtime(self, b) {
                edges[a].push((b, span));
            }
        }
        let reach = |from: FnId| -> Vec<Option<(FnId, march_diagnostics::Span)>> {
            // parent pointers of a BFS from `from`
            let mut parent: Vec<Option<(FnId, march_diagnostics::Span)>> = vec![None; n];
            let mut seen = vec![false; n];
            let mut queue = std::collections::VecDeque::new();
            queue.push_back(from);
            while let Some(x) = queue.pop_front() {
                for &(y, sp) in &edges[x] {
                    if !seen[y] {
                        seen[y] = true;
                        parent[y] = Some((x, sp));
                        queue.push_back(y);
                    }
                }
            }
            parent
        };
        let mut reported = vec![false; n];
        for f in 0..n {
            if reported[f] || !runtime(self, f) {
                continue;
            }
            let parent = reach(f);
            if parent[f].is_none() {
                continue;
            }
            // Members of the cycle: reachable from f and reaching f.
            let members: Vec<FnId> = (0..n)
                .filter(|&g| g == f || (parent[g].is_some() && reach(g)[f].is_some()))
                .collect();
            // Walk predecessors back from f to f: f ← p1 ← p2 … ← f.
            let mut preds = Vec::new();
            let mut labels = Vec::new();
            let mut cur = f;
            while let Some((p, sp)) = parent[cur] {
                labels.push(sp);
                preds.push(p);
                if p == f || preds.len() > n {
                    break;
                }
                cur = p;
            }
            preds.reverse(); // f → … → p1
            preds.push(f);
            let names: Vec<String> = preds
                .iter()
                .map(|&i| format!("`{}`", self.fns[i].name))
                .collect();
            let mut d = Diagnostic::error(
                codes::RECURSION,
                format!(
                    "recursion between effect/trigger functions: {}",
                    names.join(" → ")
                ),
                self.fns[f].decl.name.span,
            )
            .with_help("the game has no loops or recursion; restructure, or use a `comptime fn`");
            for sp in labels {
                d = d.with_label(sp, "calls here");
            }
            self.push(d);
            for m in members {
                reported[m] = true;
                self.fns[m].recursive = true;
            }
        }
    }
}
