//! Typed IR. Produced by the type checker, consumed by code generation and
//! lowering hooks. Names here are already game-side (`add_political_power`)
//! and generated IDs are final.

use crate::types::{Constness, Type};
use march_diagnostics::Span;
use march_pdx::{PdxOp, PdxValue};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// A value with its type, constness and source location.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Typed<T> {
    pub node: T,
    pub ty: Type,
    pub constness: Constness,
    pub span: Span,
}

/// An argument to a game effect/trigger.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum IrArg {
    Const(PdxValue),
    /// A Paradox variable reference, written `var:<name>` or as the pack requires.
    Var(String),
    /// `key = { a = 1 b = 2 }` style parameters.
    Block(Vec<(String, IrArg)>),
    /// A value the game computes, read like a variable where the game reads
    /// variables (variable effects, variable comparisons): written bare
    /// (`stability`), or after a scope keyword (`BEL.stability`,
    /// `PREV.level`). `scope` is `None` for the current scope and otherwise
    /// a single scope keyword (`Root`, `Prev`, `From`, `Literal`).
    GameValue {
        name: String,
        scope: Option<IrScopeRef>,
    },
    /// A Paradox variable of another scope, read where the game reads
    /// variables: written after the scope keyword like a game value
    /// (`BEL.m__readiness`, `ROOT.m__x`). `scope` is a single scope
    /// keyword (`Root`, `Prev`, `From`, `Literal`).
    ScopedVar {
        name: String,
        scope: IrScopeRef,
    },
}

/// A scope target.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum IrScopeRef {
    This,
    Root,
    Prev,
    From,
    /// Country tag or other literal game scope (`GER`, `123` for a state).
    Literal(String),
    /// A scope stored in a variable.
    Var(String),
    /// Chained scope links: `capital`, `owner.capital`.
    Path(Vec<String>),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum IrEffect {
    /// `game_name = arg` (single arg) or `game_name = { args }`.
    Call {
        game_name: String,
        args: Vec<(String, IrArg)>,
        span: Span,
    },
    If {
        cond: IrTrigger,
        then: Vec<IrEffect>,
        els: Vec<IrEffect>,
        span: Span,
    },
    /// Run `body` in another scope.
    Scoped {
        target: IrScopeRef,
        body: Vec<IrEffect>,
        span: Span,
    },
    /// `every_owned_state = { limit = { filter } body }`.
    Iterate {
        effect_form: String,
        filter: Option<IrTrigger>,
        body: Vec<IrEffect>,
        span: Span,
    },
    SetVar {
        name: String,
        value: IrArg,
        span: Span,
    },
    /// `add_to_variable`, `subtract_from_variable`, `multiply_variable`, `divide_variable`.
    VarOp {
        op: VarOp,
        name: String,
        value: IrArg,
        span: Span,
    },
    /// Call to a generated scripted effect.
    CallScripted {
        name: String,
        span: Span,
    },
    Raw {
        text: String,
        span: Span,
    },
    /// Sets a temporary variable in an effect (the pack's temporary
    /// syntax, `GamePack::effect_temporaries`): it lives until the effect
    /// has run and is never saved.
    SetTemp {
        name: String,
        value: IrArg,
        span: Span,
    },
    /// Arithmetic on a temporary variable in an effect.
    TempOp {
        op: VarOp,
        name: String,
        value: IrArg,
        span: Span,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum VarOp {
    Add,
    Sub,
    Mul,
    Div,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum IrTrigger {
    Call {
        game_name: String,
        args: Vec<(String, IrArg)>,
        span: Span,
    },
    Compare {
        game_name: String,
        op: PdxOp,
        value: IrArg,
        span: Span,
    },
    /// Compare a Paradox variable (e.g. an `extend` var); the game pack's
    /// variable syntax decides how it is written.
    CompareVar {
        name: String,
        op: PdxOp,
        value: IrArg,
        span: Span,
    },
    /// Compare a game value (see [`IrArg::GameValue`]) with the variable
    /// comparison trigger: `check_variable = { BEL.stability > 0.5 }`.
    CompareGameValue {
        name: String,
        scope: Option<IrScopeRef>,
        op: PdxOp,
        value: IrArg,
        span: Span,
    },
    /// Sets a temporary variable inside a condition (always true), with the
    /// pack's trigger-side temporary syntax (`set_temp_variable`). Later
    /// triggers of the same condition read it.
    SetTemp {
        name: String,
        value: IrArg,
        span: Span,
    },
    /// Arithmetic on a temporary variable inside a condition (always true).
    TempOp {
        op: VarOp,
        name: String,
        value: IrArg,
        span: Span,
    },
    And(Vec<IrTrigger>),
    Or(Vec<IrTrigger>),
    Not(Box<IrTrigger>),
    Scoped {
        target: IrScopeRef,
        body: Box<IrTrigger>,
        span: Span,
    },
    /// `any_owned_state = { body }`.
    Any {
        trigger_form: String,
        body: Box<IrTrigger>,
        span: Span,
    },
    /// Call to a generated scripted trigger.
    CallScripted {
        name: String,
        span: Span,
    },
    Always(bool),
    Raw {
        text: String,
        span: Span,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum IrBlock {
    Effect(Vec<IrEffect>),
    Trigger(IrTrigger),
    /// A `modifier` block: `game_name = value` entries.
    Modifiers(Vec<IrModifier>),
    /// A `map K -> V` block or body (`buildings { infrastructure = 4 }`),
    /// or the `+=` / `-=` changes of a `List` field in a `body: patch`
    /// construct (`spirits += [A]` → key `A`, [`EntryOp::Add`], no value).
    Entries(Vec<IrEntry>),
}

/// One `key = value` / `key += value` / `key -= value` entry of a map
/// block, or one item added to / removed from a list (contract 1 §8.4).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IrEntry {
    /// Game-side key: an enum's game name, a tag, a province id, a name.
    pub key: IrArg,
    pub op: EntryOp,
    /// `None` for list items.
    pub value: Option<IrArg>,
    pub span: Span,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum EntryOp {
    /// `=`
    Set,
    /// `+=`
    Add,
    /// `-=`
    Sub,
}

/// One entry of a modifier block (contract 1 §8.4 `block x: modifier`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum IrModifier {
    /// `stability_factor = -0.05`. Booleans are written `1` / `0`.
    Set {
        game_name: String,
        value: PdxValue,
        span: Span,
    },
    /// A `paradox { … }` block, passed through.
    Raw { text: String, span: Span },
    /// `modifiers -= [x]` in a `body: patch` declaration (`extend
    /// technology t { modifiers -= [researchSpeed] }`): the change removes
    /// the modifier from the game object.
    Remove { game_name: String, span: Span },
}

/// A resolved generic declaration (one construct instance).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IrDecl {
    /// Construct keyword, e.g. the pack's `focus`.
    pub construct: String,
    /// A new object (`technology X { … }`) or a change to one of the
    /// game's (`extend technology infantry_weapons1 { … }`); one hook
    /// lowers both forms of a keyword.
    #[serde(default, skip_serializing_if = "DeclForm::is_plain")]
    pub form: DeclForm,
    /// Final generated ID (`<mod_id>__Name` or `<mod_id>.<n>`).
    pub generated_id: String,
    /// The `for` target/scope, when the construct has one.
    pub for_target: Option<IrScopeRef>,
    pub for_scope: Option<String>,
    pub fields: BTreeMap<String, Typed<IrArg>>,
    /// Clauses with `refs` kind are lowered to triggers over generated IDs by the
    /// checker; the hook decides how to write them.
    pub clauses: BTreeMap<String, IrClause>,
    pub blocks: BTreeMap<String, IrBlock>,
    pub children: Vec<IrDecl>,
    /// `@layout(...)` arguments, when the construct enables layout.
    pub layout: Option<LayoutHint>,
    pub span: Span,
}

/// Which form of a construct a declaration (or a schema) is: contract 1
/// §9.2, "`extend` of a construct".
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DeclForm {
    /// `keyword Name { … }`: a new object.
    #[default]
    Plain,
    /// `extend keyword <game object> { … }`: changes to an object of the
    /// game (a `form extend` schema: `name object T`, `body: patch`).
    Extend,
}

impl DeclForm {
    pub fn is_plain(&self) -> bool {
        *self == DeclForm::Plain
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum IrClause {
    Trigger(IrTrigger),
    /// Boolean combination of generated IDs: `requires (A && (B || C))`.
    Refs(RefExpr),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum RefExpr {
    Id(String),
    And(Vec<RefExpr>),
    Or(Vec<RefExpr>),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum LayoutHint {
    Below(String),
    RightOf(String),
    LeftOf(String),
    At {
        x: i32,
        y: i32,
    },
    /// `@layout(dx:, dy:)`: moved by this much from the automatic position;
    /// nothing else moves with it.
    Offset {
        dx: i32,
        dy: i32,
    },
}

/// One localisation entry.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IrLoc {
    pub key: String,
    pub text: String,
    pub span: Span,
}

/// A persistent Paradox variable declared with `extend Type { var … }`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IrVar {
    /// Generated name, `<mod_id>__<var>`.
    pub name: String,
    /// Scope type it lives on.
    pub scope: String,
    pub ty: Type,
    /// Value when never set (contract 1 §9.2).
    pub default: IrArg,
    pub span: Span,
}

impl IrVar {
    /// The default is not the game's own start value (0, `no`): the
    /// variable is set when a game starts.
    pub fn needs_init(&self) -> bool {
        !matches!(
            &self.default,
            IrArg::Const(PdxValue::Int(0) | PdxValue::Fixed(march_pdx::Fixed(0)))
        ) && !matches!(&self.default, IrArg::Const(PdxValue::Ident(s)) if s == "no")
    }
}

/// One output file's content from a lowering. Several lowerings may target
/// the same path; the build tool concatenates them in source order.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OutputFile {
    /// Relative to the mod folder, forward slashes.
    pub path: String,
    pub nodes: Vec<march_pdx::PdxNode>,
}

/// What a lowering (hook or comptime fn) produces.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct LoweringOutput {
    pub files: Vec<OutputFile>,
    /// Extra localisation entries beyond those in `LoweringInput::loc`.
    pub loc: Vec<IrLoc>,
    /// Changes to the game's own files (Studio part 4 setups): the build
    /// reads each target file from the install, applies the changes and
    /// writes the whole file under the same path.
    #[serde(skip)]
    pub patches: Vec<FilePatch>,
}

/// Changes to one of the game's own files (contract 2 §8.1, "Patching a
/// game file"). The build finds the file ([`PatchTarget`]: with the pack's
/// `StartData`, by key in a game folder, or by path), as it stands after
/// the variant's mods, applies [`FilePatch::steps`] in order with
/// `march_pdx::patch` and writes the whole file under its own path. All
/// patches that resolve to one file are applied, in declaration order, to
/// one parse of it, and the file is written once.
#[derive(Debug, Clone, PartialEq)]
pub struct FilePatch {
    pub target: PatchTarget,
    pub steps: Vec<PatchStep>,
    /// The declaration that makes the change (`setup BEL { … }`).
    pub span: Span,
}

/// Which game file a [`FilePatch`] changes.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PatchTarget {
    /// The file holding a country's start (`StartData::country_file`).
    Country(String),
    /// The file holding a state's setup (`StartData::state_file`).
    State(u32),
    /// The file in game folder `dir` (`common/technologies`) whose top
    /// level holds the block at `path` (`["technologies",
    /// "infantry_weapons1"]`): the folder's files as they stand after the
    /// variant's mods, in the game's load order (by file name), the first
    /// that has it.
    Holder { dir: String, path: Vec<String> },
    /// An exact file, relative to the game folder
    /// (`common/ideologies/00_ideologies.txt`), as it stands after the
    /// variant's mods.
    File(String),
}

/// One change. `within` is the path of the block whose contents `op`
/// applies to (empty: the top of the file; `["state", "history"]` for a
/// state's history), created when the file lacks it. After the change,
/// `march_pdx::patch::drop_later_resets` removes the game's re-sets of
/// each `carry` path (relative to `within`) in date blocks after
/// `carry_from` (spec §7: a change carries forward past later re-sets).
#[derive(Debug, Clone, PartialEq)]
pub struct PatchStep {
    pub within: Vec<String>,
    pub op: march_pdx::patch::PatchOp,
    pub carry: Vec<Vec<String>>,
    /// The date the change is made at; `None`: the start (every date
    /// block is later).
    pub carry_from: Option<String>,
    pub span: Span,
}

/// What a lowering hook receives.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LoweringInput {
    pub decl: IrDecl,
    pub loc: Vec<IrLoc>,
    pub mod_id: String,
    /// Facts about the build beyond the declaration.
    #[serde(default)]
    pub build: BuildContext,
}

/// What a hook may need to know about the build besides its declaration
/// (contract 2 §6). Empty in tests and tools that lower without a project.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct BuildContext {
    /// `mod.toml` `requires_dlc`: DLC the mod declares it needs.
    pub requires_dlc: Vec<String>,
    /// Game objects that need a DLC (`GameObject` prop `dlc`), keyed
    /// `<Kind>:<id>` (`SubUnit:armored_car`) → the DLC's name.
    pub dlc_objects: BTreeMap<String, String>,
    /// Whether game data was loaded; `false` (degraded mode): what needs a
    /// DLC is unknown.
    pub game_data: bool,
    /// Game objects of the kinds the pack's hooks read
    /// (`GamePack::hook_objects`): kind → id → props (`SubIdeology` →
    /// `conservatism` → {}). Empty without game data. Shared, so cloning the context per declaration is cheap.
    #[serde(skip)]
    pub objects: Arc<GameFacts>,
    /// The build's own top-level declarations by reference kind (a
    /// construct's `defines`): kind → generated IDs. Filled by code
    /// generation, so a hook can tell the mod's objects from the game's
    /// (`after = [BelgianRifle]` vs `after = [infantry_weapons1]`).
    #[serde(skip)]
    pub declared: Arc<BTreeMap<String, BTreeSet<String>>>,
    /// The game's own files as this build sees them (the install, then
    /// the variant's `[mods]`), for hooks that derive output from them
    /// (e.g. a game's state layout). Empty without an install.
    #[serde(skip)]
    pub game_files: crate::game_files::GameFiles,
}

/// [`BuildContext::objects`]: kind → id → props.
pub type GameFacts = BTreeMap<String, BTreeMap<String, BTreeMap<String, String>>>;

impl BuildContext {
    /// The props of game object `id` of `kind`, if the game has it.
    pub fn game_object(&self, kind: &str, id: &str) -> Option<&BTreeMap<String, String>> {
        self.objects.get(kind)?.get(id)
    }

    /// The game objects of `kind` (id, props), by id.
    pub fn game_objects(
        &self,
        kind: &str,
    ) -> impl Iterator<Item = (&String, &BTreeMap<String, String>)> {
        self.objects.get(kind).into_iter().flatten()
    }

    /// Whether the build declares `id` as a `kind` (a construct's
    /// `defines`).
    pub fn is_declared(&self, kind: &str, id: &str) -> bool {
        self.declared.get(kind).is_some_and(|ids| ids.contains(id))
    }

    /// The DLC object `id` of `kind` needs, if any.
    pub fn dlc_of(&self, kind: &str, id: &str) -> Option<&str> {
        self.dlc_objects
            .get(&format!("{kind}:{id}"))
            .map(String::as_str)
    }

    /// Whether the game has an object `id` of `kind` (one of the kinds in
    /// [`BuildContext::objects`]).
    pub fn has_object(&self, kind: &str, id: &str) -> bool {
        self.game_object(kind, id).is_some()
    }
}
