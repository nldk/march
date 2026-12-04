//! The Map tab's "Setup" mode (Studio part 4, track F): redrawing the 1936
//! map. Plan: docs/superpowers/plans/2026-12-02-part4-f-map-setup.md.
//!
//! - The project's `setup State(n) { … }` declarations are read whenever a
//!   document changes ([`SetupWorld`]); the map always shows the states as
//!   the mod starts them (political colours, borders, labels, cards), and
//!   the Inspector gets the same world (`state_setup::current`).
//! - In Setup mode (the "Setup" button in the map's toolbar) the
//!   [`StateTool`] overlay is on: changed states get a gold dot, the owner
//!   brush paints states (one stroke = one undo step), Alt+click picks a
//!   state's owner as the brush, Shift+click / Shift+drag select several
//!   states, Esc puts the brush away. The Inspector's state card becomes
//!   editable.

use egui::{Align2, Color32, CornerRadius, RichText, Sense, Stroke, StrokeKind, Ui, vec2};
use march_edit::Workspace;
use march_map::StateId;
use march_studio_inspector::model::state_card::{setup_of, write_each};
use march_studio_inspector::model::state_setup::{self, SetupWorld, Write, apply, to_map_state};
use march_studio_map::style::MapStyle;
use march_studio_map::{MapLayer, MapMode, MapView, SharedTool, StateTool, ToolEvent};
use march_studio_ui::widgets::{DropdownItem, filter_items};
use march_studio_ui::{Selection, StudioCtx, Theme, icons, widgets};
use std::path::Path;
use std::sync::Arc;

/// Index of the Setup layer in the map's toolbar (see [`layers`]).
pub const SETUP_LAYER: usize = 0;

/// The layer buttons of the Map tab's toolbar.
pub fn layers() -> Vec<MapLayer> {
    vec![MapLayer {
        icon: icons::PENCIL_SIMPLE,
        name: "Setup".into(),
        tip: "Redraw the 1936 map: give states to countries with the owner brush, \
              edit a state's owner, cores and buildings in the Inspector"
            .into(),
    }]
}

/// Changes whenever any document's text changes.
fn docs_version(ws: &Workspace) -> u64 {
    ws.documents()
        .map(|d| d.version.wrapping_add(1))
        .fold(0u64, u64::wrapping_add)
}

/// Countries listed at most in the brush's search.
const MAX_ROWS: usize = 80;

pub struct SetupMode {
    tool: SharedTool,
    /// The owner brush's country.
    pub brush: Option<String>,
    /// The brush also adds a core of its country.
    pub add_core: bool,
    world: Arc<SetupWorld>,
    /// Documents version and map the world was built from.
    built_from: Option<(u64, usize)>,
    /// What the override last given to the map was made from: the
    /// world's effective states, the map and the stroke previewed.
    shown: Option<(usize, usize, Vec<StateId>)>,
    overlay_on: bool,
    search: String,
    card_rect: Option<egui::Rect>,
}

impl Default for SetupMode {
    fn default() -> Self {
        SetupMode::new()
    }
}

impl SetupMode {
    pub fn new() -> Self {
        SetupMode {
            tool: SharedTool::default(),
            brush: None,
            add_core: true,
            world: Arc::default(),
            built_from: None,
            shown: None,
            overlay_on: false,
            search: String::new(),
            card_rect: None,
        }
    }

    pub fn world(&self) -> &Arc<SetupWorld> {
        &self.world
    }

    pub fn tool(&self) -> &SharedTool {
        &self.tool
    }

    fn rebuild(&mut self, ws: &Workspace, view: &MapView, editing: bool) {
        let docs: Vec<(&Path, &str)> = ws
            .documents()
            .map(|d| (d.path.as_path(), d.text.as_str()))
            .collect();
        // New states are numbered in the order the last build kept.
        let ids = std::fs::read_to_string(ws.root().join(march_build::project::IDS_FILE))
            .ok()
            .and_then(|t| march_project::ids::IdRegistry::load(&t).ok());
        let mut w = SetupWorld::build(docs, view.map().map(|m| &**m), ids.as_ref());
        w.editing = editing;
        self.world = Arc::new(w);
        let map = view.map().map_or(0, |m| Arc::as_ptr(m) as usize);
        self.built_from = Some((docs_version(ws), map));
    }

    /// Every frame, before the map is drawn: the world from the documents,
    /// published; the overlay on or off with the Setup layer; the states
    /// as the mod starts them (and the stroke being painted) on the map.
    pub fn sync(&mut self, ctx: &egui::Context, ws: &Workspace, view: &mut MapView) {
        let editing = view.layer() == Some(SETUP_LAYER) && view.map().is_some();
        // The state card is editable in Setup and States mode.
        let card = (editing || view.layer() == Some(crate::panels::map::STATES_LAYER))
            && view.map().is_some();
        let map_ptr = view.map().map_or(0, |m| Arc::as_ptr(m) as usize);
        if self.built_from != Some((docs_version(ws), map_ptr)) || self.world.editing != card {
            self.rebuild(ws, view, card);
        }
        state_setup::publish(ctx, Some(self.world.clone()));
        if editing != self.overlay_on {
            self.overlay_on = editing;
            if editing {
                view.set_overlay(Some(Box::new(StateTool::new(self.tool.clone()))));
                // Owners are what the mode is about.
                if !view.mode().same_kind(MapMode::Political) {
                    view.set_mode(MapMode::Political);
                }
            } else {
                view.set_overlay(None);
                self.brush = None;
            }
        }
        let theme = Theme::current(ctx);
        let brush_color = self.brush.as_deref().and_then(|tag| {
            let c = view.map()?.country(tag)?.color;
            Some(Color32::from_rgb(c[0], c[1], c[2]))
        });
        let stroke = {
            let mut t = self.tool.lock().expect("tool state");
            t.brush = editing && self.brush.is_some();
            t.brush_color = brush_color;
            t.marker_color = Some(theme.palette.warning);
            t.marked = if editing {
                self.world.setups.states.keys().copied().collect()
            } else {
                Vec::new()
            };
            t.stroke.clone()
        };
        // The stroke being painted shows at once, before it is written.
        let stroke = if self.brush.is_some() {
            stroke
        } else {
            Vec::new()
        };
        let key = (Arc::as_ptr(&self.world.effective) as usize, map_ptr, stroke);
        if self.shown.as_ref() != Some(&key) {
            let over = match (&self.brush, view.map()) {
                (Some(tag), Some(map)) if !key.2.is_empty() => {
                    let mut over = (*self.world.effective).clone();
                    for &s in &key.2 {
                        let Some((game, mut ch)) = setup_of(&self.world, map, s) else {
                            continue;
                        };
                        let Some(shown) = over.get(s).or_else(|| map.state(s)).cloned() else {
                            continue;
                        };
                        ch.paint(&game, tag, self.add_core);
                        let mut st = to_map_state(&shown, &apply(&game, &ch));
                        // Provinces, victory points and buildings as shown.
                        st.victory_points = shown.victory_points.clone();
                        over.insert(s, st);
                    }
                    Arc::new(over)
                }
                _ => self.world.effective.clone(),
            };
            self.tool.lock().expect("tool state").over = Some(over.clone());
            view.set_state_override(Some(over));
            self.shown = Some(key);
        }
    }

    /// The changes painting `states` with the brush writes.
    pub fn paint_write(&self, view: &MapView, states: &[StateId]) -> Option<Write> {
        let tag = self.brush.as_deref()?;
        let map = view.map()?;
        let core = self.add_core;
        let w = write_each(&self.world, map, states, &|game, ch| {
            ch.paint(game, tag, core)
        });
        (!w.is_empty()).then_some(w)
    }

    /// The world from the documents at once (after an edit), and the map
    /// following it: no frame of the old states.
    pub fn refresh(&mut self, ctx: &egui::Context, ws: &Workspace, view: &mut MapView) {
        let editing = self.world.editing;
        self.rebuild(ws, view, editing);
        self.sync(ctx, ws, view);
    }

    /// After the map was drawn: the tool's gestures become edits and
    /// selections; the brush card over the map.
    pub fn after_ui(&mut self, ui: &mut Ui, cx: &mut StudioCtx, view: &mut MapView) {
        if !self.overlay_on {
            return;
        }
        let events = self.tool.lock().expect("tool state").take_events();
        for e in events {
            match e {
                ToolEvent::Paint(states) => {
                    if let Some(w) = self.paint_write(view, &states) {
                        let ops = write_ops(&self.world, view, cx, &w);
                        if let Err(e) = cx.ws.apply_all(ops) {
                            cx.toasts
                                .error(format!("The states could not be written: {e}"));
                        }
                        // The new world at once: no frame of the old colours.
                        self.rebuild(cx.ws, view, true);
                        self.sync(ui.ctx(), cx.ws, view);
                    }
                }
                ToolEvent::PickOwner(s) => {
                    let owner = self
                        .world
                        .effective
                        .get(s)
                        .and_then(|st| st.owner.clone())
                        .or_else(|| view.map()?.state(s)?.owner.clone());
                    if let Some(o) = owner {
                        self.brush = Some(o);
                    }
                }
                ToolEvent::StopBrush => self.brush = None,
                ToolEvent::Toggle(s) => {
                    let mut states = selected_states(cx.selection);
                    match states.iter().position(|x| *x == s) {
                        Some(i) => {
                            states.remove(i);
                        }
                        None => states.push(s),
                    }
                    *cx.selection = states_selection(states);
                }
                ToolEvent::Boxed(found) => {
                    if !found.is_empty() {
                        let mut states = selected_states(cx.selection);
                        for s in found {
                            if !states.contains(&s) {
                                states.push(s);
                            }
                        }
                        *cx.selection = states_selection(states);
                    }
                }
            }
        }
        self.brush_card(ui, view);
    }

    fn brush_card(&mut self, ui: &mut Ui, view: &mut MapView) {
        let rect = view.view_rect();
        if rect.width() < 360.0 || rect.height() < 220.0 {
            self.card_rect = None;
            return;
        }
        let theme = Theme::current(ui.ctx());
        let style = MapStyle::for_theme(&theme);
        let p = theme.palette.clone();
        let changed = self.world.setups.states.len();
        let countries: Vec<(String, String)> = view
            .map()
            .map(|m| {
                let mut v: Vec<(String, String)> = m
                    .countries()
                    .filter(|c| !c.name.is_empty())
                    .map(|c| (c.tag.clone(), c.name.clone()))
                    .collect();
                v.sort_by(|a, b| a.1.cmp(&b.1));
                v
            })
            .unwrap_or_default();
        let items: Vec<DropdownItem> = countries
            .iter()
            .map(|(t, n)| DropdownItem::new(n.clone()).detail(t.clone()))
            .collect();
        let matches: Vec<usize> = filter_items(&items, &self.search)
            .into_iter()
            .take(MAX_ROWS)
            .collect();
        let brush = self.brush.clone();
        let brush_name = brush.as_deref().map(|t| {
            countries
                .iter()
                .find(|(tag, _)| tag == t)
                .map_or(t.to_owned(), |(_, n)| n.clone())
        });
        let brush_flag = brush.as_deref().and_then(|t| view.flag(ui.ctx(), t));
        let brush_color = brush.as_deref().and_then(|t| {
            let c = view.map()?.country(t)?.color;
            Some(Color32::from_rgb(c[0], c[1], c[2]))
        });
        // Flags of the rows the list shows.
        let rows: Vec<(String, String, Option<egui::TextureHandle>, Option<Color32>)> = matches
            .iter()
            .map(|&i| {
                let (tag, name) = &countries[i];
                let color = view
                    .map()
                    .and_then(|m| m.country(tag))
                    .map(|c| Color32::from_rgb(c.color[0], c.color[1], c.color[2]));
                (tag.clone(), name.clone(), view.flag(ui.ctx(), tag), color)
            })
            .collect();
        let mut picked: Option<Option<String>> = None;
        let below_toolbar = if rect.width() >= 1100.0 { 60.0 } else { 108.0 };
        let area = egui::Area::new(ui.scope_id().with("march_map_setup_brush"))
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
                        ui.set_width(236.0);
                        ui.spacing_mut().item_spacing.y = 6.0;
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(icons::PAINT_BRUSH).size(14.0).color(p.accent));
                            ui.label(
                                RichText::new("OWNER BRUSH")
                                    .font(theme.strong_font(10.5))
                                    .color(p.text_faint)
                                    .extra_letter_spacing(theme.metrics.caps_spacing),
                            );
                        });
                        ui.horizontal(|ui| {
                            let w = if brush.is_some() { 200.0 } else { 236.0 };
                            let resp = country_button(
                                ui,
                                w,
                                brush_name.as_deref(),
                                brush_flag.as_ref(),
                                brush_color,
                            );
                            let popup_id = ui.scope_id().with("march_map_setup_brush_list");
                            if resp.clicked() {
                                self.search.clear();
                            }
                            egui::Popup::from_toggle_button_response(&resp)
                                .id(popup_id)
                                .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                                .width(250.0)
                                .show(|ui| {
                                    let search = widgets::search_input(
                                        ui,
                                        &mut self.search,
                                        "Search countries…",
                                    );
                                    if resp.clicked() {
                                        search.request_focus();
                                    }
                                    ui.add_space(4.0);
                                    egui::ScrollArea::vertical()
                                        .max_height(300.0)
                                        .show(ui, |ui| {
                                            if rows.is_empty() {
                                                ui.label(
                                                    RichText::new("No country matches")
                                                        .color(p.text_faint),
                                                );
                                            }
                                            for (tag, name, flag, color) in &rows {
                                                let on = brush.as_deref() == Some(tag);
                                                if country_row(
                                                    ui,
                                                    name,
                                                    tag,
                                                    flag.as_ref(),
                                                    *color,
                                                    on,
                                                )
                                                .clicked()
                                                {
                                                    picked = Some(Some(tag.clone()));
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
                                    if enter && let Some((tag, ..)) = rows.first() {
                                        picked = Some(Some(tag.clone()));
                                    }
                                    if picked.is_some() {
                                        ui.close();
                                    }
                                });
                            if brush.is_some()
                                && widgets::icon_button(ui, icons::X, "Put the brush away (Esc)")
                                    .clicked()
                            {
                                picked = Some(None);
                            }
                        });
                        widgets::toggle_switch(ui, &mut self.add_core, "also add a core");
                        let hint = if brush.is_some() {
                            "Click or drag over states · Esc stops"
                        } else {
                            "Alt+click: its owner · Shift+click: select"
                        };
                        ui.label(RichText::new(hint).size(11.5).color(p.text_weak));
                        if changed > 0 {
                            ui.separator();
                            ui.horizontal(|ui| {
                                let (r, _) =
                                    ui.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
                                ui.painter().circle(
                                    r.center(),
                                    4.2,
                                    p.warning,
                                    Stroke::new(1.4, Color32::from_rgb(40, 30, 16)),
                                );
                                let n = if changed == 1 {
                                    "1 state changed from the game".to_owned()
                                } else {
                                    format!("{changed} states changed from the game")
                                };
                                ui.label(RichText::new(n).size(11.5).color(p.text_weak));
                            });
                        }
                    });
            });
        self.card_rect = Some(area.response.rect);
        if let Some(b) = picked {
            self.brush = b;
        }
    }

    /// Where the brush card was last drawn (it covers part of the map).
    pub fn card_rect(&self) -> Option<egui::Rect> {
        self.card_rect.filter(|_| self.overlay_on)
    }
}

/// The edits of `w` over the current documents.
pub fn write_ops(
    world: &SetupWorld,
    view: &MapView,
    cx: &StudioCtx,
    w: &Write,
) -> Vec<march_edit::EditOp> {
    let map = view.map().cloned();
    w.ops(
        &world.setups,
        &|p| cx.ws.document(p).map(|d| d.text.clone()),
        &|s| map.as_ref()?.state(s).map(|s| s.name.clone()),
    )
}

/// The states of a selection (one state, several, or none).
pub fn selected_states(sel: &Selection) -> Vec<StateId> {
    match sel {
        Selection::State(s) => vec![*s],
        Selection::States(v) => v.clone(),
        _ => Vec::new(),
    }
}

/// One state as `State`, several as `States`, none as `None`.
pub fn states_selection(states: Vec<StateId>) -> Selection {
    match states.as_slice() {
        [] => Selection::None,
        [s] => Selection::State(*s),
        _ => Selection::States(states),
    }
}

/// A flag (or a colour swatch) in a thin dark frame.
fn flag_box(
    ui: &mut Ui,
    size: egui::Vec2,
    flag: Option<&egui::TextureHandle>,
    color: Option<Color32>,
) {
    let (r, _) = ui.allocate_exact_size(size, Sense::hover());
    match (flag, color) {
        (Some(t), _) => {
            egui::Image::new(t)
                .corner_radius(CornerRadius::same(1))
                .paint_at(ui, r);
        }
        (None, Some(c)) => {
            ui.painter().rect_filled(r, CornerRadius::same(1), c);
        }
        (None, None) => {}
    }
    ui.painter().rect_stroke(
        r,
        CornerRadius::same(1),
        Stroke::new(1.0, Color32::from_black_alpha(140)),
        StrokeKind::Inside,
    );
}

/// The brush's country: flag, name and a caret; opens the country list.
fn country_button(
    ui: &mut Ui,
    width: f32,
    name: Option<&str>,
    flag: Option<&egui::TextureHandle>,
    color: Option<Color32>,
) -> egui::Response {
    let theme = Theme::current(ui.ctx());
    let p = &theme.palette;
    let h = 30.0;
    let (rect, resp) = ui.allocate_exact_size(vec2(width, h), Sense::click());
    let label = name.unwrap_or("Pick a country");
    resp.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::ComboBox, true, format!("Brush: {label}"))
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
        StrokeKind::Inside,
    );
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(rect.shrink2(vec2(8.0, 0.0)))
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    if name.is_some() {
        flag_box(&mut child, vec2(24.0, 15.0), flag, color);
        child.add_space(4.0);
    } else {
        child.label(RichText::new(icons::FLAG).size(14.0).color(p.text_faint));
    }
    child.label(
        RichText::new(label)
            .font(theme.strong_font(13.0))
            .color(if name.is_some() { p.text } else { p.text_faint }),
    );
    ui.painter().text(
        rect.right_center() - vec2(10.0, 0.0),
        Align2::RIGHT_CENTER,
        icons::CARET_DOWN,
        egui::FontId::proportional(12.0),
        p.text_weak,
    );
    resp.on_hover_text("The country the brush gives states to")
}

fn country_row(
    ui: &mut Ui,
    name: &str,
    tag: &str,
    flag: Option<&egui::TextureHandle>,
    color: Option<Color32>,
    on: bool,
) -> egui::Response {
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
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(rect.shrink2(vec2(6.0, 0.0)))
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    flag_box(&mut child, vec2(21.0, 13.0), flag, color);
    child.add_space(4.0);
    child.label(RichText::new(name).size(13.0).color(p.text));
    child.label(
        RichText::new(tag)
            .size(11.0)
            .color(p.text_faint)
            .monospace(),
    );
    resp
}
