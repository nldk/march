//! The docked panels: egui_dock's `TabViewer` dispatching to each panel.

use crate::actions::Action;
use crate::icons;
use crate::layout::{SceneKind, Tab};
use crate::packs::StudioPackInfo;
use crate::panels::console::Console;
use crate::panels::hierarchy::{self, HierarchyState};
use crate::panels::project::ProjectPanel;
use crate::panels::scene::{self, CodeTabs};
use crate::seams::{Toasts, ViewCx, Views, Workspace};
use egui::{RichText, Ui, WidgetText};
use egui_dock::tab_viewer::OnCloseResponse;
use march_studio_ui::{Selection, SpriteCache, Theme};
use std::path::Path;

pub struct Viewer<'a> {
    pub ws: &'a mut Workspace,
    pub selection: &'a mut Selection,
    pub theme: &'a Theme,
    pub sprites: &'a mut SpriteCache,
    pub toasts: &'a mut Toasts,
    pub picker: &'a mut march_studio_ui::Picker,
    pub highlight: &'a mut march_studio_ui::MapHighlight,
    pub views: &'a mut Views,
    pub map: &'a mut crate::panels::map::MapPanel,
    pub hierarchy: &'a mut HierarchyState,
    pub console: &'a mut Console,
    pub project_panel: &'a mut ProjectPanel,
    pub code: &'a mut CodeTabs,
    pub info: &'static StudioPackInfo,
    pub name: &'a str,
    pub root: &'a Path,
    pub job_running: bool,
    /// The theme's text accent (unsaved dots on tabs).
    pub accent: egui::Color32,
    pub actions: &'a mut Vec<Action>,
}

/// The view context from the viewer's fields, borrowed next to `views`.
macro_rules! view_cx {
    ($v:expr) => {
        ViewCx {
            ws: &mut *$v.ws,
            selection: &mut *$v.selection,
            theme: $v.theme,
            sprites: &mut *$v.sprites,
            toasts: &mut *$v.toasts,
            picker: &mut *$v.picker,
            highlight: &mut *$v.highlight,
        }
    };
}

fn file_name(path: &Path) -> String {
    path.file_name().map_or_else(
        || path.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    )
}

impl egui_dock::TabViewer for Viewer<'_> {
    type Tab = Tab;

    fn id(&mut self, tab: &mut Tab) -> egui::Id {
        egui::Id::unique(("march-studio-tab", &*tab))
    }

    fn title(&mut self, tab: &mut Tab) -> WidgetText {
        let (icon, text, file) = match tab {
            Tab::Hierarchy => (icons::LIST_BULLETS, "Hierarchy".to_owned(), None),
            Tab::Inspector => (icons::SLIDERS, "Inspector".to_owned(), None),
            Tab::Project => (icons::PACKAGE, "Project".to_owned(), None),
            Tab::Console => (icons::TERMINAL_WINDOW, "Console".to_owned(), None),
            Tab::Start => (icons::HOUSE, "Start".to_owned(), None),
            Tab::Map => (icons::MAP_TRIFOLD, "Map".to_owned(), None),
            Tab::Scene(s) => {
                let icon = match s.kind {
                    SceneKind::FocusTree => icons::TREE_STRUCTURE,
                    SceneKind::Event => icons::NEWSPAPER,
                    SceneKind::DecisionCategory => icons::STAMP,
                    SceneKind::Spirit => icons::FLAG_BANNER,
                    SceneKind::Code => icons::FILE_CODE,
                    SceneKind::Character => icons::USER,
                    SceneKind::CountrySetup => icons::FLAG_BANNER,
                };
                let text = s
                    .segments
                    .last()
                    .map_or_else(|| file_name(&s.file), |(_, name)| name.clone());
                (icon, text, Some(s.file.clone()))
            }
        };
        let dirty = file
            .as_deref()
            .and_then(|f| self.ws.document(f))
            .is_some_and(|d| d.dirty);
        if !dirty {
            return RichText::new(format!("{icon}  {text}")).into();
        }
        // Unsaved: an accent dot after the name (spec §8b).
        let mut job = egui::text::LayoutJob::default();
        let format = |size: f32, color: egui::Color32| egui::TextFormat {
            font_id: egui::FontId::proportional(size),
            color,
            valign: egui::Align::Center,
            ..Default::default()
        };
        job.append(
            &format!("{icon}  {text} "),
            0.0,
            format(14.0, egui::Color32::PLACEHOLDER),
        );
        job.append("\u{2022}", 0.0, format(18.0, self.accent));
        job.into()
    }

    fn ui(&mut self, ui: &mut Ui, tab: &mut Tab) {
        egui::Frame::new()
            .inner_margin(egui::Margin::symmetric(8, 6))
            .show(ui, |ui| match tab {
                Tab::Hierarchy => hierarchy::ui(
                    ui,
                    self.hierarchy,
                    self.ws,
                    self.selection,
                    self.info,
                    hierarchy::MapLists {
                        shown: self.ws.pack().map_source().is_some(),
                        map: self.map.map(),
                        loading: self.map.view().is_loading(),
                        world: Some(self.map.setup().world()),
                    },
                    self.actions,
                ),
                Tab::Inspector => self.views.inspector_ui(ui, &mut view_cx!(self)),
                Tab::Project => self.project_panel.ui(ui, self.root, self.actions),
                Tab::Console => {
                    crate::panels::console::ui(ui, self.console, self.job_running, self.actions)
                }
                Tab::Start => scene::start_ui(ui, self.ws, self.name, self.info, self.actions),
                Tab::Map => {
                    let mut cx = view_cx!(self);
                    self.map.ui(ui, &mut cx.studio_ctx());
                }
                Tab::Scene(s) => match (s.kind, s.decl()) {
                    (SceneKind::Code, _) | (_, None) => self.code.ui(
                        ui,
                        &s.file,
                        self.ws,
                        self.picker,
                        self.highlight,
                        self.actions,
                    ),
                    (kind, Some(decl)) => self.views.scene_ui(ui, &mut view_cx!(self), kind, &decl),
                },
            });
    }

    fn is_closeable(&self, tab: &Tab) -> bool {
        *tab != Tab::Start
    }

    fn on_close(&mut self, tab: &mut Tab) -> OnCloseResponse {
        if let Tab::Scene(s) = tab {
            match s.decl() {
                Some(d) => self.views.forget(&d),
                None => self.code.forget(&s.file),
            }
        }
        OnCloseResponse::Close
    }

    fn scroll_bars(&self, _tab: &Tab) -> [bool; 2] {
        [false, false]
    }
}
