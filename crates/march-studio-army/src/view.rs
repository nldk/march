//! The Army tab of a country setup (spec §3 "Army tab", mockup §2): the
//! game's army read-only with "Edit the army", then the mod's own army —
//! template list and designer with approximate numbers, divisions (with
//! "Show on map"), air wings per state and production lines.

use crate::designer::{SlotPick, TemplateDesigner, display};
use crate::host::{ArmyHost, Places};
use crate::model::{ArmyBlock, ArmyModel};
use crate::ops;
use crate::stats::{self, Arsenal, Stats};
use crate::syntax as kw;
use egui::{Align, Color32, Id, Layout, RichText, Sense, Stroke, StrokeKind, Ui, vec2};
use march_edit::{DeclPath, EditOp};
use march_gamepack::army::ArmyCatalog;
use march_gamepack::start::{AirWingStart, ArmyStart, CountryStart, ProductionStart};
use march_studio_ui::{PickKind, PickRequest, Picked, Theme, icons, widgets};
use std::path::PathBuf;
use std::sync::Arc;

/// The start year whose equipment is assumed when the country's starting
/// research is unknown.
const START_YEAR: u16 = 1936;

/// The army tab of one `setup <TAG>` declaration.
pub struct ArmyView {
    pub decl: DeclPath,
    /// The template shown in the designer.
    pub template: usize,
    pub designer: TemplateDesigner,
    /// The division whose editor is open.
    pub division: Option<usize>,
    /// The game's start of the setup's country (read once per tag).
    game: Option<(String, Option<CountryStart>)>,
    rename: Option<(usize, String)>,
    /// The "Name in game" field being typed.
    game_name: Option<(usize, String)>,
    new_line: Option<usize>,
}

impl ArmyView {
    pub fn new(decl: DeclPath) -> Self {
        ArmyView {
            decl,
            template: 0,
            designer: TemplateDesigner::default(),
            division: None,
            game: None,
            rename: None,
            game_name: None,
            new_line: None,
        }
    }

    /// The tab, with any host (the Studio, or a fake in tests).
    pub fn ui_with(&mut self, ui: &mut Ui, host: &mut dyn ArmyHost) {
        let theme = Theme::current(ui.ctx());
        let Some(text) = host.source(&self.decl.file) else {
            widgets::empty_state(
                ui,
                icons::SWORD,
                "Not open",
                &format!("{} is not open in the Studio.", self.decl.file.display()),
                None,
            );
            return;
        };
        let Ok(model) = ArmyModel::read_or_new(&text, &self.decl) else {
            widgets::empty_state(
                ui,
                icons::SWORD,
                "Setup not found",
                "The setup was removed or renamed.",
                None,
            );
            return;
        };
        let tag = model.setup.name.clone();
        if self.game.as_ref().is_none_or(|(t, _)| *t != tag) {
            self.game = Some((tag.clone(), host.game_start(&tag)));
        }
        let start = self.game.as_ref().and_then(|(_, s)| s.as_ref());
        let game_army = start.and_then(|s| s.army.clone());
        let research = start.map(|s| s.research.clone()).filter(|r| !r.is_empty());
        let catalog = host.catalog();
        let places = Places::new(ui.ctx(), host.game().as_ref());
        let arsenal = catalog
            .as_deref()
            .map(|c| Arsenal::new(c, research.as_deref(), START_YEAR));
        let block = model.army.clone();
        let data: ArmyStart = match &block {
            Some(b) => b.data.clone(),
            None => game_army.clone().unwrap_or_default(),
        };
        if self.template >= data.templates.len() {
            self.template = data.templates.len().saturating_sub(1);
        }
        let file = self.decl.file.clone();
        let cx = Cx {
            text: &text,
            file: &file,
            block: block.as_ref(),
            data: &data,
            catalog: catalog.as_deref(),
            places: &places,
            theme: &theme,
        };
        let mut edits: Vec<EditOp> = Vec::new();
        // The host scrolls (the setup editor's tab sits in its scroll area).
        ui.vertical(|ui| {
            ui.add_space(4.0);
            match &block {
                None => self.banner(
                    ui,
                    host,
                    &model,
                    &text,
                    game_army.as_ref(),
                    catalog.is_some(),
                    &mut edits,
                ),
                Some(b) => {
                    owned_note(ui, &theme);
                    checks_ui(ui, &theme, &host.diagnostics(&self.decl.file), b);
                }
            }
            ui.add_space(8.0);
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 16.0;
                self.templates_ui(ui, &cx, &mut edits);
                self.designer_ui(ui, host, &cx, arsenal.as_ref(), &mut edits);
            });
            ui.add_space(14.0);
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 16.0;
                let side = 330.0_f32.min(ui.available_width() * 0.4);
                let main = (ui.available_width() - side - 16.0).max(320.0);
                ui.allocate_ui_with_layout(vec2(main, 0.0), Layout::top_down(Align::Min), |ui| {
                    ui.set_width(main);
                    self.divisions_ui(ui, host, &cx, &mut edits);
                });
                ui.allocate_ui_with_layout(vec2(side, 0.0), Layout::top_down(Align::Min), |ui| {
                    ui.set_width(side);
                    self.air_ui(ui, host, &cx, &mut edits);
                    ui.add_space(12.0);
                    self.production_ui(ui, &cx, &mut edits);
                });
            });
            if let Some(b) = &block
                && !b.others.is_empty()
            {
                ui.add_space(14.0);
                caption(ui, "KEPT AS WRITTEN (READ-ONLY)");
                for r in &b.others {
                    code_block(ui, &theme, text.get(r.clone()).unwrap_or_default());
                }
            } else if block.is_none()
                && let Some(a) = &game_army
                && !a.verbatim.is_empty()
            {
                ui.add_space(14.0);
                caption(ui, "ALSO IN THE GAME'S FILES (KEPT AS THEY ARE)");
                for v in &a.verbatim {
                    code_block(ui, &theme, v);
                }
            }
            ui.add_space(12.0);
        });
        for op in edits {
            host.apply(op);
        }
    }

    // ---- banner -------------------------------------------------------------

    #[allow(clippy::too_many_arguments)]
    fn banner(
        &mut self,
        ui: &mut Ui,
        host: &mut dyn ArmyHost,
        model: &ArmyModel,
        text: &str,
        game: Option<&ArmyStart>,
        has_game: bool,
        edits: &mut Vec<EditOp>,
    ) {
        let theme = Theme::current(ui.ctx());
        let p = &theme.palette;
        egui::Frame::new()
            .fill(mix(p.bg_surface, p.warning, 0.10))
            .stroke(Stroke::new(1.0, mix(p.border, p.warning, 0.55)))
            .corner_radius(theme.radius())
            .inner_margin(egui::Margin::symmetric(12, 10))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(icons::LOCK).color(p.warning).size(15.0));
                    let (lead, rest, button) = match game {
                        Some(a) => (
                            "This is the game's army (read-only).",
                            format!(
                                "copies its {} into your setup; from then on your setup owns the army.",
                                counts(a)
                            ),
                            "Edit the army",
                        ),
                        None if has_game => (
                            "This setup keeps the game's army,",
                            "which can't be shown here (the game pack doesn't read starting armies yet). \
                             You can start your own army instead."
                                .to_owned(),
                            "Start an army",
                        ),
                        None => (
                            "This setup keeps the game's army,",
                            "which needs the installed game to be shown. You can start your own army instead."
                                .to_owned(),
                            "Start an army",
                        ),
                    };
                    ui.label(RichText::new(lead).strong());
                    if game.is_none() {
                        ui.label(RichText::new(rest.clone()).color(p.text_weak));
                    }
                    if widgets::primary_button(ui, Some(icons::PENCIL_SIMPLE), button).clicked() {
                        let army = host
                            .import_army(&model.setup.name)
                            .unwrap_or_else(|| format!("{} {{\n}}", kw::ARMY));
                        match ops::own_army(text, &self.decl.file, model, &army) {
                            Some(op) => edits.push(op),
                            None => host.error("This setup already has an army.".into()),
                        }
                    }
                    if game.is_some() {
                        ui.label(RichText::new(rest).color(p.text_weak));
                    }
                });
            });
    }

    // ---- templates ----------------------------------------------------------

    fn templates_ui(&mut self, ui: &mut Ui, cx: &Cx<'_>, edits: &mut Vec<EditOp>) {
        let p = &cx.theme.palette;
        ui.allocate_ui_with_layout(vec2(200.0, 0.0), Layout::top_down(Align::Min), |ui| {
            ui.set_width(200.0);
            caption(ui, "TEMPLATES");
            if cx.data.templates.is_empty() {
                ui.label(RichText::new("No templates yet.").color(p.text_faint));
            }
            for (i, t) in cx.data.templates.iter().enumerate() {
                let uses = cx
                    .data
                    .divisions
                    .iter()
                    .filter(|d| d.template == t.name)
                    .count();
                let selected = i == self.template;
                let resp = list_card(ui, cx.theme, selected, |ui| {
                    ui.horizontal(|ui| {
                        if !ops::fits(t) {
                            ui.label(RichText::new(icons::WARNING).color(p.error));
                        }
                        ui.add(
                            egui::Label::new(RichText::new(cx.template_label(i)).color(p.text))
                                .truncate(),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(RichText::new(format!("×{uses}")).color(p.text_faint));
                        });
                    });
                });
                if resp.clicked() && !selected {
                    self.template = i;
                    self.designer.picking = None;
                    self.rename = None;
                }
            }
            if let Some(b) = cx.block {
                ui.add_space(4.0);
                if widgets::ghost_button(ui, Some(icons::PLUS), "New template").clicked() {
                    let name = ops::free_template_name(b, "NewTemplate");
                    edits.push(ops::add_template(cx.text, cx.file, b, &name));
                    self.template = b.data.templates.len();
                }
            }
        });
    }

    fn designer_ui(
        &mut self,
        ui: &mut Ui,
        host: &mut dyn ArmyHost,
        cx: &Cx<'_>,
        arsenal: Option<&Arsenal>,
        edits: &mut Vec<EditOp>,
    ) {
        let p = &cx.theme.palette;
        let Some(t) = cx.data.templates.get(self.template) else {
            ui.vertical(|ui| {
                caption(ui, "DESIGNER");
                ui.label(RichText::new("Add a template to design it.").color(p.text_faint));
            });
            return;
        };
        ui.vertical(|ui| {
            ui.horizontal(|ui| {
                caption(
                    ui,
                    &format!(
                        "{} — DESIGNER",
                        cx.template_label(self.template).to_uppercase()
                    ),
                );
            });
            if let Some(b) = cx.block {
                ui.horizontal(|ui| {
                    let idx = self.template;
                    let buf = match &mut self.rename {
                        Some((i, s)) if *i == idx => s,
                        _ => {
                            self.rename = Some((idx, t.name.clone()));
                            &mut self.rename.as_mut().expect("set").1
                        }
                    };
                    let r = ui.add_sized(
                        vec2(250.0, 24.0),
                        egui::TextEdit::singleline(buf).hint_text("Template key"),
                    );
                    let r = r.on_hover_text(
                        "The template's key: one word divisions refer to (they follow a rename)",
                    );
                    if r.lost_focus() {
                        let new = buf.trim().to_owned();
                        if !new.is_empty() && new != t.name {
                            match ops::rename_template(cx.text, cx.file, b, idx, &new) {
                                Some(op) => edits.push(op),
                                None if !kw::is_ident(&new) => host.error(format!(
                                    "\"{new}\" can't be a template key: use one word of letters, \
                                     digits and _ (the name in the game can be anything)."
                                )),
                                None => {
                                    host.error(format!("A template named {new} already exists."))
                                }
                            }
                        }
                        self.rename = None;
                    }
                    let uses = b.uses(&t.name);
                    let remove = ui.add_enabled_ui(uses == 0, |ui| {
                        widgets::icon_button(ui, icons::TRASH, "Remove template")
                    });
                    let remove = remove.inner.on_disabled_hover_text(format!(
                        "Used by {uses} division{}",
                        if uses == 1 { "" } else { "s" }
                    ));
                    if remove.clicked()
                        && let Some(op) = ops::remove_template(cx.text, cx.file, b, idx)
                    {
                        edits.push(op);
                        self.template = idx.saturating_sub(1);
                    }
                    ui.label(RichText::new("key").color(p.text_faint).size(11.5));
                });
                ui.horizontal(|ui| {
                    let idx = self.template;
                    let current = b.game_name(idx).to_owned();
                    let buf = match &mut self.game_name {
                        Some((i, s)) if *i == idx => s,
                        _ => {
                            self.game_name = Some((idx, current.clone()));
                            &mut self.game_name.as_mut().expect("set").1
                        }
                    };
                    let r = ui.add_sized(
                        vec2(250.0, 24.0),
                        egui::TextEdit::singleline(buf).hint_text("Name in game"),
                    );
                    let r = r.on_hover_text("The template's name in the game (any text)");
                    if r.lost_focus() {
                        let new = buf.trim().to_owned();
                        if new != current
                            && let Some(op) =
                                ops::set_template_game_name(cx.text, cx.file, b, idx, &new)
                        {
                            edits.push(op);
                        }
                        self.game_name = None;
                    }
                    ui.label(RichText::new("name in game").color(p.text_faint).size(11.5));
                });
                ui.add_space(6.0);
            }
            // The stats beside the grid, or under it when the tab is narrow.
            let beside = ui.available_width() >= 660.0;
            let layout = if beside {
                Layout::left_to_right(Align::Min)
            } else {
                Layout::top_down(Align::Min)
            };
            ui.with_layout(layout, |ui| {
                ui.spacing_mut().item_spacing.x = 20.0;
                let pick = self
                    .designer
                    .ui(ui, host, t, cx.catalog, cx.block.is_some());
                if let (Some(SlotPick { slot, unit }), Some(b)) = (pick, cx.block) {
                    match ops::set_slot(cx.text, cx.file, b, self.template, slot, unit.as_deref()) {
                        Ok(Some(op)) => edits.push(op),
                        Ok(None) => {}
                        Err(_) => host.error(
                            "A template holds at most 5 × 5 regiments and 5 support companies."
                                .into(),
                        ),
                    }
                }
                let s = match (cx.catalog, arsenal) {
                    (Some(c), Some(a)) => Some(stats::compute(t, c, a)),
                    _ => None,
                };
                stats_ui(ui, cx.theme, t, s.as_ref());
            });
            if !t.verbatim.is_empty() {
                ui.add_space(8.0);
                caption(ui, "KEPT AS WRITTEN (READ-ONLY)");
                for v in &t.verbatim {
                    code_block(ui, cx.theme, v);
                }
            }
        });
    }

    // ---- divisions ----------------------------------------------------------

    fn divisions_ui(
        &mut self,
        ui: &mut Ui,
        host: &mut dyn ArmyHost,
        cx: &Cx<'_>,
        edits: &mut Vec<EditOp>,
    ) {
        let p = &cx.theme.palette;
        let n = cx.data.divisions.len();
        ui.horizontal(|ui| {
            caption(ui, &format!("DIVISIONS ({n})"));
            if n > 0 && widgets::ghost_button(ui, Some(icons::MAP_TRIFOLD), "Show on map").clicked()
            {
                let mut provinces: Vec<u32> =
                    cx.data.divisions.iter().map(|d| d.province).collect();
                provinces.sort_unstable();
                provinces.dedup();
                host.show_on_map(ui.ctx(), &self.decl, provinces);
            }
            if let Some(b) = cx.block
                && let Some(t) = cx.data.templates.get(self.template)
            {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if widgets::ghost_button(ui, Some(icons::PLUS), "Add division")
                        .on_hover_text(format!("A {} division, placed on the map", t.name))
                        .clicked()
                    {
                        let (text, file, block, name) = (
                            cx.text.to_owned(),
                            cx.file.clone(),
                            b.clone(),
                            t.name.clone(),
                        );
                        host.request_pick(PickRequest {
                            kind: PickKind::Province,
                            current: None,
                            constraint: None,
                            on_pick: Box::new(move |picked| match picked {
                                Picked::Province(p) => {
                                    vec![ops::add_division(&text, &file, &block, &name, *p)]
                                }
                                _ => Vec::new(),
                            }),
                        });
                    }
                });
            }
        });
        if n == 0 {
            ui.label(RichText::new("No divisions.").color(p.text_faint));
        }
        for (i, d) in cx.data.divisions.iter().enumerate() {
            let open = self.division == Some(i);
            let resp = list_card(ui, cx.theme, open, |ui| {
                ui.horizontal(|ui| {
                    match &d.name {
                        Some(name) => {
                            ui.add(egui::Label::new(RichText::new(name).color(p.text)).truncate());
                        }
                        None => {
                            ui.label(
                                RichText::new("(next from name list)")
                                    .color(p.text_faint)
                                    .italics(),
                            );
                        }
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let mut bits =
                            vec![cx.template_of(&d.template), cx.places.province(d.province)];
                        if let Some(x) = d.experience {
                            bits.push(format!("exp {}", kw::percent(x)));
                        }
                        if let Some(x) = d.equipment {
                            bits.push(format!("equipment {}", kw::percent(x)));
                        }
                        ui.label(RichText::new(bits.join(" · ")).color(p.text_weak));
                    });
                });
            });
            if resp.clicked() {
                self.division = if open { None } else { Some(i) };
            }
            if open && let Some(b) = cx.block {
                self.division_editor(ui, host, cx, b, i, edits);
            }
        }
    }

    fn division_editor(
        &mut self,
        ui: &mut Ui,
        host: &mut dyn ArmyHost,
        cx: &Cx<'_>,
        b: &ArmyBlock,
        i: usize,
        edits: &mut Vec<EditOp>,
    ) {
        if division_fields(ui, host, cx.text, cx.file, b, i, cx.places, edits) {
            self.division = None;
        }
    }

    // ---- air wings and production --------------------------------------------

    fn air_ui(
        &mut self,
        ui: &mut Ui,
        host: &mut dyn ArmyHost,
        cx: &Cx<'_>,
        edits: &mut Vec<EditOp>,
    ) {
        let p = &cx.theme.palette;
        ui.horizontal(|ui| {
            caption(ui, "AIR WINGS");
            if let Some(b) = cx.block {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if widgets::ghost_button(ui, Some(icons::PLUS), "Add air wing").clicked() {
                        let (text, file, block) = (cx.text.to_owned(), cx.file.clone(), b.clone());
                        let equipment = b
                            .data
                            .air_wings
                            .first()
                            .map(|w| w.equipment.clone())
                            .unwrap_or_default();
                        host.request_pick(PickRequest {
                            kind: PickKind::State,
                            current: None,
                            constraint: None,
                            on_pick: Box::new(move |picked| match picked {
                                Picked::State(s) => vec![ops::add_air_wing(
                                    &text,
                                    &file,
                                    &block,
                                    &AirWingStart {
                                        state: *s,
                                        equipment: equipment.clone(),
                                        amount: 24,
                                        ..Default::default()
                                    },
                                )],
                                _ => Vec::new(),
                            }),
                        });
                    }
                });
            }
        });
        if cx.data.air_wings.is_empty() {
            ui.label(RichText::new("No air wings.").color(p.text_faint));
        }
        for (i, w) in cx.data.air_wings.iter().enumerate() {
            row_frame(ui, cx.theme, |ui| {
                ui.horizontal(|ui| {
                    let state = cx.places.state(w.state);
                    match cx.block {
                        Some(b) => {
                            if ui
                                .link(RichText::new(&state).color(p.text))
                                .on_hover_text("Pick the state on the map")
                                .clicked()
                            {
                                let (text, file, block) =
                                    (cx.text.to_owned(), cx.file.clone(), b.clone());
                                host.request_pick(PickRequest {
                                    kind: PickKind::State,
                                    current: Some(Picked::State(w.state)),
                                    constraint: None,
                                    on_pick: Box::new(move |picked| match picked {
                                        Picked::State(s) => {
                                            ops::set_air_wing_state(&text, &file, &block, i, *s)
                                                .into_iter()
                                                .collect()
                                        }
                                        _ => Vec::new(),
                                    }),
                                });
                            }
                        }
                        None => {
                            ui.label(RichText::new(&state).color(p.text));
                        }
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if let Some(b) = cx.block
                            && widgets::icon_button(ui, icons::TRASH, "Remove air wing").clicked()
                            && let Some(op) = ops::remove_air_wing(cx.text, cx.file, b, i)
                        {
                            edits.push(op);
                        }
                        let plane = w
                            .design
                            .clone()
                            .unwrap_or_else(|| equipment_name(cx.catalog, &w.equipment));
                        match cx.block {
                            Some(b) => {
                                ui.label(RichText::new(plane).color(p.text_weak))
                                    .on_hover_text(wing_details(cx.catalog, w));
                                ui.label(RichText::new("×").color(p.text_faint));
                                if let Some(v) = count_field(
                                    ui,
                                    Id::unique(("army-wing", i)),
                                    "Planes",
                                    w.amount as f64,
                                    1.0..=2000.0,
                                ) && let Some(op) = ops::set_air_wing_field(
                                    cx.text,
                                    cx.file,
                                    b,
                                    i,
                                    kw::AMOUNT,
                                    Some(&(v as u32).to_string()),
                                ) {
                                    edits.push(op);
                                }
                            }
                            None => {
                                ui.label(
                                    RichText::new(format!("{} × {plane}", w.amount))
                                        .color(p.text_weak),
                                )
                                .on_hover_text(wing_details(cx.catalog, w));
                            }
                        }
                    });
                });
            });
        }
    }

    fn production_ui(&mut self, ui: &mut Ui, cx: &Cx<'_>, edits: &mut Vec<EditOp>) {
        let p = &cx.theme.palette;
        ui.horizontal(|ui| caption(ui, "PRODUCTION"));
        if cx.data.production.is_empty() {
            ui.label(RichText::new("No production lines.").color(p.text_faint));
        }
        for (i, line) in cx.data.production.iter().enumerate() {
            row_frame(ui, cx.theme, |ui| {
                ui.horizontal(|ui| {
                    let what = line
                        .variant
                        .clone()
                        .unwrap_or_else(|| equipment_name(cx.catalog, &line.equipment));
                    ui.add(egui::Label::new(RichText::new(what).color(p.text)).truncate())
                        .on_hover_text(production_details(cx.catalog, line));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| match cx.block {
                        Some(b) => {
                            if widgets::icon_button(ui, icons::TRASH, "Remove production line")
                                .clicked()
                                && let Some(op) = ops::remove_production(cx.text, cx.file, b, i)
                            {
                                edits.push(op);
                            }
                            ui.label(RichText::new("factories").color(p.text_faint));
                            if let Some(v) = count_field(
                                ui,
                                Id::unique(("army-line", i)),
                                "Factories",
                                line.factories as f64,
                                1.0..=100.0,
                            ) && let Some(op) = ops::set_production_field(
                                cx.text,
                                cx.file,
                                b,
                                i,
                                kw::FACTORIES,
                                Some(&(v as u32).to_string()),
                            ) {
                                edits.push(op);
                            }
                        }
                        None => {
                            ui.label(
                                RichText::new(format!(
                                    "{} factor{}",
                                    line.factories,
                                    if line.factories == 1 { "y" } else { "ies" }
                                ))
                                .color(p.text_weak),
                            );
                        }
                    });
                });
            });
        }
        let (Some(b), Some(cat)) = (cx.block, cx.catalog) else {
            return;
        };
        let items: Vec<widgets::DropdownItem> = cat
            .equipment
            .iter()
            .filter(|e| !e.is_archetype)
            .map(|e| widgets::DropdownItem::new(&e.name).detail(&e.id))
            .collect();
        let ids: Vec<&str> = cat
            .equipment
            .iter()
            .filter(|e| !e.is_archetype)
            .map(|e| e.id.as_str())
            .collect();
        ui.add_space(2.0);
        let mut sel = self.new_line;
        let r = widgets::SearchDropdown::new("army-new-production", &mut sel, &items)
            .placeholder("+ Add production line…")
            .width(ui.available_width().min(300.0))
            .show(ui);
        if r.changed()
            && let Some(id) = sel.and_then(|s| ids.get(s))
        {
            edits.push(ops::add_production(
                cx.text,
                cx.file,
                b,
                &ProductionStart {
                    equipment: (*id).to_owned(),
                    factories: 1,
                    ..Default::default()
                },
            ));
            self.new_line = None;
        }
    }
}

/// The fields of division `i` (name, template, location, experience,
/// equipment, manpower) and "Remove division"; `true` when it was removed.
#[allow(clippy::too_many_arguments)]
pub(crate) fn division_fields(
    ui: &mut Ui,
    host: &mut dyn ArmyHost,
    text: &str,
    file: &PathBuf,
    b: &ArmyBlock,
    i: usize,
    places: &Places,
    edits: &mut Vec<EditOp>,
) -> bool {
    let theme = Theme::current(ui.ctx());
    let cx = Fx {
        text,
        file,
        places,
        theme: &theme,
    };
    let mut removed = false;
    let d = &b.data.divisions[i];
    let p = &cx.theme.palette;
    egui::Frame::new()
        .fill(p.bg_input)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(cx.theme.radius())
        .inner_margin(egui::Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            egui::Grid::new(Id::unique(("army-division", i)))
                .num_columns(2)
                .spacing(vec2(12.0, 6.0))
                .show(ui, |ui| {
                    ui.label("Name");
                    let id = Id::unique(("army-division-name", i));
                    let mut name: String = ui
                        .data(|m| m.get_temp(id))
                        .unwrap_or_else(|| d.name.clone().unwrap_or_default());
                    let r = ui.add_sized(
                        vec2(240.0, 24.0),
                        egui::TextEdit::singleline(&mut name).hint_text("next from the name list"),
                    );
                    if r.has_focus() {
                        ui.data_mut(|m| m.insert_temp(id, name.clone()));
                    } else if r.lost_focus() {
                        ui.data_mut(|m| m.remove::<String>(id));
                        if let Some(op) =
                            ops::set_division_name(cx.text, cx.file, b, i, Some(&name))
                        {
                            edits.push(op);
                        }
                    }
                    ui.end_row();

                    ui.label("Template");
                    let names: Vec<widgets::DropdownItem> = b
                        .data
                        .templates
                        .iter()
                        .enumerate()
                        .map(|(i, _)| widgets::DropdownItem::new(b.game_name(i)))
                        .collect();
                    let mut sel = b.data.templates.iter().position(|t| t.name == d.template);
                    let r = widgets::SearchDropdown::new(
                        ("army-division-template", i),
                        &mut sel,
                        &names,
                    )
                    .width(240.0)
                    .show(ui);
                    if r.changed()
                        && let Some(t) = sel.and_then(|s| b.data.templates.get(s))
                        && let Some(op) = ops::set_division_field(
                            cx.text,
                            cx.file,
                            b,
                            i,
                            kw::OF_TEMPLATE,
                            Some(&t.name),
                        )
                    {
                        edits.push(op);
                    }
                    ui.end_row();

                    ui.label("Location");
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(cx.places.province(d.province)).color(p.text));
                        ui.label(
                            RichText::new(format!("province {}", d.province)).color(p.text_faint),
                        );
                        if widgets::ghost_button(ui, Some(icons::MAP_PIN), "Pick on map").clicked()
                        {
                            let (text, file, block) =
                                (cx.text.to_owned(), cx.file.clone(), b.clone());
                            host.request_pick(PickRequest {
                                kind: PickKind::Province,
                                current: Some(Picked::Province(d.province)),
                                constraint: None,
                                on_pick: Box::new(move |picked| match picked {
                                    Picked::Province(p) => {
                                        ops::move_divisions(&text, &file, &block, &[i], *p)
                                            .into_iter()
                                            .collect()
                                    }
                                    _ => Vec::new(),
                                }),
                            });
                        }
                    });
                    ui.end_row();

                    for (label, key, value) in [
                        ("Experience", kw::EXPERIENCE, d.experience),
                        ("Equipment", kw::EQUIPMENT, d.equipment),
                        ("Manpower", kw::MANPOWER, d.manpower),
                    ] {
                        ui.label(label);
                        ui.horizontal(|ui| {
                            let shown =
                                value.unwrap_or(if key == kw::EXPERIENCE { 0.0 } else { 1.0 });
                            if let Some(v) =
                                percent_field(ui, Id::unique(("army-pct", i, key)), label, shown)
                                && let Some(op) = ops::set_division_field(
                                    cx.text,
                                    cx.file,
                                    b,
                                    i,
                                    key,
                                    Some(&kw::percent(v)),
                                )
                            {
                                edits.push(op);
                            }
                            if value.is_none() {
                                ui.label(RichText::new("game default").color(p.text_faint));
                            } else if widgets::icon_button(
                                ui,
                                icons::X,
                                &format!("Clear {}", label.to_lowercase()),
                            )
                            .clicked()
                                && let Some(op) =
                                    ops::set_division_field(cx.text, cx.file, b, i, key, None)
                            {
                                edits.push(op);
                            }
                        });
                        ui.end_row();
                    }
                });
            if let Some(d) = b.data.divisions.get(i)
                && !d.verbatim.is_empty()
            {
                ui.add_space(4.0);
                caption(ui, "KEPT AS WRITTEN (READ-ONLY)");
                let theme = Theme::current(ui.ctx());
                for v in &d.verbatim {
                    code_block(ui, &theme, v);
                }
            }
            ui.add_space(4.0);
            if widgets::danger_button(ui, Some(icons::TRASH), "Remove division").clicked()
                && let Some(op) = ops::remove_division(cx.text, cx.file, b, i)
            {
                edits.push(op);
                removed = true;
            }
        });
    removed
}

/// What the division fields read.
struct Fx<'a> {
    text: &'a str,
    file: &'a PathBuf,
    places: &'a Places,
    theme: &'a Arc<Theme>,
}

impl Cx<'_> {
    /// Template `idx`'s name to show (its name in the game).
    fn template_label(&self, idx: usize) -> String {
        match self.block {
            Some(b) => b.game_name(idx).to_owned(),
            None => self
                .data
                .templates
                .get(idx)
                .map(|t| t.name.clone())
                .unwrap_or_default(),
        }
    }

    /// The name to show for the template a division refers to.
    fn template_of(&self, key: &str) -> String {
        self.data
            .templates
            .iter()
            .position(|t| t.name == key)
            .map_or_else(|| key.to_owned(), |i| self.template_label(i))
    }
}

/// What every part of the tab reads.
struct Cx<'a> {
    text: &'a str,
    file: &'a PathBuf,
    /// `None`: the game's army, read-only.
    block: Option<&'a ArmyBlock>,
    data: &'a ArmyStart,
    catalog: Option<&'a ArmyCatalog>,
    places: &'a Places,
    theme: &'a Arc<Theme>,
}

/// `6 templates, 21 divisions, 4 air wings and 2 production lines`.
pub fn counts(a: &ArmyStart) -> String {
    let n = |n: usize, one: &str, many: &str| format!("{n} {}", if n == 1 { one } else { many });
    let mut parts = vec![
        n(a.templates.len(), "template", "templates"),
        n(a.divisions.len(), "division", "divisions"),
    ];
    if !a.air_wings.is_empty() {
        parts.push(n(a.air_wings.len(), "air wing", "air wings"));
    }
    if !a.production.is_empty() {
        parts.push(n(a.production.len(), "production line", "production lines"));
    }
    match parts.len() {
        1 => parts.remove(0),
        _ => {
            let last = parts.pop().expect("two or more");
            format!("{} and {last}", parts.join(", "))
        }
    }
}

fn owned_note(ui: &mut Ui, theme: &Theme) {
    let p = &theme.palette;
    ui.horizontal_wrapped(|ui| {
        ui.label(
            RichText::new(icons::SHIELD_CHECK)
                .color(p.success)
                .size(14.0),
        );
        ui.label(
            RichText::new(
                "Your setup owns this army: it replaces the game's templates, divisions, air wings \
                 and production lines for every player. The navy stays the game's.",
            )
            .color(p.text_weak)
            .size(12.5),
        );
    });
}

fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let f = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(f(a.r(), b.r()), f(a.g(), b.g()), f(a.b(), b.b()))
}

fn caption(ui: &mut Ui, text: &str) {
    let theme = Theme::current(ui.ctx());
    ui.label(
        RichText::new(text)
            .size(11.0)
            .color(theme.palette.accent)
            .extra_letter_spacing(1.2),
    );
}

/// A clickable row card (selected: accent border).
fn list_card(
    ui: &mut Ui,
    theme: &Theme,
    selected: bool,
    add: impl FnOnce(&mut Ui),
) -> egui::Response {
    let p = &theme.palette;
    let inner = egui::Frame::new()
        .fill(if selected { p.bg_raised } else { p.bg_surface })
        .stroke(Stroke::new(1.0, if selected { p.accent } else { p.border }))
        .corner_radius(theme.radius_small())
        .inner_margin(egui::Margin::symmetric(8, 5))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui);
        });
    let resp = ui.interact(
        inner.response.rect,
        inner.response.id.with("click"),
        Sense::click(),
    );
    if resp.hovered() && !selected {
        ui.painter().rect_stroke(
            inner.response.rect,
            theme.radius_small(),
            Stroke::new(1.0, p.border_strong),
            StrokeKind::Inside,
        );
    }
    ui.add_space(2.0);
    resp
}

/// A plain row with a bottom rule.
fn row_frame(ui: &mut Ui, theme: &Theme, add: impl FnOnce(&mut Ui)) {
    let r = egui::Frame::new()
        .inner_margin(egui::Margin::symmetric(2, 4))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui);
        })
        .response
        .rect;
    ui.painter().hline(
        r.x_range(),
        r.bottom(),
        Stroke::new(1.0, theme.palette.border.gamma_multiply(0.7)),
    );
}

fn code_block(ui: &mut Ui, theme: &Theme, text: &str) {
    egui::Frame::new()
        .fill(theme.palette.bg_input)
        .stroke(Stroke::new(1.0, theme.palette.border))
        .corner_radius(theme.radius_small())
        .inner_margin(egui::Margin::same(8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                RichText::new(text)
                    .font(theme.code_font())
                    .color(theme.palette.text_weak),
            );
        });
}

/// The template's numbers, labelled approximate.
fn stats_ui(
    ui: &mut Ui,
    theme: &Theme,
    t: &march_gamepack::start::TemplateStart,
    s: Option<&Stats>,
) {
    let p = &theme.palette;
    ui.allocate_ui_with_layout(vec2(240.0, 0.0), Layout::top_down(Align::Min), |ui| {
        ui.set_width(240.0);
        ui.horizontal(|ui| {
            caption(ui, "STATS");
            ui.label(
                RichText::new("(approximate)")
                    .color(p.text_faint)
                    .size(11.0),
            )
            .on_hover_text(
                "From the game's sub-units and the equipment the country starts with. The game \
                     also applies technologies, doctrines and spirits.",
            );
        });
        let row = |ui: &mut Ui, label: &str, value: String, strong: bool| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(label).color(p.text_weak));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let v = RichText::new(value).color(p.text);
                    ui.label(if strong { v.strong().size(15.0) } else { v });
                });
            });
            let r = ui.min_rect();
            ui.painter().hline(
                r.x_range(),
                ui.cursor().top() - 1.0,
                Stroke::new(1.0, p.border.gamma_multiply(0.5)),
            );
        };
        let battalions = t.regiments.iter().map(Vec::len).sum::<usize>();
        match s {
            Some(s) => {
                row(ui, "Combat width", stats::number(s.combat_width), true);
                row(
                    ui,
                    "Battalions",
                    format!("{battalions} + {} support", t.support.len()),
                    false,
                );
                row(
                    ui,
                    "Soft attack",
                    format!("~{}", stats::number(s.soft_attack)),
                    false,
                );
                row(
                    ui,
                    "Hard attack",
                    format!("~{}", stats::number(s.hard_attack)),
                    false,
                );
                row(
                    ui,
                    "Defense",
                    format!("~{}", stats::number(s.defense)),
                    false,
                );
                row(
                    ui,
                    "Breakthrough",
                    format!("~{}", stats::number(s.breakthrough)),
                    false,
                );
                row(
                    ui,
                    "Organisation",
                    format!("~{}", stats::number(s.organisation)),
                    false,
                );
                row(
                    ui,
                    "Speed",
                    s.speed
                        .map_or("—".to_owned(), |v| format!("{} km/h", stats::number(v))),
                    false,
                );
                row(
                    ui,
                    "Production cost",
                    format!("~{}", stats::number(s.cost)),
                    false,
                );
                if !s.unknown.is_empty() {
                    ui.label(
                        RichText::new(format!("Not in the game: {}", s.unknown.join(", ")))
                            .color(p.warning)
                            .size(11.5),
                    );
                }
            }
            None => {
                row(ui, "Combat width", "—".into(), true);
                row(
                    ui,
                    "Battalions",
                    format!("{battalions} + {} support", t.support.len()),
                    false,
                );
                ui.label(
                    RichText::new("The numbers need the installed game's sub-units and equipment.")
                        .color(p.text_faint)
                        .size(11.5),
                );
            }
        }
    });
}

/// An equipment id as a person reads it.
/// The live check's findings inside the army (most 6), as rows like the
/// Inspector's: a template over 5 × 5 (E1340), an unknown template
/// (E1341), a sub-unit only a DLC unlocks (E1342), …
fn checks_ui(ui: &mut Ui, theme: &Theme, diags: &[march_diagnostics::Diagnostic], b: &ArmyBlock) {
    let p = &theme.palette;
    let inside: Vec<&march_diagnostics::Diagnostic> = diags
        .iter()
        .filter(|d| {
            let s = &d.primary.span;
            s.start as usize >= b.span.start && s.end as usize <= b.span.end
        })
        .collect();
    if inside.is_empty() {
        return;
    }
    // One row per finding, repeats counted (one DLC unit in four templates).
    let mut rows: Vec<(&march_diagnostics::Diagnostic, usize)> = Vec::new();
    for d in &inside {
        match rows
            .iter_mut()
            .find(|(r, _)| r.code == d.code && r.message == d.message)
        {
            Some((_, n)) => *n += 1,
            None => rows.push((d, 1)),
        }
    }
    ui.add_space(6.0);
    for (d, n) in rows.iter().take(6) {
        let color = match d.severity {
            march_diagnostics::Severity::Error => p.error,
            _ => p.warning,
        };
        ui.horizontal(|ui| {
            ui.label(RichText::new(icons::WARNING).color(color));
            ui.label(RichText::new(d.code).color(color).font(theme.code_font()));
            ui.add(egui::Label::new(RichText::new(&d.message).color(p.text)).wrap());
            if *n > 1 {
                ui.label(RichText::new(format!("×{n}")).color(p.text_faint));
            }
        });
    }
    if rows.len() > 6 {
        ui.label(
            RichText::new(format!("and {} more in the Console", rows.len() - 6))
                .color(p.text_faint)
                .size(12.0),
        );
    }
}

/// A production line's details for its tooltip (design, creator, kept
/// parts).
fn production_details(catalog: Option<&ArmyCatalog>, line: &ProductionStart) -> String {
    let mut out = equipment_name(catalog, &line.equipment);
    let extras = [
        ("design", line.variant.clone()),
        ("by", line.creator.clone()),
        ("organisation", line.manufacturer.clone()),
        ("progress", line.progress.map(kw::percent)),
        ("efficiency", line.efficiency.map(|e| e.to_string())),
        ("amount", line.amount.map(|e| e.to_string())),
    ];
    for (k, v) in extras {
        if let Some(v) = v {
            out.push_str(&format!("\n{k}: {v}"));
        }
    }
    for v in &line.verbatim {
        out.push_str(&format!("\nkept as written: {v}"));
    }
    out
}

/// An air wing's details for its tooltip.
fn wing_details(catalog: Option<&ArmyCatalog>, w: &AirWingStart) -> String {
    let mut out = equipment_name(catalog, &w.equipment);
    for (k, v) in [
        ("design", &w.design),
        ("name", &w.name),
        ("designed by", &w.creator),
        ("owner", &w.owner),
    ] {
        if let Some(v) = v {
            out.push_str(&format!("\n{k}: {v}"));
        }
    }
    if w.ace.is_some() {
        out.push_str("\nwith an ace (kept as written)");
    }
    for v in &w.verbatim {
        out.push_str(&format!("\nkept as written: {v}"));
    }
    out
}

fn equipment_name(catalog: Option<&ArmyCatalog>, id: &str) -> String {
    if id.is_empty() {
        return "(no equipment)".into();
    }
    catalog
        .and_then(|c| c.equipment(id))
        .map_or_else(|| display(None, id), |e| e.name.clone())
}

/// A 0–100 % field; `Some(fraction)` once the user finished changing it.
fn percent_field(ui: &mut Ui, id: Id, name: &str, current: f64) -> Option<f64> {
    let v = number_field(ui, id, name, current * 100.0, 0.0..=100.0, "%", 1)?;
    Some((v / 100.0 * 1000.0).round() / 1000.0)
}

/// A whole-number field.
fn count_field(
    ui: &mut Ui,
    id: Id,
    name: &str,
    current: f64,
    range: std::ops::RangeInclusive<f64>,
) -> Option<f64> {
    number_field(ui, id, name, current, range, "", 0).map(f64::round)
}

/// A number that commits when the user stops dragging or typing.
fn number_field(
    ui: &mut Ui,
    id: Id,
    name: &str,
    current: f64,
    range: std::ops::RangeInclusive<f64>,
    suffix: &str,
    decimals: usize,
) -> Option<f64> {
    let held: Option<f64> = ui.data(|d| d.get_temp(id));
    let mut v = held.unwrap_or(current);
    let r = ui.add(
        egui::DragValue::new(&mut v)
            .range(range)
            .suffix(suffix)
            .speed(0.5)
            .max_decimals(decimals),
    );
    let label = name.to_owned();
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::SpinButton, true, &label));
    if r.dragged() || r.has_focus() {
        ui.data_mut(|d| d.insert_temp(id, v));
        return None;
    }
    ui.data_mut(|d| d.remove::<f64>(id));
    let done = held.unwrap_or(v);
    ((done - current).abs() > 1e-9).then_some(done)
}
