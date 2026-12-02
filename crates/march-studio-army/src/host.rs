//! What the army view needs from the Studio, as a trait: the real
//! [`StudioCtx`] implements it, tests and screenshot runs use fakes.

use crate::syntax;
use march_diagnostics::FileId;
use march_edit::{DeclPath, EditOp};
use march_gamepack::GameData;
use march_gamepack::army::ArmyCatalog;
use march_gamepack::start::{ArmyStart, CountryStart, Date, DlcSet};
use march_studio_ui::maplit::Names;
use march_studio_ui::places::PlaceLookup;
use march_studio_ui::{Highlight, PickRequest, Picked, Selection, StudioCtx};
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub trait ArmyHost {
    /// Current (possibly unsaved) text of a project-relative file.
    fn source(&self, file: &Path) -> Option<String>;
    /// Applies an edit; failures are reported to the user by the host.
    fn apply(&mut self, op: EditOp);
    /// The game data of the latest check (names of places), if any.
    fn game(&self) -> Option<Arc<GameData>>;
    /// The game's sub-units and equipment (`None` without a game).
    fn catalog(&mut self) -> Option<Arc<ArmyCatalog>>;
    /// Country `tag`'s start in the game's own files (all DLC, first
    /// bookmark), if the pack can read it.
    fn game_start(&mut self, tag: &str) -> Option<CountryStart>;
    /// MARCH text of the game's army of `tag` (`army { … }`), for "Edit
    /// the army". Default: written from [`ArmyHost::game_start`]'s army.
    fn import_army(&mut self, tag: &str) -> Option<String> {
        let army = self.game_start(tag)?.army?;
        Some(syntax::army_text(&army, ""))
    }
    /// The texture of a sprite; `None` when it cannot be found (the view
    /// draws a generic glyph).
    fn sprite(&mut self, ctx: &egui::Context, name: &str) -> Option<egui::TextureHandle>;
    /// Opens the map picker (the Studio applies the pick's edits).
    fn request_pick(&mut self, req: PickRequest);
    /// "Show on map": highlights `provinces` on the Map tab in Army mode
    /// for setup `decl`.
    fn show_on_map(&mut self, ctx: &egui::Context, decl: &DeclPath, provinces: Vec<u32>);
    /// Selects something (the Inspector follows).
    fn select(&mut self, selection: Selection) {
        let _ = selection;
    }
    /// Whether `decl` names a declaration of the project (one the
    /// Inspector can show).
    fn resolves(&self, decl: &DeclPath) -> bool {
        let _ = decl;
        false
    }
    /// Tells the user something went wrong.
    fn error(&mut self, message: String);
    /// The live check's findings in `file` (the army's E1340–E1344 among
    /// them). Default: none.
    fn diagnostics(&self, file: &Path) -> Vec<march_diagnostics::Diagnostic> {
        let _ = file;
        Vec::new()
    }
}

/// Names of places: the loaded map and the game data.
pub struct Places {
    pub lookup: PlaceLookup,
    pub names: Arc<Names>,
}

impl Places {
    pub fn new(ctx: &egui::Context, game: Option<&Arc<GameData>>) -> Places {
        Places {
            lookup: PlaceLookup::from_ctx(ctx, game),
            names: Names::cached(game),
        }
    }

    /// A province as a person reads it: its own name (a victory point),
    /// else its state's, else `Province 6446`.
    pub fn province(&self, id: u32) -> String {
        if let Some(n) = self.names.province(id) {
            return n.to_owned();
        }
        self.lookup
            .name(&march_studio_ui::PickedItem::Province(id))
            .unwrap_or_else(|| format!("Province {id}"))
    }

    pub fn state(&self, id: u32) -> String {
        self.lookup
            .state_name(id)
            .unwrap_or_else(|| format!("State {id}"))
    }

    pub fn country(&self, tag: &str) -> String {
        self.lookup
            .country_name(tag)
            .unwrap_or_else(|| tag.to_owned())
    }
}

/// The game's country start read through the pack's start data.
/// The start the army editor shows and imports (the first bookmark).
pub const START: Date = Date(1936, 1, 1);

pub fn read_game_start(
    pack: &dyn march_gamepack::GamePack,
    install: &Path,
    tag: &str,
) -> Option<CountryStart> {
    let sd = pack.start_data(install)?;
    let rel = sd.country_file(tag)?;
    let bytes = std::fs::read(install.join(rel)).ok()?;
    let text = String::from_utf8_lossy(&bytes);
    let nodes = march_pdx::reader::read_script(&text, FileId(0)).0;
    let at = sd.bookmarks().first().map_or(Date(1936, 1, 1), |b| b.date);
    Some(sd.read_country(&nodes, at, &DlcSet::all(&sd.dlcs())))
}

/// The army of a country start, if it has one.
pub fn army_of(start: Option<&CountryStart>) -> Option<&ArmyStart> {
    start.and_then(|s| s.army.as_ref())
}

fn install_of(cx: &StudioCtx<'_>) -> Option<PathBuf> {
    cx.sprites
        .game_dir()
        .map(Path::to_path_buf)
        .or_else(|| cx.ws.pack().detect_install())
}

impl ArmyHost for StudioCtx<'_> {
    fn source(&self, file: &Path) -> Option<String> {
        self.ws.document(file).map(|d| d.text.clone())
    }

    fn apply(&mut self, op: EditOp) {
        if let Err(e) = self.ws.apply(op) {
            self.toasts.error(e.to_string());
        }
    }

    fn game(&self) -> Option<Arc<GameData>> {
        self.ws.latest_check().and_then(|s| s.game.clone())
    }

    fn catalog(&mut self) -> Option<Arc<ArmyCatalog>> {
        let install = install_of(self)?;
        self.ws.pack().visuals()?.army_catalog(Some(&install))
    }

    fn game_start(&mut self, tag: &str) -> Option<CountryStart> {
        let install = install_of(self)?;
        let pack = self.ws.pack();
        let mut start = read_game_start(pack.as_ref(), &install, tag);
        if start.as_ref().is_none_or(|s| s.army.is_none()) {
            let army = pack.army_start(&install, tag, START)?;
            start.get_or_insert_with(CountryStart::default).army = Some(army);
        }
        start
    }

    fn import_army(&mut self, tag: &str) -> Option<String> {
        let install = install_of(self)?;
        if let Some(text) = self.ws.pack().import_army(&install, tag, START) {
            return Some(text);
        }
        let army = self.game_start(tag)?.army?;
        Some(syntax::army_text(&army, ""))
    }

    fn sprite(&mut self, ctx: &egui::Context, name: &str) -> Option<egui::TextureHandle> {
        let tex = self.sprites.texture(ctx, name);
        (!self.sprites.is_missing(name)).then_some(tex)
    }

    fn request_pick(&mut self, req: PickRequest) {
        self.picker.request(req);
    }

    fn show_on_map(&mut self, ctx: &egui::Context, decl: &DeclPath, provinces: Vec<u32>) {
        crate::shared::request_army_mode(ctx, decl);
        if !provinces.is_empty() {
            self.highlight
                .set(Some(Highlight::new(Picked::Provinces(provinces))));
        }
        self.highlight.show_on_map();
    }

    fn select(&mut self, selection: Selection) {
        *self.selection = selection;
    }

    fn resolves(&self, decl: &DeclPath) -> bool {
        self.ws.decl(decl).is_some()
    }

    fn error(&mut self, message: String) {
        self.toasts.error(message);
    }

    fn diagnostics(&self, file: &Path) -> Vec<march_diagnostics::Diagnostic> {
        let Some(snap) = self.ws.latest_check() else {
            return Vec::new();
        };
        snap.diagnostics
            .iter()
            .filter(|(p, _)| p == file || self.ws.root().join(p) == file)
            .map(|(_, d)| d.clone())
            .collect()
    }
}
