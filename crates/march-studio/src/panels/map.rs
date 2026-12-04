//! The Map scene tab (Studio part 2): the project's game map
//! (`march_studio_map::MapView`), loaded in the background when the
//! project opens, with selections mirrored both ways:
//!
//! - a click on the map selects the state (`Selection::State`); Alt+click,
//!   or a click on water, the province (`Selection::Province`);
//! - selecting a state, province or country anywhere else (Hierarchy,
//!   Inspector chips) selects it on the map and flies there.
//!
//! The map mode, game look and camera are remembered per project in
//! `.march-studio/map.json`. The loaded map is published to every view with
//! `march_studio_ui::shared::set_map`.
//!
//! Studio part 4 adds editing modes over the map ([`MapEdit`]): toolbar
//! layers, one at a time, each drawing through the map's one
//! `march_studio_map::MapOverlay` slot. **Setup** (track F, `map_setup`)
//! redraws the 1936 map; **Army** (track E) shows a setup's divisions as
//! counters to drag, select and place (`march_studio_army::ArmyLayer`).
//! Part 5 adds **States** (`map_states`): moving provinces between states,
//! new states, terrain.

use crate::layout::STATE_DIR;
use crate::panels::map_setup::{self, SetupMode};
use crate::panels::map_states::{self, StatesMode};
use egui::{Rect, Ui, pos2};
use march_gamepack::GamePack;
use march_map::{Layered, Map, ProvinceId};
use march_studio_map::{Loaded, MapMode, MapSelection, MapSpec, MapView};
use march_studio_ui::{Selection, StudioCtx};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub const MAP_FILE: &str = "map.json";
const SAVE_EVERY: Duration = Duration::from_secs(2);

/// What is remembered of the map per project.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SavedMap {
    /// [`MapMode::name`].
    pub mode: String,
    /// Building shown by the buildings mode.
    #[serde(default)]
    pub building: usize,
    #[serde(default = "yes")]
    pub game_look: bool,
    /// Camera: map point at the centre of the view, and zoom.
    pub center: [f32; 2],
    pub zoom: f32,
}

fn yes() -> bool {
    true
}

pub fn map_state_path(root: &Path) -> PathBuf {
    root.join(STATE_DIR).join(MAP_FILE)
}

/// The saved map state, if there is a readable one.
pub fn load_saved(root: &Path) -> Option<SavedMap> {
    let text = std::fs::read_to_string(map_state_path(root)).ok()?;
    serde_json::from_str::<SavedMap>(&text)
        .ok()
        .filter(|s| s.zoom.is_finite() && s.zoom > 0.0)
        .filter(|s| s.center.iter().all(|c| c.is_finite()))
}

pub fn save(root: &Path, saved: &SavedMap) -> std::io::Result<()> {
    let path = map_state_path(root);
    std::fs::create_dir_all(path.parent().expect("has parent"))?;
    let text = serde_json::to_string_pretty(saved).map_err(std::io::Error::other)?;
    std::fs::write(path, text)
}

/// `MapMode` from its name (and the building index).
pub fn mode_named(name: &str, building: usize) -> Option<MapMode> {
    MapMode::ALL
        .into_iter()
        .find(|m| m.name() == name)
        .map(|m| match m {
            MapMode::Buildings(_) => MapMode::Buildings(building),
            m => m,
        })
}

/// The bounding box (map pixels) of some provinces.
pub fn provinces_box(map: &Map, provinces: impl IntoIterator<Item = ProvinceId>) -> Option<Rect> {
    let mut r: Option<Rect> = None;
    for p in provinces {
        let Some(p) = map.province(p).filter(|p| p.pixels > 0) else {
            continue;
        };
        let b = Rect::from_min_max(
            pos2(p.bbox.x0 as f32, p.bbox.y0 as f32),
            pos2(p.bbox.x1 as f32 + 1.0, p.bbox.y1 as f32 + 1.0),
        );
        r = Some(r.map_or(b, |r| r.union(b)));
    }
    r
}

/// The provinces of what a selection or highlight names (states as the
/// mod has them).
fn provinces_of(layered: Layered<'_>, sel: &Selection) -> Vec<ProvinceId> {
    let map = layered.map;
    match sel {
        Selection::State(s) => layered
            .state(*s)
            .map(|s| s.provinces.clone())
            .unwrap_or_default(),
        Selection::Province(p) => vec![*p],
        Selection::Country(tag) => {
            let all: Vec<ProvinceId> = map
                .country_states(tag)
                .into_iter()
                .filter_map(|s| map.state(s))
                .flat_map(|s| s.provinces.clone())
                .collect();
            // The home continent (the capital's), not the colonies.
            let home = map
                .country(tag)
                .and_then(|c| c.capital)
                .and_then(|s| map.state(s))
                .and_then(|s| s.provinces.first())
                .and_then(|p| map.province(*p))
                .map(|p| p.def.continent);
            let near: Vec<ProvinceId> = all
                .iter()
                .copied()
                .filter(|p| {
                    map.province(*p)
                        .is_some_and(|q| Some(q.def.continent) == home)
                })
                .collect();
            if near.is_empty() { all } else { near }
        }
        _ => Vec::new(),
    }
}

fn is_map_selection(sel: &Selection) -> bool {
    matches!(
        sel,
        Selection::State(_) | Selection::States(_) | Selection::Province(_) | Selection::Country(_)
    )
}

/// What the map edits (Studio parts 4 and 5), the toolbar layer that is
/// on: nothing (the map modes only), the 1936 setup, a setup's army, or
/// the states.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MapEdit {
    #[default]
    View,
    Setup,
    Army,
    States,
}

/// Index of the Army layer in the map's toolbar (after Setup).
pub const ARMY_LAYER: usize = map_setup::SETUP_LAYER + 1;
/// Index of the States layer in the map's toolbar (after Army).
pub const STATES_LAYER: usize = ARMY_LAYER + 1;

/// The toolbar's layer buttons: Setup, Army, States.
pub fn layers() -> Vec<march_studio_map::MapLayer> {
    let mut layers = map_setup::layers();
    debug_assert_eq!(layers.len(), ARMY_LAYER);
    layers.push(march_studio_map::MapLayer {
        icon: march_studio_ui::icons::SWORD,
        name: "Army".into(),
        tip: "A setup's divisions on the map: drag a counter to move them, click one to \
              edit them, place new ones"
            .into(),
    });
    debug_assert_eq!(layers.len(), STATES_LAYER);
    layers.push(map_states::layer());
    layers
}

/// The project's setups that own an army, with a name to show
/// (`Belgium (BEL)`).
pub fn army_setups(cx: &StudioCtx) -> Vec<(march_edit::DeclPath, String)> {
    use march_studio_army::model::ArmyModel;
    let game = cx.ws.latest_check().and_then(|c| c.game.clone());
    let names = march_studio_ui::maplit::Names::cached(game.as_ref());
    cx.ws
        .decls()
        .into_iter()
        .filter(|d| {
            d.keyword == march_studio_army::syntax::SETUP
                && d.path.segments.len() == 1
                && !d.read_only
        })
        .filter(|d| {
            cx.ws
                .document(&d.path.file)
                .and_then(|doc| ArmyModel::read(&doc.text, &d.path).ok())
                .is_some_and(|m| m.army.is_some())
        })
        .map(|d| {
            let tag = d.name.clone();
            let name = names
                .country(&tag)
                .map_or_else(|| tag.clone(), |n| format!("{n} ({tag})"));
            (d.path, name)
        })
        .collect()
}

pub struct MapPanel {
    view: MapView,
    /// The Army mode's layer.
    army: march_studio_army::ArmyLayer,
    /// The army overlay is in the map's overlay slot.
    army_on: bool,
    root: PathBuf,
    /// Where to load from; `Err` explains why there is no map.
    spec: Option<Result<MapSpec, march_studio_map::Unavailable>>,
    saved: Option<SavedMap>,
    /// The saved camera was applied (or there was none).
    restored: bool,
    last_written: Option<SavedMap>,
    written_at: Instant,
    /// The selection last mirrored between the Studio and the map.
    synced: Selection,
    /// Fly to the selection the next time the map is shown.
    fly: bool,
    /// Fit the camera to this box the next time the map is shown.
    fit_box: Option<Rect>,
    /// The Setup mode: redrawing the 1936 map (Studio part 4).
    setup: SetupMode,
    /// The States mode: moving provinces, new states (Studio part 5).
    states: StatesMode,
}

impl MapPanel {
    /// The map of `pack`'s game installed at `install`; loading starts on
    /// the first [`MapPanel::tick`].
    pub fn new(root: &Path, pack: Arc<dyn GamePack>, install: Option<PathBuf>) -> MapPanel {
        let saved = load_saved(root);
        let mut view = MapView::new();
        view.set_layers(layers());
        if let Some(s) = &saved {
            if let Some(m) = mode_named(&s.mode, s.building) {
                view.set_mode(m);
            }
            view.game_look = s.game_look;
        }
        MapPanel {
            view,
            army: march_studio_army::ArmyLayer::new(),
            army_on: false,
            root: root.to_owned(),
            spec: Some(MapSpec::with_install(pack, install)),
            restored: saved.is_none(),
            last_written: saved.clone(),
            saved,
            written_at: Instant::now(),
            synced: Selection::None,
            fly: false,
            fit_box: None,
            setup: SetupMode::new(),
            states: StatesMode::new(),
        }
    }

    /// Shows an already loaded map (tests, tools).
    pub fn set_loaded(&mut self, loaded: Loaded) {
        let (mode, look) = (self.view.mode(), self.view.game_look);
        self.view = MapView::with_loaded(loaded);
        self.view.set_layers(layers());
        self.view.set_mode(mode);
        self.view.game_look = look;
        self.spec = None;
        self.synced = Selection::None;
        self.army_on = false;
    }

    /// The editing mode over the map: the toolbar layer that is on.
    pub fn edit(&self) -> MapEdit {
        match self.view.layer() {
            Some(map_setup::SETUP_LAYER) => MapEdit::Setup,
            Some(ARMY_LAYER) => MapEdit::Army,
            Some(STATES_LAYER) => MapEdit::States,
            _ => MapEdit::View,
        }
    }

    /// The state-wide building that is a state's infrastructure, from the
    /// game's pack info (`None`: the game has none): the Supply mode shows
    /// it, the States mode's new states copy it.
    pub fn set_infrastructure_building(&mut self, building: Option<&str>) {
        self.view.set_infrastructure(building.map(str::to_owned));
        self.states.infrastructure = building.map(str::to_owned);
    }

    /// Switches the editing mode (one layer at a time; each takes the
    /// map's overlay slot when it comes on).
    pub fn set_edit(&mut self, edit: MapEdit) {
        self.view.set_layer(match edit {
            MapEdit::View => None,
            MapEdit::Setup => Some(map_setup::SETUP_LAYER),
            MapEdit::Army => Some(ARMY_LAYER),
            MapEdit::States => Some(STATES_LAYER),
        });
    }

    /// The Army mode's layer.
    pub fn army(&self) -> &march_studio_army::ArmyLayer {
        &self.army
    }

    pub fn army_mut(&mut self) -> &mut march_studio_army::ArmyLayer {
        &mut self.army
    }

    /// The army overlay in or out of the overlay slot as the Army layer
    /// comes on or goes off. Setup's own overlay is `map_setup`'s; it is
    /// left alone when Setup took the slot over.
    fn sync_army_overlay(&mut self) {
        let on = self.edit() == MapEdit::Army;
        // Setup going off (Setup → Army) empties the slot a frame later.
        if on && self.army_on && self.view.overlay_mut().is_none() {
            self.army_on = false;
        }
        if on == self.army_on {
            return;
        }
        self.army_on = on;
        self.army.overlay.set_placing(false);
        if on {
            self.view
                .set_overlay(Some(Box::new(self.army.overlay.clone())));
        } else if !matches!(self.edit(), MapEdit::Setup | MapEdit::States) {
            self.view.set_overlay(None);
        }
    }

    pub fn view(&self) -> &MapView {
        &self.view
    }

    pub fn view_mut(&mut self) -> &mut MapView {
        &mut self.view
    }

    pub fn map(&self) -> Option<&Arc<Map>> {
        self.view.map()
    }

    /// The states as the project's setups start them (shown on the map;
    /// also given to the map picker).
    pub fn state_override(&self) -> Option<Arc<march_map::StateOverride>> {
        self.view.state_override().cloned()
    }

    pub fn setup(&self) -> &SetupMode {
        &self.setup
    }

    pub fn setup_mut(&mut self) -> &mut SetupMode {
        &mut self.setup
    }

    pub fn states(&self) -> &StatesMode {
        &self.states
    }

    pub fn states_mut(&mut self) -> &mut StatesMode {
        &mut self.states
    }

    /// Turns the Setup mode on or off (the toolbar's "Setup" button).
    pub fn set_setup_mode(&mut self, on: bool) {
        self.view.set_layer(on.then_some(map_setup::SETUP_LAYER));
    }

    pub fn setup_mode(&self) -> bool {
        self.view.layer() == Some(map_setup::SETUP_LAYER)
    }

    /// Every frame, after [`MapPanel::tick`]: the project's state setups
    /// on the map and for the Inspector (see `map_setup`).
    pub fn sync_setup(&mut self, ctx: &egui::Context, ws: &march_edit::Workspace) {
        self.setup.sync(ctx, ws, &mut self.view);
        let world = self.setup.world().clone();
        self.states.sync(ctx, &mut self.view, &world);
    }

    /// Every frame, shown or not: starts and polls loading, publishes the
    /// map, saves the mode and camera now and then.
    pub fn tick(&mut self, ctx: &egui::Context) {
        match self.spec.take() {
            Some(Ok(spec)) => self.view.load(spec, ctx),
            Some(Err(reason)) => self.view = MapView::unavailable(reason),
            None => {}
        }
        self.view.poll();
        march_studio_ui::shared::set_map(ctx, self.view.map().cloned());
        if self.written_at.elapsed() >= SAVE_EVERY {
            self.written_at = Instant::now();
            self.save_if_changed();
        }
    }

    /// What would be saved now (`None` before the map was shown).
    pub fn current(&self) -> Option<SavedMap> {
        if !self.restored || self.view.map().is_none() || !self.view.view_rect().is_positive() {
            return None;
        }
        let cam = self.view.camera();
        let building = match self.view.mode() {
            MapMode::Buildings(i) => i,
            _ => 0,
        };
        Some(SavedMap {
            mode: self.view.mode().name().to_owned(),
            building,
            game_look: self.view.game_look,
            center: [cam.center.x, cam.center.y],
            zoom: cam.target_zoom(),
        })
    }

    /// Writes `.march-studio/map.json` when the mode or camera changed.
    pub fn save_if_changed(&mut self) {
        if let Some(now) = self.current()
            && self.last_written.as_ref() != Some(&now)
            && save(&self.root, &now).is_ok()
        {
            self.last_written = Some(now);
        }
    }

    /// Mirrors a selection made elsewhere onto the map.
    fn apply(&mut self, sel: &Selection) {
        // Several states are drawn as selected (Setup mode).
        let marked = match sel {
            Selection::States(states) => self.view.scene().map(|sc| {
                let l = sc.layered();
                states
                    .iter()
                    .filter_map(|s| l.state(*s))
                    .flat_map(|s| s.provinces.iter().copied())
                    .collect()
            }),
            _ => None,
        };
        self.view.set_marked(marked);
        match sel {
            Selection::State(s) => self.view.select_state(*s),
            Selection::Province(p) => {
                let owner = self
                    .view
                    .map()
                    .and_then(|m| m.owner_of(*p))
                    .map(str::to_owned);
                self.view.set_selection(Some(MapSelection {
                    province: *p,
                    state: None,
                    owner,
                }));
            }
            _ => self.view.clear_selection(),
        }
        self.fly = is_map_selection(sel);
    }

    /// The tab.
    pub fn ui(&mut self, ui: &mut Ui, cx: &mut StudioCtx) {
        // "Show on map" of an army: Army mode for that setup.
        if let Some(decl) = march_studio_army::shared::take_army_mode(ui.ctx()) {
            self.army.decl = Some(decl);
            self.set_edit(MapEdit::Army);
        }
        self.sync_army_overlay();
        let setups = if self.edit() == MapEdit::Army {
            let setups = army_setups(cx);
            self.army.choose_setup(&setups);
            self.army.sync(&*cx);
            setups
        } else {
            Vec::new()
        };
        if *cx.selection != self.synced && self.view.map().is_some() {
            let sel = cx.selection.clone();
            self.apply(&sel);
            self.synced = sel;
        }
        let before = self.view.selection().cloned();
        let alt = ui.input(|i| i.modifiers.alt);
        self.view.ui(ui, cx);
        self.setup.after_ui(ui, cx, &mut self.view);
        self.states
            .after_ui(ui, cx, &mut self.view, &mut self.setup);
        let ready = self.view.map().is_some() && self.view.view_rect().is_positive();
        if !ready {
            return;
        }
        // A layer switched in the toolbar this frame: its overlay now.
        self.sync_army_overlay();
        if self.edit() == MapEdit::Army && self.army_on {
            self.army.handle(cx);
            let rect = self.view.view_rect();
            self.army.controls_ui(ui, rect, cx, &setups);
        }
        if !self.restored {
            self.restored = true;
            if let Some(s) = &self.saved {
                let view = self.view.view_rect();
                // `fit` keeps a 40-point margin around what it shows.
                let shown = (view.size() - egui::vec2(80.0, 80.0)).max(egui::vec2(32.0, 32.0));
                let world = Rect::from_center_size(pos2(s.center[0], s.center[1]), shown / s.zoom);
                self.view.camera_mut().fit(view, world, true);
            }
        }
        // Map → Studio.
        let after = self.view.selection().cloned();
        if after != before {
            let sel = match after {
                Some(s) => match s.state {
                    Some(st) if !alt => Selection::State(st),
                    _ => {
                        // Water, or Alt+click: the province alone.
                        let province = s.province;
                        self.view
                            .set_selection(Some(MapSelection { state: None, ..s }));
                        Selection::Province(province)
                    }
                },
                None if is_map_selection(cx.selection) => Selection::None,
                None => cx.selection.clone(),
            };
            self.view.set_marked(None);
            *cx.selection = sel.clone();
            self.synced = sel;
            self.fly = false;
        }
        // Fly to a selection made elsewhere.
        if self.fly {
            self.fly = false;
            let map = self.view.map().expect("ready").clone();
            let scene = self.view.scene().expect("ready");
            self.fit_box = provinces_box(&map, provinces_of(scene.layered(), &self.synced));
        }
        if let Some(b) = self.fit_box.take() {
            let view = self.view.view_rect();
            let pad = b.size().max_elem() * 0.6 + 8.0;
            self.view.camera_mut().fit(view, b.expand(pad), false);
            ui.ctx().request_repaint();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_map_round_trip_and_bad_files() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(load_saved(dir.path()), None);
        let s = SavedMap {
            mode: "Buildings".into(),
            building: 2,
            game_look: false,
            center: [10.0, 20.5],
            zoom: 3.25,
        };
        save(dir.path(), &s).unwrap();
        assert_eq!(load_saved(dir.path()), Some(s));
        std::fs::write(map_state_path(dir.path()), "{ nope").unwrap();
        assert_eq!(load_saved(dir.path()), None);
        std::fs::write(
            map_state_path(dir.path()),
            r#"{"mode":"Political","center":[1,2],"zoom":0}"#,
        )
        .unwrap();
        assert_eq!(load_saved(dir.path()), None, "zoom 0 is not a camera");
    }

    #[test]
    fn modes_by_name() {
        for m in MapMode::ALL {
            assert_eq!(mode_named(m.name(), 0), Some(m));
        }
        assert_eq!(mode_named("Buildings", 3), Some(MapMode::Buildings(3)));
        assert_eq!(mode_named("Nope", 0), None);
    }
}
