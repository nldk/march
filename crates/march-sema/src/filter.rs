//! `where` filters over the game's objects at compile time.
//!
//! A loop `for (s in states where (s.owner == BEL))` over a compile-time
//! list keeps the elements whose filter is true, evaluated while compiling
//! against [`GameData`]. Two things here share that one step
//! ([`Checker::where_keeps`]):
//!
//! - while checking, every evaluation of such a loop is recorded for tools
//!   ([`crate::symbols::FilterInfo`] in `CheckOutput::symbols.filters`), so
//!   a preview shows exactly what the build kept — with the project's
//!   constants and functions, class instances and specialisations;
//! - [`GameQuery`] evaluates a condition outside a build (no project, only
//!   game data and the pack): ad-hoc filters and the map picker's
//!   constraints (`owner == BEL`).
//!
//! [`GameQuery`] runs on the caller's thread with the checker's step budget;
//! building it indexes the game data once (a few milliseconds for the
//! installed game), every query after that only evaluates.

use crate::checker::Checker;
use crate::ctx::{Ctx, Mode};
use crate::game_index::{GameIndex, GameIndexRef};
use crate::symbols::FilterInfo;
use crate::value::{ScopeBase, ScopeVal, TExpr, Value};
use crate::{CheckInput, SourceInput, Variant};
use march_diagnostics::{Diagnostic, FileId, Severity, Span};
use march_gamepack::{GameData, GamePack};
use march_ir::types::Type;
use march_project::ids::IdRegistry;
use march_project::naming::NameOrigin;
use march_syntax::ast::{Expr, Ident, ItemKind};

/// File id of the condition text in [`GameQuery`] diagnostics; their spans
/// are byte offsets into the condition string.
pub const QUERY_FILE: FileId = FileId(u32::MAX - 7);

/// Text before the condition in the parsed query source.
const PREFIX: &str = "static assert(";

/// The game id of a list element, when it is a game object.
pub(crate) fn element_id(v: &Value) -> Option<String> {
    match v {
        Value::Scope(ScopeVal {
            base: ScopeBase::Literal(id),
            links,
            ..
        }) if links.is_empty() => Some(id.clone()),
        Value::Ident(id) => Some(id.clone()),
        _ => None,
    }
}

/// One evaluation of a `for … where` loop being recorded.
pub(crate) struct FilterRun {
    info: Option<FilterInfo>,
}

impl FilterRun {
    /// Starts recording a loop over a list of `elem` (only lists of game
    /// objects with a filter, outside generic checks, are recorded).
    pub fn start(
        cx: &Ctx,
        span: Span,
        var: &Ident,
        filter: Option<&Expr>,
        elem: &Type,
    ) -> FilterRun {
        let info = match (filter, elem) {
            (Some(f), Type::Scope(kind)) if !cx.generic => Some(FilterInfo {
                span,
                filter: f.span,
                var: var.text.clone(),
                kind: Some(kind.clone()),
                ids: Vec::new(),
                total: 0,
                runs: 1,
                unknown: false,
            }),
            _ => None,
        };
        FilterRun { info }
    }

    /// The filter's answer for element `v`.
    pub fn note(&mut self, v: &Value, keep: Option<bool>) {
        let Some(info) = &mut self.info else {
            return;
        };
        info.total += 1;
        match (keep, element_id(v)) {
            (Some(true), Some(id)) => info.ids.push(id),
            (Some(_), _) => {}
            (None, _) => info.unknown = true,
        }
    }

    pub fn finish(self, checker: &mut Checker<'_>) {
        if let Some(info) = self.info {
            checker.syms.add_filter(info);
        }
    }
}

impl Checker<'_> {
    /// The `where` step of a loop over a compile-time list, with the loop
    /// variable bound: whether the element is kept, `None` when not known
    /// here (an error was reported, or a value is unknown in a generic
    /// check). The caller chooses the mode (compile time for loops in
    /// effects).
    pub(crate) fn where_keeps(&mut self, cx: &mut Ctx, filter: &Expr, what: &str) -> Option<bool> {
        self.const_bool_known(cx, filter, what)
    }
}

/// Evaluates MARCH conditions over the game's objects at compile time,
/// outside a build. See the module docs.
pub struct GameQuery<'a> {
    index: GameIndex<'a>,
    pack: &'a dyn GamePack,
}

/// A parsed condition, ready to evaluate.
struct Parsed {
    input: CheckInput,
}

impl Parsed {
    fn cond(&self) -> &Expr {
        match &self.input.files[0].ast.items[0].kind {
            ItemKind::StaticAssert(sa) => &sa.cond,
            _ => unreachable!("parsed as a static assert"),
        }
    }
}

impl<'a> GameQuery<'a> {
    /// Indexes `game` (once; every query reuses it).
    pub fn new(game: &'a GameData, pack: &'a dyn GamePack) -> GameQuery<'a> {
        GameQuery {
            index: GameIndex::new(game, pack.data()),
            pack,
        }
    }

    /// The ids of the objects `for (<var> in <list> where (<condition>))`
    /// keeps in a build, in list order. `list` is a compile-time list
    /// (`states`, `provinces`, `countries`) or a kind (`State`).
    pub fn filter(
        &self,
        list: &str,
        var: &str,
        condition: &str,
    ) -> Result<Vec<String>, Vec<Diagnostic>> {
        self.run(list, Some(var), condition, None)
    }

    /// The ids of the objects of `kind` that satisfy `constraint`, a
    /// condition about one object: bare names are its members (`owner ==
    /// BEL`, `coastal`) and `this` is the object.
    pub fn matching(&self, kind: &str, constraint: &str) -> Result<Vec<String>, Vec<Diagnostic>> {
        self.run(kind, None, constraint, None)
    }

    /// Whether the object `id` of `kind` satisfies `constraint` (see
    /// [`GameQuery::matching`]). An unknown object is an error.
    pub fn matches(&self, kind: &str, id: &str, constraint: &str) -> Result<bool, Vec<Diagnostic>> {
        self.run(kind, None, constraint, Some(id))
            .map(|ids| !ids.is_empty())
    }

    fn parse(condition: &str) -> Result<Parsed, Vec<Diagnostic>> {
        let text = format!("{PREFIX}{condition})\n");
        let (ast, diags) = march_syntax::parse(QUERY_FILE, &text);
        let errors: Vec<Diagnostic> = diags
            .into_iter()
            .filter(|d| d.severity == Severity::Error)
            .collect();
        let shape_ok = matches!(
            ast.items.as_slice(),
            [item] if matches!(&item.kind, ItemKind::StaticAssert(sa) if sa.message.is_none())
        );
        if !errors.is_empty() || !shape_ok {
            let mut errors = shifted(errors, condition.len());
            if errors.is_empty() {
                errors.push(Diagnostic::error(
                    crate::codes::EVAL,
                    "expected one condition",
                    Span::new(QUERY_FILE, 0, condition.len() as u32),
                ));
            }
            return Err(errors);
        }
        Ok(Parsed {
            input: CheckInput {
                mod_id: "query".into(),
                files: vec![SourceInput {
                    path: "<query>".into(),
                    module: "query".into(),
                    file: QUERY_FILE,
                    source: text,
                    ast,
                    origin: NameOrigin::Own,
                }],
                pack_lib: Vec::new(),
                libraries: Vec::new(),
                variant: Variant::default(),
                game: GameData::default(),
                ids: IdRegistry::default(),
                icons: Vec::new(),
            },
        })
    }

    fn run(
        &self,
        list: &str,
        var: Option<&str>,
        condition: &str,
        only: Option<&str>,
    ) -> Result<Vec<String>, Vec<Diagnostic>> {
        let parsed = Self::parse(condition)?;
        let mut ck =
            Checker::with_index(&parsed.input, self.pack, GameIndexRef::Shared(&self.index));
        ck.prepare();
        let fail = |ck: &mut Checker<'_>, msg: String| -> Vec<Diagnostic> {
            ck.error(crate::codes::UNKNOWN_NAME, msg, Span::new(QUERY_FILE, 0, 0));
            shifted(std::mem::take(&mut ck.diags), condition.len())
        };
        let kind = match ck.comptime_list_kind(list) {
            Some(k) => k,
            None if ck.is_scope_type(list) => list.to_owned(),
            None => return Err(fail(&mut ck, format!("no list or scope type `{list}`"))),
        };
        let span = Span::new(QUERY_FILE, 0, 0);
        let all = ck.game_list(&kind, span);
        let TExpr {
            kind: crate::value::TKind::Const(Value::List(items)),
            ty,
            ..
        } = all
        else {
            unreachable!("game_list is a constant list")
        };
        let elem = match ty {
            Type::List(t) => *t,
            _ => Type::Unit,
        };
        let items: Vec<Value> = match only {
            Some(id) => {
                let found: Vec<Value> = items
                    .into_iter()
                    .filter(|v| element_id(v).as_deref() == Some(id))
                    .take(1)
                    .collect();
                if found.is_empty() {
                    return Err(fail(&mut ck, format!("the game has no {kind} `{id}`")));
                }
                found
            }
            None => items,
        };
        let cond = parsed.cond();
        let mut cx = Ctx::new(0, Mode::Comptime);
        let mut kept = Vec::new();
        for v in items {
            cx.push_frame();
            match var {
                Some(name) => cx.bind(name, TExpr::constant(v.clone(), elem.clone(), span), false),
                None => {
                    ck.subject = match &v {
                        Value::Scope(sv) => Some(sv.clone()),
                        _ => None,
                    }
                }
            }
            let keep = ck.where_keeps(&mut cx, cond, "a `where` filter over a list");
            cx.pop_frame();
            match keep {
                Some(true) => kept.extend(element_id(&v)),
                Some(false) => {}
                None => {
                    if !ck.diags.iter().any(|d| d.severity == Severity::Error) {
                        ck.not_const("this condition", cond.span);
                    }
                }
            }
            if ck.diags.iter().any(|d| d.severity == Severity::Error) {
                return Err(shifted(std::mem::take(&mut ck.diags), condition.len()));
            }
        }
        Ok(kept)
    }
}

/// Diagnostic spans in the query source → offsets in the condition text.
fn shifted(diags: Vec<Diagnostic>, len: usize) -> Vec<Diagnostic> {
    let at = |s: Span| {
        let f = |o: u32| (o as usize).saturating_sub(PREFIX.len()).min(len) as u32;
        Span::new(s.file, f(s.start), f(s.end))
    };
    let mut seen = std::collections::HashSet::new();
    diags
        .into_iter()
        .filter(|d| seen.insert((d.code, d.primary.span, d.message.clone())))
        .map(|mut d| {
            d.primary.span = at(d.primary.span);
            for l in &mut d.secondary {
                l.span = at(l.span);
            }
            d
        })
        .collect()
}

/// [`GameQuery::filter`] in one call.
pub fn filter_objects(
    game: &GameData,
    pack: &dyn GamePack,
    list: &str,
    var: &str,
    condition: &str,
) -> Result<Vec<String>, Vec<Diagnostic>> {
    GameQuery::new(game, pack).filter(list, var, condition)
}

/// [`GameQuery::matches`] in one call.
pub fn matches(
    game: &GameData,
    pack: &dyn GamePack,
    kind: &str,
    id: &str,
    constraint: &str,
) -> Result<bool, Vec<Diagnostic>> {
    GameQuery::new(game, pack).matches(kind, id, constraint)
}
