//! Background checking: one worker thread owns the [`Semantics`] and checks
//! snapshots of file groups (a project, a loose file, a pack's `lib/`).
//!
//! The server sends a [`Job`] per group when a burst of changes has settled
//! (or when a request needs a fresh result). The worker always checks the
//! newest job it has for each group; older queued jobs for the same group
//! are dropped. Results come back on [`Checks::results`], each with the
//! version of every file it checked, so the server knows whether a result
//! still matches a file's text.

use crate::analysis::{Origin, ParsedFile, Semantics};
use crate::pack::PackInfo;
use crossbeam_channel::{Receiver, Sender, unbounded};
use march_diagnostics::{Diagnostic, FileId};
use march_gamepack::GameData;
use march_sema::SymbolTable;
use march_syntax::ast;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

/// Stack of the worker thread: the checker recurses over deep code.
const STACK: usize = 64 * 1024 * 1024;

/// What is checked together.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum GroupKey {
    /// A project's own and library files (plus its pack's `lib/`).
    Project(PathBuf),
    /// A file outside any project (plus the default pack's `lib/`).
    Loose(FileId),
    /// A pack's `lib/` files on their own.
    Pack(&'static str),
}

/// One file of a job, owned (the worker runs while the editor changes
/// the documents).
pub(crate) struct JobFile {
    pub id: FileId,
    pub origin: Origin,
    pub path: PathBuf,
    pub text: String,
    pub ast: ast::SourceFile,
}

pub(crate) struct Job {
    pub key: GroupKey,
    /// `(file, version)` of every file, sorted by file.
    pub versions: Vec<(FileId, u64)>,
    pub files: Vec<JobFile>,
    pub pack: Option<Arc<PackInfo>>,
    /// The game install the pack was set up for.
    pub install: Option<PathBuf>,
}

/// A finished check.
pub struct CheckResult {
    pub key: GroupKey,
    /// `(file, version)` of every checked file, sorted by file.
    pub versions: Vec<(FileId, u64)>,
    pub diags: Vec<Diagnostic>,
    pub symbols: Option<Arc<SymbolTable>>,
    /// The game data the check used, by pack id.
    pub game: Option<(String, Arc<GameData>)>,
}

impl CheckResult {
    /// The version of `file` this result checked.
    pub fn version_of(&self, file: FileId) -> Option<u64> {
        self.versions
            .binary_search_by_key(&file, |(f, _)| *f)
            .ok()
            .map(|i| self.versions[i].1)
    }
}

pub(crate) struct Checks {
    semantics: Arc<Mutex<Box<dyn Semantics>>>,
    jobs: Option<Sender<Job>>,
    pub results: Receiver<CheckResult>,
    /// The newest result per group.
    pub done: HashMap<GroupKey, CheckResult>,
    /// Versions of the newest job sent per group whose result has not
    /// arrived yet.
    pub in_flight: HashMap<GroupKey, Vec<(FileId, u64)>>,
}

impl Checks {
    pub fn new(semantics: Box<dyn Semantics>) -> Checks {
        let semantics = Arc::new(Mutex::new(semantics));
        let (jobs, job_rx) = unbounded::<Job>();
        let (result_tx, results) = unbounded();
        let shared = semantics.clone();
        let spawned = std::thread::Builder::new()
            .name("march-lsp-check".into())
            .stack_size(STACK)
            .spawn(move || work(shared, job_rx, result_tx));
        Checks {
            semantics,
            jobs: spawned.is_ok().then_some(jobs),
            results,
            done: HashMap::new(),
            in_flight: HashMap::new(),
        }
    }

    /// Sends `job` unless a job with the same versions is already running
    /// or a result for them is in.
    pub fn send(&mut self, job: Job) {
        let same = |v: &Vec<(FileId, u64)>| *v == job.versions;
        if self.in_flight.get(&job.key).is_some_and(same)
            || self.done.get(&job.key).is_some_and(|r| same(&r.versions))
        {
            return;
        }
        let Some(tx) = &self.jobs else { return };
        self.in_flight.insert(job.key.clone(), job.versions.clone());
        let _ = tx.send(job);
    }

    /// Stores a result (unless a newer one for its group is in).
    pub fn store(&mut self, result: CheckResult) {
        if self
            .in_flight
            .get(&result.key)
            .is_some_and(|v| *v == result.versions)
        {
            self.in_flight.remove(&result.key);
        }
        self.done.insert(result.key.clone(), result);
    }

    /// Runs `f` on the semantic layer unless a check is using it.
    pub fn try_semantics<T>(&self, f: impl FnOnce(&dyn Semantics) -> Option<T>) -> Option<T> {
        let guard = self.semantics.try_lock().ok()?;
        f(guard.as_ref())
    }
}

fn work(
    semantics: Arc<Mutex<Box<dyn Semantics>>>,
    jobs: Receiver<Job>,
    results: Sender<CheckResult>,
) {
    while let Ok(first) = jobs.recv() {
        // Only the newest job of each group matters.
        let mut queue = vec![first];
        while let Ok(job) = jobs.try_recv() {
            match queue.iter().position(|j| j.key == job.key) {
                Some(i) => queue[i] = job,
                None => queue.push(job),
            }
        }
        for job in queue {
            let result = check(&semantics, job);
            if results.send(result).is_err() {
                return;
            }
        }
    }
}

fn check(semantics: &Mutex<Box<dyn Semantics>>, job: Job) -> CheckResult {
    let mut sema = semantics.lock().unwrap_or_else(|e| e.into_inner());
    let pack = job.pack.as_ref().map(|p| p.pack.as_ref());
    let parsed: Vec<ParsedFile> = job
        .files
        .iter()
        .map(|f| ParsedFile {
            id: f.id,
            origin: &f.origin,
            path: &f.path,
            text: &f.text,
            ast: &f.ast,
        })
        .collect();
    let run = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if let Some(p) = &job.pack {
            sema.set_game(&p.id, job.install.as_deref());
        }
        let diags = sema.check(&parsed, pack);
        let game = job
            .pack
            .as_ref()
            .and_then(|p| Some((p.id.clone(), sema.game(&p.id)?)));
        (diags, sema.symbols(), game)
    }));
    // A crashing checker leaves the files with their parse diagnostics.
    let (diags, symbols, game) = run.unwrap_or_default();
    CheckResult {
        key: job.key,
        versions: job.versions,
        diags,
        symbols,
        game,
    }
}
