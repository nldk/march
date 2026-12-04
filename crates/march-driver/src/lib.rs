//! The MARCH compile stage: parser (`march_syntax`) → type checker
//! (`march_sema`) → code generation (`march_codegen`), plugged into the build
//! tool as a [`march_build::compiler::Compiler`] ([`Driver`]), into
//! `march preview` ([`check_project`]) and into the language server
//! ([`lsp::SemaSemantics`]). Game-agnostic: everything game-specific comes
//! from the `GamePack`.
//!
//! # What [`Driver`] does
//!
//! 1. Parses every `.march` file of `Project::sources` (own and library
//!    files, with their `FileId`s). Own files are modules named after their
//!    path below `src/` (`src/events/belgium.march` → `events.belgium`);
//!    library files get the library's import name in front
//!    (`focus-utils` → `focus_utils.layout`) and the library name prefix
//!    (`NameOrigin::library`).
//! 2. Loads the pack's `lib/` with `march_sema::load_pack_lib`, using the
//!    `FileId`s the session registered (`Project::register_pack_lib`) so
//!    diagnostics in them render with their path.
//! 3. Reads game data with `GamePack::load_game` from the given install
//!    (`--game-dir`, or the detected one). When that fails the build goes on
//!    without game data (degraded mode) with warning W0903.
//! 4. Runs `march_sema::check`; when nothing reported an error, runs
//!    `march_codegen::generate` (without translations: the build tool writes
//!    the other languages from `CompileResult::loc`).
//! 5. Returns files, source map, all diagnostics, the ID registry, the
//!    default-language localisation and the checked `Program` (lints and
//!    save-compatibility checks run on it).

pub mod lsp;
pub mod program;

use march_build::compiler::{BuiltAssets, CompileResult, Compiler, GeneratedFile};
use march_build::project::Project;
use march_build::source::{Origin, SourceFile};
use march_build::variant::Variant;
use march_diagnostics::{Diagnostic, FileId, Severity};
use march_gamepack::{GameData, GamePack};
use march_project::naming::NameOrigin;
use march_sema::{CheckInput, CheckOutput, SourceInput};
use std::path::{Path, PathBuf};

/// Warning: the game data could not be read from the install; the build
/// checks without it (degraded mode, contract 2 §3).
pub const GAME_DATA_UNREADABLE: &str = "W0903";

/// Where game data (country tags, states) comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GameSource {
    /// `GamePack::detect_install`.
    Detect,
    /// This install folder (`--game-dir` or the session's detected one);
    /// `None`: no game data (degraded mode).
    Install(Option<PathBuf>),
}

impl GameSource {
    /// `MARCH_GAME_DIR` when set (what `--game-dir` defaults to), else
    /// [`GameSource::Detect`]. For tools without command line options
    /// (`march lsp`).
    pub fn from_env() -> GameSource {
        match std::env::var_os("MARCH_GAME_DIR") {
            Some(dir) if !dir.is_empty() => GameSource::Install(Some(PathBuf::from(dir))),
            _ => GameSource::Detect,
        }
    }
}

/// The real compiler.
#[derive(Debug, Clone)]
pub struct Driver {
    pub game: GameSource,
}

/// Parse and check results of a project.
#[derive(Debug, Clone, Default)]
pub struct Checked {
    pub output: CheckOutput,
    /// Parse diagnostics of project, library and pack `lib/` files, and
    /// problems reading game data.
    pub diagnostics: Vec<Diagnostic>,
}

impl Checked {
    /// Every diagnostic: parsing, game data, checking.
    pub fn all_diagnostics(&self) -> Vec<Diagnostic> {
        let mut out = self.diagnostics.clone();
        out.extend(self.output.diagnostics.iter().cloned());
        out
    }

    pub fn has_errors(&self) -> bool {
        has_errors(&self.diagnostics) || self.output.has_errors()
    }
}

fn has_errors(diags: &[Diagnostic]) -> bool {
    diags.iter().any(|d| d.severity == Severity::Error)
}

/// Module path of a file below a `src/` folder: `events/belgium.march` →
/// `events.belgium`.
pub fn module_path(rel: &str) -> String {
    let rel = rel.strip_suffix(".march").unwrap_or(rel);
    rel.split('/').collect::<Vec<_>>().join(".")
}

/// Import name of a library key: `focus-utils` → `focus_utils`.
pub fn import_name(library: &str) -> String {
    library.replace('-', "_")
}

fn slash(path: &Path) -> String {
    path.components()
        .map(|c| c.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}

/// The module and name origin of a project or library source file.
fn module_of(project: &Project, file: &SourceFile) -> Option<(String, NameOrigin)> {
    match &file.origin {
        Origin::Own => {
            let rel = file.display.strip_prefix("src/").unwrap_or(&file.display);
            Some((module_path(rel), NameOrigin::Own))
        }
        Origin::Library { name, version } => {
            let lib = project
                .libraries
                .iter()
                .find(|l| &l.name == name && &l.version == version)?;
            let rel = file.path.strip_prefix(lib.root.join("src")).ok()?;
            let module = format!("{}.{}", import_name(name), module_path(&slash(rel)));
            Some((module, NameOrigin::library(name, version)))
        }
        _ => None,
    }
}

/// The install folder `game` names (detected for [`GameSource::Detect`]).
pub fn install_of(pack: &dyn GamePack, game: &GameSource) -> Option<PathBuf> {
    match game {
        GameSource::Detect => pack.detect_install(),
        GameSource::Install(dir) => dir.clone(),
    }
}

/// The game's files a build of `variant` reads (`BuildContext::game_files`):
/// the install, then the folders of the variant's `[mods]` that are
/// installed, in `mod.toml` order.
pub fn game_files(
    project: &Project,
    variant: &Variant,
    pack: &dyn GamePack,
    install: Option<PathBuf>,
) -> march_ir::GameFiles {
    use march_build::mods::{ModSearch, check_mods, workshop_dirs_for_install};
    let mods = if variant.mods.is_empty() {
        Vec::new()
    } else {
        let search = ModSearch {
            workshop_dirs: install
                .as_deref()
                .map(workshop_dirs_for_install)
                .unwrap_or_default(),
            mod_dir: pack.default_mod_dir(march_gamepack::Os::current()),
            app_id: pack.steam_app_id(),
        };
        check_mods(project, &search)
            .0
            .into_iter()
            .filter(|m| variant.includes(&m.key))
            .filter_map(|m| m.location)
            .collect()
    };
    march_ir::GameFiles::new(install, mods)
}

/// Reads the game data; on failure, empty data plus a W0903 warning.
pub fn load_game_data(pack: &dyn GamePack, game: &GameSource) -> (GameData, Vec<Diagnostic>) {
    let install = install_of(pack, game);
    match pack.load_game(install.as_deref()) {
        Ok(data) => (data, Vec::new()),
        Err(e) => {
            let shown = install
                .as_deref()
                .map(|p| format!(" at {}", p.display()))
                .unwrap_or_default();
            let d = Diagnostic::warning(
                GAME_DATA_UNREADABLE,
                format!("cannot read the game's data{shown}: {e}"),
                march_build::source::manifest_span(),
            )
            .with_help(
                "country tags and states are not checked; pass --game-dir <game folder> \
                 (or set MARCH_GAME_DIR) to check them",
            );
            (GameData::default(), vec![d])
        }
    }
}

/// What lowering hooks learn about the build (`march_ir::BuildContext`):
/// the project's `requires_dlc`, the game objects that need a DLC and the
/// game objects the pack's hooks read (`GamePack::hook_objects`,
/// `GameData::build_context`).
pub fn build_context(
    project: &Project,
    pack: &dyn GamePack,
    game: &GameData,
) -> march_ir::BuildContext {
    game.build_context(pack, project.manifest.r#mod.requires_dlc.clone())
}

/// Adds the numbered mod objects of a check (contract 2 §5) to the game
/// objects hooks read, with the props the checker gave them
/// (`march_sema::numbered_props`), for the kinds the pack's hooks read.
pub fn add_numbered(
    build: &mut march_ir::BuildContext,
    numbered: &[march_project::ids::NumberedObject],
    pack: &dyn GamePack,
) {
    let kinds = pack.hook_objects();
    let mut wanted = numbered
        .iter()
        .filter(|o| kinds.contains(&o.kind.as_str()))
        .peekable();
    if wanted.peek().is_none() {
        return;
    }
    let objects = std::sync::Arc::make_mut(&mut build.objects);
    for o in wanted {
        objects
            .entry(o.kind.clone())
            .or_default()
            .insert(o.number.to_string(), march_sema::numbered_props(o));
    }
}

/// Code generation input of a checked program with the build's context.
fn codegen_input(
    out: &march_sema::CheckOutput,
    mod_id: &str,
    build: march_ir::BuildContext,
) -> march_codegen::CodegenInput {
    march_codegen::CodegenInput {
        build,
        ..out.codegen_input(mod_id)
    }
}

/// The pack's `lib/` files as checker input, with the `FileId`s the session
/// registered for them (else ids after the project's files).
fn pack_lib(project: &Project, pack: &dyn GamePack) -> (Vec<SourceInput>, Vec<Diagnostic>) {
    let registered: Vec<FileId> = project
        .sources
        .files()
        .iter()
        .filter(|f| matches!(&f.origin, Origin::PackLib { pack: p } if p == pack.id()))
        .map(|f| f.id)
        .collect();
    let next = FileId(project.sources.files().len() as u32);
    let first = registered.first().copied().unwrap_or(next);
    let (lib, diags) = march_sema::load_pack_lib(pack, first);
    // The session registers the same sorted file list; if the folder changed
    // in between, fall back to ids nothing else uses.
    let consistent = lib.iter().all(|s| {
        project
            .sources
            .get(s.file)
            .is_some_and(|f| matches!(f.origin, Origin::PackLib { .. }) && f.text == s.source)
    });
    if consistent || registered.is_empty() {
        (lib, diags)
    } else {
        march_sema::load_pack_lib(pack, next)
    }
}

/// Parses every source file of `project`, loads the pack's `lib/` and runs
/// the type checker with `game` and the project's built icons (their
/// generated names resolve short icon references, `CheckInput::icons`).
pub fn check_project(
    project: &Project,
    variant: &Variant,
    pack: &dyn GamePack,
    game: GameData,
    assets: &BuiltAssets,
) -> Checked {
    let mut diagnostics = Vec::new();
    let mut files = Vec::new();
    for file in project.sources.march_files() {
        let Some((module, origin)) = module_of(project, file) else {
            continue;
        };
        let (ast, parse_diags) = march_syntax::parse(file.id, &file.text);
        diagnostics.extend(parse_diags);
        files.push(SourceInput {
            path: file.display.clone(),
            module,
            file: file.id,
            source: file.text.clone(),
            ast,
            origin,
        });
    }
    let (pack_lib, lib_diags) = pack_lib(project, pack);
    diagnostics.extend(lib_diags);
    let input = CheckInput {
        mod_id: project.manifest.r#mod.id.clone(),
        files,
        pack_lib,
        libraries: project
            .libraries
            .iter()
            .map(|l| import_name(&l.name))
            .collect(),
        variant: march_sema::Variant {
            mods: variant.mods.clone(),
            debug: variant.debug,
            known_mods: Some(project.manifest.mods.keys().cloned().collect()),
        },
        game,
        ids: project.ids.clone(),
        icons: assets.icons.iter().map(|i| i.name.clone()).collect(),
    };
    let output = march_sema::check(&input, pack);
    Checked {
        output,
        diagnostics,
    }
}

/// [`check_project`] plus what `march check` reports about the program
/// when checking found no errors: code generation's diagnostics, the lints
/// (W1101–W1105; sprites are not checked) and save compatibility (W1130)
/// against the variant's last build. Their diagnostics go to
/// [`Checked::diagnostics`]. For editors that check unsaved texts (MARCH
/// Studio): build the `Project` with the editor's texts.
pub fn check_project_full(
    project: &Project,
    variant: &Variant,
    pack: &dyn GamePack,
    game: GameData,
    assets: &BuiltAssets,
) -> Checked {
    check_project_full_at(project, variant, pack, game, assets, None)
}

/// [`check_project_full`] with the game install `game` was loaded from:
/// code generation then reads the game's files as a build of `variant`
/// does ([`game_files`]), so hooks that derive output from them check the
/// same way.
pub fn check_project_full_at(
    project: &Project,
    variant: &Variant,
    pack: &dyn GamePack,
    game: GameData,
    assets: &BuiltAssets,
    install: Option<PathBuf>,
) -> Checked {
    let mut game = game;
    let files = game_files(project, variant, pack, install);
    pack.add_mod_objects(&mut game, &files);
    let mut build = build_context(project, pack, &game);
    build.game_files = files;
    let mut checked = check_project(project, variant, pack, game, assets);
    if checked.has_errors() {
        return checked;
    }
    add_numbered(&mut build, &checked.output.numbered, pack);
    let mod_id = &project.manifest.r#mod.id;
    let out = &checked.output;
    let generated = march_codegen::generate(
        &codegen_input(out, mod_id, build),
        &out.construct_registry(),
        pack,
    );
    let codegen_failed = has_errors(&generated.diagnostics);
    let mut extra = generated.diagnostics;
    if !codegen_failed {
        let root = project.root.join("target").join(&variant.name);
        extra.extend(program_checks(out, pack, &root, mod_id, variant.debug));
    }
    checked.diagnostics.extend(extra);
    checked
}

/// The build's lints (W1101–W1105; sprites are not checked here) and save
/// compatibility (W1130) against the installed build's record in `out_dir`
/// (`target/<variant>/`), if a build was installed.
pub(crate) fn program_checks(
    out: &CheckOutput,
    pack: &dyn GamePack,
    out_dir: &Path,
    mod_id: &str,
    debug: bool,
) -> Vec<Diagnostic> {
    let program = out.program(mod_id);
    let rules = pack.check_rules().cloned().unwrap_or_default();
    let ctx = march_check::LintContext {
        rules: &rules,
        pack: pack.data(),
        known_sprites: None,
    };
    let mut diags = march_check::lint(&program, &ctx);
    let record = out_dir.join(march_check::installed_ids_file_name(mod_id, debug));
    if let Some(previous) = std::fs::read_to_string(record)
        .ok()
        .and_then(|t| march_check::SavedIds::from_json(&t).ok())
    {
        let current = march_check::SavedIds::collect(&program, &rules, pack.data());
        diags.extend(march_check::save_compat(&previous, &current, &program));
    }
    diags
}

impl Driver {
    fn run(
        &self,
        project: &Project,
        variant: &Variant,
        pack: &dyn GamePack,
        assets: &BuiltAssets,
    ) -> CompileResult {
        let (mut game, game_diags) = load_game_data(pack, &self.game);
        let files = game_files(project, variant, pack, install_of(pack, &self.game));
        pack.add_mod_objects(&mut game, &files);
        let mut build = build_context(project, pack, &game);
        build.game_files = files;
        let mut checked = check_project(project, variant, pack, game, assets);
        checked.diagnostics.splice(0..0, game_diags);
        let mod_id = &project.manifest.r#mod.id;
        let mut result = CompileResult {
            diagnostics: checked.all_diagnostics(),
            ids: Some(checked.output.ids.clone()),
            numbered: checked.output.numbered.clone(),
            ..CompileResult::default()
        };
        add_numbered(&mut build, &checked.output.numbered, pack);
        if checked.has_errors() {
            return result;
        }
        let out = &checked.output;
        let generated = march_codegen::generate(
            &codegen_input(out, mod_id, build),
            &out.construct_registry(),
            pack,
        );
        let codegen_failed = has_errors(&generated.diagnostics);
        result.diagnostics.extend(generated.diagnostics);
        if codegen_failed {
            return result;
        }
        result.files = generated
            .files
            .into_iter()
            .map(|f| GeneratedFile {
                path: f.path,
                bytes: f.bytes,
            })
            .collect();
        result.source_map = generated.source_map;
        result.loc = generated.loc;
        result.patches = generated.patches;
        result.program = Some(out.program(mod_id));
        result
    }
}

impl Compiler for Driver {
    fn compile(&self, project: &Project, variant: &Variant, pack: &dyn GamePack) -> CompileResult {
        self.run(project, variant, pack, &BuiltAssets::default())
    }

    /// Icon names resolve short icon references; the build itself passes
    /// the icons' sprites to the missing-icon lint (W1106).
    fn compile_with_assets(
        &self,
        project: &Project,
        variant: &Variant,
        pack: &dyn GamePack,
        assets: &BuiltAssets,
    ) -> CompileResult {
        self.run(project, variant, pack, assets)
    }
}
