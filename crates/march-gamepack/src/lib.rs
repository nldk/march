//! Game pack interface: data format and the traits a game pack implements.
//! Contract 2: `docs/contracts/02-game-pack.md`.

pub mod army;
pub mod checks;
pub mod data;
pub mod platform;
pub mod start;
pub mod visuals;

use checks::CheckRules;
use data::PackData;
use data::PackError;
use march_diagnostics::Diagnostic;
use march_ir::ir::{IrDecl, IrLoc};
use march_ir::{BuildContext, LoweringInput, LoweringOutput};
use march_pdx::PdxOp;
use march_preview::TreePreview;
use march_project::Manifest;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Os {
    Linux,
    Windows,
    MacOs,
}

impl Os {
    pub fn current() -> Os {
        if cfg!(windows) {
            Os::Windows
        } else if cfg!(target_os = "macos") {
            Os::MacOs
        } else {
            Os::Linux
        }
    }
}

/// Rust code a construct schema names with `lower with hook "name"`.
pub trait LoweringHook: Send + Sync {
    fn lower(&self, input: &LoweringInput) -> Result<LoweringOutput, Vec<Diagnostic>>;

    /// `true`: the hook writes all localisation of its declaration itself,
    /// so `LoweringOutput::loc` *replaces* `LoweringInput::loc` (the
    /// checker's `<id>.<field>` keys are not written). `false` (default):
    /// the output's entries are added to the input's.
    fn replaces_loc(&self) -> bool {
        false
    }

    /// Warnings about a declaration this hook lowers, called by code
    /// generation with the same input as [`LoweringHook::lower`].
    fn lint(&self, _input: &LoweringInput) -> Vec<Diagnostic> {
        Vec::new()
    }

    /// Checks across every top-level declaration this hook lowers in the
    /// build (both forms of its constructs), in source order: what no
    /// single declaration shows (a cycle, two objects in one place).
    /// Called once per hook by code generation, before lowering; errors
    /// fail the build like a lowering's.
    fn check_all(&self, _decls: &[&IrDecl], _build: &BuildContext) -> Vec<Diagnostic> {
        Vec::new()
    }

    /// Output that comes from every top-level declaration this hook
    /// lowers together rather than from one (e.g. a game's state layout, which
    /// rewrites state files and whole map files): files, localisation and
    /// game-file patches, merged like a lowering's output. Called once per
    /// hook by code generation, after [`LoweringHook::check_all`] and
    /// before the declarations are lowered one by one; errors fail the
    /// build (warnings belong in `check_all`).
    /// Each declaration comes with the checker's localisation of it
    /// (`String` fields are keys into it).
    fn lower_all(
        &self,
        _decls: &[(&IrDecl, &[march_ir::ir::IrLoc])],
        _mod_id: &str,
        _build: &BuildContext,
    ) -> Result<LoweringOutput, Vec<Diagnostic>> {
        Ok(LoweringOutput::default())
    }
}

/// Files the core writes that are not owned by a construct.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OutputKind {
    ScriptedEffects,
    ScriptedTriggers,
    Localisation { language: String },
}

/// How this game writes Paradox variables (differs between games).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VariableSyntax {
    pub set: &'static str,
    pub add: &'static str,
    pub sub: &'static str,
    pub mul: &'static str,
    pub div: &'static str,
    /// Trigger comparing a variable.
    pub check: &'static str,
    /// Prefix to read a variable as a value, e.g. `var:`.
    pub reference_prefix: &'static str,
    /// Temporary variables inside conditions: triggers that set / change a
    /// temporary variable and are always true (`IrTrigger::SetTemp`,
    /// `IrTrigger::TempOp`).
    pub temp_set: &'static str,
    pub temp_add: &'static str,
    pub temp_sub: &'static str,
    pub temp_mul: &'static str,
    pub temp_div: &'static str,
}

/// Where a game runs effects once, when a new game starts (contract 2 §6):
/// `blocks` are nested around the effects in the file at `path`
/// (relative to the mod folder), e.g. `blocks = ["hooks", "on_start"]`
/// writes `hooks = { on_start = { … } }`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartupEffects {
    pub path: String,
    /// Outermost first.
    pub blocks: Vec<String>,
}

/// One object from the installed game (a country tag, a state, …).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameObject {
    /// Game-side id: `BEL`, `6`.
    pub id: String,
    /// Display or MARCH name if known: `Belgium`, `Brabant`.
    pub name: String,
    /// Further properties comptime code may read (`owner = BEL`).
    pub props: BTreeMap<String, String>,
}

/// Data read from the installed game. Empty in degraded mode (no install).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GameData {
    pub version: Option<String>,
    /// By MARCH type or list name: `Country` → tags, `State` → states.
    pub objects: BTreeMap<String, Vec<GameObject>>,
}

impl GameData {
    /// The objects of `kinds` as hooks see them
    /// (`march_ir::BuildContext::objects`): kind → id → props.
    pub fn facts(&self, kinds: &[&str]) -> march_ir::ir::GameFacts {
        kinds
            .iter()
            .filter_map(|k| {
                let objs = self.objects.get(*k)?;
                let by_id = objs
                    .iter()
                    .map(|o| (o.id.clone(), o.props.clone()))
                    .collect();
                Some(((*k).to_owned(), by_id))
            })
            .collect()
    }

    /// What lowering hooks learn about the build from the game
    /// (`march_ir::BuildContext`): whether data was loaded, the objects
    /// that need a DLC, and the objects of the kinds `pack`'s hooks read
    /// (`GamePack::hook_objects`).
    pub fn build_context(
        &self,
        pack: &dyn GamePack,
        requires_dlc: Vec<String>,
    ) -> march_ir::BuildContext {
        march_ir::BuildContext {
            requires_dlc,
            dlc_objects: self.dlc_objects(),
            game_data: !self.objects.is_empty(),
            objects: std::sync::Arc::new(self.facts(pack.hook_objects())),
            declared: Default::default(),
            game_files: Default::default(),
        }
    }

    /// Objects that need a DLC (prop `dlc`), keyed `<Kind>:<id>` → the
    /// DLC's name (`march_ir::BuildContext::dlc_objects`).
    pub fn dlc_objects(&self) -> BTreeMap<String, String> {
        self.objects
            .iter()
            .flat_map(|(kind, objs)| {
                objs.iter().filter_map(move |o| {
                    let dlc = o.props.get("dlc").filter(|d| !d.is_empty())?;
                    Some((format!("{kind}:{}", o.id), dlc.clone()))
                })
            })
            .collect()
    }
}

/// One game. Everything game-specific lives behind this trait.
pub trait GamePack: Send + Sync {
    /// Matches `mod.game` in `mod.toml`.
    fn id(&self) -> &str;
    /// Merged generated + overlay data.
    fn data(&self) -> &PackData;
    /// Folder with the pack's MARCH code (construct declarations).
    fn lib_dir(&self) -> &Path;
    fn hook(&self, name: &str) -> Option<&dyn LoweringHook>;
    /// Descriptor files to write: paths relative to `target/<variant>/`.
    fn descriptor(&self, manifest: &Manifest, mod_dir: &Path) -> Vec<(PathBuf, Vec<u8>)>;
    /// The game's user mod folder on this OS, if known.
    fn default_mod_dir(&self, os: Os) -> Option<PathBuf>;
    /// The installed game folder, if found.
    fn detect_install(&self) -> Option<PathBuf>;
    /// Reads game data from an install; `None` → empty data (degraded mode).
    fn load_game(&self, install: Option<&Path>) -> Result<GameData, PackError>;
    /// Adds to `game` (read from the install) the numbered objects a build
    /// variant's `[mods]` add (`files`: the install, then the mods), so the
    /// mod's own numbered objects (contract 2 §5) are numbered after them.
    /// Default: nothing.
    fn add_mod_objects(&self, _game: &mut GameData, _files: &march_ir::GameFiles) {}
    /// The game data as the program's declarations leave it, for
    /// compile-time reads (contract 2 §5): given the data a first check
    /// used (numbered objects included) and that check's top-level
    /// declarations, `Some` changed data makes the checker check the
    /// program again with it; `None` (the default) keeps the first check.
    /// The second check's declarations are not given back to this hook.
    fn game_after_declarations(&self, _game: &GameData, _decls: &[&IrDecl]) -> Option<GameData> {
        None
    }
    /// Where core-owned output goes, relative to the mod folder.
    fn output_path(&self, kind: &OutputKind, mod_id: &str) -> String;
    fn variables(&self) -> &VariableSyntax;
    /// Comparison operators the game accepts; others are rewritten with
    /// `march_pdx::lower_compare`.
    fn compare_ops(&self) -> &[PdxOp];
    /// Predeclared compile-time lists of game data: `(MARCH name, key in
    /// GameData::objects)`, e.g. `("states", "State")`. Default: none.
    fn comptime_lists(&self) -> Vec<(String, String)> {
        Vec::new()
    }
    /// How deep the top-level blocks of output file `path` are containers
    /// (contract 2 §6): a lowering's top-level block whose key matches a
    /// block already in the file is merged into it, recursively for `n`
    /// levels (`ideas = { country = { … } }` → 2), so the file holds one
    /// wrapper. Default 0: blocks are concatenated as they are.
    fn merge_depth(&self, _path: &str) -> usize {
        0
    }
    /// What `march check` needs to know about this game (lints, conflict
    /// checker, error log). Default: nothing; game-specific checks are skipped.
    fn check_rules(&self) -> Option<&CheckRules> {
        None
    }
    /// A preview of a declaration this pack can draw (e.g. a tree laid out
    /// exactly as in the generated files), given the checker's localisation
    /// entries for display text. `None`: this construct has no preview.
    /// Default: no previews.
    fn preview(
        &self,
        decl: &IrDecl,
        loc: &[IrLoc],
    ) -> Option<Result<TreePreview, Vec<Diagnostic>>> {
        let _ = (decl, loc);
        None
    }

    // Optional capabilities (contract 2 §6). Every one has a default, so a
    // pack implements only what its game has.

    /// The data layer generated from the installed game (contract 2 §3), if
    /// this pack has one. Default: none.
    fn generated_layer(&self) -> Option<&dyn GeneratedLayer> {
        None
    }

    /// Version of the game installed at `install`, if it can be read.
    /// Compared with `mod.game_version` (W0902). Default: unknown.
    fn installed_version(&self, _install: &Path) -> Option<String> {
        None
    }

    /// `game_version` that `march new` writes: derived from `installed` (an
    /// [`GamePack::installed_version`]) when given, else the pack's
    /// default. `None` → the build tool's fallback.
    fn new_game_version(&self, _installed: Option<&str>) -> Option<String> {
        None
    }

    /// Single-line `key=value` entries of descriptor files that the game's
    /// launcher adds to an installed mod (e.g. `remote_file_id`, written
    /// on workshop upload). `march install` keeps them when it rewrites a
    /// descriptor that lacks them. Default: none.
    fn descriptor_preserved_keys(&self) -> &[&str] {
        &[]
    }

    /// Steam app id: workshop mods are looked up only in
    /// `steamapps/workshop/content/<id>`. `None` → any app's folder.
    fn steam_app_id(&self) -> Option<u64> {
        None
    }

    /// How `icons/` and `flags/` are turned into game files. `None` → the
    /// build ignores those folders.
    /// The game has temporary variables in effects too, written with the
    /// `temp_*` forms of [`VariableSyntax`], readable from every scope the
    /// effect enters and gone when it has run. The checker then keeps its
    /// effect-side temporaries and runtime function arguments in them
    /// (`IrEffect::SetTemp`/`TempOp`) instead of persistent global
    /// variables, so they never reach save games. Default: no.
    fn effect_temporaries(&self) -> bool {
        false
    }

    /// Prefix that makes a variable name global (one value for the whole
    /// game, readable from any scope), e.g. `global.`. Without
    /// [`GamePack::effect_temporaries`] the checker stores temporaries and
    /// runtime function arguments in global variables, so they can be read
    /// after the code changed scope. `None`: they are kept on the scope
    /// they are set in.
    fn global_variable_prefix(&self) -> Option<&str> {
        None
    }

    fn asset_spec(&self) -> Option<march_assets::AssetSpec> {
        None
    }

    /// Kinds of [`GameData::objects`] lowering hooks receive, with their
    /// props, in `march_ir::BuildContext::objects` (to check a new object
    /// against the game's of its kind, to place a technology on the
    /// research screen). Default: none.
    fn hook_objects(&self) -> &[&str] {
        &[]
    }

    /// Where effects run once when a new game starts, for mod `mod_id`.
    /// Code generation sets `extend` variables with a non-zero default
    /// there (in every object of the variable's scope type, through
    /// `[[scope]] every_effect`). `None` (default): such defaults are E0311.
    fn startup_effects(&self, _mod_id: &str) -> Option<StartupEffects> {
        None
    }

    /// How editors draw this game's constructs (event window, focus boxes,
    /// sprite names; [`visuals`]). Default: nothing; editors use a generic
    /// look.
    fn visuals(&self) -> Option<&dyn visuals::Visuals> {
        None
    }

    /// How the game starts (Studio part 4): countries' starting positions,
    /// states' setup and starting armies read from the install's history
    /// files ([`start::StartData`]). `None` → this game has no setup support.
    fn start_data(&self, install: &Path) -> Option<Box<dyn start::StartData>> {
        let _ = install;
        None
    }

    /// The army country `tag` starts with at `at` in the install, for a
    /// player with every DLC (the Studio's read-only army). `None` → none,
    /// or this game has no starting armies.
    fn army_start(&self, install: &Path, tag: &str, at: start::Date) -> Option<start::ArmyStart> {
        let _ = (install, tag, at);
        None
    }

    /// "Edit the army": the MARCH `army { … }` block of country `tag`'s
    /// army at `at` in the install, written so that it builds back to the
    /// same army. `None` → none, or this game has no importer.
    fn import_army(&self, install: &Path, tag: &str, at: start::Date) -> Option<String> {
        let _ = (install, tag, at);
        None
    }

    /// [`GamePack::army_start`] for a player who owns exactly the DLC in
    /// `dlc` (e.g. every DLC but the two an army needs). `None` → none, or
    /// this game can't read armies per DLC.
    fn army_start_for(
        &self,
        install: &Path,
        tag: &str,
        at: start::Date,
        dlc: &start::DlcSet,
    ) -> Option<start::ArmyStart> {
        let _ = (install, tag, at, dlc);
        None
    }

    /// [`GamePack::import_army`] for a player who owns exactly the DLC in
    /// `dlc`. `None` → none, or this game can't import armies per DLC.
    fn import_army_for(
        &self,
        install: &Path,
        tag: &str,
        at: start::Date,
        dlc: &start::DlcSet,
    ) -> Option<String> {
        let _ = (install, tag, at, dlc);
        None
    }

    /// The DLC `army` needs (its sub-units' and equipment's, as `game`
    /// knows them), sorted, each once. Default: none.
    fn army_dlc(&self, game: &GameData, army: &start::ArmyStart) -> Vec<String> {
        let _ = (game, army);
        Vec::new()
    }

    /// How to read the game's map (province bitmap, provinces, states,
    /// countries) for the Studio's map view: `march_map::load_cached(source,
    /// install, cache)`. `None` → this game has no map support.
    fn map_source(&self) -> Option<&dyn march_map::MapSource> {
        None
    }
}

/// Every preview `pack` draws for `decls`, in source order. Children of a
/// declaration without a preview are searched too. Errors of all
/// declarations are collected; any error → `Err`.
pub fn previews(
    pack: &dyn GamePack,
    decls: &[IrDecl],
    loc: &[IrLoc],
) -> Result<Vec<TreePreview>, Vec<Diagnostic>> {
    fn walk(
        pack: &dyn GamePack,
        decls: &[IrDecl],
        loc: &[IrLoc],
        out: &mut Vec<TreePreview>,
        errors: &mut Vec<Diagnostic>,
    ) {
        for decl in decls {
            match pack.preview(decl, loc) {
                Some(Ok(tree)) => out.push(tree),
                Some(Err(e)) => errors.extend(e),
                None => walk(pack, &decl.children, loc, out, errors),
            }
        }
    }
    let (mut out, mut errors) = (Vec::new(), Vec::new());
    walk(pack, decls, loc, &mut out, &mut errors);
    if errors.is_empty() {
        Ok(out)
    } else {
        Err(errors)
    }
}

/// A pack's generated data layer (contract 2 §3): data parsed from the
/// installed game, cached per game version under the user cache. Never
/// committed or shipped.
pub trait GeneratedLayer: Send + Sync {
    /// Where [`GeneratedLayer::sync`] writes the data for the game at
    /// `install` below `cache` (the pack's cache folder). Does not write.
    fn cached_path(&self, install: &Path, cache: &Path) -> Result<PathBuf, PackError>;
    /// Generates the cached file unless it exists for this game version;
    /// returns its path (`march pack sync`).
    fn sync(&self, install: &Path, cache: &Path) -> Result<PathBuf, PackError>;
    /// This pack again, with the cached file merged under its overlay data.
    fn load_with(&self, generated: &Path) -> Result<Box<dyn GamePack>, PackError>;
}
