//! The shell's side of the picker: takes a view's pending request, loads
//! the map once, shows the modal and applies the chosen edits.

use super::{Base, Catalog, MapPicker, PickOutcome, PickerMap};
use crate::load::{Loading, MapSpec, Unavailable};
use crate::view::MapView;
use march_edit::Workspace;
use march_map::Map;
use march_studio_ui::PickedItem;
use march_studio_ui::{Picker, Toasts};
use std::sync::Arc;

enum MapState {
    /// Not needed yet.
    Idle,
    Loading(Loading),
    Ready(Arc<Map>),
    Missing(Unavailable),
}

/// Owns the open picker and the map it shows. One per project.
pub struct PickerHost {
    open: Option<MapPicker>,
    map: MapState,
    /// The last picker's view (camera, scene), reused by the next.
    spare_view: Option<MapView>,
    /// The mod's setups over the game's states (as the Map tab shows them).
    over: Option<Arc<march_map::StateOverride>>,
}

impl Default for PickerHost {
    fn default() -> Self {
        PickerHost::new()
    }
}

impl PickerHost {
    /// Loads the project's map the first time a picker opens.
    pub fn new() -> PickerHost {
        PickerHost {
            open: None,
            map: MapState::Idle,
            spare_view: None,
            over: None,
        }
    }

    /// With a map already loaded.
    pub fn with_map(map: Arc<Map>) -> PickerHost {
        PickerHost {
            map: MapState::Ready(map),
            ..PickerHost::new()
        }
    }

    /// Without a map: pickers are lists.
    pub fn without_map(reason: Unavailable) -> PickerHost {
        PickerHost {
            map: MapState::Missing(reason),
            ..PickerHost::new()
        }
    }

    /// Shares a map loaded elsewhere (the map tab).
    pub fn set_map(&mut self, map: Arc<Map>) {
        let same = matches!(&self.map, MapState::Ready(m) if Arc::ptr_eq(m, &map));
        if !same {
            self.map = MapState::Ready(map);
            self.spare_view = None;
        }
    }

    /// The states as the mod starts them (its setups), so pickers show
    /// and allow what the mod's map has, not the game's. Every frame.
    pub fn set_state_override(&mut self, over: Option<Arc<march_map::StateOverride>>) {
        self.over = over;
    }

    pub fn map(&self) -> Option<&Arc<Map>> {
        match &self.map {
            MapState::Ready(m) => Some(m),
            _ => None,
        }
    }

    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    /// The open picker (tests).
    pub fn picker_mut(&mut self) -> Option<&mut MapPicker> {
        self.open.as_mut()
    }

    fn poll(&mut self) {
        if let MapState::Loading(l) = &self.map
            && let Some(r) = l.poll()
        {
            self.map = match r {
                Ok(loaded) => MapState::Ready(loaded.map),
                Err(why) => MapState::Missing(why),
            };
        }
    }

    /// One frame: opens the pending request (replacing an open picker),
    /// shows the picker, and applies the edits the user chose; a failed
    /// edit is reported as a toast.
    pub fn frame(
        &mut self,
        ctx: &egui::Context,
        picker: &mut Picker,
        ws: &mut Workspace,
        toasts: &mut Toasts,
    ) {
        if let Some(req) = picker.take() {
            if matches!(self.map, MapState::Idle) {
                self.map = match MapSpec::from_pack(ws.pack().clone()) {
                    Ok(spec) => {
                        let ctx = ctx.clone();
                        MapState::Loading(Loading::start(spec, move || ctx.request_repaint()))
                    }
                    Err(why) => MapState::Missing(why),
                };
            }
            let fallback = Catalog::from_sources(ws.documents().map(|d| d.text.as_str()));
            let matching = req
                .constraint
                .as_deref()
                .and_then(|c| query_constraint(ws, Base::of(req.kind), c));
            let mut p = MapPicker::open(req).with_fallback(fallback);
            if let Some(m) = matching {
                p = p.with_matching(m);
            }
            if let Some(v) = self.spare_view.take() {
                p = p.with_view(v);
            }
            self.open = Some(p);
        }
        self.poll();
        let Some(p) = &mut self.open else {
            return;
        };
        p.set_state_override(self.over.clone());
        let map = match &self.map {
            MapState::Ready(m) => PickerMap::Ready(m),
            MapState::Loading(_) | MapState::Idle => PickerMap::Loading,
            MapState::Missing(why) => PickerMap::Missing(why),
        };
        let Some(outcome) = p.ui(ctx, map) else {
            return;
        };
        let mut done = self.open.take().expect("open");
        self.spare_view = done.take_view();
        if let PickOutcome::Chosen(edits) = outcome {
            for op in edits {
                if let Err(e) = ws.apply(op) {
                    toasts.error(format!("Could not write the picked value: {e}"));
                    break;
                }
            }
        }
    }
}

/// The checker's answer for a picker constraint, over the game data of the
/// latest check: the matching items, or why the constraint can't be
/// evaluated at compile time. `None` without a check or game data (the
/// picker then evaluates what it can on the map).
pub fn query_constraint(
    ws: &Workspace,
    base: Base,
    constraint: &str,
) -> Option<Result<Vec<PickedItem>, String>> {
    let snapshot = ws.latest_check()?;
    let game = snapshot.game.as_ref()?;
    let pack = snapshot.pack.as_deref()?;
    if game.objects.is_empty() {
        return None;
    }
    let kind = match base {
        Base::State => "State",
        Base::Province => "Province",
        Base::Country => "Country",
    };
    let q = march_sema::filter::GameQuery::new(game, pack);
    Some(match q.matching(kind, constraint) {
        Ok(ids) => Ok(ids
            .into_iter()
            .filter_map(|id| match base {
                Base::State => id.parse().ok().map(PickedItem::State),
                Base::Province => id.parse().ok().map(PickedItem::Province),
                Base::Country => Some(PickedItem::Country(id)),
            })
            .collect()),
        Err(diags) => Err(diags
            .first()
            .map(|d| d.message.clone())
            .unwrap_or_else(|| "not a compile-time condition".to_owned())),
    })
}
