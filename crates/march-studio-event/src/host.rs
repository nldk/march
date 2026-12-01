//! What the event view needs from the Studio, as a trait: the real
//! [`StudioCtx`] implements it, tests and screenshot runs use fakes.

use march_edit::{DeclPath, EditOp};
use march_gamepack::GamePack;
use march_sema::CheckOutput;
use march_studio_inspector::{ConditionList, EffectList};
use march_studio_ui::{Selection, StudioCtx};
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub trait EventHost {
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
    /// The texture of a sprite (GFX name or image path); `None` when the
    /// sprite cannot be found (the view draws its own fallback).
    fn sprite(&mut self, ctx: &egui::Context, name: &str) -> Option<egui::TextureHandle>;
    /// The visual effect list over block `block` of `decl` (`source`: its
    /// current statements).
    fn effect_list(&mut self, ui: &mut egui::Ui, decl: &DeclPath, block: &str, source: &str);
    /// The visual condition list over clause `clause` of `decl`.
    fn condition_list(&mut self, ui: &mut egui::Ui, decl: &DeclPath, clause: &str, source: &str);
}

/// A sprite name no game or mod has: what `SpriteCache` returns for it is
/// its placeholder.
const PROBE: &str = "\u{1}march-studio/missing-sprite-probe";

impl EventHost for StudioCtx<'_> {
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
        self.ws.pack().detect_install()
    }

    fn sprite(&mut self, ctx: &egui::Context, name: &str) -> Option<egui::TextureHandle> {
        let placeholder = self.sprites.texture(ctx, PROBE);
        let tex = self.sprites.texture(ctx, name);
        (tex.id() != placeholder.id() && tex.size() != placeholder.size()).then_some(tex)
    }

    fn effect_list(&mut self, ui: &mut egui::Ui, decl: &DeclPath, block: &str, _source: &str) {
        EffectList::ui(ui, self, decl, block);
    }

    fn condition_list(&mut self, ui: &mut egui::Ui, decl: &DeclPath, clause: &str, _source: &str) {
        ConditionList::ui(ui, self, decl, clause);
    }
}
