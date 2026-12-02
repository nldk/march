//! The Map tab's Army mode: the [`ArmyOverlay`] fed from one setup's army
//! (read from the document every frame), its gestures turned into edits,
//! and the controls drawn over the map — which army, "+ Place division"
//! with its template, and a card editing the selected counter's
//! divisions.

use crate::host::{ArmyHost, Places};
use crate::model::{ArmyBlock, ArmyModel};
use crate::ops;
use crate::overlay::{ArmyOverlay, Counter, OverlayEvent};
use crate::syntax as kw;
use crate::view::division_fields;
use egui::{Align, Layout, Rect, RichText, Stroke, Ui, UiBuilder, vec2};
use march_edit::{DeclPath, EditOp};
use march_studio_ui::{Selection, Theme, icons, widgets};

/// The Army mode of the Map tab.
#[derive(Default)]
pub struct ArmyLayer {
    pub overlay: ArmyOverlay,
    /// The setup whose army is shown.
    pub decl: Option<DeclPath>,
    /// The template "+ Place division" places.
    pub place_template: Option<String>,
    /// The division expanded in the card.
    open: Option<usize>,
}

impl ArmyLayer {
    pub fn new() -> ArmyLayer {
        ArmyLayer::default()
    }

    /// The army shown, read from the current text.
    pub fn army(&self, host: &dyn ArmyHost) -> Option<(String, ArmyBlock)> {
        let decl = self.decl.as_ref()?;
        let text = host.source(&decl.file)?;
        let block = ArmyModel::read(&text, decl).ok()?.army?;
        Some((text, block))
    }

    /// Before the map is drawn: the counters of the army shown.
    /// Keeps the setup shown one of `setups` (the first when it isn't).
    pub fn choose_setup(&mut self, setups: &[(DeclPath, String)]) {
        if self
            .decl
            .as_ref()
            .is_none_or(|d| !setups.iter().any(|(s, _)| s == d))
        {
            self.decl = setups.first().map(|(d, _)| d.clone());
        }
    }

    pub fn sync(&mut self, host: &dyn ArmyHost) {
        let counters = self
            .army(host)
            .map(|(_, b)| {
                b.by_province()
                    .into_iter()
                    .map(|(province, divisions)| Counter {
                        province,
                        divisions,
                    })
                    .collect()
            })
            .unwrap_or_default();
        self.overlay.set_counters(counters);
    }

    /// After the map was drawn: the overlay's gestures become edits.
    pub fn handle(&mut self, host: &mut dyn ArmyHost) {
        let events = self.overlay.take_events();
        if events.is_empty() {
            return;
        }
        let Some(decl) = self.decl.clone() else {
            return;
        };
        for ev in events {
            // Re-read: an earlier event of this frame may have changed the text.
            let Some((text, b)) = self.army(host) else {
                return;
            };
            match ev {
                OverlayEvent::Move { divisions, to } => {
                    if let Some(op) = ops::move_divisions(&text, &decl.file, &b, &divisions, to) {
                        host.apply(op);
                    }
                    self.open = None;
                }
                OverlayEvent::Select { divisions, .. } => {
                    self.open = (divisions.len() == 1).then(|| divisions[0]);
                    if let [one] = divisions.as_slice()
                        && let Some(path) = division_path(&decl, &b, *one)
                        && host.resolves(&path)
                    {
                        host.select(Selection::Decl(path));
                    }
                }
                OverlayEvent::Place { province } => {
                    let template = self
                        .place_template
                        .clone()
                        .filter(|t| b.template(t).is_some())
                        .or_else(|| b.data.templates.first().map(|t| t.name.clone()));
                    match template {
                        Some(t) => {
                            host.apply(ops::add_division(&text, &decl.file, &b, &t, province));
                            self.open = Some(b.data.divisions.len());
                        }
                        None => host.error("Add a division template first (Army tab).".into()),
                    }
                }
            }
        }
    }

    /// The controls over the map (`rect`: the map's area; `setups`: the
    /// project's setups that own an army, with their country's name).
    pub fn controls_ui(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        host: &mut dyn ArmyHost,
        setups: &[(DeclPath, String)],
    ) {
        let theme = Theme::current(ui.ctx());
        let p = &theme.palette;
        let style = march_studio_map::style::MapStyle::for_theme(&theme);
        let frame = || {
            egui::Frame::new()
                .fill(style.card_fill)
                .stroke(Stroke::new(1.0, style.card_border))
                .corner_radius(theme.radius_large())
                .inner_margin(egui::Margin::symmetric(10, 8))
                .shadow(egui::Shadow {
                    offset: [0, 3],
                    blur: 12,
                    spread: 0,
                    color: egui::Color32::from_black_alpha(90),
                })
        };
        self.choose_setup(setups);
        let army = self.army(host);
        let mut edits: Vec<EditOp> = Vec::new();
        // Left: which army, placing.
        // Under the map's toolbar (two rows when the map is narrow), like
        // the Setup mode's brush card.
        let below_toolbar = if rect.width() >= 1100.0 { 60.0 } else { 108.0 };
        let left = Rect::from_min_size(rect.min + vec2(12.0, below_toolbar), vec2(300.0, 200.0));
        ui.scope_builder(UiBuilder::new().max_rect(left), |ui| {
            frame().show(ui, |ui| {
                ui.set_width(276.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new(icons::SWORD).color(p.accent));
                    ui.label(RichText::new("Army").strong());
                });
                if setups.is_empty() {
                    ui.label(
                        RichText::new(
                            "No setup owns an army yet. In a country's setup, Army tab, click \
                             \"Edit the army\".",
                        )
                        .color(p.text_weak)
                        .size(12.0),
                    );
                    return;
                }
                if setups.len() > 1 {
                    let items: Vec<widgets::DropdownItem> = setups
                        .iter()
                        .map(|(_, n)| widgets::DropdownItem::new(n))
                        .collect();
                    let mut sel = setups
                        .iter()
                        .position(|(d, _)| Some(d) == self.decl.as_ref());
                    if widgets::SearchDropdown::new("army-layer-setup", &mut sel, &items)
                        .width(260.0)
                        .show(ui)
                        .changed()
                    {
                        self.decl = sel.map(|i| setups[i].0.clone());
                        self.overlay.set_selected(None);
                        self.open = None;
                    }
                } else {
                    ui.label(RichText::new(&setups[0].1).color(p.text));
                }
                let Some((_, b)) = &army else {
                    return;
                };
                ui.add_space(4.0);
                if b.data.templates.is_empty() {
                    ui.label(
                        RichText::new(
                            "Add a division template in the Army tab to place divisions.",
                        )
                        .color(p.text_faint)
                        .size(12.0),
                    );
                } else {
                    let names: Vec<widgets::DropdownItem> = b
                        .data
                        .templates
                        .iter()
                        .enumerate()
                        .map(|(i, _)| widgets::DropdownItem::new(b.game_name(i)))
                        .collect();
                    let mut sel = self
                        .place_template
                        .as_ref()
                        .and_then(|n| b.data.templates.iter().position(|t| &t.name == n))
                        .or(Some(0));
                    ui.horizontal(|ui| {
                        let mut on = self.overlay.placing();
                        let label = if on {
                            "Click a province…"
                        } else {
                            "Place division"
                        };
                        let r = widgets::button(
                            ui,
                            if on {
                                widgets::ButtonKind::Primary
                            } else {
                                widgets::ButtonKind::Secondary
                            },
                            Some(icons::PLUS),
                            label,
                        );
                        if r.clicked() {
                            on = !on;
                            self.overlay.set_placing(on);
                        }
                        if widgets::SearchDropdown::new("army-layer-template", &mut sel, &names)
                            .width(130.0)
                            .show(ui)
                            .changed()
                        {
                            self.place_template = sel.map(|i| b.data.templates[i].name.clone());
                        }
                    });
                }
                ui.label(
                    RichText::new(if self.overlay.placing() {
                        "Click a land province · Esc to stop"
                    } else {
                        "Drag a counter to move its divisions · click to edit"
                    })
                    .color(p.text_faint)
                    .size(11.5),
                );
            });
        });
        // Right: the selected counter's divisions.
        let (Some(province), Some((text, b)), Some(decl)) =
            (self.overlay.selected(), &army, self.decl.clone())
        else {
            for op in edits {
                host.apply(op);
            }
            return;
        };
        let here: Vec<usize> = b
            .data
            .divisions
            .iter()
            .enumerate()
            .filter(|(_, d)| d.province == province)
            .map(|(i, _)| i)
            .collect();
        if here.is_empty() {
            for op in edits {
                host.apply(op);
            }
            return;
        }
        let places = Places::new(ui.ctx(), host.game().as_ref());
        let w = 340.0;
        let right = Rect::from_min_size(
            egui::pos2(rect.right() - w - 12.0, rect.top() + 60.0),
            vec2(w, rect.height() - 120.0),
        );
        ui.scope_builder(UiBuilder::new().max_rect(right), |ui| {
            frame().show(ui, |ui| {
                ui.set_width(w - 24.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new(icons::MAP_PIN).color(p.accent));
                    ui.label(
                        RichText::new(places.province(province))
                            .font(theme.heading_font(16.0))
                            .color(p.text),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if widgets::icon_button(ui, icons::X, "Close").clicked() {
                            self.overlay.set_selected(None);
                            self.open = None;
                        }
                    });
                });
                ui.label(
                    RichText::new(format!(
                        "{} division{} · province {province}",
                        here.len(),
                        if here.len() == 1 { "" } else { "s" }
                    ))
                    .color(p.text_faint)
                    .size(12.0),
                );
                ui.add_space(4.0);
                egui::ScrollArea::vertical()
                    .max_height(right.height() - 70.0)
                    .show(ui, |ui| {
                        for &i in &here {
                            let d = &b.data.divisions[i];
                            let open = self.open == Some(i);
                            let title = d
                                .name
                                .clone()
                                .unwrap_or_else(|| "(next from name list)".to_owned());
                            let r = ui.selectable_label(
                                open,
                                RichText::new(format!(
                                    "{title}  ·  {}",
                                    b.template(&d.template)
                                        .map_or(d.template.as_str(), |(t, _)| b.game_name(t))
                                ))
                                .color(p.text),
                            );
                            if r.clicked() {
                                self.open = if open { None } else { Some(i) };
                            }
                            if open
                                && division_fields(
                                    ui, host, text, &decl.file, b, i, &places, &mut edits,
                                )
                            {
                                self.open = None;
                            }
                        }
                    });
            });
        });
        for op in edits {
            host.apply(op);
        }
    }
}

/// The declaration path the division would have as a child declaration of
/// the setup (`setup BEL > army > division "1e Infanterie"`), when the
/// language makes armies declarations.
pub fn division_path(setup: &DeclPath, b: &ArmyBlock, i: usize) -> Option<DeclPath> {
    let d = b.data.divisions.get(i)?;
    let name = d.name.clone().unwrap_or_default();
    let nth = b.data.divisions[..i]
        .iter()
        .filter(|x| x.name.clone().unwrap_or_default() == name)
        .count();
    let seg = if nth == 0 {
        name
    } else {
        format!("{name}#{}", nth + 1)
    };
    let mut p = setup.clone();
    p.segments.push((kw::ARMY.to_owned(), String::new()));
    p.segments.push((kw::DIVISION.to_owned(), seg));
    Some(p)
}
