//! One command's view of a project: the loaded project, its game pack, the
//! selected variant and the `[mods]` status. The CLI is a thin layer on this.

use crate::build::{BuildMode, BuildReport, build_checked};
use crate::codes;
use crate::compiler::Compiler;
use crate::error::BuildError;
use crate::install::{InstallReport, install};
use crate::mods::{ModSearch, ModStatus, check_mods, workshop_dirs_for_install};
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
    /// Warnings from loading (e.g. W0901); prepended to build diagnostics.
    pub warnings: Vec<Diagnostic>,
}

impl<'r> Session<'r> {
    pub fn open(opts: &Options, packs: &'r [PackRegistration]) -> Result<Session<'r>, BuildError> {
        let root = find_root(&opts.project_dir)?;
        let load = LoadOptions {
            cache_dir: opts.cache_dir.clone(),
        };
        let (project, mut warnings) = Project::load(&root, &load)?;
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
        let pack = (registration.load)()
            .map_err(|e| BuildError::Invalid(format!("could not load game pack `{game}`: {e}")))?;
        let variant = match resolve_variant(&project.manifest, &opts.variant, opts.debug) {
            Ok(v) => v,
            Err(d) => return Err(fail(project, d)),
        };
        let game_install = opts.game_dir.clone().or_else(|| pack.detect_install());
        let search = ModSearch {
            workshop_dirs: game_install
                .as_deref()
                .map(workshop_dirs_for_install)
                .unwrap_or_default(),
            mod_dir: pack.default_mod_dir(Os::current()),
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
    ) -> Result<InstallReport, BuildError> {
        let mod_dir = self.mod_dir(override_dir)?;
        let manifest = descriptor_manifest(&self.project.manifest, &self.variant);
        install(&report.mod_dir, &manifest, &*self.pack, &mod_dir)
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

/// Where a game pack's `data/` and `lib/` live for an installed `march`:
/// `$MARCH_PACKS_DIR/<id>`, else `<exe dir>/packs/<id>`, else
/// `<exe dir>/../share/march/packs/<id>`. `None` → use the source tree copy.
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
