//! Everything the server knows, answered in byte offsets: open documents,
//! project files, their syntax trees, and the semantic layer behind
//! [`Semantics`]. The LSP protocol lives in `server.rs`.

use crate::position::LineMap;
use march_diagnostics::{Diagnostic, FileId, Span};
use march_gamepack::GamePack;
use march_syntax::ast;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// One parsed file handed to [`Semantics::check`].
pub struct ParsedFile<'a> {
    pub id: FileId,
    pub path: &'a Path,
    pub text: &'a str,
    pub ast: &'a ast::SourceFile,
}

/// The seam for the type checker (`march_sema`). The server works without
/// it ([`SyntaxOnly`]); a checker adds semantic diagnostics, precise
/// definitions, scope-aware completion and type hovers.
pub trait Semantics: Send {
    /// Runs after edits (debounced) over every live file of a project.
    /// Returned diagnostics carry the `FileId`s they point into.
    fn check(&mut self, files: &[ParsedFile<'_>], pack: Option<&dyn GamePack>) -> Vec<Diagnostic>;

    /// Where the name at `offset` is defined, when resolved precisely.
    fn definition(&self, _file: FileId, _offset: u32) -> Option<Span> {
        None
    }

    /// Scope type at `offset` (e.g. `Country`); completion then offers only
    /// effects, triggers and properties valid in that scope.
    fn scope_at(&self, _file: FileId, _offset: u32) -> Option<String> {
        None
    }

    /// Markdown for the expression at `offset` (its type), if known.
    fn hover(&self, _file: FileId, _offset: u32) -> Option<String> {
        None
    }
}

/// No semantic analysis: parse diagnostics and syntactic features only.
pub struct SyntaxOnly;

impl Semantics for SyntaxOnly {
    fn check(&mut self, _: &[ParsedFile<'_>], _: Option<&dyn GamePack>) -> Vec<Diagnostic> {
        Vec::new()
    }
}

pub struct Document {
    pub path: PathBuf,
    pub text: String,
    pub lines: LineMap,
    pub ast: ast::SourceFile,
    pub parse_diags: Vec<Diagnostic>,
    /// Open in the editor (its text may differ from the disk).
    pub open: bool,
    /// Still part of the analysis (a closed file outside any project is not).
    pub live: bool,
}

impl Document {
    fn new(id: FileId, path: PathBuf, text: String) -> Document {
        let (ast, parse_diags) = march_syntax::parse(id, &text);
        Document {
            path,
            lines: LineMap::new(&text),
            text,
            ast,
            parse_diags,
            open: false,
            live: true,
        }
    }
}

pub struct Analysis {
    files: Vec<Document>,
    by_path: HashMap<PathBuf, FileId>,
    semantics: Box<dyn Semantics>,
    /// Cached result of the last [`Semantics::check`]; `None` = stale.
    semantic_diags: Option<Vec<Diagnostic>>,
}

/// The key a path is stored under: canonical when it exists (or its folder does).
pub fn normalize(path: &Path) -> PathBuf {
    if let Ok(p) = path.canonicalize() {
        return p;
    }
    match (path.parent(), path.file_name()) {
        (Some(dir), Some(name)) => dir
            .canonicalize()
            .map(|d| d.join(name))
            .unwrap_or_else(|_| path.to_owned()),
        _ => path.to_owned(),
    }
}

impl Analysis {
    pub fn new(semantics: Box<dyn Semantics>) -> Analysis {
        Analysis {
            files: Vec::new(),
            by_path: HashMap::new(),
            semantics,
            semantic_diags: None,
        }
    }

    pub fn file_of(&self, path: &Path) -> Option<FileId> {
        let id = *self.by_path.get(&normalize(path))?;
        self.doc(id).live.then_some(id)
    }

    pub fn doc(&self, id: FileId) -> &Document {
        &self.files[id.0 as usize]
    }

    /// Adds or replaces the text of `path`; returns its id.
    pub fn set_text(&mut self, path: &Path, text: String) -> FileId {
        let path = normalize(path);
        self.semantic_diags = None;
        match self.by_path.get(&path) {
            Some(&id) => {
                let open = self.files[id.0 as usize].open;
                let mut doc = Document::new(id, path, text);
                doc.open = open;
                self.files[id.0 as usize] = doc;
                id
            }
            None => {
                let id = FileId(self.files.len() as u32);
                self.files.push(Document::new(id, path.clone(), text));
                self.by_path.insert(path, id);
                id
            }
        }
    }

    pub fn open(&mut self, path: &Path, text: String) -> FileId {
        let id = self.set_text(path, text);
        self.files[id.0 as usize].open = true;
        id
    }

    pub fn change(&mut self, path: &Path, text: String) -> FileId {
        self.open(path, text)
    }

    /// Returns the file id if it was open.
    pub fn close(&mut self, path: &Path) -> Option<FileId> {
        let id = *self.by_path.get(&normalize(path))?;
        self.semantic_diags = None;
        let doc = &mut self.files[id.0 as usize];
        doc.open = false;
        doc.live = false;
        Some(id)
    }

    /// Live files.
    pub fn files(&self) -> impl Iterator<Item = (FileId, &Document)> {
        self.files
            .iter()
            .enumerate()
            .filter(|(_, d)| d.live)
            .map(|(i, d)| (FileId(i as u32), d))
    }

    /// Parse diagnostics plus the semantic layer's diagnostics for `id`.
    pub fn diagnostics(&mut self, id: FileId) -> Vec<Diagnostic> {
        if self.semantic_diags.is_none() {
            let parsed: Vec<ParsedFile> = self
                .files
                .iter()
                .enumerate()
                .filter(|(_, d)| d.live)
                .map(|(i, d)| ParsedFile {
                    id: FileId(i as u32),
                    path: &d.path,
                    text: &d.text,
                    ast: &d.ast,
                })
                .collect();
            let diags = self.semantics.check(&parsed, None);
            self.semantic_diags = Some(diags);
        }
        let doc = self.doc(id);
        let mut out = doc.parse_diags.clone();
        out.extend(
            self.semantic_diags
                .iter()
                .flatten()
                .filter(|d| d.primary.span.file == id)
                .cloned(),
        );
        out
    }

    /// Formatted text, or `None` when the file has syntax errors.
    pub fn format(&self, id: FileId) -> Option<String> {
        march_syntax::format(&self.doc(id).text).ok()
    }
}
