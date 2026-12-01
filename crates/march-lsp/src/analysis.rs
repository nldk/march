//! Everything the server knows, answered in byte offsets: open documents,
//! project files, their syntax trees, and the semantic layer behind
//! [`Semantics`]. The LSP protocol lives in `server.rs`.

use crate::pack::PackInfo;
use crate::position::LineMap;
use crate::symbols::{SymKind, Symbol, flatten};
use crate::workspace;
use lsp_types::CompletionItemKind;
use march_build::session::PackRegistration;
use march_diagnostics::{Diagnostic, FileId, Span};
use march_gamepack::{GameData, GamePack};
use march_sema::SymbolTable;
use march_syntax::ast;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// One parsed file handed to [`Semantics::check`].
pub struct ParsedFile<'a> {
    pub id: FileId,
    /// Project source (own or library) or the pack's construct declarations.
    pub origin: &'a Origin,
    pub path: &'a Path,
    pub text: &'a str,
    pub ast: &'a ast::SourceFile,
}

/// The seam for the type checker (`march_sema`). The server works without
/// it ([`SyntaxOnly`]); a checker adds semantic diagnostics, precise
/// definitions, scope-aware completion and type hovers.
pub trait Semantics: Send {
    /// Runs after edits (debounced) over one project: its own and library
    /// files plus the pack's `lib/` files (a file outside any project is
    /// checked alone with the pack's files). Returned diagnostics carry the
    /// `FileId`s they point into.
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

    /// The resolution table of the last [`Semantics::check`] (same files):
    /// what names resolve to, expression types, block scopes, generated
    /// IDs. Type-aware hover, navigation, rename and completion use it.
    fn symbols(&self) -> Option<Arc<SymbolTable>> {
        None
    }

    /// The game's objects (tags, states…) for pack `pack`, once loaded.
    fn game(&self, _pack: &str) -> Option<Arc<GameData>> {
        None
    }
}

/// One check of a group of files.
#[derive(Default)]
pub struct Checked {
    pub diags: Vec<Diagnostic>,
    pub symbols: Option<Arc<SymbolTable>>,
}

/// No semantic analysis: parse diagnostics and syntactic features only.
pub struct SyntaxOnly;

impl Semantics for SyntaxOnly {
    fn check(&mut self, _: &[ParsedFile<'_>], _: Option<&dyn GamePack>) -> Vec<Diagnostic> {
        Vec::new()
    }
}

/// Where a file comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Origin {
    /// Opened in the editor, outside any project.
    Loose,
    /// Part of the project whose `mod.toml` is in this folder (own or
    /// library source).
    Project(PathBuf),
    /// Construct declarations of this game pack.
    PackLib(&'static str),
}

pub struct Document {
    pub path: PathBuf,
    pub text: String,
    pub lines: LineMap,
    pub ast: ast::SourceFile,
    pub parse_diags: Vec<Diagnostic>,
    /// Outline, found syntactically.
    pub symbols: Vec<Symbol>,
    pub origin: Origin,
    /// Open in the editor (its text may differ from the disk).
    pub open: bool,
    /// Still part of the analysis (a closed loose file is not).
    pub live: bool,
}

impl Document {
    fn new(id: FileId, path: PathBuf, text: String, origin: Origin) -> Document {
        let (ast, parse_diags) = march_syntax::parse(id, &text);
        Document {
            path,
            lines: LineMap::new(&text),
            symbols: crate::symbols::collect(&ast, &text),
            text,
            ast,
            parse_diags,
            origin,
            open: false,
            live: true,
        }
    }
}

pub struct Analysis {
    files: Vec<Document>,
    by_path: HashMap<PathBuf, FileId>,
    /// Loaded projects: root folder → `mod.game`.
    projects: HashMap<PathBuf, Option<String>>,
    /// Loaded projects: root folder → `mod.id`.
    mod_ids: HashMap<PathBuf, String>,
    semantics: Box<dyn Semantics>,
    /// [`Semantics::check`] results by checked file group; cleared on
    /// every change.
    semantic: HashMap<Vec<FileId>, Checked>,
    packs: &'static [PackRegistration],
    /// Packs by id, loaded on first use; `None` = failed to load.
    loaded: HashMap<&'static str, Option<Arc<PackInfo>>>,
    /// Pack load failures not yet shown to the user.
    pub pack_errors: Vec<String>,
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
    pub fn new(semantics: Box<dyn Semantics>, packs: &'static [PackRegistration]) -> Analysis {
        Analysis {
            files: Vec::new(),
            by_path: HashMap::new(),
            projects: HashMap::new(),
            mod_ids: HashMap::new(),
            semantics,
            semantic: HashMap::new(),
            packs,
            loaded: HashMap::new(),
            pack_errors: Vec::new(),
        }
    }

    /// The pack `file` is analysed with: `mod.game` of its project, else
    /// the first registered pack.
    fn pack_id_for(&self, file: FileId) -> Option<&'static str> {
        let first = self.packs.first().map(|r| r.id);
        match &self.doc(file).origin {
            Origin::PackLib(id) => Some(id),
            Origin::Loose => first,
            Origin::Project(root) => {
                let game = self.projects.get(root).cloned().flatten();
                self.packs
                    .iter()
                    .find(|r| Some(r.id) == game.as_deref())
                    .map(|r| r.id)
                    .or(first)
            }
        }
    }

    /// The game pack for `file`, loaded on first use (its `lib/` files then
    /// join the analysis, for go-to-definition).
    pub fn pack_for(&mut self, file: FileId) -> Option<Arc<PackInfo>> {
        let id = self.pack_id_for(file)?;
        if let Some(p) = self.loaded.get(id) {
            return p.clone();
        }
        let reg = self.packs.iter().find(|r| r.id == id)?;
        let info = match (reg.load)() {
            Ok(pack) => Some(Arc::new(PackInfo::load(pack))),
            Err(e) => {
                self.pack_errors
                    .push(format!("game pack `{id}` failed to load: {e}"));
                None
            }
        };
        self.loaded.insert(id, info.clone());
        for (path, text) in info.iter().flat_map(|i| i.lib_files.iter()) {
            if self.file_of(path).is_none() {
                self.put(path, text.clone(), Origin::PackLib(id));
            }
        }
        info
    }

    pub fn file_of(&self, path: &Path) -> Option<FileId> {
        let id = *self.by_path.get(&normalize(path))?;
        self.doc(id).live.then_some(id)
    }

    pub fn doc(&self, id: FileId) -> &Document {
        &self.files[id.0 as usize]
    }

    /// Adds or replaces the text of `path` (keeping its `open` flag); returns its id.
    fn put(&mut self, path: &Path, text: String, origin: Origin) -> FileId {
        let path = normalize(path);
        self.semantic.clear();
        match self.by_path.get(&path) {
            Some(&id) => {
                let open = self.files[id.0 as usize].open;
                let mut doc = Document::new(id, path, text, origin);
                doc.open = open;
                self.files[id.0 as usize] = doc;
                id
            }
            None => {
                let id = FileId(self.files.len() as u32);
                self.files
                    .push(Document::new(id, path.clone(), text, origin));
                self.by_path.insert(path, id);
                id
            }
        }
    }

    /// The origin `path` gets: its project (loaded on first sight) or loose.
    fn origin_for(&mut self, path: &Path) -> Origin {
        if let Some(&id) = self.by_path.get(path)
            && self.doc(id).origin != Origin::Loose
        {
            return self.doc(id).origin.clone();
        }
        let Some(root) = workspace::root_of(path) else {
            return Origin::Loose;
        };
        if !self.projects.contains_key(&root) {
            let project = workspace::load(&root);
            self.projects.insert(root.clone(), project.game);
            if let Some(m) = project.mod_id {
                self.mod_ids.insert(root.clone(), m);
            }
            for (file, text) in project.files {
                let open = self.file_of(&file).is_some_and(|id| self.doc(id).open);
                if open {
                    let id = self.by_path[&normalize(&file)];
                    self.files[id.0 as usize].origin = Origin::Project(root.clone());
                } else {
                    self.put(&file, text, Origin::Project(root.clone()));
                }
            }
        }
        Origin::Project(root)
    }

    pub fn open(&mut self, path: &Path, text: String) -> FileId {
        let origin = self.origin_for(&normalize(path));
        let id = self.put(path, text, origin);
        let doc = &mut self.files[id.0 as usize];
        doc.open = true;
        doc.live = true;
        id
    }

    pub fn change(&mut self, path: &Path, text: String) -> FileId {
        self.open(path, text)
    }

    /// A closed project file goes back to its text on disk; a closed loose
    /// file leaves the analysis. Returns the file's id.
    pub fn close(&mut self, path: &Path) -> Option<FileId> {
        let id = *self.by_path.get(&normalize(path))?;
        self.semantic.clear();
        let doc = &self.files[id.0 as usize];
        let disk = match doc.origin {
            Origin::Loose => None,
            _ => std::fs::read_to_string(&doc.path).ok(),
        };
        match disk {
            Some(text) => {
                let (path, origin) = (doc.path.clone(), doc.origin.clone());
                self.files[id.0 as usize].open = false;
                self.put(&path, text, origin);
            }
            None => {
                let doc = &mut self.files[id.0 as usize];
                doc.open = false;
                doc.live = false;
            }
        }
        Some(id)
    }

    /// Files open in the editor.
    pub fn open_files(&self) -> Vec<FileId> {
        self.files()
            .filter(|(_, d)| d.open)
            .map(|(id, _)| id)
            .collect()
    }

    /// The project root and `mod.id` of `id`'s project.
    pub fn project_of(&self, id: FileId) -> Option<(PathBuf, Option<String>)> {
        match &self.doc(id).origin {
            Origin::Project(root) => Some((root.clone(), self.mod_ids.get(root).cloned())),
            _ => None,
        }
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
    /// The files checked together with `id`: its project (or itself when
    /// outside one) and the `lib/` files of its pack.
    pub(crate) fn group_of(&mut self, id: FileId) -> Vec<FileId> {
        let pack = self.pack_for(id).map(|p| p.id.clone());
        let origin = self.doc(id).origin.clone();
        let mut group: Vec<FileId> = self
            .files()
            .filter(|(f, d)| match &d.origin {
                Origin::PackLib(p) => pack.as_deref() == Some(*p),
                Origin::Loose => *f == id,
                project => *project == origin,
            })
            .map(|(f, _)| f)
            .collect();
        if !group.contains(&id) {
            group.push(id);
        }
        group.sort();
        group
    }

    /// Parse diagnostics plus the semantic layer's diagnostics for `id`.
    pub fn diagnostics(&mut self, id: FileId) -> Vec<Diagnostic> {
        let group = self.checked_group(id);
        let mut out = self.doc(id).parse_diags.clone();
        out.extend(
            self.semantic[&group]
                .diags
                .iter()
                .filter(|d| d.primary.span.file == id)
                .cloned(),
        );
        out
    }

    /// The resolution table covering `id` (checked now if an edit made the
    /// last one stale).
    pub fn table(&mut self, id: FileId) -> Option<Arc<SymbolTable>> {
        let group = self.checked_group(id);
        self.semantic[&group].symbols.clone()
    }

    /// Game objects for the pack of `id`, when the semantic layer loaded them.
    pub fn game(&mut self, id: FileId) -> Option<Arc<GameData>> {
        let pack = self.pack_id_for(id)?;
        self.semantics.game(pack)
    }

    /// The group of `id`, checked.
    fn checked_group(&mut self, id: FileId) -> Vec<FileId> {
        let group = self.group_of(id);
        if !self.semantic.contains_key(&group) {
            let pack = self.pack_for(id);
            let parsed: Vec<ParsedFile> = group
                .iter()
                .map(|&f| {
                    let d = &self.files[f.0 as usize];
                    ParsedFile {
                        id: f,
                        origin: &d.origin,
                        path: &d.path,
                        text: &d.text,
                        ast: &d.ast,
                    }
                })
                .collect();
            let diags = self
                .semantics
                .check(&parsed, pack.as_ref().map(|p| p.pack.as_ref()));
            let symbols = self.semantics.symbols();
            self.semantic
                .insert(group.clone(), Checked { diags, symbols });
        }
        group
    }

    /// Formatted text, or `None` when the file has syntax errors.
    pub fn format(&self, id: FileId) -> Option<String> {
        march_syntax::format(&self.doc(id).text).ok()
    }

    pub fn completions(&mut self, id: FileId, offset: u32) -> Vec<lsp_types::CompletionItem> {
        let pack = self.pack_for(id);
        let mut names = Vec::new();
        for (_, doc) in self.files() {
            for sym in flatten(&doc.symbols).into_iter().filter(|s| s.referable) {
                let kind = match sym.kind {
                    SymKind::Function => CompletionItemKind::FUNCTION,
                    SymKind::Class => CompletionItemKind::CLASS,
                    SymKind::Const => CompletionItemKind::CONSTANT,
                    SymKind::Construct => CompletionItemKind::KEYWORD,
                    SymKind::Declaration | SymKind::Extern => CompletionItemKind::REFERENCE,
                    SymKind::Extend | SymKind::ExtendVar => CompletionItemKind::PROPERTY,
                };
                names.push((sym.name.clone(), kind, sym.detail.clone()));
            }
        }
        let scope_hint = self.semantics.scope_at(id, offset);
        let table = self.table(id);
        let call = crate::calls::call_at(&self.doc(id).text, offset).map(|site| {
            let sig = self.signature_of(id, &site);
            (site, sig)
        });
        let game = self.game(id);
        let env = crate::completion::Env {
            doc: self.doc(id),
            file: id,
            pack: pack.as_deref(),
            project: &names,
            table: table.as_deref(),
            game: game.as_deref(),
            scope_hint,
            call,
        };
        crate::completion::complete(&env, offset)
    }

    /// Referable symbols named `name` in live files, those of `from` first.
    pub fn symbols_named(&self, from: FileId, name: &str) -> Vec<(FileId, &Symbol)> {
        let mut out: Vec<(FileId, &Symbol)> = self
            .files()
            .flat_map(|(id, doc)| flatten(&doc.symbols).into_iter().map(move |s| (id, s)))
            .filter(|(_, s)| s.referable && s.name == name)
            .collect();
        out.sort_by_key(|(id, _)| *id != from);
        out
    }

    /// Markdown for the name at `offset` and the byte range it covers.
    pub fn hover(&mut self, id: FileId, offset: u32) -> Option<(String, u32, u32)> {
        let pack = self.pack_for(id);
        let word = crate::hover::word_at(&self.doc(id).text, offset)?;
        if !word.attribute
            && let Some((md, start, end)) = self.typed_hover(id, offset)
        {
            let md = match self.semantics.hover(id, offset) {
                Some(extra) => format!("{extra}\n\n---\n\n{md}"),
                None => md,
            };
            return Some((md, start, end));
        }
        let project = || {
            let (_, sym) = *self.symbols_named(id, &word.text).first()?;
            Some(symbol_markdown(sym))
        };
        let described = crate::hover::describe(&word, pack.as_deref()).or_else(project);
        let parts: Vec<String> = [self.semantics.hover(id, offset), described]
            .into_iter()
            .flatten()
            .collect();
        (!parts.is_empty()).then(|| (parts.join("\n\n---\n\n"), word.start, word.end))
    }
}

fn symbol_markdown(sym: &Symbol) -> String {
    let head = match sym.kind {
        SymKind::Declaration | SymKind::Const | SymKind::Class | SymKind::Construct => {
            format!("{} {}", sym.detail, sym.name)
        }
        _ => sym.detail.clone(),
    };
    format!("```march\n{head}\n```")
}

impl Analysis {
    /// Definitions of the name at `offset`: the semantic layer's answer if it
    /// has one, else every referable declaration with that name (same file
    /// first) in the project, its libraries and the pack's `lib/`.
    pub fn definition(&mut self, id: FileId, offset: u32) -> Vec<(FileId, Span)> {
        self.pack_for(id);
        if let Some(span) = self.semantics.definition(id, offset) {
            return vec![(span.file, span)];
        }
        if let Some(spans) = self.typed_definition(id, offset) {
            return spans.into_iter().map(|s| (s.file, s)).collect();
        }
        let Some(word) = crate::hover::word_at(&self.doc(id).text, offset) else {
            return Vec::new();
        };
        if word.attribute {
            return Vec::new();
        }
        self.symbols_named(id, &word.text)
            .into_iter()
            .map(|(file, sym)| (file, sym.name_span))
            .collect()
    }
}

impl Analysis {
    pub fn semantic_tokens(&mut self, id: FileId) -> Vec<lsp_types::SemanticToken> {
        let pack = self.pack_for(id);
        let mut project = HashMap::new();
        for (_, doc) in self.files() {
            for sym in flatten(&doc.symbols) {
                if sym.referable && matches!(sym.kind, SymKind::Function | SymKind::Class) {
                    project.insert(sym.name.clone(), sym.kind);
                }
            }
        }
        let table = self.table(id);
        crate::semantic::tokens(
            self.doc(id),
            id,
            pack.as_deref(),
            &project,
            table.as_deref(),
        )
    }
}

impl Analysis {
    /// A file changed on disk (created, edited or deleted outside the
    /// editor). Open files keep their editor text; `.march` files of loaded
    /// projects are re-read; a changed `mod.toml` updates the project's game.
    pub fn disk_changed(&mut self, path: &Path) {
        let key = normalize(path);
        let known = self.by_path.get(&key).copied();
        if known.is_some_and(|id| self.doc(id).open) {
            return;
        }
        if key
            .file_name()
            .is_some_and(|n| n == march_build::project::MANIFEST_FILE)
        {
            if let Some(root) = key.parent()
                && self.projects.contains_key(root)
            {
                let project = workspace::load(root);
                self.projects.insert(root.to_owned(), project.game);
                if let Some(m) = project.mod_id {
                    self.mod_ids.insert(root.to_owned(), m);
                }
            }
            return;
        }
        if key
            .extension()
            .is_none_or(|e| e != march_build::project::SOURCE_EXT)
        {
            return;
        }
        match std::fs::read_to_string(&key) {
            Ok(text) => {
                let origin = self.origin_for(&key);
                if origin != Origin::Loose {
                    self.put(&key, text, origin);
                }
            }
            Err(_) => {
                if let Some(id) = known {
                    self.semantic.clear();
                    self.files[id.0 as usize].live = false;
                }
            }
        }
    }
}
