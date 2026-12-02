//! The spirit editor: the spirit drawn like the game's idea tooltip from the
//! pack's template (click the name or description to edit it, the icon to
//! pick another, a modifier's value to change it, hover a modifier to
//! remove it), and a side panel with the rest of the spirit (country,
//! modifier rows with their game colours, conditions, effects, used by).
//!
//! Every frame reads the spirit from the document text; every gesture
//! becomes an `EditOp` (see `ops`), applied through the host after drawing.

use crate::host::SpiritHost;
use crate::icons as icon;
use crate::model::{SpiritModel, TextValue};
use crate::ops;
use crate::style::{self, alpha};
use crate::tone::{Tone, modifier_line};
use crate::used_by::{UseKind, UsedBy, used_by};
use egui::text::{CCursor, CCursorRange};
use egui::{
    Align, Align2, Color32, CornerRadius, FontFamily, FontId, Id, Key, Pos2, Rect, RichText, Role,
    Sense, Shadow, Shape, Stroke, StrokeKind, Ui, UiBuilder, WidgetInfo, pos2, vec2,
};
use march_edit::{DeclPath, EditOp};
use march_gamepack::data::PackData;
use march_gamepack::visuals::{TooltipTemplate, Visuals};
use march_ir::construct::{ConstructSchema, FieldSchema};
use march_ir::types::Type;
use march_sema::CheckOutput;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// What is being edited in place.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Target {
    Field(String),
    /// The value of modifier n.
    Modifier(usize),
}

#[derive(Debug, Clone)]
struct Editing {
    target: Target,
    buffer: String,
    /// The value is MARCH code, not a literal's text.
    code: bool,
    /// Focus and selection were set up.
    started: bool,
}

/// Which icons the picker shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum IconTab {
    Game,
    Mod,
}

#[derive(Debug)]
struct Picker {
    search: String,
    custom: String,
    tab: IconTab,
}

/// One of the mod's own icons (`icons/<dir>/…`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModIcon {
    /// As written in MARCH: the path below the folder, `_` for folders.
    pub value: String,
    /// Image path relative to the project.
    pub path: String,
}

/// Result of one frame: edits to apply and a declaration to select.
#[derive(Default)]
struct Out {
    ops: Vec<EditOp>,
    select: Option<DeclPath>,
}

/// Used-by list for one check result.
struct UsedCache {
    check: Arc<CheckOutput>,
    list: Vec<UsedBy>,
}

pub struct SpiritView {
    pub decl: DeclPath,
    editing: Option<Editing>,
    picker: Option<Picker>,
    /// Game icon values (loaded when the picker first opens).
    game_icons: Option<Vec<String>>,
    /// The mod's own icons (read when the view opens and with the picker).
    mod_icons: Option<Vec<ModIcon>>,
    /// Text inputs of the side panel while they are being typed in.
    buffers: HashMap<String, String>,
    used: Option<UsedCache>,
}

/// A look for packs without a tooltip template, from the active theme.
pub fn generic_template(ui: &Ui) -> TooltipTemplate {
    let v = ui.visuals();
    let c = |c: Color32| c.to_srgba_unmultiplied();
    TooltipTemplate {
        width: 380.0,
        frame: None,
        construct: String::new(),
        name_field: "name".into(),
        desc_field: "desc".into(),
        icon_field: "picture".into(),
        modifiers_block: "modifiers".into(),
        extra_blocks: Vec::new(),
        icon_prefix: String::new(),
        icon_dir: None,
        icon_size: [60.0, 68.0],
        padding: 12.0,
        title_size: 17.0,
        body_size: 14.0,
        kind_label: String::new(),
        fill: c(v.extreme_bg_color),
        border: c(v.widgets.noninteractive.bg_stroke.color),
        title_color: c(v.strong_text_color()),
        text_color: c(v.text_color()),
        desc_color: c(v.weak_text_color()),
        good: [96, 186, 96, 255],
        bad: [226, 96, 86, 255],
        neutral: [226, 186, 80, 255],
    }
}

fn color(c: [u8; 4]) -> Color32 {
    Color32::from_rgba_unmultiplied(c[0], c[1], c[2], c[3])
}

/// `onRemove` → "On remove".
fn humanize(name: &str) -> String {
    let mut out = String::new();
    for (i, c) in name.chars().enumerate() {
        if c.is_uppercase() && i > 0 {
            out.push(' ');
            out.extend(c.to_lowercase());
        } else if i == 0 {
            out.extend(c.to_uppercase());
        } else {
            out.push(c);
        }
    }
    out
}

/// The mod's icons below `root/icons/<dir>/`, sorted by value.
pub fn mod_icons(root: &Path, dir: &str) -> Vec<ModIcon> {
    fn walk(base: &Path, at: &Path, out: &mut Vec<PathBuf>) {
        for e in std::fs::read_dir(at).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(base, &p, out);
            } else if p.extension().and_then(|e| e.to_str()).is_some_and(|e| {
                ["png", "dds", "tga"]
                    .iter()
                    .any(|x| x.eq_ignore_ascii_case(e))
            }) && let Ok(rel) = p.strip_prefix(base)
            {
                out.push(rel.to_path_buf());
            }
        }
    }
    let base = root.join("icons").join(dir);
    let mut files = Vec::new();
    walk(&base, &base, &mut files);
    let mut list: Vec<ModIcon> = files
        .into_iter()
        .map(|rel| {
            let slashed = rel.with_extension("").to_string_lossy().replace('\\', "/");
            ModIcon {
                value: slashed.replace('/', "_"),
                path: format!("icons/{dir}/{}", rel.to_string_lossy().replace('\\', "/")),
            }
        })
        .collect();
    list.sort_by(|a, b| a.value.cmp(&b.value));
    list.dedup_by(|a, b| a.value == b.value);
    list
}

impl SpiritView {
    /// Base id of this view's widgets (several spirits can be open at once).
    fn id(&self) -> Id {
        Id::unique(("march-studio-spirit", &self.decl))
    }

    pub fn new(decl: DeclPath) -> Self {
        SpiritView {
            decl,
            editing: None,
            picker: None,
            game_icons: None,
            mod_icons: None,
            buffers: HashMap::new(),
            used: None,
        }
    }

    /// Draws the editor against any host (the Studio, or a test fake).
    pub fn ui_with(&mut self, ui: &mut Ui, host: &mut dyn SpiritHost) {
        let keyword = self
            .decl
            .segments
            .last()
            .map(|s| s.0.clone())
            .unwrap_or_default();
        let visuals: Option<&dyn Visuals> = host.pack().and_then(|p| p.visuals());
        let template = visuals
            .and_then(|v| v.spirit_tooltip())
            .filter(|t| t.construct == keyword)
            .cloned()
            .unwrap_or_else(|| generic_template(ui));
        let Some(text) = host.source(&self.decl.file).map(str::to_owned) else {
            empty_state(
                ui,
                icon::FILE_DASHED,
                "File not open",
                &format!("{} is not part of this project.", self.decl.file.display()),
            );
            return;
        };
        let Some(model) = SpiritModel::read(&text, &self.decl) else {
            empty_state(
                ui,
                icon::QUESTION,
                "Spirit not found",
                "It was renamed or removed. Pick it again in the Hierarchy.",
            );
            return;
        };
        let check = host.check();
        let schema = check
            .as_ref()
            .and_then(|c| c.constructs.iter().find(|s| s.keyword == keyword).cloned())
            .or_else(|| {
                host.pack().and_then(|p| {
                    march_studio_inspector::pack_schemas(p)
                        .get(&keyword)
                        .cloned()
                })
            });
        if self.mod_icons.is_none() {
            self.mod_icons = Some(match (host.project_root(), &template.icon_dir) {
                (Some(root), Some(dir)) => mod_icons(&root, dir),
                _ => Vec::new(),
            });
        }
        let mut out = Out::default();

        let full = ui.available_rect_before_wrap();
        // The Inspector's rows need about 360 px; the preview shrinks first.
        let side_w = (full.width() * 0.42)
            .clamp(360.0, 460.0)
            .min(full.width() * 0.6);
        let gap = 1.0;
        let left = Rect::from_min_max(full.min, pos2(full.max.x - side_w - gap, full.max.y));
        let right = Rect::from_min_max(pos2(full.max.x - side_w, full.min.y), full.max);
        ui.painter().vline(
            right.left() - gap,
            full.y_range(),
            ui.visuals().widgets.noninteractive.bg_stroke,
        );
        ui.scope_builder(UiBuilder::new().max_rect(left), |ui| {
            egui::ScrollArea::both()
                .id_salt("spirit-preview")
                .auto_shrink(false)
                .show(ui, |ui| {
                    self.preview(
                        ui,
                        host,
                        &model,
                        &text,
                        &template,
                        schema.as_ref(),
                        check.as_deref(),
                        &mut out,
                    );
                });
        });
        ui.scope_builder(UiBuilder::new().max_rect(right), |ui| {
            egui::ScrollArea::vertical()
                .id_salt("spirit-side")
                .auto_shrink(false)
                .show(ui, |ui| {
                    egui::Frame::new()
                        .inner_margin(egui::Margin::same(12))
                        .show(ui, |ui| {
                            self.side_panel(
                                ui,
                                host,
                                &model,
                                &text,
                                &template,
                                schema.as_ref(),
                                &check,
                                &mut out,
                            );
                        });
                });
        });
        ui.allocate_rect(full, Sense::hover());
        self.picker_modal(ui, host, &model, &template, schema.as_ref(), &mut out);

        for op in out.ops {
            host.apply(op);
        }
        if let Some(decl) = out.select {
            host.select(decl);
        }
    }

    // ----------------------------------------------------------------- preview

    #[allow(clippy::too_many_arguments)]
    fn preview(
        &mut self,
        ui: &mut Ui,
        host: &mut dyn SpiritHost,
        model: &SpiritModel,
        text: &str,
        t: &TooltipTemplate,
        schema: Option<&ConstructSchema>,
        check: Option<&CheckOutput>,
        out: &mut Out,
    ) {
        let avail_w = ui.available_width();
        self.header(ui, model, check);
        ui.add_space(18.0);
        let scale = ((avail_w - 80.0) / t.width).clamp(0.9, 1.45);
        let w = t.width * scale;
        let pad = t.padding * scale;
        let hidden = model
            .field_source("hidden")
            .is_some_and(|v| v.trim() == "true");
        ui.horizontal(|ui| {
            ui.add_space(((avail_w - w) / 2.0).max(8.0));
            ui.vertical(|ui| {
                ui.set_width(w);
                if hidden {
                    banner(ui, w);
                    ui.add_space(8.0);
                }
                let frame = egui::Frame::new()
                    .fill(color(t.fill))
                    .stroke(Stroke::new(1.0, color(t.border)))
                    .corner_radius(CornerRadius::same(3))
                    .shadow(Shadow {
                        offset: [0, 6],
                        blur: 22,
                        spread: 0,
                        color: Color32::from_black_alpha(120),
                    })
                    .inner_margin(egui::Margin::same(pad as i8));
                frame.show(ui, |ui| {
                    ui.set_width(w - 2.0 * pad);
                    ui.spacing_mut().item_spacing.y = 4.0 * scale;
                    self.tooltip_body(ui, host, model, text, t, schema, scale, out);
                });
                ui.add_space(10.0);
                legend(ui, t);
            });
        });
        ui.add_space(24.0);
    }

    #[allow(clippy::too_many_arguments)]
    fn tooltip_body(
        &mut self,
        ui: &mut Ui,
        host: &mut dyn SpiritHost,
        model: &SpiritModel,
        text: &str,
        t: &TooltipTemplate,
        schema: Option<&ConstructSchema>,
        scale: f32,
        out: &mut Out,
    ) {
        let rule = |ui: &mut Ui| {
            ui.add_space(4.0 * scale);
            let r = ui.available_rect_before_wrap();
            ui.painter().hline(
                r.x_range(),
                r.top(),
                Stroke::new(1.0, alpha(color(t.border), 200)),
            );
            ui.add_space(6.0 * scale);
        };
        // Icon and name.
        ui.horizontal(|ui| {
            let value = self.icon_value(model, t, schema);
            self.icon_slot(ui, host, t, &value, scale);
            ui.add_space(6.0 * scale);
            ui.vertical(|ui| {
                ui.add_space(6.0 * scale);
                let font = style::heading_font(ui, t.title_size * scale);
                if let Some(c) = self.text_slot(
                    ui,
                    Target::Field(t.name_field.clone()),
                    display(model, &t.name_field),
                    font,
                    color(t.title_color),
                    false,
                    "Click to name the spirit",
                ) {
                    out.ops.extend(c.into_op(model, &t.name_field, true));
                }
                let mut sub = t.kind_label.clone();
                let target = model.for_target();
                if !target.is_empty() {
                    if !sub.is_empty() {
                        sub.push_str("  ·  ");
                    }
                    sub.push_str(target);
                }
                if !sub.is_empty() {
                    ui.label(
                        RichText::new(sub)
                            .size(t.body_size * 0.86 * scale)
                            .color(alpha(color(t.desc_color), 200)),
                    );
                }
            });
        });
        rule(ui);
        // Description.
        let font = FontId::proportional(t.body_size * scale);
        if let Some(c) = self.text_slot(
            ui,
            Target::Field(t.desc_field.clone()),
            display(model, &t.desc_field),
            font.clone(),
            color(t.desc_color),
            true,
            "Click to write the description",
        ) {
            out.ops.extend(c.into_op(model, &t.desc_field, false));
        }
        rule(ui);
        // Modifiers.
        let empty = PackData::default();
        let data = host.pack().map_or(&empty, |p| p.data());
        let block = t.modifiers_block.as_str();
        let entries = model.modifiers(block).to_vec();
        let lines: Vec<_> = entries
            .iter()
            .map(|e| modifier_line(data, &e.name, &e.value))
            .collect();
        let code = model
            .blocks
            .get(block)
            .filter(|b| b.modifiers.is_none())
            .map(|b| b.statements.clone());
        match code {
            Some(stmts) => {
                for s in stmts {
                    ui.label(
                        RichText::new(s.trim())
                            .font(FontId::monospace(t.body_size * 0.85 * scale))
                            .color(color(t.text_color)),
                    );
                }
                ui.label(
                    RichText::new("Shown as code: edit it in the side panel.")
                        .italics()
                        .size(t.body_size * 0.8 * scale)
                        .color(alpha(color(t.desc_color), 200)),
                );
            }
            None => {
                if entries.is_empty() {
                    ui.label(
                        RichText::new("No modifiers")
                            .italics()
                            .size(t.body_size * scale)
                            .color(alpha(color(t.desc_color), 180)),
                    );
                }
                for (i, line) in lines.iter().enumerate() {
                    self.modifier_row(ui, model, text, t, i, line, scale, out);
                }
            }
        }
        ui.add_space(2.0 * scale);
        if let Some(stmt) = host.modifier_menu(ui, self.id().with("add-modifier"), "+ Add modifier")
            && let Some(op) = ops::add_modifier(model, text, block, &stmt)
        {
            out.ops.push(op);
        }
        // Further blocks (bonuses) the construct has.
        for name in &t.extra_blocks {
            let Some(b) = model.blocks.get(name) else {
                continue;
            };
            if schema.is_some_and(|s| !s.blocks.iter().any(|x| &x.name == name)) {
                continue;
            }
            rule(ui);
            ui.label(
                RichText::new(humanize(name))
                    .size(t.body_size * 0.9 * scale)
                    .color(color(t.desc_color)),
            );
            for s in &b.statements {
                let (label, value) = match s.split_once('=') {
                    Some((l, v)) => (humanize(l.trim()), v.trim().to_owned()),
                    None => (s.trim().to_owned(), String::new()),
                };
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    ui.label(
                        RichText::new(format!("{label}: "))
                            .size(t.body_size * scale)
                            .color(color(t.text_color)),
                    );
                    let c = match march_studio_inspector::model::values::number_of(&value) {
                        Some(n) if n > 0.0 => t.good,
                        Some(n) if n < 0.0 => t.bad,
                        _ => t.neutral,
                    };
                    ui.label(
                        RichText::new(value)
                            .size(t.body_size * scale)
                            .color(color(c)),
                    );
                });
            }
        }
    }

    /// One modifier line: `Label: value`, the value coloured and editable,
    /// a remove button on hover.
    #[allow(clippy::too_many_arguments)]
    fn modifier_row(
        &mut self,
        ui: &mut Ui,
        model: &SpiritModel,
        text: &str,
        t: &TooltipTemplate,
        i: usize,
        line: &crate::tone::ModifierLine,
        scale: f32,
        out: &mut Out,
    ) {
        let block = t.modifiers_block.as_str();
        let Some(entry) = model.modifiers(block).get(i) else {
            return;
        };
        let size = t.body_size * scale;
        let tone_color = match line.tone {
            Tone::Good => color(t.good),
            Tone::Bad => color(t.bad),
            Tone::Neutral => color(t.neutral),
        };
        let row_id = self.id().with(("modifier-row", i));
        let hovered_before = ui
            .ctx()
            .data(|d| d.get_temp::<bool>(row_id))
            .unwrap_or(false);
        let r = ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            let label = ui
                .label(
                    RichText::new(format!("{}: ", line.label))
                        .size(size)
                        .color(color(t.text_color)),
                )
                .on_hover_text(format!("{} = {}", entry.name, entry.value));
            let _ = label;
            let target = Target::Modifier(i);
            let editing_this = self.editing.as_ref().is_some_and(|e| e.target == target);
            let shown = if editing_this {
                entry.value.clone()
            } else {
                line.value.clone()
            };
            if let Some(c) = self.text_slot(
                ui,
                target,
                (shown, false),
                FontId::proportional(size),
                tone_color,
                false,
                "",
            ) && let Some(op) = ops::set_modifier_value(model, block, i, &c.text)
            {
                out.ops.push(op);
            }
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                let what = format!("Remove {}", line.label);
                let show = hovered_before;
                let (rect, resp) =
                    ui.allocate_exact_size(vec2(18.0, 18.0) * scale.max(1.0), Sense::click());
                resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, &what));
                let h = ui
                    .ctx()
                    .animate_bool_responsive(resp.id, show || resp.hovered());
                if h > 0.0 {
                    let c = if resp.hovered() {
                        color(t.bad)
                    } else {
                        alpha(color(t.text_color), (150.0 * h) as u8)
                    };
                    ui.painter().text(
                        rect.center(),
                        Align2::CENTER_CENTER,
                        icon::X,
                        FontId::proportional(13.0 * scale.max(1.0)),
                        c,
                    );
                }
                let resp = resp.on_hover_text(&what);
                if resp.clicked()
                    && let Some(op) = ops::remove_modifier(model, text, block, i)
                {
                    out.ops.push(op);
                }
            });
        });
        let hovered = ui.rect_contains_pointer(r.response.rect);
        ui.ctx().data_mut(|d| d.insert_temp(row_id, hovered));
        if hovered {
            ui.painter().rect_filled(
                r.response.rect.expand2(vec2(4.0, 1.0)),
                CornerRadius::same(2),
                Color32::from_white_alpha(10),
            );
        }
    }

    fn header(&self, ui: &mut Ui, model: &SpiritModel, check: Option<&CheckOutput>) {
        let id = check.and_then(|c| generated_id(c, &self.decl));
        ui.horizontal(|ui| {
            ui.add_space(4.0);
            chip(ui, &model.keyword.to_uppercase());
            ui.label(
                RichText::new(&model.name)
                    .font(style::heading_font(ui, 20.0))
                    .color(ui.visuals().strong_text_color()),
            );
            if let Some(id) = id {
                ui.label(
                    RichText::new(id)
                        .font(FontId::monospace(12.0))
                        .color(style::weak(ui)),
                )
                .on_hover_text("Game ID");
            }
            if ui.available_width() > 220.0 {
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    ui.add_space(8.0);
                    style::hint(ui, "Click the icon, the name or a value to edit it");
                    ui.label(RichText::new(icon::CURSOR_CLICK).color(style::weak(ui)));
                });
            }
        });
    }

    /// The icon value written, or the schema default.
    fn icon_value(
        &self,
        model: &SpiritModel,
        t: &TooltipTemplate,
        schema: Option<&ConstructSchema>,
    ) -> String {
        model
            .field_source(&t.icon_field)
            .map(str::to_owned)
            .or_else(|| field_default(schema, &t.icon_field))
            .unwrap_or_default()
    }

    /// What to load for icon `value`: the mod's own image, or the sprite.
    fn icon_sprite(&self, host: &dyn SpiritHost, t: &TooltipTemplate, value: &str) -> String {
        if let Some(m) = self
            .mod_icons
            .as_deref()
            .and_then(|l| l.iter().find(|m| m.value == value))
        {
            return m.path.clone();
        }
        match host.pack().and_then(|p| p.visuals()) {
            Some(v) => v.sprite_name(&t.construct, &t.icon_field, value),
            None => format!("{}{value}", t.icon_prefix),
        }
    }

    fn icon_slot(
        &mut self,
        ui: &mut Ui,
        host: &mut dyn SpiritHost,
        t: &TooltipTemplate,
        value: &str,
        scale: f32,
    ) {
        let size = vec2(t.icon_size[0], t.icon_size[1]) * scale;
        let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
        let resp = resp
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(if value.is_empty() { "No icon" } else { value });
        resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Change icon"));
        let sprite = self.icon_sprite(host, t, value);
        let tex = (!value.is_empty())
            .then(|| host.sprite(ui.ctx(), &sprite))
            .flatten();
        draw_icon(ui, rect, tex.as_ref(), value, scale);
        let hover = ui.ctx().animate_bool_responsive(resp.id, resp.hovered());
        if hover > 0.0 {
            let painter = ui.painter();
            painter.rect_filled(
                rect,
                CornerRadius::same(3),
                Color32::from_black_alpha((150.0 * hover) as u8),
            );
            painter.text(
                rect.center(),
                Align2::CENTER_CENTER,
                icon::IMAGES,
                FontId::proportional(20.0 * scale),
                Color32::from_white_alpha((255.0 * hover) as u8),
            );
        }
        if resp.clicked() {
            self.picker = Some(Picker {
                search: String::new(),
                custom: String::new(),
                tab: IconTab::Game,
            });
            // Pick up icons added since the view opened.
            self.mod_icons = None;
        }
    }

    /// A click-to-edit text. Returns the committed text when changed.
    #[allow(clippy::too_many_arguments)]
    fn text_slot(
        &mut self,
        ui: &mut Ui,
        target: Target,
        (value, code): (String, bool),
        font: FontId,
        ink: Color32,
        multiline: bool,
        placeholder: &str,
    ) -> Option<Committed> {
        let id = self.id().with(("spirit-text", &target));
        let one_line = matches!(target, Target::Modifier(_));
        let bg = ui.painter().add(Shape::Noop);
        if let Some(edit) = self.editing.as_mut().filter(|e| e.target == target) {
            let edit_id = id.with("edit");
            let font = if edit.code {
                FontId::monospace(font.size * 0.85)
            } else {
                font
            };
            let width = if multiline {
                ui.available_width()
            } else {
                let g = ui
                    .painter()
                    .layout_no_wrap(edit.buffer.clone() + "MM", font.clone(), ink);
                g.size().x.max(60.0)
            };
            let te = if multiline {
                egui::TextEdit::multiline(&mut edit.buffer)
            } else {
                egui::TextEdit::singleline(&mut edit.buffer)
            }
            .id(edit_id)
            .font(font)
            .text_color(ink)
            .frame(egui::Frame::NONE)
            .desired_width(width)
            .desired_rows(1)
            .margin(egui::Margin::ZERO);
            let resp = ui.add(te);
            ui.painter().set(
                bg,
                Shape::rect_stroke(
                    resp.rect.expand(3.0),
                    CornerRadius::same(3),
                    Stroke::new(1.5, style::accent(ui)),
                    StrokeKind::Outside,
                ),
            );
            if !edit.started {
                edit.started = true;
                resp.request_focus();
                let range = if multiline {
                    CCursorRange::one(CCursor::new(edit.buffer.chars().count()))
                } else {
                    CCursorRange::select_all_str(&edit.buffer)
                };
                let mut state = egui::TextEdit::load_state(ui.ctx(), edit_id).unwrap_or_default();
                state.cursor.set_char_range(Some(range));
                state.store(ui.ctx(), edit_id);
                return None;
            }
            let escape = ui.input(|i| i.key_pressed(Key::Escape));
            let ctrl_enter =
                multiline && ui.input(|i| i.modifiers.command && i.key_pressed(Key::Enter));
            if escape {
                self.editing = None;
                return None;
            }
            if resp.lost_focus() || ctrl_enter {
                let mut edit = self.editing.take()?;
                if ctrl_enter && edit.buffer.ends_with('\n') {
                    edit.buffer.pop();
                }
                let changed = edit.buffer != value;
                return changed.then_some(Committed {
                    text: edit.buffer,
                    code: edit.code,
                });
            }
            return None;
        }

        let (shown, color, font) = if value.is_empty() {
            (
                placeholder.to_owned(),
                alpha(ink, 120),
                FontId::new(font.size * 0.85, FontFamily::Proportional),
            )
        } else if code {
            (
                value.clone(),
                alpha(ink, 210),
                FontId::monospace(font.size * 0.82),
            )
        } else {
            (value.clone(), ink, font)
        };
        let mut label =
            egui::Label::new(RichText::new(&shown).font(font).color(color)).sense(Sense::click());
        label = if one_line {
            label.extend()
        } else {
            label.wrap()
        };
        let resp = ui.add(label).on_hover_cursor(egui::CursorIcon::Text);
        let a11y = if value.is_empty() {
            placeholder.to_owned()
        } else {
            value.clone()
        };
        resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, &a11y));
        let hover = ui.ctx().animate_bool_responsive(resp.id, resp.hovered());
        if hover > 0.0 {
            ui.painter().set(
                bg,
                Shape::rect_filled(
                    resp.rect.expand2(vec2(4.0, 2.0)),
                    CornerRadius::same(3),
                    alpha(ink, (34.0 * hover) as u8),
                ),
            );
        }
        if code {
            let badge =
                Rect::from_min_size(resp.rect.right_top() + vec2(4.0, 0.0), vec2(18.0, 14.0));
            ui.painter()
                .rect_filled(badge, CornerRadius::same(3), alpha(ink, 40));
            ui.painter().text(
                badge.center(),
                Align2::CENTER_CENTER,
                icon::CODE,
                FontId::proportional(10.0),
                ink,
            );
        }
        if resp.clicked() {
            self.editing = Some(Editing {
                target,
                buffer: value,
                code,
                started: false,
            });
        }
        None
    }

    // ---------------------------------------------------------------- picker

    fn picker_modal(
        &mut self,
        ui: &mut Ui,
        host: &mut dyn SpiritHost,
        model: &SpiritModel,
        t: &TooltipTemplate,
        schema: Option<&ConstructSchema>,
        out: &mut Out,
    ) {
        if self.picker.is_none() {
            return;
        }
        if self.game_icons.is_none() {
            let prefix = t.icon_prefix.clone();
            let mut list: Vec<String> = if prefix.is_empty() {
                Vec::new()
            } else {
                host.sprite_names(&prefix)
                    .into_iter()
                    .filter_map(|n| n.strip_prefix(&prefix).map(str::to_owned))
                    .collect()
            };
            if list.is_empty() {
                let install = host.install();
                list = host
                    .pack()
                    .and_then(|p| p.visuals())
                    .map(|v| v.sprite_catalog(&t.construct, &t.icon_field, install.as_deref()))
                    .unwrap_or_default();
            }
            // The generic icons first: they suit any country.
            list.sort_by_key(|n| (!n.starts_with("generic"), n.to_lowercase()));
            self.game_icons = Some(list);
        }
        if self.mod_icons.is_none() {
            self.mod_icons = Some(match (host.project_root(), &t.icon_dir) {
                (Some(root), Some(dir)) => mod_icons(&root, dir),
                _ => Vec::new(),
            });
        }
        let current = self.icon_value(model, t, schema);
        let game = self.game_icons.clone().unwrap_or_default();
        let mods = self.mod_icons.clone().unwrap_or_default();
        let default = field_default(schema, &t.icon_field);
        let mut picked = None;
        let mut close = false;
        let ctx = ui.ctx().clone();
        let modal = egui::Modal::new(self.id().with("spirit-icon-picker")).show(&ctx, |ui| {
            let picker = self.picker.as_mut().expect("open");
            ui.set_width(640.0);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!("{}  Choose an icon", icon::IMAGES))
                        .font(style::heading_font(ui, 18.0)),
                );
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    if ui.button(icon::X).on_hover_text("Close").clicked() {
                        close = true;
                    }
                });
            });
            ui.add_space(6.0);
            let tabs = [
                format!("Game  {}", game.len()),
                format!("This mod  {}", mods.len()),
            ];
            let tab_refs: Vec<&str> = tabs.iter().map(String::as_str).collect();
            let sel = usize::from(picker.tab == IconTab::Mod);
            if let Some(n) = style::segmented(ui, &tab_refs, sel) {
                picker.tab = if n == 0 { IconTab::Game } else { IconTab::Mod };
            }
            ui.add_space(6.0);
            let search = ui.add(
                egui::TextEdit::singleline(&mut picker.search)
                    .hint_text(format!("{}  Search icons", icon::MAGNIFYING_GLASS))
                    .desired_width(f32::INFINITY),
            );
            if !search.has_focus()
                && picker.search.is_empty()
                && ui.memory(|m| m.focused().is_none())
            {
                search.request_focus();
            }
            ui.add_space(8.0);
            let needle = picker.search.to_lowercase();
            let matches = |n: &str| needle.is_empty() || n.to_lowercase().contains(&needle);
            // (value, sprite to load)
            let shown: Vec<(String, String)> = match picker.tab {
                IconTab::Game => game
                    .iter()
                    .filter(|n| matches(n))
                    .map(|n| {
                        let sprite = host
                            .pack()
                            .and_then(|p| p.visuals())
                            .map_or_else(
                                || format!("{}{n}", t.icon_prefix),
                                |v| v.sprite_name(&t.construct, &t.icon_field, n),
                            );
                        (n.clone(), sprite)
                    })
                    .collect(),
                IconTab::Mod => mods
                    .iter()
                    .filter(|m| matches(&m.value))
                    .map(|m| (m.value.clone(), m.path.clone()))
                    .collect(),
            };
            match (picker.tab, shown.is_empty()) {
                (IconTab::Game, true) if game.is_empty() => style::hint(
                    ui,
                    "No game icons found: the game's install was not found. Type an icon name below.",
                ),
                (IconTab::Mod, true) if mods.is_empty() => style::hint(
                    ui,
                    &match &t.icon_dir {
                        Some(dir) => format!(
                            "No icons of your own yet. Put PNG images in icons/{dir}/ \
                             (icons/{dir}/war.png is written war)."
                        ),
                        None => "This game has no folder for icons of your own.".to_owned(),
                    },
                ),
                (_, true) => style::hint(ui, "No icon matches the search."),
                _ => {}
            }
            let cols = 6;
            let cell = vec2(100.0, 108.0);
            let rows = shown.len().div_ceil(cols);
            egui::ScrollArea::vertical()
                .id_salt("icon-grid")
                .max_height(420.0)
                .auto_shrink([false, true])
                .show_rows(ui, cell.y + 6.0, rows, |ui, range| {
                    for row in range {
                        ui.horizontal(|ui| {
                            for (value, sprite) in shown.iter().skip(row * cols).take(cols) {
                                let (rect, resp) = ui.allocate_exact_size(cell, Sense::click());
                                resp.widget_info(|| {
                                    WidgetInfo::labeled(Role::Button, true, value.as_str())
                                });
                                let resp = resp.on_hover_text(value.as_str());
                                let h = ui.ctx().animate_bool_responsive(resp.id, resp.hovered());
                                let v = ui.visuals();
                                let fill = style::lerp_color(
                                    v.faint_bg_color,
                                    v.widgets.hovered.weak_bg_fill,
                                    h,
                                );
                                ui.painter().rect_filled(rect, CornerRadius::same(4), fill);
                                if *value == current {
                                    ui.painter().rect_stroke(
                                        rect,
                                        CornerRadius::same(4),
                                        Stroke::new(2.0, style::accent(ui)),
                                        StrokeKind::Inside,
                                    );
                                }
                                let img = Rect::from_center_size(
                                    pos2(rect.center().x, rect.top() + 40.0),
                                    vec2(60.0, 68.0) * 0.95,
                                );
                                let tex = host.sprite(ui.ctx(), sprite);
                                draw_icon(ui, img, tex.as_ref(), value, 0.95);
                                let label_rect = Rect::from_min_max(
                                    pos2(rect.left() + 4.0, img.bottom() + 4.0),
                                    rect.max - vec2(4.0, 2.0),
                                );
                                let painter = ui.painter_at(label_rect);
                                let galley = painter.layout(
                                    value.clone(),
                                    FontId::proportional(10.5),
                                    ui.visuals().text_color(),
                                    label_rect.width(),
                                );
                                painter.galley(
                                    pos2(
                                        label_rect.center().x - galley.size().x.min(label_rect.width()) / 2.0,
                                        label_rect.top(),
                                    ),
                                    galley,
                                    Color32::WHITE,
                                );
                                if resp.clicked() {
                                    picked = Some(value.clone());
                                }
                            }
                        });
                    }
                });
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.label("Name:");
                let r = ui.add(
                    egui::TextEdit::singleline(&mut picker.custom)
                        .hint_text("an icon name, e.g. generic_production_bonus")
                        .desired_width(360.0),
                );
                let enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                let ok = ui
                    .add_enabled(!picker.custom.trim().is_empty(), egui::Button::new("Use"))
                    .clicked();
                if (enter || ok) && !picker.custom.trim().is_empty() {
                    picked = Some(picker.custom.trim().to_owned());
                }
            });
        });
        if let Some(name) = picked {
            if name != current {
                out.ops.push(ops::set_value(
                    model,
                    &t.icon_field,
                    &name,
                    default.as_deref(),
                ));
            }
            close = true;
        }
        if close || modal.should_close() {
            self.picker = None;
        }
    }

    // ------------------------------------------------------------ side panel

    #[allow(clippy::too_many_arguments)]
    fn side_panel(
        &mut self,
        ui: &mut Ui,
        host: &mut dyn SpiritHost,
        model: &SpiritModel,
        text: &str,
        t: &TooltipTemplate,
        schema: Option<&ConstructSchema>,
        check: &Option<Arc<CheckOutput>>,
        out: &mut Out,
    ) {
        ui.spacing_mut().item_spacing.y = 6.0;
        let decl = model.path.clone();
        let block_src = |name: &str| {
            model
                .blocks
                .get(name)
                .map(|b| b.source.clone())
                .unwrap_or_default()
        };

        // Settings: who it is for, and the schema's other fields.
        style::section(ui, icon::SLIDERS_HORIZONTAL, "Spirit", |ui| {
            if schema.is_none_or(|s| !matches!(s.for_kind, march_ir::construct::ForKind::None)) {
                style::row(ui, "For country", |ui, _| {
                    if let Some(v) = self.text_input(
                        ui,
                        "for-target",
                        model.for_target(),
                        "any, or e.g. BEL",
                        150.0,
                    ) && let Some(op) = ops::set_for(model, &v)
                    {
                        out.ops.push(op);
                    }
                });
            }
            let shown = [&t.name_field, &t.desc_field, &t.icon_field];
            match schema {
                Some(s) => {
                    for f in s.fields.iter().filter(|f| !shown.contains(&&f.name)) {
                        if let Some(op) = self.field_row(ui, model, f) {
                            out.ops.push(op);
                        }
                    }
                }
                None => checking(ui),
            }
            style::hint(
                ui,
                "The country it is for can always have it; other countries only when it is allowed.",
            );
        });

        // Modifiers: a row per `name = value` line, code for the rest.
        style::section(ui, icon::CHART_LINE_UP, "Modifiers", |ui| {
            self.modifier_rows(ui, host, model, text, t, out);
        });
        if let Some(s) = schema {
            for name in &t.extra_blocks {
                if s.blocks.iter().any(|b| &b.name == name) {
                    style::section(ui, icon::CHART_LINE_UP, &humanize(name), |ui| {
                        host.effect_list(ui, &decl, name, &block_src(name));
                    });
                }
            }
        }

        // Conditions.
        let clauses: Vec<String> = match schema {
            Some(s) => s.clauses.iter().map(|c| c.name.clone()).collect(),
            None => model.clauses.keys().cloned().collect(),
        };
        if !clauses.is_empty() {
            style::section(ui, icon::FUNNEL, "Conditions", |ui| {
                for (i, clause) in clauses.iter().enumerate() {
                    if i > 0 {
                        ui.add_space(6.0);
                    }
                    let (title, help) = clause_text(clause);
                    ui.label(RichText::new(title).strong()).on_hover_text(help);
                    let source = model.clauses.get(clause).cloned().unwrap_or_default();
                    host.condition_list(ui, &decl, clause, &source);
                }
            });
        }

        // Effects.
        let effect_blocks: Vec<String> = match schema {
            Some(s) => s
                .blocks
                .iter()
                .filter(|b| b.name != t.modifiers_block && !t.extra_blocks.contains(&b.name))
                .filter(|b| matches!(b.ctx, march_ir::construct::BlockCtx::Effect))
                .map(|b| b.name.clone())
                .collect(),
            None => Vec::new(),
        };
        if !effect_blocks.is_empty() {
            style::section(ui, icon::LIGHTNING_A, "Effects", |ui| {
                for (i, b) in effect_blocks.iter().enumerate() {
                    if i > 0 {
                        ui.add_space(6.0);
                    }
                    let title = match b.as_str() {
                        "onAdd" => "When added".to_owned(),
                        "onRemove" => "When removed".to_owned(),
                        other => humanize(other),
                    };
                    ui.label(RichText::new(title).strong());
                    host.effect_list(ui, &decl, b, &block_src(b));
                }
            });
        }

        // Used by.
        style::section(ui, icon::ARROW_BEND_DOWN_RIGHT, "Used by", |ui| {
            let Some(check) = check else {
                checking(ui);
                return;
            };
            let fresh = self
                .used
                .as_ref()
                .is_some_and(|u| Arc::ptr_eq(&u.check, check));
            if !fresh {
                let empty = PackData::default();
                let data = host.pack().map_or(&empty, |p| p.data());
                let list = used_by(check, data, &self.decl, &|p| {
                    host.source(p).map(str::to_owned)
                });
                self.used = Some(UsedCache {
                    check: check.clone(),
                    list,
                });
            }
            let list = &self.used.as_ref().expect("filled").list;
            if list.is_empty() {
                style::hint(
                    ui,
                    "Nothing adds, removes or checks this spirit yet. Focuses, decisions and \
                     events that do are listed here.",
                );
            }
            for u in list {
                ui.horizontal(|ui| {
                    use_chip(ui, u.kind);
                    let r = ui
                        .add(
                            egui::Button::new(RichText::new(format!(
                                "{}  {}",
                                icon::ARROW_SQUARE_OUT,
                                u.label
                            )))
                            .frame_when_inactive(false)
                            .truncate(),
                        )
                        .on_hover_text(format!(
                            "{}:{}{}",
                            u.file.display(),
                            u.line,
                            u.call
                                .as_ref()
                                .map(|c| format!(" — {c}"))
                                .unwrap_or_default()
                        ));
                    if r.clicked()
                        && let Some(d) = &u.decl
                    {
                        out.select = Some(d.clone());
                    }
                });
            }
        });
    }

    /// The modifier block as rows: the game's name, the value as written
    /// (coloured good / bad like the game would), a remove button; a line
    /// that is not a plain modifier (a loop, an `if`) shows as code. Ends
    /// with the grouped modifier picker.
    fn modifier_rows(
        &mut self,
        ui: &mut Ui,
        host: &mut dyn SpiritHost,
        model: &SpiritModel,
        text: &str,
        t: &TooltipTemplate,
        out: &mut Out,
    ) {
        let block = t.modifiers_block.as_str();
        let palette = march_studio_ui::Theme::current(ui.ctx()).palette.clone();
        let (lines, statements) = model
            .blocks
            .get(block)
            .map(|b| (b.lines.clone(), b.statements.clone()))
            .unwrap_or_default();
        if lines.is_empty() {
            style::hint(ui, "No modifiers yet.");
        }
        let empty = PackData::default();
        for (i, (line, stmt)) in lines.iter().zip(&statements).enumerate() {
            let Some(entry) = line else {
                style::code_box(ui, &dedent(stmt));
                continue;
            };
            let data = host.pack().map_or(&empty, |p| p.data());
            let shown = modifier_line(data, &entry.name, &entry.value);
            let tone = match shown.tone {
                Tone::Good => palette.success,
                Tone::Bad => palette.error,
                Tone::Neutral => palette.text_weak,
            };
            ui.horizontal(|ui| {
                let (dot, _) = ui.allocate_exact_size(vec2(8.0, 18.0), Sense::hover());
                ui.painter().circle_filled(dot.center(), 3.0, tone);
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    let what = format!("Remove modifier {}", shown.label);
                    let x = ui
                        .add(
                            egui::Button::new(RichText::new(icon::X).color(style::weak(ui)))
                                .frame_when_inactive(false)
                                .min_size(vec2(22.0, 22.0)),
                        )
                        .on_hover_text(&what);
                    x.widget_info(|| WidgetInfo::labeled(Role::Button, true, &what));
                    if x.clicked()
                        && let Some(op) = ops::remove_line(model, text, block, i)
                    {
                        out.ops.push(op);
                    }
                    if let Some(v) = self.text_input_colored(
                        ui,
                        &format!("modifier-{i}"),
                        &entry.value,
                        "value",
                        76.0,
                        Some(tone),
                    ) && let Some(op) = ops::set_line_value(model, block, i, &v)
                    {
                        out.ops.push(op);
                    }
                    ui.with_layout(egui::Layout::left_to_right(Align::Center), |ui| {
                        ui.add(egui::Label::new(RichText::new(&shown.label)).truncate())
                            .on_hover_text(format!(
                                "{} = {}  ({})",
                                entry.name, entry.value, shown.value
                            ));
                    });
                });
            });
        }
        ui.add_space(2.0);
        // The Inspector draws a label without "+ " as its full-width add button.
        let label = "Add modifier";
        if let Some(stmt) = host.modifier_menu(ui, self.id().with("side-add-modifier"), label)
            && let Some(op) = ops::add_modifier(model, text, block, &stmt)
        {
            out.ops.push(op);
        }
    }

    /// One schema field as a control (bools as toggles, the rest as text).
    fn field_row(&mut self, ui: &mut Ui, model: &SpiritModel, f: &FieldSchema) -> Option<EditOp> {
        let default = f.default.clone();
        let current = model.field_source(&f.name).map(str::to_owned);
        let value = current.or_else(|| default.clone()).unwrap_or_default();
        let label = humanize(&f.name);
        let key = format!("field/{}", f.name);
        style::row(ui, &label, |ui, _| match &f.ty {
            Type::Bool => {
                let mut on = value.trim() == "true";
                let r = style::toggle(ui, &mut on, &label);
                r.changed().then(|| {
                    ops::set_value(
                        model,
                        &f.name,
                        if on { "true" } else { "false" },
                        default.as_deref(),
                    )
                })
            }
            Type::String => {
                let text = match model.field_text(&f.name) {
                    TextValue::Literal(s) => s,
                    _ => value.trim_matches('"').to_owned(),
                };
                self.text_input(ui, &key, &text, "", 170.0)
                    .and_then(|v| ops::set_text(model, &f.name, &v, default.is_none()))
            }
            _ => self
                .text_input(ui, &key, &value, "", 170.0)
                .map(|v| ops::set_value(model, &f.name, &v, default.as_deref())),
        })
    }

    /// A text input committed on Enter or when it loses focus.
    fn text_input(
        &mut self,
        ui: &mut Ui,
        key: &str,
        current: &str,
        hint: &str,
        width: f32,
    ) -> Option<String> {
        self.text_input_colored(ui, key, current, hint, width, None)
    }

    /// [`Self::text_input`] with its text in `color`.
    fn text_input_colored(
        &mut self,
        ui: &mut Ui,
        key: &str,
        current: &str,
        hint: &str,
        width: f32,
        color: Option<Color32>,
    ) -> Option<String> {
        let id = self.id().with(("spirit-input", key));
        let buf = self
            .buffers
            .entry(key.to_owned())
            .or_insert_with(|| current.to_owned());
        let mut edit = egui::TextEdit::singleline(buf)
            .id(id)
            .hint_text(hint)
            .desired_width(width);
        if let Some(c) = color {
            edit = edit.text_color(c);
        }
        let r = ui.add(edit);
        if r.lost_focus() {
            let v = self.buffers.remove(key).unwrap_or_default();
            return (v != current).then_some(v);
        }
        if !r.has_focus() {
            self.buffers.insert(key.to_owned(), current.to_owned());
        }
        None
    }
}

/// Statements one per line without their indentation.
fn dedent(source: &str) -> String {
    source.lines().map(str::trim).collect::<Vec<_>>().join("\n")
}

/// What a text slot committed.
struct Committed {
    text: String,
    code: bool,
}

impl Committed {
    fn into_op(self, model: &SpiritModel, field: &str, required: bool) -> Option<EditOp> {
        if self.code {
            ops::set_code(model, field, &self.text)
        } else {
            ops::set_text(model, field, &self.text, required)
        }
    }
}

/// The value of a text field: (display text, is code).
fn display(model: &SpiritModel, field: &str) -> (String, bool) {
    match model.field_text(field) {
        TextValue::Literal(s) => (s, false),
        TextValue::Code(c) => (c, true),
        TextValue::Missing => (String::new(), false),
    }
}

/// An icon, or a drawn stand-in when its sprite is missing.
fn draw_icon(ui: &Ui, rect: Rect, tex: Option<&egui::TextureHandle>, value: &str, scale: f32) {
    let painter = ui.painter();
    match tex {
        Some(tex) => {
            painter.image(
                tex.id(),
                rect,
                Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)),
                Color32::WHITE,
            );
        }
        None => {
            painter.rect_filled(rect, CornerRadius::same(3), Color32::from_rgb(58, 54, 44));
            painter.rect_stroke(
                rect,
                CornerRadius::same(3),
                Stroke::new(1.0, Color32::from_rgb(120, 108, 80)),
                StrokeKind::Inside,
            );
            let glyph_y = if value.is_empty() { 6.0 } else { 0.0 };
            painter.text(
                rect.center() - vec2(0.0, glyph_y * scale),
                Align2::CENTER_CENTER,
                icon::FLAG_BANNER,
                FontId::proportional(22.0 * scale),
                Color32::from_rgb(196, 178, 132),
            );
            if value.is_empty() {
                painter.text(
                    rect.center_bottom() - vec2(0.0, 10.0 * scale),
                    Align2::CENTER_CENTER,
                    "no icon",
                    FontId::proportional(9.5 * scale),
                    Color32::from_rgb(170, 156, 120),
                );
            }
        }
    }
}

/// "Hidden: not shown in game".
fn banner(ui: &mut Ui, width: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(width, 26.0), Sense::hover());
    let r = Rect::from_center_size(rect.center(), vec2(width.min(330.0), 26.0));
    ui.painter()
        .rect_filled(r, CornerRadius::same(13), ui.visuals().warn_fg_color);
    ui.painter().text(
        r.center(),
        Align2::CENTER_CENTER,
        format!("{}  Hidden: the game does not show it", icon::EYE_SLASH),
        FontId::proportional(12.5),
        ui.visuals().extreme_bg_color,
    );
}

/// What the value colours mean.
fn legend(ui: &mut Ui, t: &TooltipTemplate) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 5.0;
        for (c, text) in [
            (t.good, "good for the country"),
            (t.bad, "bad"),
            (t.neutral, "neutral"),
        ] {
            let (r, _) = ui.allocate_exact_size(vec2(9.0, 9.0), Sense::hover());
            ui.painter().circle_filled(r.center(), 4.0, color(c));
            ui.label(RichText::new(text).size(11.5).color(style::weak(ui)));
            ui.add_space(6.0);
        }
        ui.label(
            RichText::new("— as the game colours them")
                .size(11.5)
                .color(style::weak(ui)),
        );
    });
}

/// A small "adds" / "removes" / "checks" chip.
fn use_chip(ui: &mut Ui, kind: UseKind) {
    let v = ui.visuals();
    let c = match kind {
        UseKind::Adds => Color32::from_rgb(110, 180, 100),
        UseKind::Removes => Color32::from_rgb(220, 110, 96),
        UseKind::Checks => style::accent(ui),
        UseKind::Mentions => v.weak_text_color(),
    };
    egui::Frame::new()
        .fill(alpha(c, 36))
        .stroke(Stroke::new(1.0, alpha(c, 130)))
        .corner_radius(CornerRadius::same(3))
        .inner_margin(egui::Margin::symmetric(5, 0))
        .show(ui, |ui| {
            ui.set_min_width(52.0);
            ui.label(RichText::new(kind.verb()).size(10.5).strong().color(c));
        });
}

/// Title and help of a clause.
fn clause_text(name: &str) -> (String, &'static str) {
    match name {
        "allowed" => (
            "Allowed".into(),
            "Which countries can have it at all (checked once, at game start).",
        ),
        "allowedCivilWar" => (
            "Kept in a civil war when".into(),
            "Whether the breakaway side of a civil war keeps it.",
        ),
        "available" => (
            "Active while".into(),
            "Its modifiers apply only while this holds.",
        ),
        "visible" => (
            "Shown while".into(),
            "Shown to the player only while this holds.",
        ),
        "cancelIf" => (
            "Removed when".into(),
            "The game removes the spirit when this becomes true.",
        ),
        other => (humanize(other), ""),
    }
}

fn field_default(schema: Option<&ConstructSchema>, field: &str) -> Option<String> {
    schema?
        .fields
        .iter()
        .find(|f| f.name == field)?
        .default
        .clone()
}

/// The game ID the checker gave the spirit.
fn generated_id(check: &CheckOutput, decl: &DeclPath) -> Option<String> {
    let (keyword, name) = decl.segments.last()?;
    let file = decl.file.to_string_lossy().replace('\\', "/");
    check
        .symbols
        .defs
        .iter()
        .find(|d| {
            d.name == *name
                && d.kind == march_sema::symbols::DefKind::Declaration(keyword.clone())
                && check.files.get(&d.span.file).map(String::as_str) == Some(file.as_str())
        })
        .and_then(|d| d.generated_ids.first().cloned())
}

fn checking(ui: &mut Ui) {
    ui.horizontal(|ui| {
        ui.add(egui::Spinner::new().size(12.0));
        style::hint(ui, "Checking…");
    });
}

fn chip(ui: &mut Ui, text: &str) {
    let accent = style::accent(ui);
    egui::Frame::new()
        .fill(alpha(accent, 40))
        .stroke(Stroke::new(1.0, alpha(accent, 140)))
        .corner_radius(CornerRadius::same(3))
        .inner_margin(egui::Margin::symmetric(6, 1))
        .show(ui, |ui| {
            ui.label(
                RichText::new(text)
                    .size(10.5)
                    .strong()
                    .color(accent)
                    .extra_letter_spacing(1.0),
            );
        });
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mod_icons_are_named_by_their_path() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("icons/ideas/army");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(tmp.path().join("icons/ideas/war.png"), b"x").unwrap();
        std::fs::write(dir.join("tanks.PNG"), b"x").unwrap();
        std::fs::write(dir.join("notes.txt"), b"x").unwrap();
        let list = mod_icons(tmp.path(), "ideas");
        assert_eq!(
            list,
            vec![
                ModIcon {
                    value: "army_tanks".into(),
                    path: "icons/ideas/army/tanks.PNG".into(),
                },
                ModIcon {
                    value: "war".into(),
                    path: "icons/ideas/war.png".into(),
                },
            ]
        );
        assert!(mod_icons(tmp.path(), "nothing").is_empty());
    }
}
