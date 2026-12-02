//! The visual focus tree editor (track 5): a custom-drawn canvas showing a
//! tree exactly as the game pack lays it out, with editing gestures that
//! become `march_edit::EditOp`s.
//!
//! - [`model`]: the tree from the latest check plus the pack's preview
//!   (positions = the generated `x`/`y`).
//! - [`edits`]: gestures → `EditOp`s (also patching the model at once).
//! - [`canvas`]: drawing and input; [`camera`]: eased pan/zoom;
//!   [`style`]: per-theme look.
//! - [`host`]: what the editor needs from the Studio ([`FocusHost`]).

pub mod camera;
pub mod canvas;
pub mod edits;
pub mod host;
pub mod model;
pub mod refexpr;
pub mod style;
pub mod target;

pub use canvas::{Action, Canvas, IconSource, NoIcons};
pub use host::FocusHost;

use march_edit::{DeclPath, EditOp};
use march_studio_ui::{Selection, StudioCtx};
use model::TreeModel;
use style::CanvasStyle;

/// How long to wait for a check that includes our own edit before taking
/// whatever check is newest.
const CHECK_PATIENCE: f64 = 3.0;

pub struct FocusTreeView {
    pub tree: DeclPath,
    canvas: Canvas,
    model: Option<TreeModel>,
    /// Version of the check the model was built from.
    seen: Option<u64>,
    /// After our edits: the document version they produced, and when.
    waiting_for: Option<(u64, f64)>,
    /// The selection we last told the Studio about.
    told: Option<Selection>,
    message: Option<String>,
}

impl FocusTreeView {
    pub fn new(tree: DeclPath) -> Self {
        FocusTreeView {
            tree,
            canvas: Canvas::new(),
            model: None,
            seen: None,
            waiting_for: None,
            told: None,
            message: None,
        }
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, cx: &mut StudioCtx) {
        self.show(ui, cx);
    }

    pub fn model(&self) -> Option<&TreeModel> {
        self.model.as_ref()
    }

    pub fn canvas(&self) -> &Canvas {
        &self.canvas
    }

    pub fn canvas_mut(&mut self) -> &mut Canvas {
        &mut self.canvas
    }

    /// The editor against any host.
    pub fn show(&mut self, ui: &mut egui::Ui, host: &mut dyn FocusHost) {
        let now = ui.input(|i| i.time);
        self.refresh(host, now);
        let style = CanvasStyle::for_theme(host.theme());
        let Some(model) = &self.model else {
            let text = self
                .message
                .clone()
                .unwrap_or_else(|| "Checking the project…".into());
            let (rect, _) = ui.allocate_exact_size(ui.available_size(), egui::Sense::hover());
            ui.painter().rect_filled(rect, 0.0, style.background);
            ui.painter().text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                text,
                egui::FontId::proportional(15.0),
                style.text_muted,
            );
            return;
        };
        // Follow selections made elsewhere (the Hierarchy).
        let outside = host.selection();
        if self.told.as_ref() != Some(&outside) {
            match &outside {
                Selection::Decl(p) => {
                    let hit = model.nodes.iter().find(|n| n.decl.as_ref() == Some(p));
                    self.canvas.select_from_outside(hit.map(|n| n.id.as_str()));
                }
                _ => self.canvas.select_from_outside(None),
            }
            self.told = Some(outside);
        }
        // The tree's country, under the title.
        self.canvas.target = host.tree_target(&self.tree).map(|t| t.0);
        let actions = self.canvas.show(ui, model, host.icons(), &style);
        // Moving a focus: its automatic position, once, for the hint line.
        if let Some(id) = self.canvas.dragged_focus().map(str::to_owned)
            && self.canvas.move_base.as_ref().is_none_or(|(b, _)| *b != id)
            && let Some(i) = model.find(&id)
            && let Ok(base) = model.base_positions(&*host.pack(), &[i])
        {
            self.canvas.move_base = base.get(&id).map(|p| (id, *p));
        }
        for a in actions {
            self.perform(a, host, now);
        }
    }

    fn refresh(&mut self, host: &mut dyn FocusHost, now: f64) {
        let Some((version, out)) = host.latest_check() else {
            return;
        };
        if self.model.is_some() && self.seen == Some(version) {
            return;
        }
        if let Some((want, since)) = self.waiting_for
            && version < want
            && now - since < CHECK_PATIENCE
        {
            return;
        }
        self.waiting_for = None;
        let pack = host.pack();
        match TreeModel::build(&self.tree, &out, &host.decls(), &*pack) {
            Ok(m) => {
                self.model = Some(m);
                self.message = None;
            }
            Err(e) => {
                if self.model.is_none() {
                    self.message = Some(e);
                }
            }
        }
        self.seen = Some(version);
    }

    fn select(&mut self, host: &mut dyn FocusHost, ids: &[String]) {
        let Some(model) = &self.model else { return };
        let sel = match ids.first().and_then(|id| model.find(id)) {
            None => Selection::Decl(self.tree.clone()),
            Some(i) => match &model.nodes[i].decl {
                Some(d) if !model.nodes[i].read_only => Selection::Decl(d.clone()),
                _ => Selection::None,
            },
        };
        self.told = Some(sel.clone());
        host.set_selection(sel);
    }

    fn perform(&mut self, action: Action, host: &mut dyn FocusHost, now: f64) {
        if let Action::Select(ids) = &action {
            self.select(host, ids);
            return;
        }
        if action == Action::PickTarget {
            if let Some((_, t)) = host.tree_target(&self.tree) {
                host.request_pick(t.request());
            }
            return;
        }
        let pack = host.pack();
        let Some(model) = &mut self.model else { return };
        let idx = |m: &TreeModel, id: &str| m.find(id).ok_or_else(|| format!("`{id}` is gone"));
        let result: Result<Vec<EditOp>, String> = (|| match action {
            Action::Select(_) | Action::PickTarget => Ok(Vec::new()),
            Action::Move(moves) => {
                let moves = moves
                    .iter()
                    .map(|(id, c)| Ok((idx(model, id)?, *c)))
                    .collect::<Result<Vec<_>, String>>()?;
                edits::move_to(model, &*pack, &moves)
            }
            Action::Anchor { id, anchor, target } => {
                let (i, t) = (idx(model, &id)?, idx(model, &target)?);
                Ok(vec![edits::anchor(model, &*pack, i, anchor, t)?])
            }
            Action::Pin(id) => Ok(vec![edits::pin_here(model, &*pack, idx(model, &id)?)?]),
            Action::ClearLayout(id) => {
                Ok(vec![edits::clear_layout(model, &*pack, idx(model, &id)?)?])
            }
            Action::AddPrerequisite { child, parent, or } => {
                let (c, p) = (idx(model, &child)?, idx(model, &parent)?);
                Ok(vec![edits::add_prerequisite(model, &*pack, c, p, or)?])
            }
            Action::RemovePrerequisite { child, parent } => {
                let (c, p) = (idx(model, &child)?, idx(model, &parent)?);
                Ok(vec![edits::remove_prerequisite(model, &*pack, c, p)?])
            }
            Action::SetExclusive(a, b) => {
                let (a, b) = (idx(model, &a)?, idx(model, &b)?);
                Ok(vec![edits::set_exclusive(model, &*pack, a, b)?])
            }
            Action::RemoveExclusive(a, b) => {
                let (a, b) = (idx(model, &a)?, idx(model, &b)?);
                edits::remove_exclusive(model, &*pack, a, b)
            }
            Action::NewFocus { name, cell } => {
                Ok(vec![edits::new_focus(model, &*pack, &name, cell)?])
            }
            Action::Delete(ids) => {
                let mut ops = Vec::new();
                for id in ids {
                    let i = idx(model, &id)?;
                    ops.extend(edits::delete_focus(model, &*pack, i)?);
                }
                Ok(ops)
            }
            Action::GoToSource(id) => {
                let i = idx(model, &id)?;
                if let Some(src) = &model.nodes[i].source {
                    host.set_selection(Selection::File(src.clone()));
                }
                Ok(Vec::new())
            }
        })();
        let ops = match result {
            Ok(ops) => ops,
            Err(e) => {
                host.error(e);
                return;
            }
        };
        if ops.is_empty() {
            return;
        }
        // A new focus becomes the selection.
        let new_name = ops.iter().find_map(|op| match op {
            EditOp::AddDecl { text, .. } => Some(text.clone()),
            _ => None,
        });
        for op in ops {
            if let Err(e) = host.apply(op) {
                host.error(host::describe(&e));
                // Our optimistic model is wrong now: rebuild from the latest
                // check right away.
                self.seen = None;
                self.waiting_for = None;
                host.request_check();
                return;
            }
        }
        host.request_check();
        let file = self.tree.file.clone();
        self.waiting_for = host.doc_version(&file).map(|v| (v, now));
        if new_name.is_some()
            && let Some(m) = &self.model
            && let Some(n) = m.nodes.last()
        {
            let id = n.id.clone();
            self.canvas.selected = vec![id.clone()];
            self.select(host, &[id]);
        }
    }
}
