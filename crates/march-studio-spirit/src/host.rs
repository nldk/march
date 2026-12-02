//! What the spirit view needs from the Studio, as a trait: the real
//! [`StudioCtx`] implements it, tests and screenshot runs use fakes.

use march_edit::{DeclPath, EditOp};
use march_gamepack::GamePack;
use march_sema::CheckOutput;
use march_studio_inspector::model::catalog::Template;
use march_studio_inspector::model::rows::Mode;
use march_studio_inspector::ui::lists::{ListEnv, add_menu, block_list};
use march_studio_inspector::{ConditionList, StudioEnv};
use march_studio_ui::{Selection, StudioCtx};
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub trait SpiritHost {
    /// Current (possibly unsaved) text of a project-relative file.
    fn source(&self, file: &Path) -> Option<&str>;
    /// The latest finished check, if any.
    fn check(&self) -> Option<Arc<CheckOutput>>;
    /// Applies an edit; failures are reported to the user by the host.
    fn apply(&mut self, op: EditOp);
    /// Selects a declaration (Hierarchy, Inspector, scene tabs follow).
    fn select(&mut self, decl: DeclPath);
    fn pack(&self) -> Option<&dyn GamePack>;
    /// The installed game folder, if known.
    fn install(&self) -> Option<PathBuf>;
    /// The project folder (the mod's own icons are below `icons/`).
    fn project_root(&self) -> Option<PathBuf>;
    /// The texture of a sprite (GFX name or image path relative to the
    /// project); `None` when it cannot be found (the view draws its own
    /// fallback).
    fn sprite(&mut self, ctx: &egui::Context, name: &str) -> Option<egui::TextureHandle>;
    /// The game's sprite names starting with `prefix`, sorted.
    fn sprite_names(&mut self, prefix: &str) -> Vec<String>;
    /// The visual effect (or modifier) list over block `block` of `decl`
    /// (`source`: its current statements).
    fn effect_list(&mut self, ui: &mut egui::Ui, decl: &DeclPath, block: &str, source: &str);
    /// The visual condition list over clause `clause` of `decl`.
    fn condition_list(&mut self, ui: &mut egui::Ui, decl: &DeclPath, clause: &str, source: &str);
    /// The Inspector's grouped, searchable modifier picker behind a
    /// `label` button (`"+ …"`: a compact link). Returns the statement of
    /// the modifier picked this frame (`stability = 0%`).
    fn modifier_menu(&mut self, ui: &mut egui::Ui, id: egui::Id, label: &str) -> Option<String> {
        let _ = (ui, id, label);
        None
    }
}

impl SpiritHost for StudioCtx<'_> {
    fn source(&self, file: &Path) -> Option<&str> {
        self.ws.document(file).map(|d| d.text.as_str())
    }

    fn check(&self) -> Option<Arc<CheckOutput>> {
        self.ws.latest_check().and_then(|s| s.output.clone())
    }

    fn apply(&mut self, op: EditOp) {
        if let Err(e) = self.ws.apply(op) {
            let msg = match e {
                march_edit::EditError::NotFound(p) => format!(
                    "{} was not found (changed on disk?)",
                    p.segments.last().map_or("declaration", |s| s.1.as_str())
                ),
                march_edit::EditError::Broken { file, message } => {
                    format!("{} has errors: {message}", file.display())
                }
                march_edit::EditError::Invalid(m) | march_edit::EditError::Io(m) => m,
            };
            self.toasts.error(msg);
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
            .map(Path::to_path_buf)
            .or_else(|| self.ws.pack().detect_install())
    }

    fn project_root(&self) -> Option<PathBuf> {
        Some(self.ws.root().to_path_buf())
    }

    fn sprite(&mut self, ctx: &egui::Context, name: &str) -> Option<egui::TextureHandle> {
        let tex = self.sprites.texture(ctx, name);
        (!self.sprites.is_missing(name)).then_some(tex)
    }

    fn sprite_names(&mut self, prefix: &str) -> Vec<String> {
        let names = self.sprites.sprite_names(prefix);
        // The game's own: the mod's build output lists its icons too.
        names
            .into_iter()
            .filter(|n| self.sprites.resolve(n).is_some_and(|d| !d.from_mod))
            .collect()
    }

    fn effect_list(&mut self, ui: &mut egui::Ui, decl: &DeclPath, block: &str, _source: &str) {
        // The block's kind from the schema: modifier blocks get the
        // modifier rows and picker, effect blocks the effect rows.
        block_list(ui, &mut StudioEnv::new(self), decl, block, None);
    }

    fn condition_list(&mut self, ui: &mut egui::Ui, decl: &DeclPath, clause: &str, _source: &str) {
        ConditionList::ui(ui, self, decl, clause);
    }

    fn modifier_menu(&mut self, ui: &mut egui::Ui, id: egui::Id, label: &str) -> Option<String> {
        let env = StudioEnv::new(self);
        let le = ListEnv::new(ui, &env, false);
        match add_menu(ui, &le, id, Mode::Modifier, None, label)? {
            Template::Text(t) => Some(t),
            Template::Code => None,
        }
    }
}
