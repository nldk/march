//! The map scene tab: the GPU-drawn map, labels, toolbar, legend, hover
//! card, pan/zoom and selection.

use crate::camera::MapCamera;
use crate::card::{HoverCard, hover_card};
use crate::flags::{FlagSource, Flags};
use crate::gpu::{
    self, FLAG_HAS_RIVERS, FLAG_HIGHLIGHT_ON, FLAG_LOOK, FLAG_WRAPS, MapPaint, Uniforms,
};
use crate::labels::{self, LabelKind, Placed};
use crate::load::{Loaded, Loading, MapSpec, Unavailable};
use crate::look::LookImages;
use crate::modes::{self, Legend, MapMode, MarkerKind, Overlay};
use crate::pick::pick_drawn;
use crate::scene::{MapSelection, Scene, TABLE_WIDTH, Tables};
use crate::style::{MapStyle, vec4};
use egui::text::{LayoutJob, TextFormat};
use egui::{
    Align, Align2, Color32, CornerRadius, Key, Layout, Pos2, Rect, RichText, Sense, Stroke,
    StrokeKind, Ui, UiBuilder, Vec2, pos2, vec2,
};
use march_map::{Map, ProvinceId, StateId};
use march_studio_ui::{Highlight, MapHighlight, StudioCtx, Theme, icons, widgets};
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

static NEXT_VIEW: AtomicU64 = AtomicU64::new(1);

enum Status {
    /// Not asked to load yet.
    Idle,
    Loading(Loading),
    Ready,
    Unavailable(Unavailable),
}

/// The map scene tab.
pub struct MapView {
    id: u64,
    status: Status,
    scene: Option<Scene>,
    look: Option<Arc<LookImages>>,
    mode: MapMode,
    /// Draw over the game's own terrain (when its images were found).
    pub game_look: bool,
    camera: MapCamera,
    framed: bool,
    tables: Option<Arc<Tables>>,
    tables_mode: Option<MapMode>,
    tables_selection: Option<MapSelection>,
    tables_version: u64,
    /// The infrastructure building every scene is told
    /// ([`MapView::set_infrastructure`]).
    infrastructure: Option<String>,
    selection: Option<MapSelection>,
    hovered: Option<ProvinceId>,
    view: Rect,
    last_time: Option<f64>,
    loaded_in: Option<Duration>,
    /// Label sizes at font size 1, by text and kind.
    measured: HashMap<(String, LabelKind), Vec2>,
    show_legend: bool,
    /// Building last chosen for the buildings mode.
    building: usize,
    /// Markers and lines of the current mode.
    overlay: Option<(MapMode, Arc<Overlay>)>,
    /// Picker mode: clicks are reported by [`MapView::take_clicked`]
    /// instead of selecting, and double clicks do not zoom.
    pick_mode: bool,
    clicked: Option<ProvinceId>,
    /// Provinces drawn as selected instead of the selection (picker).
    marked: Option<Vec<ProvinceId>>,
    /// Per province id: drawn dimmed (picker filters).
    dimmed: Option<Arc<Vec<bool>>>,
    /// Bumped when `marked` or `dimmed` change.
    marks_version: u64,
    tables_marks: u64,
    /// Objects highlighted by a filter preview, with their provinces.
    highlight: Option<(Highlight, Vec<ProvinceId>)>,
    /// Bumped when `highlight` changes; `tables_highlight` is the value
    /// the tables were marked with.
    highlight_version: u64,
    tables_highlight: u64,
    /// Generation of the Studio's request last followed.
    highlight_seen: Option<u64>,
    fit_pending: bool,
    /// The user closed the badge: the Studio's request is cleared.
    dismissed: bool,
    /// Country flags for the hover card and the legend.
    flags: Flags,
    /// Drawn over the map and given the pointer first (Studio part 4: the
    /// Army counters, the Setup mode's owner brush).
    map_overlay: Option<Box<dyn MapOverlay>>,
    /// Toggle buttons after the modes in the toolbar (Studio part 4:
    /// "Setup", "Army"), and the one that is on.
    layers: Vec<MapLayer>,
    layer: Option<usize>,
    /// Province borders from a lower zoom (an editing mode about provinces).
    province_borders: bool,
}

/// A toggle button in the map's toolbar after the modes, for an editing
/// layer over the map (Studio part 4: "Setup", "Army"). At most one is on;
/// see [`MapView::layer`].
#[derive(Debug, Clone, PartialEq)]
pub struct MapLayer {
    pub icon: &'static str,
    pub name: String,
    pub tip: String,
}

/// Something drawn over the map that can take the pointer (Studio part 4).
/// Set with [`MapView::set_overlay`].
pub trait MapOverlay {
    /// Draws on top of the map and its labels. `rect` is the map's screen
    /// rectangle; `camera.to_screen` / `camera.to_map` convert positions.
    fn paint(&mut self, painter: &egui::Painter, rect: Rect, camera: &MapCamera, map: &Map);
    /// Called each frame before the map handles the pointer, with the
    /// province under the pointer last frame. Return `true` when the overlay
    /// used this frame's click or drag: the map then neither pans nor
    /// selects.
    fn input(
        &mut self,
        resp: &egui::Response,
        rect: Rect,
        camera: &MapCamera,
        map: &Map,
        hovered: Option<ProvinceId>,
    ) -> bool;
}

impl Drop for MapView {
    fn drop(&mut self) {
        gpu::release_view(self.id);
    }
}

impl Default for MapView {
    fn default() -> Self {
        MapView::new()
    }
}

impl MapView {
    /// A view that loads the project's map the first time it is shown
    /// with [`MapView::ui`].
    pub fn new() -> Self {
        MapView {
            id: NEXT_VIEW.fetch_add(1, Ordering::Relaxed),
            status: Status::Idle,
            scene: None,
            look: None,
            mode: MapMode::default(),
            game_look: true,
            camera: MapCamera::default(),
            framed: false,
            tables: None,
            tables_mode: None,
            tables_selection: None,
            tables_version: 0,
            infrastructure: None,
            selection: None,
            hovered: None,
            view: Rect::NOTHING,
            last_time: None,
            loaded_in: None,
            measured: HashMap::new(),
            show_legend: true,
            building: 0,
            overlay: None,
            pick_mode: false,
            clicked: None,
            marked: None,
            dimmed: None,
            marks_version: 0,
            tables_marks: 0,
            highlight: None,
            highlight_version: 0,
            tables_highlight: 0,
            highlight_seen: None,
            fit_pending: false,
            dismissed: false,
            flags: Flags::default(),
            map_overlay: None,
            layers: Vec::new(),
            layer: None,
            province_borders: false,
        }
    }

    /// A view of an already loaded map.
    pub fn with_map(map: Arc<Map>) -> Self {
        let mut v = MapView::new();
        v.set_map(map, None);
        v
    }

    /// A view of a loaded map and its look images.
    pub fn with_loaded(loaded: Loaded) -> Self {
        let mut v = MapView::new();
        v.loaded_in = Some(loaded.took);
        v.set_map(loaded.map, loaded.look);
        v
    }

    /// A view that explains why there is no map.
    pub fn unavailable(reason: Unavailable) -> Self {
        let mut v = MapView::new();
        v.status = Status::Unavailable(reason);
        v
    }

    /// Starts loading from `spec` on a background thread.
    pub fn load(&mut self, spec: MapSpec, ctx: &egui::Context) {
        self.flags = Flags::new(Some(spec.flags()));
        let ctx = ctx.clone();
        self.status = Status::Loading(Loading::start(spec, move || ctx.request_repaint()));
    }

    fn set_map(&mut self, map: Arc<Map>, look: Option<Arc<LookImages>>) {
        self.camera = MapCamera::new(vec2(map.width() as f32, map.height() as f32), map.wraps_x());
        self.framed = false;
        let mut scene = Scene::new(map);
        scene.infrastructure = self.infrastructure.clone();
        self.scene = Some(scene);
        self.look = look;
        self.tables = None;
        self.tables_mode = None;
        self.overlay = None;
        self.building = 0;
        self.selection = None;
        // Recompute the highlight's provinces for the new map.
        if let Some((h, _)) = self.highlight.take() {
            self.set_highlight(Some(h));
        }
        self.hovered = None;
        self.measured.clear();
        self.status = Status::Ready;
    }

    /// The state-wide building that is a state's infrastructure (shown by
    /// the Supply mode), from the game's pack info; `None`: none.
    pub fn set_infrastructure(&mut self, building: Option<String>) {
        if self.infrastructure == building {
            return;
        }
        if let Some(scene) = &mut self.scene {
            scene.infrastructure = building.clone();
        }
        self.infrastructure = building;
        self.tables = None;
        self.tables_mode = None;
    }

    /// The infrastructure building the view was told.
    pub fn infrastructure(&self) -> Option<&str> {
        self.infrastructure.as_deref()
    }

    /// The scene tab: loads the map of the project's game the first time.
    pub fn ui(&mut self, ui: &mut Ui, cx: &mut StudioCtx) {
        if matches!(self.status, Status::Idle) {
            match MapSpec::from_pack(cx.ws.pack().clone()) {
                Ok(spec) => self.load(spec, ui.ctx()),
                Err(reason) => self.status = Status::Unavailable(reason),
            }
        }
        self.sync_highlight(cx.highlight);
        self.show(ui);
    }

    /// Draws `overlay` over the map and gives it the pointer first; `None`
    /// removes it.
    pub fn set_overlay(&mut self, overlay: Option<Box<dyn MapOverlay>>) {
        self.map_overlay = overlay;
    }

    /// The overlay set with [`MapView::set_overlay`].
    pub fn overlay_mut(&mut self) -> Option<&mut (dyn MapOverlay + 'static)> {
        self.map_overlay.as_deref_mut()
    }

    /// The layer buttons shown after the modes in the toolbar.
    pub fn set_layers(&mut self, layers: Vec<MapLayer>) {
        if self.layer.is_some_and(|l| l >= layers.len()) {
            self.layer = None;
        }
        self.layers = layers;
    }

    /// The layer that is on (index into [`MapView::set_layers`]'s list).
    pub fn layer(&self) -> Option<usize> {
        self.layer
    }

    /// Shows province borders from a lower zoom than usual (a mode that
    /// edits provinces).
    pub fn set_province_borders(&mut self, on: bool) {
        self.province_borders = on;
    }

    pub fn province_borders(&self) -> bool {
        self.province_borders
    }

    pub fn set_layer(&mut self, layer: Option<usize>) {
        self.layer = layer.filter(|&l| l < self.layers.len());
    }

    /// States that replace the loaded map's (a mod's 1936 setup over the
    /// game's): the political colours, owner borders, country labels, the
    /// hover card and the legend follow them. `None`: the map as loaded.
    pub fn set_state_override(&mut self, over: Option<Arc<march_map::StateOverride>>) {
        let Some(scene) = &mut self.scene else {
            return;
        };
        let before = scene.state_override().cloned();
        scene.set_state_override(over);
        let changed = match (&before, scene.state_override()) {
            (None, None) => false,
            (Some(a), Some(b)) => !Arc::ptr_eq(a, b),
            _ => true,
        };
        if changed {
            // Colours and markers are rebuilt on the next frame.
            self.tables_mode = None;
            self.overlay = None;
            if let Some(sel) = &mut self.selection {
                sel.owner = scene.layered().owner_of(sel.province).map(str::to_owned);
            }
        }
    }

    /// The states set with [`MapView::set_state_override`].
    pub fn state_override(&self) -> Option<&Arc<march_map::StateOverride>> {
        self.scene.as_ref()?.state_override()
    }

    /// A country's flag (`None` until loaded, or without a flag source).
    pub fn flag(&mut self, ctx: &egui::Context, tag: &str) -> Option<egui::TextureHandle> {
        self.flags.get(ctx, tag)
    }

    /// Where country flags come from (set by [`MapView::load`]; views made
    /// from a loaded map show colour swatches until this is set).
    pub fn set_flag_source(&mut self, source: FlagSource) {
        self.flags = Flags::new(Some(source));
    }

    pub fn map(&self) -> Option<&Arc<Map>> {
        self.scene.as_ref().map(|s| &s.map)
    }

    pub fn scene(&self) -> Option<&Scene> {
        self.scene.as_ref()
    }

    pub fn is_loading(&self) -> bool {
        matches!(self.status, Status::Loading(_))
    }

    /// Why there is no map, if there is none.
    pub fn unavailable_reason(&self) -> Option<&Unavailable> {
        match &self.status {
            Status::Unavailable(u) => Some(u),
            _ => None,
        }
    }

    /// How long loading took (map and look images).
    pub fn loaded_in(&self) -> Option<Duration> {
        self.loaded_in
    }

    pub fn mode(&self) -> MapMode {
        self.mode
    }

    pub fn set_mode(&mut self, mode: MapMode) {
        if let MapMode::Buildings(i) = mode {
            self.building = i;
        }
        self.mode = mode;
    }

    pub fn has_game_look(&self) -> bool {
        self.look.is_some()
    }

    pub fn selection(&self) -> Option<&MapSelection> {
        self.selection.as_ref()
    }

    pub fn select_province(&mut self, province: ProvinceId) {
        if let Some(scene) = &self.scene {
            self.selection = Some(scene.select(province));
        }
    }

    /// Selects a state (by its first province).
    pub fn select_state(&mut self, state: StateId) {
        let first = self
            .scene
            .as_ref()
            .and_then(|sc| sc.layered().state(state))
            .and_then(|s| s.provinces.first().copied());
        if let Some(p) = first {
            self.select_province(p);
        }
    }

    /// Sets the selection as is (e.g. a province without its state, so
    /// only the province is highlighted).
    pub fn set_selection(&mut self, selection: Option<MapSelection>) {
        self.selection = selection;
    }

    pub fn clear_selection(&mut self) {
        self.selection = None;
    }

    /// Picker mode: a click is reported by [`MapView::take_clicked`]
    /// instead of selecting.
    pub fn set_pick_mode(&mut self, on: bool) {
        self.pick_mode = on;
    }

    /// The province clicked since the last call (picker mode).
    pub fn take_clicked(&mut self) -> Option<ProvinceId> {
        self.clicked.take()
    }

    /// Draws these provinces as selected instead of the selection (`None`:
    /// back to the selection).
    pub fn set_marked(&mut self, provinces: Option<Vec<ProvinceId>>) {
        if self.marked != provinces {
            self.marked = provinces;
            self.marks_version += 1;
        }
    }

    /// The provinces drawn as selected instead of the selection.
    pub fn marked(&self) -> Option<&[ProvinceId]> {
        self.marked.as_deref()
    }

    /// Dims the provinces whose id is `true` (`None`: nothing dimmed).
    pub fn set_dimmed(&mut self, dimmed: Option<Arc<Vec<bool>>>) {
        let same = match (&self.dimmed, &dimmed) {
            (None, None) => true,
            (Some(a), Some(b)) => Arc::ptr_eq(a, b) || a == b,
            _ => false,
        };
        if !same {
            self.dimmed = dimmed;
            self.marks_version += 1;
        }
    }

    /// Eases (or jumps) the camera to show these provinces.
    pub fn fly_to(&mut self, provinces: &[ProvinceId], instant: bool) {
        let Some(map) = self.map() else {
            return;
        };
        let mut r: Option<Rect> = None;
        for &p in provinces {
            let Some(p) = map.province(p).filter(|p| p.pixels > 0) else {
                continue;
            };
            let b = Rect::from_min_max(
                pos2(p.bbox.x0 as f32, p.bbox.y0 as f32),
                pos2(p.bbox.x1 as f32, p.bbox.y1 as f32),
            );
            r = Some(r.map_or(b, |r| r.union(b)));
        }
        if let Some(b) = r
            && self.view.is_positive()
        {
            // Some surroundings too: at least ~160 map pixels across.
            let b = b.expand(b.size().max_elem() * 0.6 + 8.0);
            let b = Rect::from_center_size(b.center(), b.size().max(vec2(160.0, 100.0)));
            self.camera.fit(self.view, b, instant);
        }
    }

    /// The province under the cursor.
    pub fn hovered(&self) -> Option<ProvinceId> {
        self.hovered
    }

    pub fn camera(&self) -> &MapCamera {
        &self.camera
    }

    pub fn camera_mut(&mut self) -> &mut MapCamera {
        &mut self.camera
    }

    /// The screen rectangle of the map last frame.
    pub fn view_rect(&self) -> Rect {
        self.view
    }

    /// The lookup tables the GPU draws with (after the first frame).
    pub fn tables(&self) -> Option<&Arc<Tables>> {
        self.tables.as_ref()
    }

    /// Where a province's label point is on screen (nearest copy).
    pub fn province_on_screen(&self, province: ProvinceId) -> Option<Pos2> {
        let p = self.map()?.province(province)?;
        let w = self
            .camera
            .nearest_copy(pos2(p.label[0] as f32 + 0.5, p.label[1] as f32 + 0.5));
        Some(self.camera.to_screen(self.view, w))
    }

    /// The selection's bounding box in map pixels.
    fn selection_box(&self) -> Option<Rect> {
        let scene = self.scene.as_ref()?;
        let sel = self.selection.as_ref()?;
        let mut r: Option<Rect> = None;
        for p in scene.highlighted(sel) {
            let Some(p) = scene.map.province(p) else {
                continue;
            };
            let b = Rect::from_min_max(
                pos2(p.bbox.x0 as f32, p.bbox.y0 as f32),
                pos2(p.bbox.x1 as f32, p.bbox.y1 as f32),
            );
            r = Some(r.map_or(b, |r| r.union(b)));
        }
        r
    }

    // ---- highlight (filter preview) -----------------------------------------

    /// Highlights `highlight`'s objects (tinted, outlined, with a count
    /// badge); `None` clears.
    pub fn set_highlight(&mut self, highlight: Option<Highlight>) {
        if self.highlight.as_ref().map(|(h, _)| h) == highlight.as_ref() && self.scene.is_some() {
            return;
        }
        self.highlight = highlight.map(|h| {
            let provinces = self
                .scene
                .as_ref()
                .map(|s| s.highlight_provinces(&h.objects))
                .unwrap_or_default();
            (h, provinces)
        });
        self.highlight_version += 1;
    }

    pub fn highlight(&self) -> Option<&Highlight> {
        self.highlight.as_ref().map(|(h, _)| h)
    }

    /// The provinces the highlight covers.
    pub fn highlight_provinces(&self) -> &[ProvinceId] {
        self.highlight.as_ref().map_or(&[], |(_, p)| p)
    }

    /// Follows the Studio's request: takes over a changed highlight, fits
    /// the camera on "Show on map", clears the request when the user
    /// closed the badge. [`MapView::ui`] calls it every frame.
    pub fn sync_highlight(&mut self, req: &mut MapHighlight) {
        if std::mem::take(&mut self.dismissed) {
            req.clear();
        }
        if self.highlight_seen != Some(req.generation()) {
            self.highlight_seen = Some(req.generation());
            self.set_highlight(req.get().cloned());
        }
        if req.take_fit() {
            self.fit_pending = true;
        }
    }

    /// Clears the highlight (the badge's close button); the Studio's
    /// request is cleared on the next [`MapView::sync_highlight`].
    pub fn dismiss_highlight(&mut self) {
        self.set_highlight(None);
        self.dismissed = true;
    }

    /// A fit to the highlight is waiting for the next frame.
    pub fn fit_pending(&self) -> bool {
        self.fit_pending
    }

    /// Eases to the highlighted objects (next frame if the view has no
    /// size yet).
    pub fn fit_highlight(&mut self) {
        let Some(scene) = &self.scene else {
            self.fit_pending = true;
            return;
        };
        let mut r: Option<Rect> = None;
        for &p in self.highlight_provinces() {
            let Some(p) = scene.map.province(p) else {
                continue;
            };
            let b = Rect::from_min_max(
                pos2(p.bbox.x0 as f32, p.bbox.y0 as f32),
                pos2(p.bbox.x1 as f32, p.bbox.y1 as f32),
            );
            r = Some(r.map_or(b, |r| r.union(b)));
        }
        if !self.view.is_positive() || !self.framed {
            self.fit_pending = true;
            return;
        }
        self.fit_pending = false;
        if let Some(b) = r {
            let b = b.expand(b.size().max_elem() * 0.25 + 12.0);
            self.camera.fit(self.view, b, false);
        }
    }

    /// Eases to the selection.
    pub fn fit_selection(&mut self) {
        if let Some(b) = self.selection_box()
            && self.view.is_positive()
        {
            let b = b.expand(b.size().max_elem() * 0.6 + 8.0);
            self.camera.fit(self.view, b, false);
        }
    }

    /// Eases to the whole map.
    pub fn fit_map(&mut self) {
        if self.view.is_positive() {
            self.camera.fit_map(self.view, false);
        }
    }

    /// Takes the loading result when it is there (also called by
    /// [`MapView::show`]; hosts call it to get the map while the view is
    /// not shown).
    pub fn poll(&mut self) {
        let Status::Loading(loading) = &self.status else {
            return;
        };
        match loading.poll() {
            Some(Ok(loaded)) => {
                self.loaded_in = Some(loaded.took);
                self.set_map(loaded.map, loaded.look);
            }
            Some(Err(reason)) => self.status = Status::Unavailable(reason),
            None => {}
        }
    }

    /// Rebuilds the lookup tables when the mode or selection changed.
    /// Returns how long a rebuild took.
    pub fn refresh_tables(&mut self) -> Option<Duration> {
        let scene = self.scene.as_ref()?;
        let start = std::time::Instant::now();
        let highlight = self.highlight.as_ref().map_or(&[][..], |(_, p)| p);
        let marks_changed = self.tables_marks != self.marks_version;
        if self.tables.is_none() || self.tables_mode != Some(self.mode) || marks_changed {
            let selection = self.selection.as_ref().filter(|_| self.marked.is_none());
            let mut t = scene.tables(self.mode, selection);
            if !highlight.is_empty() {
                scene.mark_highlight(&mut t, highlight);
            }
            self.apply_marks(&mut t);
            self.tables = Some(Arc::new(t));
            self.tables_mode = Some(self.mode);
            self.tables_selection = self.selection.clone();
            self.tables_highlight = self.highlight_version;
            self.tables_marks = self.marks_version;
            self.tables_version += 1;
            return Some(start.elapsed());
        }
        // In picker mode the marks stand in for the selection.
        let selection_changed = self.tables_selection != self.selection && self.marked.is_none();
        let highlight_changed = self.tables_highlight != self.highlight_version;
        if selection_changed || highlight_changed {
            let mut t = Tables::clone(self.tables.as_ref().expect("tables"));
            if selection_changed {
                match &self.selection {
                    Some(sel) => scene.mark_selected(&mut t, sel),
                    None => Scene::clear_selected(&mut t),
                }
            }
            if highlight_changed {
                scene.mark_highlight(&mut t, highlight);
            }
            self.tables = Some(Arc::new(t));
            self.tables_selection = self.selection.clone();
            self.tables_highlight = self.highlight_version;
            self.tables_version += 1;
            return Some(start.elapsed());
        }
        None
    }

    /// Marked provinces as selected, dimmed ones greyed.
    fn apply_marks(&self, t: &mut Tables) {
        if let Some(marked) = &self.marked {
            for &p in marked {
                if let Some(info) = t.info.get_mut(p as usize) {
                    info[3] |= crate::scene::FLAG_SELECTED;
                }
            }
        }
        if let Some(dimmed) = &self.dimmed {
            for (c, _) in t.colors.iter_mut().zip(dimmed.iter()).filter(|(_, d)| **d) {
                *c = dim(*c);
            }
        }
    }

    /// Draws the view into the rest of `ui`.
    pub fn show(&mut self, ui: &mut Ui) {
        self.poll();
        let theme = Theme::current(ui.ctx());
        let style = MapStyle::for_theme(&theme);
        let (rect, resp) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
        self.view = rect;
        ui.painter().rect_filled(rect, 0.0, style.outside);
        match &self.status {
            Status::Ready => {}
            Status::Loading(l) => {
                let waited = l.since.elapsed().as_secs_f32();
                self.loading_ui(ui, rect, waited);
                ui.ctx().request_repaint_after(Duration::from_millis(100));
                return;
            }
            Status::Unavailable(reason) => {
                let reason = reason.clone();
                ui.scope_builder(UiBuilder::new().max_rect(rect.shrink(24.0)), |ui| {
                    ui.add_space((rect.height() * 0.22).max(0.0));
                    widgets::empty_state(ui, icons::MAP_TRIFOLD, &reason.title, &reason.body, None);
                });
                return;
            }
            Status::Idle => {
                ui.scope_builder(UiBuilder::new().max_rect(rect.shrink(24.0)), |ui| {
                    ui.add_space((rect.height() * 0.22).max(0.0));
                    widgets::empty_state(
                        ui,
                        icons::MAP_TRIFOLD,
                        "No map loaded",
                        "Open a project to see its game's map here.",
                        None,
                    );
                });
                return;
            }
        }

        // ---- input -------------------------------------------------------
        let now = ui.input(|i| i.time);
        let dt = self.last_time.map_or(1.0 / 60.0, |t| (now - t) as f32);
        self.last_time = Some(now);
        if !self.framed {
            self.camera.fit_map(rect, true);
            self.framed = true;
        }
        if self.fit_pending {
            self.fit_highlight();
        }
        if resp.clicked() || resp.drag_started() {
            resp.request_focus();
        }
        let overlay_took = match (&mut self.map_overlay, &self.scene) {
            (Some(o), Some(scene)) => o.input(&resp, rect, &self.camera, &scene.map, self.hovered),
            _ => false,
        };
        if resp.dragged() && !overlay_took {
            self.camera.pan_by(resp.drag_delta());
        }
        let pointer = ui
            .input(|i| i.pointer.hover_pos())
            .filter(|p| rect.contains(*p) && resp.contains_pointer());
        if let Some(p) = pointer {
            let (scroll, zoom, shift) =
                ui.input(|i| (i.smooth_scroll_delta, i.zoom_delta(), i.modifiers.shift));
            let mut factor = zoom;
            if scroll.y != 0.0 && !shift {
                factor *= (scroll.y * 0.0030).exp();
            }
            if (factor - 1.0).abs() > 1e-4 {
                self.camera.zoom_at(rect, p, factor);
            }
            if shift && (scroll.y != 0.0 || scroll.x != 0.0) {
                self.camera.pan_by(vec2(scroll.y + scroll.x, 0.0));
            }
        }
        if resp.has_focus() || pointer.is_some() {
            self.keys(ui, rect, dt);
        }
        if self.camera.animate(rect, dt) {
            ui.ctx().request_repaint();
        }

        // ---- hover and click ----------------------------------------------
        let scene = self.scene.as_ref().expect("ready");
        let ppp = ui.ctx().pixels_per_point();
        self.hovered = pointer
            .filter(|_| !resp.dragged())
            .and_then(|p| self.camera.to_map(rect, p))
            .and_then(|w| pick_drawn(&scene.map, [w.x, w.y], self.camera.zoom, ppp));
        if resp.clicked() && !overlay_took {
            if self.pick_mode {
                self.clicked = self.hovered;
            } else {
                self.selection = self.hovered.map(|p| scene.select(p));
            }
        }
        if resp.double_clicked() && !self.pick_mode && !overlay_took {
            self.fit_selection();
        }
        self.refresh_tables();

        // ---- the map ------------------------------------------------------
        let scene = self.scene.as_ref().expect("ready");
        let ppp = ui.ctx().pixels_per_point();
        let uniforms = self.uniforms(&style, rect, ppp, now as f32);
        ui.painter().add(egui_wgpu::Callback::new_paint_callback(
            rect,
            MapPaint {
                view_id: self.id,
                map: scene.map.clone(),
                tables: self.tables.clone().expect("tables"),
                tables_version: self.tables_version,
                look: self.look.clone().filter(|_| self.game_look),
                uniforms,
            },
        ));
        let painter = ui.painter_at(rect);
        self.draw_overlay(&painter, rect);
        self.draw_labels(&painter, &theme, &style, rect);
        if let (Some(o), Some(scene)) = (&mut self.map_overlay, &self.scene) {
            o.paint(&painter, rect, &self.camera, &scene.map);
        }
        if !gpu::renderer_ready() {
            let r =
                Rect::from_center_size(rect.center_bottom() - vec2(0.0, 40.0), vec2(520.0, 24.0));
            ui.put(
                r,
                egui::Label::new(
                    RichText::new(
                        "The GPU map renderer is not set up (march_studio_map::init); \
                         hover and selection still work.",
                    )
                    .color(theme.palette.text_weak)
                    .size(12.5),
                ),
            );
        }

        // ---- overlays -----------------------------------------------------
        self.toolbar(ui, rect, &theme, &style);
        if self.highlight.is_some() {
            self.highlight_badge(ui, rect, &theme, &style);
        }
        if self.show_legend {
            self.legend_ui(ui, rect, &theme, &style);
        }
        if let (Some(p), Some(pos)) = (self.hovered, pointer)
            && !resp.dragged()
            && let Some(card) = hover_card(self.scene.as_ref().expect("ready"), self.mode, p)
        {
            self.hover_card_ui(ui, rect, pos, &card, &theme, &style);
        }
    }

    fn keys(&mut self, ui: &Ui, rect: Rect, dt: f32) {
        let (left, right, up, down, zin, zout, fit, home, esc, typing) = ui.input(|i| {
            let d = |a, b| i.key_down(a) || i.key_down(b);
            (
                d(Key::ArrowLeft, Key::A),
                d(Key::ArrowRight, Key::D),
                d(Key::ArrowUp, Key::W),
                d(Key::ArrowDown, Key::S),
                i.key_pressed(Key::Plus) || i.key_pressed(Key::Equals),
                i.key_pressed(Key::Minus),
                i.key_pressed(Key::F),
                i.key_pressed(Key::Home),
                i.key_pressed(Key::Escape),
                i.modifiers.command || i.modifiers.alt,
            )
        });
        if typing || ui.ctx().text_edit_focused() {
            return;
        }
        let speed = 700.0 * dt;
        let mut d = Vec2::ZERO;
        if left {
            d.x += speed;
        }
        if right {
            d.x -= speed;
        }
        if up {
            d.y += speed;
        }
        if down {
            d.y -= speed;
        }
        if d != Vec2::ZERO {
            self.camera.nudge(d);
            ui.ctx().request_repaint();
        }
        if zin {
            self.camera.zoom_at(rect, rect.center(), 1.4);
        }
        if zout {
            self.camera.zoom_at(rect, rect.center(), 1.0 / 1.4);
        }
        if fit {
            self.fit_selection();
        }
        if home {
            self.fit_map();
        }
        if esc {
            self.selection = None;
        }
    }

    fn uniforms(&self, style: &MapStyle, rect: Rect, ppp: f32, time: f32) -> Uniforms {
        let scene = self.scene.as_ref().expect("ready");
        let map = &scene.map;
        let zoom = self.camera.zoom;
        let (hover_state, hover_province) = match self.hovered {
            Some(p) => match scene.layered().state_of(p) {
                Some(s) if map.province(p).is_some_and(|q| !q.kind().is_water()) => (s, 0),
                _ => (0, p),
            },
            None => (0, 0),
        };
        let look = self.look.as_ref().filter(|_| self.game_look);
        let mut flags = 0;
        if self.highlight.is_some() {
            flags |= FLAG_HIGHLIGHT_ON;
        }
        if map.wraps_x() {
            flags |= FLAG_WRAPS;
        }
        if look.is_some() {
            flags |= FLAG_LOOK;
        }
        if look.is_some_and(|l| l.rivers.is_some()) {
            flags |= FLAG_HAS_RIVERS;
        }
        let smooth = |a: f32, b: f32, x: f32| {
            let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
            t * t * (3.0 - 2.0 * t)
        };
        let state_fade = smooth(0.22, 0.6, zoom);
        let province_fade = if self.province_borders {
            smooth(0.5, 1.4, zoom).max(0.35)
        } else {
            smooth(2.2, 4.5, zoom)
        };
        let country_w = (1.3 + zoom * 0.35).clamp(1.5, 3.0);
        Uniforms {
            center_zoom: [self.camera.center.x, self.camera.center.y, zoom * ppp, time],
            view_map: [
                rect.width() * ppp,
                rect.height() * ppp,
                map.width() as f32,
                map.height() as f32,
            ],
            params: [hover_state, hover_province, flags, TABLE_WIDTH],
            look: [self.mode.look_blend(), state_fade, province_fade, ppp],
            bg: vec4(style.outside),
            sea: vec4(style.sea),
            land: vec4(style.land),
            border_province: vec4(style.border_province),
            border_state: vec4(style.border_state),
            border_group: vec4(style.border_group),
            border_country: vec4(style.border_country),
            border_coast: vec4(style.border_coast),
            selection: vec4(style.selection),
            widths: [
                1.0 * ppp,
                1.8 * ppp,
                country_w * ppp,
                (1.1 + zoom * 0.15).clamp(1.2, 2.0) * ppp,
            ],
            shading: [0.85, smooth(0.9, 2.0, zoom), 1.0, self.mode.sea_tint()],
            extra: {
                let h = vec4(style.highlight);
                [look.map_or(0.37, |l| l.sea_level), h[0], h[1], h[2]]
            },
            smoothing: [crate::smooth::SMOOTH_ZOOM, 0.0, 0.0, 0.0],
        }
    }

    // ---- mode overlays ------------------------------------------------------

    fn draw_overlay(&mut self, painter: &egui::Painter, rect: Rect) {
        let scene = self.scene.as_ref().expect("ready");
        if self.overlay.as_ref().is_none_or(|(m, _)| *m != self.mode) {
            self.overlay = Some((self.mode, Arc::new(modes::overlay(scene, self.mode))));
        }
        let overlay = self.overlay.as_ref().expect("overlay").1.clone();
        if overlay.markers.is_empty() && overlay.lines.is_empty() {
            return;
        }
        let cam = &self.camera;
        let zoom = cam.zoom;
        let copies = cam.copies(rect);
        let visible = rect.expand(40.0);
        let map_w = cam.map_size().x;
        // Railways: a light casing under a dark line, thicker by level.
        for pass in 0..2 {
            for line in &overlay.lines {
                let w = (0.6 + line.level as f32 * 0.45) * (0.55 + zoom * 0.35).clamp(0.6, 1.6);
                let (width, color) = if pass == 0 {
                    (w + 2.0, Color32::from_rgba_unmultiplied(240, 232, 214, 110))
                } else {
                    (w, Color32::from_rgb(44, 36, 30))
                };
                for &dx in &copies {
                    let pts: Vec<Pos2> = line
                        .points
                        .windows(2)
                        .flat_map(|ab| {
                            // Keep segments that cross the seam on one copy.
                            let mut b = ab[1];
                            let d = b.x - ab[0].x;
                            b.x -= (d / map_w).round() * map_w;
                            [ab[0], b]
                        })
                        .map(|p| cam.to_screen(rect, p + vec2(dx, 0.0)))
                        .collect();
                    if !pts.iter().any(|p| visible.contains(*p)) {
                        continue;
                    }
                    for seg in pts.chunks(2) {
                        painter.line_segment([seg[0], seg[1]], Stroke::new(width, color));
                    }
                }
            }
        }
        for m in &overlay.markers {
            let show = match m.kind {
                MarkerKind::SupplyHub => zoom > 0.28,
                MarkerKind::VictoryPoint => m.size > 0.75 - zoom * 0.45,
            };
            if !show {
                continue;
            }
            for &dx in &copies {
                let c = cam.to_screen(rect, m.at + vec2(dx, 0.0));
                if !visible.contains(c) {
                    continue;
                }
                let color = modes::marker_color(m);
                match m.kind {
                    MarkerKind::SupplyHub => {
                        let r = (2.5 + zoom * 1.2).clamp(3.0, 6.5);
                        let pts = vec![
                            c + vec2(0.0, -r),
                            c + vec2(r, 0.0),
                            c + vec2(0.0, r),
                            c + vec2(-r, 0.0),
                        ];
                        painter.add(egui::Shape::convex_polygon(
                            pts,
                            color,
                            Stroke::new(1.2, Color32::from_rgb(40, 32, 26)),
                        ));
                    }
                    MarkerKind::VictoryPoint => {
                        let r = (1.8 + m.size * 4.5) * (0.7 + zoom * 0.25).clamp(0.7, 1.5);
                        painter.circle(
                            c,
                            r,
                            color,
                            Stroke::new(1.2, Color32::from_rgb(50, 36, 20)),
                        );
                        if zoom > 1.6
                            && let Some(t) = &m.text
                        {
                            painter.text(
                                c + vec2(r + 3.0, 0.0),
                                egui::Align2::LEFT_CENTER,
                                t,
                                egui::FontId::proportional(11.0),
                                Color32::from_rgb(250, 240, 214),
                            );
                        }
                    }
                }
            }
        }
    }

    // ---- labels -------------------------------------------------------------

    fn label_job(
        theme: &Theme,
        style: &MapStyle,
        text: &str,
        kind: LabelKind,
        size: f32,
        halo: bool,
    ) -> LayoutJob {
        let (font, color, spacing) = match kind {
            LabelKind::Country => (theme.heading_font(size), style.label_country, size * 0.14),
            LabelKind::State => (theme.strong_font(size), style.label_state, size * 0.02),
        };
        let mut job = LayoutJob::default();
        job.append(
            text,
            0.0,
            TextFormat {
                font_id: font,
                color: if halo { style.label_halo } else { color },
                extra_letter_spacing: spacing,
                ..Default::default()
            },
        );
        job
    }

    fn draw_labels(
        &mut self,
        painter: &egui::Painter,
        theme: &Theme,
        style: &MapStyle,
        rect: Rect,
    ) {
        let scene = self.scene.as_ref().expect("ready");
        let measured = &mut self.measured;
        let mut measure = |text: &str, kind: LabelKind| -> Vec2 {
            *measured.entry((text.to_owned(), kind)).or_insert_with(|| {
                let job = MapView::label_job(theme, style, text, kind, 20.0, false);
                painter.layout_job(job).size() / 20.0
            })
        };
        let placed: Vec<Placed> = labels::place(&scene.labels, &self.camera, rect, &mut measure);
        for l in placed {
            if l.angle.abs() > 1e-3 || l.bend.abs() > 1e-7 {
                Self::draw_turned_label(painter, theme, style, &l);
                continue;
            }
            let alpha = l.alpha;
            let halo =
                painter.layout_job(Self::label_job(theme, style, &l.text, l.kind, l.size, true));
            let main = painter.layout_job(Self::label_job(
                theme, style, &l.text, l.kind, l.size, false,
            ));
            let at = l.rect.min;
            let r = if l.kind == LabelKind::Country {
                1.4
            } else {
                1.0
            };
            let halo_color = style.label_halo.gamma_multiply(alpha);
            for (dx, dy) in [
                (-r, 0.0),
                (r, 0.0),
                (0.0, -r),
                (0.0, r),
                (-r * 0.7, -r * 0.7),
                (r * 0.7, -r * 0.7),
                (-r * 0.7, r * 0.7),
                (r * 0.7, r * 0.7),
            ] {
                painter.galley_with_override_text_color(
                    at + vec2(dx, dy),
                    halo.clone(),
                    halo_color,
                );
            }
            let color = match l.kind {
                LabelKind::Country => style.label_country,
                LabelKind::State => style.label_state,
            };
            painter.galley_with_override_text_color(at, main, color.gamma_multiply(alpha));
        }
    }

    /// A turned and bent label, glyph by glyph along its midline (the
    /// spacing of the text laid out level).
    fn draw_turned_label(painter: &egui::Painter, theme: &Theme, style: &MapStyle, l: &Placed) {
        let full = painter.layout_job(Self::label_job(
            theme, style, &l.text, l.kind, l.size, false,
        ));
        let Some(row) = full.rows.first() else {
            return;
        };
        let w = full.size().x;
        let (c, s) = (l.angle.cos(), l.angle.sin());
        let (u, n) = (vec2(c, s), vec2(-s, c));
        // Keep the text centred on its spot: the midline's mean offset.
        let mean = l.bend * (w * 0.5) * (w * 0.5) / 3.0;
        let color = match l.kind {
            LabelKind::Country => style.label_country,
            LabelKind::State => style.label_state,
        }
        .gamma_multiply(l.alpha);
        let halo_color = style.label_halo.gamma_multiply(l.alpha);
        let r = if l.kind == LabelKind::Country {
            1.4
        } else {
            1.0
        };
        let offsets = [
            (-r, 0.0),
            (r, 0.0),
            (0.0, -r),
            (0.0, r),
            (-r * 0.7, -r * 0.7),
            (r * 0.7, -r * 0.7),
            (-r * 0.7, r * 0.7),
            (r * 0.7, r * 0.7),
        ];
        let mut glyphs = Vec::new();
        for g in &row.glyphs {
            if g.chr.is_whitespace() {
                continue;
            }
            let t = row.pos.x + g.pos.x + g.advance_width * 0.5 - w * 0.5;
            let at = l.center + u * t + n * (l.bend * t * t - mean);
            let angle = l.angle + (2.0 * l.bend * t).atan();
            let mut job = Self::label_job(theme, style, &g.chr.to_string(), l.kind, l.size, false);
            for section in &mut job.sections {
                section.format.extra_letter_spacing = 0.0;
            }
            glyphs.push((at, angle, painter.layout_job(job)));
        }
        let shape = |at: Pos2, angle: f32, galley: &Arc<egui::Galley>, color: Color32| {
            egui::epaint::TextShape::new(at - galley.rect.center().to_vec2(), galley.clone(), color)
                .with_override_text_color(color)
                .with_angle_and_anchor(angle, Align2::CENTER_CENTER)
        };
        for (at, angle, galley) in &glyphs {
            for (dx, dy) in offsets {
                painter.add(shape(*at + vec2(dx, dy), *angle, galley, halo_color));
            }
        }
        for (at, angle, galley) in &glyphs {
            painter.add(shape(*at, *angle, galley, color));
        }
    }

    // ---- overlays -----------------------------------------------------------

    fn card_frame(theme: &Theme, style: &MapStyle) -> egui::Frame {
        egui::Frame::new()
            .fill(style.card_fill)
            .stroke(Stroke::new(1.0, style.card_border))
            .corner_radius(theme.radius_large())
            .inner_margin(egui::Margin::symmetric(8, 6))
            .shadow(egui::Shadow {
                offset: [0, 3],
                blur: 12,
                spread: 0,
                color: Color32::from_black_alpha(90),
            })
    }

    fn toolbar(&mut self, ui: &mut Ui, rect: Rect, theme: &Theme, style: &MapStyle) {
        let p = &theme.palette;
        let left =
            Rect::from_min_size(rect.min + vec2(12.0, 12.0), vec2(rect.width() - 24.0, 40.0));
        ui.scope_builder(UiBuilder::new().max_rect(left), |ui| {
            ui.horizontal(|ui| {
                Self::card_frame(theme, style).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        for m in MapMode::ALL {
                            let mut on = self.mode.same_kind(m);
                            if widgets::toggle_icon_button(ui, m.icon(), &mut on, m.name())
                                .clicked()
                                && !self.mode.same_kind(m)
                            {
                                self.mode = match m {
                                    MapMode::Buildings(_) => MapMode::Buildings(self.building),
                                    m => m,
                                };
                            }
                        }
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new(self.mode.name())
                                .font(theme.strong_font(13.0))
                                .color(p.text),
                        );
                        if !self.layers.is_empty() {
                            ui.add_space(2.0);
                            ui.separator();
                            for (i, l) in self.layers.iter().enumerate() {
                                let on = self.layer == Some(i);
                                if layer_button(ui, l.icon, &l.name, on, &l.tip).clicked() {
                                    self.layer = if on { None } else { Some(i) };
                                }
                            }
                            ui.add_space(4.0);
                            ui.separator();
                        }
                        if let MapMode::Buildings(i) = self.mode {
                            let names = self
                                .scene
                                .as_ref()
                                .map(|s| s.buildings.clone())
                                .unwrap_or_default();
                            let mut chosen = i;
                            egui::ComboBox::from_id_salt(("march_map_building", self.id))
                                .selected_text(
                                    names
                                        .get(i)
                                        .map(|n| crate::card::readable(n))
                                        .unwrap_or_default(),
                                )
                                .width(150.0)
                                .show_ui(ui, |ui| {
                                    for (k, n) in names.iter().enumerate() {
                                        ui.selectable_value(
                                            &mut chosen,
                                            k,
                                            crate::card::readable(n),
                                        );
                                    }
                                });
                            if chosen != i {
                                self.building = chosen;
                                self.mode = MapMode::Buildings(chosen);
                            }
                        }
                        ui.add_space(4.0);
                    });
                });
                ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                    Self::card_frame(theme, style).show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 2.0;
                            ui.label(
                                RichText::new(format!("{:.0}%", self.camera.zoom * 100.0))
                                    .font(theme.code_font())
                                    .color(p.text_weak),
                            );
                            ui.add_space(4.0);
                            if widgets::icon_button(
                                ui,
                                icons::GLOBE_HEMISPHERE_WEST,
                                "Whole map (Home)",
                            )
                            .clicked()
                            {
                                self.fit_map();
                            }
                            let can_fit = self.selection.is_some();
                            let r = ui.add_enabled_ui(can_fit, |ui| {
                                widgets::icon_button(ui, icons::CROSSHAIR, "Fit the selection (F)")
                            });
                            if r.inner.clicked() {
                                self.fit_selection();
                            }
                            if self.look.is_some() {
                                widgets::toggle_icon_button(
                                    ui,
                                    icons::MOUNTAINS,
                                    &mut self.game_look,
                                    "The game's own look (terrain, water, rivers)",
                                );
                            }
                            widgets::toggle_icon_button(
                                ui,
                                icons::LIST_BULLETS,
                                &mut self.show_legend,
                                "Legend",
                            );
                        });
                    });
                });
            });
        });
    }

    /// The filter preview's count badge, top centre under the toolbar.
    fn highlight_badge(&mut self, ui: &mut Ui, rect: Rect, theme: &Theme, style: &MapStyle) {
        let Some((h, _)) = &self.highlight else {
            return;
        };
        let (label, note) = (h.label.clone(), h.note.clone());
        let p = &theme.palette;
        let mut fit = false;
        let mut close = false;
        // In the toolbar row when there is room between its two cards,
        // else under it.
        let below = if rect.width() >= 1100.0 { 12.0 } else { 60.0 };
        egui::Area::new(ui.scope_id().with(("march_map_highlight", self.id)))
            .order(egui::Order::Middle)
            .movable(false)
            .fixed_pos(rect.center_top() + vec2(0.0, below))
            .pivot(Align2::CENTER_TOP)
            .constrain_to(rect)
            .show(ui.ctx(), |ui| {
                Self::card_frame(theme, style).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let (r, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                        ui.painter().rect(
                            r.shrink(1.0),
                            CornerRadius::same(3),
                            style.highlight.gamma_multiply(0.55),
                            Stroke::new(1.5, style.highlight),
                            StrokeKind::Inside,
                        );
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 1.0;
                            ui.label(
                                RichText::new(&label)
                                    .font(theme.strong_font(13.0))
                                    .color(p.text),
                            );
                            if let Some(n) = &note {
                                ui.label(RichText::new(n).color(p.text_weak).size(11.5));
                            }
                        });
                        ui.add_space(6.0);
                        fit =
                            widgets::icon_button(ui, icons::CROSSHAIR, "Fit the matches").clicked();
                        close = widgets::icon_button(ui, icons::X, "Clear the highlight").clicked();
                    });
                });
            });
        if fit {
            self.fit_highlight();
        }
        if close {
            self.dismiss_highlight();
        }
    }

    fn legend_ui(&mut self, ui: &mut Ui, rect: Rect, theme: &Theme, style: &MapStyle) {
        let scene = self.scene.as_ref().expect("ready");
        let legend: Legend = modes::legend(scene, self.mode);
        let p = &theme.palette;
        if rect.height() < 160.0 || rect.width() < 320.0 {
            return;
        }
        // Countries in the political legend show their flags.
        let flags: Vec<Option<egui::TextureHandle>> = legend
            .entries
            .iter()
            .map(|e| {
                if self.mode != MapMode::Political {
                    return None;
                }
                let tag = scene
                    .map
                    .countries()
                    .find(|c| c.name == e.label)
                    .map(|c| c.tag.clone())?;
                self.flags.get(ui.ctx(), &tag)
            })
            .collect();
        let any_flag = flags.iter().any(Option::is_some);
        egui::Area::new(ui.scope_id().with(("march_map_legend", self.id)))
            // Above the dialog when the view is inside one (map picker).
            .order(if ui.layer_id().order == egui::Order::Background {
                egui::Order::Middle
            } else {
                egui::Order::Tooltip
            })
            .movable(false)
            .fixed_pos(rect.left_bottom() + vec2(12.0, -12.0))
            .pivot(Align2::LEFT_BOTTOM)
            .constrain_to(rect)
            .show(ui.ctx(), |ui| {
                Self::card_frame(theme, style).show(ui, |ui| {
                    ui.set_max_width(226.0);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 3.0;
                        ui.label(
                            RichText::new(legend.title.to_uppercase())
                                .font(theme.strong_font(10.5))
                                .color(p.text_faint)
                                .extra_letter_spacing(theme.metrics.caps_spacing),
                        );
                        for (e, flag) in legend.entries.iter().zip(&flags) {
                            ui.horizontal(|ui| {
                                if any_flag {
                                    // Flags and swatches line up.
                                    flag_swatch(ui, vec2(18.0, 12.0), flag.as_ref(), e.color);
                                } else {
                                    let (r, _) =
                                        ui.allocate_exact_size(vec2(12.0, 12.0), Sense::hover());
                                    ui.painter().rect(
                                        r.shrink(0.5),
                                        CornerRadius::same(2),
                                        e.color,
                                        Stroke::new(1.0, Color32::from_black_alpha(120)),
                                        StrokeKind::Inside,
                                    );
                                }
                                ui.label(RichText::new(&e.label).color(p.text).size(12.0));
                                if let Some(v) = &e.value {
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        ui.label(RichText::new(v).color(p.text_weak).size(11.5));
                                    });
                                }
                            });
                        }
                        if let Some(g) = &legend.gradient {
                            let (r, _) = ui.allocate_exact_size(vec2(210.0, 10.0), Sense::hover());
                            let mut mesh = egui::Mesh::default();
                            mesh.colored_vertex(r.left_top(), g.low);
                            mesh.colored_vertex(r.right_top(), g.high);
                            mesh.colored_vertex(r.right_bottom(), g.high);
                            mesh.colored_vertex(r.left_bottom(), g.low);
                            mesh.add_triangle(0, 1, 2);
                            mesh.add_triangle(0, 2, 3);
                            ui.painter().add(mesh);
                            ui.painter().rect_stroke(
                                r,
                                0.0,
                                Stroke::new(1.0, Color32::from_black_alpha(120)),
                                StrokeKind::Inside,
                            );
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(&g.low_label).color(p.text_weak).size(11.0));
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui.label(
                                        RichText::new(&g.high_label).color(p.text_weak).size(11.0),
                                    );
                                });
                            });
                        }
                        if let Some(n) = &legend.note {
                            ui.label(RichText::new(n).color(p.text_weak).size(11.5));
                        }
                    });
                });
            });
    }

    fn hover_card_ui(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        pointer: Pos2,
        card: &HoverCard,
        theme: &Theme,
        style: &MapStyle,
    ) {
        // The hovered province's owner's flag.
        let owner = self.scene.as_ref().and_then(|scene| {
            let layered = scene.layered();
            let state = layered.state(layered.state_of(self.hovered?)?)?;
            state.owner.clone()
        });
        let flag = owner.and_then(|tag| self.flags.get(ui.ctx(), &tag));
        let flag = flag.as_ref();
        let p = &theme.palette;
        let width = 260.0;
        let mut pos = pointer + vec2(18.0, 18.0);
        if pos.x + width > rect.right() - 8.0 {
            pos.x = pointer.x - width - 18.0;
        }
        let est_h = 44.0 + 18.0 * card.rows.len() as f32;
        if pos.y + est_h > rect.bottom() - 8.0 {
            pos.y = (pointer.y - est_h - 12.0).max(rect.top() + 8.0);
        }
        egui::Area::new(ui.scope_id().with(("march_map_hover", self.id)))
            .order(egui::Order::Tooltip)
            .fixed_pos(pos)
            .interactable(false)
            .show(ui.ctx(), |ui| {
                Self::card_frame(theme, style)
                    .inner_margin(egui::Margin::symmetric(10, 8))
                    .show(ui, |ui| {
                        ui.set_width(width - 20.0);
                        ui.spacing_mut().item_spacing.y = 2.0;
                        ui.label(
                            RichText::new(&card.title)
                                .font(theme.heading_font(15.0))
                                .color(p.text),
                        );
                        if let Some((owner, color)) = &card.owner {
                            ui.horizontal(|ui| {
                                let size = if flag.is_some() {
                                    vec2(24.0, 15.0)
                                } else {
                                    vec2(16.0, 11.0)
                                };
                                flag_swatch(ui, size, flag, *color);
                                ui.label(
                                    RichText::new(owner)
                                        .font(theme.strong_font(12.5))
                                        .color(p.text),
                                );
                            });
                        }
                        ui.add_space(3.0);
                        for (k, v) in &card.rows {
                            let mut job = LayoutJob::default();
                            job.wrap.max_width = width - 20.0;
                            job.append(
                                &format!("{k}  "),
                                0.0,
                                TextFormat::simple(theme.body_font(11.5), p.text_faint),
                            );
                            job.append(
                                v,
                                0.0,
                                TextFormat::simple(theme.body_font(12.0), p.text_weak),
                            );
                            ui.label(job);
                        }
                        if let Some(d) = &card.detail {
                            ui.add_space(2.0);
                            ui.label(RichText::new(d).color(p.accent).size(12.0));
                        }
                    });
            });
    }

    fn loading_ui(&self, ui: &mut Ui, rect: Rect, waited: f32) {
        let theme = Theme::current(ui.ctx());
        let p = &theme.palette;
        ui.scope_builder(UiBuilder::new().max_rect(rect), |ui| {
            ui.add_space((rect.height() * 0.4).max(0.0));
            ui.vertical_centered(|ui| {
                ui.add(egui::Spinner::new().size(22.0).color(p.accent));
                ui.add_space(8.0);
                ui.label(
                    RichText::new("Loading the map…")
                        .font(theme.heading_font(16.0))
                        .color(p.text),
                );
                if waited > 1.5 {
                    ui.label(
                        RichText::new(
                            "The first time reads the game's files; later opens use the cache.",
                        )
                        .color(p.text_weak)
                        .size(12.0),
                    );
                }
            });
        });
    }
}

/// A toolbar toggle with an icon and a name, highlighted while `on`.
fn layer_button(ui: &mut Ui, icon: &str, name: &str, on: bool, tip: &str) -> egui::Response {
    let theme = Theme::current(ui.ctx());
    let p = &theme.palette;
    let font = theme.strong_font(13.0);
    let text = ui
        .painter()
        .layout_no_wrap(format!("{icon}  {name}"), font, Color32::WHITE);
    let h = ui.spacing().interact_size.y.max(26.0);
    let size = vec2(text.size().x + 20.0, h);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, name));
    let t = widgets::anim::hover_t(ui, resp.id, resp.hovered());
    let s = widgets::anim::select_t(ui, resp.id, on);
    let lerp = widgets::anim::lerp_color;
    let fill = lerp(lerp(Color32::TRANSPARENT, p.bg_raised, t), p.accent_soft, s);
    let stroke = lerp(Color32::TRANSPARENT, p.accent.gamma_multiply(0.7), s);
    ui.painter().rect(
        rect,
        theme.radius(),
        fill,
        Stroke::new(1.0, stroke),
        StrokeKind::Inside,
    );
    let color = lerp(lerp(p.text_weak, p.text, t), p.accent, s);
    ui.painter()
        .galley_with_override_text_color(rect.center() - text.size() / 2.0, text, color);
    resp.on_hover_text(tip)
}

/// A country's flag (or, without one, its colour) in a thin dark frame.
fn flag_swatch(ui: &mut Ui, size: Vec2, flag: Option<&egui::TextureHandle>, color: Color32) {
    let (r, _) = ui.allocate_exact_size(size, Sense::hover());
    match flag {
        Some(tex) => {
            ui.painter().image(
                tex.id(),
                r,
                Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                Color32::WHITE,
            );
        }
        None => {
            ui.painter().rect_filled(r, CornerRadius::same(1), color);
        }
    }
    ui.painter().rect_stroke(
        r,
        CornerRadius::same(1),
        Stroke::new(1.0, Color32::from_black_alpha(140)),
        StrokeKind::Inside,
    );
}

/// A dimmed fill: grey, darker, covering most of what is under it.
fn dim(c: [u8; 4]) -> [u8; 4] {
    let l = (c[0] as f32 * 0.299 + c[1] as f32 * 0.587 + c[2] as f32 * 0.114) * 0.5 + 40.0;
    let v = l.clamp(0.0, 255.0) as u8;
    [v, v, v.saturating_add(6), c[3].max(215)]
}
