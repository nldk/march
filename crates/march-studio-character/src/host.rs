//! What the character view needs from the Studio, as a trait: the real
//! [`StudioCtx`] implements it, tests and screenshot runs use fakes.

use march_edit::{DeclInfo, DeclPath, EditOp};
use march_gamepack::{GameData, GamePack};
use march_sema::CheckOutput;
use march_studio_inspector::model::source::Schemas;
use march_studio_inspector::{ConditionList, EffectList, StudioEnv};
use march_studio_ui::{PickRequest, Selection, StudioCtx};
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub trait CharacterHost {
    /// Current (possibly unsaved) text of a project-relative file.
    fn source(&self, file: &Path) -> Option<String>;
    /// The latest finished check, if any.
    fn check(&self) -> Option<Arc<CheckOutput>>;
    /// The game data of the latest check (empty without an install).
    fn game(&self) -> Option<Arc<GameData>>;
    /// Construct schemas by keyword (the check's, else the pack's).
    fn schemas(&mut self) -> Arc<Schemas>;
    /// Declarations of the project (for the mod's own traits).
    fn decls(&self) -> Vec<DeclInfo>;
    /// Applies an edit; failures are reported to the user by the host.
    fn apply(&mut self, op: EditOp);
    /// Selects a declaration (Hierarchy, Inspector, scene tabs follow).
    fn select(&mut self, decl: DeclPath);
    fn pack(&self) -> Option<&dyn GamePack>;
    /// The installed game folder, if known.
    fn install(&self) -> Option<PathBuf>;
    /// The project folder (portraits are copied into its `icons/`).
    fn project_root(&self) -> Option<PathBuf>;
    /// The texture of a sprite (GFX name, or an image path relative to the
    /// project); `None` when it cannot be found (the view draws its own
    /// placeholder).
    fn sprite(&mut self, ctx: &egui::Context, name: &str) -> Option<egui::TextureHandle>;
    /// The visual condition list over clause `clause` of `decl` (`source`:
    /// its current expression).
    fn condition_list(&mut self, ui: &mut egui::Ui, decl: &DeclPath, clause: &str, source: &str);
    /// The visual effect list over block `block` of `decl`.
    fn effect_list(&mut self, ui: &mut egui::Ui, decl: &DeclPath, block: &str, source: &str);
    /// Tells the user something went wrong.
    fn error(&mut self, message: String);
    /// Opens the map picker (the Studio applies the pick's edits).
    fn request_pick(&mut self, req: PickRequest) {
        let _ = req;
    }
    /// Display name of a country tag (`BEL` → `Belgium`), if known.
    fn country_name(&self, tag: &str) -> Option<String> {
        self.game()?
            .objects
            .get("Country")?
            .iter()
            .find(|c| c.id == tag)
            .map(|c| c.name.clone())
            .filter(|n| !n.is_empty() && n != tag)
    }
}

impl CharacterHost for StudioCtx<'_> {
    fn source(&self, file: &Path) -> Option<String> {
        self.ws.document(file).map(|d| d.text.clone())
    }

    fn check(&self) -> Option<Arc<CheckOutput>> {
        self.ws.latest_check().and_then(|s| s.output.clone())
    }

    fn game(&self) -> Option<Arc<GameData>> {
        self.ws.latest_check().and_then(|s| s.game.clone())
    }

    fn schemas(&mut self) -> Arc<Schemas> {
        use march_studio_inspector::InspectorEnv;
        StudioEnv::new(self).schemas()
    }

    fn decls(&self) -> Vec<DeclInfo> {
        self.ws.decls()
    }

    fn apply(&mut self, op: EditOp) {
        match self.ws.apply(op) {
            Ok(()) => self.ws.request_check(),
            Err(e) => self.toasts.error(e.to_string()),
        }
    }

    fn select(&mut self, decl: DeclPath) {
        *self.selection = Selection::Decl(decl);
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

    fn condition_list(&mut self, ui: &mut egui::Ui, decl: &DeclPath, clause: &str, _: &str) {
        ConditionList::ui(ui, self, decl, clause);
    }

    fn effect_list(&mut self, ui: &mut egui::Ui, decl: &DeclPath, block: &str, _: &str) {
        EffectList::ui(ui, self, decl, block);
    }

    fn error(&mut self, message: String) {
        self.toasts.error(message);
    }

    fn request_pick(&mut self, req: PickRequest) {
        self.picker.request(req);
    }
}
