//! Headless document model for MARCH Studio: in-memory documents, source-preserving
//! edits, undo/redo, saving, external-change handling and background checking.
//! Interfaces pinned by docs/superpowers/plans/2026-12-01-march-studio-part1.md (Task 0).
//!
//! # Documents
//!
//! [`Workspace::open`] loads every `src/**/*.march` file of a project (the
//! folder holding `mod.toml`) as a [`Document`]; paths are relative to the
//! project root (`src/events.march`). Library files are parsed too: their
//! declarations are listed read-only. Files on disk are the truth: edits
//! stay in memory until [`Workspace::save`].
//!
//! # Edits
//!
//! Every [`EditOp`] rewrites only the text of the node it touches: the new
//! text is spliced in, the file re-parsed and just that node re-printed with
//! the formatter's rules ([`march_syntax::format_node`]); the rest of the
//! file stays byte-identical. An edit whose result would have more parse
//! errors than before is refused ([`EditError::Invalid`]), as is an edit of
//! a declaration that has a parse error ([`EditError::Broken`]).
//! [`EditOp::ReplaceText`] (code boxes) is the exception: it may leave the
//! file broken. Each edit is one undo step; [`Workspace::apply_all`] over
//! several files is one undo step in all of them.
//!
//! # Checking
//!
//! [`Workspace::request_check`] hands the current texts to a worker thread,
//! which checks them like `march check` does (same parser, checker, code
//! generation and lints, via `march_driver::check_project_full`).
//! [`Workspace::latest_check`] returns the newest finished result.

mod check;
mod disk;
mod doc;
mod find;
mod history;
mod ops;
mod schema;

use doc::Parse;
use history::History;
use march_build::variant::VariantSpec;
use march_diagnostics::{Diagnostic, FileId, Span};
use march_driver::GameSource;
use march_gamepack::GamePack;
use march_syntax::ast::{GenericDecl, SourceFile};
use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Unsaved edits older than this make [`Workspace::autosave_due`] true.
pub const AUTOSAVE_AFTER: Duration = Duration::from_secs(120);

/// The keyword a declaration goes by in a [`DeclPath`] segment and in the
/// schemas: its construct keyword, or `extend <keyword>` for a change to a
/// game object (`extend technology infantry_weapons1 { … }`, the keyword's
/// `form extend` schema).
pub fn decl_key(d: &GenericDecl) -> String {
    if d.extend {
        format!("extend {}", d.keyword.text)
    } else {
        d.keyword.text.clone()
    }
}

/// A declaration: file plus the chain of (keyword, name) from the top level
/// (the keyword as [`decl_key`] gives it).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct DeclPath {
    /// Project-relative path.
    pub file: PathBuf,
    pub segments: Vec<(String, String)>,
}

/// One edit. Values are MARCH source text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EditOp {
    SetField {
        decl: DeclPath,
        field: String,
        value: Option<String>,
    },
    SetClause {
        decl: DeclPath,
        clause: String,
        expr: Option<String>,
    },
    SetBlock {
        decl: DeclPath,
        block: String,
        body: Option<String>,
    },
    SetAttribute {
        decl: DeclPath,
        name: String,
        args: Option<String>,
    },
    AddDecl {
        file: PathBuf,
        parent: Option<DeclPath>,
        text: String,
    },
    RemoveDecl {
        decl: DeclPath,
    },
    RenameDecl {
        decl: DeclPath,
        new_name: String,
    },
    ReplaceText {
        file: PathBuf,
        start: u32,
        end: u32,
        text: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EditError {
    NotFound(DeclPath),
    Broken { file: PathBuf, message: String },
    Invalid(String),
    Io(String),
}

impl std::fmt::Display for EditError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            EditError::NotFound(p) => {
                let segs: Vec<String> =
                    p.segments.iter().map(|(k, n)| format!("{k} {n}")).collect();
                write!(
                    f,
                    "{}: no declaration `{}`",
                    p.file.display(),
                    segs.join(" > ")
                )
            }
            EditError::Broken { file, message } => write!(
                f,
                "{} has a syntax error here ({message}); fix it in the code first",
                file.display()
            ),
            EditError::Invalid(m) | EditError::Io(m) => f.write_str(m),
        }
    }
}

impl std::error::Error for EditError {}

#[derive(Debug, Clone)]
pub struct Document {
    pub path: PathBuf,
    pub text: String,
    pub dirty: bool,
    pub version: u64,
    file_id: FileId,
    parse: Arc<Parse>,
    /// The last text that parsed without errors, with its parse.
    good: Option<(String, Arc<Parse>)>,
    /// The text on disk as last loaded or saved (`None`: not on disk).
    saved: Option<String>,
    history: History,
    /// When the document last went from saved to unsaved.
    dirty_since: Option<Instant>,
    /// An external change not yet resolved: the disk text (`None`: deleted).
    conflict: Option<Option<String>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeclInfo {
    pub path: DeclPath,
    pub keyword: String,
    pub name: String,
    pub span: Span,
    pub generated_id: Option<String>,
    pub read_only: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExternalChange {
    Reloaded(PathBuf),
    Conflict(PathBuf),
}

pub struct CheckSnapshot {
    pub version: u64,
    pub diagnostics: Vec<(PathBuf, Diagnostic)>,
    pub output: Option<Arc<march_sema::CheckOutput>>,
    /// Hints for the user, as `march build` prints them (`note: …`), e.g.
    /// to run `march pack sync` for the installed game's effect list.
    pub notes: Vec<String>,
    /// The game data this check used (empty without an install): what
    /// compile-time code saw, e.g. for `march_sema::filter::GameQuery`.
    /// `None` when the project could not be loaded.
    pub game: Option<Arc<march_gamepack::GameData>>,
    /// The game pack this check used (with the install's generated layer).
    pub pack: Option<Arc<dyn GamePack>>,
}

/// A library file: parsed for the listing, never edited.
struct LibFile {
    path: PathBuf,
    text: String,
    parse: Parse,
}

pub struct Workspace {
    root: PathBuf,
    /// `root` canonicalised (file events report canonical paths).
    canon_root: PathBuf,
    pack: Arc<dyn GamePack>,
    /// Sorted by path.
    docs: Vec<Document>,
    libs: Vec<LibFile>,
    schemas: HashMap<String, schema::Schema>,
    next_file: u32,
    /// The last group id given to a gesture over several files.
    last_group: u64,
    /// Bumped on every text change; documents carry the value of their
    /// last change, snapshots the value they checked.
    generation: u64,
    watch: Option<disk::Watch>,
    /// Changes found outside `poll_external` (e.g. while saving).
    queued: Vec<ExternalChange>,
    checker: check::Checker,
}

impl Workspace {
    pub fn open(root: &Path, pack: Arc<dyn GamePack>) -> Result<Workspace, EditError> {
        if !root.join(march_build::project::MANIFEST_FILE).is_file() {
            return Err(EditError::Invalid(format!(
                "{} is not a MARCH project (no mod.toml)",
                root.display()
            )));
        }
        let mut ws = Workspace {
            root: root.to_owned(),
            canon_root: root.canonicalize().unwrap_or_else(|_| root.to_owned()),
            schemas: schema::load(pack.as_ref()),
            checker: check::Checker::new(root.to_owned(), pack.clone()),
            pack,
            docs: Vec::new(),
            libs: Vec::new(),
            next_file: 0,
            last_group: 0,
            generation: 0,
            watch: None,
            queued: Vec::new(),
        };
        for rel in disk::march_files(root) {
            let text = disk::read(&root.join(&rel))
                .map_err(|e| EditError::Io(format!("{}: {e}", rel.display())))?
                .unwrap_or_default();
            ws.insert_doc(rel, text.clone(), Some(text));
        }
        ws.libs = load_libraries(root, &mut ws.next_file);
        ws.watch = disk::Watch::start(root);
        Ok(ws)
    }
    pub fn root(&self) -> &Path {
        &self.root
    }
    pub fn pack(&self) -> &Arc<dyn GamePack> {
        &self.pack
    }
    pub fn documents(&self) -> impl Iterator<Item = &Document> {
        self.docs.iter()
    }
    pub fn document(&self, file: &Path) -> Option<&Document> {
        let file = self.rel(file);
        self.docs.iter().find(|d| d.path == file)
    }

    /// Every declaration of the project's files (sorted by file, then in
    /// source order) and of its libraries (read-only). A file with syntax
    /// errors is listed from its last good parse; declarations that are
    /// broken now are read-only.
    pub fn decls(&self) -> Vec<DeclInfo> {
        let ids = self.generated_ids();
        let mut out = Vec::new();
        for d in &self.docs {
            self.list_doc(d, &ids, &mut out);
        }
        for lib in &self.libs {
            for f in find::walk(&lib.text, &lib.parse.ast, &self.schemas) {
                out.push(DeclInfo {
                    path: DeclPath {
                        file: lib.path.clone(),
                        segments: f.segments.clone(),
                    },
                    keyword: f.keyword.clone(),
                    name: f.name.clone(),
                    span: f.span,
                    generated_id: None,
                    read_only: true,
                });
            }
        }
        out
    }

    /// The generic declaration at `path` in the current parse (fields,
    /// clauses and blocks are read from its AST; slice
    /// [`Document::text`] with its spans for the source text).
    pub fn decl(&self, path: &DeclPath) -> Option<&GenericDecl> {
        let d = self.document(&path.file)?;
        let list = find::walk(&d.text, &d.parse.ast, &self.schemas);
        find::resolve(&list, &path.segments)?.generic()
    }

    /// The current parse of a document (recovered from errors, if any).
    pub fn ast(&self, file: &Path) -> Option<&SourceFile> {
        self.document(file).map(|d| &d.parse.ast)
    }

    pub fn apply(&mut self, op: EditOp) -> Result<(), EditError> {
        let file = self.rel(op_file(&op));
        if self.libs.iter().any(|l| l.path == file) {
            return Err(EditError::Invalid(format!(
                "{} belongs to a library and is read-only",
                file.display()
            )));
        }
        let mut created = false;
        if self.doc_index(&file).is_none() {
            match &op {
                EditOp::AddDecl { parent: None, .. } => {
                    check_new_path(&file)?;
                    self.insert_doc(file.clone(), String::new(), None);
                    created = true;
                }
                EditOp::ReplaceText { .. } | EditOp::AddDecl { .. } => {
                    return Err(EditError::Invalid(format!(
                        "{} is not open",
                        file.display()
                    )));
                }
                _ => return Err(EditError::NotFound(op_decl(&op).clone())),
            }
        }
        let idx = self.doc_index(&file).expect("document exists");
        let refs = match &op {
            EditOp::RenameDecl { decl, .. } => self.reference_spans(idx, decl),
            _ => None,
        };
        let doc = &self.docs[idx];
        let cx = ops::Ctx {
            file: &file,
            text: &doc.text,
            parse: &doc.parse,
            schemas: &self.schemas,
        };
        match ops::apply(&cx, &op, refs) {
            Ok(new) => {
                if new != self.docs[idx].text {
                    let typing = matches!(op, EditOp::ReplaceText { .. });
                    self.commit(idx, new, typing);
                }
                Ok(())
            }
            Err(e) => {
                if created {
                    self.docs.remove(idx);
                }
                Err(e)
            }
        }
    }

    /// Applies `ops` in order, each to the text the ones before it left, as
    /// one gesture: one undo step (never merged with typing). When it
    /// changes several files, undoing or redoing it in any of them does it
    /// in all of them (except a file edited since, whose later edits stay).
    /// All or nothing: when one op fails, no document changes.
    /// `AddDecl` without a parent may create a new file; `RenameDecl` is
    /// not supported here (use [`Workspace::apply`]).
    pub fn apply_all(&mut self, ops: Vec<EditOp>) -> Result<(), EditError> {
        // (file, text, created)
        let mut scratch: Vec<(PathBuf, String, bool)> = Vec::new();
        for op in &ops {
            if matches!(op, EditOp::RenameDecl { .. }) {
                return Err(EditError::Invalid(
                    "a rename cannot be part of a grouped edit".into(),
                ));
            }
            let file = self.rel(op_file(op));
            if self.libs.iter().any(|l| l.path == file) {
                return Err(EditError::Invalid(format!(
                    "{} belongs to a library and is read-only",
                    file.display()
                )));
            }
            let slot = match scratch.iter().position(|s| s.0 == file) {
                Some(i) => i,
                None => {
                    let (text, created) = match self.doc_index(&file) {
                        Some(i) => (self.docs[i].text.clone(), false),
                        None => match op {
                            EditOp::AddDecl { parent: None, .. } => {
                                check_new_path(&file)?;
                                (String::new(), true)
                            }
                            EditOp::ReplaceText { .. } | EditOp::AddDecl { .. } => {
                                return Err(EditError::Invalid(format!(
                                    "{} is not open",
                                    file.display()
                                )));
                            }
                            _ => return Err(EditError::NotFound(op_decl(op).clone())),
                        },
                    };
                    scratch.push((file.clone(), text, created));
                    scratch.len() - 1
                }
            };
            let text = &scratch[slot].1;
            let parse = Parse::new(FileId(0), text);
            let cx = ops::Ctx {
                file: &file,
                text,
                parse: &parse,
                schemas: &self.schemas,
            };
            let new = ops::apply(&cx, op, None)?;
            scratch[slot].1 = new;
        }
        let changed = scratch
            .iter()
            .filter(|(file, text, _)| {
                self.doc_index(file)
                    .is_none_or(|i| self.docs[i].text != *text)
            })
            .count();
        let group = (changed > 1).then(|| {
            self.last_group += 1;
            self.last_group
        });
        for (file, text, created) in scratch {
            if created {
                self.insert_doc(file.clone(), String::new(), None);
            }
            let idx = self.doc_index(&file).expect("document exists");
            if text != self.docs[idx].text {
                self.commit_in(idx, text, false, group);
            }
        }
        Ok(())
    }

    /// Undoes the last edit of `file`; a gesture over several files is
    /// undone in all of them.
    pub fn undo(&mut self, file: &Path) -> bool {
        self.step_group(file, true)
    }
    /// Redoes the last undone edit of `file`; a gesture over several files
    /// is redone in all of them.
    pub fn redo(&mut self, file: &Path) -> bool {
        self.step_group(file, false)
    }

    /// [`Workspace::step`], and the same for every other file whose next
    /// step belongs to the same gesture.
    fn step_group(&mut self, file: &Path, undo: bool) -> bool {
        let group = self.document(file).and_then(|d| {
            if undo {
                d.history.undo_group()
            } else {
                d.history.redo_group()
            }
        });
        let done = self.step(file, undo);
        if let (true, Some(g)) = (done, group) {
            let others: Vec<PathBuf> = self
                .docs
                .iter()
                .filter(|d| {
                    let next = if undo {
                        d.history.undo_group()
                    } else {
                        d.history.redo_group()
                    };
                    next == Some(g)
                })
                .map(|d| d.path.clone())
                .collect();
            for f in others {
                self.step(&f, undo);
            }
        }
        done
    }

    /// Whether [`Workspace::undo`] would do something for `file`.
    pub fn can_undo(&self, file: &Path) -> bool {
        self.document(file).is_some_and(|d| d.history.can_undo())
    }

    /// Whether [`Workspace::redo`] would do something for `file`.
    pub fn can_redo(&self, file: &Path) -> bool {
        self.document(file).is_some_and(|d| d.history.can_redo())
    }

    /// Writes the document to disk (atomically: temp file + rename). Refused
    /// while an external change is unresolved, and when the file changed on
    /// disk since it was loaded (that change is then reported as a
    /// [`ExternalChange::Conflict`] by the next `poll_external`).
    pub fn save(&mut self, file: &Path) -> Result<(), EditError> {
        let file = self.rel(file);
        let idx = self
            .doc_index(&file)
            .ok_or_else(|| EditError::Invalid(format!("{} is not open", file.display())))?;
        let changed_on_disk = || {
            EditError::Invalid(format!(
                "{} changed on disk; keep your changes or load the file first",
                file.display()
            ))
        };
        if self.docs[idx].conflict.is_some() {
            return Err(changed_on_disk());
        }
        let abs = self.root.join(&file);
        let disk =
            disk::read(&abs).map_err(|e| EditError::Io(format!("{}: {e}", file.display())))?;
        let doc = &mut self.docs[idx];
        if disk != doc.saved {
            if disk.as_deref() == Some(doc.text.as_str()) {
                doc.saved = disk;
                doc.refresh_dirty();
                return Ok(());
            }
            doc.conflict = Some(disk);
            self.queued.push(ExternalChange::Conflict(file.clone()));
            return Err(changed_on_disk());
        }
        if !doc.dirty {
            return Ok(());
        }
        disk::write_atomic(&abs, &doc.text)
            .map_err(|e| EditError::Io(format!("cannot save {}: {e}", file.display())))?;
        doc.saved = Some(doc.text.clone());
        doc.refresh_dirty();
        Ok(())
    }

    /// Saves every unsaved document, except those with an unresolved
    /// external change. Returns the first error after trying all.
    pub fn save_all(&mut self) -> Result<(), EditError> {
        let files: Vec<PathBuf> = self
            .docs
            .iter()
            .filter(|d| d.dirty && d.conflict.is_none())
            .map(|d| d.path.clone())
            .collect();
        let mut first = None;
        for f in files {
            if let Err(e) = self.save(&f) {
                first.get_or_insert(e);
            }
        }
        first.map_or(Ok(()), Err)
    }

    /// External changes the file watcher saw since the last call (plus
    /// conflicts found while saving). A changed file without unsaved edits
    /// is reloaded (its undo history is cleared); with unsaved edits it is
    /// reported as a conflict and left alone until
    /// [`Workspace::resolve_conflict`]. The Studio's own writes are
    /// recognised by content and ignored.
    pub fn poll_external(&mut self) -> Vec<ExternalChange> {
        let changed = self.watch.as_mut().map(disk::Watch::drain);
        let mut paths: Vec<PathBuf> = changed
            .unwrap_or_default()
            .into_iter()
            .filter_map(|p| self.watched_rel(&p))
            .collect();
        paths.sort();
        paths.dedup();
        let mut out = std::mem::take(&mut self.queued);
        for p in paths {
            out.extend(self.sync_with_disk(&p));
        }
        out
    }

    /// Compares every document (and every `.march` file below `src/`) with
    /// the disk, like [`Workspace::poll_external`] does for watched changes.
    /// For when the watcher may have missed something (window focus
    /// regained, watcher unavailable).
    pub fn rescan(&mut self) -> Vec<ExternalChange> {
        let mut paths: Vec<PathBuf> = self.docs.iter().map(|d| d.path.clone()).collect();
        paths.extend(disk::march_files(&self.root));
        paths.sort();
        paths.dedup();
        let mut out = std::mem::take(&mut self.queued);
        for p in paths {
            out.extend(self.sync_with_disk(&p));
        }
        out
    }

    /// The disk text of a file with an unresolved conflict (`Some(None)`:
    /// deleted on disk), for showing a diff.
    pub fn conflict_text(&self, file: &Path) -> Option<Option<&str>> {
        let d = self.document(file)?;
        d.conflict.as_ref().map(|c| c.as_deref())
    }

    pub fn resolve_conflict(&mut self, file: &Path, keep_mine: bool) -> Result<(), EditError> {
        let file = self.rel(file);
        let idx = self
            .doc_index(&file)
            .ok_or_else(|| EditError::Invalid(format!("{} is not open", file.display())))?;
        let Some(disk) = self.docs[idx].conflict.take() else {
            return Err(EditError::Invalid(format!(
                "{} has no conflicting change",
                file.display()
            )));
        };
        if keep_mine {
            let doc = &mut self.docs[idx];
            doc.saved = disk;
            doc.refresh_dirty();
        } else {
            self.load_from_disk(idx, disk);
        }
        Ok(())
    }

    pub fn autosave_due(&self, now: Instant) -> bool {
        self.docs
            .iter()
            .filter(|d| d.dirty && d.conflict.is_none())
            .filter_map(|d| d.dirty_since)
            .any(|t| now.saturating_duration_since(t) >= AUTOSAVE_AFTER)
    }

    /// Starts checking the current texts on the worker thread (returns at
    /// once). Requests made while a check runs are merged: only the newest
    /// is checked next.
    pub fn request_check(&mut self) {
        let texts = self
            .docs
            .iter()
            .map(|d| (d.path.clone(), d.text.clone()))
            .collect();
        self.checker.request(self.generation, texts);
    }
    /// `[mod] requires_dlc` of the project's `mod.toml` as it is on disk
    /// (empty when it can't be read).
    pub fn required_dlc(&self) -> Vec<String> {
        std::fs::read_to_string(self.root.join(march_build::project::MANIFEST_FILE))
            .ok()
            .and_then(|t| march_project::Manifest::parse(&t).ok())
            .map(|m| m.r#mod.requires_dlc)
            .unwrap_or_default()
    }

    /// Adds `dlcs` to `[mod] requires_dlc` in the project's `mod.toml` (a
    /// minimal text edit, written atomically; `mod.toml` is not a document,
    /// so this is not an undo step) and checks again. `Ok(false)`: all
    /// were listed already.
    pub fn require_dlc(&mut self, dlcs: &[String]) -> Result<bool, EditError> {
        let path = self.root.join(march_build::project::MANIFEST_FILE);
        let text = std::fs::read_to_string(&path)
            .map_err(|e| EditError::Io(format!("{}: {e}", path.display())))?;
        let new = march_project::manifest::with_required_dlc(&text, dlcs)
            .map_err(|e| EditError::Invalid(format!("mod.toml: {e}")))?;
        if new == text {
            return Ok(false);
        }
        disk::write_atomic(&path, &new)
            .map_err(|e| EditError::Io(format!("{}: {e}", path.display())))?;
        self.config_changed();
        Ok(true)
    }

    /// Something the check reads besides the documents changed (e.g.
    /// `mod.toml` was written): the current check result goes stale and a
    /// new check starts at once.
    pub fn config_changed(&mut self) {
        self.generation += 1;
        self.request_check();
    }
    pub fn latest_check(&self) -> Option<Arc<CheckSnapshot>> {
        self.checker.latest()
    }

    /// The newest check result is for the current texts.
    pub fn check_is_current(&self) -> bool {
        self.latest_check()
            .is_some_and(|s| s.version == self.generation)
    }

    /// Called from the worker thread when a new check result is available
    /// (e.g. to request a repaint).
    pub fn set_check_notify(&mut self, notify: Arc<dyn Fn() + Send + Sync>) {
        self.checker.set_notify(notify);
    }

    /// Where game data for checking comes from (default:
    /// `GameSource::from_env()`, i.e. `MARCH_GAME_DIR` or the detected install).
    pub fn set_game_source(&mut self, game: GameSource) {
        self.checker.options.game = game;
    }

    /// The cache folder with the packs' generated layers (`march pack
    /// sync`); default: `MARCH_CACHE_DIR`, else the user cache folder.
    pub fn set_pack_cache(&mut self, cache_dir: Option<PathBuf>) {
        self.checker.options.cache_dir = cache_dir;
    }

    /// The build variant to check (default: the default variant, no debug).
    pub fn set_variant(&mut self, variant: VariantSpec, debug: bool) {
        self.checker.options.variant = variant;
        self.checker.options.debug = debug;
    }

    // --- internals -----------------------------------------------------------

    /// Project-relative form of `path` (absolute paths below the root are
    /// made relative).
    fn rel(&self, path: &Path) -> PathBuf {
        let p = path
            .strip_prefix(&self.root)
            .or_else(|_| path.strip_prefix(&self.canon_root))
            .unwrap_or(path);
        p.components()
            .filter(|c| !matches!(c, Component::CurDir))
            .collect()
    }

    /// A watched path (absolute) as a project-relative `.march` path below `src/`.
    fn watched_rel(&self, abs: &Path) -> Option<PathBuf> {
        let rel = self.rel(abs);
        let ok = rel.is_relative()
            && rel.starts_with("src")
            && rel.extension().is_some_and(|e| e == "march");
        ok.then_some(rel)
    }

    fn doc_index(&self, file: &Path) -> Option<usize> {
        self.docs.iter().position(|d| d.path == file)
    }

    fn insert_doc(&mut self, path: PathBuf, text: String, saved: Option<String>) {
        let id = FileId(self.next_file);
        self.next_file += 1;
        self.generation += 1;
        let doc = Document::new(path, text, id, saved, self.generation);
        let at = self.docs.partition_point(|d| d.path < doc.path);
        self.docs.insert(at, doc);
    }

    fn commit(&mut self, idx: usize, new: String, typing: bool) {
        self.commit_in(idx, new, typing, None);
    }

    /// [`Workspace::commit`] as part of gesture `group` (several files).
    fn commit_in(&mut self, idx: usize, new: String, typing: bool, group: Option<u64>) {
        let doc = &mut self.docs[idx];
        let change = history::Change::diff(&doc.text, &new);
        doc.history.record(change, typing, group);
        self.generation += 1;
        doc.set_text(new, self.generation);
    }

    fn step(&mut self, file: &Path, undo: bool) -> bool {
        let file = self.rel(file);
        let Some(idx) = self.doc_index(&file) else {
            return false;
        };
        let doc = &mut self.docs[idx];
        let change = if undo {
            doc.history.undo()
        } else {
            doc.history.redo()
        };
        let Some(change) = change else {
            return false;
        };
        let end = change.start + change.old.len();
        let fits = end <= doc.text.len()
            && doc.text.is_char_boundary(change.start)
            && doc.text.is_char_boundary(end)
            && doc.text[change.start..end] == change.old;
        if !fits {
            doc.history.clear();
            return false;
        }
        let text = change.apply(&doc.text);
        self.generation += 1;
        doc.set_text(text, self.generation);
        true
    }

    /// Reloads document `idx` with `disk` (removes it when deleted on disk).
    fn load_from_disk(&mut self, idx: usize, disk: Option<String>) {
        match disk {
            None => {
                self.docs.remove(idx);
                self.generation += 1;
            }
            Some(text) => {
                self.generation += 1;
                let doc = &mut self.docs[idx];
                doc.saved = Some(text.clone());
                doc.history.clear();
                doc.conflict = None;
                doc.set_text(text, self.generation);
            }
        }
    }

    /// Brings `rel` in line with the disk; see `poll_external`.
    fn sync_with_disk(&mut self, rel: &Path) -> Option<ExternalChange> {
        let disk = disk::read(&self.root.join(rel)).ok()?;
        let Some(idx) = self.doc_index(rel) else {
            let text = disk?;
            self.insert_doc(rel.to_owned(), text.clone(), Some(text));
            return Some(ExternalChange::Reloaded(rel.to_owned()));
        };
        let doc = &mut self.docs[idx];
        if disk == doc.saved || doc.conflict.as_ref() == Some(&disk) {
            return None;
        }
        if disk.as_deref() == Some(doc.text.as_str()) {
            // The disk now holds exactly the edited text.
            doc.saved = disk;
            doc.conflict = None;
            doc.refresh_dirty();
            return None;
        }
        if doc.dirty {
            doc.conflict = Some(disk);
            return Some(ExternalChange::Conflict(rel.to_owned()));
        }
        self.load_from_disk(idx, disk);
        Some(ExternalChange::Reloaded(rel.to_owned()))
    }

    fn list_doc(&self, d: &Document, ids: &GeneratedIds, out: &mut Vec<DeclInfo>) {
        let info = |f: &find::Found, broken: bool| DeclInfo {
            path: DeclPath {
                file: d.path.clone(),
                segments: f.segments.clone(),
            },
            keyword: f.keyword.clone(),
            name: f.name.clone(),
            span: Span::new(d.file_id, f.span.start, f.span.end),
            generated_id: ids.lookup(d, f),
            read_only: f.generated || broken,
        };
        let current = find::walk(&d.text, &d.parse.ast, &self.schemas);
        let broken_now = |f: &find::Found| d.parse.error_in(f.span.start, f.span.end).is_some();
        match &d.good {
            Some((good_text, good)) if d.parse.has_errors() => {
                let listed = find::walk(good_text, &good.ast, &self.schemas);
                for g in &listed {
                    match find::resolve(&current, &g.segments) {
                        Some(c) if !broken_now(c) => out.push(info(c, false)),
                        _ => out.push(info(g, true)),
                    }
                }
                for c in &current {
                    if find::resolve(&listed, &c.segments).is_none() {
                        out.push(info(c, broken_now(c)));
                    }
                }
            }
            _ => {
                for c in &current {
                    out.push(info(c, broken_now(c)));
                }
            }
        }
    }

    /// Generated IDs from the newest check result.
    fn generated_ids(&self) -> GeneratedIds {
        GeneratedIds {
            snapshot: self.latest_check(),
        }
    }

    /// Spans of the references to the declaration being renamed, from the
    /// newest check when it checked this document's current text.
    fn reference_spans(&self, idx: usize, decl: &DeclPath) -> Option<Vec<(u32, u32)>> {
        let doc = &self.docs[idx];
        let snap = self.latest_check()?;
        if doc.version > snap.version {
            return None;
        }
        let output = snap.output.as_ref()?;
        let check_file = check_file_id(output, &doc.path)?;
        let list = find::walk(&doc.text, &doc.parse.ast, &self.schemas);
        let name = find::resolve(&list, &decl.segments)?.name_span?;
        let target = Span::new(check_file, name.start, name.end);
        Some(
            output
                .symbols
                .refs
                .iter()
                .filter(|(s, t)| {
                    s.file == check_file
                        && *s != target
                        && matches!(t, march_sema::symbols::Target::Def(d) if *d == target)
                })
                .map(|(s, _)| (s.start, s.end))
                .collect(),
        )
    }
}

/// The check's file id of a project-relative path.
fn check_file_id(output: &march_sema::CheckOutput, rel: &Path) -> Option<FileId> {
    let shown = slash(rel);
    output
        .files
        .iter()
        .find(|(_, p)| **p == shown)
        .map(|(id, _)| *id)
}

fn slash(p: &Path) -> String {
    p.components()
        .map(|c| c.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}

struct GeneratedIds {
    snapshot: Option<Arc<CheckSnapshot>>,
}

impl GeneratedIds {
    fn lookup(&self, d: &Document, f: &find::Found) -> Option<String> {
        let output = self.snapshot.as_ref()?.output.as_ref()?;
        let file = check_file_id(output, &d.path)?;
        let fresh = d.version <= self.snapshot.as_ref()?.version;
        let def = match f.name_span {
            Some(s) if fresh => output.symbols.def(Span::new(file, s.start, s.end)),
            _ => None,
        };
        let def = def.or_else(|| {
            output.symbols.defs.iter().find(|x| {
                x.span.file == file
                    && x.name == f.name
                    && matches!(&x.kind, march_sema::symbols::DefKind::Declaration(k) if *k == f.keyword.trim_start_matches("extend "))
            })
        })?;
        def.generated_ids.first().cloned()
    }
}

fn op_file(op: &EditOp) -> &Path {
    match op {
        EditOp::AddDecl { file, .. } | EditOp::ReplaceText { file, .. } => file,
        _ => &op_decl(op).file,
    }
}

fn op_decl(op: &EditOp) -> &DeclPath {
    match op {
        EditOp::SetField { decl, .. }
        | EditOp::SetClause { decl, .. }
        | EditOp::SetBlock { decl, .. }
        | EditOp::SetAttribute { decl, .. }
        | EditOp::RemoveDecl { decl }
        | EditOp::RenameDecl { decl, .. } => decl,
        EditOp::AddDecl { parent, .. } => parent.as_ref().expect("checked by caller"),
        EditOp::ReplaceText { .. } => unreachable!("no declaration"),
    }
}

/// A new file must be a `.march` file below `src/`.
fn check_new_path(file: &Path) -> Result<(), EditError> {
    let plain = file.components().all(|c| matches!(c, Component::Normal(_)));
    if plain && file.starts_with("src") && file.extension().is_some_and(|e| e == "march") {
        Ok(())
    } else {
        Err(EditError::Invalid(format!(
            "{}: new files must be `.march` files below src/",
            file.display()
        )))
    }
}

/// Library `.march` files (offline: only what is already available).
fn load_libraries(root: &Path, next_file: &mut u32) -> Vec<LibFile> {
    let opts = march_build::project::LoadOptions {
        offline: true,
        ..Default::default()
    };
    let Ok((project, _)) = march_build::project::Project::load(root, &opts) else {
        return Vec::new();
    };
    project
        .sources
        .march_files()
        .filter(|f| matches!(f.origin, march_build::source::Origin::Library { .. }))
        .map(|f| {
            let id = FileId(*next_file);
            *next_file += 1;
            LibFile {
                path: PathBuf::from(&f.display),
                text: f.text.clone(),
                parse: Parse::new(id, &f.text),
            }
        })
        .collect()
}
