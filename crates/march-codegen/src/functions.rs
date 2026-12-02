//! Generated `effect`/`trigger` functions: decide inline / scripted / dropped
//! (spec §5.4) and inline at IR level.

use march_diagnostics::{Diagnostic, Span};
use march_ir::ir::{IrBlock, IrClause, IrDecl, IrEffect, IrTrigger};
use std::collections::{BTreeMap, HashMap, HashSet};

/// A function body after type checking.
#[derive(Debug, Clone, PartialEq)]
pub enum FnBody {
    Effect(Vec<IrEffect>),
    Trigger(IrTrigger),
}

impl FnBody {
    fn kind(&self) -> Kind {
        match self {
            FnBody::Effect(_) => Kind::Effect,
            FnBody::Trigger(_) => Kind::Trigger,
        }
    }
}

/// `@inline` / `@scriptedEffect` on the function, or neither.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EmitHint {
    #[default]
    Auto,
    Inline,
    Scripted,
}

/// One generated `effect` or `trigger` function (including `extend` methods).
/// Calls to it appear in IR as `IrEffect::CallScripted` / `IrTrigger::CallScripted`
/// with the same `name`.
#[derive(Debug, Clone, PartialEq)]
pub struct FnDef {
    /// Final game-side name (`<mod_id>__name`), used if it becomes scripted.
    pub name: String,
    pub body: FnBody,
    pub hint: EmitHint,
    /// Uses codegen cannot see (e.g. a `paradox { }` block calling it by name).
    /// Any such use makes an `Auto` function scripted.
    pub external_uses: u32,
    pub span: Span,
}

/// What became of a function.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Emission {
    Inline,
    Scripted,
    Dropped,
}

/// Functions whose own body has at most this many IR nodes are inlined even
/// when used many times.
pub const INLINE_MAX_SIZE: usize = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Effect,
    Trigger,
}

/// The inline/scripted decision for every function, plus bodies with inlined
/// callees already spliced in.
#[derive(Debug, Clone, Default)]
pub struct FnPlan {
    decisions: BTreeMap<String, Emission>,
    /// Inlined bodies of `Inline` and `Scripted` functions.
    bodies: HashMap<String, FnBody>,
    /// Scripted functions in input order.
    order: Vec<String>,
    kinds: HashMap<String, Kind>,
}

/// Number of IR nodes in a function's own body.
pub fn ir_size(body: &FnBody) -> usize {
    match body {
        FnBody::Effect(effects) => effects.iter().map(effect_size).sum(),
        FnBody::Trigger(t) => trigger_size(t),
    }
}

fn effect_size(e: &IrEffect) -> usize {
    1 + match e {
        IrEffect::If {
            cond, then, els, ..
        } => {
            trigger_size(cond)
                + then.iter().map(effect_size).sum::<usize>()
                + els.iter().map(effect_size).sum::<usize>()
        }
        IrEffect::Scoped { body, .. } => body.iter().map(effect_size).sum(),
        IrEffect::Iterate { filter, body, .. } => {
            filter.as_ref().map_or(0, trigger_size) + body.iter().map(effect_size).sum::<usize>()
        }
        _ => 0,
    }
}

fn trigger_size(t: &IrTrigger) -> usize {
    1 + match t {
        IrTrigger::And(items) | IrTrigger::Or(items) => items.iter().map(trigger_size).sum(),
        IrTrigger::Not(inner) => trigger_size(inner),
        IrTrigger::Scoped { body, .. } | IrTrigger::Any { body, .. } => trigger_size(body),
        _ => 0,
    }
}

/// A call site: (name, context it appears in, span).
type Site = (String, Kind, Span);

fn effect_sites(effects: &[IrEffect], out: &mut Vec<Site>) {
    for e in effects {
        match e {
            IrEffect::CallScripted { name, span } => out.push((name.clone(), Kind::Effect, *span)),
            IrEffect::If {
                cond, then, els, ..
            } => {
                trigger_sites(cond, out);
                effect_sites(then, out);
                effect_sites(els, out);
            }
            IrEffect::Scoped { body, .. } => effect_sites(body, out),
            IrEffect::Iterate { filter, body, .. } => {
                if let Some(f) = filter {
                    trigger_sites(f, out);
                }
                effect_sites(body, out);
            }
            _ => {}
        }
    }
}

fn trigger_sites(t: &IrTrigger, out: &mut Vec<Site>) {
    match t {
        IrTrigger::CallScripted { name, span } => out.push((name.clone(), Kind::Trigger, *span)),
        IrTrigger::And(items) | IrTrigger::Or(items) => {
            for i in items {
                trigger_sites(i, out);
            }
        }
        IrTrigger::Not(inner) => trigger_sites(inner, out),
        IrTrigger::Scoped { body, .. } | IrTrigger::Any { body, .. } => trigger_sites(body, out),
        _ => {}
    }
}

fn body_sites(body: &FnBody, out: &mut Vec<Site>) {
    match body {
        FnBody::Effect(e) => effect_sites(e, out),
        FnBody::Trigger(t) => trigger_sites(t, out),
    }
}

fn decl_sites(decl: &IrDecl, out: &mut Vec<Site>) {
    for clause in decl.clauses.values() {
        if let IrClause::Trigger(t) = clause {
            trigger_sites(t, out);
        }
    }
    for block in decl.blocks.values() {
        match block {
            IrBlock::Effect(e) => effect_sites(e, out),
            IrBlock::Trigger(t) => trigger_sites(t, out),
            IrBlock::Modifiers(_) | IrBlock::Entries(_) => {}
        }
    }
    for child in &decl.children {
        decl_sites(child, out);
    }
}

impl FnPlan {
    /// Plans `fns` given the declarations that use them. Diagnostics: E1201
    /// (recursion reached code generation), E1202 (effect function called as a
    /// trigger or the other way round).
    pub fn new(fns: &[FnDef], decls: &[&IrDecl]) -> (FnPlan, Vec<Diagnostic>) {
        let mut diags = Vec::new();
        let by_name: HashMap<&str, &FnDef> = fns.iter().map(|f| (f.name.as_str(), f)).collect();
        let kinds: HashMap<String, Kind> = fns
            .iter()
            .map(|f| (f.name.clone(), f.body.kind()))
            .collect();

        // Keep only well-kinded sites of known functions; report the rest.
        let mut check = |sites: Vec<Site>| -> Vec<(String, Span)> {
            sites
                .into_iter()
                .filter_map(|(name, kind, span)| match kinds.get(&name) {
                    None => None,
                    Some(k) if *k == kind => Some((name, span)),
                    Some(k) => {
                        let (what, used) = match k {
                            Kind::Effect => ("an effect", "a condition"),
                            Kind::Trigger => ("a trigger", "a statement"),
                        };
                        diags.push(Diagnostic::error(
                            "E1202",
                            format!("`{name}` is {what} function but is used as {used}"),
                            span,
                        ));
                        None
                    }
                })
                .collect()
        };

        let mut root_sites = Vec::new();
        for d in decls {
            decl_sites(d, &mut root_sites);
        }
        let root_sites = check(root_sites);
        // Callee counts per function, in first-call order.
        let mut edges: HashMap<&str, Vec<(String, u32)>> = HashMap::new();
        for f in fns {
            let mut sites = Vec::new();
            body_sites(&f.body, &mut sites);
            let mut counts: Vec<(String, u32)> = Vec::new();
            for (name, _) in check(sites) {
                match counts.iter_mut().find(|(n, _)| *n == name) {
                    Some((_, c)) => *c += 1,
                    None => counts.push((name, 1)),
                }
            }
            edges.insert(f.name.as_str(), counts);
        }

        // Break cycles (the checker rejects recursion, E0501; this only guards).
        let mut forced_scripted: HashSet<String> = HashSet::new();
        let mut state: HashMap<&str, u8> = HashMap::new(); // 1 = on stack, 2 = done
        fn dfs<'a>(
            f: &'a str,
            edges: &mut HashMap<&'a str, Vec<(String, u32)>>,
            state: &mut HashMap<&'a str, u8>,
            by_name: &HashMap<&'a str, &'a FnDef>,
            forced: &mut HashSet<String>,
            diags: &mut Vec<Diagnostic>,
        ) {
            state.insert(f, 1);
            let callees = edges.get(f).cloned().unwrap_or_default();
            let mut kept = Vec::new();
            for (g, count) in callees {
                let g_def = by_name[g.as_str()];
                match state.get(g.as_str()) {
                    Some(1) => {
                        diags.push(Diagnostic::error(
                            "E1201",
                            format!("recursive call from `{f}` to `{g}`"),
                            by_name[f].span,
                        ));
                        forced.insert(g);
                    }
                    Some(_) => kept.push((g, count)),
                    None => {
                        dfs(g_def.name.as_str(), edges, state, by_name, forced, diags);
                        kept.push((g, count));
                    }
                }
            }
            edges.insert(f, kept);
            state.insert(f, 2);
        }
        for f in fns {
            if !state.contains_key(f.name.as_str()) {
                dfs(
                    &f.name,
                    &mut edges,
                    &mut state,
                    &by_name,
                    &mut forced_scripted,
                    &mut diags,
                );
            }
        }

        // Topological order, callers first (Kahn).
        let mut indegree: HashMap<&str, usize> = fns.iter().map(|f| (f.name.as_str(), 0)).collect();
        for callees in edges.values() {
            for (g, _) in callees {
                *indegree.get_mut(g.as_str()).expect("known") += 1;
            }
        }
        let mut ready: Vec<&str> = fns
            .iter()
            .map(|f| f.name.as_str())
            .filter(|n| indegree[n] == 0)
            .collect();
        ready.reverse();
        let mut topo = Vec::with_capacity(fns.len());
        while let Some(f) = ready.pop() {
            topo.push(f);
            for (g, _) in edges[f].iter().rev() {
                let d = indegree.get_mut(g.as_str()).expect("known");
                *d -= 1;
                if *d == 0 {
                    ready.push(by_name[g.as_str()].name.as_str());
                }
            }
        }

        let mut uses: HashMap<&str, u64> = fns
            .iter()
            .map(|f| (f.name.as_str(), u64::from(f.external_uses)))
            .collect();
        for (name, _) in &root_sites {
            *uses.get_mut(name.as_str()).expect("known") += 1;
        }
        let mut decisions = BTreeMap::new();
        for &f in &topo {
            let def = by_name[f];
            let n = uses[f];
            let decision = if def.hint == EmitHint::Scripted
                || def.external_uses > 0
                || forced_scripted.contains(f)
            {
                Emission::Scripted
            } else if n == 0 {
                Emission::Dropped
            } else if def.hint == EmitHint::Inline
                || n == 1
                || ir_size(&def.body) <= INLINE_MAX_SIZE
            {
                Emission::Inline
            } else {
                Emission::Scripted
            };
            decisions.insert(f.to_string(), decision);
            let copies = match decision {
                Emission::Inline => n,
                Emission::Scripted => 1,
                Emission::Dropped => 0,
            };
            for (g, count) in &edges[f] {
                *uses.get_mut(g.as_str()).expect("known") += copies * u64::from(*count);
            }
        }

        let mut seen = HashSet::new();
        let order = fns
            .iter()
            .map(|f| f.name.clone())
            .filter(|n| decisions.get(n) == Some(&Emission::Scripted) && seen.insert(n.clone()))
            .collect();
        let mut plan = FnPlan {
            decisions,
            bodies: HashMap::new(),
            order,
            kinds,
        };
        // Callees first, so their inlined bodies exist when callers need them.
        for &f in topo.iter().rev() {
            if plan.decisions[f] == Emission::Dropped {
                continue;
            }
            let body = match &by_name[f].body {
                FnBody::Effect(e) => FnBody::Effect(plan.inline_effects(e)),
                FnBody::Trigger(t) => FnBody::Trigger(plan.inline_trigger(t)),
            };
            plan.bodies.insert(f.to_string(), body);
        }
        (plan, diags)
    }

    pub fn emission(&self, name: &str) -> Option<Emission> {
        self.decisions.get(name).copied()
    }

    pub fn decisions(&self) -> &BTreeMap<String, Emission> {
        &self.decisions
    }

    /// Scripted functions in input order, with inlined callees spliced in.
    pub fn scripted(&self) -> impl Iterator<Item = (&str, &FnBody)> {
        self.order
            .iter()
            .filter_map(|n| Some((n.as_str(), self.bodies.get(n)?)))
    }

    fn inlined(&self, name: &str, kind: Kind) -> Option<&FnBody> {
        if self.decisions.get(name) != Some(&Emission::Inline)
            || self.kinds.get(name) != Some(&kind)
        {
            return None;
        }
        self.bodies.get(name)
    }

    /// Replaces calls to inlined effect functions with their bodies.
    pub fn inline_effects(&self, effects: &[IrEffect]) -> Vec<IrEffect> {
        let mut out = Vec::with_capacity(effects.len());
        for e in effects {
            match e {
                IrEffect::CallScripted { name, .. } => match self.inlined(name, Kind::Effect) {
                    Some(FnBody::Effect(body)) => out.extend(body.iter().cloned()),
                    _ => out.push(e.clone()),
                },
                IrEffect::If {
                    cond,
                    then,
                    els,
                    span,
                } => out.push(IrEffect::If {
                    cond: self.inline_trigger(cond),
                    then: self.inline_effects(then),
                    els: self.inline_effects(els),
                    span: *span,
                }),
                IrEffect::Scoped { target, body, span } => out.push(IrEffect::Scoped {
                    target: target.clone(),
                    body: self.inline_effects(body),
                    span: *span,
                }),
                IrEffect::Iterate {
                    effect_form,
                    filter,
                    body,
                    span,
                } => out.push(IrEffect::Iterate {
                    effect_form: effect_form.clone(),
                    filter: filter.as_ref().map(|f| self.inline_trigger(f)),
                    body: self.inline_effects(body),
                    span: *span,
                }),
                other => out.push(other.clone()),
            }
        }
        out
    }

    /// Replaces calls to inlined trigger functions with their bodies.
    pub fn inline_trigger(&self, t: &IrTrigger) -> IrTrigger {
        match t {
            IrTrigger::CallScripted { name, .. } => match self.inlined(name, Kind::Trigger) {
                Some(FnBody::Trigger(body)) => body.clone(),
                _ => t.clone(),
            },
            IrTrigger::And(items) => {
                IrTrigger::And(items.iter().map(|i| self.inline_trigger(i)).collect())
            }
            IrTrigger::Or(items) => {
                IrTrigger::Or(items.iter().map(|i| self.inline_trigger(i)).collect())
            }
            IrTrigger::Not(inner) => IrTrigger::Not(Box::new(self.inline_trigger(inner))),
            IrTrigger::Scoped { target, body, span } => IrTrigger::Scoped {
                target: target.clone(),
                body: Box::new(self.inline_trigger(body)),
                span: *span,
            },
            IrTrigger::Any {
                trigger_form,
                body,
                span,
            } => IrTrigger::Any {
                trigger_form: trigger_form.clone(),
                body: Box::new(self.inline_trigger(body)),
                span: *span,
            },
            other => other.clone(),
        }
    }

    /// The declaration with inlined calls replaced in clauses, blocks and children.
    pub fn inline_decl(&self, decl: &IrDecl) -> IrDecl {
        let mut out = decl.clone();
        for clause in out.clauses.values_mut() {
            if let IrClause::Trigger(t) = clause {
                *t = self.inline_trigger(t);
            }
        }
        for block in out.blocks.values_mut() {
            *block = match block {
                IrBlock::Effect(e) => IrBlock::Effect(self.inline_effects(e)),
                IrBlock::Trigger(t) => IrBlock::Trigger(self.inline_trigger(t)),
                IrBlock::Modifiers(m) => IrBlock::Modifiers(m.clone()),
                IrBlock::Entries(e) => IrBlock::Entries(e.clone()),
            };
        }
        out.children = decl.children.iter().map(|c| self.inline_decl(c)).collect();
        out
    }
}
