//! The Map tab's "States" mode (Studio part 5): moving provinces between
//! states, new states, province terrain. Spec:
//! docs/superpowers/specs/2026-12-03-march-studio-part5-states-design.md §2.
//!
//! - "Painting into: [state ▾]": a click or drag moves the provinces under
//!   it into that state, written as code at once, one undo step per drag
//!   (`march_studio_setup::states`). Alt+click picks the state under the
//!   pointer; Esc stops painting. Sea provinces are not paintable.
//! - Shift+click toggles provinces into a selection; "New state from N
//!   provinces" asks a name and writes `state <Name> { … }`. "+ New state"
//!   without a selection makes an empty one to paint into.
//! - The map shows province borders and the state colours; the painted
//!   state is drawn as selected. The world (what the code says) is the
//!   Setup mode's ([`SetupMode`]), which keeps it current.

use crate::panels::map_setup::{self, SetupMode};
use egui::{Color32, RichText, Sense, Stroke, Ui, vec2};
use march_map::{Layered, ProvinceId, ProvinceKind, StateId};
use march_studio_inspector::model::state_setup::{SetupWorld, Write};
use march_studio_map::card::readable;
use march_studio_map::style::MapStyle;
use march_studio_map::{MapMode, MapView, ProvinceEvent, ProvinceTool, SharedProvinceTool};
use march_studio_setup::states::{self, Target};
use march_studio_ui::widgets::{DropdownItem, filter_items};
use march_studio_ui::{Selection, StudioCtx, Theme, icons, widgets};

/// States listed at most in the "Painting into" search.
const MAX_ROWS: usize = 80;

/// The toolbar button of the mode.
pub fn layer() -> march_studio_map::MapLayer {
    march_studio_map::MapLayer {
        icon: icons::GRID_FOUR,
        name: "States".into(),
        tip: "Move provinces between states, make new states, change a province's terrain".into(),
    }
}

/// The target a state id paints into: a game state, or a new state by name.
pub fn target_of(world: &SetupWorld, id: StateId) -> Target {
    match world.new_state_at(id) {
        Some(n) => Target::New(n.ident.clone()),
        None => Target::Game(id),
    }
}

/// The state a target names, as numbered now.
pub fn target_id(world: &SetupWorld, t: &Target) -> Option<StateId> {
    match t {
        Target::Game(s) => Some(*s),
        Target::New(i) => world.new_state_id(i),
    }
}

#[derive(Default)]
pub struct StatesMode {
    tool: SharedProvinceTool,
    /// The state clicks and drags move provinces into.
    pub painting: Option<Target>,
    /// Provinces Shift+clicked (for "New state from N provinces").
    pub selected: Vec<ProvinceId>,
    /// A new state being named: the name typed and its provinces.
    pub naming: Option<(String, Vec<ProvinceId>)>,
    focus_name: bool,
    overlay_on: bool,
    /// The provinces last drawn as the painted state.
    marked: Option<Vec<ProvinceId>>,
    search: String,
    card_rect: Option<egui::Rect>,
    /// The building a new state copies from the state that gave most of
    /// its provinces, besides owner, cores and category (the game's pack
    /// info names it).
    pub infrastructure: Option<String>,
}

impl StatesMode {
    pub fn new() -> Self {
        StatesMode::default()
    }

    pub fn is_on(&self) -> bool {
        self.overlay_on
    }

    /// Every frame, after the Setup mode's sync: the overlay on or off with
    /// the layer, what the overlay draws, the painted state marked.
    pub fn sync(&mut self, ctx: &egui::Context, view: &mut MapView, world: &SetupWorld) {
        let on = view.layer() == Some(crate::panels::map::STATES_LAYER) && view.map().is_some();
        if on != self.overlay_on {
            self.overlay_on = on;
            view.set_province_borders(on);
            if on {
                view.set_overlay(Some(Box::new(ProvinceTool::new(self.tool.clone()))));
                // Which province is in which state is what the mode is about.
                if view.mode() != MapMode::States {
                    view.set_mode(MapMode::States);
                }
            } else {
                // Another layer may have taken the slot this frame.
                if view.layer().is_none() {
                    view.set_overlay(None);
                }
                self.painting = None;
                self.selected.clear();
                self.naming = None;
                if self.marked.take().is_some() {
                    view.set_marked(None);
                }
            }
        }
        if !on {
            return;
        }
        // A new state that went away (undo, merged): stop painting into it.
        if let Some(t) = &self.painting
            && target_id(world, t).is_none()
        {
            self.painting = None;
        }
        let painted = self.painting.as_ref().and_then(|t| target_id(world, t));
        let theme = Theme::current(ctx);
        {
            let mut t = self.tool.lock().expect("tool state");
            t.painting = painted.is_some();
            t.color = painted.map(|s| {
                let [r, g, b, _] = march_map::state_color(s);
                Color32::from_rgb(r, g, b)
            });
            t.accent = Some(theme.palette.warning);
            t.selected = self.selected.clone();
        }
        self.mark(view, world, painted);
    }

    /// Draws the painted state as selected.
    fn mark(&mut self, view: &mut MapView, world: &SetupWorld, painted: Option<StateId>) {
        let provinces = match (painted, view.map()) {
            (Some(s), Some(map)) => Layered::new(map, Some(&world.effective))
                .state(s)
                .map(|st| st.provinces.clone()),
            _ => None,
        };
        // Compared with the view's marks, not ours: a selection change
        // clears them (`MapPanel::apply`), and the painted state comes back.
        match &provinces {
            Some(p) if view.marked() != Some(p.as_slice()) => view.set_marked(provinces.clone()),
            // Stopped painting: take away our marks (not a multi-selection's).
            None if self.marked.is_some() && view.marked() == self.marked.as_deref() => {
                view.set_marked(None)
            }
            _ => {}
        }
        self.marked = provinces;
    }

    /// Writes `w` (one edit per file) and shows the result at once.
    fn write(
        &mut self,
        ui: &Ui,
        cx: &mut StudioCtx,
        view: &mut MapView,
        setup: &mut SetupMode,
        w: &Write,
    ) {
        if w.is_empty() {
            return;
        }
        let ops = map_setup::write_ops(setup.world(), view, cx, w);
        if ops.is_empty() {
            return;
        }
        if let Err(e) = cx.ws.apply_all(ops) {
            cx.toasts
                .error(format!("The states could not be written: {e}"));
        }
        setup.refresh(ui.ctx(), cx.ws, view);
    }

    /// After the map was drawn: the tool's gestures become code; the card
    /// over the map.
    pub fn after_ui(
        &mut self,
        ui: &mut Ui,
        cx: &mut StudioCtx,
        view: &mut MapView,
        setup: &mut SetupMode,
    ) {
        if !self.overlay_on {
            return;
        }
        let Some(map) = view.map().cloned() else {
            return;
        };
        let events = self.tool.lock().expect("tool state").take_events();
        for e in events {
            let world = setup.world().clone();
            match e {
                ProvinceEvent::Paint(provinces) => {
                    let Some(to) = self.painting.clone() else {
                        continue;
                    };
                    let moved = states::move_provinces(&world, &map, &provinces, &to);
                    self.write(ui, cx, view, setup, &moved.write);
                    let kept: Vec<ProvinceId> = moved
                        .refused
                        .iter()
                        .copied()
                        .filter(|p| {
                            map.province(*p)
                                .is_some_and(|q| q.kind() != ProvinceKind::Sea)
                        })
                        .collect();
                    if !kept.is_empty() {
                        cx.toasts.warning(
                            "A state of the game keeps at least one province: \
                             the game needs every state number. Move another \
                             province in first, or merge the other way."
                                .to_owned(),
                        );
                    }
                }
                ProvinceEvent::Pick(p) => {
                    let layered = Layered::new(&map, Some(&world.effective));
                    if let Some(s) = layered.state_of(p) {
                        self.painting = Some(target_of(&world, s));
                    }
                }
                ProvinceEvent::Toggle(p) => match self.selected.iter().position(|q| *q == p) {
                    Some(i) => {
                        self.selected.remove(i);
                    }
                    None => self.selected.push(p),
                },
                // Esc closes the name prompt first, then stops painting.
                ProvinceEvent::Stop if self.naming.is_some() => self.naming = None,
                ProvinceEvent::Stop => self.painting = None,
            }
        }
        if self.tool.lock().expect("tool state").over_sea {
            let id = ui.scope_id().with("march_map_states_sea");
            egui::Tooltip::always_open(
                ui.ctx().clone(),
                ui.layer_id(),
                id,
                egui::PopupAnchor::Pointer,
            )
            .show(|ui| {
                ui.label("Sea provinces are not part of any state: they can't be painted.");
            });
        }
        self.card(ui, cx, view, setup);
        let world = setup.world().clone();
        let painted = self.painting.as_ref().and_then(|t| target_id(&world, t));
        self.mark(view, &world, painted);
    }

    /// Creates the state being named.
    fn create(&mut self, ui: &Ui, cx: &mut StudioCtx, view: &mut MapView, setup: &mut SetupMode) {
        let Some((name, provinces)) = self.naming.take() else {
            return;
        };
        let name = name.trim().to_owned();
        let Some(map) = view.map().cloned() else {
            return;
        };
        if name.is_empty() {
            return;
        }
        let world = setup.world().clone();
        let (ident, moved) = states::new_state(
            &world,
            &map,
            &name,
            &provinces,
            self.infrastructure.as_deref(),
        );
        if moved.write.is_empty() {
            cx.toasts.warning(format!(
                "No new state was made: {}.",
                why_left_out(&map, &moved.refused)
            ));
            return;
        }
        let left_out = left_out(&map, &moved.refused, provinces.len());
        self.write(ui, cx, view, setup, &moved.write);
        if let Some(l) = left_out {
            cx.toasts.warning(format!("{name}: {l}"));
        }
        self.selected.clear();
        self.painting = Some(Target::New(ident.clone()));
        // The Inspector shows the new state.
        if let Some(id) = setup.world().new_state_id(&ident) {
            *cx.selection = Selection::State(id);
        }
    }

    fn card(&mut self, ui: &mut Ui, cx: &mut StudioCtx, view: &mut MapView, setup: &mut SetupMode) {
        let rect = view.view_rect();
        if rect.width() < 360.0 || rect.height() < 220.0 {
            self.card_rect = None;
            return;
        }
        let Some(map) = view.map().cloned() else {
            return;
        };
        let world = setup.world().clone();
        let layered = Layered::new(&map, Some(&world.effective));
        let theme = Theme::current(ui.ctx());
        let style = MapStyle::for_theme(&theme);
        let p = theme.palette.clone();
        let painted = self.painting.as_ref().and_then(|t| target_id(&world, t));
        let painted_name = painted
            .and_then(|s| layered.state(s))
            .map(|s| format!("{} ({})", s.name, s.id));
        // The states to paint into, by name (new ones marked).
        let mut list: Vec<(StateId, String, bool)> = layered
            .states()
            .map(|s| (s.id, s.name.clone(), layered.is_new(s.id)))
            .collect();
        list.sort_by(|a, b| {
            a.1.to_lowercase()
                .cmp(&b.1.to_lowercase())
                .then(a.0.cmp(&b.0))
        });
        let items: Vec<DropdownItem> = list
            .iter()
            .map(|(id, n, _)| DropdownItem::new(n.clone()).detail(id.to_string()))
            .collect();
        let matches: Vec<usize> = filter_items(&items, &self.search)
            .into_iter()
            .take(MAX_ROWS)
            .collect();
        let new_count = world.setups.new_states.len();
        let changed = map.states().filter(|s| world.is_changed(s.id)).count();
        let mut picked: Option<Option<StateId>> = None;
        let mut start_naming: Option<Vec<ProvinceId>> = None;
        let mut create = false;
        let mut cancel = false;
        let mut clear_selection = false;
        let below_toolbar = if rect.width() >= 1100.0 { 60.0 } else { 108.0 };
        let area = egui::Area::new(ui.scope_id().with("march_map_states_card"))
            .order(egui::Order::Middle)
            .movable(false)
            .fixed_pos(rect.left_top() + vec2(12.0, below_toolbar))
            .constrain_to(rect)
            .show(ui.ctx(), |ui| {
                egui::Frame::new()
                    .fill(style.card_fill)
                    .stroke(Stroke::new(1.0, style.card_border))
                    .corner_radius(theme.radius_large())
                    .inner_margin(egui::Margin::symmetric(10, 8))
                    .shadow(egui::Shadow {
                        offset: [0, 3],
                        blur: 12,
                        spread: 0,
                        color: Color32::from_black_alpha(90),
                    })
                    .show(ui, |ui| {
                        ui.set_width(256.0);
                        ui.spacing_mut().item_spacing.y = 6.0;
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(icons::GRID_FOUR).size(14.0).color(p.accent));
                            ui.label(
                                RichText::new("STATES")
                                    .font(theme.strong_font(10.5))
                                    .color(p.text_faint)
                                    .extra_letter_spacing(theme.metrics.caps_spacing),
                            );
                        });
                        ui.label(RichText::new("Painting into:").size(11.5).color(p.text_weak));
                        ui.horizontal(|ui| {
                            let w = if painted.is_some() { 220.0 } else { 256.0 };
                            let resp = state_button(ui, w, painted_name.as_deref(), painted);
                            let popup_id = ui.scope_id().with("march_map_states_list");
                            if resp.clicked() {
                                self.search.clear();
                            }
                            egui::Popup::from_toggle_button_response(&resp)
                                .id(popup_id)
                                .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                                .width(270.0)
                                .show(|ui| {
                                    let search =
                                        widgets::search_input(ui, &mut self.search, "Search states…");
                                    if resp.clicked() {
                                        search.request_focus();
                                    }
                                    ui.add_space(4.0);
                                    egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
                                        if matches.is_empty() {
                                            ui.label(
                                                RichText::new("No state matches")
                                                    .color(p.text_faint),
                                            );
                                        }
                                        for &i in &matches {
                                            let (id, name, new) = &list[i];
                                            if state_row(ui, name, *id, *new, painted == Some(*id))
                                                .clicked()
                                            {
                                                picked = Some(Some(*id));
                                            }
                                        }
                                        if matches.len() == MAX_ROWS {
                                            ui.label(
                                                RichText::new("Type to find more…")
                                                    .size(11.5)
                                                    .color(p.text_faint),
                                            );
                                        }
                                    });
                                    let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
                                    if enter && let Some(&i) = matches.first() {
                                        picked = Some(Some(list[i].0));
                                    }
                                    if picked.is_some() {
                                        ui.close();
                                    }
                                });
                            if painted.is_some()
                                && widgets::icon_button(ui, icons::X, "Stop painting (Esc)")
                                    .clicked()
                            {
                                picked = Some(None);
                            }
                        });
                        let hint = if painted.is_some() {
                            "Click or drag provinces to move them here.\nAlt+click picks a state · Esc stops"
                        } else {
                            "Pick a state, or Alt+click one on the map.\nShift+click selects provinces"
                        };
                        ui.label(RichText::new(hint).size(11.5).color(p.text_weak));
                        match &mut self.naming {
                            Some((name, provinces)) => {
                                ui.separator();
                                let what = match provinces.len() {
                                    0 => "New state".to_owned(),
                                    1 => "New state from 1 province".to_owned(),
                                    n => format!("New state from {n} provinces"),
                                };
                                ui.label(RichText::new(what).font(theme.strong_font(12.0)).color(p.text));
                                // Esc in the field cancels the prompt (not
                                // the painting).
                                if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
                                    cancel = true;
                                }
                                let resp = widgets::text_input(ui, name, "Name of the new state");
                                if self.focus_name {
                                    resp.request_focus();
                                    self.focus_name = false;
                                }
                                if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                                    create = true;
                                }
                                ui.horizontal(|ui| {
                                    let ok = !name.trim().is_empty();
                                    if ui
                                        .add_enabled_ui(ok, |ui| {
                                            widgets::primary_button(ui, Some(icons::CHECK), "Create")
                                        })
                                        .inner
                                        .clicked()
                                    {
                                        create = true;
                                    }
                                    if widgets::ghost_button(ui, None, "Cancel").clicked() {
                                        cancel = true;
                                    }
                                });
                            }
                            None => {
                                ui.horizontal(|ui| {
                                    let n = self.selected.len();
                                    let text = match n {
                                        0 => "New state".to_owned(),
                                        1 => "New state from 1 province".to_owned(),
                                        n => format!("New state from {n} provinces"),
                                    };
                                    if widgets::secondary_button(ui, Some(icons::PLUS), &text)
                                        .on_hover_text(if n == 0 {
                                            "A new, empty state to paint provinces into".to_owned()
                                        } else {
                                            let infra = self
                                                .infrastructure
                                                .as_deref()
                                                .map(|b| format!(" and {}", readable(b)))
                                                .unwrap_or_default();
                                            format!(
                                                "A new state of the selected provinces (owner, \
                                                 cores, category{infra} from the state that \
                                                 gave most of them)"
                                            )
                                        })
                                        .clicked()
                                    {
                                        start_naming = Some(self.selected.clone());
                                    }
                                    if n > 0
                                        && widgets::icon_button(ui, icons::X, "Clear the selection")
                                            .clicked()
                                    {
                                        clear_selection = true;
                                    }
                                });
                            }
                        }
                        if new_count + changed > 0 {
                            ui.separator();
                            ui.horizontal(|ui| {
                                let (r, _) = ui.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
                                ui.painter().circle(
                                    r.center(),
                                    4.2,
                                    p.warning,
                                    Stroke::new(1.4, Color32::from_rgb(40, 30, 16)),
                                );
                                let plural = |n: usize, one: &str, many: &str| {
                                    if n == 1 { format!("1 {one}") } else { format!("{n} {many}") }
                                };
                                let text = format!(
                                    "{} · {}",
                                    plural(new_count, "new state", "new states"),
                                    plural(changed, "state changed", "states changed")
                                );
                                ui.label(RichText::new(text).size(11.5).color(p.text_weak));
                            });
                        }
                    });
            });
        self.card_rect = Some(area.response.rect);
        if let Some(s) = picked {
            self.painting = s.map(|s| target_of(&world, s));
        }
        if clear_selection {
            self.selected.clear();
        }
        if let Some(provinces) = start_naming {
            self.naming = Some((String::new(), provinces));
            self.focus_name = true;
        }
        if cancel {
            self.naming = None;
        }
        if create {
            self.create(ui, cx, view, setup);
        }
    }

    /// Where the card was last drawn (it covers part of the map).
    pub fn card_rect(&self) -> Option<egui::Rect> {
        self.card_rect.filter(|_| self.overlay_on)
    }
}

/// Why some of `total` provinces stayed where they were (`None`: none
/// did): "2 of the 3 provinces were left out: 1 is sea …".
pub fn left_out(map: &march_map::Map, refused: &[ProvinceId], total: usize) -> Option<String> {
    if refused.is_empty() {
        return None;
    }
    let n = refused.len();
    let what = if total == 1 {
        "The province was left out".to_owned()
    } else {
        format!(
            "{n} of the {total} provinces {} left out",
            if n == 1 { "was" } else { "were" }
        )
    };
    Some(format!("{what}: {}.", why_left_out(map, refused)))
}

/// Why `refused` stayed where they were: "1 is sea (…); 2 would leave a
/// state of the game empty (…)". Lakes are refused only when a new state
/// would have nothing else.
pub fn why_left_out(map: &march_map::Map, refused: &[ProvinceId]) -> String {
    let count = |kind: ProvinceKind| {
        refused
            .iter()
            .filter(|p| map.province(**p).is_some_and(|q| q.kind() == kind))
            .count()
    };
    let (sea, lakes) = (count(ProvinceKind::Sea), count(ProvinceKind::Lake));
    let unknown = refused
        .iter()
        .filter(|p| map.province(**p).is_none())
        .count();
    let last = refused.len() - sea - lakes - unknown;
    let is = |n: usize| if n == 1 { "is" } else { "are" };
    let mut why = Vec::new();
    if sea > 0 {
        why.push(format!("{sea} {} sea (sea is in no state)", is(sea)));
    }
    if lakes > 0 {
        why.push(format!(
            "{lakes} {} (a new state needs a land province)",
            if lakes == 1 { "is a lake" } else { "are lakes" }
        ));
    }
    if last > 0 {
        why.push(format!(
            "{last} would leave a state of the game empty (the game needs every \
             state number)"
        ));
    }
    if unknown > 0 {
        why.push(format!("{unknown} {} not on the map", is(unknown)));
    }
    why.join("; ")
}

/// The painted state: a colour swatch, its name and a caret.
fn state_button(
    ui: &mut Ui,
    width: f32,
    name: Option<&str>,
    id: Option<StateId>,
) -> egui::Response {
    let theme = Theme::current(ui.ctx());
    let p = &theme.palette;
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 30.0), Sense::click());
    let label = name.unwrap_or("Pick a state");
    resp.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::Role::ComboBox,
            true,
            format!("Painting into: {label}"),
        )
    });
    let hover = widgets::anim::hover_t(ui, resp.id, resp.hovered());
    ui.painter().rect(
        rect,
        theme.radius(),
        p.bg_input,
        Stroke::new(
            1.0,
            widgets::anim::lerp_color(
                if name.is_some() {
                    p.accent.gamma_multiply(0.7)
                } else {
                    p.border
                },
                p.accent,
                hover,
            ),
        ),
        egui::StrokeKind::Inside,
    );
    let mut x = rect.left() + 8.0;
    if let Some(id) = id {
        let [r, g, b, _] = march_map::state_color(id);
        let sw =
            egui::Rect::from_center_size(egui::pos2(x + 7.0, rect.center().y), vec2(14.0, 14.0));
        ui.painter()
            .rect_filled(sw, 2.0, Color32::from_rgb(r, g, b));
        ui.painter().rect_stroke(
            sw,
            2.0,
            Stroke::new(1.0, Color32::from_black_alpha(140)),
            egui::StrokeKind::Inside,
        );
        x += 22.0;
    }
    ui.painter().text(
        egui::pos2(x, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        theme.strong_font(13.0),
        if name.is_some() { p.text } else { p.text_faint },
    );
    ui.painter().text(
        rect.right_center() - vec2(10.0, 0.0),
        egui::Align2::RIGHT_CENTER,
        icons::CARET_DOWN,
        egui::FontId::proportional(12.0),
        p.text_weak,
    );
    resp.on_hover_text("The state clicks and drags move provinces into")
}

fn state_row(ui: &mut Ui, name: &str, id: StateId, new: bool, on: bool) -> egui::Response {
    let theme = Theme::current(ui.ctx());
    let p = &theme.palette;
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, name));
    if resp.hovered() || on {
        ui.painter().rect_filled(
            rect,
            theme.radius_small(),
            if on { p.accent_soft } else { p.bg_raised },
        );
    }
    let [r, g, b, _] = march_map::state_color(id);
    let sw = egui::Rect::from_center_size(
        egui::pos2(rect.left() + 13.0, rect.center().y),
        vec2(12.0, 12.0),
    );
    ui.painter()
        .rect_filled(sw, 2.0, Color32::from_rgb(r, g, b));
    ui.painter().text(
        egui::pos2(rect.left() + 26.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        name,
        egui::FontId::proportional(13.0),
        p.text,
    );
    let detail = if new {
        format!("new · {id}")
    } else {
        id.to_string()
    };
    ui.painter().text(
        rect.right_center() - vec2(8.0, 0.0),
        egui::Align2::RIGHT_CENTER,
        detail,
        egui::FontId::monospace(11.0),
        if new { p.warning } else { p.text_faint },
    );
    resp
}
