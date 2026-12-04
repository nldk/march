//! Background checking: a worker thread checks the documents' texts the way
//! `march check` does and publishes [`CheckSnapshot`]s.
//!
//! Requests carry the workspace generation; the worker always checks the
//! newest request it has (older queued ones are skipped) and a result only
//! replaces the published one if it is newer. The project (manifest,
//! libraries offline, pack `lib/`) is loaded fresh for every check, so edits
//! to `mod.toml` are picked up; game data and built icon names are cached.
//! The pack gets the generated layer of the game install like `march
//! build` does (`march_build::session::generated_layer`).

use crate::CheckSnapshot;
use march_build::compiler::BuiltAssets;
use march_build::error::BuildError;
use march_build::project::{LoadOptions, Project};
use march_build::source::{Origin, SourceDb};
use march_build::variant::{DEFAULT_VARIANT, Variant, VariantSpec, resolve_variant};
use march_diagnostics::{Diagnostic, FileId, Span};
use march_driver::GameSource;
use march_gamepack::{GameData, GamePack};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};

pub(crate) type Notify = Arc<dyn Fn() + Send + Sync>;

/// Error code for a project that cannot be loaded or a checker crash.
const CHECK_FAILED: &str = "E0906";

/// Stack of the worker thread: the checker recurses over deep code.
const STACK: usize = 64 * 1024 * 1024;

#[derive(Debug, Clone)]
pub(crate) struct Options {
    pub game: GameSource,
    /// The cache with the generated pack layers (`None`: the default).
    pub cache_dir: Option<PathBuf>,
    pub variant: VariantSpec,
    pub debug: bool,
}

struct Request {
    version: u64,
    texts: Vec<(PathBuf, String)>,
    options: Options,
}

type Slot = Arc<Mutex<Option<Arc<CheckSnapshot>>>>;

pub(crate) struct Checker {
    root: PathBuf,
    pack: Arc<dyn GamePack>,
    tx: Option<mpsc::Sender<Request>>,
    slot: Slot,
    notify: Arc<Mutex<Option<Notify>>>,
    pub options: Options,
}

impl Checker {
    pub fn new(root: PathBuf, pack: Arc<dyn GamePack>) -> Checker {
        Checker {
            root,
            pack,
            tx: None,
            slot: Arc::new(Mutex::new(None)),
            notify: Arc::new(Mutex::new(None)),
            options: Options {
                game: GameSource::from_env(),
                cache_dir: None,
                variant: VariantSpec::Default,
                debug: false,
            },
        }
    }

    pub fn set_notify(&mut self, f: Notify) {
        *self.notify.lock().unwrap_or_else(|e| e.into_inner()) = Some(f);
    }

    pub fn latest(&self) -> Option<Arc<CheckSnapshot>> {
        self.slot.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn request(&mut self, version: u64, texts: Vec<(PathBuf, String)>) {
        let req = Request {
            version,
            texts,
            options: self.options.clone(),
        };
        let req = match &self.tx {
            Some(tx) => match tx.send(req) {
                Ok(()) => return,
                Err(mpsc::SendError(req)) => req,
            },
            None => req,
        };
        // (Re)start the worker.
        let (tx, rx) = mpsc::channel();
        let worker = Worker {
            root: self.root.clone(),
            pack: self.pack.clone(),
            slot: self.slot.clone(),
            notify: self.notify.clone(),
            game: None,
            layered: None,
            assets: None,
        };
        let spawned = std::thread::Builder::new()
            .name("march-edit-check".into())
            .stack_size(STACK)
            .spawn(move || worker.run(rx));
        if spawned.is_ok() && tx.send(req).is_ok() {
            self.tx = Some(tx);
        }
    }
}

struct Layered {
    game: GameSource,
    cache_dir: Option<PathBuf>,
    pack: Arc<dyn GamePack>,
    notes: Vec<String>,
}

struct Worker {
    root: PathBuf,
    pack: Arc<dyn GamePack>,
    slot: Slot,
    notify: Arc<Mutex<Option<Notify>>>,
    /// Game data for one source, with the problems reading it.
    game: Option<(GameSource, Arc<GameData>, Vec<Diagnostic>)>,
    /// The pack set up for one game source and cache, with its notes.
    layered: Option<Layered>,
    /// Built icon names for one set of icon/flag files.
    assets: Option<(Vec<PathBuf>, BuiltAssets, Vec<Diagnostic>)>,
}

impl Worker {
    fn run(mut self, rx: mpsc::Receiver<Request>) {
        while let Ok(mut req) = rx.recv() {
            // Only the newest request matters.
            while let Ok(newer) = rx.try_recv() {
                req = newer;
            }
            let version = req.version;
            let result =
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.check(&req)));
            let snapshot = result.unwrap_or_else(|panic| {
                let msg = panic
                    .downcast_ref::<String>()
                    .cloned()
                    .or_else(|| panic.downcast_ref::<&str>().map(|s| s.to_string()))
                    .unwrap_or_default();
                failed(version, format!("the checker crashed: {msg}"))
            });
            self.publish(snapshot);
        }
    }

    fn publish(&self, snapshot: CheckSnapshot) {
        {
            let mut slot = self.slot.lock().unwrap_or_else(|e| e.into_inner());
            if slot.as_ref().is_some_and(|s| s.version > snapshot.version) {
                return;
            }
            *slot = Some(Arc::new(snapshot));
        }
        let notify = self
            .notify
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        if let Some(f) = notify {
            f();
        }
    }

    fn check(&mut self, req: &Request) -> CheckSnapshot {
        let opts = LoadOptions {
            offline: true,
            ..Default::default()
        };
        let mut project = match Project::load(&self.root, &opts) {
            Ok((p, _)) => p,
            Err(BuildError::Diagnostics {
                sources,
                diagnostics,
            }) => {
                return CheckSnapshot {
                    version: req.version,
                    diagnostics: located(&sources, diagnostics),
                    output: None,
                    notes: Vec::new(),
                    game: None,
                    pack: None,
                };
            }
            Err(e) => return failed(req.version, e.to_string()),
        };
        project.sources = with_texts(&project.root, &project.sources, &req.texts);
        let (pack, notes) = self.layered(&req.options);
        project.register_pack_lib(pack.as_ref());

        let mut diags = Vec::new();
        let variant =
            match resolve_variant(&project.manifest, &req.options.variant, req.options.debug) {
                Ok(v) => v,
                Err(d) => {
                    diags.push(d);
                    Variant {
                        name: DEFAULT_VARIANT.into(),
                        mods: Vec::new(),
                        debug: req.options.debug,
                    }
                }
            };
        let game = self.game_data(pack.as_ref(), &req.options.game);
        diags.extend(self.game.as_ref().map(|g| g.2.clone()).unwrap_or_default());
        let assets = self.assets(&project);
        diags.extend(
            self.assets
                .as_ref()
                .map(|a| a.2.clone())
                .unwrap_or_default(),
        );

        let install = march_driver::install_of(pack.as_ref(), &req.options.game);
        let checked = march_driver::check_project_full_at(
            &project,
            &variant,
            pack.as_ref(),
            GameData::clone(&game),
            &assets,
            install,
        );
        diags.extend(checked.all_diagnostics());
        CheckSnapshot {
            version: req.version,
            diagnostics: located(&project.sources, diags),
            output: Some(Arc::new(checked.output)),
            notes,
            game: Some(game),
            pack: Some(pack),
        }
    }

    /// The pack with the generated layer of the game `options` name (when
    /// synced, else a note), set up once per game source and cache.
    fn layered(&mut self, options: &Options) -> (Arc<dyn GamePack>, Vec<String>) {
        let same = |l: &Layered| l.game == options.game && l.cache_dir == options.cache_dir;
        if !self.layered.as_ref().is_some_and(same) {
            let install = match &options.game {
                GameSource::Detect => self.pack.detect_install(),
                GameSource::Install(dir) => dir.clone(),
            };
            let mut notes = Vec::new();
            let layered = install.as_deref().and_then(|install| {
                march_build::session::generated_layer(
                    self.pack.as_ref(),
                    install,
                    options.cache_dir.as_deref(),
                    &mut notes,
                )
                .unwrap_or_else(|e| {
                    notes.push(e.to_string());
                    None
                })
            });
            self.layered = Some(Layered {
                game: options.game.clone(),
                cache_dir: options.cache_dir.clone(),
                pack: layered.map_or_else(|| self.pack.clone(), Arc::from),
                notes,
            });
        }
        let l = self.layered.as_ref().expect("set above");
        (l.pack.clone(), l.notes.clone())
    }

    fn game_data(&mut self, pack: &dyn GamePack, source: &GameSource) -> Arc<GameData> {
        if self.game.as_ref().is_none_or(|g| g.0 != *source) {
            let (data, diags) = march_driver::load_game_data(pack, source);
            self.game = Some((source.clone(), Arc::new(data), diags));
        }
        self.game.as_ref().map(|g| g.1.clone()).unwrap_or_default()
    }

    /// Icon names (they resolve short icon references), rebuilt when the
    /// files below `icons/` or `flags/` change.
    fn assets(&mut self, project: &Project) -> BuiltAssets {
        let mut key: Vec<PathBuf> = project
            .sources
            .files()
            .iter()
            .filter(|f| f.origin == Origin::Manifest && f.text.is_empty())
            .map(|f| f.path.clone())
            .collect();
        key.sort();
        if self.assets.as_ref().is_none_or(|a| a.0 != key) {
            let (assets, diags) =
                match march_build::assets::build_assets(project, self.pack.as_ref()) {
                    Ok(b) => (b.assets, b.diagnostics),
                    Err(e) => (
                        BuiltAssets::default(),
                        vec![Diagnostic::warning(
                            CHECK_FAILED,
                            format!("cannot read the project's images: {e}"),
                            march_build::source::manifest_span(),
                        )],
                    ),
                };
            self.assets = Some((key, assets, diags));
        }
        self.assets
            .as_ref()
            .map(|a| a.1.clone())
            .unwrap_or_default()
    }
}

/// `sources` with the own files' texts replaced by the editor's texts
/// (project-relative paths); texts of files not on disk are added.
fn with_texts(root: &Path, sources: &SourceDb, texts: &[(PathBuf, String)]) -> SourceDb {
    let mut by_path: HashMap<PathBuf, &str> = texts
        .iter()
        .map(|(p, t)| (root.join(p), t.as_str()))
        .collect();
    let mut out = SourceDb::default();
    for f in sources.files() {
        let text = match f.origin {
            Origin::Own => by_path
                .remove(&f.path)
                .map_or_else(|| f.text.clone(), str::to_owned),
            _ => f.text.clone(),
        };
        out.add(f.display.clone(), f.path.clone(), text, f.origin.clone());
    }
    let mut rest: Vec<(PathBuf, &str)> = texts
        .iter()
        .filter(|(p, _)| by_path.contains_key(&root.join(p)))
        .map(|(p, t)| (p.clone(), t.as_str()))
        .collect();
    rest.sort();
    for (rel, text) in rest {
        out.add(
            crate::slash(&rel),
            root.join(&rel),
            text.to_owned(),
            Origin::Own,
        );
    }
    out
}

/// Diagnostics with the display path of their file.
fn located(sources: &SourceDb, diags: Vec<Diagnostic>) -> Vec<(PathBuf, Diagnostic)> {
    diags
        .into_iter()
        .map(|d| {
            let path = sources
                .get(d.primary.span.file)
                .map(|f| PathBuf::from(&f.display))
                .unwrap_or_default();
            (path, d)
        })
        .collect()
}

fn failed(version: u64, message: String) -> CheckSnapshot {
    let d = Diagnostic::error(CHECK_FAILED, message, Span::new(FileId(0), 0, 0));
    CheckSnapshot {
        version,
        diagnostics: vec![(PathBuf::from(march_build::project::MANIFEST_FILE), d)],
        output: None,
        notes: Vec::new(),
        game: None,
        pack: None,
    }
}
