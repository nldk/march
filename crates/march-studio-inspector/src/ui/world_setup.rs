//! The editable state card (Studio part 4, the Map tab's Setup mode): the
//! owner, controller, cores, claims, category, manpower, buildings,
//! resources and victory points of one state or of several at once,
//! written as `setup State(n) { … }` declarations (`model::state_card`,
//! `model::state_setup`).
//!
//! A field the mod changed has a gold dot; hovering its name shows the
//! game's value, ↺ puts it back. "Reset … to game" removes the setup.

use super::style::Palette;
use super::widgets::{LABEL_WIDTH, add_button, section};
use super::world::{
    Header, color_of, country_name, header, layered, no_map_banner, none, number, province_chip,
    readable, state_chip, thousands, used_in_section, value, wrap,
};
use crate::env::InspectorEnv;
use crate::model::state_card::{CardEdit, CardState, Shared, card_write, common};
use crate::model::state_ops::{self, Target};
use crate::model::state_setup::{Field, SetupWorld, Write};
use egui::{
    Align, Color32, CornerRadius, Id, Layout, Margin, Response, RichText, Sense, Stroke,
    StrokeKind, Ui, vec2,
};
use march_map::{Map, StateId};
use march_studio_ui::icons as icon;
use march_studio_ui::places::{ChipAction, PlaceLookup, place_chips};
use march_studio_ui::{PickKind, PickRequest, Picked, PickedItem};
use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::Arc;

/// Countries listed at most in a country menu (type to narrow).
const MENU_ROWS: usize = 60;

/// The editable card for `ids` (one state or several).
pub fn card(
    ui: &mut Ui,
    env: &mut dyn InspectorEnv,
    map: &Arc<Map>,
    world: &Arc<SetupWorld>,
    ids: &[StateId],
) {
    let mut seen = BTreeSet::new();
    let states: Vec<CardState> = ids
        .iter()
        .filter(|s| seen.insert(**s))
        .filter_map(|s| CardState::of(world, map, *s))
        .collect();
    if states.is_empty() {
        return;
    }
    let mut edits: Vec<CardEdit> = Vec::new();
    let mut picks: Vec<(PickKind, Option<Picked>, PickFor)> = Vec::new();
    let mut writes: Vec<Write> = Vec::new();
    let mut cx = Cx {
        map,
        world,
        states: &states,
        edits: &mut edits,
        picks: &mut picks,
        writes: &mut writes,
    };
    if states.len() == 1 {
        one_state(ui, env, &mut cx);
    } else {
        several_states(ui, env, &mut cx);
    }
    let ids: Vec<StateId> = states.iter().map(|s| s.id).collect();
    for edit in edits {
        commit(env, map, world, &ids, &edit);
    }
    for w in writes {
        commit_write(env, map, world, &w);
    }
    for (kind, current, what) in picks {
        let (world, map, ids) = (world.clone(), map.clone(), ids.clone());
        let texts = snapshot(env, &world);
        env.pick(PickRequest {
            kind,
            current,
            constraint: what.constraint(),
            on_pick: Box::new(move |picked| {
                let Some(edit) = what.edit(picked) else {
                    return Vec::new();
                };
                let w = card_write(&world, &map, &ids, &edit);
                w.ops(&world.setups, &|p| texts.get(p).cloned(), &|s| {
                    map.state(s).map(|s| s.name.clone())
                })
            }),
        });
    }
}

/// Several states selected outside Setup mode: their names, clickable.
pub fn states_list(
    ui: &mut Ui,
    env: &mut dyn InspectorEnv,
    map: Option<&Arc<Map>>,
    world: Option<&SetupWorld>,
    ids: &[StateId],
) {
    header(
        ui,
        env,
        Header {
            kind: "States",
            id: ids.len().to_string(),
            name: format!("{} states", ids.len()),
            subline: String::new(),
            glyph: icon::SQUARES_FOUR,
            strip: None,
            flag: None,
            editing: false,
        },
    );
    if map.is_none() {
        no_map_banner(ui);
    }
    let _ = world;
    wrap(ui, |ui| {
        for s in ids {
            state_chip(ui, env, map, *s);
        }
    });
}

/// What a map pick sets.
#[derive(Debug, Clone, Copy)]
enum PickFor {
    Owner,
    Controller,
    Core,
    Claim,
    /// A new victory point in this state (a province of it).
    VictoryPoint(StateId),
}

/// The value a new victory point starts with (the user then sets it).
const NEW_VICTORY_POINTS: f64 = 1.0;

impl PickFor {
    fn edit(self, picked: &Picked) -> Option<CardEdit> {
        Some(match (self, picked) {
            (PickFor::Owner, Picked::Country(tag)) => CardEdit::Owner(Some(tag.clone())),
            (PickFor::Controller, Picked::Country(tag)) => CardEdit::Controller(Some(tag.clone())),
            (PickFor::Core, Picked::Country(tag)) => CardEdit::AddCore(tag.clone()),
            (PickFor::Claim, Picked::Country(tag)) => CardEdit::AddClaim(tag.clone()),
            (PickFor::VictoryPoint(_), Picked::Province(p)) => {
                CardEdit::VictoryPoints(*p, NEW_VICTORY_POINTS)
            }
            _ => return None,
        })
    }

    /// The picker's restriction (only the state's own provinces).
    fn constraint(self) -> Option<String> {
        match self {
            PickFor::VictoryPoint(state) => Some(format!("state == {state}")),
            _ => None,
        }
    }
}

struct Cx<'a> {
    map: &'a Arc<Map>,
    world: &'a SetupWorld,
    states: &'a [CardState],
    edits: &'a mut Vec<CardEdit>,
    picks: &'a mut Vec<(PickKind, Option<Picked>, PickFor)>,
    /// Writes made directly (a new state's name, merging it away).
    writes: &'a mut Vec<Write>,
}

/// The current text of every file a write may touch (for a map pick,
/// whose edits are made later).
fn snapshot(env: &dyn InspectorEnv, world: &SetupWorld) -> HashMap<PathBuf, String> {
    let mut files: BTreeSet<PathBuf> = world
        .setups
        .states
        .values()
        .map(|s| s.file.clone())
        .chain(world.setups.new_states.iter().map(|s| s.file.clone()))
        .collect();
    files.insert(world.setups.target_file());
    files
        .into_iter()
        .filter_map(|f| Some((f.clone(), env.text(&f)?)))
        .collect()
}

/// Writes one card edit (one undo step per file).
fn commit(
    env: &mut dyn InspectorEnv,
    map: &Map,
    world: &SetupWorld,
    ids: &[StateId],
    edit: &CardEdit,
) {
    let w = card_write(world, map, ids, edit);
    commit_write(env, map, world, &w);
}

/// Writes `w` (one undo step per file).
pub(crate) fn commit_write(env: &mut dyn InspectorEnv, map: &Map, world: &SetupWorld, w: &Write) {
    if w.is_empty() {
        return;
    }
    let ops = w.ops(&world.setups, &|p| env.text(p), &|s| {
        map.state(s).map(|s| s.name.clone())
    });
    if ops.is_empty() {
        return;
    }
    if let Err(e) = env.apply_all(ops) {
        env.error(format!("The state setup could not be written: {e}"));
    }
}

// ---- rows ------------------------------------------------------------------

/// How a field differs from the game, for its gold dot.
enum Mark {
    Game,
    /// Changed; hover shows this (the game's value).
    Changed(String),
}

/// A field row: gold dot, name (hover: the game's value), content, and
/// ↺ when changed; `true` when ↺ was clicked.
fn setup_row(ui: &mut Ui, label: &str, mark: &Mark, add: impl FnOnce(&mut Ui)) -> bool {
    setup_row_with(ui, label, None, mark, add)
}

/// [`setup_row`] whose name shows `tip` on hover (with the game's value
/// when changed).
fn setup_row_with(
    ui: &mut Ui,
    label: &str,
    tip: Option<&str>,
    mark: &Mark,
    add: impl FnOnce(&mut Ui),
) -> bool {
    let pal = Palette::of(ui.visuals());
    let mut reset = false;
    ui.horizontal(|ui| {
        let (rect, resp) = ui.allocate_exact_size(vec2(LABEL_WIDTH, 24.0), Sense::hover());
        let changed = matches!(mark, Mark::Changed(_));
        if changed {
            changed_dot(ui, egui::pos2(rect.left() + 4.0, rect.center().y), &pal);
        }
        ui.painter().text(
            egui::pos2(rect.left() + 13.0, rect.center().y),
            egui::Align2::LEFT_CENTER,
            label,
            egui::FontId::proportional(13.0),
            if changed { pal.text } else { pal.weak },
        );
        // Named for screen readers and tests: the field, and what the
        // game has when the mod changed it.
        let name = match mark {
            Mark::Changed(game) => format!("{label} (changed; game: {game})"),
            Mark::Game => label.to_owned(),
        };
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &name));
        let hover = match (tip, mark) {
            (Some(t), Mark::Changed(game)) => Some(format!("{t} · game: {game}")),
            (None, Mark::Changed(game)) => Some(format!("game: {game}")),
            (Some(t), Mark::Game) => Some(t.to_owned()),
            (None, Mark::Game) => None,
        };
        if let Some(h) = hover {
            resp.on_hover_text(h);
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if changed {
                reset = reset_button(ui, label).clicked();
            } else {
                ui.add_space(22.0);
            }
            ui.with_layout(Layout::left_to_right(Align::Center), add);
        });
    });
    reset
}

/// The gold "changed from the game" dot.
fn changed_dot(ui: &Ui, at: egui::Pos2, pal: &Palette) {
    ui.painter().circle(
        at,
        3.6,
        pal.warn,
        Stroke::new(1.0, pal.warn.gamma_multiply(0.45)),
    );
}

fn reset_button(ui: &mut Ui, what: &str) -> Response {
    let pal = Palette::of(ui.visuals());
    let tip = format!("Reset {} to the game", what.to_lowercase());
    let resp = ui.add(
        egui::Button::new(
            RichText::new(icon::ARROW_COUNTER_CLOCKWISE)
                .size(13.0)
                .color(pal.weak),
        )
        .frame(false)
        .min_size(vec2(20.0, 20.0)),
    );
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &tip));
    resp.on_hover_text(tip)
}

fn small_icon_button(ui: &mut Ui, glyph: &str, tip: &str) -> Response {
    let pal = Palette::of(ui.visuals());
    let resp = ui.add(
        egui::Button::new(RichText::new(glyph).size(14.0).color(pal.weak))
            .frame(false)
            .min_size(vec2(20.0, 20.0)),
    );
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tip));
    resp.on_hover_text(tip)
}

/// A − n + stepper; the change asked for.
fn stepper(ui: &mut Ui, label: &str, shown: &str) -> Option<i32> {
    let pal = Palette::of(ui.visuals());
    let mut out = None;
    ui.spacing_mut().item_spacing.x = 2.0;
    let button = |ui: &mut Ui, glyph: &str, tip: String| {
        let resp = ui.add(
            egui::Button::new(RichText::new(glyph).size(12.0).color(pal.text))
                .fill(pal.field)
                .stroke(Stroke::new(1.0, pal.border))
                .corner_radius(pal.radius)
                .min_size(vec2(22.0, 20.0)),
        );
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &tip));
        resp.on_hover_text(tip)
    };
    if button(ui, icon::MINUS, format!("Fewer: {label}")).clicked() {
        out = Some(-1);
    }
    let (r, _) = ui.allocate_exact_size(vec2(34.0, 20.0), Sense::hover());
    ui.painter().text(
        r.center(),
        egui::Align2::CENTER_CENTER,
        shown,
        egui::FontId::monospace(13.0),
        pal.text,
    );
    if button(ui, icon::PLUS, format!("More: {label}")).clicked() {
        out = Some(1);
    }
    out
}

/// A number edited by dragging or typing, written when the drag or the
/// typing ends (one undo step); the new value.
fn drag_number(ui: &mut Ui, salt: &str, current: f64, speed: f64, whole: bool) -> Option<f64> {
    let id = ui.make_persistent_id(("setup-number", salt));
    let mut v = ui.data(|d| d.get_temp::<f64>(id)).unwrap_or(current);
    let mut drag = egui::DragValue::new(&mut v)
        .speed(speed)
        .range(0.0..=f64::MAX);
    drag = if whole {
        drag.max_decimals(0)
            .custom_formatter(|n, _| thousands(n.round() as i64))
            .custom_parser(|s| s.replace([',', ' ', '_'], "").parse().ok())
    } else {
        drag.max_decimals(1).custom_formatter(|n, _| number(n))
    };
    let resp = ui.add(drag);
    let editing = resp.dragged() || resp.has_focus();
    if resp.drag_stopped() || resp.lost_focus() {
        ui.data_mut(|d| d.remove::<f64>(id));
        let v = if whole { v.round() } else { v };
        return (v != current).then_some(v);
    }
    if editing {
        ui.data_mut(|d| d.insert_temp(id, v));
    } else {
        ui.data_mut(|d| d.remove::<f64>(id));
    }
    None
}

// ---- countries ------------------------------------------------------------------

/// A country as a button (flag or colour, name, caret) that opens a list
/// of every country to choose from; the choice (`Some(None)`: `none`).
fn country_menu(
    ui: &mut Ui,
    env: &mut dyn InspectorEnv,
    map: &Arc<Map>,
    salt: &str,
    current: Option<&str>,
    shown: &str,
    none_option: Option<&str>,
) -> Option<Option<String>> {
    let pal = Palette::of(ui.visuals());
    let flag = current
        .and_then(|t| env.flag_sprite(t))
        .and_then(|s| env.sprite(ui.ctx(), &s));
    let swatch = current.and_then(|t| color_of(Some(map), t));
    // Measured first: the button fits its name.
    let font = egui::FontId::proportional(12.5);
    let galley = ui
        .painter()
        .layout_no_wrap(shown.to_owned(), font, pal.text);
    let lead = if current.is_some() { 26.0 } else { 0.0 };
    let width = (galley.size().x + lead + 34.0).min(ui.available_width().max(80.0));
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 24.0), Sense::click());
    let label = format!("Choose: {salt}");
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, &label));
    let hovered = resp.hovered();
    let p = ui.painter();
    let radius = CornerRadius::same(pal.radius.nw.max(3) * 2);
    p.rect(
        rect,
        radius,
        if hovered { pal.hover() } else { pal.field },
        Stroke::new(1.0, if hovered { pal.accent } else { pal.border }),
        StrokeKind::Inside,
    );
    let mut x = rect.left() + 7.0;
    if current.is_some() {
        let r = egui::Rect::from_min_size(egui::pos2(x, rect.center().y - 7.0), vec2(21.0, 14.0));
        match (&flag, swatch) {
            (Some(t), _) => {
                egui::Image::new(t)
                    .corner_radius(CornerRadius::same(1))
                    .paint_at(ui, r);
            }
            (None, Some(c)) => {
                ui.painter().rect_filled(r, CornerRadius::same(1), c);
            }
            _ => {}
        }
        ui.painter().rect_stroke(
            r,
            CornerRadius::same(1),
            Stroke::new(1.0, Color32::from_black_alpha(140)),
            StrokeKind::Inside,
        );
        x += lead;
    }
    let text_color = if current.is_some() {
        pal.text
    } else {
        pal.weak
    };
    ui.painter().galley(
        egui::pos2(x, rect.center().y - galley.size().y / 2.0),
        galley,
        text_color,
    );
    ui.painter().text(
        rect.right_center() - vec2(8.0, 0.0),
        egui::Align2::RIGHT_CENTER,
        icon::CARET_DOWN,
        egui::FontId::proportional(11.0),
        pal.weak,
    );
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    let search_id = resp.id.with("search");
    if resp.clicked() {
        ui.data_mut(|d| d.insert_temp(search_id, String::new()));
    }
    let mut picked = None;
    egui::Popup::menu(&resp)
        .id(resp.id.with("menu"))
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .width(240.0)
        .show(|ui| {
            let mut search: String = ui.data(|d| d.get_temp(search_id)).unwrap_or_default();
            let edit = ui.add(
                egui::TextEdit::singleline(&mut search)
                    .hint_text("Search countries…")
                    .desired_width(f32::INFINITY),
            );
            if resp.clicked() {
                edit.request_focus();
            }
            ui.data_mut(|d| d.insert_temp(search_id, search.clone()));
            let needle = search.trim().to_lowercase();
            let mut rows: Vec<(&str, &str, [u8; 3])> = map
                .countries()
                .filter(|c| {
                    needle.is_empty()
                        || c.tag.to_lowercase().contains(&needle)
                        || c.name.to_lowercase().contains(&needle)
                })
                .map(|c| (c.tag.as_str(), c.name.as_str(), c.color))
                .collect();
            rows.sort_by(|a, b| a.1.cmp(b.1));
            let more = rows.len() > MENU_ROWS;
            rows.truncate(MENU_ROWS);
            ui.add_space(4.0);
            egui::ScrollArea::vertical()
                .max_height(280.0)
                .show(ui, |ui| {
                    if let Some(n) = none_option
                        && menu_row(ui, None, n, "", current.is_none()).clicked()
                    {
                        picked = Some(None);
                    }
                    for (tag, name, c) in &rows {
                        let swatch = Color32::from_rgb(c[0], c[1], c[2]);
                        let name = if name.is_empty() { tag } else { name };
                        if menu_row(ui, Some(swatch), name, tag, current == Some(*tag)).clicked() {
                            picked = Some(Some((*tag).to_owned()));
                        }
                    }
                    if rows.is_empty() {
                        ui.label(RichText::new("No country matches").color(pal.weak));
                    }
                    if more {
                        ui.label(
                            RichText::new("Type to find more…")
                                .size(11.5)
                                .color(pal.weak),
                        );
                    }
                });
            if ui.input(|i| i.key_pressed(egui::Key::Enter))
                && let Some((tag, ..)) = rows.first()
            {
                picked = Some(Some((*tag).to_owned()));
            }
            if picked.is_some() {
                ui.close();
            }
        });
    picked
}

fn menu_row(ui: &mut Ui, swatch: Option<Color32>, name: &str, tag: &str, on: bool) -> Response {
    let pal = Palette::of(ui.visuals());
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, name));
    if resp.hovered() || on {
        ui.painter().rect_filled(
            rect,
            pal.radius,
            if on {
                pal.accent.gamma_multiply(0.18)
            } else {
                pal.hover()
            },
        );
    }
    let mut x = rect.left() + 6.0;
    if let Some(c) = swatch {
        let r = egui::Rect::from_min_size(egui::pos2(x, rect.center().y - 6.0), vec2(18.0, 12.0));
        ui.painter().rect_filled(r, CornerRadius::same(1), c);
        ui.painter().rect_stroke(
            r,
            CornerRadius::same(1),
            Stroke::new(1.0, Color32::from_black_alpha(120)),
            StrokeKind::Inside,
        );
        x += 24.0;
    }
    let g = ui.painter().text(
        egui::pos2(x, rect.center().y),
        egui::Align2::LEFT_CENTER,
        name,
        egui::FontId::proportional(13.0),
        if swatch.is_some() { pal.text } else { pal.weak },
    );
    ui.painter().text(
        egui::pos2(g.right() + 6.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        tag,
        egui::FontId::monospace(11.0),
        pal.weak,
    );
    resp
}

fn map_pick_button(ui: &mut Ui, what: &str) -> bool {
    small_icon_button(ui, icon::MAP_TRIFOLD, &format!("Pick {what} on the map")).clicked()
}

/// Cores or claims as chips with ×, "+ add" opening the map picker.
fn country_list(
    ui: &mut Ui,
    env: &mut dyn InspectorEnv,
    map: &Arc<Map>,
    tags: &[String],
    what: &str,
) -> Option<ChipAction> {
    let lookup = PlaceLookup::new(Some(map.clone()), None);
    let items: Vec<PickedItem> = tags.iter().cloned().map(PickedItem::Country).collect();
    let mut flags: HashMap<String, egui::TextureHandle> = HashMap::new();
    for t in tags {
        if let Some(tex) = env.flag_sprite(t).and_then(|s| env.sprite(ui.ctx(), &s)) {
            flags.insert(t.clone(), tex);
        }
    }
    let w = ui.available_width();
    ui.allocate_ui_with_layout(vec2(w, 0.0), Layout::left_to_right(Align::Min), |ui| {
        ui.set_min_width(w);
        place_chips(
            ui,
            &items,
            &lookup,
            &|t| flags.get(t).cloned(),
            &format!("Add {what}"),
        )
    })
    .inner
}

fn country_text(map: &Arc<Map>, tag: Option<&str>, none_text: &str) -> String {
    match tag {
        Some(t) => {
            let n = country_name(Some(map), t);
            if n == t { n } else { format!("{n} ({t})") }
        }
        None => none_text.to_owned(),
    }
}

fn list_text(map: &Arc<Map>, tags: &[String]) -> String {
    if tags.is_empty() {
        return "none".into();
    }
    tags.iter()
        .map(|t| country_name(Some(map), t))
        .collect::<Vec<_>>()
        .join(", ")
}

/// Categories states have on this map.
fn categories(map: &Map) -> Vec<String> {
    let set: BTreeSet<String> = map.states().filter_map(|s| s.category.clone()).collect();
    set.into_iter().collect()
}

/// Buildings states have on this map.
fn building_kinds(map: &Map) -> Vec<String> {
    let set: BTreeSet<String> = map
        .states()
        .flat_map(|s| s.buildings.keys().cloned())
        .collect();
    set.into_iter().collect()
}

fn combo(ui: &mut Ui, salt: &str, shown: &str, options: &[String]) -> Option<String> {
    let mut out = None;
    egui::ComboBox::from_id_salt(("setup-combo", salt))
        .selected_text(shown)
        .width(170.0)
        .show_ui(ui, |ui| {
            for o in options {
                if ui
                    .selectable_label(readable(o) == shown, readable(o))
                    .clicked()
                {
                    out = Some(o.clone());
                }
            }
        });
    out
}

fn reset_all_button(ui: &mut Ui, text: &str) -> bool {
    let pal = Palette::of(ui.visuals());
    ui.add_space(4.0);
    let resp = ui.add(
        egui::Button::new(
            RichText::new(format!("{}  {text}", icon::ARROW_COUNTER_CLOCKWISE))
                .size(12.5)
                .color(pal.accent_text),
        )
        .fill(pal.accent.gamma_multiply(0.12))
        .stroke(Stroke::new(1.0, pal.accent))
        .corner_radius(pal.radius)
        .min_size(vec2(0.0, 26.0)),
    );
    ui.add_space(6.0);
    resp.on_hover_text("Removes the mod's setup: the game's values again")
        .clicked()
}

// ---- one state --------------------------------------------------------------------

fn one_state(ui: &mut Ui, env: &mut dyn InspectorEnv, cx: &mut Cx<'_>) {
    let map = cx.map;
    let s = &cx.states[0];
    let start = &s.start;
    let ch = &s.changes;
    let owner = start.owner.clone();
    let mut subline = match &owner {
        Some(o) => format!("Owned by {}", country_name(Some(map), o)),
        None => "No owner".into(),
    };
    if s.new.is_some() {
        subline.push_str(" · new, added by the mod");
    } else if !ch.is_empty() || cx.world.is_changed(s.id) {
        subline.push_str(" · changed from the game");
    }
    let flag = owner.as_deref().and_then(|o| env.flag_sprite(o));
    header(
        ui,
        env,
        Header {
            kind: if s.new.is_some() {
                "New state"
            } else {
                "State"
            },
            id: s.id.to_string(),
            name: s.name.clone(),
            subline,
            glyph: icon::SQUARES_FOUR,
            strip: owner.as_deref().and_then(|o| color_of(Some(map), o)),
            flag,
            editing: true,
        },
    );
    let mark = |f: Field, game: String| {
        if ch.changes(&f) {
            Mark::Changed(game)
        } else {
            Mark::Game
        }
    };
    let id = s.id;
    section(
        ui,
        Id::unique(("world-setup-state", "overview")),
        icon::INFO,
        "Overview",
        None,
        true,
        |ui| {
            if let Some(ident) = &s.new
                && let Some(name) = name_row(ui, ident, &s.name)
                && let Some(n) = cx.world.setups.new_state(ident)
            {
                let mut d = n.decl();
                d.name = Some(name);
                let mut w = Write::default();
                w.new_states.insert(ident.clone(), Some(d));
                cx.writes.push(w);
            }
            let m = mark(
                Field::Owner,
                country_text(map, s.game.owner.as_deref(), "no owner"),
            );
            if setup_row(ui, "Owner", &m, |ui| {
                let shown = country_text(map, owner.as_deref(), "No owner");
                if let Some(c) = country_menu(ui, env, map, "owner", owner.as_deref(), &shown, None)
                {
                    cx.edits.push(CardEdit::Owner(c));
                }
                if map_pick_button(ui, "the owner") {
                    cx.picks.push((
                        PickKind::Country,
                        owner.clone().map(Picked::Country),
                        PickFor::Owner,
                    ));
                }
            }) {
                cx.edits.push(CardEdit::Reset(Field::Owner));
            }
            let controller = s.controller().map(str::to_owned);
            let game_controller = s
                .game
                .controller
                .clone()
                .filter(|c| Some(c) != s.game.owner.as_ref());
            let m = mark(
                Field::Controller,
                country_text(map, game_controller.as_deref(), "the owner"),
            );
            if setup_row(ui, "Controller", &m, |ui| {
                let shown = country_text(map, controller.as_deref(), "The owner");
                if let Some(c) = country_menu(
                    ui,
                    env,
                    map,
                    "controller",
                    controller.as_deref(),
                    &shown,
                    Some("The owner"),
                ) {
                    cx.edits.push(CardEdit::Controller(c));
                }
                if map_pick_button(ui, "the controller") {
                    cx.picks.push((
                        PickKind::Country,
                        controller.clone().map(Picked::Country),
                        PickFor::Controller,
                    ));
                }
            }) {
                cx.edits.push(CardEdit::Reset(Field::Controller));
            }
            for (field, label, what, list, game) in [
                (Field::Cores, "Cores", "core", &start.cores, &s.game.cores),
                (
                    Field::Claims,
                    "Claims",
                    "claim",
                    &start.claims,
                    &s.game.claims,
                ),
            ] {
                let m = mark(field.clone(), list_text(map, game));
                if setup_row(ui, label, &m, |ui| {
                    match country_list(ui, env, map, list, what) {
                        Some(ChipAction::Remove(i)) => cx.edits.push(if field == Field::Cores {
                            CardEdit::RemoveCore(list[i].clone())
                        } else {
                            CardEdit::RemoveClaim(list[i].clone())
                        }),
                        Some(ChipAction::Add) => cx.picks.push((
                            PickKind::Country,
                            None,
                            if field == Field::Cores {
                                PickFor::Core
                            } else {
                                PickFor::Claim
                            },
                        )),
                        None => {}
                    }
                }) {
                    cx.edits.push(CardEdit::Reset(field.clone()));
                }
            }
            let cat = start.category.as_deref().map(readable);
            let m = mark(
                Field::Category,
                s.game.category.as_deref().map_or("none".into(), readable),
            );
            if setup_row(ui, "Category", &m, |ui| {
                let shown = cat.clone().unwrap_or_else(|| "none".into());
                if let Some(c) = combo(ui, &format!("cat-{id}"), &shown, &categories(map)) {
                    cx.edits.push(CardEdit::Category(c));
                }
            }) {
                cx.edits.push(CardEdit::Reset(Field::Category));
            }
            let mp = start.manpower.unwrap_or(0);
            let m = mark(
                Field::Manpower,
                thousands(s.game.manpower.unwrap_or(0) as i64),
            );
            if setup_row(ui, "Manpower", &m, |ui| {
                if let Some(v) = drag_number(ui, &format!("mp-{id}"), mp as f64, 1000.0, true) {
                    cx.edits.push(CardEdit::Manpower(v as u64));
                }
            }) {
                cx.edits.push(CardEdit::Reset(Field::Manpower));
            }
            let region = layered(map, Some(cx.world))
                .state(id)
                .and_then(|b| b.provinces.iter().find_map(|p| map.region_of(*p)))
                .map(|r| r.name.clone())
                .filter(|n| !n.is_empty());
            setup_row(ui, "Strategic region", &Mark::Game, |ui| match &region {
                Some(r) => value(ui, r),
                None => none(ui, "none"),
            });
        },
    );
    buildings_section(ui, cx, &format!("{id}"));
    let s = &cx.states[0];
    let start = &s.start;
    let ch = &s.changes;
    let mut keys: Vec<&String> = start.resources.keys().collect();
    keys.extend(
        s.game
            .resources
            .keys()
            .filter(|k| !start.resources.contains_key(*k)),
    );
    if !keys.is_empty() {
        section(
            ui,
            Id::unique(("world-setup-state", "resources")),
            icon::DROP,
            "Resources",
            Some(keys.len()),
            true,
            |ui| {
                for k in keys {
                    let f = Field::Resource(k.clone());
                    let m = if ch.changes(&f) {
                        Mark::Changed(number(s.game.resources.get(k).copied().unwrap_or(0.0)))
                    } else {
                        Mark::Game
                    };
                    let now = start.resources.get(k).copied().unwrap_or(0.0);
                    if setup_row(ui, &readable(k), &m, |ui| {
                        if let Some(v) = drag_number(ui, &format!("res-{id}-{k}"), now, 0.25, true)
                        {
                            cx.edits.push(CardEdit::Resource(k.clone(), v));
                        }
                    }) {
                        cx.edits.push(CardEdit::Reset(f));
                    }
                }
            },
        );
    }
    let vps: Vec<(u32, f64)> = start.victory_points.iter().map(|(p, v)| (*p, *v)).collect();
    section(
        ui,
        Id::unique(("world-setup-state", "victory-points")),
        icon::STAR,
        "Victory points",
        Some(vps.len()),
        true,
        |ui| {
            for (p, v) in vps {
                let f = Field::VictoryPoints(p);
                let m = if ch.changes(&f) {
                    Mark::Changed(number(
                        s.game.victory_points.get(&p).copied().unwrap_or(0.0),
                    ))
                } else {
                    Mark::Game
                };
                // The victory point's name (`Ghent`), the id on hover.
                let (label, tip) = match env.province_name(p) {
                    Some(name) => (name, Some(format!("Province {p}"))),
                    None => (format!("Province {p}"), None),
                };
                if setup_row_with(ui, &label, tip.as_deref(), &m, |ui| {
                    if let Some(n) = drag_number(ui, &format!("vp-{id}-{p}"), v, 0.5, false) {
                        cx.edits.push(CardEdit::VictoryPoints(p, n));
                    }
                }) {
                    cx.edits.push(CardEdit::Reset(f));
                }
            }
            if add_button(ui, "Add victory point")
                .on_hover_text("Pick a province of this state on the map, then set its value")
                .clicked()
            {
                cx.picks
                    .push((PickKind::Province, None, PickFor::VictoryPoint(id)));
            }
        },
    );
    let shown = layered(map, Some(cx.world)).state(id).cloned();
    let new = s.new.clone();
    if let Some(base) = &shown {
        section(
            ui,
            Id::unique(("world-setup-state", "provinces")),
            icon::HEXAGON,
            "Provinces",
            Some(base.provinces.len()),
            // Open when the provinces are what changed.
            new.is_some() || cx.world.reshaped.contains(&id),
            |ui| {
                wrap(ui, |ui| {
                    for p in &base.provinces {
                        let vp = base.victory_points.iter().find(|v| v.0 == *p).map(|v| v.1);
                        province_chip(ui, env, *p, vp);
                    }
                });
                let pal = Palette::of(ui.visuals());
                match &new {
                    Some(ident) => {
                        if let Some(to) = merge_menu(ui, map, cx.world, id) {
                            cx.writes
                                .push(state_ops::merge_into(cx.world, map, ident, &to));
                        }
                    }
                    None => {
                        ui.label(
                            RichText::new(
                                "A state of the game can't be emptied or merged away: \
                                 the game needs every state number. It keeps at least \
                                 one province.",
                            )
                            .size(11.5)
                            .color(pal.weak),
                        );
                    }
                }
            },
        );
    }
    if new.is_none() && !ch.is_empty() && reset_all_button(ui, &format!("Reset {} to game", s.name))
    {
        cx.edits.push(CardEdit::ResetState);
    }
    used_in_section(ui, env, "State", &id.to_string());
}

/// Buildings: a stepper each (several states: each from its own level).
fn buildings_section(ui: &mut Ui, cx: &mut Cx<'_>, salt: &str) {
    let states = cx.states;
    let mut keys: Vec<String> = Vec::new();
    for s in states {
        for k in s.start.buildings.keys().chain(s.game.buildings.keys()) {
            if !keys.contains(k) {
                keys.push(k.clone());
            }
        }
    }
    keys.sort();
    let all = building_kinds(cx.map);
    section(
        ui,
        Id::unique(("world-setup-state", "buildings")),
        icon::FACTORY,
        "Buildings",
        Some(keys.len()),
        true,
        |ui| {
            if keys.is_empty() {
                none(ui, "No buildings.");
            }
            for k in &keys {
                let f = Field::Building(k.clone());
                let level = Shared::of(
                    states
                        .iter()
                        .map(|s| s.start.buildings.get(k).copied().unwrap_or(0)),
                )
                .expect("a state");
                let changed: Vec<&CardState> =
                    states.iter().filter(|s| s.changes.changes(&f)).collect();
                let m = match (changed.first(), states.len()) {
                    (None, _) => Mark::Game,
                    (Some(s), 1) => {
                        Mark::Changed(s.game.buildings.get(k).copied().unwrap_or(0).to_string())
                    }
                    (Some(_), n) => {
                        Mark::Changed(format!("changed in {} of {n} states", changed.len()))
                    }
                };
                let shown = match &level {
                    Shared::Same(n) => n.to_string(),
                    Shared::Mixed => "–".into(),
                };
                let name = readable(k);
                if setup_row(ui, &name, &m, |ui| {
                    if let Some(d) = stepper(ui, &name, &shown) {
                        cx.edits.push(CardEdit::BuildingBy(k.clone(), d));
                    }
                }) {
                    cx.edits.push(CardEdit::Reset(f));
                }
            }
            let missing: Vec<String> = all.into_iter().filter(|k| !keys.contains(k)).collect();
            if !missing.is_empty() {
                ui.add_space(2.0);
                let mut out = None;
                egui::ComboBox::from_id_salt(("setup-add-building", salt))
                    .selected_text(format!("{}  Add a building", icon::PLUS))
                    .width(190.0)
                    .show_ui(ui, |ui| {
                        for k in &missing {
                            if ui.selectable_label(false, readable(k)).clicked() {
                                out = Some(k.clone());
                            }
                        }
                    });
                if let Some(k) = out {
                    cx.edits.push(CardEdit::Building(k, 1));
                }
            }
        },
    );
}

// ---- several states ---------------------------------------------------------------

fn several_states(ui: &mut Ui, env: &mut dyn InspectorEnv, cx: &mut Cx<'_>) {
    let map = cx.map;
    let states = cx.states;
    let n = states.len();
    let names: Vec<&str> = states.iter().map(|s| s.name.as_str()).collect();
    let mut subline = names.iter().take(4).copied().collect::<Vec<_>>().join(", ");
    if n > 4 {
        subline.push_str(&format!(" and {} more", n - 4));
    }
    header(
        ui,
        env,
        Header {
            kind: "States",
            id: n.to_string(),
            name: format!("{n} states"),
            subline,
            glyph: icon::SQUARES_FOUR,
            strip: None,
            flag: None,
            editing: true,
        },
    );
    let pal = Palette::of(ui.visuals());
    egui::Frame::new()
        .inner_margin(Margin::symmetric(2, 0))
        .show(ui, |ui| {
            ui.label(
                RichText::new("Changes here apply to every selected state.")
                    .size(12.0)
                    .color(pal.weak),
            );
        });
    ui.add_space(4.0);
    let mark = |f: &Field| {
        let k = states.iter().filter(|s| s.changes.changes(f)).count();
        if k == 0 {
            Mark::Game
        } else {
            Mark::Changed(format!("changed in {k} of {n} states"))
        }
    };
    section(
        ui,
        Id::unique(("world-setup-states", "overview")),
        icon::INFO,
        "Shared",
        None,
        true,
        |ui| {
            let owner = Shared::of(states.iter().map(|s| s.start.owner.clone())).expect("states");
            if setup_row(ui, "Owner", &mark(&Field::Owner), |ui| {
                let current = owner.same().and_then(|o| o.as_deref());
                let shown = match &owner {
                    Shared::Same(o) => country_text(map, o.as_deref(), "No owner"),
                    Shared::Mixed => "Several".into(),
                };
                if let Some(c) = country_menu(ui, env, map, "owner", current, &shown, None) {
                    cx.edits.push(CardEdit::Owner(c));
                }
                if map_pick_button(ui, "the owner") {
                    cx.picks.push((PickKind::Country, None, PickFor::Owner));
                }
            }) {
                cx.edits.push(CardEdit::Reset(Field::Owner));
            }
            let controller = Shared::of(states.iter().map(|s| s.controller().map(str::to_owned)))
                .expect("states");
            if setup_row(ui, "Controller", &mark(&Field::Controller), |ui| {
                let current = controller.same().and_then(|o| o.as_deref());
                let shown = match &controller {
                    Shared::Same(o) => country_text(map, o.as_deref(), "The owner"),
                    Shared::Mixed => "Several".into(),
                };
                if let Some(c) = country_menu(
                    ui,
                    env,
                    map,
                    "controller",
                    current,
                    &shown,
                    Some("The owner"),
                ) {
                    cx.edits.push(CardEdit::Controller(c));
                }
            }) {
                cx.edits.push(CardEdit::Reset(Field::Controller));
            }
            for (field, label, what) in [
                (Field::Cores, "Cores", "core"),
                (Field::Claims, "Claims", "claim"),
            ] {
                let shared = if field == Field::Cores {
                    common(states, |s| &s.cores)
                } else {
                    common(states, |s| &s.claims)
                };
                if setup_row(ui, label, &mark(&field), |ui| {
                    match country_list(ui, env, map, &shared, what) {
                        Some(ChipAction::Remove(i)) => cx.edits.push(if field == Field::Cores {
                            CardEdit::RemoveCore(shared[i].clone())
                        } else {
                            CardEdit::RemoveClaim(shared[i].clone())
                        }),
                        Some(ChipAction::Add) => cx.picks.push((
                            PickKind::Country,
                            None,
                            if field == Field::Cores {
                                PickFor::Core
                            } else {
                                PickFor::Claim
                            },
                        )),
                        None => {}
                    }
                }) {
                    cx.edits.push(CardEdit::Reset(field.clone()));
                }
            }
            let cat = Shared::of(states.iter().map(|s| s.start.category.clone())).expect("states");
            if setup_row(ui, "Category", &mark(&Field::Category), |ui| {
                let shown = match &cat {
                    Shared::Same(c) => c.as_deref().map_or("none".into(), readable),
                    Shared::Mixed => "Several".into(),
                };
                if let Some(c) = combo(ui, "cat-several", &shown, &categories(map)) {
                    cx.edits.push(CardEdit::Category(c));
                }
            }) {
                cx.edits.push(CardEdit::Reset(Field::Category));
            }
            let manpower: i64 = states
                .iter()
                .map(|s| s.start.manpower.unwrap_or(0) as i64)
                .sum();
            setup_row(ui, "Manpower (total)", &Mark::Game, |ui| {
                value(ui, &thousands(manpower));
            });
        },
    );
    buildings_section(ui, cx, "several");
    let states = cx.states;
    section(
        ui,
        Id::unique(("world-setup-states", "states")),
        icon::SQUARES_FOUR,
        "States",
        Some(n),
        true,
        |ui| {
            wrap(ui, |ui| {
                for s in states {
                    if !s.changes.is_empty() {
                        let (r, _) = ui.allocate_exact_size(vec2(8.0, 20.0), Sense::hover());
                        changed_dot(ui, r.center(), &pal);
                    }
                    state_chip(ui, env, Some(map), s.id);
                }
            });
        },
    );
    let changed = states.iter().filter(|s| !s.changes.is_empty()).count();
    if changed > 0 {
        let text = if changed == 1 {
            "Reset 1 state to game".to_owned()
        } else {
            format!("Reset {changed} states to game")
        };
        if reset_all_button(ui, &text) {
            cx.edits.push(CardEdit::ResetState);
        }
    }
}

// ---- new states ---------------------------------------------------------------

/// A new state's name, edited in place; the new name when Enter is
/// pressed or the field is left.
fn name_row(ui: &mut Ui, ident: &str, name: &str) -> Option<String> {
    let id = Id::unique(("world-setup-state-name", ident));
    let mut text: String = ui
        .data(|d| d.get_temp::<String>(id))
        .unwrap_or_else(|| name.to_owned());
    let mut done = None;
    setup_row(ui, "Name", &Mark::Game, |ui| {
        let resp = ui.add(
            egui::TextEdit::singleline(&mut text)
                .desired_width(ui.available_width().min(200.0))
                .hint_text("The state's name"),
        );
        if resp.lost_focus() {
            let t = text.trim().to_owned();
            if !t.is_empty() && t != name {
                done = Some(t);
            }
            ui.data_mut(|d| d.remove::<String>(id));
        } else if resp.has_focus() {
            ui.data_mut(|d| d.insert_temp(id, text.clone()));
        }
    });
    done
}

/// "Merge into…": every other state (by name); the one picked.
fn merge_menu(ui: &mut Ui, map: &Map, world: &SetupWorld, id: StateId) -> Option<Target> {
    let l = layered(map, Some(world));
    let mut states: Vec<(StateId, String)> = l
        .states()
        .filter(|s| s.id != id)
        .map(|s| (s.id, s.name.clone()))
        .collect();
    states.sort_by(|a, b| {
        a.1.to_lowercase()
            .cmp(&b.1.to_lowercase())
            .then(a.0.cmp(&b.0))
    });
    // Neighbours first: the states its provinces touch.
    let near: BTreeSet<StateId> = l
        .state(id)
        .map(|s| {
            s.provinces
                .iter()
                .filter_map(|p| map.province(*p))
                .flat_map(|p| p.neighbours.iter().filter_map(|n| l.state_of(*n)))
                .filter(|n| *n != id)
                .collect()
        })
        .unwrap_or_default();
    states.sort_by_key(|(s, _)| !near.contains(s));
    let mut picked = None;
    ui.add_space(4.0);
    ui.menu_button(format!("{}  Merge into…", icon::ARROWS_MERGE), |ui| {
        ui.label(
            RichText::new("Its provinces go to the state picked; this state is removed.")
                .size(11.5),
        );
        egui::ScrollArea::vertical()
            .max_height(260.0)
            .show(ui, |ui| {
                for (s, name) in &states {
                    if ui.button(format!("{name}  ({s})")).clicked() {
                        picked = Some(match world.new_state_at(*s) {
                            Some(n) => Target::New(n.ident.clone()),
                            None => Target::Game(*s),
                        });
                        ui.close();
                    }
                }
            });
    });
    picked
}
