//! Calls: game effects/triggers from pack data, user functions (comptime
//! evaluation or specialisation), class instantiation and builtins.

use crate::checker::Checker;
use crate::codes;
use crate::ctx::{Ctx, Mode};
use crate::items::{Def, FnId, ItemId, Owner};
use crate::stmt::{Flow, Sink};
use crate::types::param_def_type;
use crate::value::{
    Instance, ScopeVal, TExpr, TKind, Value, value_key, wrap_effects, wrap_trigger,
};
use march_codegen::{FnBody, FnDef};
use march_diagnostics::Span;
use march_gamepack::data::{CallDef, ParamType, camel_case};
use march_ir::ir::IrArg;
use march_ir::ir::{IrEffect, IrTrigger};
use march_ir::types::{Type, UnitKind};
use march_pdx::{PdxNode, PdxValue};
use march_syntax::ast::{Arg, Expr, ExprKind, FnKind, Ident};
use std::rc::Rc;

/// Comptime call depth limit (contract 1 §6).
const MAX_DEPTH: u32 = 256;

/// One parameter for argument binding: accepted names and whether required.
pub(crate) struct ParamSpec {
    pub names: Vec<String>,
    pub required: bool,
}

impl<'a> Checker<'a> {
    pub(crate) fn call_expr_raw(
        &mut self,
        cx: &mut Ctx,
        callee: &Expr,
        args: &[Arg],
        expect: Option<&Type>,
        span: Span,
    ) -> TExpr {
        match &callee.kind {
            ExprKind::Path(segs) if segs.len() == 1 => {
                self.call_name(cx, &segs[0], args, expect, span)
            }
            ExprKind::Path(segs) => {
                if segs.len() == 2
                    && cx.lookup(&segs[0].text).is_none()
                    && let Some(m) = self.lookup_module_alias(cx.module, &segs[0].text)
                {
                    return match self.lookup_in_module(m, &segs[1].text, segs[1].span) {
                        Some(id) => self.call_item(cx, id, args, span),
                        None => TExpr::error(span),
                    };
                }
                let n = segs.len();
                let base = Expr {
                    kind: ExprKind::Path(segs[..n - 1].to_vec()),
                    span: segs[0].span.join(segs[n - 2].span),
                };
                let recv = self.expr(cx, &base, None);
                self.method_call(cx, recv, &segs[n - 1], args, span)
            }
            ExprKind::Field { base, field } => {
                let recv = self.expr(cx, base, None);
                self.method_call(cx, recv, field, args, span)
            }
            _ => {
                self.error(codes::TYPE_MISMATCH, "this cannot be called", callee.span);
                TExpr::error(span)
            }
        }
    }

    fn call_name(
        &mut self,
        cx: &mut Ctx,
        name: &Ident,
        args: &[Arg],
        _expect: Option<&Type>,
        span: Span,
    ) -> TExpr {
        let n = name.text.as_str();
        if cx.lookup(n).is_some() {
            self.error(
                codes::TYPE_MISMATCH,
                format!("`{n}` is a value, not a function"),
                name.span,
            );
            return TExpr::error(span);
        }
        if let Some(id) = self.lookup_item(cx.module, n) {
            return self.call_item(cx, id, args, span);
        }
        match n {
            "mod" => return self.builtin_mod(cx, args, span),
            "range" => return self.builtin_range(cx, args, span),
            "len" => return self.builtin_len(cx, args, span),
            crate::lowering::LOWERED_TYPE if self.modules[cx.module].is_pack => {
                return self.builtin_lowered(cx, args, span);
            }
            _ => {}
        }
        if self.is_scope_type(n) {
            return self.scope_ctor(cx, n, args, span);
        }
        let this = if cx.has_scope() {
            Some(ScopeVal::current(cx.depth(), cx.scope_ty()))
        } else {
            None
        };
        // `grow()` inside a Country scope: an `extend Country` method, like
        // bare variables.
        if let Some(sv) = &this {
            let ty = sv.ty.clone();
            if let Some(fid) = self.find_method(ty.as_deref(), n, cx.module) {
                return self.call_fn(cx, fid, None, None, args, span);
            }
            if let Some(m) = self.private_method(ty.as_deref(), n, cx.module) {
                self.private_error(n, m, name.span);
                return TExpr::error(span);
            }
        }
        if let Some(v) = self.pack_call(cx, this, name, args, span) {
            return v;
        }
        if let Some(t) = self.method_scope(n, cx.module) {
            let here = cx.scope_ty().unwrap_or_else(|| "this".into());
            self.push(
                march_diagnostics::Diagnostic::error(
                    codes::WRONG_SCOPE,
                    format!("`{n}` is a {t} method, not valid in a {here} scope"),
                    name.span,
                )
                .with_help(format!("call it on a {t}: `x.{n}()`")),
            );
            return TExpr::error(span);
        }
        let mut d = march_diagnostics::Diagnostic::error(
            codes::UNKNOWN_NAME,
            format!("unknown function `{n}`"),
            name.span,
        );
        // `add_political_power(5)`: game names are called in camelCase.
        let camel = camel_case(n);
        if camel != n
            && self
                .data
                .effects
                .iter()
                .chain(&self.data.triggers)
                .any(|c| c.march_name == camel)
        {
            d = d.with_help(format!(
                "game effects and triggers are called in camelCase: did you mean `{camel}`?"
            ));
        }
        self.push(d);
        TExpr::error(span)
    }

    fn call_item(&mut self, cx: &mut Ctx, id: ItemId, args: &[Arg], span: Span) -> TExpr {
        match &self.items[id].def {
            Def::Fn(fid) => {
                let fid = *fid;
                self.call_fn(cx, fid, None, None, args, span)
            }
            Def::Class(_) => {
                if let Some(msg) = self.items[id].deprecated.clone() {
                    let name = self.items[id].name.clone();
                    self.deprecated_use(&name, &msg, span);
                }
                match self.instantiate(cx, id, args, span) {
                    Some(inst) => {
                        let name = inst.name.clone();
                        TExpr::constant(Value::Instance(inst), Type::Class(name), span)
                    }
                    None => TExpr::error(span),
                }
            }
            _ => {
                let name = self.items[id].name.clone();
                self.error(
                    codes::TYPE_MISMATCH,
                    format!("`{name}` is a value, not a function"),
                    span,
                );
                TExpr::error(span)
            }
        }
    }

    /// `Call(args)` where `Call` names a class: the class item.
    pub fn class_callee(&mut self, cx: &Ctx, e: &Expr) -> Option<ItemId> {
        let ExprKind::Call { callee, .. } = &e.kind else {
            return None;
        };
        let ExprKind::Path(segs) = &callee.kind else {
            return None;
        };
        if segs.len() != 1 || cx.lookup(&segs[0].text).is_some() {
            return None;
        }
        let id = self.lookup_item(cx.module, &segs[0].text)?;
        matches!(self.items[id].def, Def::Class(_)).then_some(id)
    }

    pub fn method_call(
        &mut self,
        cx: &mut Ctx,
        recv: TExpr,
        name: &Ident,
        args: &[Arg],
        span: Span,
    ) -> TExpr {
        let n = name.text.as_str();
        let scope = match &recv.kind {
            TKind::Error => return TExpr::error(span),
            TKind::Const(Value::Scope(sv)) => Some(sv.clone()),
            TKind::Opaque => match &recv.ty {
                Type::Scope(t) => Some(ScopeVal {
                    base: crate::value::ScopeBase::Opaque,
                    links: vec![],
                    ty: Some(t.clone()),
                }),
                _ => return TExpr::opaque(Type::Unit, span),
            },
            _ => None,
        };
        if let Some(sv) = scope {
            if self.is_reference_only(sv.ty.as_deref()) {
                let ty = sv.ty.clone().unwrap_or_default();
                self.not_a_scope(&ty, name.span);
                return TExpr::error(span);
            }
            if let Some(fid) = self.find_method(sv.ty.as_deref(), n, cx.module) {
                return self.call_fn(cx, fid, Some(sv), None, args, span);
            }
            if let Some(m) = self.private_method(sv.ty.as_deref(), n, cx.module) {
                self.private_error(n, m, name.span);
                return TExpr::error(span);
            }
            // `owner.dividend()`: a free effect/trigger run in that scope.
            if let Some(id) = self.lookup_item(cx.module, n)
                && let Def::Fn(fid) = self.items[id].def
                && self.fns[fid].owner == Owner::Free
                && self.fns[fid].decl.kind != FnKind::Comptime
            {
                self.note_item_ref(id, name.span);
                return self.call_fn(cx, fid, Some(sv), None, args, span);
            }
            if let Some(v) = self.pack_call(cx, Some(sv.clone()), name, args, span) {
                return v;
            }
            let ty = sv.ty.clone().unwrap_or_else(|| "scope".into());
            self.error(
                codes::UNKNOWN_NAME,
                format!("{ty} has no method, effect or trigger `{n}`"),
                name.span,
            );
            return TExpr::error(span);
        }
        match &recv.kind {
            TKind::Const(Value::Decl(d)) => {
                let d = d.clone();
                if args.len() != 1 {
                    self.error(codes::BAD_ARGS, format!("`{n}` takes one name"), span);
                    return TExpr::error(span);
                }
                let saved = cx.enter_mode(Mode::Comptime);
                let a = self.expr(cx, &args[0].value, Some(&Type::String));
                cx.leave(saved);
                match a.kind {
                    TKind::Const(Value::Str(s)) => self.decl_method(&d, n, &s, span),
                    TKind::Error => TExpr::error(span),
                    _ => {
                        self.error(codes::TYPE_MISMATCH, format!("`{n}` takes a String"), span);
                        TExpr::error(span)
                    }
                }
            }
            TKind::Const(Value::Instance(inst)) => {
                let inst = inst.clone();
                let fid = inst.levels.iter().rev().find_map(|l| {
                    self.fns
                        .iter()
                        .position(|f| f.owner == Owner::Class(l.class) && f.name == n)
                });
                match fid {
                    Some(fid) => self.call_fn(cx, fid, None, Some(inst), args, span),
                    None => {
                        self.error(
                            codes::UNKNOWN_NAME,
                            format!("class `{}` has no method `{n}`", inst.name),
                            name.span,
                        );
                        TExpr::error(span)
                    }
                }
            }
            TKind::Const(Value::List(items)) if n == "len" && args.is_empty() => TExpr::constant(
                Value::Int(items.len() as i64),
                Type::Int(UnitKind::None),
                span,
            ),
            TKind::Const(Value::List(items)) if n == "contains" && args.len() == 1 => {
                let elem = match &recv.ty {
                    Type::List(t) => (**t).clone(),
                    _ => Type::Unit,
                };
                let items = items.clone();
                let v = self.expr(cx, &args[0].value, Some(&elem));
                match v.kind {
                    TKind::Const(x) => {
                        TExpr::constant(Value::Bool(items.contains(&x)), Type::Bool, span)
                    }
                    TKind::Opaque | TKind::Error => TExpr::opaque(Type::Bool, span),
                    _ => {
                        self.not_const("`contains` argument", v.span);
                        TExpr::error(span)
                    }
                }
            }
            _ => {
                self.error(
                    codes::TYPE_MISMATCH,
                    format!("a value of type {} has no method `{n}`", recv.ty),
                    name.span,
                );
                TExpr::error(span)
            }
        }
    }

    /// An `extend` method callable on a scope of type `ty`.
    fn find_method(&mut self, ty: Option<&str>, name: &str, module: usize) -> Option<FnId> {
        let cands: Vec<FnId> = (0..self.fns.len())
            .filter(|&i| {
                let f = &self.fns[i];
                f.name == name
                    && match &f.owner {
                        Owner::Extend(t) => ty.is_none_or(|x| x == t),
                        _ => false,
                    }
                    && (f.public || f.module == module)
            })
            .collect();
        cands.into_iter().find(|&i| {
            let conds = self.fns[i].conds.clone();
            self.conds_active(&conds)
        })
    }

    /// The module of an `extend` method `name` of `ty` that exists but is
    /// private to another module.
    pub(crate) fn private_method(
        &self,
        ty: Option<&str>,
        name: &str,
        module: usize,
    ) -> Option<usize> {
        self.fns
            .iter()
            .find(|f| {
                f.name == name
                    && matches!(&f.owner, Owner::Extend(t) if ty.is_none_or(|x| x == t))
                    && !f.public
                    && f.module != module
            })
            .map(|f| f.module)
    }

    /// The scope type of a visible `extend` method `name` (any type).
    fn method_scope(&mut self, name: &str, module: usize) -> Option<String> {
        let fid = self.find_method(None, name, module)?;
        match &self.fns[fid].owner {
            Owner::Extend(t) => Some(t.clone()),
            _ => None,
        }
    }

    // ---- argument binding -------------------------------------------------

    /// Matches arguments to parameters: positional first, then named.
    pub fn bind_args<'e>(
        &mut self,
        params: &[ParamSpec],
        args: &'e [Arg],
        what: &str,
        span: Span,
    ) -> Option<Vec<Option<&'e Expr>>> {
        let mut out: Vec<Option<&Expr>> = vec![None; params.len()];
        let mut ok = true;
        let mut pos = 0;
        let mut seen_named = false;
        for a in args {
            match &a.name {
                None => {
                    if seen_named {
                        self.error(
                            codes::BAD_ARGS,
                            "positional arguments must come before named ones",
                            a.value.span,
                        );
                        ok = false;
                        continue;
                    }
                    if pos >= params.len() {
                        self.error(
                            codes::BAD_ARGS,
                            format!("{what} takes {} argument(s)", params.len()),
                            a.value.span,
                        );
                        ok = false;
                        continue;
                    }
                    out[pos] = Some(&a.value);
                    pos += 1;
                }
                Some(n) => {
                    seen_named = true;
                    match params.iter().position(|p| p.names.contains(&n.text)) {
                        Some(i) if out[i].is_none() => out[i] = Some(&a.value),
                        Some(_) => {
                            self.error(
                                codes::BAD_ARGS,
                                format!("argument `{}` given twice", n.text),
                                n.span,
                            );
                            ok = false;
                        }
                        None => {
                            self.error(
                                codes::BAD_ARGS,
                                format!("{what} has no parameter `{}`", n.text),
                                n.span,
                            );
                            ok = false;
                        }
                    }
                }
            }
        }
        for (p, v) in params.iter().zip(&out) {
            if p.required && v.is_none() {
                self.error(
                    codes::BAD_ARGS,
                    format!("missing argument `{}` for {what}", p.names[0]),
                    span,
                );
                ok = false;
            }
        }
        ok.then_some(out)
    }

    // ---- game effects and triggers ----------------------------------------

    fn find_call(&self, triggers: bool, name: &str, ty: Option<&str>) -> Option<&'a CallDef> {
        let list = if triggers {
            &self.data.triggers
        } else {
            &self.data.effects
        };
        let mut matching = list.iter().filter(|c| c.march_name == name);
        let first = matching.next()?;
        let fits =
            |c: &CallDef| c.scopes.is_empty() || ty.is_none_or(|t| c.scopes.iter().any(|s| s == t));
        if fits(first) {
            return Some(first);
        }
        matching.find(|c| fits(c)).or(Some(first))
    }

    /// Among calls sharing `def`'s MARCH name, the one whose `ref_match`
    /// fits the referenced declaration (`fire(NewsEvent)` → `news_event`)
    /// and the scope `ty`. `def` itself when there are no such overloads or
    /// the reference is not known yet (its errors come later). `Err` after
    /// reporting that no overload fits.
    fn ref_overload(
        &mut self,
        cx: &mut Ctx,
        is_trigger: bool,
        def: &'a CallDef,
        ty: Option<&str>,
        args: &[Arg],
        span: Span,
    ) -> Result<&'a CallDef, ()> {
        let Some(pi) = def.params.iter().position(|p| !p.ref_match.is_empty()) else {
            return Ok(def);
        };
        let list = if is_trigger {
            &self.data.triggers
        } else {
            &self.data.effects
        };
        let cands: Vec<&'a CallDef> = list
            .iter()
            .filter(|c| c.march_name == def.march_name)
            .collect();
        let p = &def.params[pi];
        let arg = args
            .iter()
            .find(|a| {
                a.name
                    .as_ref()
                    .is_some_and(|x| x.text == p.march_name() || x.text == p.name)
            })
            .or_else(|| args.iter().filter(|a| a.name.is_none()).nth(pi));
        let Some(arg) = arg else { return Ok(def) };
        // Look-ahead: the argument is checked again (and reported) below.
        let (diags, warned, pre) = (self.diags.len(), self.degraded_warned.clone(), cx.pre.len());
        let v = self.expr(cx, &arg.value, param_def_type(p).as_ref());
        self.diags.truncate(diags);
        self.degraded_warned = warned;
        cx.pre.truncate(pre);
        let Some(Value::Ref { attrs, kind, id }) = v.value() else {
            return Ok(def);
        };
        let matches = |c: &CallDef| {
            c.params
                .iter()
                .find(|q| !q.ref_match.is_empty())
                .is_none_or(|q| {
                    q.ref_match
                        .iter()
                        .all(|(k, v)| attrs.get(k).is_none_or(|a| a == v))
                })
        };
        let fits =
            |c: &CallDef| c.scopes.is_empty() || ty.is_none_or(|t| c.scopes.iter().any(|s| s == t));
        let matching: Vec<&'a CallDef> = cands.into_iter().filter(|c| matches(c)).collect();
        if let Some(c) = matching.iter().find(|c| fits(c)) {
            return Ok(c);
        }
        let n = &def.march_name;
        let what = match attrs.get("scope") {
            Some(s) => format!("{s} {}", kind.to_lowercase()),
            None => kind.to_lowercase(),
        };
        match (matching.first(), ty) {
            (Some(c), Some(t)) => {
                let valid: Vec<&str> = matching
                    .iter()
                    .flat_map(|c| c.scopes.iter().map(String::as_str))
                    .collect();
                self.push(
                    march_diagnostics::Diagnostic::error(
                        codes::WRONG_SCOPE,
                        format!(
                            "`{n}` of `{id}` (a {what}, `{}`) is not valid in a {t} scope (valid in: {})",
                            c.game_name,
                            valid.join(", ")
                        ),
                        span,
                    )
                    .with_help(format!(
                        "call it on a {} scope: `x.{n}(…)` or inside a `for` over them",
                        valid.join(" or ")
                    )),
                );
            }
            _ => self.error(
                codes::TYPE_MISMATCH,
                format!("`{n}` has no form for `{id}` (a {what})"),
                span,
            ),
        }
        Err(())
    }

    /// A pack effect/trigger called on `recv` (`None`: no scope). `None` when
    /// no effect or trigger has that MARCH name.
    pub fn pack_call(
        &mut self,
        cx: &mut Ctx,
        recv: Option<ScopeVal>,
        name: &Ident,
        args: &[Arg],
        span: Span,
    ) -> Option<TExpr> {
        let n = name.text.as_str();
        let want_trigger = cx.mode == Mode::Trigger || cx.cond;
        let ty = recv.as_ref().and_then(|s| s.ty.clone());
        let (def, is_trigger) = match self.find_call(want_trigger, n, ty.as_deref()) {
            Some(d) => (d, want_trigger),
            None => (
                self.find_call(!want_trigger, n, ty.as_deref())?,
                !want_trigger,
            ),
        };
        self.note_pack_call(name, def, is_trigger, ty.clone());
        if is_trigger != want_trigger {
            let msg = if is_trigger {
                format!("`{n}` is a trigger (a condition); use it in `if (…)` or a trigger block")
            } else {
                format!("`{n}` is an effect; it cannot be used as a condition")
            };
            self.error(codes::WRONG_CONTEXT, msg, name.span);
            return Some(TExpr::error(span));
        }
        if !is_trigger && cx.mode == Mode::Comptime {
            self.error(
                codes::EFFECT_AT_COMPTIME,
                format!("`{n}` changes the game; it cannot run at compile time"),
                name.span,
            );
            return Some(TExpr::error(span));
        }
        let Some(sv) = recv else {
            self.error(
                codes::WRONG_SCOPE,
                format!("`{n}` needs a scope; use it inside an effect or trigger block"),
                name.span,
            );
            return Some(TExpr::error(span));
        };
        let Ok(def) = self.ref_overload(cx, is_trigger, def, sv.ty.as_deref(), args, name.span)
        else {
            return Some(TExpr::error(span));
        };
        self.note_pack_call(name, def, is_trigger, sv.ty.clone());
        if !def.scopes.is_empty()
            && let Some(t) = &sv.ty
            && !def.scopes.contains(t)
        {
            self.error(
                codes::WRONG_SCOPE,
                format!(
                    "`{n}` is not valid in a {t} scope (valid in: {})",
                    def.scopes.join(", ")
                ),
                name.span,
            );
            return Some(TExpr::error(span));
        }
        let specs: Vec<ParamSpec> = def
            .params
            .iter()
            .map(|p| ParamSpec {
                names: vec![
                    p.march_name().to_owned(),
                    camel_case(&p.name),
                    p.name.clone(),
                ],
                required: !p.optional,
            })
            .collect();
        let untyped = !def.params.is_empty() && def.params.iter().all(|p| p.ty == ParamType::Raw);
        let ir_args = if untyped {
            self.raw_args(cx, n, args, span)
        } else {
            self.typed_args(cx, n, def, &specs, args, span)
        };
        let Some(ir_args) = ir_args else {
            return Some(TExpr::error(span));
        };
        let chain = sv.chain(cx.depth());
        if is_trigger {
            let t = IrTrigger::Call {
                game_name: def.game_name.clone(),
                args: ir_args,
                span,
            };
            Some(TExpr::cond(wrap_trigger(&chain, t, span), span))
        } else {
            let e = IrEffect::Call {
                game_name: def.game_name.clone(),
                args: ir_args,
                span,
            };
            cx.pre.extend(wrap_effects(&chain, vec![e], span));
            Some(TExpr::unit(span))
        }
    }

    /// Arguments of a call without typed parameters (the generated layer,
    /// contract 2 §3): nothing → `x = yes`; one positional value →
    /// `x = value`; named arguments → `x = { name = value … }`; a
    /// `paradox { … }` block → `x = { … }`. Identifiers that name nothing
    /// are game names, written as they are.
    fn raw_args(
        &mut self,
        cx: &mut Ctx,
        n: &str,
        args: &[Arg],
        span: Span,
    ) -> Option<Vec<(String, IrArg)>> {
        let positional = args.iter().filter(|a| a.name.is_none()).count();
        if positional > 1 || (positional == 1 && args.len() > 1) {
            self.push(
                march_diagnostics::Diagnostic::error(
                    codes::BAD_ARGS,
                    format!("`{n}` takes either one value or named arguments, not both"),
                    span,
                )
                .with_help(format!(
                    "write `{n}(value)`, `{n}(key: value, …)` or `{n}(paradox {{ … }})`"
                )),
            );
            return None;
        }
        let mut out = Vec::new();
        let mut ok = true;
        for a in args {
            let key = a.name.as_ref().map_or("value", |k| k.text.as_str());
            if out.iter().any(|(k, _): &(String, IrArg)| k == key) {
                self.error(
                    codes::BAD_ARGS,
                    format!("argument `{key}` given twice"),
                    a.value.span,
                );
                ok = false;
                continue;
            }
            match self.raw_arg(cx, &a.value) {
                Some(v) => out.push((key.to_owned(), v)),
                None => ok = false,
            }
        }
        ok.then_some(out)
    }

    fn raw_arg(&mut self, cx: &mut Ctx, e: &Expr) -> Option<IrArg> {
        match &e.kind {
            ExprKind::Raw(r) => {
                let text = self.raw_text(cx, r);
                Some(IrArg::Const(PdxValue::Block(vec![PdxNode::raw(
                    text.trim(),
                )])))
            }
            ExprKind::Path(segs) if segs.len() == 1 => {
                // Look ahead quietly: a name MARCH knows (a constant, an
                // extern, a tag) is written as its game value; anything
                // else is a game name.
                let (diags, warned, pre, pre_t) = (
                    self.diags.len(),
                    self.degraded_warned.clone(),
                    cx.pre.len(),
                    cx.pre_t.len(),
                );
                let v = self.expr(cx, e, None);
                let arg = match &v.kind {
                    TKind::Const(val) => crate::value::to_pdx(val, cx.depth()),
                    _ => None,
                };
                match arg {
                    Some(p) => Some(IrArg::Const(p)),
                    None => {
                        self.diags.truncate(diags);
                        self.degraded_warned = warned;
                        cx.pre.truncate(pre);
                        cx.pre_t.truncate(pre_t);
                        Some(IrArg::Const(PdxValue::Ident(segs[0].text.clone())))
                    }
                }
            }
            _ => {
                let v = self.expr(cx, e, None);
                self.arg_of(cx, &v, true, e.span)
            }
        }
    }

    /// Arguments bound to typed parameters.
    fn typed_args(
        &mut self,
        cx: &mut Ctx,
        n: &str,
        def: &CallDef,
        specs: &[ParamSpec],
        args: &[Arg],
        span: Span,
    ) -> Option<Vec<(String, IrArg)>> {
        let bound = self.bind_args(specs, args, &format!("`{n}`"), span)?;
        let mut ir_args = Vec::new();
        let mut failed = false;
        for (p, e) in def.params.iter().zip(bound) {
            let Some(e) = e else { continue };
            let pty = param_def_type(p);
            let v = self.expr(cx, e, pty.as_ref());
            if let Some(t) = &pty
                && !self.check_assignable(&v, t, e.span)
            {
                failed = true;
                continue;
            }
            match self.arg_of(cx, &v, p.accepts_variable, e.span) {
                Some(a) => ir_args.push((p.name.clone(), a)),
                None => failed = true,
            }
        }
        (!failed).then_some(ir_args)
    }

    // ---- user functions ---------------------------------------------------

    /// Calls a user function or method. `recv` is the scope for `extend`
    /// methods; `inst` the class instance for class methods.
    pub fn call_fn(
        &mut self,
        cx: &mut Ctx,
        fid: FnId,
        recv: Option<ScopeVal>,
        inst: Option<Rc<Instance>>,
        args: &[Arg],
        span: Span,
    ) -> TExpr {
        let f = &self.fns[fid];
        let (decl, module, owner, deprecated, name) = (
            f.decl,
            f.module,
            f.owner.clone(),
            f.deprecated.clone(),
            f.name.clone(),
        );
        if let Some(msg) = deprecated {
            self.deprecated_use(&name, &msg, span);
        }
        if cx.generic
            && let Some(caller) = cx.func
        {
            self.call_edges.push((caller, fid, span));
        }
        let specs: Vec<ParamSpec> = decl
            .params
            .iter()
            .map(|p| ParamSpec {
                names: vec![p.name.text.clone()],
                required: p.default.is_none(),
            })
            .collect();
        let Some(bound) = self.bind_args(&specs, args, &format!("`{name}`"), span) else {
            return TExpr::error(span);
        };
        let mut values = Vec::new();
        for (p, e) in decl.params.iter().zip(bound) {
            let pty = self.resolve_type(module, &p.ty);
            let v = match (e, &p.default) {
                (Some(e), _) => {
                    let v = self.expr(cx, e, pty.as_ref());
                    if let Some(t) = &pty {
                        self.check_assignable(&v, t, e.span);
                    }
                    v
                }
                (None, Some(d)) => {
                    let mut dcx = Ctx::new(module, Mode::Comptime);
                    self.expr(&mut dcx, d, pty.as_ref())
                }
                (None, None) => TExpr::error(span),
            };
            let mut v = v;
            if let Some(t) = pty
                && !v.is_error()
                && crate::expr::assignable(&v.ty, &t)
            {
                v.ty = t;
            }
            values.push((p.name.text.clone(), v));
        }
        if values.iter().any(|(_, v)| v.is_error()) {
            return TExpr::error(span);
        }
        match decl.kind {
            FnKind::Comptime => self.eval_comptime_fn(cx, fid, values, inst, span),
            FnKind::Effect | FnKind::Trigger => {
                let is_trigger = decl.kind == FnKind::Trigger;
                if !is_trigger && (cx.cond || cx.mode == Mode::Trigger) {
                    self.error(
                        codes::WRONG_CONTEXT,
                        format!("`{name}` is an effect function; it cannot be used as a condition"),
                        span,
                    );
                    return TExpr::error(span);
                }
                if !is_trigger && cx.mode == Mode::Comptime {
                    self.error(
                        codes::EFFECT_AT_COMPTIME,
                        format!("`{name}` changes the game; it cannot run at compile time"),
                        span,
                    );
                    return TExpr::error(span);
                }
                let recv = match (&owner, recv) {
                    (Owner::Extend(t), r) => {
                        let sv = match r {
                            Some(sv) => sv,
                            None if cx.has_scope() => ScopeVal::current(cx.depth(), cx.scope_ty()),
                            None => {
                                self.error(
                                    codes::WRONG_SCOPE,
                                    format!("`{name}` is a {t} method and needs a scope"),
                                    span,
                                );
                                return TExpr::error(span);
                            }
                        };
                        if sv.ty.as_ref().is_some_and(|x| x != t) {
                            self.error(
                                codes::WRONG_SCOPE,
                                format!(
                                    "`{name}` is a {t} method, called on a {}",
                                    sv.ty.clone().unwrap_or_default()
                                ),
                                span,
                            );
                            return TExpr::error(span);
                        }
                        Some(sv)
                    }
                    (_, r) => r,
                };
                if cx.generic || self.fns[fid].recursive {
                    return if is_trigger {
                        TExpr::opaque(Type::Bool, span)
                    } else {
                        TExpr::unit(span)
                    };
                }
                self.specialize(cx, fid, recv, inst, values, span)
            }
        }
    }

    pub fn eval_comptime_fn(
        &mut self,
        cx: &mut Ctx,
        fid: FnId,
        values: Vec<(String, TExpr)>,
        inst: Option<Rc<Instance>>,
        span: Span,
    ) -> TExpr {
        let (decl, module) = (self.fns[fid].decl, self.fns[fid].module);
        let ret = decl.ret.as_ref().and_then(|t| self.resolve_type(module, t));
        let ret_ty = ret.clone().unwrap_or(Type::Unit);
        if cx.generic || values.iter().any(|(_, v)| v.is_opaque()) {
            return TExpr::opaque(ret_ty, span);
        }
        for (_, v) in &values {
            if !self.require_const(v, "an argument of a `comptime fn`") {
                return TExpr::error(span);
            }
        }
        if self.comptime_depth >= MAX_DEPTH {
            self.error(
                codes::COMPTIME_DEPTH,
                format!("compile-time calls nest deeper than {MAX_DEPTH} (endless recursion?)"),
                span,
            );
            return TExpr::error(span);
        }
        self.comptime_depth += 1;
        let mut ncx = Ctx::new(module, Mode::Comptime);
        ncx.func = Some(fid);
        if let Some(inst) = &inst {
            bind_instance(&mut ncx, inst);
        }
        for (n, v) in values {
            ncx.bind(&n, v, false);
        }
        let flow = self.exec_block(&mut ncx, &decl.body.stmts, &mut Sink::None);
        self.comptime_depth -= 1;
        match flow {
            Flow::Return(Some(v), rspan) => {
                if v.is_error() {
                    return TExpr::error(span);
                }
                match &ret {
                    Some(t) => {
                        if !self.check_assignable(&v, t, rspan) {
                            return TExpr::error(span);
                        }
                        let mut v = v.with_span(span);
                        v.ty = t.clone();
                        v
                    }
                    None => v.with_span(span),
                }
            }
            _ => {
                if ret.as_ref().is_some_and(|t| *t != Type::Unit) {
                    self.error(
                        codes::MISSING_RETURN,
                        format!("`{}` ended without returning a value", decl.name.text),
                        span,
                    );
                    return TExpr::error(span);
                }
                TExpr::unit(span)
            }
        }
    }

    /// Specialises an effect/trigger function for these arguments and the
    /// caller's scope; returns the call site.
    fn specialize(
        &mut self,
        cx: &mut Ctx,
        fid: FnId,
        recv: Option<ScopeVal>,
        inst: Option<Rc<Instance>>,
        values: Vec<(String, TExpr)>,
        span: Span,
    ) -> TExpr {
        let (decl, module, owner, base, hint) = {
            let f = &self.fns[fid];
            (f.decl, f.module, f.owner.clone(), f.base.clone(), f.hint)
        };
        let is_trigger = decl.kind == FnKind::Trigger;
        let scope_ty = match &owner {
            Owner::Extend(t) => Some(t.clone()),
            _ => recv
                .as_ref()
                .map(|s| s.ty.clone())
                .unwrap_or_else(|| cx.scope_ty()),
        };
        let chain = recv
            .as_ref()
            .map(|s| s.chain(cx.depth()))
            .unwrap_or_default();
        let call_depth = cx.depth() + chain.len() as i32;
        let mut key = format!(
            "{fid}|{scope_ty:?}|{}",
            inst.as_ref().map(|i| i.key.clone()).unwrap_or_default()
        );
        let mut binds = Vec::new();
        let mut runtime = Vec::new();
        for (n, v) in values {
            match &v.kind {
                TKind::Const(Value::Scope(sv)) => {
                    let rebased = Value::Scope(sv.rebase(call_depth));
                    key.push_str(&format!("|{n}={}", value_key(&rebased)));
                    binds.push((n, TExpr::constant(rebased, v.ty.clone(), v.span)));
                }
                TKind::Const(val) => {
                    key.push_str(&format!("|{n}={}", value_key(val)));
                    binds.push((n, v));
                }
                TKind::Var { .. } | TKind::Prop { .. } | TKind::GameValue { .. } if !is_trigger => {
                    // Stored with a variable effect: game values as they are.
                    let Some((arg, _)) = self.var_value(cx, &v, v.span) else {
                        return TExpr::error(span);
                    };
                    key.push_str(&format!("|{n}=rt"));
                    runtime.push((n, v.ty.clone(), arg));
                }
                TKind::Var { .. } => {
                    self.error(
                        codes::RUNTIME_MATH,
                        "a trigger function needs arguments known at compile time",
                        v.span,
                    );
                    return TExpr::error(span);
                }
                TKind::Opaque => binds.push((n, v)),
                TKind::Error => return TExpr::error(span),
                _ => {
                    self.error(
                        codes::RUNTIME_MATH,
                        "this value cannot be passed to a function; store it in a `var` first",
                        v.span,
                    );
                    return TExpr::error(span);
                }
            }
        }
        let name = match self.specs.get(&key) {
            Some(&i) => self.out_fns[i].name.clone(),
            None => {
                let count = self.spec_counts.entry(fid).or_insert(0);
                *count += 1;
                let name = if *count == 1 {
                    base.clone()
                } else {
                    format!("{base}_{count}")
                };
                if let Err(d) = self.fn_names.insert(name.clone(), decl.name.span) {
                    self.push(d);
                }
                let idx = self.out_fns.len();
                self.out_fns.push(FnDef {
                    name: name.clone(),
                    body: if is_trigger {
                        FnBody::Trigger(IrTrigger::Always(true))
                    } else {
                        FnBody::Effect(Vec::new())
                    },
                    hint,
                    external_uses: 0,
                    span: decl.name.span,
                });
                self.specs.insert(key, idx);
                let mut ncx = Ctx::new(
                    module,
                    if is_trigger {
                        Mode::Trigger
                    } else {
                        Mode::Effect
                    },
                );
                ncx.scopes = vec![scope_ty];
                ncx.root_ty = cx.root_ty.clone();
                ncx.func = Some(fid);
                if let Some(inst) = &inst {
                    bind_instance(&mut ncx, inst);
                }
                for (n, v) in binds {
                    ncx.bind(&n, v, false);
                }
                for (n, ty, _) in &runtime {
                    // Known as a temporary before the body reads it (it
                    // needs no copy when the body changes scope).
                    let arg_var = self.persistent_or_temp(&format!("{name}_{n}"));
                    self.temporaries.insert(arg_var.clone());
                    let var = TExpr {
                        ty: ty.clone(),
                        kind: TKind::Var {
                            name: arg_var,
                            scope: None,
                        },
                        span,
                    };
                    ncx.bind(n, var, false);
                }
                self.note_region(&ncx, decl.body.span);
                let before = self.diags.len();
                let body = if is_trigger {
                    self.missing_return = false;
                    let stmts: Vec<_> = decl.body.stmts.iter().collect();
                    let t = self.trigger_fn_body(&mut ncx, &stmts);
                    FnBody::Trigger(t.unwrap_or(IrTrigger::Always(false)))
                } else {
                    FnBody::Effect(self.effect_block(&mut ncx, &decl.body.stmts))
                };
                for d in &mut self.diags[before..] {
                    if d.severity == march_diagnostics::Severity::Error && d.primary.span != span {
                        d.secondary.push(march_diagnostics::Label {
                            span,
                            message: "in this call".into(),
                        });
                    }
                }
                self.out_fns[idx].body = body;
                name
            }
        };
        for (n, _, arg) in runtime {
            let var = self.persistent_or_temp(&format!("{name}_{n}"));
            self.temporaries.insert(var.clone());
            let set = self.effect_set(var, arg, span);
            cx.pre.push(set);
        }
        if is_trigger {
            let t = wrap_trigger(&chain, IrTrigger::CallScripted { name, span }, span);
            TExpr::cond(t, span)
        } else {
            let e = wrap_effects(&chain, vec![IrEffect::CallScripted { name, span }], span);
            cx.pre.extend(e);
            TExpr::unit(span)
        }
    }

    // ---- builtins ---------------------------------------------------------

    fn one_const_arg(
        &mut self,
        cx: &mut Ctx,
        args: &[Arg],
        ty: &Type,
        what: &str,
        span: Span,
    ) -> Option<Value> {
        if args.len() != 1 || args[0].name.is_some() {
            self.error(codes::BAD_ARGS, format!("{what} takes one argument"), span);
            return None;
        }
        let v = self.expr(cx, &args[0].value, Some(ty));
        if !self.check_assignable(&v, ty, args[0].value.span) {
            return None;
        }
        match v.kind {
            TKind::Const(val) => Some(val),
            TKind::Opaque | TKind::Error => None,
            _ => {
                self.not_const(what, v.span);
                None
            }
        }
    }

    fn builtin_mod(&mut self, cx: &mut Ctx, args: &[Arg], span: Span) -> TExpr {
        match self.one_const_arg(cx, args, &Type::String, "`mod(…)`", span) {
            Some(Value::Str(s))
                if self
                    .input
                    .variant
                    .known_mods
                    .as_ref()
                    .is_some_and(|known| !known.contains(&s)) =>
            {
                let known = self.input.variant.known_mods.clone().unwrap_or_default();
                let help = if known.is_empty() {
                    "`mod.toml` has no `[mods]`; add the other mod there first".to_owned()
                } else {
                    format!(
                        "`[mods]` keys: {}",
                        known
                            .iter()
                            .map(|k| format!("`{k}`"))
                            .collect::<Vec<_>>()
                            .join(", ")
                    )
                };
                self.push(
                    march_diagnostics::Diagnostic::error(
                        codes::UNKNOWN_MOD,
                        format!("`mod(\"{s}\")`: `{s}` is not a key of `[mods]` in `mod.toml`"),
                        span,
                    )
                    .with_help(help),
                );
                TExpr::error(span)
            }
            Some(Value::Str(s)) => TExpr::constant(
                Value::Bool(self.input.variant.mods.contains(&s)),
                Type::Bool,
                span,
            ),
            _ => TExpr::error(span),
        }
    }

    fn builtin_len(&mut self, cx: &mut Ctx, args: &[Arg], span: Span) -> TExpr {
        if args.len() != 1 {
            self.error(codes::BAD_ARGS, "`len(…)` takes one argument", span);
            return TExpr::error(span);
        }
        let v = self.expr(cx, &args[0].value, None);
        let int = Type::Int(UnitKind::None);
        match &v.kind {
            TKind::Const(Value::List(l)) => TExpr::constant(Value::Int(l.len() as i64), int, span),
            TKind::Const(Value::Str(s)) => {
                TExpr::constant(Value::Int(s.chars().count() as i64), int, span)
            }
            TKind::Opaque | TKind::Error => TExpr::opaque(int, span),
            _ => {
                self.error(
                    codes::TYPE_MISMATCH,
                    format!("`len` needs a List or String, found {}", v.ty),
                    v.span,
                );
                TExpr::error(span)
            }
        }
    }

    fn builtin_range(&mut self, cx: &mut Ctx, args: &[Arg], span: Span) -> TExpr {
        let int = Type::Int(UnitKind::None);
        let list = Type::List(Box::new(int.clone()));
        if args.len() != 2 {
            self.error(
                codes::BAD_ARGS,
                "`range(from, to)` takes two arguments",
                span,
            );
            return TExpr::error(span);
        }
        let a = self.expr(cx, &args[0].value, Some(&int));
        let b = self.expr(cx, &args[1].value, Some(&int));
        match (&a.kind, &b.kind) {
            (TKind::Const(Value::Int(x)), TKind::Const(Value::Int(y))) => {
                if y.saturating_sub(*x) > 100_000 {
                    self.error(
                        codes::EVAL,
                        "range too large (more than 100000 values)",
                        span,
                    );
                    return TExpr::error(span);
                }
                let items = (*x..*y).map(Value::Int).collect();
                TExpr::constant(Value::List(items), list, span)
            }
            (TKind::Opaque, _) | (_, TKind::Opaque) => TExpr::opaque(list, span),
            _ => {
                self.error(
                    codes::TYPE_MISMATCH,
                    "`range` needs two compile-time Ints",
                    span,
                );
                TExpr::error(span)
            }
        }
    }

    /// `State(6)`: a game object by id.
    fn scope_ctor(&mut self, cx: &mut Ctx, ty: &str, args: &[Arg], span: Span) -> TExpr {
        if args.len() != 1 || args[0].name.is_some() {
            self.error(
                codes::BAD_ARGS,
                format!("`{ty}(…)` takes one id: `{ty}(6)`"),
                span,
            );
            return TExpr::error(span);
        }
        let v = self.expr(cx, &args[0].value, None);
        let id = match &v.kind {
            TKind::Const(Value::Int(i)) => i.to_string(),
            TKind::Const(Value::Str(s)) | TKind::Const(Value::Ident(s)) => s.clone(),
            TKind::Opaque => return TExpr::opaque(Type::Scope(ty.into()), span),
            TKind::Error => return TExpr::error(span),
            TKind::Const(_) => {
                self.error(
                    codes::TYPE_MISMATCH,
                    format!("a {ty} id is a number or string, found {}", v.ty),
                    v.span,
                );
                return TExpr::error(span);
            }
            _ => {
                self.not_const("a game object id", v.span);
                return TExpr::error(span);
            }
        };
        self.literal_scope(ty, &id, span)
    }
}

/// Binds every level's parameters and constants of a class instance.
pub(crate) fn bind_instance(cx: &mut Ctx, inst: &Instance) {
    for l in &inst.levels {
        for (n, v) in &l.bindings {
            cx.bind(n, v.clone(), false);
        }
    }
}
