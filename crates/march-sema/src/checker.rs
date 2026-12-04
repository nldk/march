//! The `Checker`: shared state and the phase driver.

use crate::codes;
use crate::ctx::{Ctx, Mode};
use crate::items::{CondRef, ConstState, ExtVar, Func, ItemDef, ModId, Module, Work, WorkKind};
use crate::schema::SchemaSet;
use crate::{CheckInput, CheckOutput};
use march_codegen::{FnDef, Item};
use march_diagnostics::{Diagnostic, Span};
use march_gamepack::GamePack;
use march_gamepack::data::PackData;
use march_ir::ir::{IrLoc, IrVar};
use march_project::ids::IdRegistry;
use march_project::naming::{NameOrigin, NameTable};
use std::collections::{BTreeMap, HashMap, HashSet};

pub(crate) struct Checker<'a> {
    pub input: &'a CheckInput,
    pub pack: &'a dyn GamePack,
    pub data: &'a PackData,
    pub schemas: SchemaSet<'a>,
    pub modules: Vec<Module>,
    pub items: Vec<ItemDef<'a>>,
    pub fns: Vec<Func<'a>>,
    pub ext_vars: Vec<ExtVar<'a>>,
    pub work: Vec<Work<'a>>,
    pub pending_imports: Vec<crate::items::PendingImport<'a>>,
    /// `import m.{x}` whose `x` may be a declaration: (importing module,
    /// target module, name).
    pub deferred_imports: Vec<(ModId, ModId, &'a march_syntax::ast::Ident)>,
    /// Every import name (alias or item) with where it is written, for
    /// the unused-import lint (W0202).
    pub import_sites: Vec<(ModId, String, Span)>,
    /// Import names looked up so far: (module, name).
    pub used_imports: std::cell::RefCell<HashSet<(ModId, String)>>,
    pub pending_extends: Vec<crate::items::PendingExtend<'a>>,
    /// Extern kinds and construct `defines` kinds usable as `Ref` types.
    pub ref_kinds: HashSet<String>,
    pub diags: Vec<Diagnostic>,
    pub ids: IdRegistry,
    pub decl_names: NameTable,
    pub fn_names: NameTable,
    pub var_names: NameTable,
    /// (decl span, instance key, name) → generated ID.
    pub id_memo: HashMap<(Span, String, String), String>,
    /// `body: patch` declarations by (keyword, object type, game id): the
    /// first one's name (E0612 for a second).
    pub patch_targets: HashMap<(String, String, String), Span>,
    pub const_state: HashMap<usize, ConstState>,
    pub cond_memo: HashMap<(usize, ModId), Option<bool>>,
    pub degraded_warned: HashSet<(String, String)>,
    /// `@allow` arguments already reported as unknown lint names (W1107).
    pub unknown_lints_warned: HashSet<Span>,
    pub temp_counter: u32,
    pub call_edges: Vec<(usize, usize, Span)>,
    pub comptime_depth: u32,
    /// Classes being pasted (class item, instance key), outermost first.
    pub pasting: Vec<(crate::items::ItemId, String)>,
    /// Generated IDs of the declarations whose bodies are being read
    /// (children record their parent in `Value::Ref::attrs`).
    pub parents: Vec<String>,
    /// Compile-time evaluation steps so far (`budget::MAX_STEPS`).
    pub steps: u64,
    /// The step budget ran out (reported once; evaluation stops).
    pub out_of_budget: bool,
    pub specs: HashMap<String, usize>,
    pub spec_counts: HashMap<usize, u32>,
    /// Set when a trigger function path ends without `return`.
    pub missing_return: bool,
    pub out_items: Vec<Item>,
    pub out_fns: Vec<FnDef>,
    pub out_vars: Vec<IrVar>,
    pub out_loc: Vec<IrLoc>,
    pub allows: Vec<march_check::Allow>,
    pub externals: std::collections::BTreeSet<String>,
    pub used_id_keys: std::collections::BTreeSet<String>,
    /// Variables the compiler made up (temporaries, runtime arguments).
    pub temporaries: std::collections::BTreeSet<String>,
    /// The resolution side table being recorded (`crate::symbols`).
    pub syms: crate::symbols::Recorder,
    /// `input.game`, indexed.
    pub game: crate::game_index::GameIndexRef<'a>,
    /// Numbered mod objects added to the game data (`crate::numbered`).
    pub numbered: Vec<march_project::ids::NumberedObject>,
    /// The game object a standalone condition is about
    /// ([`crate::filter::GameQuery::matches`]): outside any scope, bare
    /// names are its members and `this` is it. Never set while checking.
    pub subject: Option<crate::value::ScopeVal>,
}

impl<'a> Checker<'a> {
    pub fn new(input: &'a CheckInput, pack: &'a dyn GamePack) -> Checker<'a> {
        Checker::with_game(input, pack, &input.game)
    }

    /// A checker reading game objects from `game` instead of `input.game`.
    pub fn with_game(
        input: &'a CheckInput,
        pack: &'a dyn GamePack,
        game: &'a march_gamepack::GameData,
    ) -> Checker<'a> {
        let index = crate::game_index::GameIndex::new(game, pack.data());
        Checker::with_index(
            input,
            pack,
            crate::game_index::GameIndexRef::Owned(Box::new(index)),
        )
    }

    /// A checker reading game objects through `game`.
    pub(crate) fn with_index(
        input: &'a CheckInput,
        pack: &'a dyn GamePack,
        game: crate::game_index::GameIndexRef<'a>,
    ) -> Checker<'a> {
        Checker {
            input,
            pack,
            data: pack.data(),
            schemas: SchemaSet::default(),
            modules: Vec::new(),
            items: Vec::new(),
            fns: Vec::new(),
            ext_vars: Vec::new(),
            work: Vec::new(),
            pending_imports: Vec::new(),
            deferred_imports: Vec::new(),
            import_sites: Vec::new(),
            used_imports: Default::default(),
            pending_extends: Vec::new(),
            ref_kinds: HashSet::new(),
            diags: Vec::new(),
            ids: input.ids.clone(),
            decl_names: NameTable::default(),
            fn_names: NameTable::default(),
            var_names: NameTable::default(),
            id_memo: HashMap::new(),
            patch_targets: HashMap::new(),
            const_state: HashMap::new(),
            cond_memo: HashMap::new(),
            degraded_warned: HashSet::new(),
            unknown_lints_warned: HashSet::new(),
            temp_counter: 0,
            call_edges: Vec::new(),
            comptime_depth: 0,
            pasting: Vec::new(),
            parents: Vec::new(),
            steps: 0,
            out_of_budget: false,
            specs: HashMap::new(),
            spec_counts: HashMap::new(),
            missing_return: false,
            out_items: Vec::new(),
            out_fns: Vec::new(),
            out_vars: Vec::new(),
            out_loc: Vec::new(),
            allows: Vec::new(),
            externals: Default::default(),
            used_id_keys: Default::default(),
            temporaries: Default::default(),
            syms: Default::default(),
            game,
            numbered: Vec::new(),
            subject: None,
        }
    }

    pub fn run(mut self) -> CheckOutput {
        self.prepare();
        self.check_functions();
        self.process_work();
        self.collect_externals();
        self.lint_imports();
        self.finish()
    }

    /// The phases before any code is checked: schemas, modules, imports,
    /// declaration names and `extend` variables. Names of every module
    /// resolve afterwards.
    pub fn prepare(&mut self) {
        self.build_schemas();
        self.collect_modules();
        self.resolve_imports();
        self.check_duplicates();
        self.collect_decl_names();
        self.resolve_deferred_imports();
        self.collect_extend_vars();
    }

    fn process_work(&mut self) {
        let work = std::mem::take(&mut self.work);
        for w in &work {
            if !self.conds_active(&w.conds) {
                continue;
            }
            let mut cx = Ctx::new(w.module, Mode::Comptime);
            match &w.kind {
                WorkKind::Decl(g) => self.top_decl(&mut cx, w.attrs, g),
                WorkKind::Comptime(block) => {
                    self.exec_comptime_top(&mut cx, &block.stmts);
                }
                WorkKind::Assert(sa) => self.static_assert(&mut cx, sa, w.span),
                WorkKind::Raw(raw) => self.top_raw(&mut cx, w.attrs, raw, w.span),
                WorkKind::Const(id) => {
                    self.const_value(*id);
                }
            }
        }
        self.work = work;
    }

    fn finish(mut self) -> CheckOutput {
        // Drop exact repeats (generic checks and specialisations report the
        // same problem in a function body).
        let mut seen = HashSet::new();
        let mut diags = Vec::new();
        for d in std::mem::take(&mut self.diags) {
            let key = (d.code, d.primary.span, d.message.clone());
            if seen.insert(key) {
                diags.push(d);
            }
        }
        let symbols = self.take_symbols();
        let mut files = BTreeMap::new();
        for f in self.input.files.iter().chain(&self.input.pack_lib) {
            files.insert(f.file, f.path.clone());
        }
        CheckOutput {
            items: self.out_items,
            functions: self.out_fns,
            vars: self.out_vars,
            loc: self.out_loc,
            files,
            ids: self.ids,
            numbered: self.numbered,
            constructs: self.schemas.registry.iter().cloned().collect(),
            allows: self.allows,
            externals: self.externals,
            used_id_keys: self.used_id_keys,
            temporaries: self.temporaries,
            symbols,
            diagnostics: diags,
        }
    }

    // ---- helpers ----------------------------------------------------------

    pub fn error(&mut self, code: &'static str, msg: impl Into<String>, span: Span) {
        self.diags.push(Diagnostic::error(code, msg, span));
    }

    pub fn warn(&mut self, code: &'static str, msg: impl Into<String>, span: Span) {
        self.diags.push(Diagnostic::warning(code, msg, span));
    }

    pub fn push(&mut self, d: Diagnostic) {
        self.diags.push(d);
    }

    pub fn mod_id(&self) -> &'a str {
        &self.input.mod_id
    }

    pub fn origin(&self, module: ModId) -> NameOrigin {
        self.modules[module].origin.clone()
    }

    /// A fresh temporary variable name.
    pub fn temp(&mut self) -> String {
        self.temp_counter += 1;
        let name =
            self.persistent_or_temp(&format!("{}__tmp_{}", self.mod_id(), self.temp_counter));
        self.temporaries.insert(name.clone());
        name
    }

    /// A fresh temporary for a condition: a trigger-side temporary
    /// variable, never global (`IrTrigger::SetTemp`).
    pub fn temp_local(&mut self) -> String {
        self.temp_counter += 1;
        let name = format!("{}__tmp_{}", self.mod_id(), self.temp_counter);
        self.temporaries.insert(name.clone());
        name
    }

    /// `name` as a global variable when the pack has them
    /// (`GamePack::global_variable_prefix`): temporaries are set in one
    /// scope and may be read in another.
    /// Name of an effect-side temporary: a temporary variable when the
    /// pack has them in effects (`GamePack::effect_temporaries`), else a
    /// global variable ([`Checker::global_var`]).
    pub fn persistent_or_temp(&self, name: &str) -> String {
        if self.pack.effect_temporaries() {
            name.to_owned()
        } else {
            self.global_var(name)
        }
    }

    /// `name = value` in an effect: a temporary variable effect for the
    /// compiler's temporaries when the pack has them, else `set_variable`.
    pub fn effect_set(
        &self,
        name: String,
        value: march_ir::ir::IrArg,
        span: Span,
    ) -> march_ir::ir::IrEffect {
        if self.pack.effect_temporaries() && self.temporaries.contains(&name) {
            march_ir::ir::IrEffect::SetTemp { name, value, span }
        } else {
            march_ir::ir::IrEffect::SetVar { name, value, span }
        }
    }

    /// `name op= value` in an effect (see [`Checker::effect_set`]).
    pub fn effect_op(
        &self,
        op: march_ir::ir::VarOp,
        name: String,
        value: march_ir::ir::IrArg,
        span: Span,
    ) -> march_ir::ir::IrEffect {
        if self.pack.effect_temporaries() && self.temporaries.contains(&name) {
            march_ir::ir::IrEffect::TempOp {
                op,
                name,
                value,
                span,
            }
        } else {
            march_ir::ir::IrEffect::VarOp {
                op,
                name,
                value,
                span,
            }
        }
    }

    pub fn global_var(&self, name: &str) -> String {
        match self.pack.global_variable_prefix() {
            Some(prefix) => format!("{prefix}{name}"),
            None => name.to_owned(),
        }
    }

    /// Reports `code` unless `span` is already covered by an error (keeps
    /// one error per cause).
    pub fn not_const(&mut self, what: &str, span: Span) {
        self.error(
            codes::NOT_CONST,
            format!(
                "{what} must be known at compile time, but this value is only known in the game"
            ),
            span,
        );
    }
}

/// Conditions of an item or entry, outermost first.
pub(crate) type Conds<'a> = Vec<CondRef<'a>>;
