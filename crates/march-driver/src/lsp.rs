//! The type checker behind the language server: [`SemaSemantics`]
//! implements `march_lsp::Semantics` with `march_sema::check`.
//!
//! Each check gets one project's files as the editor has them (open
//! buffers included) plus the pack's `lib/` files. Modules and name prefixes
//! follow the build ([`crate::check_project`]): own files by their path
//! below `src/`, library files by the library they belong to (from loading
//! the project once per root). Game data is read once per pack from the
//! detected install; without one the checker runs in degraded mode.
//! Diagnostics are returned for the checked files only (problems reading
//! game data have no file and are dropped).

use crate::{GameSource, import_name, load_game_data, module_path};
use march_build::project::{IDS_FILE, LoadOptions, Project};
use march_diagnostics::{Diagnostic, FileId};
use march_gamepack::{GameData, GamePack};
use march_lsp::analysis::Origin;
use march_lsp::{ParsedFile, Semantics};
use march_project::ids::IdRegistry;
use march_project::naming::NameOrigin;
use march_sema::SymbolTable;
use march_sema::{CheckInput, SourceInput, Variant};
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// What the checker needs to know about a project besides its files.
#[derive(Debug, Clone, Default)]
struct ProjectInfo {
    mod_id: String,
    /// `(src folder, import name, origin)` per library.
    libraries: Vec<(PathBuf, String, NameOrigin)>,
    /// `[mods]` keys (`None` without a manifest).
    known_mods: Option<Vec<String>>,
}

/// `march_lsp::Semantics` backed by `march_sema`.
pub struct SemaSemantics {
    game: GameSource,
    projects: HashMap<PathBuf, ProjectInfo>,
    games: HashMap<String, Arc<GameData>>,
    /// The resolution table of the last check.
    last: Option<Arc<SymbolTable>>,
}

impl Default for SemaSemantics {
    fn default() -> Self {
        SemaSemantics::new(GameSource::from_env())
    }
}

impl SemaSemantics {
    pub fn new(game: GameSource) -> SemaSemantics {
        SemaSemantics {
            game,
            projects: HashMap::new(),
            games: HashMap::new(),
            last: None,
        }
    }

    fn project(&mut self, root: &Path) -> &ProjectInfo {
        self.projects.entry(root.to_owned()).or_insert_with(|| {
            let Ok((project, _)) = Project::load(
                root,
                &LoadOptions {
                    offline: true,
                    ..Default::default()
                },
            ) else {
                return ProjectInfo {
                    mod_id: "mod".into(),
                    libraries: Vec::new(),
                    known_mods: None,
                };
            };
            ProjectInfo {
                mod_id: project.manifest.r#mod.id.clone(),
                known_mods: Some(project.manifest.mods.keys().cloned().collect()),
                libraries: project
                    .libraries
                    .iter()
                    .map(|l| {
                        let src = l.root.join("src");
                        let src = dunce::canonicalize(&src).unwrap_or(src);
                        (
                            src,
                            import_name(&l.name),
                            NameOrigin::library(&l.name, &l.version),
                        )
                    })
                    .collect(),
            }
        })
    }

    fn game_data(&mut self, pack: &dyn GamePack) -> GameData {
        let game = &self.game;
        self.games
            .entry(pack.id().to_owned())
            .or_insert_with(|| Arc::new(load_game_data(pack, game).0))
            .as_ref()
            .clone()
    }
}

fn rel_module(base: &Path, path: &Path) -> Option<String> {
    let rel = path.strip_prefix(base).ok()?;
    let rel: Vec<String> = rel
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect();
    Some(module_path(&rel.join("/")))
}

fn stem(path: &Path) -> String {
    path.file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
}

impl Semantics for SemaSemantics {
    fn check(&mut self, files: &[ParsedFile<'_>], pack: Option<&dyn GamePack>) -> Vec<Diagnostic> {
        let Some(pack) = pack else {
            return Vec::new();
        };
        let root = files.iter().find_map(|f| match f.origin {
            Origin::Project(root) => Some(root.clone()),
            _ => None,
        });
        let info = match &root {
            Some(root) => self.project(root).clone(),
            None => ProjectInfo {
                mod_id: "mod".into(),
                libraries: Vec::new(),
                known_mods: None,
            },
        };
        let mut own = Vec::new();
        let mut pack_lib = Vec::new();
        for f in files {
            let input = |path: String, module: String, origin: NameOrigin| SourceInput {
                path,
                module,
                file: f.id,
                source: f.text.to_owned(),
                ast: f.ast.clone(),
                origin,
            };
            match f.origin {
                Origin::PackLib(id) => pack_lib.push(input(
                    format!("lib/{}.march", stem(f.path)),
                    format!("{id}.{}", stem(f.path)),
                    NameOrigin::Library {
                        name: (*id).to_owned(),
                        compat: "0".into(),
                    },
                )),
                Origin::Loose => {
                    own.push(input(
                        f.path.to_string_lossy().into_owned(),
                        stem(f.path),
                        NameOrigin::Own,
                    ));
                }
                Origin::Project(root) => {
                    let shown = f
                        .path
                        .strip_prefix(root)
                        .map(|p| p.to_string_lossy().replace('\\', "/"))
                        .unwrap_or_else(|_| f.path.to_string_lossy().into_owned());
                    if let Some(module) = rel_module(&root.join("src"), f.path) {
                        own.push(input(shown, module, NameOrigin::Own));
                    } else if let Some((module, origin)) =
                        info.libraries.iter().find_map(|(src, name, origin)| {
                            rel_module(src, f.path).map(|m| (format!("{name}.{m}"), origin.clone()))
                        })
                    {
                        own.push(input(shown, module, origin));
                    }
                }
            }
        }
        let ids = root
            .as_ref()
            .and_then(|r| std::fs::read_to_string(r.join(IDS_FILE)).ok())
            .and_then(|t| IdRegistry::load(&t).ok())
            .unwrap_or_default();
        let input = CheckInput {
            mod_id: info.mod_id.clone(),
            files: own,
            pack_lib,
            libraries: info
                .libraries
                .iter()
                .map(|(_, name, _)| name.clone())
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect(),
            variant: Variant {
                known_mods: info.known_mods.clone(),
                ..Variant::default()
            },
            game: self.game_data(pack),
            ids,
            // Icons are built by `march build`; here short icon names stay
            // as written (they are not errors either way).
            icons: Vec::new(),
        };
        let checked: BTreeSet<FileId> = files.iter().map(|f| f.id).collect();
        let mut out = march_sema::check(&input, pack);
        self.last = Some(Arc::new(std::mem::take(&mut out.symbols)));
        let mut diags = std::mem::take(&mut out.diagnostics);
        if let Some(root) = &root
            && !out.has_errors()
        {
            diags.extend(program_checks(&out, pack, root, &info.mod_id));
        }
        diags
            .into_iter()
            .filter(|d| checked.contains(&d.primary.span.file))
            .collect()
    }

    fn symbols(&self) -> Option<Arc<SymbolTable>> {
        self.last.clone()
    }

    fn game(&self, pack: &str) -> Option<Arc<GameData>> {
        self.games.get(pack).cloned()
    }
}

/// The build's lints (W1101–W1105; sprites are not checked here) and save
/// compatibility (W1130) against the last default build, if there is one.
fn program_checks(
    out: &march_sema::CheckOutput,
    pack: &dyn GamePack,
    root: &Path,
    mod_id: &str,
) -> Vec<Diagnostic> {
    let program = out.program(mod_id);
    let rules = pack.check_rules().cloned().unwrap_or_default();
    let ctx = march_check::LintContext {
        rules: &rules,
        pack: pack.data(),
        known_sprites: None,
    };
    let mut diags = march_check::lint(&program, &ctx);
    let record = root
        .join("target")
        .join(march_build::variant::DEFAULT_VARIANT)
        .join(march_check::build_ids_file_name(mod_id, false));
    if let Some(previous) = std::fs::read_to_string(record)
        .ok()
        .and_then(|t| march_check::SavedIds::from_json(&t).ok())
    {
        let current = march_check::SavedIds::collect(&program, &rules, pack.data());
        diags.extend(march_check::save_compat(&previous, &current, &program));
    }
    diags
}
