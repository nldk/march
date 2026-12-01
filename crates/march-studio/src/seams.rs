//! Where the shell meets the crates of the other Studio tracks. Each item
//! here is either the real thing or a local stand-in from `crate::stub`,
//! chosen by the `stub-*` cargo features (all on by default until those
//! tracks land; Track 7 turns them off). The rest of the shell only uses
//! these names, so switching is a feature flag, not a code change.

#[cfg(not(feature = "stub-views"))]
use crate::layout::SceneKind;
#[cfg(not(feature = "stub-views"))]
use march_edit::DeclPath;
use march_studio_ui::{Selection, SpriteCache, Theme, ThemeKind};

#[cfg(all(
    not(feature = "stub-views"),
    any(feature = "stub-edit", feature = "stub-ui")
))]
compile_error!(
    "the real views take the real StudioCtx: turn off `stub-edit` and `stub-ui` with `stub-views`"
);

/// The document model (Studio track 1).
#[cfg(feature = "stub-edit")]
pub use crate::stub::edit::Workspace;
#[cfg(not(feature = "stub-edit"))]
pub use march_edit::Workspace;

/// Toasts (Studio track 2).
#[cfg(feature = "stub-ui")]
pub use crate::stub::ui::Toasts;
#[cfg(not(feature = "stub-ui"))]
pub use march_studio_ui::Toasts;

/// Applies a theme to the whole UI (Studio track 2).
pub fn apply_theme(ctx: &egui::Context, kind: ThemeKind) {
    #[cfg(feature = "stub-ui")]
    crate::stub::ui::apply_theme(ctx, kind);
    #[cfg(not(feature = "stub-ui"))]
    Theme::get(kind).apply(ctx);
}

/// Installs the UI, code and icon fonts (Studio track 2).
pub fn install_fonts(ctx: &egui::Context) {
    #[cfg(feature = "stub-ui")]
    crate::stub::ui::install_fonts(ctx);
    #[cfg(not(feature = "stub-ui"))]
    march_studio_ui::install_fonts(ctx);
}

/// What a view gets: the fields of `march_studio_ui::StudioCtx`, with the
/// seam types.
pub struct ViewCx<'a> {
    pub ws: &'a mut Workspace,
    pub selection: &'a mut Selection,
    pub theme: &'a Theme,
    pub sprites: &'a mut SpriteCache,
    pub toasts: &'a mut Toasts,
}

/// The Inspector and the scene views (Studio tracks 4–6).
#[cfg(feature = "stub-views")]
pub use crate::stub::views::Views;

#[cfg(not(feature = "stub-views"))]
#[derive(Default)]
pub struct Views {
    inspector: march_studio_inspector::Inspector,
    trees: std::collections::HashMap<DeclPath, march_studio_focus::FocusTreeView>,
    events: std::collections::HashMap<DeclPath, march_studio_event::EventView>,
}

#[cfg(not(feature = "stub-views"))]
impl Views {
    fn studio_ctx<'b>(cx: &'b mut ViewCx<'_>) -> march_studio_ui::StudioCtx<'b> {
        march_studio_ui::StudioCtx {
            ws: cx.ws,
            selection: cx.selection,
            theme: cx.theme,
            sprites: cx.sprites,
            toasts: cx.toasts,
        }
    }

    pub fn inspector_ui(&mut self, ui: &mut egui::Ui, cx: &mut ViewCx<'_>) {
        self.inspector.ui(ui, &mut Self::studio_ctx(cx));
    }

    /// The visual editor for `decl` (focus tree or event).
    pub fn scene_ui(
        &mut self,
        ui: &mut egui::Ui,
        cx: &mut ViewCx<'_>,
        kind: SceneKind,
        decl: &DeclPath,
    ) {
        let mut sc = Self::studio_ctx(cx);
        match kind {
            SceneKind::FocusTree => self
                .trees
                .entry(decl.clone())
                .or_insert_with(|| march_studio_focus::FocusTreeView::new(decl.clone()))
                .ui(ui, &mut sc),
            SceneKind::Event => self
                .events
                .entry(decl.clone())
                .or_insert_with(|| march_studio_event::EventView::new(decl.clone()))
                .ui(ui, &mut sc),
            SceneKind::Code => {}
        }
    }

    /// Drops the view state of a closed tab.
    pub fn forget(&mut self, decl: &DeclPath) {
        self.trees.remove(decl);
        self.events.remove(decl);
    }
}
