//! Stand-in for `march_edit::Workspace` until Studio track 1 lands: the same
//! method signatures, enough behaviour for the shell (load, list top-level
//! declarations, text edits with undo, save, external changes, parse
//! diagnostics). Node-level edits are track 1's job and are refused here.

use march_diagnostics::{Diagnostic, FileId, Severity};
use march_edit::{CheckSnapshot, DeclInfo, DeclPath, Document, EditError, EditOp, ExternalChange};
use march_gamepack::GamePack;
use march_syntax::ast::{DeclName, ItemKind, StrPart};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Autosave interval (spec §8b).
pub const AUTOSAVE_EVERY: Duration = Duration::from_secs(120);

struct Entry {
    doc: Document,
    /// What is on disk as far as we know (last load or save).
    disk: String,
    /// Disk text of an unresolved external change while dirty.
    conflict: Option<String>,
    undo: Vec<String>,
    redo: Vec<String>,
    /// Declarations of the last text that parsed without errors.
    good: Vec<DeclInfo>,
    parse_diags: Vec<Diagnostic>,
}

pub struct Workspace {
    root: PathBuf,
    pack: Arc<dyn GamePack>,
    entries: Vec<Entry>,
    last_save: Instant,
    check: Option<Arc<CheckSnapshot>>,
    version: u64,
}

/// Every `.march` file below `root`, project-relative, sorted; skips
/// `target/`, `.march-studio/` and hidden folders.
fn march_files(root: &Path) -> Vec<PathBuf> {
    fn walk(root: &Path, dir: &Path, out: &mut Vec<PathBuf>) {
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            if path.is_dir() {
                if !name.starts_with('.') && name != "target" {
                    walk(root, &path, out);
                }
            } else if path.extension().is_some_and(|e| e == "march")
                && let Ok(rel) = path.strip_prefix(root)
            {
                out.push(rel.to_owned());
            }
        }
    }
    let mut out = Vec::new();
    walk(root, root, &mut out);
    out.sort();
    out
}

fn str_lit(parts: &[StrPart]) -> String {
    parts
        .iter()
        .map(|p| match p {
            StrPart::Text(t) => t.as_str(),
            _ => "…",
        })
        .collect()
}

/// Top-level declarations of one file and the parser's diagnostics.
fn parse_decls(file: &Path, id: FileId, text: &str) -> (Vec<DeclInfo>, Vec<Diagnostic>) {
    let (ast, diags) = march_syntax::parse(id, text);
    let mut out = Vec::new();
    for item in &ast.items {
        let (keyword, name) = match &item.kind {
            ItemKind::Declaration(d) => {
                let name = match &d.name {
                    Some(DeclName::Ident(i)) => i.text.clone(),
                    Some(DeclName::Str(s)) => str_lit(&s.parts),
                    None => String::new(),
                };
                (d.keyword.text.clone(), name)
            }
            ItemKind::Function(f) => ("fn".to_owned(), f.name.text.clone()),
            ItemKind::Class(c) => ("class".to_owned(), c.name.text.clone()),
            ItemKind::Const(c) => ("const".to_owned(), c.name.text.clone()),
            ItemKind::Construct(c) => ("construct".to_owned(), c.keyword.text.clone()),
            ItemKind::Extend(_) => {
                let header = text
                    .get(item.span.start as usize..item.span.end as usize)
                    .unwrap_or("");
                let name = header
                    .split_once("extend")
                    .map(|(_, rest)| rest.split('{').next().unwrap_or("").trim().to_owned())
                    .unwrap_or_default();
                ("extend".to_owned(), name)
            }
            _ => continue,
        };
        let generated_id = None;
        out.push(DeclInfo {
            path: DeclPath {
                file: file.to_owned(),
                segments: vec![(keyword.clone(), name.clone())],
            },
            keyword,
            name,
            span: item.span,
            generated_id,
            read_only: false,
        });
    }
    (out, diags)
}

fn has_errors(diags: &[Diagnostic]) -> bool {
    diags.iter().any(|d| d.severity == Severity::Error)
}

impl Entry {
    fn new(path: PathBuf, text: String, disk: String, index: usize) -> Entry {
        let mut entry = Entry {
            doc: Document {
                path,
                dirty: text != disk,
                text,
                version: 0,
            },
            disk,
            conflict: None,
            undo: Vec::new(),
            redo: Vec::new(),
            good: Vec::new(),
            parse_diags: Vec::new(),
        };
        entry.reparse(index);
        entry
    }

    fn reparse(&mut self, index: usize) {
        let (decls, diags) = parse_decls(&self.doc.path, FileId(index as u32), &self.doc.text);
        // Keep the last good declarations while the file is broken; the
        // first load of a broken file shows what the parser recovered.
        if !has_errors(&diags) || self.good.is_empty() {
            self.good = decls;
        }
        self.parse_diags = diags;
    }

    fn set_text(&mut self, text: String, index: usize) {
        self.doc.text = text;
        self.doc.dirty = self.doc.text != self.disk;
        self.doc.version += 1;
        self.reparse(index);
    }

    fn edit(&mut self, text: String, index: usize) {
        let old = std::mem::replace(&mut self.doc.text, String::new());
        self.undo.push(old);
        self.redo.clear();
        self.set_text(text, index);
    }
}

impl Workspace {
    pub fn open(root: &Path, pack: Arc<dyn GamePack>) -> Result<Workspace, EditError> {
        if !root.is_dir() {
            return Err(EditError::Io(format!("{} is not a folder", root.display())));
        }
        let mut ws = Workspace {
            root: root.to_owned(),
            pack,
            entries: Vec::new(),
            last_save: Instant::now(),
            check: None,
            version: 0,
        };
        for rel in march_files(root) {
            let text = fs::read_to_string(root.join(&rel))
                .map_err(|e| EditError::Io(format!("{}: {e}", rel.display())))?;
            let index = ws.entries.len();
            ws.entries.push(Entry::new(rel, text.clone(), text, index));
        }
        Ok(ws)
    }
    pub fn root(&self) -> &Path {
        &self.root
    }
    pub fn pack(&self) -> &Arc<dyn GamePack> {
        &self.pack
    }
    pub fn documents(&self) -> impl Iterator<Item = &Document> {
        self.entries.iter().map(|e| &e.doc)
    }
    pub fn document(&self, file: &Path) -> Option<&Document> {
        self.entries
            .iter()
            .find(|e| e.doc.path == file)
            .map(|e| &e.doc)
    }
    pub fn decls(&self) -> Vec<DeclInfo> {
        self.entries.iter().flat_map(|e| e.good.clone()).collect()
    }

    fn index(&self, file: &Path) -> Option<usize> {
        self.entries.iter().position(|e| e.doc.path == file)
    }

    fn bump(&mut self) {
        self.version += 1;
    }

    pub fn apply(&mut self, op: EditOp) -> Result<(), EditError> {
        match op {
            EditOp::ReplaceText {
                file,
                start,
                end,
                text,
            } => {
                let i = self
                    .index(&file)
                    .ok_or_else(|| EditError::Invalid(format!("{} is not open", file.display())))?;
                let old = &self.entries[i].doc.text;
                let (s, e) = (start as usize, end as usize);
                if s > e || e > old.len() || !old.is_char_boundary(s) || !old.is_char_boundary(e) {
                    return Err(EditError::Invalid(format!(
                        "range {s}..{e} is outside {}",
                        file.display()
                    )));
                }
                let new = format!("{}{}{}", &old[..s], text, &old[e..]);
                self.entries[i].edit(new, i);
            }
            EditOp::AddDecl {
                file,
                parent: None,
                text,
            } => {
                let i = match self.index(&file) {
                    Some(i) => i,
                    None => {
                        let i = self.entries.len();
                        self.entries.push(Entry::new(
                            file.clone(),
                            String::new(),
                            String::new(),
                            i,
                        ));
                        i
                    }
                };
                let old = &self.entries[i].doc.text;
                let mut new = old.clone();
                if !new.is_empty() && !new.ends_with("\n\n") {
                    new.push_str(if new.ends_with('\n') { "\n" } else { "\n\n" });
                }
                new.push_str(text.trim_end());
                new.push('\n');
                self.entries[i].edit(new, i);
            }
            EditOp::RemoveDecl { decl } if decl.segments.len() == 1 => {
                let i = self
                    .index(&decl.file)
                    .ok_or(EditError::NotFound(decl.clone()))?;
                if has_errors(&self.entries[i].parse_diags) {
                    return Err(EditError::Broken {
                        file: decl.file.clone(),
                        message: "the file has syntax errors; fix them first".to_owned(),
                    });
                }
                let info = self.entries[i]
                    .good
                    .iter()
                    .find(|d| d.path == decl)
                    .ok_or(EditError::NotFound(decl.clone()))?;
                let old = &self.entries[i].doc.text;
                let start = info.span.start as usize;
                let mut end = info.span.end as usize;
                while old[end..].starts_with('\n') && end - (info.span.end as usize) < 2 {
                    end += 1;
                }
                let new = format!("{}{}", &old[..start], &old[end..]);
                self.entries[i].edit(new, i);
            }
            other => {
                return Err(EditError::Invalid(format!(
                    "this build of the Studio cannot make this edit yet ({})",
                    op_name(&other)
                )));
            }
        }
        self.bump();
        Ok(())
    }

    pub fn undo(&mut self, file: &Path) -> bool {
        let Some(i) = self.index(file) else {
            return false;
        };
        let e = &mut self.entries[i];
        let Some(prev) = e.undo.pop() else {
            return false;
        };
        let cur = std::mem::replace(&mut e.doc.text, String::new());
        e.redo.push(cur);
        e.set_text(prev, i);
        self.bump();
        true
    }

    pub fn redo(&mut self, file: &Path) -> bool {
        let Some(i) = self.index(file) else {
            return false;
        };
        let e = &mut self.entries[i];
        let Some(next) = e.redo.pop() else {
            return false;
        };
        let cur = std::mem::replace(&mut e.doc.text, String::new());
        e.undo.push(cur);
        e.set_text(next, i);
        self.bump();
        true
    }

    pub fn save(&mut self, file: &Path) -> Result<(), EditError> {
        let i = self
            .index(file)
            .ok_or_else(|| EditError::Invalid(format!("{} is not open", file.display())))?;
        let path = self.root.join(file);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| EditError::Io(format!("{}: {e}", parent.display())))?;
        }
        let e = &mut self.entries[i];
        fs::write(&path, &e.doc.text)
            .map_err(|err| EditError::Io(format!("{}: {err}", path.display())))?;
        e.disk = e.doc.text.clone();
        e.conflict = None;
        e.doc.dirty = false;
        self.last_save = Instant::now();
        Ok(())
    }

    pub fn save_all(&mut self) -> Result<(), EditError> {
        let dirty: Vec<PathBuf> = self
            .entries
            .iter()
            .filter(|e| e.doc.dirty)
            .map(|e| e.doc.path.clone())
            .collect();
        let mut first = None;
        for file in dirty {
            if let Err(e) = self.save(&file) {
                first.get_or_insert(e);
            }
        }
        self.last_save = Instant::now();
        first.map_or(Ok(()), Err)
    }

    pub fn poll_external(&mut self) -> Vec<ExternalChange> {
        let mut out = Vec::new();
        for i in 0..self.entries.len() {
            let path = self.root.join(&self.entries[i].doc.path);
            let Ok(disk) = fs::read_to_string(&path) else {
                continue;
            };
            let e = &mut self.entries[i];
            if disk == e.disk || e.conflict.as_deref() == Some(disk.as_str()) {
                continue;
            }
            if e.doc.dirty {
                e.conflict = Some(disk);
                out.push(ExternalChange::Conflict(e.doc.path.clone()));
            } else {
                e.disk = disk.clone();
                e.undo.clear();
                e.redo.clear();
                e.set_text(disk, i);
                out.push(ExternalChange::Reloaded(e.doc.path.clone()));
            }
        }
        for rel in march_files(&self.root) {
            if self.index(&rel).is_none()
                && let Ok(text) = fs::read_to_string(self.root.join(&rel))
            {
                let i = self.entries.len();
                self.entries
                    .push(Entry::new(rel.clone(), text.clone(), text, i));
                out.push(ExternalChange::Reloaded(rel));
            }
        }
        if !out.is_empty() {
            self.bump();
        }
        out
    }

    pub fn resolve_conflict(&mut self, file: &Path, keep_mine: bool) -> Result<(), EditError> {
        let i = self
            .index(file)
            .ok_or_else(|| EditError::Invalid(format!("{} is not open", file.display())))?;
        let e = &mut self.entries[i];
        let disk = match e.conflict.take() {
            Some(d) => d,
            None => fs::read_to_string(self.root.join(file))
                .map_err(|err| EditError::Io(format!("{}: {err}", file.display())))?,
        };
        e.disk = disk.clone();
        if !keep_mine {
            e.undo.clear();
            e.redo.clear();
            e.set_text(disk, i);
        } else {
            e.doc.dirty = true;
        }
        self.bump();
        Ok(())
    }

    pub fn autosave_due(&self, now: Instant) -> bool {
        self.entries.iter().any(|e| e.doc.dirty)
            && now.saturating_duration_since(self.last_save) >= AUTOSAVE_EVERY
    }

    pub fn request_check(&mut self) {
        let diagnostics = self
            .entries
            .iter()
            .flat_map(|e| {
                e.parse_diags
                    .iter()
                    .map(|d| (e.doc.path.clone(), d.clone()))
            })
            .collect();
        self.check = Some(Arc::new(CheckSnapshot {
            version: self.version,
            diagnostics,
            output: None,
        }));
    }

    pub fn latest_check(&self) -> Option<Arc<CheckSnapshot>> {
        self.check.clone()
    }
}

fn op_name(op: &EditOp) -> &'static str {
    match op {
        EditOp::SetField { .. } => "set field",
        EditOp::SetClause { .. } => "set clause",
        EditOp::SetBlock { .. } => "set block",
        EditOp::SetAttribute { .. } => "set attribute",
        EditOp::AddDecl { .. } => "add a nested declaration",
        EditOp::RemoveDecl { .. } => "remove a nested declaration",
        EditOp::RenameDecl { .. } => "rename",
        EditOp::ReplaceText { .. } => "replace text",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{FakePack, project};

    fn open(files: &[(&str, &str)]) -> (tempfile::TempDir, Workspace) {
        let dir = project(files);
        let ws = Workspace::open(dir.path(), Arc::new(FakePack::default())).unwrap();
        (dir, ws)
    }

    #[test]
    fn stub_lists_top_level_decls() {
        let (_d, ws) = open(&[(
            "src/main.march",
            "event A for Country {\n    title = \"A\"\n}\n\nfocusTree T for X {\n}\n",
        )]);
        let names: Vec<(String, String)> = ws
            .decls()
            .into_iter()
            .map(|d| (d.keyword, d.name))
            .collect();
        assert_eq!(
            names,
            [
                ("event".to_owned(), "A".to_owned()),
                ("focusTree".to_owned(), "T".to_owned())
            ]
        );
    }

    #[test]
    fn stub_broken_file_keeps_last_good_decls() {
        let (_d, mut ws) = open(&[("src/main.march", "event A for Country {\n}\n")]);
        let len = ws.document(Path::new("src/main.march")).unwrap().text.len() as u32;
        ws.apply(EditOp::ReplaceText {
            file: "src/main.march".into(),
            start: len,
            end: len,
            text: "event B for {{{".into(),
        })
        .unwrap();
        assert_eq!(ws.decls().len(), 1);
        assert_eq!(ws.decls()[0].name, "A");
        ws.request_check();
        assert!(!ws.latest_check().unwrap().diagnostics.is_empty());
        let removed = ws.apply(EditOp::RemoveDecl {
            decl: ws.decls()[0].path.clone(),
        });
        assert!(
            matches!(removed, Err(EditError::Broken { .. })),
            "{removed:?}"
        );
    }

    #[test]
    fn stub_undo_redo_round_trip() {
        let (_d, mut ws) = open(&[("a.march", "event A for Country {\n}\n")]);
        let f = Path::new("a.march");
        ws.apply(EditOp::AddDecl {
            file: f.into(),
            parent: None,
            text: "event B for Country {\n}".into(),
        })
        .unwrap();
        assert!(ws.document(f).unwrap().dirty);
        assert_eq!(ws.decls().len(), 2);
        assert!(ws.undo(f));
        assert!(!ws.document(f).unwrap().dirty);
        assert_eq!(ws.decls().len(), 1);
        assert!(ws.redo(f));
        assert_eq!(ws.decls().len(), 2);
        assert!(!ws.redo(f));
    }

    #[test]
    fn stub_external_change_clean_reloads_dirty_conflicts() {
        let (dir, mut ws) = open(&[("a.march", "event A for Country {\n}\n"), ("b.march", "")]);
        fs::write(dir.path().join("a.march"), "event C for Country {\n}\n").unwrap();
        assert_eq!(
            ws.poll_external(),
            [ExternalChange::Reloaded("a.march".into())]
        );
        assert_eq!(ws.decls()[0].name, "C");

        let b = Path::new("b.march");
        ws.apply(EditOp::ReplaceText {
            file: b.into(),
            start: 0,
            end: 0,
            text: "// mine\n".into(),
        })
        .unwrap();
        fs::write(dir.path().join("b.march"), "// theirs\n").unwrap();
        assert_eq!(ws.poll_external(), [ExternalChange::Conflict(b.into())]);
        assert!(ws.poll_external().is_empty(), "reported once");
        ws.resolve_conflict(b, false).unwrap();
        assert_eq!(ws.document(b).unwrap().text, "// theirs\n");
        assert!(!ws.document(b).unwrap().dirty);
    }

    #[test]
    fn stub_autosave_due_after_interval_when_dirty() {
        let (_d, mut ws) = open(&[("a.march", "")]);
        let later = Instant::now() + AUTOSAVE_EVERY + Duration::from_secs(1);
        assert!(!ws.autosave_due(later));
        ws.apply(EditOp::ReplaceText {
            file: "a.march".into(),
            start: 0,
            end: 0,
            text: "//x\n".into(),
        })
        .unwrap();
        assert!(!ws.autosave_due(Instant::now()));
        assert!(ws.autosave_due(later));
        ws.save_all().unwrap();
        assert!(!ws.autosave_due(later - Duration::from_secs(60)));
    }
}
