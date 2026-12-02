//! What the setup view needs from the Studio, as a trait: the real
//! [`StudioCtx`] implements it, tests and screenshot runs use fakes.

use march_edit::{DeclInfo, DeclPath, EditOp};
use march_gamepack::start::{CountryStart, Date, DlcSet, StartData};
use march_gamepack::{GameObject, GamePack};
use march_pdx::PdxNode;
use march_studio_army::ArmyView;
use march_studio_ui::{PickRequest, Selection, StudioCtx};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use crate::model::SetupModel;

pub trait SetupHost {
    /// Current (possibly unsaved) text of a project-relative file.
    fn source(&self, file: &Path) -> Option<String>;
    /// Applies an edit; failures are reported to the user by the host.
    fn apply(&mut self, op: EditOp);
    /// The pack's reader of the game's start (bookmarks, DLCs, a country's
    /// start from its parsed file). `None`: no game install, or a game
    /// without starting positions — the editor shows "needs the game".
    fn start_data(&mut self) -> Option<Arc<dyn StartData>>;
    /// The game's file `rel` (relative to the game folder), parsed.
    fn game_nodes(&mut self, rel: &Path) -> Option<Arc<Vec<PdxNode>>>;
    /// The game's objects of a kind (`Country`, `Technology`, `Idea`…),
    /// from the latest check's game data. Empty without an install.
    fn game_objects(&self, kind: &str) -> Vec<GameObject>;
    /// Declarations of the project (spirits, characters).
    fn decls(&self) -> Vec<DeclInfo>;
    fn pack(&self) -> Option<&dyn GamePack>;
    /// The installed game folder, if known.
    fn install(&self) -> Option<PathBuf>;
    /// The project folder.
    fn project_root(&self) -> Option<PathBuf>;
    /// The texture of a sprite (GFX name, or an image path relative to the
    /// project or the game); `None` when it cannot be found.
    fn sprite(&mut self, ctx: &egui::Context, name: &str) -> Option<egui::TextureHandle>;
    /// Opens the map picker (the Studio applies the pick's edits).
    fn request_pick(&mut self, req: PickRequest) {
        let _ = req;
    }
    /// Selects a declaration (Hierarchy, Inspector follow).
    fn select(&mut self, decl: DeclPath) {
        let _ = decl;
    }
    /// Shows a place in the MARCH code (a code tab at `offset`).
    fn go_to(&mut self, ctx: &egui::Context, file: &Path, offset: u32) {
        march_studio_ui::shared::request_go_to(ctx, file, offset);
    }
    /// The army tab (`march-studio-army`). Default: a note.
    fn army_ui(&mut self, ui: &mut egui::Ui, army: &mut ArmyView) {
        let _ = army;
        ui.label("The army editor needs the Studio.");
    }
    /// The country's start read from the game's file *after* the setup's
    /// changes were applied by the pack (the patch engine), when the host
    /// can do that. `None`: the editor overlays the changes itself
    /// ([`crate::effective::overlay`]).
    fn patched_country(
        &mut self,
        model: &SetupModel,
        at: Date,
        dlc: &DlcSet,
    ) -> Option<CountryStart> {
        let _ = (model, at, dlc);
        None
    }
}

/// The game's start readers by install folder: reading the bookmarks and
/// DLC list is done once, not every frame.
fn start_cache() -> &'static Mutex<HashMap<PathBuf, Option<Arc<dyn StartData>>>> {
    static CACHE: OnceLock<Mutex<HashMap<PathBuf, Option<Arc<dyn StartData>>>>> = OnceLock::new();
    CACHE.get_or_init(Default::default)
}

/// Parsed game files by path.
fn nodes_cache() -> &'static Mutex<HashMap<PathBuf, Option<Arc<Vec<PdxNode>>>>> {
    static CACHE: OnceLock<Mutex<HashMap<PathBuf, Option<Arc<Vec<PdxNode>>>>>> = OnceLock::new();
    CACHE.get_or_init(Default::default)
}

impl SetupHost for StudioCtx<'_> {
    fn source(&self, file: &Path) -> Option<String> {
        self.ws.document(file).map(|d| d.text.clone())
    }

    fn apply(&mut self, op: EditOp) {
        match self.ws.apply(op) {
            Ok(()) => self.ws.request_check(),
            Err(e) => self.toasts.error(e.to_string()),
        }
    }

    fn start_data(&mut self) -> Option<Arc<dyn StartData>> {
        let install = SetupHost::install(self)?;
        let pack = self.ws.pack().clone();
        let mut cache = start_cache().lock().ok()?;
        cache
            .entry(install.clone())
            .or_insert_with(|| pack.start_data(&install).map(Arc::from))
            .clone()
    }

    fn game_nodes(&mut self, rel: &Path) -> Option<Arc<Vec<PdxNode>>> {
        let path = SetupHost::install(self)?.join(rel);
        let mut cache = nodes_cache().lock().ok()?;
        cache
            .entry(path.clone())
            .or_insert_with(|| {
                let bytes = std::fs::read(&path).ok()?;
                let text = String::from_utf8_lossy(&bytes);
                let text = text.trim_start_matches('\u{feff}');
                let (nodes, _) = march_pdx::reader::read_script(text, march_diagnostics::FileId(0));
                Some(Arc::new(nodes))
            })
            .clone()
    }

    fn game_objects(&self, kind: &str) -> Vec<GameObject> {
        self.ws
            .latest_check()
            .and_then(|s| s.game.clone())
            .and_then(|g| g.objects.get(kind).cloned())
            .unwrap_or_default()
    }

    fn decls(&self) -> Vec<DeclInfo> {
        self.ws.decls()
    }

    fn pack(&self) -> Option<&dyn GamePack> {
        Some(self.ws.pack().as_ref())
    }

    fn install(&self) -> Option<PathBuf> {
        self.sprites
            .game_dir()
            .map(Path::to_owned)
            .or_else(|| self.ws.pack().detect_install())
    }

    fn project_root(&self) -> Option<PathBuf> {
        Some(self.ws.root().to_owned())
    }

    fn sprite(&mut self, ctx: &egui::Context, name: &str) -> Option<egui::TextureHandle> {
        let tex = self.sprites.texture(ctx, name);
        (!self.sprites.is_missing(name)).then_some(tex)
    }

    fn request_pick(&mut self, req: PickRequest) {
        self.picker.request(req);
    }

    fn select(&mut self, decl: DeclPath) {
        *self.selection = Selection::Decl(decl);
    }

    fn army_ui(&mut self, ui: &mut egui::Ui, army: &mut ArmyView) {
        army.ui(ui, self);
    }
}
