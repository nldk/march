//! The compile stage, injected into the build pipeline.
//!
//! Parsing (track A), checking (track B) and code generation (track C) plug
//! in by implementing [`Compiler`]; the build tool only writes what it
//! returns. Until they exist, [`PlaceholderCompiler`] reports E0906.

use crate::codes;
use crate::project::Project;
use crate::source::manifest_span;
use crate::variant::Variant;
use march_assets::icons::IconSprite;
use march_diagnostics::Diagnostic;
use march_gamepack::GamePack;
use march_pdx::LocFile;
use march_project::ids::IdRegistry;
use march_project::paths::SourceMap;

/// One generated file of the mod folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GeneratedFile {
    /// Relative to the mod folder (`target/<variant>/<mod_id>/`), forward
    /// slashes, e.g. `events/widgets_events.txt`.
    pub path: String,
    /// Exact bytes to write (localisation: with BOM).
    pub bytes: Vec<u8>,
}

#[derive(Debug, Clone, Default)]
pub struct CompileResult {
    /// Every generated file except the descriptor (the build tool asks the
    /// game pack for that).
    pub files: Vec<GeneratedFile>,
    pub source_map: SourceMap,
    /// All diagnostics of all stages. Any error means nothing is written.
    pub diagnostics: Vec<Diagnostic>,
    /// The ID registry after assigning IDs (`Some` when the compiler assigned
    /// any); written to `march.ids.toml` when it differs from `project.ids`.
    pub ids: Option<IdRegistry>,
    /// The checked program (what code generation got, plus `@allow`s,
    /// externs and the `march.ids.toml` keys used). When present, the build
    /// runs the lints and save-compatibility checks (`march_check`) and
    /// records the build's IDs in `target/<variant>/<mod_id>.ids.json`.
    /// `None` until the compiler provides it: those checks are skipped.
    pub program: Option<march_check::Program>,
    /// The default-language localisation (the compiler also writes it in
    /// `files`). The build makes the other languages' files from it and
    /// `loc/translations.csv`; `march loc` exports and reports against it.
    /// `None`: the compiler does not provide it (no translations are built).
    pub loc: Option<LocFile>,
    /// Changes to the game's own files (a starting-position `setup`): the
    /// build reads each target file from the game install (as it stands
    /// after the variant's mods), applies the steps and writes the whole
    /// file under its own path (contract 3 §6).
    pub patches: Vec<march_ir::ir::FilePatch>,
    /// The numbered mod objects of this build (contract 2 §5): recorded in
    /// `<mod_id>.ids.json` (`numbered`), W0705 when a number changed since
    /// the last build, E0705 when one could not be numbered (no game data).
    pub numbered: Vec<march_project::ids::NumberedObject>,
}

/// What the asset stage built from `icons/` and `flags/` before compiling
/// (spec §10). The checker resolves icon references against `icons` (sprite
/// names per icon) and lints can report missing ones.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BuiltAssets {
    /// One per converted icon, sorted by source path: `key` (path below its
    /// group folder without extension, e.g. `army/tank`), `group`, generated
    /// `name`, `texture` and the `sprites` names (e.g. `GFX_<mod>__army_tank`).
    pub icons: Vec<IconSprite>,
    /// Flag names (file stems: `BEL`, `BEL_fascism`), sorted by source path.
    pub flags: Vec<String>,
}

/// Source files → generated files. `project.sources` holds own and library
/// `.march` files (`Origin` says which library, for name prefixes);
/// `variant.mods` and `variant.debug` decide `@if(mod(..))` / `@if(debug)`.
pub trait Compiler {
    fn compile(&self, project: &Project, variant: &Variant, pack: &dyn GamePack) -> CompileResult;

    /// What the build calls: [`Compiler::compile`] with the assets already
    /// built, so icon references can be checked. Default: ignores them.
    fn compile_with_assets(
        &self,
        project: &Project,
        variant: &Variant,
        pack: &dyn GamePack,
        assets: &BuiltAssets,
    ) -> CompileResult {
        let _ = assets;
        self.compile(project, variant, pack)
    }
}

/// Stands in until the real compiler is wired into the CLI.
pub struct PlaceholderCompiler;

impl Compiler for PlaceholderCompiler {
    fn compile(&self, _: &Project, _: &Variant, _: &dyn GamePack) -> CompileResult {
        CompileResult {
            diagnostics: vec![
                Diagnostic::error(
                    codes::COMPILER_UNAVAILABLE,
                    "the MARCH compiler is not available yet in this build of `march`",
                    manifest_span(),
                )
                .with_help(
                    "parsing, type checking and code generation are still being built; \
                     project files, dependencies and installing already work",
                ),
            ],
            ..CompileResult::default()
        }
    }
}
