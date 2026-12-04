//! Read-only cards for map selections (Studio part 2): a state, a
//! province or a country from the loaded map (`march_studio_ui::shared`),
//! with "Used in": every place in the mod that names it, clickable.
//!
//! The cards show the states as the mod starts them (the project's
//! `setup State(n)` declarations over the game, `state_setup::current`);
//! in the Map tab's Setup mode the state card is editable
//! (`world_setup`, Studio part 4).

use super::style::Palette;
use super::widgets::{LABEL_WIDTH, banner, card, field_row, section};
use crate::env::InspectorEnv;
use crate::model::state_setup::{self, SetupWorld};
use crate::model::used_in::{Use, used_in};
use egui::{Color32, CornerRadius, Id, Margin, Response, RichText, Sense, Stroke, Ui, vec2};
use march_map::{Layered, Map, ProvinceId, ProvinceKind, StateId};
use march_studio_ui::Selection;
use march_studio_ui::icons as icon;
use std::sync::Arc;

/// `industrial_complex` → "Industrial complex".
pub fn readable(key: &str) -> String {
    let words = key.replace('_', " ");
    let mut c = words.chars();
    match c.next() {
        Some(f) => f.to_uppercase().chain(c).collect(),
        None => words,
    }
}

/// `1234567` → "1,234,567".
pub fn thousands(n: i64) -> String {
    let digits = n.unsigned_abs().to_string();
    let mut out = String::new();
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    if n < 0 { format!("-{out}") } else { out }
}

pub(crate) fn number(v: f64) -> String {
    if v.fract() == 0.0 {
        format!("{v:.0}")
    } else {
        format!("{v:.1}")
    }
}

/// The card for a map selection; `false` when `selection` is not one.
pub fn show(ui: &mut Ui, env: &mut dyn InspectorEnv, selection: &Selection) -> bool {
    if !matches!(
        selection,
        Selection::State(_) | Selection::States(_) | Selection::Province(_) | Selection::Country(_)
    ) {
        return false;
    }
    let map = march_studio_ui::shared::map(ui.ctx());
    let world = state_setup::current(ui.ctx());
    let editing = world.as_ref().filter(|w| w.editing);
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.add_space(4.0);
            match (selection, map.as_ref(), editing) {
                (Selection::State(id), Some(m), Some(w))
                    if m.state(*id).is_some() || w.new_state_at(*id).is_some() =>
                {
                    super::world_setup::card(ui, env, m, w, &[*id]);
                }
                (Selection::States(ids), Some(m), Some(w)) => {
                    super::world_setup::card(ui, env, m, w, ids);
                }
                (Selection::States(ids), m, _) => {
                    super::world_setup::states_list(ui, env, m, world.as_deref(), ids);
                }
                (Selection::State(id), m, _) => state_card(ui, env, m, world.as_deref(), *id),
                (Selection::Province(id), m, _) => {
                    province_card(ui, env, m, world.as_deref(), *id);
                }
                (Selection::Country(tag), m, _) => country_card(ui, env, m, world.as_deref(), tag),
                _ => {}
            }
        });
    true
}

/// The map's states as the mod starts them.
pub(crate) fn layered<'a>(map: &'a Map, world: Option<&'a SetupWorld>) -> Layered<'a> {
    Layered::new(map, world.map(|w| &*w.effective))
}

pub(crate) fn color_of(map: Option<&Arc<Map>>, tag: &str) -> Option<Color32> {
    map?.country(tag)
        .map(|c| Color32::from_rgb(c.color[0], c.color[1], c.color[2]))
}

pub(crate) fn country_name(map: Option<&Arc<Map>>, tag: &str) -> String {
    map.and_then(|m| m.country(tag))
        .map(|c| c.name.clone())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| tag.to_owned())
}

fn state_name(map: Option<&Arc<Map>>, id: StateId) -> Option<String> {
    map?.state(id).map(|s| s.name.clone())
}

// ---- header ---------------------------------------------------------------

pub(crate) struct Header<'a> {
    pub kind: &'a str,
    pub id: String,
    pub name: String,
    pub subline: String,
    pub glyph: &'a str,
    /// Colour strip down the left edge (the owner's map colour).
    pub strip: Option<Color32>,
    /// Flag sprite shown instead of the glyph.
    pub flag: Option<String>,
    /// Editable (the Map tab's Setup mode): a "Setup" chip instead of
    /// "Read-only".
    pub editing: bool,
}

pub(crate) fn header(ui: &mut Ui, env: &mut dyn InspectorEnv, h: Header<'_>) {
    let pal = Palette::of(ui.visuals());
    let resp = card(&pal, pal.surface)
        .inner_margin(Margin {
            left: if h.strip.is_some() { 14 } else { 10 },
            right: 10,
            top: 8,
            bottom: 8,
        })
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let flag = h.flag.as_deref().and_then(|f| env.sprite(ui.ctx(), f));
                match flag {
                    Some(tex) => {
                        let size = vec2(41.0, 26.0);
                        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
                        egui::Image::new(&tex)
                            .corner_radius(CornerRadius::same(2))
                            .paint_at(ui, rect);
                        ui.painter().rect_stroke(
                            rect,
                            CornerRadius::same(2),
                            Stroke::new(1.0, pal.border),
                            egui::StrokeKind::Outside,
                        );
                    }
                    None => {
                        ui.label(RichText::new(h.glyph).size(26.0).color(pal.accent));
                    }
                }
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new(format!("{}  {}", h.kind.to_uppercase(), h.id))
                            .size(10.5)
                            .color(pal.accent_text)
                            .strong()
                            .extra_letter_spacing(1.0),
                    );
                    ui.label(
                        RichText::new(&h.name)
                            .text_style(egui::TextStyle::Heading)
                            .color(pal.text),
                    );
                    if !h.subline.is_empty() {
                        ui.label(RichText::new(&h.subline).size(11.5).color(pal.weak));
                    }
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                    if h.editing {
                        editing_chip(ui, &pal);
                    } else {
                        read_only_chip(ui, &pal);
                    }
                });
            });
        });
    if let Some(c) = h.strip {
        let r = resp.response.rect;
        let strip = egui::Rect::from_min_max(
            r.left_top() + vec2(1.0, 1.0),
            egui::pos2(r.left() + 6.0, r.bottom() - 1.0),
        );
        let nw = pal.radius.nw;
        ui.painter().rect_filled(
            strip,
            CornerRadius {
                nw,
                sw: nw,
                ne: 0,
                se: 0,
            },
            c,
        );
    }
    ui.add_space(6.0);
}

fn read_only_chip(ui: &mut Ui, pal: &Palette) {
    egui::Frame::new()
        .fill(pal.field)
        .stroke(Stroke::new(1.0, pal.border))
        .corner_radius(CornerRadius::same(pal.radius.nw.max(3) * 2))
        .inner_margin(Margin::symmetric(7, 2))
        .show(ui, |ui| {
            ui.label(
                RichText::new(format!("{}  Read-only", icon::LOCK_SIMPLE))
                    .size(11.5)
                    .color(pal.weak),
            )
        })
        .response
        .on_hover_text(
            "The game's start with the mod's state setups. Turn on Setup in the Map tab to \
             edit a state.",
        );
}

fn editing_chip(ui: &mut Ui, pal: &Palette) {
    egui::Frame::new()
        .fill(pal.accent.gamma_multiply(0.16))
        .stroke(Stroke::new(1.0, pal.accent))
        .corner_radius(CornerRadius::same(pal.radius.nw.max(3) * 2))
        .inner_margin(Margin::symmetric(7, 2))
        .show(ui, |ui| {
            ui.label(
                RichText::new(format!("{}  Setup", icon::PENCIL_SIMPLE))
                    .size(11.5)
                    .color(pal.accent_text),
            )
        })
        .response
        .on_hover_text(
            "The Map tab's Setup mode is on: changes are written as `setup State(n)` \
             declarations in the mod.",
        );
}

// ---- clickable chips --------------------------------------------------------

/// A rounded, clickable chip with an optional colour swatch.
pub(crate) fn link_chip(
    ui: &mut Ui,
    swatch: Option<Color32>,
    text: &str,
    detail: &str,
    tip: &str,
) -> Response {
    // Measured before it is placed, so wrapped rows never overflow.
    let pal = Palette::of(ui.visuals());
    let main =
        ui.painter()
            .layout_no_wrap(text.to_owned(), egui::FontId::proportional(12.5), pal.text);
    let weak = (!detail.is_empty()).then(|| {
        ui.painter().layout_no_wrap(
            detail.to_owned(),
            egui::FontId::proportional(11.5),
            pal.weak,
        )
    });
    let (pad_x, gap, sw) = (7.0, 5.0, 10.0);
    let mut width = pad_x * 2.0 + main.size().x;
    if swatch.is_some() {
        width += sw + gap;
    }
    if let Some(w) = &weak {
        width += gap + w.size().x;
    }
    let height = main.size().y.max(14.0) + 6.0;
    let (rect, resp) = ui.allocate_exact_size(vec2(width, height), Sense::click());
    let enabled = ui.is_enabled();
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, tip));
    if ui.is_rect_visible(rect) {
        let hovered = resp.hovered();
        let p = ui.painter();
        let radius = CornerRadius::same(pal.radius.nw.max(3) * 2);
        p.rect_filled(rect, radius, if hovered { pal.hover() } else { pal.field });
        p.rect_stroke(
            rect,
            radius,
            Stroke::new(1.0, if hovered { pal.accent } else { pal.border }),
            egui::StrokeKind::Inside,
        );
        let mut x = rect.left() + pad_x;
        let cy = rect.center().y;
        if let Some(c) = swatch {
            let r = egui::Rect::from_center_size(egui::pos2(x + sw / 2.0, cy), vec2(sw, sw));
            p.rect_filled(r, CornerRadius::same(2), c);
            p.rect_stroke(
                r,
                CornerRadius::same(2),
                Stroke::new(1.0, pal.border),
                egui::StrokeKind::Inside,
            );
            x += sw + gap;
        }
        let main_w = main.size().x;
        p.galley(egui::pos2(x, cy - main.size().y / 2.0), main, pal.text);
        x += main_w + gap;
        if let Some(w) = weak {
            p.galley(egui::pos2(x, cy - w.size().y / 2.0), w, pal.weak);
        }
    }
    resp.on_hover_text(tip)
        .on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub(crate) fn country_chip(
    ui: &mut Ui,
    env: &mut dyn InspectorEnv,
    map: Option<&Arc<Map>>,
    tag: &str,
) {
    let name = country_name(map, tag);
    let detail = if name == tag { "" } else { tag };
    if link_chip(
        ui,
        color_of(map, tag),
        &name,
        detail,
        &format!("Select {name} ({tag})"),
    )
    .clicked()
    {
        env.select_any(Selection::Country(tag.to_owned()));
    }
}

pub(crate) fn state_chip(
    ui: &mut Ui,
    env: &mut dyn InspectorEnv,
    map: Option<&Arc<Map>>,
    id: StateId,
) {
    let name = state_name(map, id).unwrap_or_else(|| format!("State {id}"));
    if link_chip(
        ui,
        None,
        &name,
        &id.to_string(),
        &format!("Select state {id} ({name})"),
    )
    .clicked()
    {
        env.select_any(Selection::State(id));
    }
}

pub(crate) fn province_chip(
    ui: &mut Ui,
    env: &mut dyn InspectorEnv,
    id: ProvinceId,
    vp: Option<f64>,
) {
    let detail = vp.map(|v| format!("{} {}", icon::STAR, number(v)));
    // A victory point's name (`Ghent`) when the game has one.
    let label = env.province_name(id).unwrap_or_else(|| id.to_string());
    if link_chip(
        ui,
        None,
        &label,
        detail.as_deref().unwrap_or(""),
        &format!("Select province {id}"),
    )
    .clicked()
    {
        env.select_any(Selection::Province(id));
    }
}

pub(crate) fn wrap(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
        add(ui);
    });
}

pub(crate) fn value(ui: &mut Ui, text: &str) {
    let pal = Palette::of(ui.visuals());
    ui.label(RichText::new(text).size(13.0).color(pal.text));
}

pub(crate) fn none(ui: &mut Ui, text: &str) {
    let pal = Palette::of(ui.visuals());
    ui.label(RichText::new(text).size(12.5).italics().color(pal.weak));
}

fn amounts(ui: &mut Ui, rows: &[(String, String)]) {
    let pal = Palette::of(ui.visuals());
    for (k, v) in rows {
        ui.horizontal(|ui| {
            ui.allocate_ui_with_layout(
                vec2(LABEL_WIDTH, 22.0),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    ui.set_min_size(vec2(LABEL_WIDTH, 22.0));
                    ui.label(RichText::new(k).size(13.0).color(pal.text));
                },
            );
            ui.label(RichText::new(v).size(13.0).color(pal.text).monospace());
        });
    }
}

pub(crate) fn no_map_banner(ui: &mut Ui) {
    let pal = Palette::of(ui.visuals());
    banner(
        ui,
        icon::INFO,
        "The map is not loaded (no game install, or still loading), so only where this is \
         used in the mod can be shown.",
        pal.warn,
    );
    ui.add_space(6.0);
}

// ---- the cards ------------------------------------------------------------------

fn state_card(
    ui: &mut Ui,
    env: &mut dyn InspectorEnv,
    map: Option<&Arc<Map>>,
    world: Option<&SetupWorld>,
    id: StateId,
) {
    let state = map.and_then(|m| layered(m, world).state(id)).cloned();
    let Some(s) = state else {
        header(
            ui,
            env,
            Header {
                kind: "State",
                id: id.to_string(),
                name: format!("State {id}"),
                subline: String::new(),
                glyph: icon::SQUARES_FOUR,
                strip: None,
                flag: None,
                editing: false,
            },
        );
        if map.is_none() {
            no_map_banner(ui);
        } else {
            let pal = Palette::of(ui.visuals());
            banner(
                ui,
                icon::WARNING,
                &format!("The game has no state {id}."),
                pal.error,
            );
        }
        used_in_section(ui, env, "State", &id.to_string());
        return;
    };
    let map = map.expect("state found in the map");
    let owner = s.owner.clone();
    let subline = match &owner {
        Some(o) => format!("Owned by {}", country_name(Some(map), o)),
        None => "No owner".into(),
    };
    let flag = owner.as_deref().and_then(|o| env.flag_sprite(o));
    header(
        ui,
        env,
        Header {
            kind: "State",
            id: id.to_string(),
            name: s.name.clone(),
            subline,
            glyph: icon::SQUARES_FOUR,
            strip: owner.as_deref().and_then(|o| color_of(Some(map), o)),
            flag,
            editing: false,
        },
    );
    section(
        ui,
        Id::unique(("world-state", "overview")),
        icon::INFO,
        "Overview",
        None,
        true,
        |ui| {
            field_row(ui, "Owner", None, |ui| match &owner {
                Some(o) => country_chip(ui, env, Some(map), o),
                None => none(ui, "none"),
            });
            let controller = s.controller.clone().or_else(|| owner.clone());
            field_row(ui, "Controller", None, |ui| match &controller {
                Some(c) if Some(c) != owner.as_ref() => country_chip(ui, env, Some(map), c),
                Some(_) => none(ui, "the owner"),
                None => none(ui, "none"),
            });
            field_row(ui, "Cores", None, |ui| {
                if s.cores.is_empty() {
                    none(ui, "none");
                }
                wrap(ui, |ui| {
                    for c in &s.cores {
                        country_chip(ui, env, Some(map), c);
                    }
                });
            });
            if !s.claims.is_empty() {
                field_row(ui, "Claims", None, |ui| {
                    wrap(ui, |ui| {
                        for c in &s.claims {
                            country_chip(ui, env, Some(map), c);
                        }
                    });
                });
            }
            field_row(ui, "Category", None, |ui| match &s.category {
                Some(c) => value(ui, &readable(c)),
                None => none(ui, "none"),
            });
            field_row(ui, "Manpower", None, |ui| value(ui, &thousands(s.manpower)));
            let region = s
                .provinces
                .iter()
                .find_map(|p| map.region_of(*p))
                .map(|r| r.name.clone())
                .filter(|n| !n.is_empty());
            field_row(ui, "Strategic region", None, |ui| match &region {
                Some(r) => value(ui, r),
                None => none(ui, "none"),
            });
            if s.impassable {
                field_row(ui, "Impassable", None, |ui| value(ui, "yes"));
            }
        },
    );
    let buildings: Vec<(String, String)> = s
        .buildings
        .iter()
        .map(|(k, v)| (readable(k), v.to_string()))
        .collect();
    section(
        ui,
        Id::unique(("world-state", "buildings")),
        icon::FACTORY,
        "Buildings",
        Some(buildings.len()),
        true,
        |ui| {
            if buildings.is_empty() {
                none(ui, "No buildings.");
            }
            amounts(ui, &buildings);
        },
    );
    if !s.resources.is_empty() {
        let resources: Vec<(String, String)> = s
            .resources
            .iter()
            .map(|(k, v)| (readable(k), number(*v)))
            .collect();
        section(
            ui,
            Id::unique(("world-state", "resources")),
            icon::DROP,
            "Resources",
            Some(resources.len()),
            true,
            |ui| amounts(ui, &resources),
        );
    }
    section(
        ui,
        Id::unique(("world-state", "provinces")),
        icon::HEXAGON,
        "Provinces",
        Some(s.provinces.len()),
        true,
        |ui| {
            wrap(ui, |ui| {
                for p in &s.provinces {
                    let vp = s
                        .victory_points
                        .iter()
                        .find(|(q, _)| q == p)
                        .map(|(_, v)| *v);
                    province_chip(ui, env, *p, vp);
                }
            });
        },
    );
    used_in_section(ui, env, "State", &id.to_string());
}

/// The terrains of the map's land provinces, sorted, once each: what the
/// province card's terrain dropdown offers. Made once per map (kept in
/// `ctx`'s memory), not every frame.
pub fn land_terrains(ctx: &egui::Context, map: &Arc<Map>) -> Arc<Vec<String>> {
    type Cached = (std::sync::Weak<Map>, Arc<Vec<String>>);
    let id = Id::unique("march-inspector-land-terrains");
    if let Some((of, list)) = ctx.data(|d| d.get_temp::<Cached>(id))
        && of.upgrade().is_some_and(|m| Arc::ptr_eq(&m, map))
    {
        return list;
    }
    let list: Arc<Vec<String>> = Arc::new(
        map.provinces()
            .iter()
            .filter(|q| !q.kind().is_water())
            .map(|q| q.def.terrain.clone())
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect(),
    );
    ctx.data_mut(|d| d.insert_temp::<Cached>(id, (Arc::downgrade(map), list.clone())));
    list
}

fn province_card(
    ui: &mut Ui,
    env: &mut dyn InspectorEnv,
    map: Option<&Arc<Map>>,
    world: Option<&SetupWorld>,
    id: ProvinceId,
) {
    let Some((map, p)) = map.and_then(|m| Some((m, m.province(id)?.clone()))) else {
        header(
            ui,
            env,
            Header {
                kind: "Province",
                id: id.to_string(),
                name: format!("Province {id}"),
                subline: String::new(),
                glyph: icon::HEXAGON,
                strip: None,
                flag: None,
                editing: false,
            },
        );
        if map.is_none() {
            no_map_banner(ui);
        }
        used_in_section(ui, env, "Province", &id.to_string());
        return;
    };
    let kind = match p.kind() {
        ProvinceKind::Land => "Land",
        ProvinceKind::Sea => "Sea",
        ProvinceKind::Lake => "Lake",
    };
    let l = layered(map, world);
    let state = l.state_of(id).and_then(|s| l.state(s)).cloned();
    let owner = state.as_ref().and_then(|s| s.owner.clone());
    let terrain_id = l.terrain(id).unwrap_or(&p.def.terrain).to_owned();
    let terrain = readable(&terrain_id);
    let editing = world.filter(|w| w.editing);
    let mut subline = format!("{kind} province · {terrain}");
    if p.coastal && !p.kind().is_water() {
        subline.push_str(" · coastal");
    }
    let name = match (env.province_name(id), &state) {
        (Some(vp), Some(s)) => format!("{vp} · {}", s.name),
        (Some(vp), None) => vp,
        (None, Some(s)) => format!("{} · {id}", s.name),
        (None, None) => format!("{kind} province {id}"),
    };
    header(
        ui,
        env,
        Header {
            kind: "Province",
            id: id.to_string(),
            name,
            subline,
            glyph: if p.kind().is_water() {
                icon::WAVES
            } else {
                icon::HEXAGON
            },
            strip: owner.as_deref().and_then(|o| color_of(Some(map), o)),
            flag: None,
            editing: false,
        },
    );
    section(
        ui,
        Id::unique(("world-province", "overview")),
        icon::INFO,
        "Overview",
        None,
        true,
        |ui| {
            field_row(ui, "State", None, |ui| match &state {
                Some(s) => state_chip(ui, env, Some(map), s.id),
                None => none(ui, "none"),
            });
            field_row(ui, "Owner", None, |ui| match &owner {
                Some(o) => country_chip(ui, env, Some(map), o),
                None => none(ui, "none"),
            });
            match editing {
                // Setup and States mode: the terrain can be changed.
                Some(w) if !p.kind().is_water() => {
                    let changed = w.setups.terrain(id).is_some();
                    field_row(ui, "Terrain", None, |ui| {
                        let mut kinds = land_terrains(ui.ctx(), map);
                        if !kinds.contains(&terrain_id) {
                            Arc::make_mut(&mut kinds).push(terrain_id.clone());
                        }
                        let mut picked = None;
                        egui::ComboBox::from_id_salt(("world-province-terrain", id))
                            .selected_text(&terrain)
                            .show_ui(ui, |ui| {
                                for k in kinds.iter() {
                                    if ui.selectable_label(*k == terrain_id, readable(k)).clicked()
                                    {
                                        picked = Some(k.clone());
                                    }
                                }
                            });
                        if changed
                            && ui
                                .small_button(march_studio_ui::icons::ARROW_COUNTER_CLOCKWISE)
                                .on_hover_text(format!(
                                    "Back to the game's terrain ({})",
                                    readable(&p.def.terrain)
                                ))
                                .clicked()
                        {
                            picked = Some(p.def.terrain.clone());
                        }
                        if let Some(t) = picked.filter(|t| *t != terrain_id) {
                            let write = crate::model::state_ops::set_terrain(w, map, id, Some(&t));
                            super::world_setup::commit_write(env, map, w, &write);
                        }
                    });
                }
                _ => field_row(ui, "Terrain", None, |ui| value(ui, &terrain)),
            }
            field_row(ui, "Coastal", None, |ui| {
                value(ui, if p.coastal { "yes" } else { "no" })
            });
            let continent = (p.def.continent as usize)
                .checked_sub(1)
                .and_then(|c| map.continents().get(c))
                .map(|c| readable(c));
            field_row(ui, "Continent", None, |ui| match &continent {
                Some(c) => value(ui, c),
                None => none(ui, "none"),
            });
            let region = map
                .region_of(id)
                .map(|r| r.name.clone())
                .filter(|n| !n.is_empty());
            field_row(ui, "Strategic region", None, |ui| match &region {
                Some(r) => value(ui, r),
                None => none(ui, "none"),
            });
            if let Some((_, vp)) = state
                .as_ref()
                .and_then(|s| s.victory_points.iter().find(|(q, _)| *q == id))
            {
                field_row(ui, "Victory points", None, |ui| value(ui, &number(*vp)));
            }
        },
    );
    if let Some(b) = state
        .as_ref()
        .and_then(|s| s.province_buildings.get(&id))
        .filter(|b| !b.is_empty())
    {
        let rows: Vec<(String, String)> = b
            .iter()
            .map(|(k, v)| (readable(k), v.to_string()))
            .collect();
        section(
            ui,
            Id::unique(("world-province", "buildings")),
            icon::FACTORY,
            "Buildings here",
            Some(rows.len()),
            true,
            |ui| amounts(ui, &rows),
        );
    }
    used_in_section(ui, env, "Province", &id.to_string());
}

fn country_card(
    ui: &mut Ui,
    env: &mut dyn InspectorEnv,
    map: Option<&Arc<Map>>,
    world: Option<&SetupWorld>,
    tag: &str,
) {
    let name = country_name(map, tag);
    let mut states: Vec<StateId> = map
        .map(|m| layered(m, world).country_states(tag))
        .unwrap_or_default();
    states.sort_unstable();
    let known = map.is_some_and(|m| m.country(tag).is_some());
    let subline = if known {
        format!(
            "{} state{}",
            states.len(),
            if states.len() == 1 { "" } else { "s" }
        )
    } else {
        String::new()
    };
    let flag = env.flag_sprite(tag);
    header(
        ui,
        env,
        Header {
            kind: "Country",
            id: tag.to_owned(),
            name: name.clone(),
            subline,
            glyph: icon::FLAG,
            strip: color_of(map, tag),
            flag,
            editing: false,
        },
    );
    let Some(map) = map.filter(|_| known) else {
        if map.is_none() {
            no_map_banner(ui);
        } else {
            let pal = Palette::of(ui.visuals());
            banner(
                ui,
                icon::WARNING,
                &format!("The game has no country {tag}."),
                pal.error,
            );
        }
        used_in_section(ui, env, "Country", tag);
        return;
    };
    let country = map.country(tag).expect("known").clone();
    if env.edits_setups() {
        let pal = Palette::of(ui.visuals());
        ui.add_space(4.0);
        let r = ui
            .add_sized(
                vec2(ui.available_width(), 26.0),
                egui::Button::new(
                    RichText::new(format!("{}  Edit starting position", icon::FLAG_BANNER))
                        .size(12.5)
                        .color(pal.accent),
                )
                .stroke(Stroke::new(1.0, pal.accent))
                .fill(Color32::TRANSPARENT),
            )
            .on_hover_text(format!(
                "Open {name}'s starting position: politics, spirits, research, diplomacy, army"
            ));
        if r.clicked() {
            march_studio_ui::shared::request_edit_setup(ui.ctx(), tag);
        }
        ui.add_space(4.0);
    }
    section(
        ui,
        Id::unique(("world-country", "overview")),
        icon::INFO,
        "Overview",
        None,
        true,
        |ui| {
            field_row(ui, "Tag", None, |ui| {
                ui.label(RichText::new(tag).monospace().size(13.0));
            });
            field_row(ui, "Name", None, |ui| value(ui, &name));
            field_row(ui, "Colour", None, |ui| {
                let [r, g, b] = country.color;
                let pal = Palette::of(ui.visuals());
                let (rect, _) = ui.allocate_exact_size(vec2(28.0, 14.0), Sense::hover());
                ui.painter()
                    .rect_filled(rect, CornerRadius::same(3), Color32::from_rgb(r, g, b));
                ui.painter().rect_stroke(
                    rect,
                    CornerRadius::same(3),
                    Stroke::new(1.0, pal.border),
                    egui::StrokeKind::Inside,
                );
                ui.label(
                    RichText::new(format!("#{r:02x}{g:02x}{b:02x}"))
                        .monospace()
                        .size(12.0)
                        .color(pal.weak),
                );
            });
            let capital = country.capital.filter(|c| map.state(*c).is_some());
            field_row(ui, "Capital", None, |ui| match capital {
                Some(c) => state_chip(ui, env, Some(map), c),
                None => none(ui, "unknown"),
            });
            let manpower: i64 = states
                .iter()
                .filter_map(|s| layered(map, world).state(*s))
                .map(|s| s.manpower)
                .sum();
            field_row(ui, "Manpower", None, |ui| value(ui, &thousands(manpower)));
        },
    );
    section(
        ui,
        Id::unique(("world-country", "states")),
        icon::SQUARES_FOUR,
        "States",
        Some(states.len()),
        true,
        |ui| {
            if states.is_empty() {
                none(ui, "Owns no states at the start.");
            }
            wrap(ui, |ui| {
                for s in &states {
                    state_chip(ui, env, Some(map), *s);
                }
            });
        },
    );
    used_in_section(ui, env, "Country", tag);
}

// ---- Used in ------------------------------------------------------------------

pub(crate) fn used_in_section(ui: &mut Ui, env: &mut dyn InspectorEnv, kind: &str, id: &str) {
    let uses: Option<Vec<Use>> = env.check_output().map(|out| {
        let own = |p: &std::path::Path| env.text(p).is_some();
        let source = |p: &std::path::Path| env.text(p);
        used_in(&out, kind, id, &own, &source)
    });
    section(
        ui,
        Id::unique(("world-used-in", kind, id)),
        icon::LINK,
        "Used in",
        uses.as_ref().map(Vec::len),
        true,
        |ui| match &uses {
            None => none(ui, "Waiting for the check…"),
            Some(u) if u.is_empty() => none(ui, "Not used in this mod yet."),
            Some(u) => {
                for (i, x) in u.iter().enumerate() {
                    if use_row(ui, i, x).clicked() {
                        march_studio_ui::shared::request_go_to(ui.ctx(), &x.file, x.offset);
                    }
                }
            }
        },
    );
}

fn use_row(ui: &mut Ui, i: usize, u: &Use) -> Response {
    let pal = Palette::of(ui.visuals());
    let id = ui.scope_id().with(("use", i));
    let hovered = ui.ctx().read_response(id).is_some_and(|r| r.hovered());
    let resp = egui::Frame::new()
        .fill(if hovered { pal.hover() } else { pal.surface })
        .stroke(Stroke::new(
            1.0,
            if hovered { pal.accent } else { pal.border },
        ))
        .corner_radius(pal.radius)
        .inner_margin(Margin::symmetric(8, 5))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(icon::ARROW_SQUARE_OUT)
                        .size(13.0)
                        .color(if hovered { pal.accent } else { pal.weak }),
                );
                ui.label(RichText::new(&u.label).size(13.0).color(pal.text).strong());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let file = u.file.to_string_lossy().replace('\\', "/");
                    let at = if u.line > 0 {
                        format!("{file}:{}", u.line)
                    } else {
                        file
                    };
                    ui.add(
                        egui::Label::new(RichText::new(at).size(11.0).color(pal.weak)).truncate(),
                    );
                });
            });
            if !u.snippet.is_empty() {
                ui.add(
                    egui::Label::new(
                        RichText::new(&u.snippet)
                            .monospace()
                            .size(11.5)
                            .color(pal.code_comment),
                    )
                    .truncate(),
                );
            }
        })
        .response;
    ui.add_space(3.0);
    let resp = ui.interact(resp.rect, id, Sense::click());
    let label = format!("Show {} at line {}", u.label, u.line);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
    resp.on_hover_text("Show in the code")
        .on_hover_cursor(egui::CursorIcon::PointingHand)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats() {
        assert_eq!(readable("industrial_complex"), "Industrial complex");
        assert_eq!(thousands(1234567), "1,234,567");
        assert_eq!(thousands(999), "999");
        assert_eq!(thousands(-1000), "-1,000");
        assert_eq!(number(3.0), "3");
        assert_eq!(number(2.5), "2.5");
    }
}
