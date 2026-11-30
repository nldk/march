//! Lints over the checked program (W1101–W1106). All are warnings and can
//! be silenced with `@allow(<lint name>)` or `@allow(<code>)`.

use crate::codes::*;
use crate::program::{Program, Sites, Uses, collect_uses};
use march_diagnostics::{Diagnostic, Span};
use march_gamepack::checks::{CheckRules, FieldIs, FieldTest, PrerequisiteRule};
use march_gamepack::data::PackData;
use march_ir::ir::{IrArg, IrClause, IrDecl, RefExpr};
use march_pdx::PdxValue;
use std::collections::{BTreeSet, HashMap, HashSet};

/// What the lints need besides the program.
pub struct LintContext<'a> {
    pub rules: &'a CheckRules,
    /// The game pack's data (finds flag parameters of effects/triggers).
    pub pack: &'a PackData,
    /// Every sprite that exists (game, mods, this mod). `None` → unknown,
    /// W1106 is skipped.
    pub known_sprites: Option<&'a BTreeSet<String>>,
}

/// Runs every lint. Diagnostics come grouped by lint, in source order.
pub fn lint(program: &Program, ctx: &LintContext) -> Vec<Diagnostic> {
    let uses = collect_uses(program, ctx.pack, &ctx.rules.flag_kinds);
    let mut out = Vec::new();
    never_fired(program, ctx.rules, &uses, &mut out);
    for rule in &ctx.rules.prerequisites {
        never_available(program, rule, &mut out);
    }
    flags(program, &uses, &mut out);
    missing_loc(program, ctx.rules, &mut out);
    if let Some(known) = ctx.known_sprites {
        missing_icons(program, ctx.rules, known, &mut out);
    }
    out
}

fn lint_name(code: &str) -> &'static str {
    LINT_NAMES
        .iter()
        .find(|(_, c)| *c == code)
        .map_or("", |(n, _)| n)
}

fn push(program: &Program, out: &mut Vec<Diagnostic>, d: Diagnostic) {
    if !program.is_allowed(lint_name(d.code), d.code, d.primary.span) {
        out.push(d);
    }
}

fn constant<'a>(decl: &'a IrDecl, field: &str) -> Option<&'a PdxValue> {
    match &decl.fields.get(field)?.node {
        IrArg::Const(v) => Some(v),
        _ => None,
    }
}

fn passes(decl: &IrDecl, test: &FieldTest) -> bool {
    let Some(v) = constant(decl, &test.field) else {
        return false;
    };
    match (test.is, v) {
        (FieldIs::True, PdxValue::Ident(s)) => matches!(s.as_str(), "yes" | "true"),
        (FieldIs::True, PdxValue::Int(i)) => *i != 0,
        (FieldIs::False, PdxValue::Ident(s)) => matches!(s.as_str(), "no" | "false"),
        (FieldIs::False, PdxValue::Int(i)) => *i == 0,
        (FieldIs::NonZero, PdxValue::Int(i)) => *i != 0,
        (FieldIs::NonZero, PdxValue::Fixed(f)) => f.0 != 0,
        (FieldIs::NonEmpty, PdxValue::Ident(s) | PdxValue::Str(s)) => !s.is_empty(),
        _ => false,
    }
}

fn exempt(decl: &IrDecl, unless: &[FieldTest]) -> bool {
    unless.iter().any(|t| passes(decl, t))
}

/// W1101.
fn never_fired(program: &Program, rules: &CheckRules, uses: &Uses, out: &mut Vec<Diagnostic>) {
    for decl in program.decls() {
        let Some(rule) = rules
            .unreferenced
            .iter()
            .find(|r| r.construct == decl.construct)
        else {
            continue;
        };
        let id = &decl.generated_id;
        if exempt(decl, &rule.unless)
            || uses.mentioned.contains(id)
            || uses.raw.contains(id)
            || program.externals.contains(id)
        {
            continue;
        }
        let d = Diagnostic::warning(
            NEVER_FIRED,
            format!(
                "{} `{id}` is never fired: nothing in the mod triggers it",
                decl.construct
            ),
            decl.span,
        )
        .with_help(
            "fire it from an effect or let the game fire it on its own; \
             if another mod or the game fires it, add @allow(neverFired)",
        );
        push(program, out, d);
    }
}

fn ref_ids(r: &RefExpr, out: &mut Vec<String>) {
    match r {
        RefExpr::Id(x) => out.push(x.clone()),
        RefExpr::And(v) | RefExpr::Or(v) => v.iter().for_each(|r| ref_ids(r, out)),
    }
}

struct Graph<'a> {
    decls: Vec<&'a IrDecl>,
    index: HashMap<&'a str, usize>,
    requires: Vec<Option<&'a RefExpr>>,
    excludes: HashSet<(usize, usize)>,
}

impl Graph<'_> {
    fn excl(&self, a: usize, b: usize) -> bool {
        self.excludes.contains(&(a, b))
    }

    /// Whether `expr` holds for focus `i` given the available set.
    fn eval(&self, i: usize, expr: &RefExpr, avail: &[bool]) -> bool {
        match expr {
            RefExpr::Id(x) => match self.index.get(x.as_str()) {
                None => true,
                Some(&j) => avail[j] && !self.excl(i, j),
            },
            RefExpr::And(v) => {
                v.iter().all(|e| self.eval(i, e, avail)) && self.clashing_pair(v).is_none()
            }
            RefExpr::Or(v) => v.iter().any(|e| self.eval(i, e, avail)),
        }
    }

    /// Two plain IDs required together that exclude each other.
    fn clashing_pair(&self, v: &[RefExpr]) -> Option<(usize, usize)> {
        let ids: Vec<usize> = v
            .iter()
            .filter_map(|e| match e {
                RefExpr::Id(x) => self.index.get(x.as_str()).copied(),
                _ => None,
            })
            .collect();
        ids.iter()
            .enumerate()
            .flat_map(|(n, &a)| ids[n + 1..].iter().map(move |&b| (a, b)))
            .find(|&(a, b)| self.excl(a, b))
    }

    fn prereqs(&self, i: usize) -> Vec<usize> {
        let mut ids = Vec::new();
        if let Some(r) = self.requires[i] {
            ref_ids(r, &mut ids);
        }
        ids.iter()
            .filter_map(|x| self.index.get(x.as_str()).copied())
            .collect()
    }

    /// A path `i → … → i` over unavailable prerequisites, if any.
    fn cycle(&self, i: usize, avail: &[bool]) -> Option<Vec<usize>> {
        fn dfs(
            g: &Graph,
            at: usize,
            goal: usize,
            avail: &[bool],
            seen: &mut Vec<bool>,
            path: &mut Vec<usize>,
        ) -> bool {
            for next in g.prereqs(at) {
                if avail[next] {
                    continue;
                }
                if next == goal {
                    path.push(next);
                    return true;
                }
                if !seen[next] {
                    seen[next] = true;
                    path.push(next);
                    if dfs(g, next, goal, avail, seen, path) {
                        return true;
                    }
                    path.pop();
                }
            }
            false
        }
        let mut seen = vec![false; self.decls.len()];
        let mut path = vec![i];
        dfs(self, i, i, avail, &mut seen, &mut path).then_some(path)
    }

    fn name(&self, i: usize) -> &str {
        &self.decls[i].generated_id
    }

    fn reason(&self, i: usize, avail: &[bool]) -> String {
        if let Some(path) = self.cycle(i, avail) {
            let names: Vec<&str> = path.iter().map(|&j| self.name(j)).collect();
            return format!("its prerequisites form a cycle: {}", names.join(" → "));
        }
        let prereqs = self.prereqs(i);
        if let Some(&j) = prereqs.iter().find(|&&j| self.excl(i, j)) {
            return format!(
                "it is mutually exclusive with its prerequisite `{}`",
                self.name(j)
            );
        }
        if let Some(RefExpr::And(v)) = self.requires[i]
            && let Some((a, b)) = self.clashing_pair(v)
        {
            return format!(
                "it requires both `{}` and `{}`, which are mutually exclusive",
                self.name(a),
                self.name(b)
            );
        }
        match prereqs.iter().find(|&&j| !avail[j]) {
            Some(&j) => format!(
                "it requires `{}`, which can never become available",
                self.name(j)
            ),
            None => "its prerequisites can never be completed together".to_owned(),
        }
    }
}

/// W1102: a fixpoint over the prerequisite graph. A prerequisite outside
/// the mod counts as completable.
fn never_available(program: &Program, rule: &PrerequisiteRule, out: &mut Vec<Diagnostic>) {
    let decls: Vec<&IrDecl> = program
        .decls()
        .into_iter()
        .filter(|d| d.construct == rule.construct)
        .collect();
    let index: HashMap<&str, usize> = decls
        .iter()
        .enumerate()
        .map(|(i, d)| (d.generated_id.as_str(), i))
        .collect();
    fn refs<'d>(d: &'d IrDecl, clause: &str) -> Option<&'d RefExpr> {
        match d.clauses.get(clause) {
            Some(IrClause::Refs(r)) => Some(r),
            _ => None,
        }
    }
    let requires: Vec<Option<&RefExpr>> = decls.iter().map(|d| refs(d, &rule.requires)).collect();
    let mut excludes = HashSet::new();
    if let Some(clause) = &rule.excludes {
        for (i, d) in decls.iter().enumerate() {
            let mut ids = Vec::new();
            if let Some(r) = refs(d, clause) {
                ref_ids(r, &mut ids);
            }
            for j in ids.iter().filter_map(|x| index.get(x.as_str())) {
                excludes.insert((i, *j));
                excludes.insert((*j, i));
            }
        }
    }
    let g = Graph {
        decls,
        index,
        requires,
        excludes,
    };
    let mut avail = vec![false; g.decls.len()];
    loop {
        let mut changed = false;
        for i in 0..g.decls.len() {
            if !avail[i] && g.requires[i].is_none_or(|r| g.eval(i, r, &avail)) {
                avail[i] = true;
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    for (i, decl) in g.decls.iter().enumerate() {
        if avail[i] {
            continue;
        }
        let d = Diagnostic::warning(
            NEVER_AVAILABLE,
            format!(
                "{} `{}` can never become available",
                decl.construct, decl.generated_id
            ),
            decl.span,
        )
        .with_help(g.reason(i, &avail));
        push(program, out, d);
    }
}

/// W1103 / W1104.
fn flags(program: &Program, uses: &Uses, out: &mut Vec<Diagnostic>) {
    let skip = |name: &str, sites: &Sites, code: &str| {
        program.externals.contains(name)
            || uses.raw.contains(name)
            || sites
                .spans
                .iter()
                .any(|s| program.is_allowed(lint_name(code), code, *s))
    };
    for (name, sites) in &uses.reads {
        if !uses.writes.contains_key(name) && !skip(name, sites, NEVER_SET) {
            out.push(
                Diagnostic::warning(
                    NEVER_SET,
                    format!("{} `{name}` is checked but never set", sites.kind),
                    sites.spans[0],
                )
                .with_help(
                    "set it somewhere; if the game or another mod sets it, declare it \
                     `extern` or add @allow(neverSet)",
                ),
            );
        }
    }
    for (name, sites) in &uses.writes {
        if !uses.reads.contains_key(name) && !skip(name, sites, NEVER_CHECKED) {
            out.push(
                Diagnostic::warning(
                    NEVER_CHECKED,
                    format!("{} `{name}` is set but never checked", sites.kind),
                    sites.spans[0],
                )
                .with_help(
                    "check it somewhere or stop setting it; if another mod reads it, \
                     add @allow(neverChecked)",
                ),
            );
        }
    }
}

fn is_empty_text(decl: &IrDecl, field: &str) -> bool {
    match decl.fields.get(field).map(|f| &f.node) {
        None => true,
        Some(IrArg::Const(PdxValue::Str(s) | PdxValue::Ident(s))) => s.is_empty(),
        Some(_) => false,
    }
}

/// W1105.
fn missing_loc(program: &Program, rules: &CheckRules, out: &mut Vec<Diagnostic>) {
    let loc: HashSet<&str> = program
        .loc_entries()
        .into_iter()
        .filter(|l| !l.text.is_empty())
        .map(|l| l.key.as_str())
        .collect();
    for decl in program.decls() {
        for rule in rules
            .visible_text
            .iter()
            .filter(|r| r.construct == decl.construct)
        {
            let key = rule.loc_key.replace("{id}", &decl.generated_id);
            if exempt(decl, &rule.unless)
                || !is_empty_text(decl, &rule.field)
                || loc.contains(key.as_str())
            {
                continue;
            }
            let d = Diagnostic::warning(
                MISSING_LOC,
                format!(
                    "{} `{}` has no {} text (localisation `{key}` is missing)",
                    decl.construct, decl.generated_id, rule.field
                ),
                decl.span,
            )
            .with_help(format!("set `{} = \"…\"`", rule.field));
            push(program, out, d);
        }
    }
}

/// W1106.
fn missing_icons(
    program: &Program,
    rules: &CheckRules,
    known: &BTreeSet<String>,
    out: &mut Vec<Diagnostic>,
) {
    for decl in program.decls() {
        for rule in rules.icons.iter().filter(|r| r.construct == decl.construct) {
            if exempt(decl, &rule.unless) {
                continue;
            }
            let (value, span): (Option<String>, Span) = match decl.fields.get(&rule.field) {
                Some(f) => match &f.node {
                    IrArg::Const(PdxValue::Ident(s) | PdxValue::Str(s)) => {
                        (Some(s.clone()), f.span)
                    }
                    _ => (None, f.span),
                },
                None => (rule.default.clone(), decl.span),
            };
            let Some(value) = value.filter(|v| !v.is_empty()) else {
                continue;
            };
            let sprite = if value.starts_with(&rule.prefix) {
                value
            } else {
                format!("{}{value}", rule.prefix)
            };
            if known.contains(&sprite) {
                continue;
            }
            let d = Diagnostic::warning(
                MISSING_ICON,
                format!(
                    "sprite `{sprite}` ({} of {} `{}`) does not exist",
                    rule.field, decl.construct, decl.generated_id
                ),
                span,
            )
            .with_help("add the image to the mod's icon folder or use an existing sprite");
            push(program, out, d);
        }
    }
}
