//! The event editor: an in-game-like window drawn from the pack's template
//! (click any text to edit it, click the picture to pick another, hover an
//! option for move/remove), and a side panel with the rest of the event
//! (fires for, when, firing, flags, effects, options, fired by).
//!
//! Every frame reads the event from the document text; every gesture becomes
//! an `EditOp` (see `ops`), applied through the host after drawing.

use crate::fired_by::{FiredBy, fired_by};
use crate::host::EventHost;
use crate::icons as icon;
use crate::map_pick;
use crate::model::{EventModel, TextValue};
use crate::ops;
use crate::style::{self, alpha};
use egui::text::{CCursor, CCursorRange};
use egui::{
    Align, Align2, Color32, CornerRadius, FontFamily, FontId, Id, Key, Pos2, Rect, RichText, Role,
    Sense, Shadow, Stroke, StrokeKind, Ui, UiBuilder, WidgetInfo, pos2, vec2,
};
use march_edit::{DeclPath, EditOp};
use march_gamepack::visuals::{
    EventWindowTemplate, FontRole, Rect as TRect, TextAlign, TextStyle, Visuals,
};
use march_ir::construct::{ConstructSchema, FieldSchema};
use march_ir::types::{Type, UnitKind};
use march_sema::CheckOutput;
use march_studio_ui::PickRequest;
use std::collections::HashMap;
use std::sync::Arc;

/// What is being edited in place.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Target {
    Field(String),
    Option(usize),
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

#[derive(Debug, Default)]
struct Picker {
    search: String,
    custom: String,
}

/// Result of one frame: edits to apply and a declaration to select.
#[derive(Default)]
struct Out {
    ops: Vec<EditOp>,
    select: Option<DeclPath>,
    /// Map picker requests (🗺️ buttons).
    picks: Vec<PickRequest>,
}

/// Fired-by list for one check result.
struct FiredCache {
    check: Arc<CheckOutput>,
    event: DeclPath,
    list: Vec<FiredBy>,
}

pub struct EventView {
    pub event: DeclPath,
    editing: Option<Editing>,
    picker: Option<Picker>,
    selected_option: usize,
    /// Picture names offered by the picker (loaded when first opened).
    catalog: Option<Vec<String>>,
    /// Text inputs of the side panel while they are being typed in.
    buffers: HashMap<String, String>,
    fired: Option<FiredCache>,
}

/// A layout without game art for packs without visuals.
pub fn generic_template() -> EventWindowTemplate {
    use march_gamepack::visuals::Rect as R;
    let ink = [40, 36, 30, 255];
    EventWindowTemplate {
        construct: "event".into(),
        title_field: "title".into(),
        desc_field: "desc".into(),
        picture_field: "picture".into(),
        option_child: "option".into(),
        triggered_field: None,
        mtth_field: None,
        hidden_field: Some("hidden".into()),
        size: (560.0, 420.0),
        title: R::new(20.0, 24.0, 520.0, 34.0),
        title_style: TextStyle {
            size: 22.0,
            color: ink,
            font: FontRole::Heading,
            align: TextAlign::Center,
        },
        desc: R::new(28.0, 72.0, 504.0, 110.0),
        desc_style: TextStyle {
            size: 15.0,
            color: ink,
            font: FontRole::Body,
            align: TextAlign::Left,
        },
        picture: R::new(20.0, 196.0, 200.0, 170.0),
        options: R::new(236.0, 200.0, 300.0, 38.0),
        option_step: 46.0,
        option_style: TextStyle {
            size: 15.0,
            color: [236, 232, 220, 255],
            font: FontRole::Body,
            align: TextAlign::Center,
        },
        option_sprite: None,
        frame: Vec::new(),
        paper: [226, 218, 198, 255],
        ink,
        border: [70, 66, 58, 255],
        option_fill: [74, 78, 70, 255],
    }
}

fn color(c: [u8; 4]) -> Color32 {
    Color32::from_rgba_unmultiplied(c[0], c[1], c[2], c[3])
}

fn font(ui: &Ui, style: &TextStyle, scale: f32) -> FontId {
    let size = style.size * scale;
    match style.font {
        FontRole::Typewriter => FontId::new(size, FontFamily::Monospace),
        FontRole::Heading => style::heading_font(ui, size),
        FontRole::Body => FontId::proportional(size),
    }
}

/// `30 days` / `30` → 30.
fn parse_days(src: &str) -> Option<i64> {
    let s = src.trim();
    let s = s
        .strip_suffix("days")
        .or_else(|| s.strip_suffix("day"))
        .unwrap_or(s);
    s.trim().parse().ok()
}

/// `fireOnlyOnce` → "Fire only once".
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

/// Where the window's parts are, in screen space.
struct Geometry {
    origin: Pos2,
    scale: f32,
    /// Extra description height (window units).
    growth: f32,
    /// Extra height for options beyond the base window.
    extra: f32,
}

impl Geometry {
    fn rect(&self, r: &TRect, shift: f32, add_h: f32) -> Rect {
        Rect::from_min_size(
            self.origin + vec2(r.x, r.y + shift) * self.scale,
            vec2(r.w, r.h + add_h) * self.scale,
        )
    }
}

impl EventView {
    /// Base id of this view's widgets (several events can be open at once).
    fn id(&self) -> Id {
        Id::unique(("march-studio-event", &self.event))
    }

    pub fn new(event: DeclPath) -> Self {
        EventView {
            event,
            editing: None,
            picker: None,
            selected_option: 0,
            catalog: None,
            buffers: HashMap::new(),
            fired: None,
        }
    }

    /// Draws the editor against any host (the Studio, or a test fake).
    pub fn ui_with(&mut self, ui: &mut Ui, host: &mut dyn EventHost) {
        let visuals: Option<&dyn Visuals> = host.pack().and_then(|p| p.visuals());
        let pack_template = visuals.and_then(|v| v.event_window()).cloned();
        let keyword = self
            .event
            .segments
            .last()
            .map(|s| s.0.clone())
            .unwrap_or_default();
        let template = pack_template
            .filter(|t| t.construct == keyword)
            .unwrap_or_else(generic_template);
        let Some(text) = host.source(&self.event.file).map(str::to_owned) else {
            empty_state(
                ui,
                icon::FILE_DASHED,
                "File not open",
                &format!("{} is not part of this project.", self.event.file.display()),
            );
            return;
        };
        let Some(model) = EventModel::read(&text, &self.event, &template.option_child) else {
            empty_state(
                ui,
                icon::QUESTION,
                "Event not found",
                "It was renamed or removed. Pick it again in the Hierarchy.",
            );
            return;
        };
        if self.selected_option >= model.options.len() {
            self.selected_option = model.options.len().saturating_sub(1);
        }
        let check = host.check();
        let schema = |kw: &str| {
            check
                .as_ref()
                .and_then(|c| c.constructs.iter().find(|s| s.keyword == kw).cloned())
        };
        let (event_schema, option_schema) =
            (schema(&model.keyword), schema(&template.option_child));
        let mut out = Out::default();

        let full = ui.available_rect_before_wrap();
        let side_w = (full.width() * 0.4)
            .clamp(300.0, 400.0)
            .min(full.width() * 0.5);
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
                .id_salt("event-preview")
                .auto_shrink(false)
                .show(ui, |ui| {
                    self.preview(
                        ui,
                        host,
                        &model,
                        &template,
                        event_schema.as_ref(),
                        check.as_deref(),
                        &mut out,
                    );
                });
        });
        ui.scope_builder(UiBuilder::new().max_rect(right), |ui| {
            egui::ScrollArea::vertical()
                .id_salt("event-side")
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
                                event_schema.as_ref(),
                                option_schema.as_ref(),
                                &check,
                                &mut out,
                            );
                        });
                });
        });
        ui.allocate_rect(full, Sense::hover());
        self.picker_modal(ui, host, &model, &template, event_schema.as_ref(), &mut out);

        for op in out.ops {
            host.apply(op);
        }
        for req in out.picks {
            host.request_pick(req);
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
        host: &mut dyn EventHost,
        model: &EventModel,
        t: &EventWindowTemplate,
        schema: Option<&ConstructSchema>,
        check: Option<&CheckOutput>,
        out: &mut Out,
    ) {
        let avail_w = ui.available_width();
        self.header(ui, model, check);
        ui.add_space(8.0);
        let scale = ((avail_w - 64.0) / t.size.0).clamp(0.55, 1.35);

        // Description height decides everything below it.
        let desc_value = self.display(model, &t.desc_field);
        let desc_font = font(ui, &t.desc_style, scale);
        let desc_text = match &self.editing {
            Some(e) if e.target == Target::Field(t.desc_field.clone()) => e.buffer.clone(),
            _ => desc_value.0.clone(),
        };
        let galley = ui.painter().layout(
            desc_text + "\n",
            desc_font.clone(),
            Color32::WHITE,
            t.desc.w * scale,
        );
        let growth = (galley.size().y / scale - t.desc.h).max(0.0);
        let n = model.options.len();
        let needed = t.options.y + growth + n as f32 * t.option_step + t.options.h + 10.0;
        let extra = (needed - (t.size.1 + growth)).max(0.0);
        let size = vec2(t.size.0, t.size.1 + growth + extra) * scale;

        let (outer, _) = ui.allocate_exact_size(vec2(avail_w, size.y + 40.0), Sense::hover());
        let origin = pos2(outer.center().x - size.x / 2.0, outer.min.y + 8.0);
        let window = Rect::from_min_size(origin, size);
        let g = Geometry {
            origin,
            scale,
            growth,
            extra,
        };
        self.frame(ui, host, t, &g, window);

        // Title.
        let title_rect = g.rect(&t.title, 0.0, 0.0);
        let title_font = font(ui, &t.title_style, scale);
        if let Some(new) = self.text_slot(
            ui,
            title_rect,
            Target::Field(t.title_field.clone()),
            self.display(model, &t.title_field),
            title_font,
            &t.title_style,
            false,
            "Click to add a title",
        ) {
            out.ops.push(new.into_op(model, &t.title_field));
        }

        // Description.
        let desc_rect = g.rect(&t.desc, 0.0, growth);
        if let Some(new) = self.text_slot(
            ui,
            desc_rect,
            Target::Field(t.desc_field.clone()),
            desc_value,
            desc_font,
            &t.desc_style,
            true,
            "Click to write the description",
        ) {
            out.ops.push(new.into_op(model, &t.desc_field));
        }

        // Picture.
        let pic_rect = g.rect(&t.picture, growth, 0.0);
        let value = model
            .field_source(&t.picture_field)
            .map(str::to_owned)
            .or_else(|| field_default(schema, &t.picture_field))
            .unwrap_or_default();
        self.picture(ui, host, t, pic_rect, &value);

        // Options.
        for (i, o) in model.options.iter().enumerate() {
            let slot = TRect {
                y: t.options.y + i as f32 * t.option_step,
                ..t.options
            };
            let r = g.rect(&slot, growth, 0.0);
            self.option_slot(ui, host, model, t, i, &o.text, r, out);
        }
        let add = TRect {
            y: t.options.y + n as f32 * t.option_step,
            ..t.options
        };
        let add_rect = g.rect(&add, growth, 0.0).shrink2(vec2(6.0, 2.0));
        let resp = ui
            .interact(add_rect, self.id().with("event-add-option"), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Add option"));
        let hover = ui.ctx().animate_bool_responsive(resp.id, resp.hovered());
        let ink = color(t.ink);
        let a = (90.0 + 120.0 * hover) as u8;
        dashed_rect(ui, add_rect, Stroke::new(1.2, alpha(ink, a)), 2.0 * scale);
        ui.painter().text(
            add_rect.center(),
            Align2::CENTER_CENTER,
            format!("{}  Add option", icon::PLUS),
            FontId::proportional(13.5 * scale.max(0.8)),
            alpha(ink, a.saturating_add(30)),
        );
        if resp.clicked() {
            self.selected_option = n;
            out.ops.push(ops::add_option(model, &t.option_child));
        }

        // Hidden events show no window in game.
        let hidden = t
            .hidden_field
            .as_ref()
            .and_then(|f| model.field_source(f))
            .is_some_and(|v| v.trim() == "true");
        if hidden {
            let banner = Rect::from_center_size(
                pos2(window.center().x, window.top() - 2.0),
                vec2(300.0, 26.0),
            );
            ui.painter()
                .rect_filled(banner, CornerRadius::same(13), ui.visuals().warn_fg_color);
            ui.painter().text(
                banner.center(),
                Align2::CENTER_CENTER,
                format!("{}  Hidden: no window is shown in game", icon::EYE_SLASH),
                FontId::proportional(12.5),
                ui.visuals().extreme_bg_color,
            );
        }
        let _ = extra;
    }

    fn header(&self, ui: &mut Ui, model: &EventModel, check: Option<&CheckOutput>) {
        let id = check.and_then(|c| generated_id(c, &self.event));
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
            // The hint only where it fits next to the name and ID.
            if ui.available_width() > 200.0 {
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    ui.add_space(8.0);
                    style::hint(ui, "Click any text to edit it");
                    ui.label(RichText::new(icon::CURSOR_CLICK).color(style::weak(ui)));
                });
            }
        });
    }

    /// Window background: the pack's frame art, or a drawn paper sheet.
    fn frame(
        &self,
        ui: &mut Ui,
        host: &mut dyn EventHost,
        t: &EventWindowTemplate,
        g: &Geometry,
        window: Rect,
    ) {
        let painter = ui.painter();
        let shadow = Shadow {
            offset: [0, 8],
            blur: 28,
            spread: 2,
            color: Color32::from_black_alpha(110),
        };
        painter.add(shadow.as_shape(window.shrink(4.0), CornerRadius::same(6)));
        let art: Option<Vec<_>> = t
            .frame
            .iter()
            .map(|p| host.sprite(ui.ctx(), &p.sprite).map(|tex| (p, tex)))
            .collect();
        let uv = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
        match art {
            Some(pieces) if !pieces.is_empty() => {
                let last_bottom = pieces
                    .iter()
                    .map(|(p, _)| p.rect.bottom())
                    .fold(0.0, f32::max);
                for (p, tex) in pieces {
                    let r = &p.rect;
                    let below = r.y >= t.desc.bottom() - 0.5;
                    let spans = r.y < t.desc.bottom() && r.bottom() > t.desc.y + 0.5;
                    let shift = if below { g.growth } else { 0.0 };
                    let mut add = if spans { g.growth } else { 0.0 };
                    if (r.bottom() - last_bottom).abs() < 0.5 {
                        add += g.extra;
                    }
                    let rect = g.rect(r, shift, add);
                    painter.image(tex.id(), rect, uv, Color32::WHITE);
                }
            }
            _ => {
                let paper = color(t.paper);
                let border = color(t.border);
                painter.rect_filled(window, CornerRadius::same(5), border);
                let sheet = window.shrink(7.0 * g.scale.max(0.7));
                // Paper with a soft light-to-shadow gradient.
                let top = style::lerp_color(paper, Color32::WHITE, 0.10);
                let bottom = style::lerp_color(paper, Color32::BLACK, 0.10);
                let mut mesh = egui::Mesh::default();
                for (p, c) in [
                    (sheet.left_top(), top),
                    (sheet.right_top(), top),
                    (sheet.right_bottom(), bottom),
                    (sheet.left_bottom(), bottom),
                ] {
                    mesh.colored_vertex(p, c);
                }
                mesh.add_triangle(0, 1, 2);
                mesh.add_triangle(0, 2, 3);
                painter.add(mesh);
                // Darker edges give the sheet some depth.
                for i in 0..4 {
                    let a = 26 - i * 6;
                    painter.rect_stroke(
                        sheet.shrink(i as f32 * 2.0),
                        CornerRadius::same(2),
                        Stroke::new(2.0, Color32::from_black_alpha(a as u8)),
                        StrokeKind::Inside,
                    );
                }
                // A clip at the top.
                let clip = Rect::from_center_size(
                    pos2(window.center().x, window.top() + 6.0 * g.scale),
                    vec2(90.0, 20.0) * g.scale,
                );
                painter.rect_filled(clip, CornerRadius::same(4), border);
                painter.rect_stroke(
                    clip,
                    CornerRadius::same(4),
                    Stroke::new(1.0, Color32::from_white_alpha(30)),
                    StrokeKind::Inside,
                );
                // Rule under the title.
                let y = g.rect(&t.title, 0.0, 0.0).bottom() + 6.0 * g.scale;
                let x = sheet.x_range().shrink(40.0 * g.scale);
                painter.hline(x, y, Stroke::new(1.0, alpha(color(t.ink), 70)));
            }
        }
    }

    /// The value of a text field: (display text, is code).
    fn display(&self, model: &EventModel, field: &str) -> (String, bool) {
        match model.field_text(field) {
            TextValue::Literal(s) => (s, false),
            TextValue::Code(c) => (c, true),
            TextValue::Missing => (String::new(), false),
        }
    }

    /// A click-to-edit text area. Returns the committed text when changed.
    #[allow(clippy::too_many_arguments)]
    fn text_slot(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        target: Target,
        (value, code): (String, bool),
        font: FontId,
        style: &TextStyle,
        multiline: bool,
        placeholder: &str,
    ) -> Option<Committed> {
        let ink = color(style.color);
        let id = self.id().with(("event-text", &target));
        if let Some(edit) = self.editing.as_mut().filter(|e| e.target == target) {
            let edit_id = id.with("edit");
            let accent = style::accent(ui);
            ui.painter().rect(
                rect.expand(4.0),
                CornerRadius::same(3),
                Color32::from_white_alpha(70),
                Stroke::new(1.5, accent),
                StrokeKind::Outside,
            );
            let font = if edit.code {
                FontId::monospace(font.size * 0.85)
            } else {
                font
            };
            let align = match style.align {
                TextAlign::Center if !multiline => Align2::CENTER_CENTER,
                _ if !multiline => Align2::LEFT_CENTER,
                _ => Align2::LEFT_TOP,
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
            .align(align)
            .desired_width(rect.width())
            .margin(egui::Margin::ZERO);
            let resp = ui.put(rect, te);
            if !edit.started {
                edit.started = true;
                resp.request_focus();
                if let Some(mut state) = egui::TextEdit::load_state(ui.ctx(), edit_id) {
                    let range = if multiline {
                        CCursorRange::one(CCursor::new(edit.buffer.chars().count()))
                    } else {
                        CCursorRange::select_all_str(&edit.buffer)
                    };
                    state.cursor.set_char_range(Some(range));
                    state.store(ui.ctx(), edit_id);
                } else {
                    let mut state = egui::text_edit::TextEditState::default();
                    state
                        .cursor
                        .set_char_range(Some(CCursorRange::select_all_str(&edit.buffer)));
                    state.store(ui.ctx(), edit_id);
                }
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

        let resp = ui
            .interact(rect, id, Sense::click())
            .on_hover_cursor(egui::CursorIcon::Text);
        let label = if value.is_empty() {
            placeholder.to_owned()
        } else {
            value.clone()
        };
        resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, &label));
        let hover = ui.ctx().animate_bool_responsive(resp.id, resp.hovered());
        if hover > 0.0 {
            ui.painter().rect_filled(
                rect.expand(3.0),
                CornerRadius::same(3),
                alpha(ink, (22.0 * hover) as u8),
            );
        }
        let painter = ui.painter_at(rect.expand(2.0));
        let (text, color, font) = if value.is_empty() {
            (
                placeholder.to_owned(),
                alpha(ink, 110),
                FontId::new(font.size * 0.8, FontFamily::Proportional),
            )
        } else if code {
            (
                value.clone(),
                alpha(ink, 200),
                FontId::monospace(font.size * 0.8),
            )
        } else {
            (value.clone(), ink, font)
        };
        let wrap = if multiline {
            rect.width()
        } else {
            f32::INFINITY
        };
        let galley = painter.layout(text, font, color, wrap);
        let pos = match (style.align, multiline) {
            (TextAlign::Center, false) => pos2(
                rect.center().x - galley.size().x / 2.0,
                rect.center().y - galley.size().y / 2.0,
            ),
            (_, false) => pos2(rect.left(), rect.center().y - galley.size().y / 2.0),
            _ => rect.min,
        };
        painter.galley(pos, galley, color);
        if code {
            let badge = Rect::from_min_size(rect.right_top() + vec2(-24.0, -2.0), vec2(22.0, 16.0));
            painter.rect_filled(badge, CornerRadius::same(3), alpha(ink, 40));
            painter.text(
                badge.center(),
                Align2::CENTER_CENTER,
                icon::CODE,
                FontId::proportional(11.0),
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

    fn picture(
        &mut self,
        ui: &mut Ui,
        host: &mut dyn EventHost,
        t: &EventWindowTemplate,
        rect: Rect,
        value: &str,
    ) {
        let visuals = host.pack().and_then(|p| p.visuals());
        let sprite = visuals.map_or_else(
            || value.to_owned(),
            |v| v.sprite_name(&t.construct, &t.picture_field, value),
        );
        let tex = (!value.is_empty())
            .then(|| host.sprite(ui.ctx(), &sprite))
            .flatten();
        let painter = ui.painter();
        match &tex {
            Some(tex) => {
                painter.image(
                    tex.id(),
                    rect,
                    Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)),
                    Color32::WHITE,
                );
            }
            None => {
                // A photo print: light border around a sepia plate.
                let print = rect.shrink(6.0);
                painter.add(
                    Shadow {
                        offset: [1, 3],
                        blur: 8,
                        spread: 0,
                        color: Color32::from_black_alpha(90),
                    }
                    .as_shape(print, CornerRadius::same(2)),
                );
                painter.rect_filled(
                    print,
                    CornerRadius::same(2),
                    Color32::from_rgb(236, 230, 214),
                );
                let plate = print.shrink(7.0);
                painter.rect_filled(plate, CornerRadius::same(1), Color32::from_rgb(74, 66, 52));
                painter.text(
                    rect.center() - vec2(0.0, 12.0),
                    Align2::CENTER_CENTER,
                    icon::IMAGE,
                    FontId::proportional(30.0),
                    Color32::from_rgb(180, 168, 140),
                );
                let name = if value.is_empty() {
                    "No picture"
                } else {
                    value
                };
                let galley = painter.layout(
                    name.to_owned(),
                    FontId::proportional(11.0),
                    Color32::from_rgb(200, 190, 165),
                    rect.width() - 12.0,
                );
                let pos = pos2(
                    rect.center().x - galley.size().x / 2.0,
                    rect.center().y + 14.0,
                );
                painter.galley(pos, galley, Color32::WHITE);
            }
        }
        let resp = ui
            .interact(rect, self.id().with("event-picture"), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(if value.is_empty() {
                "No picture"
            } else {
                value
            });
        resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Change picture"));
        let hover = ui.ctx().animate_bool_responsive(resp.id, resp.hovered());
        if hover > 0.0 {
            let painter = ui.painter();
            painter.rect_filled(
                rect,
                CornerRadius::same(2),
                Color32::from_black_alpha((140.0 * hover) as u8),
            );
            painter.text(
                rect.center(),
                Align2::CENTER_CENTER,
                format!("{}  Change picture", icon::IMAGES),
                FontId::proportional(14.0),
                Color32::from_white_alpha((255.0 * hover) as u8),
            );
        }
        if resp.clicked() {
            self.picker = Some(Picker::default());
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn option_slot(
        &mut self,
        ui: &mut Ui,
        host: &mut dyn EventHost,
        model: &EventModel,
        t: &EventWindowTemplate,
        i: usize,
        text: &str,
        r: Rect,
        out: &mut Out,
    ) {
        let selected = i == self.selected_option;
        let art = t
            .option_sprite
            .as_ref()
            .and_then(|s| host.sprite(ui.ctx(), s));
        let painter = ui.painter();
        match art {
            Some(tex) => {
                painter.image(
                    tex.id(),
                    r,
                    Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)),
                    Color32::WHITE,
                );
            }
            None => {
                let fill = color(t.option_fill);
                painter.rect_filled(r, CornerRadius::same(3), fill);
                let top = Rect::from_min_size(r.min, vec2(r.width(), r.height() / 2.0));
                painter.rect_filled(top, CornerRadius::same(3), Color32::from_white_alpha(10));
                painter.rect_stroke(
                    r,
                    CornerRadius::same(3),
                    Stroke::new(1.0, Color32::from_black_alpha(140)),
                    StrokeKind::Inside,
                );
            }
        }
        if selected {
            painter.rect_stroke(
                r.expand(2.0),
                CornerRadius::same(4),
                Stroke::new(2.0, style::accent(ui)),
                StrokeKind::Outside,
            );
        }
        let style = &t.option_style;
        let editing = self
            .editing
            .as_ref()
            .is_some_and(|e| e.target == Target::Option(i));
        let id = self.id().with(("event-option", i));
        // Controls appear on hover: up, down, remove.
        let controls = Rect::from_min_max(pos2(r.right() - 66.0, r.top()), r.max);
        let hovered = ui.rect_contains_pointer(r);
        if editing || !selected {
            // Unselected: a click selects. Editing: the text slot handles it.
            if !editing {
                let resp = ui
                    .interact(r, id, Sense::click())
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, text));
                if resp.clicked() {
                    self.selected_option = i;
                }
                let h = ui.ctx().animate_bool_responsive(resp.id, resp.hovered());
                if h > 0.0 {
                    ui.painter().rect_filled(
                        r,
                        CornerRadius::same(3),
                        Color32::from_white_alpha((18.0 * h) as u8),
                    );
                }
                let font = font(ui, style, self.scale_of(r, t));
                ui.painter_at(r).text(
                    r.center(),
                    Align2::CENTER_CENTER,
                    text,
                    font,
                    color(style.color),
                );
            } else {
                let font = font(ui, style, self.scale_of(r, t));
                let inner = r.shrink2(vec2(10.0, 0.0));
                if let Some(new) = self.text_slot(
                    ui,
                    inner,
                    Target::Option(i),
                    (text.to_owned(), false),
                    font,
                    style,
                    false,
                    "Option text",
                ) && let Some(op) = ops::set_option_text(model, i, &new.text)
                {
                    out.ops.push(op);
                }
            }
        } else {
            // Selected: a click edits the text.
            let font = font(ui, style, self.scale_of(r, t));
            let text_rect = if hovered {
                r.with_max_x(controls.left())
            } else {
                r
            };
            self.text_slot(
                ui,
                text_rect.shrink2(vec2(10.0, 0.0)),
                Target::Option(i),
                (text.to_owned(), false),
                font,
                style,
                false,
                "Option text",
            );
        }
        if hovered && !editing {
            let n = model.options.len();
            let buttons = [
                (icon::ARROW_UP, "Move option up", i > 0),
                (icon::ARROW_DOWN, "Move option down", i + 1 < n),
                (icon::TRASH, "Remove option", true),
            ];
            for (k, (glyph, label, enabled)) in buttons.into_iter().enumerate() {
                let b = Rect::from_center_size(
                    pos2(controls.left() + 11.0 + k as f32 * 21.0, r.center().y),
                    vec2(19.0, 19.0),
                );
                let resp = ui
                    .interact(
                        b,
                        id.with(k),
                        if enabled {
                            Sense::click()
                        } else {
                            Sense::hover()
                        },
                    )
                    .on_hover_text(label);
                resp.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, label));
                let fill = if resp.hovered() && enabled {
                    Color32::from_black_alpha(160)
                } else {
                    Color32::from_black_alpha(100)
                };
                ui.painter().rect_filled(b, CornerRadius::same(3), fill);
                ui.painter().text(
                    b.center(),
                    Align2::CENTER_CENTER,
                    glyph,
                    FontId::proportional(12.0),
                    Color32::from_white_alpha(if enabled { 230 } else { 60 }),
                );
                if resp.clicked() {
                    let source = host.source(&model.path.file).unwrap_or_default().to_owned();
                    let op = match k {
                        0 => ops::move_option(model, &source, i, true),
                        1 => ops::move_option(model, &source, i, false),
                        _ => ops::remove_option(model, i),
                    };
                    if let Some(op) = op {
                        self.selected_option = match k {
                            0 => i - 1,
                            1 => i + 1,
                            _ => i.saturating_sub(1),
                        };
                        out.ops.push(op);
                    }
                }
            }
        }
    }

    fn scale_of(&self, r: Rect, t: &EventWindowTemplate) -> f32 {
        r.width() / t.options.w
    }

    // ---------------------------------------------------------------- picker

    fn picker_modal(
        &mut self,
        ui: &mut Ui,
        host: &mut dyn EventHost,
        model: &EventModel,
        t: &EventWindowTemplate,
        schema: Option<&ConstructSchema>,
        out: &mut Out,
    ) {
        if self.picker.is_none() {
            return;
        }
        if self.catalog.is_none() {
            let install = host.install();
            let list = host
                .pack()
                .and_then(|p| p.visuals())
                .map(|v| v.sprite_catalog(&t.construct, &t.picture_field, install.as_deref()))
                .unwrap_or_default();
            self.catalog = Some(list);
        }
        let current = model
            .field_source(&t.picture_field)
            .map(str::to_owned)
            .or_else(|| field_default(schema, &t.picture_field))
            .unwrap_or_default();
        let catalog = self.catalog.clone().unwrap_or_default();
        let mut picked = None;
        let mut close = false;
        let ctx = ui.ctx().clone();
        let modal = egui::Modal::new(self.id().with("event-picture-picker")).show(&ctx, |ui| {
            let picker = self.picker.as_mut().expect("open");
            ui.set_width(660.0);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!("{}  Choose a picture", icon::IMAGES))
                        .font(style::heading_font(ui, 18.0)),
                );
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    if ui.button(icon::X).on_hover_text("Close").clicked() {
                        close = true;
                    }
                });
            });
            ui.add_space(6.0);
            let search = ui.add(
                egui::TextEdit::singleline(&mut picker.search)
                    .hint_text(format!("{}  Search {} pictures", icon::MAGNIFYING_GLASS, catalog.len()))
                    .desired_width(f32::INFINITY),
            );
            if !search.has_focus() && picker.search.is_empty() && ui.memory(|m| m.focused().is_none()) {
                search.request_focus();
            }
            ui.add_space(8.0);
            let needle = picker.search.to_lowercase();
            let shown: Vec<&String> = catalog
                .iter()
                .filter(|n| needle.is_empty() || n.to_lowercase().contains(&needle))
                .collect();
            if catalog.is_empty() {
                style::hint(
                    ui,
                    "No pictures found: the game's install was not found. Type a picture name below.",
                );
            } else if shown.is_empty() {
                style::hint(ui, "No picture matches the search.");
            }
            let cols = 4;
            let cell = vec2(152.0, 150.0);
            let rows = shown.len().div_ceil(cols);
            egui::ScrollArea::vertical()
                .id_salt("picker-grid")
                .max_height(420.0)
                .auto_shrink([false, true])
                .show_rows(ui, cell.y + 6.0, rows, |ui, range| {
                    for row in range {
                        ui.horizontal(|ui| {
                            for name in shown.iter().skip(row * cols).take(cols) {
                                let (rect, resp) = ui.allocate_exact_size(cell, Sense::click());
                                resp.widget_info(|| {
                                    WidgetInfo::labeled(Role::Button, true, name.as_str())
                                });
                                let resp = resp.on_hover_text(name.as_str());
                                let is_current = **name == current;
                                let h = ui.ctx().animate_bool_responsive(resp.id, resp.hovered());
                                let visuals = ui.visuals();
                                let fill = style::lerp_color(
                                    visuals.faint_bg_color,
                                    visuals.widgets.hovered.weak_bg_fill,
                                    h,
                                );
                                ui.painter().rect_filled(rect, CornerRadius::same(4), fill);
                                if is_current {
                                    ui.painter().rect_stroke(
                                        rect,
                                        CornerRadius::same(4),
                                        Stroke::new(2.0, style::accent(ui)),
                                        StrokeKind::Inside,
                                    );
                                }
                                let img = Rect::from_min_size(
                                    rect.min + vec2(6.0, 6.0),
                                    vec2(cell.x - 12.0, (cell.x - 12.0) * 176.0 / 210.0),
                                );
                                let sprite = host
                                    .pack()
                                    .and_then(|p| p.visuals())
                                    .map_or_else(
                                        || (*name).clone(),
                                        |v| v.sprite_name(&t.construct, &t.picture_field, name),
                                    );
                                match host.sprite(ui.ctx(), &sprite) {
                                    Some(tex) => {
                                        ui.painter().image(
                                            tex.id(),
                                            img,
                                            Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)),
                                            Color32::WHITE,
                                        );
                                    }
                                    None => {
                                        ui.painter().rect_filled(img, CornerRadius::same(2), Color32::from_rgb(74, 66, 52));
                                        ui.painter().text(img.center(), Align2::CENTER_CENTER, icon::IMAGE, FontId::proportional(24.0), Color32::from_rgb(180, 168, 140));
                                    }
                                }
                                let label_rect = Rect::from_min_max(pos2(rect.left() + 6.0, img.bottom() + 4.0), rect.max - vec2(6.0, 2.0));
                                let painter = ui.painter_at(label_rect);
                                painter.text(
                                    label_rect.left_top(),
                                    Align2::LEFT_TOP,
                                    name.as_str(),
                                    FontId::proportional(11.0),
                                    ui.visuals().text_color(),
                                );
                                if resp.clicked() {
                                    picked = Some((*name).clone());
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
                        .hint_text("a picture name, e.g. report_event_generic_read_write")
                        .desired_width(380.0),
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
                out.ops
                    .push(ops::set_picture(model, &t.picture_field, &name));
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
        host: &mut dyn EventHost,
        model: &EventModel,
        text: &str,
        t: &EventWindowTemplate,
        schema: Option<&ConstructSchema>,
        option_schema: Option<&ConstructSchema>,
        check: &Option<Arc<CheckOutput>>,
        out: &mut Out,
    ) {
        ui.spacing_mut().item_spacing.y = 6.0;
        let event = model.path.clone();

        // Fires for.
        style::section(ui, icon::CROSSHAIR, "Fires for", |ui| {
            let (scope, target) = split_for(model);
            let scopes: Vec<String> = host
                .pack()
                .map(|p| p.data().scopes.iter().map(|s| s.name.clone()).collect())
                .unwrap_or_default();
            let mut new_scope = scope.clone();
            style::row(ui, "Type", |ui, label| {
                egui::ComboBox::from_id_salt("event-scope")
                    .selected_text(if scope.is_empty() {
                        "Any".to_owned()
                    } else {
                        scope.clone()
                    })
                    .width(150.0)
                    .show_ui(ui, |ui| {
                        for s in &scopes {
                            ui.selectable_value(&mut new_scope, s.clone(), s);
                        }
                    })
                    .response
                    .labelled_by(label);
            });
            style::row(ui, "Target", |ui, _| {
                // Right to left: the map button sits after the input.
                if map_pick::kind_for_scope(&scope).is_some() {
                    let label = format!("Pick the target {} on the map", scope.to_lowercase());
                    if style::icon_button(ui, icon::MAP_TRIFOLD, &label, true).clicked()
                        && let Some(req) = map_pick::fires_for_request(model, text)
                    {
                        out.picks.push(req);
                    }
                }
                let width = if map_pick::kind_for_scope(&scope).is_some() {
                    124.0
                } else {
                    150.0
                };
                if let Some(target) =
                    self.text_input(ui, "for-target", &target, "any, or e.g. BEL", width)
                {
                    out.ops.push(ops::set_for(model, &new_scope, &target));
                }
            });
            if new_scope != scope {
                out.ops.push(ops::set_for(model, &new_scope, &target));
            }
            style::hint(ui, "Leave the target empty to fire for any of that type.");
        });

        // When (conditions).
        let clauses: Vec<String> = match schema {
            Some(s) => s.clauses.iter().map(|c| c.name.clone()).collect(),
            None => model.clauses.keys().cloned().collect(),
        };
        for clause in clauses {
            style::section(
                ui,
                icon::FUNNEL,
                &format!("Can happen {}", clause_title(&clause)),
                |ui| {
                    let source = model.clauses.get(&clause).cloned().unwrap_or_default();
                    host.condition_list(ui, &event, &clause, &source);
                },
            );
        }

        // Firing: triggered only vs mean time to happen.
        if let (Some(trig), Some(mtth)) = (&t.triggered_field, &t.mtth_field) {
            style::section(ui, icon::LIGHTNING, "Firing", |ui| {
                let days = model.field_source(mtth).and_then(parse_days).unwrap_or(0);
                let triggered = model
                    .field_source(trig)
                    .map(|v| v.trim() != "false")
                    .unwrap_or(true);
                let mode = usize::from(days > 0);
                match style::segmented(ui, &["Only when fired", "On its own"], mode) {
                    Some(0) => {
                        out.ops.push(ops::set_value(model, mtth, "", None));
                        out.ops
                            .push(ops::set_value(model, trig, "true", Some("true")));
                    }
                    Some(_) => out.ops.push(ops::set_value(model, mtth, "30 days", None)),
                    None => {}
                }
                if days > 0 {
                    style::row(ui, "Mean time to happen", |ui, label| {
                        if let Some(v) = self.days_input(ui, "mtth", days, label) {
                            out.ops.push(ops::set_value(
                                model,
                                mtth,
                                &format!("{v} days"),
                                Some("0 days"),
                            ));
                        }
                    });
                    style::hint(
                        ui,
                        "The game checks the conditions and fires it on its own, on average after this many days.",
                    );
                } else if triggered {
                    style::hint(ui, "Fired by effects (fire(…)) or on-actions only.");
                } else {
                    style::hint(ui, "Not triggered only and no mean time to happen set.");
                }
            });
        }

        // Other fields from the schema.
        let skip: Vec<&String> = [&t.title_field, &t.desc_field, &t.picture_field]
            .into_iter()
            .chain(t.triggered_field.iter())
            .chain(t.mtth_field.iter())
            .collect();
        style::section(
            ui,
            icon::SLIDERS_HORIZONTAL,
            "Settings",
            |ui| match schema {
                Some(s) => {
                    for f in s.fields.iter().filter(|f| !skip.contains(&&f.name)) {
                        let current = model.field_source(&f.name).map(str::to_owned);
                        if let Some(op) =
                            self.field_row(ui, model, &model.path, f, current, text, out)
                        {
                            out.ops.push(op);
                        }
                    }
                }
                None => checking(ui),
            },
        );

        // Effect blocks.
        if let Some(s) = schema {
            for b in &s.blocks {
                let title = match b.name.as_str() {
                    "immediate" => "Immediate effects".to_owned(),
                    "after" => "After the option".to_owned(),
                    other => humanize(other),
                };
                style::section(ui, icon::LIGHTNING_A, &title, |ui| {
                    let source = model.blocks.get(&b.name).cloned().unwrap_or_default();
                    host.effect_list(ui, &event, &b.name, &source);
                });
            }
        }

        // Options.
        style::section(ui, icon::LIST_BULLETS, "Options", |ui| {
            let n = model.options.len();
            for (i, o) in model.options.iter().enumerate() {
                let selected = i == self.selected_option;
                let row = vec2(ui.available_width(), 26.0);
                ui.allocate_ui_with_layout(row, egui::Layout::right_to_left(Align::Center), |ui| {
                    let mut act =
                        |ui: &mut Ui, glyph: &str, what: &str, enabled: bool, k: usize| {
                            let b = style::icon_button(ui, glyph, what, enabled);
                            if b.clicked() {
                                let op = match k {
                                    0 => ops::move_option(model, text, i, true),
                                    1 => ops::move_option(model, text, i, false),
                                    _ => ops::remove_option(model, i),
                                };
                                if let Some(op) = op {
                                    self.selected_option = match k {
                                        0 => i - 1,
                                        1 => i + 1,
                                        _ => i.saturating_sub(1),
                                    };
                                    out.ops.push(op);
                                }
                            }
                        };
                    act(ui, icon::TRASH, &format!("Remove “{}”", o.text), true, 2);
                    act(
                        ui,
                        icon::ARROW_DOWN,
                        &format!("Move “{}” down", o.text),
                        i + 1 < n,
                        1,
                    );
                    act(
                        ui,
                        icon::ARROW_UP,
                        &format!("Move “{}” up", o.text),
                        i > 0,
                        0,
                    );
                    let width = ui.available_width();
                    if style::list_row(ui, selected, &format!("{}", i + 1), &o.text, width)
                        .clicked()
                    {
                        self.selected_option = i;
                    }
                });
            }
            if n == 0 {
                style::hint(ui, "No options: the game shows a single OK button.");
            }
            if ui
                .add(
                    egui::Button::new(format!("{}  Add option", icon::PLUS))
                        .min_size(vec2(ui.available_width(), 26.0)),
                )
                .clicked()
            {
                self.selected_option = n;
                out.ops.push(ops::add_option(model, &t.option_child));
            }
        });

        // The selected option's details.
        if let Some(o) = model.options.get(self.selected_option) {
            let path = o.path.clone();
            style::section(
                ui,
                icon::CURSOR_CLICK,
                &format!("Option “{}”", o.text),
                |ui| {
                    if let Some(s) = option_schema {
                        for c in &s.clauses {
                            ui.label(
                                RichText::new(format!("Shown {}", clause_title(&c.name))).strong(),
                            );
                            let source = o.clauses.get(&c.name).cloned().unwrap_or_default();
                            host.condition_list(ui, &path, &c.name, &source);
                            ui.add_space(4.0);
                        }
                        let opt_model = EventModel::read(text, &path, &t.option_child);
                        for f in &s.fields {
                            if let Some(m) = &opt_model
                                && let Some(op) = self.field_row(
                                    ui,
                                    m,
                                    &path,
                                    f,
                                    o.fields.get(&f.name).cloned(),
                                    text,
                                    out,
                                )
                            {
                                out.ops.push(op);
                            }
                        }
                        ui.add_space(4.0);
                    }
                    ui.label(RichText::new("Effects").strong());
                    host.effect_list(ui, &path, "body", o.body.as_deref().unwrap_or(""));
                },
            );
        }

        // Fired by.
        style::section(ui, icon::ARROW_BEND_DOWN_RIGHT, "Fired by", |ui| {
            let Some(check) = check else {
                checking(ui);
                return;
            };

            let fresh = self
                .fired
                .as_ref()
                .is_some_and(|f| Arc::ptr_eq(&f.check, check) && f.event == self.event);
            if !fresh {
                let list = fired_by(check, &self.event, &|p| host.source(p).map(str::to_owned));
                self.fired = Some(FiredCache {
                    check: check.clone(),
                    event: self.event.clone(),
                    list,
                });
            }
            let list = &self.fired.as_ref().expect("filled").list;
            if list.is_empty() {
                style::hint(
                    ui,
                    &format!(
                        "Nothing fires this event yet. Use fire({}) in an effect.",
                        model.name
                    ),
                );
            }
            for f in list {
                let text = RichText::new(format!("{}  {}", icon::ARROW_SQUARE_OUT, f.label));
                let r = ui
                    .add(
                        egui::Button::new(text)
                            .frame_when_inactive(false)
                            .min_size(vec2(ui.available_width(), 22.0)),
                    )
                    .on_hover_text(format!("{}:{}", f.file.display(), f.line));
                if r.clicked()
                    && let Some(d) = &f.decl
                {
                    out.select = Some(d.clone());
                }
                ui.label(
                    RichText::new(format!("{}:{}", f.file.display(), f.line))
                        .size(11.0)
                        .color(style::weak(ui)),
                );
            }
        });
    }

    /// One schema field as a control. Returns the edit when committed.
    /// One field of the event or an option; states, provinces and countries
    /// also get a map button (its request goes to `out.picks`).
    #[allow(clippy::too_many_arguments)]
    fn field_row(
        &mut self,
        ui: &mut Ui,
        model: &EventModel,
        decl: &DeclPath,
        f: &FieldSchema,
        current: Option<String>,
        text: &str,
        out: &mut Out,
    ) -> Option<EditOp> {
        let default = f.default.clone();
        let value = current
            .clone()
            .or_else(|| default.clone())
            .unwrap_or_default();
        let label = humanize(&f.name);
        let key = format!("{}/{}", decl.segments.len(), f.name);
        let mut model = model.clone();
        model.path = decl.clone();
        let model = &model;
        style::row(ui, &label, |ui, label_id| match &f.ty {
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
            Type::Int(UnitKind::Days) => {
                let days = parse_days(&value)?;
                self.days_input(ui, &key, days, label_id).map(|v| {
                    ops::set_value(model, &f.name, &format!("{v} days"), default.as_deref())
                })
            }
            Type::Int(_) => {
                let n: i64 = value.trim().parse().ok()?;
                self.int_input(ui, &key, n, label_id)
                    .map(|v| ops::set_value(model, &f.name, &v.to_string(), default.as_deref()))
            }
            Type::String => {
                let text = match model.field_text(&f.name) {
                    TextValue::Literal(s) => s,
                    _ => value.trim_matches('"').to_owned(),
                };
                self.text_input(ui, &key, &text, "", 160.0)
                    .map(|v| ops::set_text(model, &f.name, &v))
            }
            ty if let Some(kind) = map_pick::kind_for_type(ty) => {
                let label = format!("Pick {} on the map", humanize(&f.name).to_lowercase());
                if style::icon_button(ui, icon::MAP_TRIFOLD, &label, true).clicked() {
                    out.picks
                        .push(map_pick::field_request(model, text, &f.name, kind));
                }
                self.text_input(ui, &key, &value, "", 134.0)
                    .map(|v| ops::set_value(model, &f.name, &v, default.as_deref()))
            }
            _ => self
                .text_input(ui, &key, &value, "", 160.0)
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
        let id = self.id().with(("event-input", key));
        let buf = self
            .buffers
            .entry(key.to_owned())
            .or_insert_with(|| current.to_owned());
        let r = ui.add(
            egui::TextEdit::singleline(buf)
                .id(id)
                .hint_text(hint)
                .desired_width(width),
        );
        if r.lost_focus() {
            let v = self.buffers.remove(key).unwrap_or_default();
            return (v != current).then_some(v);
        }
        if !r.has_focus() {
            self.buffers.insert(key.to_owned(), current.to_owned());
        }
        None
    }

    fn int_input(&mut self, ui: &mut Ui, key: &str, current: i64, label: Id) -> Option<i64> {
        let buf = self
            .buffers
            .entry(key.to_owned())
            .or_insert_with(|| current.to_string());
        let mut v: i64 = buf.parse().unwrap_or(current);
        let r = ui
            .add(egui::DragValue::new(&mut v).range(0..=100_000).speed(1.0))
            .labelled_by(label);
        *buf = v.to_string();
        let done = r.drag_stopped() || (r.changed() && !r.dragged());
        if done || (!r.dragged() && !r.has_focus() && !r.changed()) {
            self.buffers.remove(key);
        }
        (done && v != current).then_some(v)
    }

    fn days_input(&mut self, ui: &mut Ui, key: &str, current: i64, label: Id) -> Option<i64> {
        ui.label("days");
        self.int_input(ui, key, current, label)
    }
}

/// What a text slot committed.
struct Committed {
    text: String,
    code: bool,
}

impl Committed {
    fn into_op(self, model: &EventModel, field: &str) -> EditOp {
        if self.code {
            ops::set_code(model, field, &self.text)
        } else {
            ops::set_text(model, field, &self.text)
        }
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

/// The game ID the checker gave the event.
fn generated_id(check: &CheckOutput, event: &DeclPath) -> Option<String> {
    let (keyword, name) = event.segments.last()?;
    let file = event.file.to_string_lossy().replace('\\', "/");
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

/// `for Country BEL` → ("Country", "BEL").
fn split_for(model: &EventModel) -> (String, String) {
    let Some((text, ..)) = &model.for_clause else {
        return (String::new(), String::new());
    };
    let rest = text.trim().strip_prefix("for").unwrap_or(text).trim();
    match rest.split_once(char::is_whitespace) {
        Some((scope, target)) => (scope.to_owned(), target.trim().to_owned()),
        None => (rest.to_owned(), String::new()),
    }
}

fn clause_title(name: &str) -> String {
    match name {
        "when" => "when".to_owned(),
        other => format!("({})", humanize(other).to_lowercase()),
    }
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

fn dashed_rect(ui: &Ui, r: Rect, stroke: Stroke, dash: f32) {
    let p = ui.painter();
    let pts = [
        r.left_top(),
        r.right_top(),
        r.right_bottom(),
        r.left_bottom(),
        r.left_top(),
    ];
    for w in pts.windows(2) {
        p.extend(egui::Shape::dashed_line(
            &[w[0], w[1]],
            stroke,
            4.0 * dash,
            3.0 * dash,
        ));
    }
}
