//! Where the shell meets the crates of the other Studio tracks. The
//! document model (track 1), theme/fonts/toasts (track 2), the focus tree
//! editor (track 5), the event editor (track 6) and the Inspector (track 4)
//! are the real crates.
//! The rest of the shell only uses these names.

use crate::layout::SceneKind;
use march_edit::DeclPath;
use march_studio_ui::{Selection, SpriteCache, StudioCtx, Theme, ThemeKind};
use std::collections::HashMap;

/// The document model (Studio track 1).
pub use march_edit::Workspace;

/// Toasts (Studio track 2).
pub use march_studio_ui::Toasts;

/// Applies a theme to the whole UI (Studio track 2).
pub fn apply_theme(ctx: &egui::Context, kind: ThemeKind) {
    Theme::get(kind).apply(ctx);
}

/// Installs the UI, code and icon fonts (Studio track 2).
pub fn install_fonts(ctx: &egui::Context) {
    march_studio_ui::install_fonts(ctx);
}

/// What a view gets: the fields of `march_studio_ui::StudioCtx`.
pub struct ViewCx<'a> {
    pub ws: &'a mut Workspace,
    pub selection: &'a mut Selection,
    pub theme: &'a Theme,
    pub sprites: &'a mut SpriteCache,
    pub toasts: &'a mut Toasts,
    pub picker: &'a mut march_studio_ui::Picker,
    pub highlight: &'a mut march_studio_ui::MapHighlight,
}

impl ViewCx<'_> {
    pub fn studio_ctx(&mut self) -> StudioCtx<'_> {
        StudioCtx {
            ws: self.ws,
            selection: self.selection,
            theme: self.theme,
            sprites: self.sprites,
            toasts: self.toasts,
            picker: self.picker,
            highlight: self.highlight,
        }
    }
}

type Inspector = march_studio_inspector::Inspector;

/// The Inspector and the scene views (Studio tracks 4–6), with the state
/// of each open scene tab.
#[derive(Default)]
pub struct Views {
    inspector: Inspector,
    trees: HashMap<DeclPath, march_studio_focus::FocusTreeView>,
    events: HashMap<DeclPath, march_studio_event::EventView>,
    decisions: HashMap<DeclPath, march_studio_decision::DecisionView>,
    spirits: HashMap<DeclPath, march_studio_spirit::SpiritView>,
    characters: HashMap<DeclPath, march_studio_character::CharacterView>,
    setups: HashMap<DeclPath, march_studio_setup::CountrySetupView>,
    /// Views that panicked, with the message (see `guarded`).
    failed: HashMap<DeclPath, String>,
    inspector_failed: Option<String>,
}

/// Runs a view's `ui`; a panic in it is caught and returned as a message,
/// so one failing editor shows an error instead of closing the Studio
/// (and losing unsaved edits).
fn guarded(ui: &mut egui::Ui, f: impl FnOnce(&mut egui::Ui)) -> Result<(), String> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(ui))).map_err(|e| {
        e.downcast_ref::<&str>()
            .map(|s| s.to_string())
            .or_else(|| e.downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "unknown error".to_owned())
    })
}

/// What a failed view shows instead: the error and the declaration's code.
fn failed_ui(ui: &mut egui::Ui, ws: &Workspace, decl: Option<&DeclPath>, error: &str) {
    ui.horizontal(|ui| {
        ui.label(
            egui::RichText::new(crate::icons::WARNING_CIRCLE)
                .size(18.0)
                .color(ui.visuals().error_fg_color),
        );
        ui.label(egui::RichText::new("This editor stopped with an error").strong());
    });
    ui.label(egui::RichText::new(error).color(crate::kit::weak(ui)));
    if let Some(info) = decl.and_then(|d| ws.decls().into_iter().find(|i| &i.path == d)) {
        let text = ws
            .document(&info.path.file)
            .and_then(|d| d.text.get(info.span.start as usize..info.span.end as usize))
            .unwrap_or_default()
            .to_owned();
        ui.add_space(6.0);
        egui::ScrollArea::both().show(ui, |ui| crate::kit::code_view(ui, &text));
    }
}

impl Views {
    pub fn inspector_ui(&mut self, ui: &mut egui::Ui, cx: &mut ViewCx<'_>) {
        if let Some(error) = &self.inspector_failed {
            let decl = match &*cx.selection {
                Selection::Decl(d) => Some(d.clone()),
                _ => None,
            };
            failed_ui(ui, cx.ws, decl.as_ref(), error);
            return;
        }
        let inspector = &mut self.inspector;
        let result = guarded(ui, |ui| inspector.ui(ui, &mut cx.studio_ctx()));
        self.inspector_failed = result.err();
    }

    /// The visual editor for `decl` (focus tree, event or decision category).
    pub fn scene_ui(
        &mut self,
        ui: &mut egui::Ui,
        cx: &mut ViewCx<'_>,
        kind: SceneKind,
        decl: &DeclPath,
    ) {
        if let Some(error) = self.failed.get(decl) {
            failed_ui(ui, cx.ws, Some(decl), error);
            return;
        }
        let (trees, events, decisions, spirits, characters, setups) = (
            &mut self.trees,
            &mut self.events,
            &mut self.decisions,
            &mut self.spirits,
            &mut self.characters,
            &mut self.setups,
        );
        let result = guarded(ui, |ui| {
            let mut sc = cx.studio_ctx();
            match kind {
                SceneKind::FocusTree => trees
                    .entry(decl.clone())
                    .or_insert_with(|| march_studio_focus::FocusTreeView::new(decl.clone()))
                    .ui(ui, &mut sc),
                SceneKind::Event => events
                    .entry(decl.clone())
                    .or_insert_with(|| march_studio_event::EventView::new(decl.clone()))
                    .ui(ui, &mut sc),
                SceneKind::DecisionCategory => decisions
                    .entry(decl.clone())
                    .or_insert_with(|| march_studio_decision::DecisionView::new(decl.clone()))
                    .ui(ui, &mut sc),
                SceneKind::Spirit => spirits
                    .entry(decl.clone())
                    .or_insert_with(|| march_studio_spirit::SpiritView::new(decl.clone()))
                    .ui(ui, &mut sc),
                SceneKind::Character => characters
                    .entry(decl.clone())
                    .or_insert_with(|| march_studio_character::CharacterView::new(decl.clone()))
                    .ui(ui, &mut sc),
                SceneKind::CountrySetup => setups
                    .entry(decl.clone())
                    .or_insert_with(|| march_studio_setup::CountrySetupView::new(decl.clone()))
                    .ui(ui, &mut sc),
                SceneKind::Code => {}
            }
        });
        if let Err(e) = result {
            self.failed.insert(decl.clone(), e);
        }
    }

    /// The decision category editor of an open tab.
    pub fn decision_view(
        &self,
        category: &DeclPath,
    ) -> Option<&march_studio_decision::DecisionView> {
        self.decisions.get(category)
    }

    /// The focus tree editor of an open tab (tests drive its canvas).
    pub fn tree_view(&self, tree: &DeclPath) -> Option<&march_studio_focus::FocusTreeView> {
        self.trees.get(tree)
    }

    /// The event editor of an open tab.
    pub fn event_view(&self, event: &DeclPath) -> Option<&march_studio_event::EventView> {
        self.events.get(event)
    }

    /// The character editor of an open tab.
    pub fn character_view(
        &self,
        character: &DeclPath,
    ) -> Option<&march_studio_character::CharacterView> {
        self.characters.get(character)
    }

    /// The country setup editor of an open tab.
    pub fn setup_view(&self, setup: &DeclPath) -> Option<&march_studio_setup::CountrySetupView> {
        self.setups.get(setup)
    }

    /// Drops the view state of a closed tab (a failed view gets another
    /// try when reopened).
    pub fn forget(&mut self, decl: &DeclPath) {
        self.trees.remove(decl);
        self.events.remove(decl);
        self.decisions.remove(decl);
        self.spirits.remove(decl);
        self.characters.remove(decl);
        self.setups.remove(decl);
        self.failed.remove(decl);
    }
}
