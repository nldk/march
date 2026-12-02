//! What the Inspector needs from the Studio, as a trait: the shell passes
//! a [`StudioCtx`] (adapted by [`StudioEnv`]); tests and screenshots pass
//! a fake.

use crate::model::source::Schemas;
use march_diagnostics::{Diagnostic, FileId};
use march_edit::{DeclPath, EditError, EditOp};
use march_gamepack::GamePack;
use march_gamepack::data::PackData;
use march_studio_ui::{Selection, StudioCtx};
use std::collections::HashMap;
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
            .map(|s| (s.keyword.clone(), s))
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

thread_local! {
    static CHECK_SCHEMAS: std::cell::RefCell<Option<CheckSchemas>> =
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
                                    .map(|s| (s.keyword.clone(), s.clone()))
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
