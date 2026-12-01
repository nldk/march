//! One command's view of a project: the loaded project, its game pack, the
//! selected variant and the `[mods]` status. The CLI is a thin layer on this.

use crate::build::{BuildMode, BuildReport, build_checked};
use crate::codes;
use crate::compiler::Compiler;
use crate::error::BuildError;
use crate::install::{InstallOptions, InstallReport, install_with};
use crate::mods::{ModSearch, ModStatus, check_mods, workshop_dirs_for_install};
use crate::pack::{load_pack, pack_cache_dir};
use crate::project::{LoadOptions, Project, find_root};
use crate::source::{manifest_span, toml_key_span};
use crate::variant::{Variant, VariantSpec, descriptor_manifest, resolve_variant};
use march_diagnostics::{Diagnostic, FileId, Span};
use march_gamepack::{GamePack, Os};
use std::path::{Path, PathBuf};

/// A game pack compiled into `march`, with what the core cannot know.
pub struct PackRegistration {
    /// Matches `mod.game`.
    pub id: &'static str,
    pub load: fn() -> Result<Box<dyn GamePack>, String>,
    /// `game_version` written by `march new`.
    pub game_version: &'static str,
    /// `src/main.march` written by `march new`.
    pub main_template: &'static str,
    /// Lines telling the user how to reload changed files in the running
    /// game (`march watch`); `changed` are paths relative to the mod folder.
    pub reload_hint: fn(changed: &[String]) -> Vec<String>,
}

#[derive(Debug, Clone, Default)]
pub struct Options {
    /// Folder to start looking for `mod.toml` in.
    pub project_dir: PathBuf,
    pub variant: VariantSpec,
    pub debug: bool,
    pub cache_dir: Option<PathBuf>,
    /// Game install folder; detected by the pack when `None`.
    pub game_dir: Option<PathBuf>,
}

pub struct Session<'r> {
    pub project: Project,
    pub registration: &'r PackRegistration,
    pub pack: Box<dyn GamePack>,
    pub variant: Variant,
    pub game_install: Option<PathBuf>,
    pub mods: Vec<ModStatus>,
    /// Warnings from loading (e.g. W0901, W0902); prepended to build
    /// diagnostics.
    pub warnings: Vec<Diagnostic>,
    /// One-line hints for the user (e.g. run `march pack sync`); the CLI
    /// prints them as `note: …`.
    pub notes: Vec<String>,
}

impl<'r> Session<'r> {
    pub fn open(opts: &Options, packs: &'r [PackRegistration]) -> Result<Session<'r>, BuildError> {
        let root = find_root(&opts.project_dir)?;
        let load = LoadOptions {
            cache_dir: opts.cache_dir.clone(),
            offline: false,
        };
        let (mut project, mut warnings) = Project::load(&root, &load)?;
        let fail = |project: Project, d: Diagnostic| BuildError::Diagnostics {
            sources: project.sources,
            diagnostics: vec![d],
        };

        let game = project.manifest.r#mod.game.clone();
        let Some(registration) = packs.iter().find(|p| p.id == game) else {
            let text = &project.sources.files()[0].text;
            let span = toml_key_span(text, "mod", "game")
                .map_or(manifest_span(), |(s, e)| Span::new(FileId(0), s, e));
            let known: Vec<&str> = packs.iter().map(|p| p.id).collect();
            let d = Diagnostic::error(
                codes::UNKNOWN_GAME,
                format!("this `march` has no game pack `{game}`"),
                span,
            )
            .with_help(format!("available game packs: {}", known.join(", ")));
            return Err(fail(project, d));
        };
        let variant = match resolve_variant(&project.manifest, &opts.variant, opts.debug) {
            Ok(v) => v,
            Err(d) => return Err(fail(project, d)),
        };
        let GameSetup {
            pack,
            game_install,
            notes,
        } = open_game(
            registration,
            opts.game_dir.clone(),
            opts.cache_dir.as_deref(),
        )?;
        if let Some(install) = &game_install {
            warnings.extend(check_game_version(&project, &*pack, install));
        }
        project.register_pack_lib(&*pack);
        let search = ModSearch {
            workshop_dirs: game_install
                .as_deref()
                .map(workshop_dirs_for_install)
                .unwrap_or_default(),
            mod_dir: pack.default_mod_dir(Os::current()),
            app_id: pack.steam_app_id(),
        };
        let (mods, mod_warnings) = check_mods(&project, &search);
        warnings.extend(mod_warnings);
        Ok(Session {
            project,
            registration,
            pack,
            variant,
            game_install,
            mods,
            warnings,
            notes,
        })
    }

    /// Compiles; in [`BuildMode::Write`] writes `target/<variant>/` unless
    /// there are errors.
    pub fn build(
        &self,
        compiler: &dyn Compiler,
        mode: BuildMode,
    ) -> Result<BuildReport, BuildError> {
        let mut report = build_checked(
            &self.project,
            &self.variant,
            &*self.pack,
            compiler,
            mode,
            &self.check_env(),
        )?;
        let mut diags = self.warnings.clone();
        diags.append(&mut report.diagnostics);
        report.diagnostics = diags;
        Ok(report)
    }

    /// The mod folder to install into: `override_dir` or the pack's default.
    pub fn mod_dir(&self, override_dir: Option<&Path>) -> Result<PathBuf, BuildError> {
        override_dir
            .map(Path::to_owned)
            .or_else(|| self.pack.default_mod_dir(Os::current()))
            .ok_or_else(|| {
                BuildError::Invalid(
                    "the game's mod folder is not known on this system; pass --mod-dir <folder>"
                        .to_owned(),
                )
            })
    }

    /// Installs a successful build.
    pub fn install(
        &self,
        report: &BuildReport,
        override_dir: Option<&Path>,
        options: &InstallOptions,
    ) -> Result<InstallReport, BuildError> {
        let mod_dir = self.mod_dir(override_dir)?;
        let manifest = descriptor_manifest(&self.project.manifest, &self.variant);
        let installed = install_with(&report.mod_dir, &manifest, &*self.pack, &mod_dir, options)?;
        // Save compatibility (W1130) compares later builds with this one.
        if let Some(out_dir) = report.mod_dir.parent() {
            let mod_id = &self.project.manifest.r#mod.id;
            let debug = self.variant.debug;
            let record = out_dir.join(march_check::build_ids_file_name(mod_id, debug));
            if record.is_file() {
                let to = out_dir.join(march_check::installed_ids_file_name(mod_id, debug));
                std::fs::copy(&record, &to).map_err(BuildError::io(&to))?;
            }
        }
        Ok(installed)
    }

    /// Path-library roots, watched by `march watch`.
    pub fn path_library_roots(&self) -> Vec<PathBuf> {
        self.project
            .libraries
            .iter()
            .filter(|l| l.source.starts_with("path+"))
            .map(|l| l.root.clone())
            .collect()
    }
}

/// A game pack set up for the installed game, the same way for every tool
/// (`march build`/`check`, the language server, MARCH Studio).
pub struct GameSetup {
    /// The registration's pack, with the generated layer of the installed
    /// game when it was synced (`march pack sync`).
    pub pack: Box<dyn GamePack>,
    /// `game_dir` (`--game-dir`, `MARCH_GAME_DIR`) or the detected install.
    pub game_install: Option<PathBuf>,
    /// Hints for the user, e.g. to run `march pack sync`.
    pub notes: Vec<String>,
}

/// Loads the pack of `registration` for the game at `game_dir` (else the
/// detected install), with its generated layer from the pack cache under
/// `cache_dir` (default: the user cache folder).
pub fn open_game(
    registration: &PackRegistration,
    game_dir: Option<PathBuf>,
    cache_dir: Option<&Path>,
) -> Result<GameSetup, BuildError> {
    let mut pack = load_pack(registration)?;
    let game_install = game_dir.or_else(|| pack.detect_install());
    let mut notes = Vec::new();
    if let Some(install) = &game_install
        && let Some(layered) = generated_layer(&*pack, install, cache_dir, &mut notes)?
    {
        pack = layered;
    }
    Ok(GameSetup {
        pack,
        game_install,
        notes,
    })
}

/// `pack` reloaded with its cached generated layer for the game at
/// `install` (cache folder from `cache_dir`, see [`pack_cache_dir`]), if
/// the pack has one and it was synced; otherwise a note. For callers that
/// already hold a loaded pack (see [`open_game`]).
pub fn generated_layer(
    pack: &dyn GamePack,
    install: &Path,
    cache_dir: Option<&Path>,
    notes: &mut Vec<String>,
) -> Result<Option<Box<dyn GamePack>>, BuildError> {
    let Some(layer) = pack.generated_layer() else {
        return Ok(None);
    };
    let cache = pack_cache_dir(cache_dir, pack.id());
    let cache = cache.as_path();
    let invalid = |e: march_gamepack::data::PackError| {
        BuildError::Invalid(format!(
            "could not load the generated data of game pack `{}`: {e}",
            pack.id()
        ))
    };
    match layer.cached_path(install, cache) {
        Ok(path) if path.is_file() => layer.load_with(&path).map(Some).map_err(invalid),
        _ => {
            let version = pack
                .installed_version(install)
                .map(|v| format!(" (version {v})"))
                .unwrap_or_default();
            notes.push(format!(
                "the installed game's data{version} is not cached; effects and triggers \
                 without typed pack data are unknown until you run `march pack sync`"
            ));
            Ok(None)
        }
    }
}

/// W0902 when the installed game's version is not covered by
/// `mod.game_version` (spec §7.2).
fn check_game_version(
    project: &Project,
    pack: &dyn GamePack,
    install: &Path,
) -> Option<Diagnostic> {
    let installed = pack.installed_version(install)?;
    let wanted = &project.manifest.r#mod.game_version;
    if crate::version::matches(wanted, &installed) {
        return None;
    }
    let text = &project.sources.files()[0].text;
    let span = toml_key_span(text, "mod", "game_version")
        .map_or(manifest_span(), |(s, e)| Span::new(FileId(0), s, e));
    Some(
        Diagnostic::warning(
            codes::GAME_VERSION_MISMATCH,
            format!(
                "the installed game is version {installed}, but mod.toml says game_version = \"{wanted}\""
            ),
            span,
        )
        .with_help("update `game_version` once the mod works with this game version"),
    )
}

/// Where a game pack's `data/` and `lib/` live for an installed `march`:
/// `$MARCH_PACKS_DIR/<id>`, else `<exe dir>/packs/<id>`, else
/// `<exe dir>/../share/march/packs/<id>`. `None` → the caller falls back (the CLI: the copy embedded in the binary).
pub fn locate_pack_dir(id: &str) -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("MARCH_PACKS_DIR") {
        let dir = PathBuf::from(dir).join(id);
        if dir.is_dir() {
            return Some(dir);
        }
    }
    let exe = std::env::current_exe().ok()?;
    let bin = exe.parent()?;
    [bin.join("packs"), bin.join("../share/march/packs")]
        .into_iter()
        .map(|d| d.join(id))
        .find(|d| d.is_dir())
}
