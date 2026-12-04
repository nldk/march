//! What the Inspector needs from the Studio, as a trait: the shell passes
//! a [`StudioCtx`] (adapted by [`StudioEnv`]); tests and screenshots pass
//! a fake.

use crate::model::source::{Schemas, schema_key};
use march_diagnostics::{Diagnostic, FileId};
use march_edit::{DeclPath, EditError, EditOp};
use march_gamepack::GamePack;
use march_gamepack::data::PackData;
use march_studio_ui::map_highlight::{FilterPreview, Highlight, Preview};
use march_studio_ui::pick::PickNames;
use march_studio_ui::{PickRequest, Selection, StudioCtx};
use std::collections::HashMap;
use std::ops::Range;
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock};

pub trait InspectorEnv {
    /// Current text of a project file.
    fn text(&self, file: &Path) -> Option<String>;
    fn data(&self) -> &PackData;
    /// Construct schemas by keyword.
    fn schemas(&self) -> Arc<Schemas>;
    /// `Some(why)` when the declaration is generated (comptime, class,
    /// library) and must not be edited.
    fn read_only(&self, decl: &DeclPath) -> Option<String>;
    /// Names usable as a reference of `kind` (`Focus`, `Event`, `Flag`).
    fn refs_of_kind(&self, kind: &str) -> Vec<String>;
    fn apply(&mut self, op: EditOp) -> Result<(), EditError>;
    /// Applies several edits as one gesture (one undo step, over every file
    /// it changes; the
    /// Studio's `Workspace::apply_all`). Default: one after the other.
    fn apply_all(&mut self, ops: Vec<EditOp>) -> Result<(), EditError> {
        for op in ops {
            self.apply(op)?;
        }
        Ok(())
    }
    fn selection(&self) -> Option<DeclPath>;
    fn select(&mut self, decl: DeclPath);
    /// A game or mod sprite (`None`: not available).
    fn sprite(&mut self, ctx: &egui::Context, name: &str) -> Option<egui::TextureHandle>;
    fn error(&mut self, msg: String);
    /// Diagnostics of the last check in `file` with spans in its text.
    fn diagnostics(&self, file: &Path) -> Vec<Diagnostic>;

    /// The whole selection, map selections included (Studio part 2).
    /// Default: the selected declaration.
    fn selected(&self) -> Selection {
        self.selection().map_or(Selection::None, Selection::Decl)
    }
    /// Selects anything (a state from a country's card…). Default: only
    /// declarations.
    fn select_any(&mut self, selection: Selection) {
        if let Selection::Decl(d) = selection {
            self.select(d);
        }
    }
    /// The latest check's output ("Used in"). Default: none.
    fn check_output(&self) -> Option<Arc<march_sema::CheckOutput>> {
        None
    }
    /// The sprite of a country's flag (the pack's `Visuals`). Default: none.
    fn flag_sprite(&self, tag: &str) -> Option<String> {
        let _ = tag;
        None
    }
    /// Whether a country card offers "Edit starting position" (the Studio
    /// opens the country setup editor; a game without starting positions
    /// ignores the request). Default: no.
    fn edits_setups(&self) -> bool {
        false
    }
    /// Opens the map picker (the Studio's `cx.picker`). Default: no
    /// picker, the request is dropped.
    fn pick(&mut self, req: PickRequest) {
        let _ = req;
    }
    /// Names of states, provinces and countries (name chips next to
    /// values). Default: none.
    fn pick_names(&self) -> Arc<PickNames> {
        Arc::default()
    }
    /// A province's own name, when it has one (a victory point's name in
    /// the game's localisation: `Ghent`). Default: none.
    fn province_name(&self, id: u32) -> Option<String> {
        let _ = id;
        None
    }
    /// What the `where` filters of the `for` loops in bytes `range` of
    /// `file` select, as the last check evaluated them (Studio: from
    /// `map_highlight::filter_preview`). Default: none.
    fn filter_previews(&self, file: &Path, range: Range<u32>) -> Vec<FilterPreview> {
        let _ = (file, range);
        Vec::new()
    }
    /// Highlights objects on the map (`show`: also open the Map tab and
    /// fit to them). Default: nothing.
    fn highlight(&mut self, highlight: Highlight, show: bool) {
        let _ = (highlight, show);
    }
}

/// Records the edits the actions would make instead of applying them
/// (edits built now, applied after a map pick). Reads go to `inner`.
pub struct Capture<'a> {
    pub inner: &'a dyn InspectorEnv,
    pub ops: Vec<EditOp>,
    pub errors: Vec<String>,
}

impl<'a> Capture<'a> {
    pub fn new(inner: &'a dyn InspectorEnv) -> Self {
        Capture {
            inner,
            ops: Vec::new(),
            errors: Vec::new(),
        }
    }
}

impl InspectorEnv for Capture<'_> {
    fn text(&self, file: &Path) -> Option<String> {
        self.inner.text(file)
    }
    fn data(&self) -> &PackData {
        self.inner.data()
    }
    fn schemas(&self) -> Arc<Schemas> {
        self.inner.schemas()
    }
    fn read_only(&self, decl: &DeclPath) -> Option<String> {
        self.inner.read_only(decl)
    }
    fn refs_of_kind(&self, kind: &str) -> Vec<String> {
        self.inner.refs_of_kind(kind)
    }
    fn apply(&mut self, op: EditOp) -> Result<(), EditError> {
        self.ops.push(op);
        Ok(())
    }
    fn selection(&self) -> Option<DeclPath> {
        self.inner.selection()
    }
    fn select(&mut self, _decl: DeclPath) {}
    fn sprite(&mut self, _ctx: &egui::Context, _name: &str) -> Option<egui::TextureHandle> {
        None
    }
    fn error(&mut self, msg: String) {
        self.errors.push(msg);
    }
    fn diagnostics(&self, file: &Path) -> Vec<Diagnostic> {
        self.inner.diagnostics(file)
    }
    fn selected(&self) -> Selection {
        self.inner.selected()
    }
    fn check_output(&self) -> Option<Arc<march_sema::CheckOutput>> {
        self.inner.check_output()
    }
    fn flag_sprite(&self, tag: &str) -> Option<String> {
        self.inner.flag_sprite(tag)
    }
    fn edits_setups(&self) -> bool {
        self.inner.edits_setups()
    }
    fn pick_names(&self) -> Arc<PickNames> {
        self.inner.pick_names()
    }
    fn province_name(&self, id: u32) -> Option<String> {
        self.inner.province_name(id)
    }
}

/// Construct schemas of a pack, read from its `lib/` by checking an empty
/// project (cached per pack id).
pub fn pack_schemas(pack: &dyn GamePack) -> Arc<Schemas> {
    static CACHE: OnceLock<Mutex<HashMap<String, Arc<Schemas>>>> = OnceLock::new();
    let cache = CACHE.get_or_init(Default::default);
    if let Some(s) = cache.lock().ok().and_then(|c| c.get(pack.id()).cloned()) {
        return s;
    }
    let (pack_lib, _) = march_sema::load_pack_lib(pack, FileId(1));
    let input = march_sema::CheckInput {
        mod_id: "studio".into(),
        files: Vec::new(),
        pack_lib,
        libraries: Vec::new(),
        variant: Default::default(),
        game: Default::default(),
        ids: Default::default(),
        icons: Vec::new(),
    };
    let out = march_sema::check(&input, pack);
    let schemas: Arc<Schemas> = Arc::new(
        out.constructs
            .into_iter()
            .map(|s| (schema_key(&s), s))
            .collect(),
    );
    if let Ok(mut c) = cache.lock() {
        c.insert(pack.id().to_owned(), schemas.clone());
    }
    schemas
}

/// The Studio's context as an [`InspectorEnv`]. Made once per frame:
/// what many lists ask for (the declaration list, references by kind) is
/// computed once per frame, the schemas once per check.
pub struct StudioEnv<'a, 'b> {
    pub cx: &'a mut StudioCtx<'b>,
    schemas: Arc<Schemas>,
    decls: std::cell::OnceCell<Vec<march_edit::DeclInfo>>,
    refs: std::cell::RefCell<HashMap<String, Vec<String>>>,
}

/// Schemas of the latest check output (keyed by its address).
type CheckSchemas = (usize, Arc<Schemas>);

/// Names from the latest check's game data (keyed by its address).
type CheckNames = (usize, Arc<PickNames>);

thread_local! {
    static CHECK_SCHEMAS: std::cell::RefCell<Option<CheckSchemas>> =
        const { std::cell::RefCell::new(None) };
    static CHECK_NAMES: std::cell::RefCell<Option<CheckNames>> =
        const { std::cell::RefCell::new(None) };
}

impl<'a, 'b> StudioEnv<'a, 'b> {
    pub fn new(cx: &'a mut StudioCtx<'b>) -> Self {
        let schemas = match cx.ws.latest_check().and_then(|c| c.output.clone()) {
            Some(out) if !out.constructs.is_empty() => {
                let key = Arc::as_ptr(&out) as usize;
                CHECK_SCHEMAS.with(|c| {
                    let mut c = c.borrow_mut();
                    match &*c {
                        Some((k, s)) if *k == key => s.clone(),
                        _ => {
                            let s: Arc<Schemas> = Arc::new(
                                out.constructs
                                    .iter()
                                    .map(|s| (schema_key(s), s.clone()))
                                    .collect(),
                            );
                            *c = Some((key, s.clone()));
                            s
                        }
                    }
                })
            }
            _ => pack_schemas(cx.ws.pack().as_ref()),
        };
        StudioEnv {
            cx,
            schemas,
            decls: Default::default(),
            refs: Default::default(),
        }
    }

    fn decls(&self) -> &[march_edit::DeclInfo] {
        self.decls.get_or_init(|| self.cx.ws.decls())
    }
}

impl InspectorEnv for StudioEnv<'_, '_> {
    fn text(&self, file: &Path) -> Option<String> {
        self.cx.ws.document(file).map(|d| d.text.clone())
    }
    fn data(&self) -> &PackData {
        self.cx.ws.pack().data()
    }
    fn schemas(&self) -> Arc<Schemas> {
        self.schemas.clone()
    }
    fn read_only(&self, decl: &DeclPath) -> Option<String> {
        self.decls()
            .iter()
            .find(|d| &d.path == decl && d.read_only)
            .map(|_| "Generated by code — edit its source instead.".into())
    }
    fn refs_of_kind(&self, kind: &str) -> Vec<String> {
        if let Some(names) = self.refs.borrow().get(kind) {
            return names.clone();
        }
        let keywords: Vec<&str> = self
            .schemas
            .values()
            .filter(|s| s.defines.as_deref() == Some(kind))
            .map(|s| s.keyword.as_str())
            .collect();
        let mut names: Vec<String> = self
            .decls()
            .iter()
            .filter(|d| keywords.contains(&d.keyword.as_str()))
            .map(|d| d.name.clone())
            .collect();
        names.sort();
        names.dedup();
        self.refs
            .borrow_mut()
            .insert(kind.to_owned(), names.clone());
        names
    }
    fn apply(&mut self, op: EditOp) -> Result<(), EditError> {
        let r = self.cx.ws.apply(op);
        if r.is_ok() {
            self.cx.ws.request_check();
            // The text changed: list declarations afresh.
            self.decls = Default::default();
            self.refs.borrow_mut().clear();
        }
        r
    }
    fn apply_all(&mut self, ops: Vec<EditOp>) -> Result<(), EditError> {
        let r = self.cx.ws.apply_all(ops);
        if r.is_ok() {
            self.cx.ws.request_check();
            self.decls = Default::default();
            self.refs.borrow_mut().clear();
        }
        r
    }
    fn selection(&self) -> Option<DeclPath> {
        match &*self.cx.selection {
            Selection::Decl(d) => Some(d.clone()),
            _ => None,
        }
    }
    fn select(&mut self, decl: DeclPath) {
        *self.cx.selection = Selection::Decl(decl);
    }
    fn sprite(&mut self, ctx: &egui::Context, name: &str) -> Option<egui::TextureHandle> {
        let tex = self.cx.sprites.texture(ctx, name);
        (!self.cx.sprites.is_missing(name)).then_some(tex)
    }
    fn error(&mut self, msg: String) {
        self.cx.toasts.error(msg);
    }
    fn selected(&self) -> Selection {
        self.cx.selection.clone()
    }
    fn select_any(&mut self, selection: Selection) {
        *self.cx.selection = selection;
    }
    fn check_output(&self) -> Option<Arc<march_sema::CheckOutput>> {
        self.cx.ws.latest_check().and_then(|c| c.output.clone())
    }
    fn flag_sprite(&self, tag: &str) -> Option<String> {
        let install = self.cx.sprites.game_dir();
        self.cx.ws.pack().visuals()?.country_flag(tag, install)
    }
    fn edits_setups(&self) -> bool {
        true
    }
    fn pick(&mut self, req: PickRequest) {
        self.cx.picker.request(req);
    }
    fn filter_previews(&self, file: &Path, range: Range<u32>) -> Vec<FilterPreview> {
        let Some(text) = self.cx.ws.document(file).map(|d| &d.text) else {
            return Vec::new();
        };
        let end = (range.end as usize).min(text.len());
        let start = (range.start as usize).min(end);
        let mut out: Vec<FilterPreview> = Vec::new();
        for (i, _) in text[start..end].match_indices("for (") {
            let offset = (start + i + 1) as u32;
            if let Preview::Filter(p) =
                march_studio_ui::map_highlight::filter_preview(self.cx.ws, file, offset)
                && !out.iter().any(|o| o.span == p.span)
            {
                out.push(p);
            }
        }
        out
    }
    fn highlight(&mut self, highlight: Highlight, show: bool) {
        self.cx.highlight.set(Some(highlight));
        if show {
            self.cx.highlight.show_on_map();
        }
    }
    fn province_name(&self, id: u32) -> Option<String> {
        let game = self.cx.ws.latest_check().and_then(|c| c.game.clone());
        march_studio_ui::maplit::Names::cached(game.as_ref())
            .province(id)
            .map(str::to_owned)
    }
    fn pick_names(&self) -> Arc<PickNames> {
        let Some(game) = self.cx.ws.latest_check().and_then(|c| c.game.clone()) else {
            return Arc::default();
        };
        let key = Arc::as_ptr(&game) as usize;
        CHECK_NAMES.with(|c| {
            let mut c = c.borrow_mut();
            match &*c {
                Some((k, n)) if *k == key => n.clone(),
                _ => {
                    let n = Arc::new(crate::model::pick::names_from_game(&game));
                    *c = Some((key, n.clone()));
                    n
                }
            }
        })
    }
    fn diagnostics(&self, file: &Path) -> Vec<Diagnostic> {
        let Some(snap) = self.cx.ws.latest_check() else {
            return Vec::new();
        };
        snap.diagnostics
            .iter()
            .filter(|(p, _)| p == file || self.cx.ws.root().join(p) == file)
            .map(|(_, d)| d.clone())
            .collect()
    }
}
