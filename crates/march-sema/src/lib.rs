//! Type checker and compile-time evaluator (track B).
//!
//! [`check`] turns parsed MARCH files into the input of code generation:
//! construct instances ([`march_ir::ir::IrDecl`]) with generated IDs,
//! localisation keys and typed IR blocks, specialised `effect`/`trigger`
//! functions, `extend` variables and top-level raw files, plus diagnostics.
//! Game knowledge comes only from the [`GamePack`] (its data and the construct
//! schemas declared in its `lib/` files) and from [`CheckInput::game`].
//!
//! # Pipeline
//!
//! 1. Construct schemas from the pack's `lib/` files (E0602 elsewhere, E0801).
//! 2. Every module's items go into one item table; `@if`/`@debugOnly`
//!    conditions are kept and evaluated lazily.
//! 3. Named declarations get their generated IDs in source order (numeric
//!    IDs through [`IdRegistry`]).
//! 4. Every function body is checked once *generically* (parameters are
//!    unknown values of their type); calls between functions give the call
//!    graph for the recursion check (E0501).
//! 5. Top-level items are processed in module order, then source order.
//!    Expressions evaluate to compile-time values where possible; runtime
//!    code becomes IR. Each call of an `effect`/`trigger` function is
//!    *specialised* for its compile-time arguments and the caller's scope
//!    type: the call site becomes `CallScripted { name }`, runtime arguments
//!    are first stored in variables `<name>_<param>`, and the body goes to
//!    [`CheckOutput::functions`]. Code generation decides inline vs scripted.
//!
//! # Conventions for code generation and lowering hooks
//!
//! - Loose statements of a `body: effect` / `body: trigger` construct are in
//!   `IrDecl::blocks["body"]`.
//! - `String` fields hold their localisation key as `PdxValue::Ident`; the
//!   text is in the item's `loc`. `name text` constructs (`option "OK"`) have
//!   `generated_id` = the key of their display text (`<parent>.option1`);
//!   `name none` constructs `<parent>.<keyword><n>`.
//! - Missing fields are filled with their schema defaults.
//! - Single-value effects/triggers have the argument `("value", arg)`.
//! - `@layout(below: X)` names X by its generated ID.

mod attrs;
mod calls;
mod checker;
mod class;
mod codes;
mod cond;
mod ctx;
mod decl;
mod expr;
pub mod filter;
mod game_index;
mod gamevalue;
mod ids;
mod items;
mod lowering;
mod modifier;
mod numbered;
mod object_scopes;
mod recursion;
mod schema;
mod stmt;
pub mod symbols;
mod types;
mod value;

pub use march_ir::types::{Type, UnitKind};
pub use numbered::{MOD_OBJECT, numbered_props, with_numbered};
pub use symbols::SymbolTable;

use march_codegen::{CodegenInput, FnDef, Item};
use march_diagnostics::{Diagnostic, FileId, Severity};
use march_gamepack::{GameData, GamePack};
use march_ir::construct::{ConstructRegistry, ConstructSchema};
use march_ir::ir::{IrLoc, IrVar};
use march_project::ids::IdRegistry;
use march_project::naming::NameOrigin;
use march_syntax::ast::SourceFile;
use std::collections::{BTreeMap, BTreeSet};

pub use march_check::{Allow, Program};

/// One parsed `.march` file.
#[derive(Debug, Clone)]
pub struct SourceInput {
    /// Relative to the project root (or pack folder), forward slashes.
    pub path: String,
    /// Module path (`events.belgium`); library files start with the
    /// library's import name (`focus_utils.layout`).
    pub module: String,
    /// The file id used in the AST's spans.
    pub file: FileId,
    pub source: String,
    pub ast: SourceFile,
    /// Own code or a library (prefix of generated names, contract 3 §5).
    pub origin: NameOrigin,
}

/// Build variant (contract 3 §2).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Variant {
    /// `[mods]` keys included in this build: `mod("x")` is true for them.
    pub mods: Vec<String>,
    /// `--debug`: `@if(debug)` and `@debugOnly` content is included.
    pub debug: bool,
    /// Every `[mods]` key of `mod.toml`: `mod("x")` with any other key is
    /// E0407. `None`: not checked (no manifest).
    pub known_mods: Option<Vec<String>>,
}

/// Everything the checker needs.
#[derive(Debug, Clone)]
pub struct CheckInput {
    /// `mod.id`.
    pub mod_id: String,
    /// Project and library files. Order does not matter (sorted by module).
    pub files: Vec<SourceInput>,
    /// The game pack's `lib/` files (see [`load_pack_lib`]).
    pub pack_lib: Vec<SourceInput>,
    /// Import names of the project's libraries (`focus_utils`), for W0201.
    pub libraries: Vec<String>,
    pub variant: Variant,
    /// From `GamePack::load_game`; empty = degraded mode.
    pub game: GameData,
    /// `march.ids.toml` as loaded.
    pub ids: IdRegistry,
    /// Generated names of the project's icons (`<mod_id>__<key>`, e.g.
    /// `m__army_tank` for `icons/army/tank.png`; the build's
    /// `BuiltAssets::icons[].name`). Where an `Ident` is expected (a focus
    /// `icon`, an event `picture`), a bare identifier `<key>` with `_` for
    /// folders (`army_tank`) names that icon and becomes its generated
    /// name; any other identifier is kept as written (a game sprite).
    pub icons: Vec<String>,
}

/// What the checker produces.
#[derive(Debug, Clone, Default)]
pub struct CheckOutput {
    /// Top-level items in source order: construct instances to lower with
    /// their hook (with their localisation) and top-level raw files.
    pub items: Vec<Item>,
    /// Specialised `effect`/`trigger` functions and `extend` methods.
    pub functions: Vec<FnDef>,
    /// Persistent variables declared with `extend`.
    pub vars: Vec<IrVar>,
    /// Localisation not tied to an item.
    pub loc: Vec<IrLoc>,
    /// Source file paths by file id (project, libraries and pack lib).
    pub files: BTreeMap<FileId, String>,
    /// The ID registry after assigning IDs: write back to `march.ids.toml`.
    pub ids: IdRegistry,
    /// The numbered mod objects (contract 2 §5) this check added to the
    /// game data, in source order per kind.
    pub numbered: Vec<march_project::ids::NumberedObject>,
    /// The game data the check read when the pack changed it after the
    /// program's declarations ([`GamePack::game_after_declarations`];
    /// numbered objects included), for editors; `None`: the input's game
    /// data with [`CheckOutput::numbered`] added ([`with_numbered`]).
    pub game: Option<std::sync::Arc<march_gamepack::GameData>>,
    /// Construct schemas of the game pack (see [`CheckOutput::construct_registry`]).
    pub constructs: Vec<ConstructSchema>,
    /// Every `@allow(…)` on an active item, declaration or function.
    pub allows: Vec<Allow>,
    /// Game-side names of active `extern` declarations.
    pub externals: BTreeSet<String>,
    /// `march.ids.toml` keys this build assigned or looked up.
    pub used_id_keys: BTreeSet<String>,
    /// Variable names the compiler made up (temporaries, runtime function
    /// arguments): not the mod's own state (never save IDs).
    pub temporaries: BTreeSet<String>,
    /// What names resolve to, types of expressions, scopes of blocks and
    /// generated IDs, for tools ([`symbols`]). Filled even when there are
    /// errors.
    pub symbols: SymbolTable,
    pub diagnostics: Vec<Diagnostic>,
}

impl CheckOutput {
    /// The registry code generation looks hooks up in.
    pub fn construct_registry(&self) -> ConstructRegistry {
        let mut reg = ConstructRegistry::default();
        for s in &self.constructs {
            // Duplicates were reported (E0801) while checking.
            let _ = reg.register(s.clone());
        }
        reg
    }

    pub fn has_errors(&self) -> bool {
        self.diagnostics
            .iter()
            .any(|d| d.severity == Severity::Error)
    }

    /// What the checks (`march_check`) need: the code generation input plus
    /// allows, externals and used ID keys.
    pub fn program(&self, mod_id: &str) -> Program {
        Program {
            code: self.codegen_input(mod_id),
            allows: self.allows.clone(),
            externals: self.externals.clone(),
            used_id_keys: self.used_id_keys.clone(),
            temporaries: self.temporaries.clone(),
        }
    }

    /// The input of code generation (`march_codegen::generate`).
    pub fn codegen_input(&self, mod_id: &str) -> CodegenInput {
        CodegenInput {
            mod_id: mod_id.to_owned(),
            files: self.files.clone(),
            items: self.items.clone(),
            functions: self.functions.clone(),
            vars: self.vars.clone(),
            loc: self.loc.clone(),
            ..CodegenInput::default()
        }
    }
}

/// Type checks and evaluates a whole mod. Never panics on bad input: every
/// problem is a diagnostic, and the output holds whatever could be checked.
///
/// Runs on its own thread with a large stack: compile-time code may nest
/// calls 256 deep (contract 1 §6), which the default stacks of test threads
/// cannot hold.
pub fn check(input: &CheckInput, pack: &dyn GamePack) -> CheckOutput {
    const STACK: usize = 256 << 20;
    std::thread::scope(|s| {
        let worker = std::thread::Builder::new()
            .name("march-check".into())
            .stack_size(STACK)
            .spawn_scoped(s, || numbered::check(input, pack));
        match worker {
            Ok(handle) => handle
                .join()
                .unwrap_or_else(|panic| std::panic::resume_unwind(panic)),
            // No thread available: run here with whatever stack we have.
            Err(_) => numbered::check(input, pack),
        }
    })
}

/// Reads and parses every `*.march` file in the pack's `lib_dir` (sorted by
/// name), giving them file ids from `first_file` on. Module path:
/// `<pack id>.<file stem>`. Parse and read errors are returned as diagnostics.
pub fn load_pack_lib(
    pack: &dyn GamePack,
    first_file: FileId,
) -> (Vec<SourceInput>, Vec<Diagnostic>) {
    let mut out = Vec::new();
    let mut diags = Vec::new();
    let dir = pack.lib_dir();
    let mut paths: Vec<_> = match std::fs::read_dir(dir) {
        Ok(rd) => rd
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.extension().is_some_and(|e| e == "march"))
            .collect(),
        Err(e) => {
            diags.push(Diagnostic::error(
                codes::PACK_LIB,
                format!("cannot read game pack library {}: {e}", dir.display()),
                march_diagnostics::Span::new(first_file, 0, 0),
            ));
            return (out, diags);
        }
    };
    paths.sort();
    for (i, path) in paths.iter().enumerate() {
        let file = FileId(first_file.0 + i as u32);
        let stem = path
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_default();
        let text = match std::fs::read_to_string(path) {
            Ok(t) => t,
            Err(e) => {
                diags.push(Diagnostic::error(
                    codes::PACK_LIB,
                    format!("cannot read {}: {e}", path.display()),
                    march_diagnostics::Span::new(file, 0, 0),
                ));
                continue;
            }
        };
        let (ast, parse_diags) = march_syntax::parse(file, &text);
        diags.extend(parse_diags);
        out.push(SourceInput {
            path: format!("lib/{stem}.march"),
            module: format!("{}.{stem}", pack.id()),
            file,
            source: text,
            ast,
            origin: NameOrigin::Library {
                name: pack.id().to_owned(),
                compat: "0".into(),
            },
        });
    }
    (out, diags)
}
