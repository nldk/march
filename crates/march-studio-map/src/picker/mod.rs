//! The map picker: a modal map (or, without the game, a list) where the
//! user picks the state(s), province(s) or country(ies) a field takes.
//!
//! ```ignore
//! let mut picker = MapPicker::open(request);
//! // every frame, while open:
//! match picker.ui(ctx, PickerMap::Ready(&map)) {
//!     Some(PickOutcome::Chosen(edits)) => { /* apply the edits */ }
//!     Some(PickOutcome::Cancelled) => { /* close */ }
//!     None => {} // still open
//! }
//! ```
//!
//! [`PickerHost`] does that for the Studio shell (map loading included).

mod catalog;
mod constraint;
mod host;

pub use catalog::{Base, Catalog, Entry, is_multi, is_tag, typed_item};
pub use constraint::{Constraint, ConstraintEval, Op};
pub use host::{PickerHost, query_constraint};

use crate::load::Unavailable;
use crate::view::MapView;
use egui::{
    Align, Align2, Color32, CornerRadius, Key, Layout, RichText, Sense, Stroke, StrokeKind, Ui,
    vec2,
};
use march_edit::EditOp;
use march_map::{Layered, Map, ProvinceId, StateOverride};
use march_studio_ui::widgets::{self, DropdownItem, SearchDropdown, Tone};
use march_studio_ui::{OnPick, PickKind, PickRequest, Picked, PickedItem, Theme, icons, pick};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// How the picker ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PickOutcome {
    /// The user chose: the edits that write the value (from the request's
    /// `on_pick`).
    Chosen(Vec<EditOp>),
    Cancelled,
}

/// The map the picker shows.
#[derive(Clone, Copy)]
pub enum PickerMap<'a> {
    Ready(&'a Arc<Map>),
    /// Still loading: the list works meanwhile.
    Loading,
    /// No map (no install, or the game has none): list only.
    Missing(&'a Unavailable),
}

/// Most results listed at once.
const RESULT_LIMIT: usize = 60;

/// The picker modal.
pub struct MapPicker {
    kind: PickKind,
    base: Base,
    multi: bool,
    /// Chosen items in the order picked; no duplicates.
    chosen: Vec<PickedItem>,
    constraint_src: Option<String>,
    constraint: Option<Result<Constraint, String>>,
    eval: Option<ConstraintEval>,
    /// What the checker says matches the constraint (`Ok`), or why it
    /// cannot say at compile time (`Err`: shown, not enforced).
    matching: Option<Result<HashSet<PickedItem>, String>>,
    on_pick: Option<OnPick>,
    query: String,
    /// "Show only <tag>".
    only: Option<String>,
    view: Option<MapView>,
    /// Without a map: what the project mentions plus typed values.
    fallback: Catalog,
    /// From the map (built once per map and setups).
    map_catalog: Option<((usize, usize), Catalog)>,
    /// The mod's setups over the game's states (`set_state_override`).
    over: Option<Arc<StateOverride>>,
    /// Status line: what happened last (a rejected pick, …).
    message: Option<(String, Tone)>,
    /// Filters the dimming was computed for.
    dim_key: Option<((usize, usize), Option<String>)>,
    focus_search: bool,
    framed: bool,
    /// Owner colours by tag (for result swatches).
    colors: HashMap<String, Color32>,
}

impl MapPicker {
    /// A picker for `req`, with its current value preselected.
    pub fn open(req: PickRequest) -> MapPicker {
        let base = Base::of(req.kind);
        let multi = is_multi(req.kind);
        let mut chosen: Vec<PickedItem> = Vec::new();
        for item in req.current.iter().flat_map(Picked::items) {
            if Base::of_item(&item) == base && !chosen.contains(&item) {
                chosen.push(item);
            }
        }
        if !multi {
            chosen.truncate(1);
        }
        let constraint = req
            .constraint
            .as_deref()
            .filter(|c| !c.trim().is_empty())
            .map(Constraint::parse);
        let only = constraint
            .as_ref()
            .and_then(|c| c.as_ref().ok())
            .and_then(|c| c.owner_tag())
            .map(str::to_owned);
        MapPicker {
            kind: req.kind,
            base,
            multi,
            chosen,
            constraint_src: req.constraint.filter(|c| !c.trim().is_empty()),
            constraint,
            eval: None,
            matching: None,
            on_pick: Some(req.on_pick),
            query: String::new(),
            only,
            view: None,
            fallback: Catalog::default(),
            map_catalog: None,
            over: None,
            message: None,
            dim_key: None,
            focus_search: true,
            framed: false,
            colors: HashMap::new(),
        }
    }

    /// What to list without a map (e.g. [`Catalog::from_sources`]).
    pub fn with_fallback(mut self, catalog: Catalog) -> MapPicker {
        self.fallback = catalog;
        self
    }

    /// Reuses a map view (camera, loaded scene) from an earlier picker.
    pub fn with_view(mut self, view: MapView) -> MapPicker {
        self.view = Some(view);
        self
    }

    /// The checker's answer for the constraint (see
    /// `march_sema::filter::GameQuery::matching`): the items that match, or
    /// why it can't be evaluated at compile time (then the constraint is
    /// only a hint). Takes precedence over the built-in evaluator.
    pub fn with_matching(mut self, matching: Result<Vec<PickedItem>, String>) -> MapPicker {
        self.matching = Some(matching.map(|v| v.into_iter().collect()));
        self.dim_key = None;
        self
    }

    /// A fuller constraint evaluator (e.g. the checker's), tried first.
    pub fn with_eval(mut self, eval: ConstraintEval) -> MapPicker {
        self.eval = Some(eval);
        self
    }

    /// The embedded map view (once a map is shown).
    pub fn view(&self) -> Option<&MapView> {
        self.view.as_ref()
    }

    pub fn view_mut(&mut self) -> Option<&mut MapView> {
        self.view.as_mut()
    }

    /// The map view, to reuse for the next picker.
    pub fn take_view(&mut self) -> Option<MapView> {
        self.view.take()
    }

    pub fn kind(&self) -> PickKind {
        self.kind
    }

    /// What is chosen so far, in order.
    pub fn chosen(&self) -> &[PickedItem] {
        &self.chosen
    }

    /// The status line (e.g. why a pick was refused).
    pub fn message(&self) -> Option<&str> {
        self.message.as_ref().map(|(m, _)| m.as_str())
    }

    pub fn only(&self) -> Option<&str> {
        self.only.as_deref()
    }

    /// Shows only this country's land (others dimmed, results filtered).
    pub fn set_only(&mut self, tag: Option<String>) {
        self.only = tag;
    }

    pub fn query(&self) -> &str {
        &self.query
    }

    pub fn set_query(&mut self, q: impl Into<String>) {
        self.query = q.into();
    }

    /// The constraint as written, and whether the picker enforces it.
    pub fn constraint(&self) -> Option<(&str, bool)> {
        let src = self.constraint_src.as_deref()?;
        Some((src, self.enforces()))
    }

    /// Whether the constraint is checked here (else it is only a hint).
    fn enforces(&self) -> bool {
        if self.constraint_src.is_none() {
            return false;
        }
        match &self.matching {
            Some(m) => m.is_ok(),
            None => self.eval.is_some() || matches!(self.constraint, Some(Ok(_))),
        }
    }

    /// Why the constraint is only a hint, if it is.
    pub fn constraint_note(&self) -> Option<&str> {
        match &self.matching {
            Some(Err(why)) => Some(why),
            _ => match &self.constraint {
                Some(Err(why)) if self.eval.is_none() => Some(why),
                _ => None,
            },
        }
    }

    /// The states as the mod starts them (its setups over the game's map,
    /// as the Map tab shows them). `None`: the map as loaded.
    pub fn set_state_override(&mut self, over: Option<Arc<StateOverride>>) {
        self.over = over;
    }

    fn layered<'a>(&'a self, map: &'a Map) -> Layered<'a> {
        Layered::new(map, self.over.as_deref())
    }

    fn over_key(&self) -> usize {
        self.over.as_ref().map_or(0, |o| Arc::as_ptr(o) as usize)
    }

    fn catalog(&self) -> &Catalog {
        self.map_catalog.as_ref().map_or(&self.fallback, |(_, c)| c)
    }

    /// `None`: allowed; `Some(reason)`: the field's constraint refuses it.
    fn refusal(&self, map: Option<&Map>, item: &PickedItem) -> Option<String> {
        let src = self.constraint_src.as_deref()?;
        // The checker answers from the game's data: with the mod's setups,
        // the picker's own evaluation (which sees them) decides when it can.
        let with_setups = match (&self.over, &self.constraint, map) {
            (Some(_), Some(Ok(c)), Some(map)) => Some(c.eval(self.layered(map), item)),
            _ => None,
        };
        let ok = if let Some(ok) = with_setups {
            ok
        } else {
            match &self.matching {
                Some(Ok(set)) => set.contains(item),
                Some(Err(_)) => return None,
                None => {
                    let map = map?;
                    self.eval.as_ref().and_then(|e| e(map, item)).or_else(|| {
                        match &self.constraint {
                            Some(Ok(c)) => Some(c.eval(self.layered(map), item)),
                            _ => None,
                        }
                    })?
                }
            }
        };
        if ok {
            return None;
        }
        let title = self
            .catalog()
            .get(item)
            .map_or_else(|| item.value(), Entry::title);
        Some(format!(
            "{title} can't be used here: this field needs `{src}`."
        ))
    }

    /// Picks `item`: in a list, adds it (or removes it when already there);
    /// otherwise it replaces the choice. Refused items leave the choice
    /// alone and set the message.
    pub fn toggle(&mut self, map: Option<&Map>, item: PickedItem) -> bool {
        if Base::of_item(&item) != self.base {
            return false;
        }
        if let Some(pos) = self.chosen.iter().position(|c| *c == item) {
            if self.multi {
                self.chosen.remove(pos);
                self.message = None;
            }
            return true;
        }
        if let Some(why) = self.refusal(map, &item) {
            self.message = Some((why, Tone::Error));
            return false;
        }
        if self.multi {
            self.chosen.push(item);
        } else {
            self.chosen = vec![item];
        }
        self.message = None;
        true
    }

    /// A click on the map at `province`.
    pub fn click_province(&mut self, map: &Map, province: ProvinceId) -> bool {
        let item = match self.base {
            Base::Province => map
                .province(province)
                .map(|_| PickedItem::Province(province)),
            Base::State => self.layered(map).state_of(province).map(PickedItem::State),
            Base::Country => self
                .layered(map)
                .owner_of(province)
                .map(|t| PickedItem::Country(t.to_owned())),
        };
        match item {
            Some(item) => self.toggle(Some(map), item),
            None => {
                let what = match self.base {
                    Base::State => "That is not part of a state.",
                    Base::Country => "Nobody owns that.",
                    Base::Province => "That is not a province.",
                };
                self.message = Some((what.to_owned(), Tone::Warning));
                false
            }
        }
    }

    /// The value to write for what is chosen (`None`: nothing chosen in a
    /// single-value field).
    pub fn picked(&self) -> Option<Picked> {
        let ids = |f: fn(&PickedItem) -> Option<u32>| self.chosen.iter().filter_map(f).collect();
        let state = |i: &PickedItem| match i {
            PickedItem::State(n) => Some(*n),
            _ => None,
        };
        let province = |i: &PickedItem| match i {
            PickedItem::Province(n) => Some(*n),
            _ => None,
        };
        Some(match self.kind {
            PickKind::States => Picked::States(ids(state)),
            PickKind::Provinces => Picked::Provinces(ids(province)),
            PickKind::Countries => Picked::Countries(
                self.chosen
                    .iter()
                    .filter_map(|i| match i {
                        PickedItem::Country(t) => Some(t.clone()),
                        _ => None,
                    })
                    .collect(),
            ),
            PickKind::State => Picked::State(self.chosen.first().and_then(state)?),
            PickKind::Province => Picked::Province(self.chosen.first().and_then(province)?),
            PickKind::Country => match self.chosen.first()? {
                PickedItem::Country(t) => Picked::Country(t.clone()),
                _ => return None,
            },
        })
    }

    /// "Use": the edits for the choice (names as comments).
    pub fn finish(&mut self) -> Option<PickOutcome> {
        let picked = self.picked()?;
        let on_pick = self.on_pick.take()?;
        let names = self.catalog().names();
        let edits = pick::with_names(&names, || on_pick(&picked));
        Some(PickOutcome::Chosen(edits))
    }

    fn title(&self) -> String {
        match (self.multi, self.base) {
            (false, b) => format!("Pick a {}", b.noun()),
            (true, b) => format!("Pick {}", b.plural()),
        }
    }

    fn hint(&self, has_map: bool) -> String {
        let noun = self.base.noun();
        match (has_map, self.multi) {
            (true, true) => {
                format!("Click a {noun} on the map to add it; click it again to remove it.")
            }
            (true, false) => format!("Click a {noun} on the map, or search for it."),
            (false, _) => match self.base {
                Base::Country => "Search, or type a tag (BEL).".to_owned(),
                _ => format!("Search, or type a {noun} id."),
            },
        }
    }

    fn sync_map(&mut self, map: &Arc<Map>) {
        let key = (Arc::as_ptr(map) as usize, self.over_key());
        if self.map_catalog.as_ref().is_none_or(|(k, _)| *k != key) {
            self.map_catalog = Some((key, Catalog::from_map(self.layered(map))));
            self.colors = map
                .countries()
                .map(|c| {
                    (
                        c.tag.clone(),
                        Color32::from_rgb(c.color[0], c.color[1], c.color[2]),
                    )
                })
                .collect();
            self.dim_key = None;
        }
        let fresh = self
            .view
            .as_ref()
            .is_none_or(|v| v.map().is_none_or(|m| !Arc::ptr_eq(m, map)));
        if fresh {
            self.view = Some(MapView::with_map(map.clone()));
            self.framed = false;
        }
        let view = self.view.as_mut().expect("view");
        let shown = view.state_override().map_or(0, |o| Arc::as_ptr(o) as usize);
        if shown != key.1 {
            view.set_state_override(self.over.clone());
        }
        let marked: Vec<ProvinceId> = self
            .chosen
            .iter()
            .filter_map(|i| self.catalog().get(i))
            .flat_map(|e| e.provinces.iter().copied())
            .collect();
        let dim_key = (key, self.only.clone());
        let dimmed = (self.dim_key.as_ref() != Some(&dim_key)).then(|| self.dimmed(map));
        let view = self.view.as_mut().expect("view");
        view.set_pick_mode(true);
        view.set_marked(Some(marked));
        if let Some(d) = dimmed {
            view.set_dimmed(d.map(Arc::new));
            self.dim_key = Some(dim_key);
        }
    }

    /// Land outside the "show only" country or refused by the constraint.
    fn dimmed(&self, map: &Map) -> Option<Vec<bool>> {
        let enforce = self.enforces();
        if self.only.is_none() && !enforce {
            return None;
        }
        let mut by_state: HashMap<u32, bool> = HashMap::new();
        let mut by_tag: HashMap<String, bool> = HashMap::new();
        let mut out = vec![false; map.id_bound()];
        for p in map.provinces() {
            if p.kind().is_water() {
                continue;
            }
            let id = p.id();
            let owner = self.layered(map).owner_of(id);
            let mut dim = self.only.as_deref().is_some_and(|t| owner != Some(t));
            if !dim && enforce {
                dim = match self.base {
                    Base::Province => self.refusal(Some(map), &PickedItem::Province(id)).is_some(),
                    Base::State => match self.layered(map).state_of(id) {
                        Some(s) => *by_state.entry(s).or_insert_with(|| {
                            self.refusal(Some(map), &PickedItem::State(s)).is_some()
                        }),
                        None => true,
                    },
                    Base::Country => match owner {
                        Some(t) => *by_tag.entry(t.to_owned()).or_insert_with(|| {
                            self.refusal(Some(map), &PickedItem::Country(t.to_owned()))
                                .is_some()
                        }),
                        None => true,
                    },
                };
            }
            if let Some(slot) = out.get_mut(id as usize) {
                *slot = dim;
            }
        }
        Some(out)
    }

    /// Flies the map to an entry.
    fn fly(&mut self, item: &PickedItem) {
        let provinces = self
            .catalog()
            .get(item)
            .map(|e| e.provinces.clone())
            .unwrap_or_default();
        if let Some(v) = &mut self.view {
            v.fly_to(&provinces, false);
        }
    }

    /// One frame of the modal. `Some` when the user chose or cancelled.
    pub fn ui(&mut self, ctx: &egui::Context, map: PickerMap<'_>) -> Option<PickOutcome> {
        let theme = Theme::current(ctx);
        let ready = match map {
            PickerMap::Ready(m) => {
                self.sync_map(m);
                Some(m.clone())
            }
            _ => {
                self.map_catalog = None;
                None
            }
        };
        let screen = ctx.content_rect();
        let size = if ready.is_some() {
            vec2(
                (screen.width() - 48.0).clamp(560.0, 1280.0),
                (screen.height() - 56.0).clamp(420.0, 820.0),
            )
        } else {
            vec2(
                (screen.width() - 48.0).clamp(360.0, 560.0),
                (screen.height() - 56.0).clamp(360.0, 620.0),
            )
        };
        let mut outcome = None;
        let p = theme.palette.clone();
        egui::Modal::new(egui::Id::unique("march_map_picker"))
            .backdrop_color(Color32::from_black_alpha(150))
            .frame(
                egui::Frame::new()
                    .fill(p.bg_panel)
                    .stroke(Stroke::new(1.0, p.border_strong))
                    .corner_radius(theme.radius_large())
                    .inner_margin(egui::Margin::same(0))
                    .shadow(egui::Shadow {
                        offset: [0, 8],
                        blur: 28,
                        spread: 0,
                        color: Color32::from_black_alpha(110),
                    }),
            )
            .show(ctx, |ui| {
                ui.set_min_size(size);
                ui.set_max_size(size);
                ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                outcome = self.body(ui, &theme, ready.as_ref(), map, size);
            });
        if outcome.is_none() && ctx.input(|i| i.key_pressed(Key::Escape)) {
            outcome = Some(PickOutcome::Cancelled);
        }
        outcome
    }

    fn body(
        &mut self,
        ui: &mut Ui,
        theme: &Theme,
        ready: Option<&Arc<Map>>,
        map: PickerMap<'_>,
        size: egui::Vec2,
    ) -> Option<PickOutcome> {
        let p = &theme.palette;
        let mut outcome = None;
        // ---- header ------------------------------------------------------
        egui::Frame::new()
            .inner_margin(egui::Margin {
                left: 16,
                right: 10,
                top: 10,
                bottom: 8,
            })
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(icons::MAP_TRIFOLD).size(19.0).color(p.accent));
                    ui.label(
                        RichText::new(self.title())
                            .font(theme.heading_font(17.0))
                            .color(p.text),
                    );
                    if let Some((src, enforced)) = self.constraint() {
                        ui.add_space(6.0);
                        let tone = if enforced {
                            Tone::Accent
                        } else {
                            Tone::Neutral
                        };
                        let tip = if enforced {
                            "Only what matches can be picked; the rest is dimmed.".to_owned()
                        } else {
                            let why = self
                                .constraint_note()
                                .map(|n| format!(" ({n})"))
                                .unwrap_or_default();
                            format!(
                                "The picker can't check this condition{why}; the checker \
                                 will after the value is written."
                            )
                        };
                        widgets::badge(ui, &format!("where {src}"), tone).on_hover_text(tip);
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if widgets::icon_button(ui, icons::X, "Cancel (Esc)").clicked() {
                            outcome = Some(PickOutcome::Cancelled);
                        }
                    });
                });
            });
        let (r, _) = ui.allocate_exact_size(vec2(size.x, 1.0), Sense::hover());
        ui.painter().rect_filled(r, 0.0, p.border);

        // ---- body --------------------------------------------------------
        let footer_h = 52.0;
        let body_h = (ui.available_height() - footer_h).max(120.0);
        let side_w = if ready.is_some() { 316.0 } else { size.x };
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            if let Some(m) = ready {
                let map_w = size.x - side_w - 1.0;
                ui.allocate_ui_with_layout(
                    vec2(map_w, body_h),
                    Layout::top_down(Align::Min),
                    |ui| {
                        ui.set_min_size(vec2(map_w, body_h));
                        self.map_area(ui, m);
                    },
                );
                let (r, _) = ui.allocate_exact_size(vec2(1.0, body_h), Sense::hover());
                ui.painter().rect_filled(r, 0.0, p.border);
            }
            ui.allocate_ui_with_layout(vec2(side_w, body_h), Layout::top_down(Align::Min), |ui| {
                ui.set_min_size(vec2(side_w, body_h));
                egui::Frame::new()
                    .inner_margin(egui::Margin::symmetric(14, 12))
                    .show(ui, |ui| {
                        ui.set_width(side_w - 28.0);
                        ui.spacing_mut().item_spacing.x = 8.0;
                        self.sidebar(ui, theme, ready, map, body_h - 24.0);
                    });
            });
        });

        // ---- footer ------------------------------------------------------
        let (r, _) = ui.allocate_exact_size(vec2(size.x, 1.0), Sense::hover());
        ui.painter().rect_filled(r, 0.0, p.border);
        egui::Frame::new()
            .fill(p.bg_surface)
            .corner_radius(CornerRadius {
                nw: 0,
                ne: 0,
                sw: theme.metrics.radius_large,
                se: theme.metrics.radius_large,
            })
            .inner_margin(egui::Margin::symmetric(14, 10))
            .show(ui, |ui| {
                ui.set_width(size.x - 28.0);
                ui.horizontal(|ui| {
                    match &self.message {
                        Some((m, tone)) => {
                            let icon = match tone {
                                Tone::Error => icons::WARNING_CIRCLE,
                                _ => icons::INFO,
                            };
                            ui.label(
                                RichText::new(format!("{icon}  {m}"))
                                    .color(widgets::tone_color(theme, *tone))
                                    .size(12.5),
                            );
                        }
                        None => {
                            ui.label(
                                RichText::new(self.hint(ready.is_some()))
                                    .color(p.text_weak)
                                    .size(12.5),
                            );
                        }
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let label = self.use_label();
                        let can_use = self.picked().is_some() && self.on_pick.is_some();
                        let r = ui.add_enabled_ui(can_use, |ui| {
                            widgets::primary_button(ui, Some(icons::CHECK), &label)
                        });
                        if r.inner.clicked() {
                            outcome = self.finish();
                        }
                        if widgets::secondary_button(ui, None, "Cancel").clicked() {
                            outcome = Some(PickOutcome::Cancelled);
                        }
                    });
                });
            });
        outcome
    }

    fn use_label(&self) -> String {
        match (self.multi, self.chosen.len()) {
            (true, 1) => format!("Use 1 {}", self.base.noun()),
            (true, n) => format!("Use {n} {}", self.base.plural()),
            (false, _) => match self.chosen.first() {
                Some(i) => {
                    let name = self
                        .catalog()
                        .get(i)
                        .map_or_else(|| i.value(), Entry::title);
                    format!("Use {name}")
                }
                None => "Use".to_owned(),
            },
        }
    }

    fn map_area(&mut self, ui: &mut Ui, map: &Map) {
        let Some(view) = self.view.as_mut() else {
            return;
        };
        view.show(ui);
        if !self.framed {
            self.framed = true;
            // Start on the current choice, else on the filtered country.
            let catalog = self.catalog();
            // (The first chosen item: a list may span continents.)
            let mut first: Vec<ProvinceId> = self
                .chosen
                .first()
                .and_then(|c| catalog.get(c))
                .map(|e| e.provinces.clone())
                .unwrap_or_default();
            if first.is_empty()
                && let Some(t) = &self.only
                && let Some(e) = catalog.get(&PickedItem::Country(t.clone()))
            {
                first = e.provinces.clone();
            }
            if !first.is_empty() {
                self.view.as_mut().expect("view").fly_to(&first, true);
                ui.ctx().request_repaint();
            }
        }
        let clicked = self.view.as_mut().and_then(MapView::take_clicked);
        if let Some(p) = clicked {
            self.click_province(map, p);
        }
    }

    fn sidebar(
        &mut self,
        ui: &mut Ui,
        theme: &Theme,
        ready: Option<&Arc<Map>>,
        map: PickerMap<'_>,
        height: f32,
    ) {
        let p = &theme.palette;
        match map {
            PickerMap::Missing(why) => {
                notice(
                    ui,
                    theme,
                    icons::MAP_TRIFOLD,
                    &why.title,
                    "No map without the game: this list shows what your project already \
                     uses. Type an id or tag to use another.",
                );
                ui.add_space(4.0);
            }
            PickerMap::Loading => {
                ui.horizontal(|ui| {
                    ui.add(egui::Spinner::new().size(14.0).color(p.accent));
                    ui.label(
                        RichText::new("Loading the map…")
                            .color(p.text_weak)
                            .size(12.5),
                    );
                });
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(100));
            }
            PickerMap::Ready(_) => {}
        }

        // Search.
        let hint = match self.base {
            Base::State => "Search states: name or id",
            Base::Province => "Search provinces: id or state name",
            Base::Country => "Search countries: name or tag",
        };
        let search = widgets::search_input(ui, &mut self.query, hint);
        if self.focus_search {
            search.request_focus();
            self.focus_search = false;
        }
        let enter = search.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));

        // Show only <tag>.
        if let Some(m) = ready
            && self.base != Base::Country
        {
            self.only_filter(ui, theme, m);
        }

        // Results.
        let only = self.only.clone();
        let mut hits: Vec<Entry> = self
            .catalog()
            .search(self.base, &self.query, only.as_deref(), RESULT_LIMIT)
            .into_iter()
            .cloned()
            .collect();
        let has_map = ready.is_some();
        // Without the game, a typed id or tag is a value of its own.
        if !has_map
            && let Some(item) = typed_item(self.base, &self.query)
            && !hits.iter().any(|h| h.item == item)
        {
            hits.insert(0, Entry::new(item, ""));
        }
        let list_query = self.query.trim().is_empty() && only.is_none() && has_map;
        if enter && let Some(top) = hits.first().cloned() {
            self.pick_entry(ready, top);
        }

        // Fixed heights, so the dialog never changes size as the lists do.
        ui.spacing_mut().item_spacing.y = 0.0;
        ui.add_space(8.0);
        let rest = ui.available_height().min(height);
        let chosen_block = if self.chosen.is_empty() {
            0.0
        } else {
            let rows = (self.chosen.len() as f32 * CHOSEN_ROW_H)
                .min((rest * 0.4 - CAPTION_H).max(CHOSEN_ROW_H));
            8.0 + CAPTION_H + rows
        };
        let results_h = (rest - CAPTION_H - chosen_block).max(60.0);
        caption(ui, theme, "Results", (!list_query).then_some(hits.len()));
        // Applied after the lists are drawn: this frame's layout stays
        // the one its heights were computed for.
        let mut clicked: Option<Entry> = None;
        egui::ScrollArea::vertical()
            .id_salt("march_picker_results")
            .max_height(results_h)
            .min_scrolled_height(results_h)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if list_query {
                    ui.add_space(8.0);
                    ui.label(
                        RichText::new(format!(
                            "Type to find a {}, or click the map.",
                            self.base.noun()
                        ))
                        .color(p.text_faint)
                        .size(12.5),
                    );
                    return;
                }
                if hits.is_empty() {
                    ui.add_space(8.0);
                    ui.label(
                        RichText::new(if self.catalog().is_empty() && !has_map {
                            match self.base {
                                Base::Country => "Nothing yet. Type a tag (BEL).",
                                _ => "Nothing yet. Type an id.",
                            }
                        } else {
                            "No matches."
                        })
                        .color(p.text_faint)
                        .size(12.5),
                    );
                    return;
                }
                for e in hits {
                    let pos = self.chosen.iter().position(|c| *c == e.item);
                    let refused = self.refusal(ready.map(|m| &**m), &e.item).is_some();
                    if result_row(ui, theme, &e, pos, self.multi, refused, &self.colors).clicked() {
                        clicked = Some(e);
                    }
                }
            });

        // Chosen.
        if !self.chosen.is_empty() {
            ui.add_space(8.0);
            caption(
                ui,
                theme,
                if self.multi {
                    "Chosen, in order"
                } else {
                    "Chosen"
                },
                self.multi.then_some(self.chosen.len()),
            );
            let rows_h = chosen_block - 8.0 - CAPTION_H;
            let mut remove = None;
            let mut fly = None;
            egui::ScrollArea::vertical()
                .id_salt("march_picker_chosen")
                .max_height(rows_h)
                .min_scrolled_height(rows_h)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    for (i, item) in self.chosen.iter().enumerate() {
                        let e = self
                            .catalog()
                            .get(item)
                            .cloned()
                            .unwrap_or_else(|| Entry::new(item.clone(), ""));
                        let (go, x) = chosen_row(ui, theme, &e, i, self.multi, &self.colors);
                        if go {
                            fly = Some(item.clone());
                        }
                        if x {
                            remove = Some(i);
                        }
                    }
                });
            if let Some(i) = remove {
                self.chosen.remove(i);
            }
            if let Some(item) = fly {
                self.fly(&item);
            }
        }
        if let Some(e) = clicked {
            self.pick_entry(ready, e);
        }
    }

    fn pick_entry(&mut self, ready: Option<&Arc<Map>>, e: Entry) {
        if !self.chosen.contains(&e.item) {
            self.fly(&e.item);
        }
        if !self.catalog().get(&e.item).is_some() && !self.catalog().from_map {
            self.fallback.insert(e.clone());
        }
        self.toggle(ready.map(|m| &**m), e.item);
    }

    fn only_filter(&mut self, ui: &mut Ui, theme: &Theme, map: &Map) {
        let mut countries: Vec<(&str, &str)> = map
            .countries()
            .filter(|c| !map.country_states(&c.tag).is_empty())
            .map(|c| (c.tag.as_str(), c.name.as_str()))
            .collect();
        countries.sort_by_key(|(_, n)| n.to_lowercase());
        let mut items = vec![DropdownItem::new("All countries").icon(icons::GLOBE_HEMISPHERE_WEST)];
        items.extend(
            countries
                .iter()
                .map(|(t, n)| DropdownItem::new(*n).detail(*t)),
        );
        let mut selected = Some(
            self.only
                .as_deref()
                .and_then(|o| countries.iter().position(|(t, _)| *t == o))
                .map_or(0, |i| i + 1),
        );
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Show only")
                    .color(theme.palette.text_weak)
                    .size(12.5),
            );
            let r = SearchDropdown::new("march_picker_only", &mut selected, &items)
                .width(ui.available_width())
                .show(ui);
            if r.changed() {
                self.only = match selected {
                    Some(i) if i > 0 => countries.get(i - 1).map(|(t, _)| (*t).to_owned()),
                    _ => None,
                };
            }
        });
    }
}

const CAPTION_H: f32 = 22.0;
const CHOSEN_ROW_H: f32 = 28.0;

fn caption(ui: &mut Ui, theme: &Theme, text: &str, count: Option<usize>) {
    let p = &theme.palette;
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), CAPTION_H), Sense::hover());
    let font = theme.strong_font(10.5);
    let mut job = egui::text::LayoutJob::default();
    job.append(
        &text.to_uppercase(),
        0.0,
        egui::TextFormat {
            font_id: font.clone(),
            color: p.text_faint,
            extra_letter_spacing: theme.metrics.caps_spacing,
            ..Default::default()
        },
    );
    if let Some(n) = count {
        job.append(
            &n.to_string(),
            8.0,
            egui::TextFormat::simple(font, p.text_weak),
        );
    }
    let g = ui.painter().layout_job(job);
    ui.painter().galley(
        egui::pos2(rect.left(), rect.center().y - g.size().y / 2.0),
        g,
        p.text_faint,
    );
}

fn notice(ui: &mut Ui, theme: &Theme, icon: &str, title: &str, body: &str) {
    let p = &theme.palette;
    egui::Frame::new()
        .fill(p.bg_surface)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(theme.radius())
        .inner_margin(egui::Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_top(|ui| {
                ui.label(RichText::new(icon).size(18.0).color(p.accent));
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.label(
                        RichText::new(title)
                            .font(theme.strong_font(13.0))
                            .color(p.text),
                    );
                    ui.label(RichText::new(body).color(p.text_weak).size(12.0));
                });
            });
        });
}

fn detail(e: &Entry) -> String {
    match &e.item {
        PickedItem::State(id) => match &e.owner {
            Some(o) => format!("State({id}) · {o}"),
            None => format!("State({id})"),
        },
        PickedItem::Province(id) => match &e.owner {
            Some(o) => format!("Province({id}) · {o}"),
            None => format!("Province({id})"),
        },
        PickedItem::Country(t) => t.clone(),
    }
}

fn swatch(ui: &Ui, rect: egui::Rect, e: &Entry, colors: &HashMap<String, Color32>) {
    let theme = Theme::current(ui.ctx());
    match e.owner.as_ref().and_then(|o| colors.get(o)) {
        Some(&color) => {
            ui.painter().rect(
                rect,
                CornerRadius::same(2),
                color,
                Stroke::new(1.0, Color32::from_black_alpha(130)),
                StrokeKind::Inside,
            );
        }
        // No map colour (no game data): the kind's icon instead.
        None => {
            let icon = match e.item {
                PickedItem::State(_) => icons::SQUARES_FOUR,
                PickedItem::Province(_) => icons::MAP_PIN,
                PickedItem::Country(_) => icons::FLAG,
            };
            ui.painter().text(
                rect.center(),
                Align2::CENTER_CENTER,
                icon,
                egui::FontId::proportional(rect.height() + 3.0),
                theme.palette.text_weak,
            );
        }
    }
}

/// A search result: swatch, name, value; a check or order number when
/// chosen.
fn result_row(
    ui: &mut Ui,
    theme: &Theme,
    e: &Entry,
    chosen: Option<usize>,
    multi: bool,
    refused: bool,
    colors: &HashMap<String, Color32>,
) -> egui::Response {
    let p = &theme.palette;
    let h = 38.0;
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
    // A stable id per item: the list changes as the user types.
    let resp = ui.interact(
        rect,
        ui.scope_id().with(("march_pick_result", &e.item)),
        Sense::click(),
    );
    let title = e.title();
    resp.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::ListItem, true, chosen.is_some(), &title)
    });
    if !ui.is_rect_visible(rect) {
        return resp;
    }
    let t = widgets::anim::hover_t(ui, resp.id, resp.hovered());
    let s = widgets::anim::select_t(ui, resp.id, chosen.is_some());
    let bg = widgets::anim::lerp_color(
        widgets::anim::lerp_color(Color32::TRANSPARENT, p.bg_raised.gamma_multiply(0.8), t),
        p.accent_soft,
        s,
    );
    ui.painter().rect_filled(rect, theme.radius(), bg);
    let sw = egui::Rect::from_center_size(rect.left_center() + vec2(14.0, 0.0), vec2(12.0, 12.0));
    swatch(ui, sw, e, colors);
    let text_color = if refused { p.text_faint } else { p.text };
    let x = sw.right() + 10.0;
    let right = rect.right() - 34.0;
    let mut job =
        egui::text::LayoutJob::simple_singleline(title.clone(), theme.body_font(13.0), text_color);
    job.wrap.max_width = (right - x).max(10.0);
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    let g = ui.painter().layout_job(job);
    ui.painter()
        .galley(egui::pos2(x, rect.top() + 4.0), g, text_color);
    ui.painter().text(
        egui::pos2(x, rect.bottom() - 4.0),
        Align2::LEFT_BOTTOM,
        detail(e),
        theme.code_font(),
        p.text_faint,
    );
    let mark = rect.right_center() - vec2(16.0, 0.0);
    match chosen {
        Some(i) if multi => {
            ui.painter().circle_filled(mark, 9.0, p.accent_fill);
            ui.painter().text(
                mark,
                Align2::CENTER_CENTER,
                (i + 1).to_string(),
                theme.strong_font(11.0),
                p.accent_text,
            );
        }
        Some(_) => {
            ui.painter().text(
                mark,
                Align2::CENTER_CENTER,
                icons::CHECK,
                egui::FontId::proportional(15.0),
                p.accent,
            );
        }
        None if refused => {
            ui.painter().text(
                mark,
                Align2::CENTER_CENTER,
                icons::PROHIBIT,
                egui::FontId::proportional(13.0),
                p.text_faint,
            );
        }
        None if multi && t > 0.0 => {
            ui.painter().text(
                mark,
                Align2::CENTER_CENTER,
                icons::PLUS,
                egui::FontId::proportional(13.0),
                p.text_weak.gamma_multiply(t),
            );
        }
        None => {}
    }
    widgets::focus_ring(ui, &resp, rect, theme.radius());
    resp
}

/// A chosen item: number, swatch, name, value, remove button. Returns
/// (clicked to fly there, remove).
fn chosen_row(
    ui: &mut Ui,
    theme: &Theme,
    e: &Entry,
    index: usize,
    multi: bool,
    colors: &HashMap<String, Color32>,
) -> (bool, bool) {
    let p = &theme.palette;
    let (rect, _) =
        ui.allocate_exact_size(vec2(ui.available_width(), CHOSEN_ROW_H), Sense::hover());
    let id = ui.scope_id().with(("march_pick_chosen", &e.item));
    let x_rect =
        egui::Rect::from_center_size(rect.right_center() - vec2(13.0, 0.0), vec2(22.0, 22.0));
    let row = ui
        .interact(rect, id, Sense::click())
        .on_hover_text("Show on the map");
    let title = e.title();
    row.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &title));
    let t = widgets::anim::hover_t(ui, row.id, row.hovered());
    ui.painter().rect_filled(
        rect,
        theme.radius(),
        widgets::anim::lerp_color(Color32::TRANSPARENT, p.bg_raised.gamma_multiply(0.7), t),
    );
    let mut x = rect.left() + 6.0;
    if multi {
        let r = ui.painter().text(
            egui::pos2(x, rect.center().y),
            Align2::LEFT_CENTER,
            format!("{}.", index + 1),
            theme.code_font(),
            p.text_faint,
        );
        x = r.right() + 6.0;
    }
    let sw = egui::Rect::from_min_size(egui::pos2(x, rect.center().y - 5.0), vec2(10.0, 10.0));
    swatch(ui, sw, e, colors);
    x = sw.right() + 8.0;
    let right = if multi {
        x_rect.left() - 6.0
    } else {
        rect.right() - 6.0
    };
    let value = ui.painter().text(
        egui::pos2(right, rect.center().y),
        Align2::RIGHT_CENTER,
        e.item.value(),
        theme.code_font(),
        p.text_faint,
    );
    let mut job =
        egui::text::LayoutJob::simple_singleline(title.clone(), theme.body_font(12.5), p.text);
    job.wrap.max_width = (value.left() - 8.0 - x).max(10.0);
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    let g = ui.painter().layout_job(job);
    ui.painter()
        .galley(egui::pos2(x, rect.center().y - g.size().y / 2.0), g, p.text);
    let mut remove = false;
    if multi {
        let r = ui.interact(x_rect, id.with("remove"), Sense::click());
        let label = format!("Remove {title}");
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
        let c = if r.hovered() { p.error } else { p.text_weak };
        ui.painter().text(
            x_rect.center(),
            Align2::CENTER_CENTER,
            icons::X,
            egui::FontId::proportional(13.0),
            c,
        );
        remove = r.on_hover_text("Remove").clicked();
    }
    (row.clicked() && !remove, remove)
}
