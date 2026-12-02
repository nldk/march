//! The character editor: a character card drawn from the pack's template
//! (click the portrait to pick another or drop a PNG on the editor, click
//! the name to edit it, click a role to select it) and a side panel with
//! the rest: portrait, identity, roles (toggles with their settings and
//! traits), game start and where the character is used.
//!
//! Every frame reads the character from the document text; every gesture
//! becomes an `EditOp` (see `ops`), applied through the host after drawing.

use crate::host::CharacterHost;
use crate::model::{CharacterModel, RoleModel};
use crate::ops;
use crate::portrait::{self, import_png, import_png_bytes, mod_portraits, portrait_sprite};
use crate::style::{self, alpha, rgba};
use crate::traits::{ModTrait, TraitOption, TraitSource, trait_kind, trait_name, trait_options};
use egui::{
    Align, Align2, Color32, CornerRadius, FontId, Id, Key, Rect, RichText, Sense, Shadow, Stroke,
    StrokeKind, Ui, UiBuilder, pos2, vec2,
};
use march_edit::{DeclPath, EditOp};
use march_gamepack::GameData;
use march_gamepack::data::PackData;
use march_gamepack::visuals::{CharacterCardTemplate, RoleCard, RoleKind, Visuals};
use march_ir::construct::{ConstructSchema, FieldSchema};
use march_ir::types::Type;
use march_sema::CheckOutput;
use march_studio_event::fired_by::{FiredBy, fired_by};
use march_studio_inspector::model::source::{Doc, Schemas, SourceError};
use march_studio_ui::icons as icon;
use march_studio_ui::{PickKind, PickRequest, Picked};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

/// The portrait picker while open.
#[derive(Debug, Default)]
struct PortraitPicker {
    search: String,
    /// A PNG path typed to import.
    path: String,
}

/// The trait picker while open: for which role and list field.
#[derive(Debug)]
struct TraitPicker {
    role: DeclPath,
    field: String,
    search: String,
    custom: String,
}

/// Result of one frame.
#[derive(Default)]
struct Out {
    ops: Vec<EditOp>,
    select: Option<DeclPath>,
    picks: Vec<PickRequest>,
    /// Files to import as the portrait (dropped or typed).
    import: Option<Import>,
}

enum Import {
    Path(PathBuf),
    Bytes(String, Arc<[u8]>),
}

/// Used-in list for one check result.
struct UsedCache {
    check: Arc<CheckOutput>,
    list: Vec<FiredBy>,
}

pub struct CharacterView {
    pub decl: DeclPath,
    /// Name being edited on the card.
    editing_name: Option<(String, bool)>,
    portrait_picker: Option<PortraitPicker>,
    trait_picker: Option<TraitPicker>,
    /// Game portraits (loaded when the picker first opens).
    catalog: Option<Vec<String>>,
    /// Text inputs of the side panel while typed in.
    buffers: HashMap<String, String>,
    used: Option<UsedCache>,
    /// Last import problem, shown in the portrait section.
    import_error: Option<String>,
}

/// A card without game art, for packs without a character template. Its
/// roles are filled from the construct's children at draw time.
pub fn generic_template() -> CharacterCardTemplate {
    CharacterCardTemplate {
        width: 480.0,
        height: 220.0,
        portrait: [132.0, 176.0],
        construct: "character".into(),
        name_field: "name".into(),
        portrait_field: "portrait".into(),
        portrait_icons: None,
        roles: Vec::new(),
        paper: [52, 52, 56, 255],
        ink: [232, 232, 236, 255],
        border: [120, 124, 136, 255],
        chip: [70, 72, 80, 255],
    }
}

/// Role cards from the schema: every child construct, its Int and Enum
/// fields as the summary, its first list field as the traits.
fn roles_from_schema(character: &ConstructSchema, schemas: &Schemas) -> Vec<RoleCard> {
    character
        .children
        .iter()
        .map(|c| {
            let s = schemas.get(&c.keyword);
            let fields = s.map(|s| s.fields.as_slice()).unwrap_or_default();
            RoleCard {
                keyword: c.keyword.clone(),
                label: humanize(&c.keyword),
                kind: RoleKind::Other,
                summary: fields
                    .iter()
                    .filter(|f| matches!(f.ty, Type::Int(_) | Type::Enum(_)))
                    .take(3)
                    .map(|f| f.name.clone())
                    .collect(),
                traits_field: fields
                    .iter()
                    .find(|f| matches!(f.ty, Type::List(_)))
                    .map(|f| f.name.clone()),
            }
        })
        .collect()
}

/// `fieldMarshal` → "Field marshal", `politicalAdvisor` → "Political advisor".
pub fn humanize(name: &str) -> String {
    let mut out = String::new();
    for (i, c) in name.chars().enumerate() {
        if c == '_' {
            out.push(' ');
        } else if c.is_uppercase() && i > 0 {
            out.push(' ');
            out.extend(c.to_lowercase());
        } else if i == 0 {
            out.extend(c.to_uppercase());
        } else {
            out.push(c);
        }
    }
    match out.strip_prefix("Ai ") {
        Some(rest) => format!("AI {rest}"),
        None => out,
    }
}

fn role_glyph(kind: RoleKind) -> &'static str {
    match kind {
        RoleKind::Leader => icon::CROWN,
        RoleKind::Advisor => icon::IDENTIFICATION_BADGE,
        RoleKind::Army => icon::SHIELD_STAR,
        RoleKind::Navy => icon::ANCHOR,
        RoleKind::Other => icon::USER,
    }
}

/// Values offered for an enum field: the pack's enum values, then the
/// game's objects of its kind.
fn enum_choices(data: &PackData, game: Option<&GameData>, e: &str) -> Vec<(String, String)> {
    let Some(def) = data.enums.iter().find(|d| d.name == e) else {
        return Vec::new();
    };
    let mut out: Vec<(String, String)> = def
        .values
        .iter()
        .map(|(m, _)| (m.clone(), humanize(m)))
        .collect();
    if let (Some(kind), Some(game)) = (&def.objects, game)
        && let Some(list) = game.objects.get(kind)
    {
        out.extend(list.iter().map(|o| {
            let name = if o.name.is_empty() || o.name == o.id {
                crate::traits::humanize_id(&o.id)
            } else {
                o.name.clone()
            };
            (o.id.clone(), name)
        }));
    }
    out
}

/// What the card says for a role's summary field.
fn summary_part(
    field: &FieldSchema,
    value: &str,
    data: &PackData,
    game: Option<&GameData>,
) -> String {
    match &field.ty {
        Type::Enum(e) => enum_choices(data, game, e)
            .into_iter()
            .find(|(v, _)| v == value)
            .map_or_else(|| humanize(value), |(_, n)| n),
        _ => format!("{} {value}", humanize(&field.name)),
    }
}

/// The mod's own traits: top-level declarations whose reference kind
/// (`defines`) a pack enum takes (`[[enum]] declared`), one entry per such
/// enum whose `values` include the declaration's deciding field (`kind =
/// countryLeader`: as written, read through `field`, else the schema's
/// default). The enum is the trait list type of the roles that take it.
pub fn mod_traits(
    decls: &[march_edit::DeclInfo],
    schemas: &Schemas,
    data: &PackData,
    field: impl Fn(&march_edit::DeclInfo, &str) -> Option<String>,
) -> Vec<ModTrait> {
    let mut out = Vec::new();
    for d in decls.iter().filter(|d| d.path.segments.len() == 1) {
        let Some(schema) = schemas.get(&d.keyword) else {
            continue;
        };
        let Some(kind) = &schema.defines else {
            continue;
        };
        for e in &data.enums {
            let Some(declared) = e.declared.as_ref().filter(|x| &x.kind == kind) else {
                continue;
            };
            let value = field(d, &declared.field).or_else(|| {
                schema
                    .fields
                    .iter()
                    .find(|f| f.name == declared.field)?
                    .default
                    .clone()
            });
            if value.is_some_and(|v| declared.values.contains(&v)) {
                out.push(ModTrait {
                    name: d.name.clone(),
                    kind: e.name.clone(),
                    roles: Vec::new(),
                });
            }
        }
    }
    out
}

/// Everything one frame draws from.
struct Frame<'a> {
    model: &'a CharacterModel,
    doc: &'a Doc,
    t: &'a CharacterCardTemplate,
    roles: &'a [RoleCard],
    schemas: &'a Schemas,
    data: &'a PackData,
    game: Option<&'a GameData>,
    mod_traits: &'a [ModTrait],
    root: Option<PathBuf>,
    text: &'a str,
}

impl Frame<'_> {
    fn schema(&self, keyword: &str) -> Option<&ConstructSchema> {
        self.schemas.get(keyword)
    }

    fn field_default(&self, keyword: &str, field: &str) -> Option<String> {
        self.schema(keyword)?
            .fields
            .iter()
            .find(|f| f.name == field)?
            .default
            .clone()
    }

    /// The portrait value as written, else its default.
    fn portrait_value(&self) -> String {
        self.model
            .field(&self.t.portrait_field)
            .map(str::to_owned)
            .or_else(|| self.field_default(&self.model.keyword, &self.t.portrait_field))
            .unwrap_or_default()
    }

    fn traits_for(&self, role: &str, field: &str) -> Vec<TraitOption> {
        let Some(kind) = self.schema(role).and_then(|s| trait_kind(s, field)) else {
            return Vec::new();
        };
        trait_options(role, &kind, self.data, self.game, self.mod_traits)
    }

    /// Values for the fields a new role needs (no default): the first
    /// value its type offers.
    fn required(&self, keyword: &str) -> Vec<(String, String)> {
        let Some(s) = self.schema(keyword) else {
            return Vec::new();
        };
        s.fields
            .iter()
            .filter(|f| f.default.is_none())
            .map(|f| {
                let v = match &f.ty {
                    Type::Enum(e) => enum_choices(self.data, self.game, e)
                        .into_iter()
                        .next()
                        .map_or_else(|| "todo".to_owned(), |(v, _)| v),
                    Type::Int(_) | Type::Fixed(_) => "1".to_owned(),
                    Type::Bool => "false".to_owned(),
                    Type::String => "\"\"".to_owned(),
                    Type::List(_) => "[]".to_owned(),
                    _ => "todo".to_owned(),
                };
                (f.name.clone(), v)
            })
            .collect()
    }
}

impl CharacterView {
    fn id(&self) -> Id {
        Id::unique(("march-studio-character", &self.decl))
    }

    pub fn new(decl: DeclPath) -> Self {
        CharacterView {
            decl,
            editing_name: None,
            portrait_picker: None,
            trait_picker: None,
            catalog: None,
            buffers: HashMap::new(),
            used: None,
            import_error: None,
        }
    }

    /// Draws the editor against any host (the Studio, or a test fake).
    pub fn ui_with(&mut self, ui: &mut Ui, host: &mut dyn CharacterHost) {
        let keyword = self
            .decl
            .segments
            .first()
            .map(|s| s.0.clone())
            .unwrap_or_default();
        let t = host
            .pack()
            .and_then(|p| p.visuals())
            .and_then(|v| v.character_card())
            .filter(|t| t.construct == keyword)
            .cloned()
            .unwrap_or_else(generic_template);
        let Some(text) = host.source(&self.decl.file) else {
            empty_state(
                ui,
                icon::FILE_DASHED,
                "File not open",
                &format!("{} is not part of this project.", self.decl.file.display()),
            );
            return;
        };
        let schemas = host.schemas();
        let (model, doc) = match CharacterModel::read(&text, &self.decl, &schemas)
            .and_then(|m| Ok((m, Doc::parse_with(&text, &schemas)?)))
        {
            Ok(x) => x,
            Err(SourceError::Broken(m)) => {
                empty_state(
                    ui,
                    icon::WARNING_CIRCLE,
                    "Fix the syntax error first",
                    &format!("The file does not parse: {m}"),
                );
                return;
            }
            Err(SourceError::NotFound) => {
                empty_state(
                    ui,
                    icon::QUESTION,
                    "Character not found",
                    "It was renamed or removed. Pick it again in the Hierarchy.",
                );
                return;
            }
        };
        let roles = if t.roles.is_empty() {
            schemas
                .get(&model.keyword)
                .map(|s| roles_from_schema(s, &schemas))
                .unwrap_or_default()
        } else {
            t.roles.clone()
        };
        let game = host.game();
        let check = host.check();
        let empty = PackData::default();
        let data = host.pack().map(|p| p.data().clone()).unwrap_or(empty);
        let docs = std::cell::RefCell::new(HashMap::new());
        let mods = mod_traits(&host.decls(), &schemas, &data, |d, name| {
            let mut docs = docs.borrow_mut();
            let doc = docs
                .entry(d.path.file.clone())
                .or_insert_with(|| {
                    let text = host.source(&d.path.file)?;
                    Doc::parse_with(&text, &schemas).ok()
                })
                .clone()?;
            let view = doc.view(&d.path, &schemas).ok()?;
            view.fields
                .into_iter()
                .find(|(k, _)| k == name)
                .map(|(_, v)| v)
        });
        let f = Frame {
            model: &model,
            doc: &doc,
            t: &t,
            roles: &roles,
            schemas: &schemas,
            data: &data,
            game: game.as_deref(),
            mod_traits: &mods,
            root: host.project_root(),
            text: &text,
        };
        let mut out = Out::default();

        let full = ui.available_rect_before_wrap();
        let side_w = (full.width() * 0.42)
            .clamp(320.0, 420.0)
            .min(full.width() * 0.55);
        let left = Rect::from_min_max(full.min, pos2(full.max.x - side_w - 1.0, full.max.y));
        let right = Rect::from_min_max(pos2(full.max.x - side_w, full.min.y), full.max);
        ui.painter().vline(
            right.left() - 1.0,
            full.y_range(),
            ui.visuals().widgets.noninteractive.bg_stroke,
        );
        ui.scope_builder(UiBuilder::new().max_rect(left), |ui| {
            egui::ScrollArea::both()
                .id_salt("character-preview")
                .auto_shrink(false)
                .show(ui, |ui| self.preview(ui, host, &f, &mut out));
        });
        ui.scope_builder(UiBuilder::new().max_rect(right), |ui| {
            egui::ScrollArea::vertical()
                .id_salt("character-side")
                .auto_shrink(false)
                .show(ui, |ui| {
                    egui::Frame::new()
                        .inner_margin(egui::Margin::same(12))
                        .show(ui, |ui| self.side_panel(ui, host, &f, &check, &mut out));
                });
        });
        ui.allocate_rect(full, Sense::hover());
        self.portrait_modal(ui, host, &f, &mut out);
        self.trait_modal(ui, &f, &mut out);
        self.take_drops(ui, full, &f, &mut out);

        if let Some(import) = out.import.take() {
            self.import(host, &f, import, &mut out);
        }
        for op in out.ops {
            host.apply(op);
        }
        for req in out.picks {
            host.request_pick(req);
        }
        if let Some(d) = out.select {
            host.select(d);
        }
    }

    /// A PNG dropped anywhere on the editor becomes the portrait.
    fn take_drops(&mut self, ui: &Ui, full: Rect, f: &Frame, out: &mut Out) {
        if f.t.portrait_icons.is_none() {
            return;
        }
        let (dropped, pointer) = ui
            .ctx()
            .input(|i| (i.raw.dropped_files.clone(), i.pointer.hover_pos()));
        if dropped.is_empty() || pointer.is_some_and(|p| !full.contains(p)) {
            return;
        }
        let Some(file) = dropped.into_iter().next() else {
            return;
        };
        let stem = file
            .path()
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("portrait")
            .to_owned();
        out.import = Some(match file.bytes() {
            Ok(b) => Import::Bytes(stem, b.into()),
            Err(_) => Import::Path(file.path().to_owned()),
        });
    }

    fn import(&mut self, host: &mut dyn CharacterHost, f: &Frame, import: Import, out: &mut Out) {
        let (Some(dir), Some(root)) = (&f.t.portrait_icons, &f.root) else {
            return;
        };
        let result = match &import {
            Import::Path(p) => import_png(root, dir, p),
            Import::Bytes(stem, bytes) => import_png_bytes(root, dir, stem, bytes),
        };
        match result {
            Ok(key) => {
                self.import_error = None;
                self.portrait_picker = None;
                let default = f.field_default(&f.model.keyword, &f.t.portrait_field);
                out.ops.push(ops::set_portrait(
                    f.model,
                    &f.t.portrait_field,
                    &key,
                    default.as_deref(),
                ));
            }
            Err(e) => {
                let msg = format!("Could not use that image as a portrait: {e}");
                self.import_error = Some(msg.clone());
                host.error(msg);
            }
        }
    }

    // ----------------------------------------------------------------- preview

    fn preview(&mut self, ui: &mut Ui, host: &mut dyn CharacterHost, f: &Frame, out: &mut Out) {
        let avail = ui.available_width();
        ui.add_space(16.0);
        ui.horizontal(|ui| {
            ui.add_space(24.0);
            ui.label(
                RichText::new(format!("{}  CHARACTER", icon::USER))
                    .size(11.0)
                    .strong()
                    .extra_letter_spacing(1.0)
                    .color(style::accent(ui)),
            );
            ui.label(
                RichText::new(&f.model.id)
                    .font(FontId::monospace(12.0))
                    .color(style::weak(ui)),
            );
        });
        ui.add_space(10.0);
        let scale = ((avail - 64.0) / f.t.width).clamp(0.8, 1.45);
        ui.horizontal(|ui| {
            ui.add_space(((avail - f.t.width * scale) / 2.0).max(24.0));
            self.card(ui, host, f, scale, out);
        });
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            ui.add_space(24.0);
            style::hint(
                ui,
                "Click the portrait to choose another (or drop a PNG on the editor), the name to rename, a role to select it.",
            );
        });
    }

    fn card(
        &mut self,
        ui: &mut Ui,
        host: &mut dyn CharacterHost,
        f: &Frame,
        s: f32,
        out: &mut Out,
    ) {
        let t = f.t;
        let (paper, ink, border, chip) = (rgba(t.paper), rgba(t.ink), rgba(t.border), rgba(t.chip));
        // Whole pixels everywhere: the card scales without blurry edges.
        let px = |v: f32| (v * s).round();
        let margin = px(12.0);
        egui::Frame::new()
            .fill(paper)
            .stroke(Stroke::new(1.5, border))
            .corner_radius(CornerRadius::same(3))
            .inner_margin(egui::Margin::same(margin as i8))
            .shadow(Shadow {
                offset: [0, 6],
                blur: 18,
                spread: 0,
                color: Color32::from_black_alpha(110),
            })
            .show(ui, |ui| {
                ui.set_width(px(t.width) - 2.0 * margin);
                ui.set_min_height(px(t.height) - 2.0 * margin);
                // Inner trim, like the game's brass edge.
                let r = ui.max_rect().expand(px(6.0));
                ui.painter().rect_stroke(
                    r,
                    CornerRadius::same(2),
                    Stroke::new(1.0, alpha(border, 90)),
                    StrokeKind::Inside,
                );
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = px(14.0);
                    self.portrait_slot(ui, host, f, s, out);
                    ui.vertical(|ui| {
                        ui.set_max_width(ui.available_width());
                        ui.spacing_mut().item_spacing.y = px(4.0);
                        self.name_slot(ui, f, s, ink, border, out);
                        // Country and gender.
                        let mut sub = Vec::new();
                        if let Some(tag) = &f.model.for_target {
                            sub.push(match host.country_name(tag) {
                                Some(n) => format!("{n} ({tag})"),
                                None => tag.clone(),
                            });
                        } else {
                            sub.push("No country".to_owned());
                        }
                        if let Some(g) = f.model.field("gender") {
                            sub.push(humanize(g));
                        }
                        ui.label(
                            RichText::new(sub.join("  ·  "))
                                .size(px(13.0))
                                .color(alpha(ink, 170)),
                        );
                        let line_w = ui.available_width().round();
                        let (r, _) = ui.allocate_exact_size(vec2(line_w, px(10.0)), Sense::hover());
                        ui.painter().hline(
                            r.x_range(),
                            r.center().y,
                            Stroke::new(1.0, alpha(border, 120)),
                        );
                        let mut any = false;
                        for card in f.roles {
                            for role in f.model.roles_of(&card.keyword) {
                                any = true;
                                self.role_line(ui, f, card, role, s, (ink, border, chip), out);
                            }
                        }
                        if !any {
                            ui.label(
                                RichText::new("No roles yet: add one on the right.")
                                    .italics()
                                    .size(px(13.0))
                                    .color(alpha(ink, 140)),
                            );
                        }
                    });
                });
            });
    }

    fn portrait_slot(
        &mut self,
        ui: &mut Ui,
        host: &mut dyn CharacterHost,
        f: &Frame,
        s: f32,
        _out: &mut Out,
    ) {
        let t = f.t;
        let size = (vec2(t.portrait[0], t.portrait[1]) * s).round();
        let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Change portrait"));
        let value = f.portrait_value();
        let visuals: Option<&dyn Visuals> = host.pack().and_then(|p| p.visuals());
        let sprite = portrait_sprite(
            &value,
            f.root.as_deref().unwrap_or(std::path::Path::new("")),
            t.portrait_icons.as_deref(),
            visuals,
            &t.construct,
            &t.portrait_field,
        );
        let border = rgba(t.border);
        let ink = rgba(t.ink);
        let tex = (!value.is_empty())
            .then(|| host.sprite(ui.ctx(), &sprite))
            .flatten();
        let painter = ui.painter();
        match &tex {
            Some(tex) => {
                painter.image(
                    tex.id(),
                    rect,
                    Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                    Color32::WHITE,
                );
            }
            None => {
                let default = f.field_default(&f.model.keyword, &t.portrait_field);
                let label = if value.is_empty() || Some(&value) == default.as_ref() {
                    "No portrait"
                } else {
                    "Portrait not found"
                };
                draw_placeholder(painter, rect, rgba(t.paper), ink, s, label)
            }
        }
        painter.rect_stroke(
            rect,
            CornerRadius::ZERO,
            Stroke::new(1.0, border),
            StrokeKind::Outside,
        );
        // Hover: "Change"; files dragged over the editor: "Drop".
        let dragging =
            ui.ctx().input(|i| !i.raw.hovered_files.is_empty()) && t.portrait_icons.is_some();
        let h = ui
            .ctx()
            .animate_bool_responsive(resp.id, resp.hovered() || dragging);
        if h > 0.0 {
            painter.rect_filled(
                rect,
                CornerRadius::ZERO,
                Color32::from_black_alpha((140.0 * h) as u8),
            );
            let (glyph, label) = if dragging {
                (icon::DOWNLOAD_SIMPLE, "Drop PNG")
            } else {
                (icon::IMAGE, "Change")
            };
            let c = alpha(Color32::WHITE, (255.0 * h) as u8);
            painter.text(
                rect.center() - vec2(0.0, 10.0 * s),
                Align2::CENTER_CENTER,
                glyph,
                FontId::proportional(26.0 * s),
                c,
            );
            painter.text(
                rect.center() + vec2(0.0, 16.0 * s),
                Align2::CENTER_CENTER,
                label,
                FontId::proportional(13.0 * s),
                c,
            );
            if dragging {
                style::dashed_rect(ui, rect.shrink(4.0), Stroke::new(1.5, style::accent(ui)));
            }
        }
        let tip = if tex.is_some() {
            format!("Portrait {value}: click to change")
        } else if value.is_empty() {
            "No portrait: click to choose one".to_owned()
        } else {
            format!("{value} was not found (no game folder, or not built yet): click to change")
        };
        if resp.on_hover_text(tip).clicked() {
            self.portrait_picker = Some(PortraitPicker::default());
        }
    }

    fn name_slot(
        &mut self,
        ui: &mut Ui,
        f: &Frame,
        s: f32,
        ink: Color32,
        border: Color32,
        out: &mut Out,
    ) {
        let field = &f.t.name_field;
        let current = f.model.text(field);
        let font = style::heading_font(ui, (24.0 * s).round());
        let id = self.id().with("name-edit");
        if let Some((buf, started)) = &mut self.editing_name {
            let r = ui.add(
                egui::TextEdit::singleline(buf)
                    .id(id)
                    .font(font)
                    .text_color(ink)
                    .frame(egui::Frame::NONE)
                    .desired_width(ui.available_width()),
            );
            if !*started {
                r.request_focus();
                *started = true;
            }
            ui.painter()
                .hline(r.rect.x_range(), r.rect.bottom(), Stroke::new(1.0, border));
            let cancel = ui.input(|i| i.key_pressed(Key::Escape));
            if cancel {
                self.editing_name = None;
            } else if r.lost_focus() {
                let text = buf.clone();
                self.editing_name = None;
                if Some(&text) != current.as_ref()
                    && let Some(op) = ops::set_text(f.model, field, &text)
                {
                    out.ops.push(op);
                }
            }
            return;
        }
        let (shown, missing) = match (&current, f.model.field(field)) {
            (Some(t), _) if !t.is_empty() => (t.clone(), false),
            (_, Some(code)) => (code.to_owned(), false),
            _ => (f.model.id.clone(), true),
        };
        let text =
            RichText::new(&shown)
                .font(font)
                .color(if missing { alpha(ink, 120) } else { ink });
        let r = ui
            .add(egui::Label::new(text).sense(Sense::click()))
            .on_hover_cursor(egui::CursorIcon::Text)
            .on_hover_text("Click to rename");
        if r.hovered() {
            ui.painter().hline(
                r.rect.x_range(),
                r.rect.bottom(),
                Stroke::new(1.0, alpha(border, 160)),
            );
        }
        if r.clicked() && current.is_some() || r.clicked() && f.model.field(field).is_none() {
            self.editing_name = Some((current.unwrap_or_default(), false));
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn role_line(
        &mut self,
        ui: &mut Ui,
        f: &Frame,
        card: &RoleCard,
        role: &RoleModel,
        s: f32,
        (ink, border, chip): (Color32, Color32, Color32),
        out: &mut Out,
    ) {
        let px = |v: f32| (v * s).round();
        let schema = f.schema(&card.keyword);
        let mut parts = Vec::new();
        for name in &card.summary {
            let Some(fs) = schema.and_then(|s| s.fields.iter().find(|x| &x.name == name)) else {
                continue;
            };
            let value = role
                .field(name)
                .map(str::to_owned)
                .or_else(|| fs.default.clone());
            if let Some(v) = value {
                parts.push(summary_part(fs, &v, f.data, f.game));
            }
        }
        // Hover fill behind the line (painted once its size is known).
        let bg = ui.painter().add(egui::Shape::Noop);
        // Glyph, then everything else with a hanging indent.
        let inner = ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = px(6.0);
            let (g, _) = ui.allocate_exact_size(vec2(px(16.0), px(20.0)), Sense::hover());
            ui.painter().text(
                g.center(),
                Align2::CENTER_CENTER,
                role_glyph(card.kind),
                FontId::proportional(px(15.0)),
                border,
            );
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = px(4.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = px(6.0);
                    ui.label(
                        RichText::new(&card.label)
                            .size(px(15.0))
                            .strong()
                            .color(ink),
                    );
                    for (i, p) in parts.iter().enumerate() {
                        if i > 0 {
                            ui.label(RichText::new("·").size(px(13.0)).color(alpha(ink, 120)));
                        }
                        ui.label(RichText::new(p).size(px(13.0)).color(alpha(ink, 175)));
                    }
                });
                // Trait chips.
                if let Some(field) = &card.traits_field {
                    let traits = role.list(field);
                    if !traits.is_empty() {
                        let options = f.traits_for(&card.keyword, field);
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = vec2(px(4.0), px(4.0));
                            for id in &traits {
                                let name = trait_name(&options, id);
                                style::tag(
                                    ui,
                                    &name,
                                    id,
                                    px(12.0),
                                    (chip, alpha(border, 120), ink),
                                    None,
                                );
                            }
                        });
                    }
                }
            });
        });
        let rect = inner.response.rect;
        let resp = ui
            .interact(rect, self.id().with(("role", &role.path)), Sense::click())
            .on_hover_text(format!("Select the {} role", card.label.to_lowercase()));
        let h = ui.ctx().animate_bool_responsive(resp.id, resp.hovered());
        if h > 0.0 {
            ui.painter().set(
                bg,
                egui::Shape::rect_filled(
                    rect.expand(3.0),
                    CornerRadius::same(2),
                    alpha(border, (30.0 * h) as u8),
                ),
            );
        }
        if resp.clicked() {
            out.select = Some(role.path.clone());
        }
        ui.add_space(px(4.0));
    }

    // -------------------------------------------------------------- side panel

    fn side_panel(
        &mut self,
        ui: &mut Ui,
        host: &mut dyn CharacterHost,
        f: &Frame,
        check: &Option<Arc<CheckOutput>>,
        out: &mut Out,
    ) {
        ui.spacing_mut().item_spacing.y = 6.0;
        self.portrait_section(ui, host, f);
        ui.add_space(4.0);
        self.identity_section(ui, host, f, out);
        ui.add_space(4.0);
        self.roles_section(ui, host, f, out);
        ui.add_space(4.0);
        self.start_section(ui, host, f, out);
        ui.add_space(4.0);
        self.used_section(ui, host, f, check, out);
    }

    fn portrait_section(&mut self, ui: &mut Ui, host: &mut dyn CharacterHost, f: &Frame) {
        let t = f.t;
        style::section(ui, icon::IMAGE, "Portrait", None, |ui| {
            let value = f.portrait_value();
            let visuals: Option<&dyn Visuals> = host.pack().and_then(|p| p.visuals());
            let root = f.root.clone().unwrap_or_default();
            let sprite = portrait_sprite(
                &value,
                &root,
                t.portrait_icons.as_deref(),
                visuals,
                &t.construct,
                &t.portrait_field,
            );
            let is_mod = sprite.starts_with("icons/");
            let tex = host.sprite(ui.ctx(), &sprite);
            ui.horizontal(|ui| {
                let size = vec2(52.0, 52.0 * t.portrait[1] / t.portrait[0].max(1.0));
                let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
                match &tex {
                    Some(tex) => {
                        ui.painter().image(
                            tex.id(),
                            rect,
                            Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                            Color32::WHITE,
                        );
                    }
                    None => {
                        draw_placeholder(ui.painter(), rect, rgba(t.paper), rgba(t.ink), 0.45, "")
                    }
                }
                ui.painter().rect_stroke(
                    rect,
                    CornerRadius::ZERO,
                    Stroke::new(1.0, ui.visuals().widgets.noninteractive.bg_stroke.color),
                    StrokeKind::Outside,
                );
                ui.vertical(|ui| {
                    ui.label(RichText::new(&value).font(FontId::monospace(12.5)));
                    let theme = march_studio_ui::Theme::current(ui.ctx());
                    let (status, color) = match (&tex, is_mod) {
                        (Some(_), true) => ("Your image", theme.palette.accent),
                        (Some(_), false) => ("Game portrait", theme.palette.text_weak),
                        (None, _) if value.is_empty() => ("No portrait", theme.palette.warning),
                        (None, _) => ("Not found", theme.palette.warning),
                    };
                    ui.label(RichText::new(status).size(12.0).strong().color(color))
                        .on_hover_text(if tex.is_some() {
                            sprite.clone()
                        } else {
                            format!("{sprite} could not be loaded: the card shows a placeholder")
                        });
                    ui.horizontal(|ui| {
                        if ui.button(format!("{}  Choose…", icon::IMAGES)).clicked() {
                            self.portrait_picker = Some(PortraitPicker::default());
                        }
                    });
                });
            });
            if let Some(dir) = &t.portrait_icons {
                style::hint(
                    ui,
                    &format!(
                        "Drop a PNG on the editor to use your own; it is copied to icons/{dir}/ (156 × 210 like the game's)."
                    ),
                );
            }
            if let Some(e) = &self.import_error {
                ui.label(
                    RichText::new(e)
                        .size(12.0)
                        .color(ui.visuals().error_fg_color),
                );
            }
        });
    }

    fn identity_section(
        &mut self,
        ui: &mut Ui,
        host: &mut dyn CharacterHost,
        f: &Frame,
        out: &mut Out,
    ) {
        let m = f.model;
        style::section(ui, icon::USER, "Character", None, |ui| {
            let name_field = f.t.name_field.clone();
            let current = m.text(&name_field).unwrap_or_default();
            style::row(ui, "Name", |ui, label| {
                if let Some(v) =
                    self.text_input(ui, "name", &current, "shown in game", 200.0, label)
                    && let Some(op) = ops::set_text(m, &name_field, &v)
                {
                    out.ops.push(op);
                }
            });
            let tag = m.for_target.clone().unwrap_or_default();
            style::row(ui, "Country", |ui, label| {
                let r =
                    style::icon_button(ui, icon::MAP_TRIFOLD, "Pick the country on the map", true);
                if r.clicked() {
                    let doc = Arc::new(Doc::parse(f.text).ok());
                    let model = m.clone();
                    out.picks.push(PickRequest {
                        kind: PickKind::Country,
                        current: (!tag.is_empty()).then(|| Picked::Country(tag.clone())),
                        constraint: None,
                        on_pick: Box::new(move |p| match (p, doc.as_ref()) {
                            (Picked::Country(t), Some(doc)) => {
                                ops::set_for(doc, &model, t).into_iter().collect()
                            }
                            _ => Vec::new(),
                        }),
                    });
                }
                if let Some(v) = self.text_input(ui, "for", &tag, "none, or e.g. BEL", 168.0, label)
                    && let Some(op) = ops::set_for(f.doc, m, &v)
                {
                    out.ops.push(op);
                }
            });
            if let Some(name) = m.for_target.as_deref().and_then(|t| host.country_name(t)) {
                style::hint(ui, &format!("A character of {name}."));
            }
            // Gender (an enum of the pack).
            if let Some(fs) = f
                .schema(&m.keyword)
                .and_then(|s| s.fields.iter().find(|x| x.name == "gender"))
                && let Type::Enum(e) = &fs.ty
            {
                let choices = enum_choices(f.data, f.game, e);
                let value = m
                    .field("gender")
                    .map(str::to_owned)
                    .or_else(|| fs.default.clone())
                    .unwrap_or_default();
                style::row(ui, "Gender", |ui, _| {
                    let mut v = value.clone();
                    let opts: Vec<(String, &str)> = choices
                        .iter()
                        .map(|(id, n)| (id.clone(), n.as_str()))
                        .collect();
                    if march_studio_ui::widgets::segmented(ui, &mut v, &opts).changed() {
                        out.ops
                            .push(ops::set_value(m, "gender", &v, fs.default.as_deref()));
                    }
                });
            }
        });
    }

    fn roles_section(
        &mut self,
        ui: &mut Ui,
        host: &mut dyn CharacterHost,
        f: &Frame,
        out: &mut Out,
    ) {
        let m = f.model;
        style::section(ui, icon::USERS_THREE, "Roles", None, |ui| {
            for card in f.roles {
                let instances: Vec<&RoleModel> = m.roles_of(&card.keyword).collect();
                let mut on = !instances.is_empty();
                let many = f
                    .schema(&m.keyword)
                    .and_then(|s| s.children.iter().find(|c| c.keyword == card.keyword))
                    .is_some_and(|c| c.many);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(role_glyph(card.kind))
                            .size(15.0)
                            .color(if on {
                                style::accent(ui)
                            } else {
                                style::weak(ui)
                            }),
                    );
                    let r = march_studio_ui::widgets::toggle_switch(ui, &mut on, &card.label);
                    if r.changed() {
                        let required = f.required(&card.keyword);
                        out.ops
                            .extend(ops::toggle_role(f.doc, m, &card.keyword, on, &required));
                    }
                });
                for (i, role) in instances.iter().enumerate() {
                    self.role_settings(ui, host, f, card, role, i, instances.len(), out);
                }
                if many && !instances.is_empty() {
                    ui.horizontal(|ui| {
                        ui.add_space(28.0);
                        let text = RichText::new(format!(
                            "{}  Another {}",
                            icon::PLUS,
                            card.label.to_lowercase()
                        ))
                        .size(12.0)
                        .color(style::weak(ui));
                        if ui
                            .add(egui::Button::new(text).frame_when_inactive(false))
                            .clicked()
                        {
                            let required = f.required(&card.keyword);
                            out.ops.push(ops::add_role(m, &card.keyword, &required));
                        }
                    });
                }
            }
            if f.roles.is_empty() {
                style::hint(ui, "This kind of character has no roles.");
            }
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn role_settings(
        &mut self,
        ui: &mut Ui,
        host: &mut dyn CharacterHost,
        f: &Frame,
        card: &RoleCard,
        role: &RoleModel,
        index: usize,
        count: usize,
        out: &mut Out,
    ) {
        let schema = f.schema(&card.keyword).cloned();
        let visuals = ui.visuals().clone();
        egui::Frame::new()
            .fill(visuals.extreme_bg_color)
            .stroke(Stroke::new(1.0, alpha(style::accent(ui), 60)))
            .corner_radius(visuals.widgets.inactive.corner_radius)
            .inner_margin(egui::Margin {
                left: 10,
                right: 8,
                top: 6,
                bottom: 8,
            })
            .outer_margin(egui::Margin {
                left: 24,
                right: 0,
                top: 0,
                bottom: 4,
            })
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                if count > 1 {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!("{} {}", card.label, index + 1))
                                .strong()
                                .size(12.5),
                        );
                        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                            let label =
                                format!("Remove {} {}", card.label.to_lowercase(), index + 1);
                            if style::icon_button(ui, icon::TRASH, &label, true).clicked()
                                && let Some(op) = ops::remove_role(f.doc, role)
                            {
                                out.ops.push(op);
                            }
                        });
                    });
                }
                let Some(schema) = &schema else {
                    style::checking(ui);
                    return;
                };
                let key = format!("{}/{}", card.keyword, index);
                // Numbers in a compact grid; the rest one per row.
                let ints: Vec<&FieldSchema> = schema
                    .fields
                    .iter()
                    .filter(|x| matches!(x.ty, Type::Int(_)))
                    .collect();
                for fs in schema
                    .fields
                    .iter()
                    .filter(|x| !matches!(x.ty, Type::Int(_) | Type::List(_)))
                {
                    self.role_field(ui, f, role, schema, fs, &key, out);
                }
                if !ints.is_empty() {
                    egui::Grid::new(self.id().with(("ints", &role.path)))
                        .num_columns(4)
                        .spacing(vec2(8.0, 4.0))
                        .show(ui, |ui| {
                            for (i, fs) in ints.iter().enumerate() {
                                let label = ui.label(humanize(&fs.name)).id;
                                let current = role
                                    .field(&fs.name)
                                    .map(str::to_owned)
                                    .or_else(|| fs.default.clone())
                                    .and_then(|v| v.trim().parse::<i64>().ok())
                                    .unwrap_or(0);
                                let k = format!("{key}/{}", fs.name);
                                if let Some(v) = self.int_input(ui, &k, current, label)
                                    && let Some(op) = ops::set_role_field(
                                        f.doc,
                                        role,
                                        Some(schema),
                                        &fs.name,
                                        Some(&v.to_string()),
                                    )
                                {
                                    out.ops.push(op);
                                }
                                if i % 2 == 1 {
                                    ui.end_row();
                                }
                            }
                        });
                }
                if let Some(field) = &card.traits_field {
                    ui.add_space(4.0);
                    self.traits_editor(ui, f, card, role, schema, field, out);
                }
                // Conditions and effects (advisors), folded away.
                if !schema.clauses.is_empty() || !schema.blocks.is_empty() {
                    ui.add_space(2.0);
                    egui::CollapsingHeader::new(RichText::new("Conditions and effects").size(12.5))
                        .id_salt(self.id().with(("more", &role.path)))
                        .show(ui, |ui| {
                            for c in &schema.clauses {
                                ui.label(RichText::new(humanize(&c.name)).strong().size(12.5));
                                let src = role.clauses.get(&c.name).cloned().unwrap_or_default();
                                host.condition_list(ui, &role.path, &c.name, &src);
                                ui.add_space(4.0);
                            }
                            for b in &schema.blocks {
                                ui.label(RichText::new(humanize(&b.name)).strong().size(12.5));
                                host.effect_list(ui, &role.path, &b.name, "");
                                ui.add_space(4.0);
                            }
                        });
                }
            });
    }

    /// One non-grid field of a role.
    #[allow(clippy::too_many_arguments)]
    fn role_field(
        &mut self,
        ui: &mut Ui,
        f: &Frame,
        role: &RoleModel,
        schema: &ConstructSchema,
        fs: &FieldSchema,
        key: &str,
        out: &mut Out,
    ) {
        let current = role
            .field(&fs.name)
            .map(str::to_owned)
            .or_else(|| fs.default.clone())
            .unwrap_or_default();
        let label = humanize(&fs.name);
        let k = format!("{key}/{}", fs.name);
        let set = |out: &mut Out, v: &str| {
            if let Some(op) = ops::set_role_field(f.doc, role, Some(schema), &fs.name, Some(v)) {
                out.ops.push(op);
            }
        };
        style::row(ui, &label, |ui, label_id| match &fs.ty {
            Type::Enum(e) => {
                let choices = enum_choices(f.data, f.game, e);
                if choices.is_empty() {
                    if let Some(v) = self.text_input(ui, &k, &current, e, 170.0, label_id) {
                        set(out, &v);
                    }
                    return;
                }
                let shown = choices
                    .iter()
                    .find(|(v, _)| *v == current)
                    .map_or_else(|| current.clone(), |(_, n)| n.clone());
                let mut picked = None;
                egui::ComboBox::from_id_salt(self.id().with(("enum", &role.path, &fs.name)))
                    .selected_text(shown)
                    .width(170.0)
                    .height(320.0)
                    .show_ui(ui, |ui| {
                        for (v, n) in &choices {
                            if ui
                                .selectable_label(*v == current, n)
                                .on_hover_text(v)
                                .clicked()
                            {
                                picked = Some(v.clone());
                            }
                        }
                    })
                    .response
                    .labelled_by(label_id);
                if let Some(v) = picked
                    && v != current
                {
                    set(out, &v);
                }
            }
            Type::Int(_) => {
                let n = current.trim().parse::<i64>().unwrap_or(0);
                if let Some(v) = self.int_input(ui, &k, n, label_id) {
                    set(out, &v.to_string());
                }
            }
            Type::Bool => {
                let mut on = current.trim() == "true";
                if march_studio_ui::widgets::toggle_switch(ui, &mut on, &label).changed() {
                    set(out, if on { "true" } else { "false" });
                }
            }
            _ => {
                if let Some(v) = self.text_input(ui, &k, &current, "", 170.0, label_id) {
                    set(out, &v);
                }
            }
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn traits_editor(
        &mut self,
        ui: &mut Ui,
        f: &Frame,
        card: &RoleCard,
        role: &RoleModel,
        schema: &ConstructSchema,
        field: &str,
        out: &mut Out,
    ) {
        let traits = role.list(field);
        let options = f.traits_for(&card.keyword, field);
        ui.label(RichText::new("Traits").size(12.5).color(style::weak(ui)));
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
            for id in &traits {
                let name = trait_name(&options, id);
                if style::chip(ui, &name, id, &format!("Remove trait {name}"))
                    && let Some(op) = ops::remove_trait(f.doc, role, Some(schema), field, id)
                {
                    out.ops.push(op);
                }
            }
            let add = ui
                .add(egui::Button::new(
                    RichText::new(format!("{}  Add trait", icon::PLUS)).size(12.0),
                ))
                .on_hover_text(format!("Traits a {} can have", card.label.to_lowercase()));
            if add.clicked() {
                self.trait_picker = Some(TraitPicker {
                    role: role.path.clone(),
                    field: field.to_owned(),
                    search: String::new(),
                    custom: String::new(),
                });
            }
        });
    }

    fn start_section(
        &mut self,
        ui: &mut Ui,
        host: &mut dyn CharacterHost,
        f: &Frame,
        out: &mut Out,
    ) {
        let m = f.model;
        let schema = f.schema(&m.keyword);
        let has = |name: &str| schema.is_some_and(|s| s.fields.iter().any(|x| x.name == name));
        if !has("recruitAtStart") {
            return;
        }
        style::section(ui, icon::CALENDAR, "At game start", None, |ui| {
            let tag = m.for_target.clone();
            let recruit = m.flag("recruitAtStart").unwrap_or(false);
            let promote = m.flag("promoteAtStart").unwrap_or(false);
            ui.add_enabled_ui(tag.is_some() || recruit, |ui| {
                let mut on = recruit;
                if march_studio_ui::widgets::toggle_switch(
                    ui,
                    &mut on,
                    "Recruited when the game starts",
                )
                .changed()
                {
                    out.ops.push(ops::set_value(
                        m,
                        "recruitAtStart",
                        if on { "true" } else { "false" },
                        Some("false"),
                    ));
                }
            });
            if has("promoteAtStart") {
                let leader = f
                    .roles
                    .iter()
                    .find(|r| r.kind == RoleKind::Leader)
                    .is_some_and(|r| m.has_role(&r.keyword));
                ui.add_enabled_ui((tag.is_some() && leader) || promote, |ui| {
                    let mut on = promote;
                    if march_studio_ui::widgets::toggle_switch(ui, &mut on, "Party leader at start")
                        .changed()
                    {
                        out.ops.push(ops::set_value(
                            m,
                            "promoteAtStart",
                            if on { "true" } else { "false" },
                            Some("false"),
                        ));
                    }
                });
            }
            match &tag {
                None => style::hint(
                    ui,
                    "Give the character a country first: only a country's own characters start in it.",
                ),
                Some(t) => {
                    let who = host
                        .country_name(t)
                        .map_or_else(|| t.clone(), |n| format!("{n} ({t})"));
                    style::hint(
                        ui,
                        &if recruit {
                            format!("Recruited by {who} when a new game starts.")
                        } else {
                            format!("Not in {who} at the start: recruit it with an effect.")
                        },
                    );
                }
            }
        });
    }

    fn used_section(
        &mut self,
        ui: &mut Ui,
        host: &mut dyn CharacterHost,
        f: &Frame,
        check: &Option<Arc<CheckOutput>>,
        out: &mut Out,
    ) {
        style::section(
            ui,
            icon::ARROW_BEND_DOWN_RIGHT,
            "Recruited by and used in",
            None,
            |ui| {
                if f.model.flag("recruitAtStart") == Some(true)
                    && let Some(t) = &f.model.for_target
                {
                    ui.label(format!("{}  {t}, at game start", icon::CALENDAR));
                }
                let Some(check) = check else {
                    style::checking(ui);
                    return;
                };
                let fresh = self
                    .used
                    .as_ref()
                    .is_some_and(|u| Arc::ptr_eq(&u.check, check));
                if !fresh {
                    let list = fired_by(check, &self.decl, &|p| host.source(p));
                    self.used = Some(UsedCache {
                        check: check.clone(),
                        list,
                    });
                }
                let list = &self.used.as_ref().expect("filled").list;
                if list.is_empty() {
                    style::hint(
                        ui,
                        &format!(
                            "No effect or condition names {} yet: recruitCharacter({}) recruits it.",
                            f.model.id, f.model.id
                        ),
                    );
                }
                for u in list {
                    let r = ui
                        .add(
                            egui::Button::new(format!("{}  {}", icon::ARROW_SQUARE_OUT, u.label))
                                .frame_when_inactive(false)
                                .min_size(vec2(ui.available_width(), 22.0)),
                        )
                        .on_hover_text(format!("{}:{}", u.file.display(), u.line));
                    if r.clicked()
                        && let Some(d) = &u.decl
                    {
                        out.select = Some(d.clone());
                    }
                    ui.label(
                        RichText::new(format!("{}:{}", u.file.display(), u.line))
                            .size(11.0)
                            .color(style::weak(ui)),
                    );
                }
            },
        );
    }

    // ------------------------------------------------------------- pickers

    fn portrait_modal(
        &mut self,
        ui: &mut Ui,
        host: &mut dyn CharacterHost,
        f: &Frame,
        out: &mut Out,
    ) {
        if self.portrait_picker.is_none() {
            return;
        }
        let t = f.t;
        if self.catalog.is_none() {
            let install = host.install();
            let list = host
                .pack()
                .and_then(|p| p.visuals())
                .map(|v| v.sprite_catalog(&t.construct, &t.portrait_field, install.as_deref()))
                .unwrap_or_default();
            self.catalog = Some(list);
        }
        let root = f.root.clone().unwrap_or_default();
        let mine: Vec<String> = t
            .portrait_icons
            .as_deref()
            .map(|d| mod_portraits(&root, d))
            .unwrap_or_default();
        let current = f.portrait_value();
        let catalog = self.catalog.clone().unwrap_or_default();
        let mut picked = None;
        let mut close = false;
        let ctx = ui.ctx().clone();
        let modal = egui::Modal::new(self.id().with("portrait-picker")).show(&ctx, |ui| {
            let picker = self.portrait_picker.as_mut().expect("open");
            ui.set_width(720.0);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!("{}  Choose a portrait", icon::IMAGES))
                        .font(style::heading_font(ui, 18.0)),
                );
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    if style::icon_button(ui, icon::X, "Close", true).clicked() {
                        close = true;
                    }
                });
            });
            ui.add_space(6.0);
            let search = march_studio_ui::widgets::search_input(
                ui,
                &mut picker.search,
                &format!("Search {} portraits", catalog.len() + mine.len()),
            );
            if picker.search.is_empty() && ui.memory(|m| m.focused().is_none()) {
                search.request_focus();
            }
            ui.add_space(8.0);
            // Import your own.
            if let Some(dir) = &t.portrait_icons {
                let dragging = ui.ctx().input(|i| !i.raw.hovered_files.is_empty());
                let visuals = ui.visuals().clone();
                let frame = egui::Frame::new()
                    .fill(if dragging {
                        alpha(style::accent(ui), 30)
                    } else {
                        visuals.extreme_bg_color
                    })
                    .corner_radius(visuals.widgets.inactive.corner_radius)
                    .inner_margin(egui::Margin::symmetric(10, 8))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(icon::DOWNLOAD_SIMPLE)
                                    .size(18.0)
                                    .color(style::accent(ui)),
                            );
                            ui.vertical(|ui| {
                                ui.label(RichText::new("Use your own image").strong());
                                style::hint(
                                    ui,
                                    &format!("Drop a PNG here, or give its path. It is copied to icons/{dir}/."),
                                );
                            });
                        });
                        ui.horizontal(|ui| {
                            let r = ui.add(
                                egui::TextEdit::singleline(&mut picker.path)
                                    .hint_text("/path/to/portrait.png")
                                    .desired_width(ui.available_width() - 90.0),
                            );
                            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                            let go = ui
                                .add_enabled(
                                    !picker.path.trim().is_empty(),
                                    egui::Button::new(format!("{}  Import", icon::PLUS)),
                                )
                                .clicked();
                            if (enter || go) && !picker.path.trim().is_empty() {
                                out.import = Some(Import::Path(PathBuf::from(picker.path.trim())));
                            }
                        });
                    });
                if dragging {
                    style::dashed_rect(ui, frame.response.rect, Stroke::new(1.5, style::accent(ui)));
                }
                ui.add_space(8.0);
            }
            let needle = picker.search.to_lowercase();
            let matches = |n: &String| needle.is_empty() || n.to_lowercase().contains(&needle);
            let shown: Vec<(String, bool)> = mine
                .iter()
                .filter(|n| matches(n))
                .map(|n| (n.clone(), true))
                .chain(catalog.iter().filter(|n| matches(n)).map(|n| (n.clone(), false)))
                .collect();
            if catalog.is_empty() {
                style::hint(
                    ui,
                    "No game portraits: the game's folder was not found. Use your own image, or type a sprite name below.",
                );
            } else if shown.is_empty() {
                style::hint(ui, "No portrait matches the search.");
            }
            let cols = 6;
            let cell = vec2(110.0, 172.0);
            let rows = shown.len().div_ceil(cols);
            egui::ScrollArea::vertical()
                .id_salt("portrait-grid")
                .max_height(430.0)
                .auto_shrink([false, true])
                .show_rows(ui, cell.y + 6.0, rows, |ui, range| {
                    for row in range {
                        ui.horizontal(|ui| {
                            for (name, own) in shown.iter().skip(row * cols).take(cols) {
                                let (rect, resp) = ui.allocate_exact_size(cell, Sense::click());
                                resp.widget_info(|| {
                                    egui::WidgetInfo::labeled(egui::Role::Button, true, name.as_str())
                                });
                                let resp = resp.on_hover_text(name.as_str());
                                let h = ui.ctx().animate_bool_responsive(resp.id, resp.hovered());
                                let v = ui.visuals();
                                let fill = style::lerp_color(v.faint_bg_color, v.widgets.hovered.weak_bg_fill, h);
                                ui.painter().rect_filled(rect, CornerRadius::same(4), fill);
                                if *name == current {
                                    ui.painter().rect_stroke(
                                        rect,
                                        CornerRadius::same(4),
                                        Stroke::new(2.0, style::accent(ui)),
                                        StrokeKind::Inside,
                                    );
                                }
                                let img = Rect::from_min_size(
                                    rect.min + vec2(7.0, 6.0),
                                    vec2(cell.x - 14.0, (cell.x - 14.0) * t.portrait[1] / t.portrait[0].max(1.0)),
                                );
                                let visuals: Option<&dyn Visuals> = host.pack().and_then(|p| p.visuals());
                                let sprite = if *own {
                                    portrait::portrait_folder(t.portrait_icons.as_deref().unwrap_or_default())
                                        .join(format!("{name}.png"))
                                        .to_string_lossy()
                                        .replace('\\', "/")
                                } else {
                                    visuals.map_or_else(
                                        || name.clone(),
                                        |v| v.sprite_name(&t.construct, &t.portrait_field, name),
                                    )
                                };
                                match host.sprite(ui.ctx(), &sprite) {
                                    Some(tex) => {
                                        ui.painter().image(
                                            tex.id(),
                                            img,
                                            Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                                            Color32::WHITE,
                                        );
                                    }
                                    None => draw_placeholder(ui.painter(), img, rgba(t.paper), rgba(t.ink), 0.5, ""),
                                }
                                let label_rect = Rect::from_min_max(
                                    pos2(rect.left() + 6.0, img.bottom() + 4.0),
                                    rect.max - vec2(4.0, 2.0),
                                );
                                let painter = ui.painter_at(label_rect);
                                let label = name.strip_prefix("portrait_").unwrap_or(name);
                                painter.text(
                                    label_rect.left_top(),
                                    Align2::LEFT_TOP,
                                    label,
                                    FontId::proportional(10.5),
                                    ui.visuals().text_color(),
                                );
                                if *own {
                                    painter.text(
                                        label_rect.left_top() + vec2(0.0, 14.0),
                                        Align2::LEFT_TOP,
                                        "your image",
                                        FontId::proportional(10.0),
                                        style::accent(ui),
                                    );
                                }
                                if resp.clicked() {
                                    picked = Some(name.clone());
                                }
                            }
                        });
                    }
                });
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.label("Sprite:");
                let mut custom = self.buffers.remove("portrait-custom").unwrap_or_default();
                let r = ui.add(
                    egui::TextEdit::singleline(&mut custom)
                        .hint_text("a sprite name, e.g. portrait_BEL_leopold_iii")
                        .desired_width(380.0),
                );
                let enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                let ok = ui
                    .add_enabled(!custom.trim().is_empty(), egui::Button::new("Use"))
                    .clicked();
                if (enter || ok) && !custom.trim().is_empty() {
                    picked = Some(custom.trim().to_owned());
                } else {
                    self.buffers.insert("portrait-custom".into(), custom);
                }
            });
        });
        if let Some(name) = picked {
            if name != current {
                let default = f.field_default(&f.model.keyword, &t.portrait_field);
                out.ops.push(ops::set_portrait(
                    f.model,
                    &t.portrait_field,
                    &name,
                    default.as_deref(),
                ));
            }
            close = true;
        }
        if close || modal.should_close() {
            self.portrait_picker = None;
            self.buffers.remove("portrait-custom");
        }
    }

    fn trait_modal(&mut self, ui: &mut Ui, f: &Frame, out: &mut Out) {
        let Some(picker) = &self.trait_picker else {
            return;
        };
        let Some(role) = f
            .model
            .roles
            .iter()
            .find(|r| r.path == picker.role)
            .cloned()
        else {
            self.trait_picker = None;
            return;
        };
        let field = picker.field.clone();
        let label = f
            .roles
            .iter()
            .find(|c| c.keyword == role.keyword)
            .map_or_else(|| humanize(&role.keyword), |c| c.label.clone());
        let options = f.traits_for(&role.keyword, &field);
        let have = role.list(&field);
        let schema = f.schema(&role.keyword);
        let mut picked: Option<String> = None;
        let mut close = false;
        let ctx = ui.ctx().clone();
        let modal = egui::Modal::new(self.id().with("trait-picker")).show(&ctx, |ui| {
            let picker = self.trait_picker.as_mut().expect("open");
            ui.set_width(460.0);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!(
                        "{}  Traits for a {}",
                        icon::SPARKLE,
                        label.to_lowercase()
                    ))
                    .font(style::heading_font(ui, 18.0)),
                );
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    if style::icon_button(ui, icon::X, "Close", true).clicked() {
                        close = true;
                    }
                });
            });
            ui.add_space(6.0);
            let search = march_studio_ui::widgets::search_input(
                ui,
                &mut picker.search,
                &format!("Search {} traits", options.len()),
            );
            if picker.search.is_empty() && ui.memory(|m| m.focused().is_none()) {
                search.request_focus();
            }
            ui.add_space(6.0);
            let needle = picker.search.to_lowercase();
            let shown: Vec<&TraitOption> = options
                .iter()
                .filter(|o| {
                    needle.is_empty()
                        || o.name.to_lowercase().contains(&needle)
                        || o.id.to_lowercase().contains(&needle)
                })
                .collect();
            if options.is_empty() {
                style::hint(
                    ui,
                    "No traits to offer: the game's folder was not found. Type a trait name below.",
                );
            } else if shown.is_empty() {
                style::hint(ui, "No trait matches the search.");
            } else {
                style::hint(
                    ui,
                    &format!("Only traits a {} can have.", label.to_lowercase()),
                );
            }
            let row_h = 26.0;
            egui::ScrollArea::vertical()
                .id_salt("trait-list")
                .max_height(360.0)
                .auto_shrink([false, true])
                .show_rows(ui, row_h, shown.len(), |ui, range| {
                    for o in &shown[range] {
                        let taken = have.contains(&o.id);
                        let (rect, resp) = ui.allocate_exact_size(
                            vec2(ui.available_width(), row_h),
                            if taken {
                                Sense::hover()
                            } else {
                                Sense::click()
                            },
                        );
                        let name = o.name.clone();
                        resp.widget_info(|| {
                            egui::WidgetInfo::labeled(egui::Role::Button, !taken, &name)
                        });
                        let h = ui
                            .ctx()
                            .animate_bool_responsive(resp.id, resp.hovered() && !taken);
                        let v = ui.visuals();
                        if h > 0.0 {
                            ui.painter().rect_filled(
                                rect,
                                CornerRadius::same(3),
                                alpha(v.widgets.hovered.weak_bg_fill, (255.0 * h) as u8),
                            );
                        }
                        let color = if taken {
                            style::weak(ui)
                        } else {
                            v.text_color()
                        };
                        let glyph = match (taken, o.source) {
                            (true, _) => icon::CHECK,
                            (_, TraitSource::Mod) => icon::STAR,
                            _ => icon::SPARKLE,
                        };
                        ui.painter().text(
                            rect.left_center() + vec2(8.0, 0.0),
                            Align2::LEFT_CENTER,
                            glyph,
                            FontId::proportional(13.0),
                            style::accent(ui),
                        );
                        ui.painter().text(
                            rect.left_center() + vec2(28.0, 0.0),
                            Align2::LEFT_CENTER,
                            &o.name,
                            FontId::proportional(13.5),
                            color,
                        );
                        let tail = match o.source {
                            TraitSource::Mod => format!("{}  · your trait", o.id),
                            TraitSource::Game => o.id.clone(),
                        };
                        ui.painter().text(
                            rect.right_center() - vec2(8.0, 0.0),
                            Align2::RIGHT_CENTER,
                            tail,
                            FontId::monospace(11.0),
                            style::weak(ui),
                        );
                        if resp.clicked() {
                            picked = Some(o.id.clone());
                        }
                    }
                });
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.label("Name:");
                let r = ui.add(
                    egui::TextEdit::singleline(&mut picker.custom)
                        .hint_text("a trait name, e.g. career_officer")
                        .desired_width(260.0),
                );
                let enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                let ok = ui
                    .add_enabled(!picker.custom.trim().is_empty(), egui::Button::new("Add"))
                    .clicked();
                if (enter || ok) && !picker.custom.trim().is_empty() {
                    picked = Some(picker.custom.trim().to_owned());
                }
            });
        });
        if let Some(id) = picked {
            if let Some(op) = ops::add_trait(f.doc, &role, schema, &field, &id) {
                out.ops.push(op);
            }
            close = true;
        }
        if close || modal.should_close() {
            self.trait_picker = None;
        }
    }

    // ------------------------------------------------------------- inputs

    /// A text input committed on Enter or when it loses focus.
    fn text_input(
        &mut self,
        ui: &mut Ui,
        key: &str,
        current: &str,
        hint: &str,
        width: f32,
        label: Id,
    ) -> Option<String> {
        let id = self.id().with(("input", key));
        let buf = self
            .buffers
            .entry(key.to_owned())
            .or_insert_with(|| current.to_owned());
        let r = ui
            .add(
                egui::TextEdit::singleline(buf)
                    .id(id)
                    .hint_text(hint)
                    .desired_width(width),
            )
            .labelled_by(label);
        if r.lost_focus() {
            let v = self.buffers.remove(key).unwrap_or_default();
            return (v.trim() != current.trim()).then_some(v);
        }
        if !r.has_focus() {
            self.buffers.insert(key.to_owned(), current.to_owned());
        }
        None
    }

    fn int_input(&mut self, ui: &mut Ui, key: &str, current: i64, label: Id) -> Option<i64> {
        let buf = self
            .buffers
            .entry(format!("int:{key}"))
            .or_insert_with(|| current.to_string());
        let mut v: i64 = buf.parse().unwrap_or(current);
        let r = ui
            .add(egui::DragValue::new(&mut v).range(0..=100_000).speed(0.1))
            .labelled_by(label);
        *buf = v.to_string();
        let done = r.drag_stopped() || (r.changed() && !r.dragged());
        if done || (!r.dragged() && !r.has_focus() && !r.changed()) {
            self.buffers.remove(&format!("int:{key}"));
        }
        (done && v != current).then_some(v)
    }
}

/// No portrait: a silhouette on a darker panel, like the game's unknown
/// leader.
fn draw_placeholder(
    painter: &egui::Painter,
    rect: Rect,
    paper: Color32,
    ink: Color32,
    s: f32,
    label: &str,
) {
    let bg = style::lerp_color(paper, Color32::BLACK, 0.35);
    painter.rect_filled(rect, CornerRadius::ZERO, bg);
    painter.text(
        rect.center() - vec2(0.0, rect.height() * 0.08),
        Align2::CENTER_CENTER,
        icon::USER,
        FontId::proportional(rect.width() * 0.55),
        alpha(ink, 60),
    );
    if rect.height() > 120.0 {
        painter.text(
            pos2(rect.center().x, rect.bottom() - 18.0 * s.max(0.6)),
            Align2::CENTER_CENTER,
            label,
            FontId::proportional((12.0 * s.max(0.8)).round()),
            alpha(ink, 130),
        );
    }
}

fn empty_state(ui: &mut Ui, glyph: &str, title: &str, body: &str) {
    ui.vertical_centered(|ui| {
        ui.add_space(ui.available_height() / 3.0);
        ui.label(RichText::new(glyph).size(40.0).color(style::weak(ui)));
        ui.add_space(6.0);
        ui.label(RichText::new(title).font(style::heading_font(ui, 18.0)));
        style::hint(ui, body);
    });
}
