//! The resolution side table for tools (the language server): what every
//! identifier names, where things are defined, the type, scope and
//! constness of expressions, the scope of blocks and the generated IDs of
//! declarations. Recorded while checking ([`CheckOutput::symbols`]); never
//! changes what the checker reports or produces.
//!
//! Recording goes through thin wrappers around the checker's own functions
//! (`expr`, `name_value`, `member`, `call_expr`) and a few `note_*` calls.
//! A span checked several times (generic check, then each specialisation or
//! class instantiation) keeps its first answer, except that a scope type
//! learned later fills in an unknown one and generated IDs accumulate.
//!
//! [`CheckOutput::symbols`]: crate::CheckOutput::symbols

use crate::checker::Checker;
use crate::ctx::{Ctx, Mode};
use crate::items::{Def, FnId, ItemId, Owner};
use crate::value::{ScopeBase, TExpr, TKind, Value, render_interp};
use march_diagnostics::{FileId, Span};
use march_gamepack::data::CallDef;
use march_ir::construct::{BlockCtx, BodyCtx};
use march_ir::ir::IrLoc;
use march_ir::types::{Type, UnitKind};
use march_syntax::ast::{
    Arg, BodyEntryKind, ClassDecl, ClassEntry, DeclName, Expr, ExprKind, ExtendEntry, FnKind,
    FunctionDecl, GenericDecl, Ident, ItemKind, Param, TypeExpr,
};
use std::collections::HashMap;

/// What an identifier use names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    /// Something defined in source: the name span of its [`DefInfo`].
    Def(Span),
    /// A game pack effect, trigger, property, link or iterator.
    Pack(PackRef),
    /// A value of a pack enum.
    EnumValue {
        ty: String,
        value: String,
        game: String,
    },
    /// A scope type or enum type of the pack (`Country`, `Ideology`).
    Type(String),
    /// A game object (`BEL`, `State(6)`): its scope type and game ID.
    GameObject { kind: String, id: String },
    /// `root`, `prev`, `from`.
    Keyword(String),
    /// `mod`, `range`, `len`, `debug`, `states`…
    Builtin(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PackKind {
    Effect,
    Trigger,
    Property,
    Link,
    Iterator,
}

/// One entry of the game pack's data.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackRef {
    pub kind: PackKind,
    pub march_name: String,
    pub game_name: String,
    /// Scope type it was used in / on, when known.
    pub scope: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DefKind {
    /// Free `effect`/`trigger`/`comptime fn`.
    Function,
    /// Method of an `extend` or a class.
    Method,
    Class,
    Const,
    Extern,
    ExtendVar,
    Param,
    /// `let` (immutable), `var`, `for` variable.
    Local {
        mutable: bool,
    },
    /// A construct instance (`event`, `focus`…): its keyword.
    Declaration(String),
    /// A construct of the game pack (its keyword).
    Construct,
}

/// A definition, keyed by the span of its name.
#[derive(Debug, Clone, PartialEq)]
pub struct DefInfo {
    pub name: String,
    pub kind: DefKind,
    /// The name.
    pub span: Span,
    /// The whole definition (for outlines and folding), when known.
    pub full_span: Option<Span>,
    /// Value type (parameters, locals, constants, extend variables).
    pub ty: Option<Type>,
    /// Header as written: `effect give(state: State, amount: Int = 1)`.
    pub detail: String,
    /// Generated game IDs (one per class instantiation for declarations
    /// inside classes): `belgium_rework.3`, `belgium_rework__Industry`.
    pub generated_ids: Vec<String>,
    /// Localisation of a declaration: (key, text).
    pub loc: Vec<(String, String)>,
    /// `for` scope of a declaration / scope of an extend item.
    pub scope: Option<String>,
    /// Compile-time value of a constant, rendered.
    pub value: Option<String>,
    /// Parameters of functions and classes, in order.
    pub params: Vec<ParamInfo>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ParamInfo {
    pub name: String,
    /// Type as written.
    pub ty: String,
    /// Default value as written.
    pub default: Option<String>,
}

/// What is known about one expression.
#[derive(Debug, Clone, PartialEq)]
pub struct ExprInfo {
    pub ty: Type,
    /// Known at compile time.
    pub constant: bool,
    /// Its compile-time value, rendered (`5%`, `"Brussels"`, `BEL`).
    pub value: Option<String>,
    /// Scope type of `this` where it was evaluated.
    pub scope: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RegionMode {
    /// Statements are effects.
    Effect,
    /// Conditions only.
    Trigger,
    /// Compile-time code / declaration bodies.
    Comptime,
    /// A modifier block (`block x: modifier`): `modifier = value` entries.
    Modifier,
}

/// A block with its scope type and context.
#[derive(Debug, Clone, PartialEq)]
pub struct Region {
    pub span: Span,
    pub scope: Option<String>,
    pub mode: RegionMode,
}

/// A `where` filter over a compile-time list of game objects
/// (`for (s in states where (s.owner == BEL))`), as the build evaluated it:
/// what a preview of the filter shows (Studio "filter preview").
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FilterInfo {
    /// The whole `for` statement.
    pub span: Span,
    /// The filter expression (inside `where (…)`).
    pub filter: Span,
    /// The loop variable.
    pub var: String,
    /// Scope type of the elements (`State`, `Province`, `Country`).
    pub kind: Option<String>,
    /// Game ids of the kept elements in list order; the union over all
    /// evaluations of the loop (class instances, function specialisations).
    pub ids: Vec<String>,
    /// Elements in the list (one evaluation).
    pub total: usize,
    /// How often the loop was evaluated (generic checks of function
    /// bodies, where arguments are unknown, are not counted).
    pub runs: u32,
    /// Some element's filter was not known (an error): `ids` may miss some.
    pub unknown: bool,
}

/// See the module docs. Lookups take a file and a byte offset.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SymbolTable {
    /// Sorted by name span.
    pub defs: Vec<DefInfo>,
    /// Identifier span → target, sorted by span.
    pub refs: Vec<(Span, Target)>,
    /// Expression span → info, sorted by span.
    pub exprs: Vec<(Span, ExprInfo)>,
    /// Sorted by span.
    pub regions: Vec<Region>,
    /// `where` filters over game objects evaluated while compiling,
    /// sorted by the `for` statement's span.
    pub filters: Vec<FilterInfo>,
}

fn key(s: &Span) -> (u32, u32, u32) {
    (s.file.0, s.start, s.end)
}

fn contains(s: &Span, file: FileId, offset: u32) -> bool {
    s.file == file && s.start <= offset && offset <= s.end
}

/// The innermost (shortest) span containing the offset.
fn innermost<'t, T>(
    items: impl Iterator<Item = (&'t Span, T)>,
    file: FileId,
    offset: u32,
) -> Option<(Span, T)> {
    items
        .filter(|(s, _)| contains(s, file, offset))
        .min_by_key(|(s, _)| s.end - s.start)
        .map(|(s, t)| (*s, t))
}

impl SymbolTable {
    /// The definition whose name is `span`.
    pub fn def(&self, span: Span) -> Option<&DefInfo> {
        self.defs
            .binary_search_by_key(&key(&span), |d| key(&d.span))
            .ok()
            .map(|i| &self.defs[i])
    }

    /// The definition whose name contains `offset`.
    pub fn def_at(&self, file: FileId, offset: u32) -> Option<&DefInfo> {
        self.defs.iter().find(|d| contains(&d.span, file, offset))
    }

    /// The identifier use containing `offset`.
    pub fn target_at(&self, file: FileId, offset: u32) -> Option<(Span, &Target)> {
        innermost(self.refs.iter().map(|(s, t)| (s, t)), file, offset)
    }

    /// The innermost expression containing `offset`.
    pub fn expr_at(&self, file: FileId, offset: u32) -> Option<(Span, &ExprInfo)> {
        innermost(self.exprs.iter().map(|(s, e)| (s, e)), file, offset)
    }

    /// The expression exactly at `span`.
    pub fn expr(&self, span: Span) -> Option<&ExprInfo> {
        self.exprs
            .binary_search_by_key(&key(&span), |(s, _)| key(s))
            .ok()
            .map(|i| &self.exprs[i].1)
    }

    /// The longest expression ending exactly at `end` (`a.b` before `.`).
    pub fn expr_ending_at(&self, file: FileId, end: u32) -> Option<(Span, &ExprInfo)> {
        self.exprs
            .iter()
            .filter(|(s, _)| s.file == file && s.end == end && s.start < end)
            .max_by_key(|(s, _)| s.end - s.start)
            .map(|(s, e)| (*s, e))
    }

    /// The innermost block containing `offset`.
    pub fn region_at(&self, file: FileId, offset: u32) -> Option<&Region> {
        self.regions
            .iter()
            .filter(|r| r.span.file == file && r.span.start < offset && offset <= r.span.end)
            .min_by_key(|r| r.span.end - r.span.start)
    }

    /// The innermost `for … where` over game objects containing `offset`.
    pub fn filter_at(&self, file: FileId, offset: u32) -> Option<&FilterInfo> {
        innermost(self.filters.iter().map(|f| (&f.span, f)), file, offset).map(|(_, f)| f)
    }

    /// Uses of the definition named at `def` (not the definition itself).
    pub fn references(&self, def: Span) -> Vec<Span> {
        self.refs
            .iter()
            .filter(|(_, t)| *t == Target::Def(def))
            .map(|(s, _)| *s)
            .collect()
    }

    /// Uses of a pack entry with this game name (all files).
    pub fn pack_references(&self, game_name: &str) -> Vec<Span> {
        self.refs
            .iter()
            .filter(|(_, t)| matches!(t, Target::Pack(p) if p.game_name == game_name))
            .map(|(s, _)| *s)
            .collect()
    }
}

/// Collects the table while checking.
#[derive(Debug, Default)]
pub(crate) struct Recorder {
    defs: HashMap<Span, DefInfo>,
    refs: HashMap<Span, Target>,
    exprs: HashMap<Span, ExprInfo>,
    regions: HashMap<Span, Region>,
    /// Construct keyword uses, resolved to the construct's span at the end.
    pub(crate) construct_uses: HashMap<Span, String>,
    filters: HashMap<Span, FilterInfo>,
}

impl Recorder {
    pub fn add_ref(&mut self, span: Span, target: Target) {
        self.refs.entry(span).or_insert(target);
    }

    fn set_ref(&mut self, span: Span, target: Target) {
        self.refs.insert(span, target);
    }

    fn add_def(&mut self, def: DefInfo) {
        self.defs.entry(def.span).or_insert(def);
    }

    /// One evaluation of a `for … where` loop: merged into what earlier
    /// evaluations of the same loop kept.
    pub fn add_filter(&mut self, run: FilterInfo) {
        match self.filters.get_mut(&run.span) {
            Some(f) => {
                f.runs += run.runs;
                f.unknown |= run.unknown;
                f.total = f.total.max(run.total);
                for id in run.ids {
                    if !f.ids.contains(&id) {
                        f.ids.push(id);
                    }
                }
            }
            None => {
                self.filters.insert(run.span, run);
            }
        }
    }
}

/// The parameter or constant `name` of a class.
fn class_name<'d>(decl: &'d ClassDecl, name: &str) -> Option<&'d Ident> {
    decl.params
        .iter()
        .map(|p| &p.name)
        .chain(decl.entries.iter().filter_map(|e| match e {
            ClassEntry::Const { decl, .. } => Some(&decl.name),
            _ => None,
        }))
        .find(|n| n.text == name)
}

/// Binds a class parameter or constant while pasting the class body, with
/// its definition site.
pub(crate) fn bind_class_value(cx: &mut Ctx, decl: &ClassDecl, name: &str, value: TExpr) {
    match class_name(decl, name) {
        Some(n) => cx.bind_at(name, n.span, value, false),
        None => cx.bind(name, value, false),
    }
}

/// `List<Focus>` as written.
pub(crate) fn type_text(t: &TypeExpr) -> String {
    let mut s = t
        .name
        .iter()
        .map(|i| i.text.as_str())
        .collect::<Vec<_>>()
        .join(".");
    if !t.args.is_empty() {
        let args: Vec<String> = t.args.iter().map(type_text).collect();
        s.push_str(&format!("<{}>", args.join(", ")));
    }
    s
}

fn render_value(v: &Value, ty: &Type) -> Option<String> {
    Some(match (v, ty) {
        (Value::Fixed(f), Type::Fixed(UnitKind::Percent)) => {
            format!("{}%", march_pdx::Fixed(*f * 100))
        }
        (Value::Int(i), Type::Int(UnitKind::Days)) => format!("{i} days"),
        (Value::Str(s), _) => format!("{s:?}"),
        (Value::List(items), _) => {
            let shown: Vec<String> = items
                .iter()
                .take(8)
                .map(|i| render_value(i, &Type::Unit).unwrap_or_else(|| "…".into()))
                .collect();
            let more = if items.len() > 8 { ", …" } else { "" };
            format!("[{}{more}]", shown.join(", "))
        }
        (Value::Enum { ty, march, .. }, _) => format!("{ty}.{march}"),
        (Value::Scope(sv), _) => match &sv.base {
            ScopeBase::Literal(id) if sv.links.is_empty() => id.clone(),
            _ => return None,
        },
        (Value::Unit, _) => return None,
        (v, _) => render_interp(v)?,
    })
}

impl<'a> Checker<'a> {
    fn source_of(&self, span: Span) -> Option<&'a str> {
        let input = self.input;
        let f = input
            .files
            .iter()
            .chain(&input.pack_lib)
            .find(|f| f.file == span.file)?;
        f.source.get(span.start as usize..span.end as usize)
    }

    fn params_info(&self, params: &[Param]) -> Vec<ParamInfo> {
        params
            .iter()
            .map(|p| ParamInfo {
                name: p.name.text.clone(),
                ty: type_text(&p.ty),
                default: p
                    .default
                    .as_ref()
                    .and_then(|d| self.source_of(d.span))
                    .map(str::to_owned),
            })
            .collect()
    }

    fn fn_detail(&self, f: &FunctionDecl, owner: &Owner) -> String {
        let kw = match f.kind {
            FnKind::Effect => "effect",
            FnKind::Trigger => "trigger",
            FnKind::Comptime => "comptime fn",
        };
        let params: Vec<String> = self
            .params_info(&f.params)
            .into_iter()
            .map(|p| match p.default {
                Some(d) => format!("{}: {} = {d}", p.name, p.ty),
                None => format!("{}: {}", p.name, p.ty),
            })
            .collect();
        let on = match owner {
            Owner::Extend(t) => format!("{t}."),
            Owner::Class(c) => format!("{}.", self.items[*c].name),
            Owner::Free => String::new(),
        };
        let ret = f
            .ret
            .as_ref()
            .map(|r| format!(" -> {}", type_text(r)))
            .unwrap_or_default();
        format!("{kw} {on}{}({}){ret}", f.name.text, params.join(", "))
    }

    // ---- recording hooks -------------------------------------------------

    /// Records a use of item `id` at `span` (a name).
    pub(crate) fn note_item_ref(&mut self, id: ItemId, span: Span) {
        let def = self.items[id].span;
        if def != span {
            self.syms.add_ref(span, Target::Def(def));
        }
    }

    /// Records a local used as an assignment target.
    pub(crate) fn note_local_use(&mut self, name: &Ident, def: Option<Span>) {
        if let Some(def) = def {
            self.syms.add_ref(name.span, Target::Def(def));
        }
    }

    /// Records a use of a pack effect/trigger.
    pub(crate) fn note_pack_call(
        &mut self,
        name: &Ident,
        def: &CallDef,
        trigger: bool,
        scope: Option<String>,
    ) {
        self.syms.set_ref(
            name.span,
            Target::Pack(PackRef {
                kind: if trigger {
                    PackKind::Trigger
                } else {
                    PackKind::Effect
                },
                march_name: def.march_name.clone(),
                game_name: def.game_name.clone(),
                scope,
            }),
        );
    }

    /// Binds a local (parameter, `let`, `var`, `for` variable) with its
    /// definition site.
    pub(crate) fn bind_local(
        &mut self,
        cx: &mut Ctx,
        name: &Ident,
        value: TExpr,
        mutable: bool,
        kind: DefKind,
    ) {
        self.syms.add_def(DefInfo {
            name: name.text.clone(),
            kind,
            span: name.span,
            full_span: None,
            ty: (!value.is_error()).then(|| value.ty.clone()),
            detail: String::new(),
            generated_ids: Vec::new(),
            loc: Vec::new(),
            scope: cx.scope_ty(),
            value: value.value().and_then(|v| render_value(v, &value.ty)),
            params: Vec::new(),
        });
        cx.bind_at(&name.text, name.span, value, mutable);
    }

    /// Records a block evaluated with the context's current scope and mode.
    pub(crate) fn note_region(&mut self, cx: &Ctx, span: Span) {
        let mode = match cx.mode {
            Mode::Effect => RegionMode::Effect,
            Mode::Trigger => RegionMode::Trigger,
            Mode::Comptime if cx.cond => RegionMode::Trigger,
            Mode::Comptime => RegionMode::Comptime,
        };
        self.note_region_at(span, cx.scope_ty(), mode);
    }

    /// Records a named block of a declaration (`immediate { }`).
    pub(crate) fn note_block(&mut self, span: Span, ctx: &BlockCtx, scope: Option<String>) {
        let mode = match ctx {
            BlockCtx::Effect => RegionMode::Effect,
            BlockCtx::Trigger => RegionMode::Trigger,
            BlockCtx::Modifier => RegionMode::Modifier,
            BlockCtx::Map => RegionMode::Comptime,
        };
        self.note_region_at(span, scope, mode);
    }

    /// Records the body of a declaration.
    pub(crate) fn note_decl_body(&mut self, span: Span, body: &BodyCtx, scope: Option<String>) {
        let mode = match body {
            BodyCtx::Effect => RegionMode::Effect,
            BodyCtx::Trigger => RegionMode::Trigger,
            BodyCtx::Decls | BodyCtx::None | BodyCtx::Patch | BodyCtx::Map => RegionMode::Comptime,
        };
        self.note_region_at(span, scope, mode);
    }

    fn note_region_at(&mut self, span: Span, scope: Option<String>, mode: RegionMode) {
        let r = self.syms.regions.entry(span).or_insert(Region {
            span,
            scope: None,
            mode,
        });
        if r.scope.is_none() {
            r.scope = scope;
        }
    }

    /// Records a resolved declaration: its generated ID and localisation,
    /// and its keyword as a use of the construct.
    pub(crate) fn note_decl(
        &mut self,
        g: &GenericDecl,
        decl: &march_ir::ir::IrDecl,
        loc: &[IrLoc],
        scope: Option<String>,
    ) {
        self.syms
            .construct_uses
            .insert(g.keyword.span, g.keyword.text.clone());
        let name_span = g.name.as_ref().map_or(g.keyword.span, DeclName::span);
        let name = match &g.name {
            Some(DeclName::Ident(i)) => i.text.clone(),
            Some(DeclName::Object(_)) => decl.generated_id.clone(),
            _ => String::new(),
        };
        // Localisation of this declaration itself, not of its children.
        let nested: Vec<Span> = g
            .body
            .iter()
            .flatten()
            .filter_map(|e| match &e.kind {
                BodyEntryKind::Nested(n) => Some(n.span),
                _ => None,
            })
            .collect();
        let own_loc: Vec<(String, String)> = loc
            .iter()
            .filter(|l| {
                !nested.iter().any(|n| {
                    n.file == l.span.file && n.start <= l.span.start && l.span.end <= n.end
                })
            })
            .map(|l| (l.key.clone(), l.text.clone()))
            .collect();
        let d = self.syms.defs.entry(name_span).or_insert_with(|| DefInfo {
            name,
            kind: DefKind::Declaration(g.keyword.text.clone()),
            span: name_span,
            full_span: Some(g.span),
            ty: None,
            detail: g.keyword.text.clone(),
            generated_ids: Vec::new(),
            loc: Vec::new(),
            scope: None,
            value: None,
            params: Vec::new(),
        });
        if !d.generated_ids.contains(&decl.generated_id) {
            d.generated_ids.push(decl.generated_id.clone());
        }
        for l in own_loc {
            if !d.loc.contains(&l) {
                d.loc.push(l);
            }
        }
        if d.scope.is_none() {
            d.scope = scope;
        }
    }

    fn note_expr(&mut self, cx: &Ctx, v: &TExpr, span: Span) {
        if v.is_error() {
            return;
        }
        let scope = cx.scope_ty();
        if let Some(e) = self.syms.exprs.get_mut(&span) {
            if e.scope.is_none() && scope.is_some() {
                e.scope = scope;
            }
            return;
        }
        let constant = matches!(v.kind, TKind::Const(_) | TKind::Opaque);
        let value = v.value().and_then(|x| render_value(x, &v.ty));
        self.syms.exprs.insert(
            span,
            ExprInfo {
                ty: v.ty.clone(),
                constant,
                value,
                scope,
            },
        );
    }

    /// What a resolved value at a name is, when it says so itself.
    fn classify(&self, v: &TExpr, name: &str) -> Option<Target> {
        let d = self.data;
        Some(match &v.kind {
            TKind::Prop { scope, prop } => {
                let p = &d.properties[*prop];
                Target::Pack(PackRef {
                    kind: PackKind::Property,
                    march_name: p.name.clone(),
                    game_name: p.effect.clone().or(p.trigger.clone()).unwrap_or_default(),
                    scope: scope.ty.clone(),
                })
            }
            TKind::Iter { scope, iter } => {
                let i = &d.iterators[*iter];
                Target::Pack(PackRef {
                    kind: PackKind::Iterator,
                    march_name: i.march_name.clone(),
                    game_name: i.effect_form.clone(),
                    scope: scope.ty.clone(),
                })
            }
            TKind::Var { name: game, .. } => {
                let ev = self.ext_vars.iter().find(|e| &e.game == game)?;
                Target::Def(ev.span)
            }
            TKind::Const(Value::Scope(sv)) => match (&sv.base, sv.links.last()) {
                (_, Some(last)) => {
                    let l = d
                        .links
                        .iter()
                        .find(|l| &l.game_name == last && l.march_name == name)?;
                    Target::Pack(PackRef {
                        kind: PackKind::Link,
                        march_name: l.march_name.clone(),
                        game_name: l.game_name.clone(),
                        scope: Some(l.from_scope.clone()),
                    })
                }
                (ScopeBase::Literal(id), None) => Target::GameObject {
                    kind: sv.ty.clone().unwrap_or_default(),
                    id: id.clone(),
                },
                (ScopeBase::Root, None) if name == "root" => Target::Keyword(name.into()),
                (ScopeBase::From, None) if name == "from" => Target::Keyword(name.into()),
                (ScopeBase::Current(_), None) if name == "prev" => Target::Keyword(name.into()),
                _ => return None,
            },
            TKind::Const(Value::Enum { ty, march, game }) if march == name => Target::EnumValue {
                ty: ty.clone(),
                value: march.clone(),
                game: game.clone(),
            },
            TKind::Const(Value::List(_)) => Target::Builtin(name.into()),
            TKind::Const(Value::Bool(_)) if name == "debug" => Target::Builtin(name.into()),
            _ => return None,
        })
    }

    // ---- wrappers around the checker's own functions -------------------

    pub fn expr(&mut self, cx: &mut Ctx, e: &Expr, expect: Option<&Type>) -> TExpr {
        let v = self.expr_raw(cx, e, expect);
        self.note_expr(cx, &v, e.span);
        v
    }

    pub(crate) fn name_value(
        &mut self,
        cx: &mut Ctx,
        name: &Ident,
        next: Option<&Ident>,
        expect: Option<&Type>,
    ) -> (TExpr, usize) {
        let local = cx.lookup(&name.text).map(|l| l.def);
        let (v, used) = self.name_value_raw(cx, name, next, expect);
        match local {
            Some(Some(def)) => self.syms.add_ref(name.span, Target::Def(def)),
            Some(None) => {}
            None => {
                if used == 2
                    && let Some(next) = next
                    && self.is_enum_type(&name.text)
                {
                    self.syms
                        .add_ref(name.span, Target::Type(name.text.clone()));
                    if let Some(t) = self.classify(&v, &next.text) {
                        self.syms.add_ref(next.span, t);
                    }
                } else if used == 1
                    && let Some(t) = self.classify(&v, &name.text)
                {
                    self.syms.add_ref(name.span, t);
                }
            }
        }
        (v, used)
    }

    pub fn member(&mut self, cx: &mut Ctx, base: TExpr, field: &Ident) -> TExpr {
        let inst = match &base.kind {
            TKind::Const(Value::Instance(i)) => Some(i.clone()),
            _ => None,
        };
        let v = self.member_raw(cx, base, field);
        if let Some(inst) = inst {
            let span = inst
                .levels
                .iter()
                .rev()
                .find_map(|l| match &self.items[l.class].def {
                    Def::Class(c) => class_name(c, &field.text).map(|n| n.span),
                    _ => None,
                });
            if let Some(span) = span {
                self.syms.add_ref(field.span, Target::Def(span));
            }
        } else if let Some(t) = self.classify(&v, &field.text) {
            self.syms.add_ref(field.span, t);
        }
        v
    }

    pub fn call_expr(
        &mut self,
        cx: &mut Ctx,
        callee: &Expr,
        args: &[Arg],
        expect: Option<&Type>,
        span: Span,
    ) -> TExpr {
        let v = self.call_expr_raw(cx, callee, args, expect, span);
        if let Some(params) = self.note_callee(cx, callee) {
            for a in args {
                if let Some(n) = &a.name
                    && let Some(p) = params.iter().find(|p| p.name.text == n.text)
                {
                    self.syms.add_ref(n.span, Target::Def(p.name.span));
                }
            }
        }
        v
    }

    /// Parameters of a function or class.
    fn item_params(&self, id: ItemId) -> Option<&'a [Param]> {
        match self.items[id].def {
            Def::Fn(fid) => Some(&self.fns[fid].decl.params),
            Def::Class(c) => Some(&c.params),
            _ => None,
        }
    }

    /// What the callee of a call names (functions, classes, methods,
    /// builtins, scope constructors; pack calls record themselves). Returns
    /// the parameters of the function or class called, if any.
    fn note_callee(&mut self, cx: &mut Ctx, callee: &Expr) -> Option<&'a [Param]> {
        let (name, recv_span) = match &callee.kind {
            ExprKind::Path(segs) if segs.len() == 1 => (&segs[0], None),
            ExprKind::Path(segs) => {
                let n = segs.len();
                if n == 2
                    && cx.lookup(&segs[0].text).is_none()
                    && let Some(m) = self.lookup_module_alias(cx.module, &segs[0].text)
                {
                    let id = *self.modules[m]
                        .items
                        .get(&segs[1].text)
                        .and_then(|ids| ids.iter().find(|i| self.items[**i].public))?;
                    self.note_item_ref(id, segs[1].span);
                    return self.item_params(id);
                }
                (&segs[n - 1], Some(segs[0].span.join(segs[n - 2].span)))
            }
            ExprKind::Field { base, field } => (field, Some(base.span)),
            _ => return None,
        };
        let n = name.text.as_str();
        match recv_span {
            None => {
                if cx.lookup(n).is_some() {
                    return None;
                }
                if let Some(id) = self.lookup_item(cx.module, n) {
                    self.note_item_ref(id, name.span);
                    return self.item_params(id);
                } else if matches!(n, "mod" | "range" | "len") {
                    self.syms.add_ref(name.span, Target::Builtin(n.into()));
                } else if self.is_scope_type(n) {
                    self.syms.add_ref(name.span, Target::Type(n.into()));
                }
                None
            }
            Some(recv) => {
                let ty = self.syms.exprs.get(&recv).map(|e| e.ty.clone());
                let fid: Option<FnId> = match &ty {
                    Some(Type::Scope(t)) => (0..self.fns.len()).find(|&i| {
                        let f = &self.fns[i];
                        f.name == n && f.owner == Owner::Extend(t.clone())
                    }),
                    Some(Type::Class(c)) => (0..self.fns.len()).find(|&i| {
                        let f = &self.fns[i];
                        f.name == n
                            && matches!(f.owner, Owner::Class(ci) if &self.items[ci].name == c)
                    }),
                    _ => None,
                };
                let decl = self.fns[fid?].decl;
                self.syms.add_ref(name.span, Target::Def(decl.name.span));
                Some(&decl.params)
            }
        }
    }

    // ---- the finished table --------------------------------------------

    /// Definitions of items, functions, `extend` variables and constructs,
    /// then everything sorted.
    pub(crate) fn take_symbols(&mut self) -> SymbolTable {
        let mut rec = std::mem::take(&mut self.syms);
        for (i, item) in self.items.iter().enumerate() {
            if let Def::Class(c) = &item.def {
                for p in &c.params {
                    rec.add_def(DefInfo {
                        name: p.name.text.clone(),
                        kind: DefKind::Param,
                        span: p.name.span,
                        full_span: None,
                        ty: self.basic_type(&p.ty).ok(),
                        detail: format!("{}: {}", p.name.text, type_text(&p.ty)),
                        generated_ids: Vec::new(),
                        loc: Vec::new(),
                        scope: None,
                        value: None,
                        params: Vec::new(),
                    });
                }
            }
            let (kind, detail, ty, value, params) = match &item.def {
                Def::Fn(_) => continue,
                Def::Class(c) => (
                    DefKind::Class,
                    format!("class {}", c.name.text),
                    None,
                    None,
                    self.params_info(&c.params),
                ),
                Def::Const(_) => {
                    let v = match self.const_state.get(&i) {
                        Some(crate::items::ConstState::Done(v)) => Some(v.clone()),
                        _ => None,
                    };
                    (
                        DefKind::Const,
                        format!("const {}", item.name),
                        v.as_ref().filter(|v| !v.is_error()).map(|v| v.ty.clone()),
                        v.as_ref()
                            .and_then(|v| v.value().and_then(|x| render_value(x, &v.ty))),
                        Vec::new(),
                    )
                }
                Def::Extern(x) => (
                    DefKind::Extern,
                    format!("extern {} {}", x.kind.text, x.name.text),
                    None,
                    None,
                    Vec::new(),
                ),
                // Declarations are recorded when resolved.
                Def::Value(_) => continue,
            };
            rec.add_def(DefInfo {
                name: item.name.clone(),
                kind,
                span: item.span,
                full_span: None,
                ty,
                detail,
                generated_ids: Vec::new(),
                loc: Vec::new(),
                scope: None,
                value,
                params,
            });
        }
        for f in &self.fns {
            let kind = match f.owner {
                Owner::Free => DefKind::Function,
                _ => DefKind::Method,
            };
            rec.add_def(DefInfo {
                name: f.name.clone(),
                kind,
                span: f.decl.name.span,
                full_span: Some(f.decl.name.span.join(f.decl.body.span)),
                ty: None,
                detail: self.fn_detail(f.decl, &f.owner),
                generated_ids: if f.decl.kind == FnKind::Comptime {
                    Vec::new()
                } else {
                    vec![f.base.clone()]
                },
                loc: Vec::new(),
                scope: match &f.owner {
                    Owner::Extend(t) => Some(t.clone()),
                    _ => None,
                },
                value: None,
                params: self.params_info(&f.decl.params),
            });
        }
        // `extend` variables (their `ExtVar::span` is the whole entry) and
        // construct keywords, from the syntax trees.
        let mut var_names: HashMap<Span, Ident> = HashMap::new();
        let mut constructs: HashMap<String, Span> = HashMap::new();
        let input = self.input;
        for f in input.files.iter().chain(&input.pack_lib) {
            for item in &f.ast.items {
                match &item.kind {
                    ItemKind::Extend(e) => {
                        for entry in &e.entries {
                            if let ExtendEntry::Var { name, span, .. } = entry {
                                var_names.insert(*span, name.clone());
                            }
                        }
                    }
                    ItemKind::Construct(c) => {
                        constructs
                            .entry(c.keyword.text.clone())
                            .or_insert(c.keyword.span);
                        rec.add_def(DefInfo {
                            name: c.keyword.text.clone(),
                            kind: DefKind::Construct,
                            span: c.keyword.span,
                            full_span: Some(item.span),
                            ty: None,
                            detail: format!("construct {}", c.keyword.text),
                            generated_ids: Vec::new(),
                            loc: Vec::new(),
                            scope: None,
                            value: None,
                            params: Vec::new(),
                        });
                    }
                    _ => {}
                }
            }
        }
        for v in &self.ext_vars {
            let Some(name) = var_names.get(&v.span) else {
                continue;
            };
            rec.add_def(DefInfo {
                name: v.name.clone(),
                kind: DefKind::ExtendVar,
                span: name.span,
                full_span: Some(v.span),
                ty: Some(v.ty.clone()),
                detail: format!("var {}.{}: {}", v.scope, v.name, v.ty),
                generated_ids: vec![v.game.clone()],
                loc: Vec::new(),
                scope: Some(v.scope.clone()),
                value: None,
                params: Vec::new(),
            });
        }
        let mut refs: Vec<(Span, Target)> = rec
            .refs
            .into_iter()
            .map(|(s, t)| match t {
                Target::Def(d) => match var_names.get(&d) {
                    Some(name) => (s, Target::Def(name.span)),
                    None => (s, Target::Def(d)),
                },
                t => (s, t),
            })
            .collect();
        for (s, kw) in rec.construct_uses {
            if let Some(def) = constructs.get(&kw) {
                refs.push((s, Target::Def(*def)));
            }
        }
        refs.sort_by_key(|(s, _)| key(s));
        refs.dedup_by_key(|(s, _)| key(s));
        let mut defs: Vec<DefInfo> = rec.defs.into_values().collect();
        defs.sort_by_key(|d| key(&d.span));
        let mut exprs: Vec<(Span, ExprInfo)> = rec.exprs.into_iter().collect();
        exprs.sort_by_key(|(s, _)| key(s));
        let mut regions: Vec<Region> = rec.regions.into_values().collect();
        regions.sort_by_key(|r| key(&r.span));
        let mut filters: Vec<FilterInfo> = rec.filters.into_values().collect();
        filters.sort_by_key(|f| key(&f.span));
        SymbolTable {
            defs,
            refs,
            exprs,
            regions,
            filters,
        }
    }
}
