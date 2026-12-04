//! The type checker behind the language server: [`SemaSemantics`]
//! implements `march_lsp::Semantics` with `march_sema::check`.
//!
//! Each check gets one project's files as the editor has them (open
//! buffers included) plus the pack's `lib/` files. Modules and name prefixes
//! follow the build ([`crate::check_project`]): own files by their path
//! below `src/`, library files by the library they belong to (from loading
//! the project once per root). Game data is read once per pack and install
//! from the install the server set the pack up for (`Semantics::set_game`,
//! like `march build`); without one the checker runs in degraded mode.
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
    /// Where game data comes from until the server names the install a
    /// pack was set up for ([`Semantics::set_game`]).
    game: GameSource,
    /// The install per pack, from [`Semantics::set_game`].
    installs: HashMap<String, GameSource>,
    /// Game data per pack, with the source it was read from.
    games: HashMap<String, (GameSource, Arc<GameData>)>,
    projects: HashMap<PathBuf, ProjectInfo>,
    /// The resolution table of the last check.
    last: Option<Arc<SymbolTable>>,
    /// The game data of the last check per pack, with the program's
    /// numbered objects (new states) when it has any.
    checked_games: HashMap<String, Arc<GameData>>,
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
            installs: HashMap::new(),
            games: HashMap::new(),
            last: None,
            checked_games: HashMap::new(),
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

    /// Game data for `pack`, read once per install.
    fn game_data(&mut self, pack: &dyn GamePack) -> GameData {
        let source = self.installs.get(pack.id()).unwrap_or(&self.game).clone();
        match self.games.get(pack.id()) {
            Some((s, data)) if *s == source => data.as_ref().clone(),
            _ => {
                let data = load_game_data(pack, &source).0;
                self.games
                    .insert(pack.id().to_owned(), (source, Arc::new(data.clone())));
                data
            }
        }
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
    fn set_game(&mut self, pack: &str, install: Option<&Path>) {
        self.installs.insert(
            pack.to_owned(),
            GameSource::Install(install.map(Path::to_owned)),
        );
    }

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
        if let Some(game) = out.game.take() {
            // The game data after the program's declarations (a mod's
            // state layout), numbered objects included.
            self.checked_games.insert(pack.id().to_owned(), game);
        } else if out.numbered.is_empty() {
            self.checked_games.remove(pack.id());
        } else {
            let game = march_sema::with_numbered(&input.game, &out.numbered);
            self.checked_games
                .insert(pack.id().to_owned(), Arc::new(game));
        }
        let mut diags = std::mem::take(&mut out.diagnostics);
        if let Some(root) = &root
            && !out.has_errors()
        {
            let out_dir = root
                .join("target")
                .join(march_build::variant::DEFAULT_VARIANT);
            diags.extend(crate::program_checks(
                &out,
                pack,
                &out_dir,
                &info.mod_id,
                false,
            ));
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
        if let Some(game) = self.checked_games.get(pack) {
            return Some(game.clone());
        }
        self.games.get(pack).map(|(_, data)| data.clone())
    }
}
