//! The division template designer, drawn like the game's: a column of 5
//! support company slots and 5 × 5 regiment slots (columns are regiments,
//! rows battalions), each with the game's battalion icon (a generic glyph
//! without a game), and a searchable sub-unit picker grouped like the
//! game's (infantry, mobile, armour, combat support, support).

use crate::host::ArmyHost;
use crate::ops::{Slot, fits};
use crate::syntax::{MAX_COLUMNS, MAX_ROWS, MAX_SUPPORT};
use egui::{
    Align2, Color32, CornerRadius, FontId, Id, Key, Order, Rect, RichText, Sense, Stroke,
    StrokeKind, Ui, pos2, vec2,
};
use march_gamepack::army::{ArmyCatalog, SubUnitDef};
use march_gamepack::start::TemplateStart;
use march_studio_ui::{Theme, icons, widgets};

/// Size of one slot.
pub const SLOT: egui::Vec2 = vec2(58.0, 36.0);
const GAP: f32 = 4.0;

/// The game's groups as the picker lists them, in order.
const GROUPS: &[(&str, &str)] = &[
    ("infantry", "Infantry"),
    ("mobile", "Mobile"),
    ("armor", "Armour"),
    ("combat_support", "Combat support"),
    ("mobile_combat_support", "Mobile combat support"),
    ("armor_combat_support", "Armoured support"),
    ("support", "Support companies"),
];

/// The caption of a group.
pub fn group_label(group: &str) -> String {
    GROUPS
        .iter()
        .find(|(g, _)| *g == group)
        .map(|(_, l)| (*l).to_owned())
        .unwrap_or_else(|| {
            let mut s = group.replace('_', " ");
            if let Some(f) = s.get_mut(0..1) {
                f.make_ascii_uppercase();
            }
            s
        })
}

fn group_rank(group: &str) -> usize {
    GROUPS
        .iter()
        .position(|(g, _)| *g == group)
        .unwrap_or(GROUPS.len())
}

/// Hue (degrees) of a group's slot tint; `None` for a group without one
/// (or a sub-unit the game data doesn't know): a neutral grey.
fn group_hue(group: &str, support: bool) -> Option<f32> {
    if support {
        return Some(210.0);
    }
    match group {
        "infantry" => Some(95.0),
        "mobile" => Some(165.0),
        "armor" => Some(45.0),
        g if g.ends_with("combat_support") => Some(25.0),
        _ => None,
    }
}

fn hsv(h: f32, s: f32, v: f32) -> Color32 {
    egui::ecolor::Hsva::new(h / 360.0, s, v, 1.0).into()
}

/// Fill and border of a filled slot in the theme.
fn tint(theme: &Theme, group: &str, support: bool) -> (Color32, Color32) {
    let (hue, sat) = group_hue(group, support).map_or((0.0, 0.0), |h| (h, 1.0));
    let dark = march_studio_ui::luminance(theme.palette.bg_surface) < 0.4;
    if dark {
        (hsv(hue, 0.38 * sat, 0.30), hsv(hue, 0.42 * sat, 0.62))
    } else {
        (hsv(hue, 0.22 * sat, 0.90), hsv(hue, 0.45 * sat, 0.62))
    }
}

/// Label printed on a slot without an icon (`INF`).
pub fn short(unit: Option<&SubUnitDef>, id: &str) -> String {
    unit.and_then(|u| u.abbreviation.clone())
        .unwrap_or_else(|| {
            id.split('_')
                .filter(|w| !w.is_empty())
                .map(|w| w.chars().next().unwrap_or('?').to_ascii_uppercase())
                .take(3)
                .collect::<String>()
        })
}

/// What a person reads for a sub-unit.
pub fn display(catalog: Option<&ArmyCatalog>, id: &str) -> String {
    catalog
        .and_then(|c| c.sub_unit(id))
        .map_or_else(|| id.replace('_', " "), |u| u.name.clone())
}

/// The designer's state: which slot's picker is open.
pub struct TemplateDesigner {
    pub picking: Option<Slot>,
    query: String,
    focus: bool,
    opened: u64,
    typed: String,
    /// The open picker's slot on screen.
    anchor: Rect,
}

impl Default for TemplateDesigner {
    fn default() -> Self {
        TemplateDesigner {
            picking: None,
            query: String::new(),
            focus: false,
            opened: 0,
            typed: String::new(),
            anchor: Rect::NOTHING,
        }
    }
}

/// What the user chose for a slot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlotPick {
    pub slot: Slot,
    /// `None`: removed.
    pub unit: Option<String>,
}

enum SlotKind<'a> {
    Filled(&'a str),
    Add,
    Empty,
}

impl TemplateDesigner {
    /// Draws the designer for `t`. Returns the user's pick this frame.
    pub fn ui(
        &mut self,
        ui: &mut Ui,
        host: &mut dyn ArmyHost,
        t: &TemplateStart,
        catalog: Option<&ArmyCatalog>,
        editable: bool,
    ) -> Option<SlotPick> {
        ui.vertical(|ui| {
            ui.set_max_width((MAX_COLUMNS + 1) as f32 * (SLOT.x + GAP) + 10.0);
            self.grid(ui, host, t, catalog, editable)
        })
        .inner
    }

    fn grid(
        &mut self,
        ui: &mut Ui,
        host: &mut dyn ArmyHost,
        t: &TemplateStart,
        catalog: Option<&ArmyCatalog>,
        editable: bool,
    ) -> Option<SlotPick> {
        let theme = Theme::current(ui.ctx());
        let editable = editable && fits(t);
        if !fits(t) {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(icons::WARNING)
                        .color(theme.palette.error)
                        .size(14.0),
                );
                ui.label(
                    RichText::new(format!(
                        "Too big for the game: at most {MAX_COLUMNS} × {MAX_ROWS} regiments and \
                         {MAX_SUPPORT} support companies. Fix it in the code; the designer \
                         is read-only until then."
                    ))
                    .color(theme.palette.error),
                );
            });
            ui.add_space(6.0);
        }
        let mut clicked: Option<(Slot, Rect)> = None;
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing = vec2(GAP, GAP);
            // Support column.
            ui.vertical(|ui| {
                caption(ui, "SUPPORT");
                for i in 0..MAX_SUPPORT {
                    let kind = match t.support.get(i) {
                        Some(u) => SlotKind::Filled(u),
                        None if i == t.support.len() && editable => SlotKind::Add,
                        None => SlotKind::Empty,
                    };
                    let name = match &kind {
                        SlotKind::Filled(u) => {
                            format!("{}, support company {}", display(catalog, u), i + 1)
                        }
                        SlotKind::Add => "Add a support company".to_owned(),
                        SlotKind::Empty => format!("Empty support slot {}", i + 1),
                    };
                    let slot = Slot::Support(i);
                    let open = self.picking == Some(slot);
                    let r = self.slot(ui, host, &theme, catalog, kind, true, &name, editable, open);
                    if let Some(rect) = r {
                        clicked = Some((slot, rect));
                    }
                }
            });
            ui.add_space(10.0);
            ui.vertical(|ui| {
                caption(ui, "REGIMENTS");
                for row in 0..MAX_ROWS {
                    ui.horizontal(|ui| {
                        for col in 0..MAX_COLUMNS {
                            let column = t.regiments.get(col);
                            let kind = match column.and_then(|c| c.get(row)) {
                                Some(u) => SlotKind::Filled(u),
                                None if editable
                                    && ((column.is_some_and(|c| c.len() == row))
                                        || (col == t.regiments.len() && row == 0)) =>
                                {
                                    SlotKind::Add
                                }
                                None => SlotKind::Empty,
                            };
                            let name = match &kind {
                                SlotKind::Filled(u) => format!(
                                    "{}, regiment {} battalion {}",
                                    display(catalog, u),
                                    col + 1,
                                    row + 1
                                ),
                                SlotKind::Add if column.is_none() => "Add a regiment".to_owned(),
                                SlotKind::Add => format!("Add a battalion to regiment {}", col + 1),
                                SlotKind::Empty => {
                                    format!(
                                        "Empty slot, regiment {} battalion {}",
                                        col + 1,
                                        row + 1
                                    )
                                }
                            };
                            let slot = Slot::Regiment { col, row };
                            let open = self.picking == Some(slot);
                            if let Some(rect) = self.slot(
                                ui, host, &theme, catalog, kind, false, &name, editable, open,
                            ) {
                                clicked = Some((slot, rect));
                            }
                        }
                    });
                }
            });
        });
        if let Some((slot, rect)) = clicked {
            self.anchor = rect;
            if self.picking == Some(slot) {
                self.picking = None;
            } else {
                self.picking = Some(slot);
                self.query.clear();
                self.typed.clear();
                self.focus = true;
                self.opened = ui.ctx().cumulative_frame_nr();
            }
        }
        if !editable {
            self.picking = None;
        }
        let slot = self.picking?;
        let anchor = self.anchor;
        let current = match slot {
            Slot::Support(i) => t.support.get(i).cloned(),
            Slot::Regiment { col, row } => t.regiments.get(col).and_then(|c| c.get(row)).cloned(),
        };
        let used: Vec<String> = t
            .regiments
            .iter()
            .flatten()
            .chain(&t.support)
            .cloned()
            .collect();
        self.picker(ui, host, &theme, catalog, slot, anchor, current, &used)
    }

    /// One slot; `Some(rect)` when clicked.
    #[allow(clippy::too_many_arguments)]
    fn slot(
        &self,
        ui: &mut Ui,
        host: &mut dyn ArmyHost,
        theme: &Theme,
        catalog: Option<&ArmyCatalog>,
        kind: SlotKind<'_>,
        support: bool,
        name: &str,
        editable: bool,
        open: bool,
    ) -> Option<Rect> {
        let p = &theme.palette;
        let sense = match kind {
            SlotKind::Empty => Sense::hover(),
            _ if editable => Sense::click(),
            _ => Sense::hover(),
        };
        let (rect, resp) = ui.allocate_exact_size(SLOT, sense);
        let enabled = sense.senses_click();
        let label = name.to_owned();
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, &label));
        let hover = enabled && resp.hovered();
        let radius = CornerRadius::same(3);
        let painter = ui.painter();
        match kind {
            SlotKind::Filled(id) => {
                let unit = catalog.and_then(|c| c.sub_unit(id));
                let (fill, border) = tint(
                    theme,
                    unit.map_or("", |u| u.group.as_str()),
                    unit.map_or(support, |u| u.support),
                );
                let fill = if hover {
                    fill.gamma_multiply(1.15)
                } else {
                    fill
                };
                painter.rect(
                    rect,
                    radius,
                    fill,
                    Stroke::new(
                        if open { 2.0 } else { 1.0 },
                        if open { p.accent } else { border },
                    ),
                    StrokeKind::Inside,
                );
                let tex = unit
                    .and_then(|u| u.sprite.clone())
                    .and_then(|s| host.sprite(ui.ctx(), &s));
                match tex {
                    Some(tex) => {
                        let size = tex.size_vec2();
                        let fit = (rect.shrink2(vec2(3.0, 3.0)).size() / size).min_elem();
                        let r = Rect::from_center_size(rect.center(), size * fit);
                        painter.image(
                            tex.id(),
                            r,
                            Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                            Color32::WHITE,
                        );
                    }
                    None => {
                        painter.text(
                            rect.center(),
                            Align2::CENTER_CENTER,
                            short(unit, id),
                            FontId::proportional(12.0),
                            p.text,
                        );
                    }
                }
                if catalog.is_some() && unit.is_none() {
                    painter.text(
                        rect.right_top() + vec2(-3.0, 2.0),
                        Align2::RIGHT_TOP,
                        icons::WARNING,
                        FontId::proportional(10.0),
                        p.warning,
                    );
                }
                let resp = resp.on_hover_text(match unit {
                    Some(u) => format!(
                        "{} — width {}{}",
                        u.name,
                        crate::stats::number(u.combat_width),
                        if editable {
                            "\nClick to change or remove"
                        } else {
                            ""
                        }
                    ),
                    None if catalog.is_some() => format!("{id} — not a sub-unit of the game"),
                    None => id.to_owned(),
                });
                if resp.clicked() {
                    return Some(rect);
                }
            }
            SlotKind::Add => {
                let stroke = if hover || open {
                    p.accent
                } else {
                    p.border_strong
                };
                painter.rect(
                    rect,
                    radius,
                    if hover { p.bg_raised } else { p.bg_input },
                    Stroke::new(1.0, stroke),
                    StrokeKind::Inside,
                );
                painter.text(
                    rect.center(),
                    Align2::CENTER_CENTER,
                    icons::PLUS,
                    FontId::proportional(14.0),
                    if hover { p.accent } else { p.text_weak },
                );
                if resp.on_hover_text(name).clicked() {
                    return Some(rect);
                }
            }
            SlotKind::Empty => {
                painter.rect(
                    rect,
                    radius,
                    p.bg_input.gamma_multiply(0.6),
                    Stroke::new(1.0, p.border.gamma_multiply(0.7)),
                    StrokeKind::Inside,
                );
            }
        }
        None
    }

    #[allow(clippy::too_many_arguments)]
    fn picker(
        &mut self,
        ui: &mut Ui,
        host: &mut dyn ArmyHost,
        theme: &Theme,
        catalog: Option<&ArmyCatalog>,
        slot: Slot,
        anchor: Rect,
        current: Option<String>,
        used: &[String],
    ) -> Option<SlotPick> {
        let p = &theme.palette;
        let support = matches!(slot, Slot::Support(_));
        let mut picked: Option<SlotPick> = None;
        let mut close = false;
        let area = egui::Area::new(Id::unique("army-slot-picker"))
            .order(Order::Foreground)
            .fixed_pos(anchor.right_top() + vec2(6.0, 0.0))
            .constrain(true)
            .show(ui.ctx(), |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_width(300.0);
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(if support {
                                "Support company"
                            } else {
                                "Battalion"
                            })
                            .strong(),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if widgets::icon_button(ui, icons::X, "Close").clicked() {
                                close = true;
                            }
                        });
                    });
                    if let Some(cur) = &current
                        && widgets::ghost_button(
                            ui,
                            Some(icons::TRASH),
                            &format!("Remove {}", display(catalog, cur)),
                        )
                        .clicked()
                    {
                        picked = Some(SlotPick { slot, unit: None });
                    }
                    let Some(cat) = catalog else {
                        ui.label(
                            RichText::new(
                                "No game data: type a sub-unit id (the game's sub-unit list \
                                 appears when the game is installed).",
                            )
                            .color(p.text_weak)
                            .size(12.0),
                        );
                        let r = widgets::text_input(ui, &mut self.typed, "infantry");
                        if self.focus {
                            r.request_focus();
                            self.focus = false;
                        }
                        let enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                        let mut ids: Vec<&String> = used.iter().collect();
                        ids.sort();
                        ids.dedup();
                        ui.horizontal_wrapped(|ui| {
                            for id in ids {
                                if ui.small_button(id.as_str()).clicked() {
                                    picked = Some(SlotPick {
                                        slot,
                                        unit: Some(id.clone()),
                                    });
                                }
                            }
                        });
                        let id = self.typed.trim().to_owned();
                        if (enter || widgets::primary_button(ui, None, "Use").clicked())
                            && crate::syntax::is_ident(&id)
                        {
                            picked = Some(SlotPick {
                                slot,
                                unit: Some(id),
                            });
                        }
                        return;
                    };
                    let search = widgets::search_input(ui, &mut self.query, "Search sub-units…");
                    if self.focus {
                        search.request_focus();
                        self.focus = false;
                    }
                    let q = self.query.trim().to_lowercase();
                    let mut units: Vec<&SubUnitDef> = cat
                        .sub_units
                        .iter()
                        .filter(|u| u.support == support)
                        .filter(|u| {
                            q.is_empty()
                                || u.name.to_lowercase().contains(&q)
                                || u.id.contains(&q)
                                || u.abbreviation
                                    .as_deref()
                                    .is_some_and(|a| a.to_lowercase() == q)
                        })
                        .collect();
                    units.sort_by(|a, b| {
                        group_rank(&a.group)
                            .cmp(&group_rank(&b.group))
                            .then_with(|| a.group.cmp(&b.group))
                            .then_with(|| a.name.cmp(&b.name))
                    });
                    let enter = ui.input(|i| i.key_pressed(Key::Enter));
                    if enter && let Some(u) = units.first() {
                        picked = Some(SlotPick {
                            slot,
                            unit: Some(u.id.clone()),
                        });
                    }
                    ui.add_space(4.0);
                    egui::ScrollArea::vertical()
                        .max_height(340.0)
                        .show(ui, |ui| {
                            if units.is_empty() {
                                ui.label(RichText::new("No matches").color(p.text_faint));
                            }
                            let mut last: Option<&str> = None;
                            for u in units {
                                if last != Some(u.group.as_str()) {
                                    last = Some(u.group.as_str());
                                    ui.add_space(4.0);
                                    caption(ui, &group_label(&u.group).to_uppercase());
                                }
                                if unit_row(ui, host, theme, u, current.as_deref() == Some(&u.id))
                                    .clicked()
                                {
                                    picked = Some(SlotPick {
                                        slot,
                                        unit: Some(u.id.clone()),
                                    });
                                }
                            }
                        });
                });
            });
        let (esc, clicked_outside) = ui.input(|i| {
            (
                i.key_pressed(Key::Escape),
                i.pointer.any_click()
                    && i.pointer
                        .interact_pos()
                        .is_some_and(|p| !area.response.rect.contains(p) && !anchor.contains(p)),
            )
        });
        let fresh = ui.ctx().cumulative_frame_nr() == self.opened;
        if close || esc || (clicked_outside && !fresh) || picked.is_some() {
            self.picking = None;
        }
        picked
    }
}

fn caption(ui: &mut Ui, text: &str) {
    let theme = Theme::current(ui.ctx());
    ui.label(
        RichText::new(text)
            .size(10.5)
            .color(theme.palette.text_faint)
            .extra_letter_spacing(1.0),
    );
}

/// A sub-unit in the picker: icon, name, width.
fn unit_row(
    ui: &mut Ui,
    host: &mut dyn ArmyHost,
    theme: &Theme,
    u: &SubUnitDef,
    current: bool,
) -> egui::Response {
    let p = &theme.palette;
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::click());
    let name = u.name.clone();
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &name));
    let painter = ui.painter();
    if resp.hovered() || current {
        painter.rect_filled(
            rect,
            CornerRadius::same(3),
            if resp.hovered() {
                p.bg_raised
            } else {
                p.accent_soft
            },
        );
    }
    let icon = Rect::from_min_size(rect.left_top() + vec2(4.0, 3.0), vec2(43.0, 24.0));
    let (fill, border) = tint(theme, &u.group, u.support);
    painter.rect(
        icon,
        CornerRadius::same(2),
        fill,
        Stroke::new(1.0, border),
        StrokeKind::Inside,
    );
    match u.sprite.as_deref().and_then(|s| host.sprite(ui.ctx(), s)) {
        Some(tex) => {
            let size = tex.size_vec2();
            let fit = (icon.shrink(2.0).size() / size).min_elem();
            painter.image(
                tex.id(),
                Rect::from_center_size(icon.center(), size * fit),
                Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                Color32::WHITE,
            );
        }
        None => {
            painter.text(
                icon.center(),
                Align2::CENTER_CENTER,
                short(Some(u), &u.id),
                FontId::proportional(10.5),
                p.text,
            );
        }
    }
    painter.text(
        pos2(icon.right() + 8.0, rect.center().y),
        Align2::LEFT_CENTER,
        &u.name,
        theme.body_font(13.0),
        p.text,
    );
    painter.text(
        pos2(rect.right() - 6.0, rect.center().y),
        Align2::RIGHT_CENTER,
        format!("width {}", crate::stats::number(u.combat_width)),
        FontId::proportional(11.0),
        p.text_faint,
    );
    resp
}
