//! What the focus editor needs from the Studio, as a trait: implemented
//! for [`StudioCtx`], faked in tests.

use crate::canvas::IconSource;
use crate::target::TreeTarget;
use egui::{Context, TextureHandle};
use march_edit::{DeclInfo, DeclPath, EditError, EditOp};
use march_gamepack::GamePack;
use march_sema::CheckOutput;
use march_studio_ui::PickRequest;
use march_studio_ui::{Selection, SpriteCache, StudioCtx, ThemeKind};
use std::path::Path;
use std::sync::Arc;

pub trait FocusHost {
    fn pack(&self) -> Arc<dyn GamePack>;
    /// The latest finished check: its version and output.
    fn latest_check(&self) -> Option<(u64, Arc<CheckOutput>)>;
    fn decls(&self) -> Vec<DeclInfo>;
    /// Version of an open document (after our edits).
    fn doc_version(&self, file: &Path) -> Option<u64>;
    fn apply(&mut self, op: EditOp) -> Result<(), EditError>;
    fn request_check(&mut self);
    fn selection(&self) -> Selection;
    fn set_selection(&mut self, selection: Selection);
    fn theme(&self) -> ThemeKind;
    fn icons(&mut self) -> &mut dyn IconSource;
    fn error(&mut self, message: String);
    /// The country `tree` is for, with its chip text (`BEL · Belgium`);
    /// `None`: no chip.
    fn tree_target(&self, tree: &DeclPath) -> Option<(String, TreeTarget)> {
        let _ = tree;
        None
    }
    /// Opens the map picker (the Studio applies the pick's edits).
    fn request_pick(&mut self, req: PickRequest) {
        let _ = req;
    }
}

impl IconSource for SpriteCache {
    fn icon(&mut self, ctx: &Context, sprite: &str) -> Option<TextureHandle> {
        Some(self.texture(ctx, sprite))
    }
}

impl FocusHost for StudioCtx<'_> {
    fn pack(&self) -> Arc<dyn GamePack> {
        self.ws.pack().clone()
    }
    fn latest_check(&self) -> Option<(u64, Arc<CheckOutput>)> {
        let snap = self.ws.latest_check()?;
        Some((snap.version, snap.output.clone()?))
    }
    fn decls(&self) -> Vec<DeclInfo> {
        self.ws.decls()
    }
    fn doc_version(&self, file: &Path) -> Option<u64> {
        self.ws.document(file).map(|d| d.version)
    }
    fn apply(&mut self, op: EditOp) -> Result<(), EditError> {
        self.ws.apply(op)
    }
    fn request_check(&mut self) {
        self.ws.request_check();
    }
    fn selection(&self) -> Selection {
        self.selection.clone()
    }
    fn set_selection(&mut self, selection: Selection) {
        *self.selection = selection;
    }
    fn theme(&self) -> ThemeKind {
        self.theme.kind
    }
    fn icons(&mut self) -> &mut dyn IconSource {
        self.sprites
    }
    fn error(&mut self, message: String) {
        self.toasts.error(message);
    }
    fn tree_target(&self, tree: &DeclPath) -> Option<(String, TreeTarget)> {
        crate::target::of_workspace(self.ws, tree)
    }
    fn request_pick(&mut self, req: PickRequest) {
        self.picker.request(req);
    }
}

/// A readable message for an edit that failed.
pub fn describe(e: &EditError) -> String {
    match e {
        EditError::NotFound(p) => format!(
            "`{}` is no longer in {}",
            p.segments.last().map_or("?", |s| s.1.as_str()),
            p.file.display()
        ),
        EditError::Broken { file, message } => format!(
            "{} has syntax errors, fix them first: {message}",
            file.display()
        ),
        EditError::Invalid(m) => m.clone(),
        EditError::Io(m) => format!("could not write: {m}"),
    }
}
