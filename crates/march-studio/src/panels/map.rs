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

use crate::layout::STATE_DIR;
use egui::{Rect, Ui, pos2};
use march_gamepack::GamePack;
use march_map::{Map, ProvinceId};
use march_studio_map::{Loaded, MapMode, MapSelection, MapSpec, MapView};
use march_studio_ui::{Picked, Selection, StudioCtx};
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

/// The provinces of what a selection or highlight names.
fn provinces_of(map: &Map, sel: &Selection) -> Vec<ProvinceId> {
    match sel {
        Selection::State(s) => map
            .state(*s)
            .map(|s| s.provinces.clone())
            .unwrap_or_default(),
        Selection::Province(p) => vec![*p],
        Selection::Country(tag) => map
            .country_states(tag)
            .into_iter()
            .filter_map(|s| map.state(s))
            .flat_map(|s| s.provinces.clone())
            .collect(),
        _ => Vec::new(),
    }
}

fn provinces_of_picked(map: &Map, picked: &Picked) -> Vec<ProvinceId> {
    let one = |s: Selection| provinces_of(map, &s);
    match picked {
        Picked::State(s) => one(Selection::State(*s)),
        Picked::Province(p) => vec![*p],
        Picked::Country(c) => one(Selection::Country(c.clone())),
        Picked::States(v) => v.iter().flat_map(|s| one(Selection::State(*s))).collect(),
        Picked::Provinces(v) => v.clone(),
        Picked::Countries(v) => v
            .iter()
            .flat_map(|c| one(Selection::Country(c.clone())))
            .collect(),
    }
}

fn is_map_selection(sel: &Selection) -> bool {
    matches!(
        sel,
        Selection::State(_) | Selection::Province(_) | Selection::Country(_)
    )
}

pub struct MapPanel {
    view: MapView,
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
}

impl MapPanel {
    /// The map of `pack`'s game installed at `install`; loading starts on
    /// the first [`MapPanel::tick`].
    pub fn new(root: &Path, pack: Arc<dyn GamePack>, install: Option<PathBuf>) -> MapPanel {
        let saved = load_saved(root);
        let mut view = MapView::new();
        if let Some(s) = &saved {
            if let Some(m) = mode_named(&s.mode, s.building) {
                view.set_mode(m);
            }
            view.game_look = s.game_look;
        }
        MapPanel {
            view,
            root: root.to_owned(),
            spec: Some(MapSpec::with_install(pack, install)),
            restored: saved.is_none(),
            last_written: saved.clone(),
            saved,
            written_at: Instant::now(),
            synced: Selection::None,
            fly: false,
            fit_box: None,
        }
    }

    /// Shows an already loaded map (tests, tools).
    pub fn set_loaded(&mut self, loaded: Loaded) {
        let (mode, look) = (self.view.mode(), self.view.game_look);
        self.view = MapView::with_loaded(loaded);
        self.view.set_mode(mode);
        self.view.game_look = look;
        self.spec = None;
        self.synced = Selection::None;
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
        if *cx.selection != self.synced && self.view.map().is_some() {
            let sel = cx.selection.clone();
            self.apply(&sel);
            self.synced = sel;
        }
        // "Show on map" of a highlight (filter preview): fit to it.
        if cx.highlight.take_fit()
            && let (Some(map), Some(h)) = (self.view.map(), cx.highlight.get())
        {
            self.fit_box = provinces_box(map, provinces_of_picked(map, &h.objects));
            self.fly = false;
        }
        let before = self.view.selection().cloned();
        let alt = ui.input(|i| i.modifiers.alt);
        self.view.ui(ui, cx);
        let ready = self.view.map().is_some() && self.view.view_rect().is_positive();
        if !ready {
            return;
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
            *cx.selection = sel.clone();
            self.synced = sel;
            self.fly = false;
        }
        // Fly to a selection made elsewhere.
        if self.fly {
            self.fly = false;
            let map = self.view.map().expect("ready").clone();
            self.fit_box = provinces_box(&map, provinces_of(&map, &self.synced));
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
