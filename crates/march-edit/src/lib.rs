//! Headless document model for MARCH Studio: in-memory documents, source-preserving
//! edits, undo/redo, saving, external-change handling and background checking.
//! Interfaces pinned by docs/superpowers/plans/2026-12-01-march-studio-part1.md (Task 0).

use march_diagnostics::{Diagnostic, Span};
use march_gamepack::GamePack;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

/// A declaration: file plus the chain of (keyword, name) from the top level.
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

#[derive(Debug, Clone)]
pub struct Document {
    pub path: PathBuf,
    pub text: String,
    pub dirty: bool,
    pub version: u64,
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
}

pub struct Workspace {
    root: PathBuf,
    pack: Arc<dyn GamePack>,
    docs: Vec<Document>,
}

impl Workspace {
    pub fn open(root: &Path, pack: Arc<dyn GamePack>) -> Result<Workspace, EditError> {
        Ok(Workspace {
            root: root.to_owned(),
            pack,
            docs: Vec::new(),
        })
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
        self.docs.iter().find(|d| d.path == file)
    }
    pub fn decls(&self) -> Vec<DeclInfo> {
        todo!("track 1")
    }
    pub fn apply(&mut self, _op: EditOp) -> Result<(), EditError> {
        todo!("track 1")
    }
    pub fn undo(&mut self, _file: &Path) -> bool {
        todo!("track 1")
    }
    pub fn redo(&mut self, _file: &Path) -> bool {
        todo!("track 1")
    }
    pub fn save(&mut self, _file: &Path) -> Result<(), EditError> {
        todo!("track 1")
    }
    pub fn save_all(&mut self) -> Result<(), EditError> {
        todo!("track 1")
    }
    pub fn poll_external(&mut self) -> Vec<ExternalChange> {
        todo!("track 1")
    }
    pub fn resolve_conflict(&mut self, _file: &Path, _keep_mine: bool) -> Result<(), EditError> {
        todo!("track 1")
    }
    pub fn autosave_due(&self, _now: Instant) -> bool {
        todo!("track 1")
    }
    pub fn request_check(&mut self) {
        todo!("track 1")
    }
    pub fn latest_check(&self) -> Option<Arc<CheckSnapshot>> {
        todo!("track 1")
    }
}
