//! The decision category editor: the category drawn like the game's
//! decisions panel (from the pack's template), and a side panel with the
//! selected decision or the category.
//!
//! In the panel: click a decision to select it, click its name again to
//! rename it, click its icon to pick another, drag it to reorder (hover
//! shows move/remove buttons too), "+ New decision" at the end. Decisions
//! with conditions are drawn greyed ("conditional": whether they can be
//! taken depends on the game) and say why on hover. Decisions the game
//! itself defines in the category are listed read-only with a "vanilla"
//! badge.
//!
//! In the side panel, lists of places (`targetStates`, `targetCountries`)
//! are named chips (`march_studio_ui::places`): × takes one item out of
//! the source, "+ Add" and 🗺 open the map picker with the list selected.
//!
//! Every frame reads the category from the document text; every gesture
//! becomes an `EditOp` (see `ops`), applied through the host after drawing.

use crate::host::DecisionHost;
use crate::model::{CategoryModel, DecisionEntry, parse_days};
use crate::ops;
use crate::summary::summarize;
use egui::text::CCursorRange;
use egui::{
    Align, Align2, Color32, CornerRadius, FontFamily, FontId, Id, Key, Pos2, Rect, Response,
    RichText, Role, Sense, Shadow, Stroke, StrokeKind, TextureHandle, Ui, UiBuilder, Vec2,
    WidgetInfo, pos2, vec2,
};
use march_edit::{DeclPath, EditOp};
use march_gamepack::visuals::{
    DecisionPanelTemplate, FontRole, GameCategory, GameDecision, Rect as TRect, TextAlign,
    TextStyle, Visuals,
};
use march_ir::construct::{BlockCtx, ConstructSchema, FieldSchema, ForKind};
use march_ir::types::{Type, UnitKind};
use march_sema::CheckOutput;
use march_studio_event::map_pick;
use march_studio_event::model::{EventModel, TextValue};
use march_studio_event::ops as eops;
use march_studio_inspector::model::pick::{kind_of_scope, parse_current};
use march_studio_ui::icons as icon;
use march_studio_ui::maplit::{ends_line, replace_value};
use march_studio_ui::places::{self, ChipAction, PlaceLookup};
use march_studio_ui::widgets::{self, Tone};
use march_studio_ui::{PickKind, PickRequest, PickedItem, Theme};
use std::collections::HashMap;
use std::sync::Arc;

/// What the side panel shows.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Selected {
    Category,
    Decision(DeclPath),
    /// A decision of the game (index into the game list).
    Game(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tab {
    Decision,
    Category,
}

/// What is being renamed in place.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Target {
    Category,
    Decision(DeclPath),
}

#[derive(Debug, Clone)]
struct Editing {
    target: Target,
    buffer: String,
    /// The value is MARCH code, not a literal's text.
    code: bool,
    started: bool,
}

/// The sprite picker, for one field of one declaration.
#[derive(Debug, Clone)]
struct Picker {
    decl: DeclPath,
    construct: String,
    field: String,
    current: String,
    search: String,
    custom: String,
}

/// A decision being dragged.
#[derive(Debug, Clone, Copy)]
struct Drag {
    from: usize,
    /// Where it would go now.
    to: usize,
    /// Pointer offset from the entry's top (screen points).
    grab: f32,
}

/// Result of one frame: edits to apply, a declaration to select, map picks.
#[derive(Default)]
struct Out {
    ops: Vec<EditOp>,
    select: Option<DeclPath>,
    picks: Vec<PickRequest>,
}

pub struct DecisionView {
    pub decl: DeclPath,
    selected: Selected,
    tab: Tab,
    editing: Option<Editing>,
    picker: Option<Picker>,
    drag: Option<Drag>,
    /// Sprite catalogs by (construct, field).
    catalogs: HashMap<(String, String), Vec<String>>,
    /// Side panel text inputs while they are typed in.
    buffers: HashMap<String, String>,
    /// The model of the last text seen.
    cache: Option<(String, Arc<CategoryModel>)>,
    /// The game's category and its decisions (decisions added to a game
    /// category), by the category's id.
    game: Option<(String, Arc<GameSide>)>,
    /// This view is over decisions added to a game category.
    extend: bool,
    /// Values of the pack's enums (MARCH names), by enum name.
    enums: HashMap<String, Vec<String>>,
    /// The host's selection last frame (the view follows changes).
    last_host: Option<DeclPath>,
    /// Flag sprites of countries on chips, by tag (looked up once).
    flags: HashMap<String, Option<String>>,
}

/// A layout without game art for packs without visuals.
pub fn generic_template() -> DecisionPanelTemplate {
    let ink = [226, 222, 210, 255];
    let style = |size: f32, align: TextAlign| TextStyle {
        size,
        color: ink,
        font: FontRole::Body,
        align,
    };
    DecisionPanelTemplate {
        width: 480.0,
        entry_height: 40.0,
        frame: None,
        frame_border: 0.0,
        content: TRect::new(14.0, 44.0, 508.0, 14.0),
        category_construct: "decisionCategory".into(),
        decision_construct: "decision".into(),
        extend_construct: None,
        target_field: None,
        target_items: Vec::new(),
        name_field: "name".into(),
        desc_field: "desc".into(),
        icon_field: "icon".into(),
        picture_field: "picture".into(),
        cost_field: "cost".into(),
        days_field: "days".into(),
        mission_field: "missionDays".into(),
        good_field: "isGood".into(),
        ai_field: "aiWeight".into(),
        mission_only: Vec::new(),
        header_height: 56.0,
        header_sprite: None,
        header_art: TRect::new(0.0, 6.0, 480.0, 46.0),
        category_icon: TRect::new(10.0, 12.0, 44.0, 34.0),
        category_name: TRect::new(64.0, 16.0, 352.0, 26.0),
        category_name_style: TextStyle {
            size: 19.0,
            color: [240, 234, 216, 255],
            font: FontRole::Heading,
            align: TextAlign::Center,
        },
        desc_sprite: None,
        desc_border: 0.0,
        desc_pad: 6.0,
        desc_picture: TRect::new(4.0, 4.0, 110.0, 96.0),
        desc_text: TRect::new(12.0, 8.0, 456.0, 20.0),
        desc_text_beside_picture: TRect::new(124.0, 8.0, 344.0, 20.0),
        desc_style: style(14.0, TextAlign::Left),
        entry_sprite: None,
        entry_art: TRect::new(0.0, 0.0, 480.0, 37.0),
        icon: TRect::new(10.0, 4.0, 30.0, 29.0),
        name: TRect::new(52.0, 2.0, 300.0, 33.0),
        name_style: style(15.0, TextAlign::Left),
        cost: TRect::new(120.0, 8.0, 300.0, 20.0),
        cost_style: style(15.0, TextAlign::Right),
        cost_icon: None,
        timer_icon: None,
        timer: TRect::new(448.0, 5.0, 26.0, 26.0),
        select_icon: None,
        select: TRect::new(436.0, 5.0, 36.0, 26.0),
        progress: TRect::new(8.0, 30.0, 464.0, 5.0),
        progress_good: None,
        progress_bad: None,
        panel: [34, 34, 32, 255],
        entry_fill: [52, 53, 50, 255],
        ink,
        border: [90, 86, 76, 255],
        header_fill: [70, 56, 38, 255],
    }
}

fn color(c: [u8; 4]) -> Color32 {
    Color32::from_rgba_unmultiplied(c[0], c[1], c[2], c[3])
}

/// `color` with alpha `a`.
fn alpha(c: Color32, a: u8) -> Color32 {
    let [r, g, b, _] = c.to_srgba_unmultiplied();
    Color32::from_rgba_unmultiplied(r, g, b, a)
}

fn font(style: &TextStyle, scale: f32, heading: &FontId) -> FontId {
    let size = style.size * scale;
    match style.font {
        FontRole::Typewriter => FontId::new(size, FontFamily::Monospace),
        FontRole::Heading => FontId::new(size, heading.family.clone()),
        FontRole::Body => FontId::proportional(size),
    }
}

/// `fireOnlyOnce` → "Fire only once", `aiWeight` → "AI weight".
pub fn humanize(name: &str) -> String {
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
    match out.strip_prefix("Ai ") {
        Some(rest) => format!("AI {rest}"),
        None => out,
    }
}

/// The title of a condition clause: "Visible when", "Cancel if".
fn clause_title(name: &str) -> String {
    let h = humanize(name);
    if h.ends_with(" if") || h.ends_with(" when") {
        h
    } else {
        format!("{h} when")
    }
}

/// The title of an effect block: "On complete", "On cancel".
fn block_title(name: &str) -> String {
    let h = humanize(name);
    if h.starts_with("On ") {
        h
    } else {
        format!("On {}", h.to_lowercase())
    }
}

/// The game's own part of a game category a mod adds decisions to.
#[derive(Debug, Default)]
struct GameSide {
    category: Option<GameCategory>,
    decisions: Vec<GameDecision>,
}

/// What one row of the panel shows.
struct RowLook {
    title: String,
    icon: String,
    cost: i64,
    days: i64,
    mission: i64,
    good: bool,
    /// Conditions in words, when the decision has any.
    conditions: Option<String>,
    /// Greyed: it has an `available` condition (or is the game's and has
    /// any).
    greyed: bool,
    game: bool,
    /// Targeted: the target kind ("State", "Country").
    targeted: Option<String>,
}

/// Where the panel is on screen.
struct Geo {
    origin: Pos2,
    scale: f32,
}

impl Geo {
    fn at(&self, x: f32, y: f32) -> Pos2 {
        self.origin + vec2(x, y) * self.scale
    }

    /// `r` inside a box whose top left is (`x`, `y`) in panel units.
    fn rect(&self, x: f32, y: f32, r: &TRect) -> Rect {
        Rect::from_min_size(self.at(x + r.x, y + r.y), vec2(r.w, r.h) * self.scale)
    }
}

/// Paints `tex` nine-sliced into `rect`: corners of `border` texture pixels
/// keep their size (times `scale`), edges and centre stretch.
fn nine_slice(ui: &Ui, tex: &TextureHandle, rect: Rect, border: f32, scale: f32) {
    let [tw, th] = tex.size().map(|v| v as f32);
    let b = border.min(tw / 2.0).min(th / 2.0);
    let d = (b * scale).min(rect.width() / 2.0).min(rect.height() / 2.0);
    let (u, v) = (b / tw, b / th);
    let xs = [rect.left(), rect.left() + d, rect.right() - d, rect.right()];
    let ys = [rect.top(), rect.top() + d, rect.bottom() - d, rect.bottom()];
    let us = [0.0, u, 1.0 - u, 1.0];
    let vs = [0.0, v, 1.0 - v, 1.0];
    let painter = ui.painter();
    for i in 0..3 {
        for j in 0..3 {
            let r = Rect::from_min_max(pos2(xs[i], ys[j]), pos2(xs[i + 1], ys[j + 1]));
            if r.width() <= 0.0 || r.height() <= 0.0 {
                continue;
            }
            let uv = Rect::from_min_max(pos2(us[i], vs[j]), pos2(us[i + 1], vs[j + 1]));
            painter.image(tex.id(), r, uv, Color32::WHITE);
        }
    }
}

/// Paints `tex` centred in `rect`, as large as fits without stretching
/// (never larger than `max_scale` times its size).
fn fit_image(ui: &Ui, tex: &TextureHandle, rect: Rect, max_scale: f32, tint: Color32) -> Rect {
    let [w, h] = tex.size().map(|v| v.max(1) as f32);
    let k = (rect.width() / w).min(rect.height() / h).min(max_scale);
    let r = Rect::from_center_size(rect.center(), vec2(w, h) * k);
    ui.painter().image(
        tex.id(),
        r,
        Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)),
        tint,
    );
    r
}

fn dashed_rect(ui: &Ui, r: Rect, stroke: Stroke) {
    let pts = [
        r.left_top(),
        r.right_top(),
        r.right_bottom(),
        r.left_bottom(),
        r.left_top(),
    ];
    for w in pts.windows(2) {
        ui.painter()
            .extend(egui::Shape::dashed_line(&[w[0], w[1]], stroke, 6.0, 4.0));
    }
}

/// The game ID the checker gave a declaration.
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

impl DecisionView {
    pub fn new(decl: DeclPath) -> Self {
        DecisionView {
            decl,
            selected: Selected::Category,
            tab: Tab::Category,
            editing: None,
            picker: None,
            drag: None,
            catalogs: HashMap::new(),
            buffers: HashMap::new(),
            cache: None,
            game: None,
            extend: false,
            enums: HashMap::new(),
            last_host: None,
            flags: HashMap::new(),
        }
    }

    fn id(&self) -> Id {
        Id::unique(("march-studio-decision", &self.decl))
    }

    /// The selected decision of the category, if any.
    pub fn selected_decision(&self) -> Option<&DeclPath> {
        match &self.selected {
            Selected::Decision(p) => Some(p),
            _ => None,
        }
    }

    fn model(&mut self, text: &str, child: &str) -> Option<Arc<CategoryModel>> {
        if let Some((t, m)) = &self.cache
            && t == text
        {
            return Some(m.clone());
        }
        let m = Arc::new(CategoryModel::read(text, &self.decl, child)?);
        self.cache = Some((text.to_owned(), m.clone()));
        Some(m)
    }

    /// The game's own decisions in the category's id (read once per id).
    /// The game's category (its name is the declaration's) and decisions,
    /// for decisions added to a game category; read once per id.
    fn game_side(&mut self, host: &dyn DecisionHost, m: &CategoryModel) -> Arc<GameSide> {
        if !self.extend {
            return Arc::default();
        }
        let id = m.category.name.clone();
        if let Some((cached, side)) = &self.game
            && *cached == id
        {
            return side.clone();
        }
        let install = host.install();
        let visuals = host.pack().and_then(|p| p.visuals());
        let side = Arc::new(GameSide {
            category: visuals.and_then(|v| v.game_category(&id, install.as_deref())),
            decisions: visuals
                .map(|v| v.game_decisions(&id, install.as_deref()))
                .unwrap_or_default(),
        });
        self.game = Some((id, side.clone()));
        side
    }

    /// Draws the editor against any host (the Studio, or a test fake).
    pub fn ui_with(&mut self, ui: &mut Ui, host: &mut dyn DecisionHost) {
        let visuals: Option<&dyn Visuals> = host.pack().and_then(|p| p.visuals());
        let keyword = self
            .decl
            .segments
            .last()
            .map(|s| s.0.clone())
            .unwrap_or_default();
        let t = visuals
            .and_then(|v| v.decision_panel())
            .filter(|t| {
                t.category_construct == keyword || t.extend_construct.as_deref() == Some(&keyword)
            })
            .cloned()
            .unwrap_or_else(generic_template);
        self.extend = t.extend_construct.as_deref() == Some(&keyword);
        let Some(text) = host.source(&self.decl.file).map(str::to_owned) else {
            widgets::empty_state(
                ui,
                icon::FILE_DASHED,
                "File not open",
                &format!("{} is not part of this project.", self.decl.file.display()),
                None,
            );
            return;
        };
        let Some(m) = self.model(&text, &t.decision_construct) else {
            widgets::empty_state(
                ui,
                icon::QUESTION,
                "Decision category not found",
                "It was renamed or removed. Pick it again in the Hierarchy.",
                None,
            );
            return;
        };
        let check = host.check();
        if self.enums.is_empty()
            && let Some(p) = host.pack()
        {
            self.enums = p
                .data()
                .enums
                .iter()
                .map(|e| {
                    (
                        e.name.clone(),
                        e.values.iter().map(|v| v.0.clone()).collect(),
                    )
                })
                .collect();
        }
        let side = self.game_side(host, &m);
        let game = &side.decisions;
        self.follow_host(host, &m);
        // A selection that no longer exists falls back to the category.
        match &self.selected {
            Selected::Decision(p) if m.index_of(p).is_none() => {
                self.selected = Selected::Category;
            }
            Selected::Game(id) if !game.iter().any(|g| &g.id == id) => {
                self.selected = Selected::Category;
            }
            _ => {}
        }
        let schema = |kw: &str| {
            check
                .as_ref()
                .and_then(|c| c.constructs.iter().find(|s| s.keyword == kw).cloned())
        };
        let (cat_schema, dec_schema) = (schema(&keyword), schema(&t.decision_construct));
        let mut out = Out::default();

        let full = ui.available_rect_before_wrap();
        let side_w = (full.width() * 0.42)
            .clamp(320.0, 430.0)
            .min(full.width() * 0.5);
        let left = Rect::from_min_max(full.min, pos2(full.max.x - side_w - 1.0, full.max.y));
        let right = Rect::from_min_max(pos2(full.max.x - side_w, full.min.y), full.max);
        ui.painter().vline(
            right.left() - 1.0,
            full.y_range(),
            ui.visuals().widgets.noninteractive.bg_stroke,
        );
        ui.scope_builder(UiBuilder::new().max_rect(left), |ui| {
            egui::ScrollArea::both()
                .id_salt("decision-preview")
                .auto_shrink(false)
                .show(ui, |ui| {
                    self.preview(
                        ui,
                        host,
                        &m,
                        &text,
                        &t,
                        &side,
                        cat_schema.as_ref(),
                        dec_schema.as_ref(),
                        check.as_deref(),
                        &mut out,
                    );
                });
        });
        ui.scope_builder(UiBuilder::new().max_rect(right), |ui| {
            egui::ScrollArea::vertical()
                .id_salt("decision-side")
                .auto_shrink(false)
                .show(ui, |ui| {
                    egui::Frame::new()
                        .inner_margin(egui::Margin::same(12))
                        .show(ui, |ui| {
                            self.side_panel(
                                ui,
                                host,
                                &m,
                                &text,
                                &t,
                                &side,
                                cat_schema.as_ref(),
                                dec_schema.as_ref(),
                                &mut out,
                            );
                        });
                });
        });
        ui.allocate_rect(full, Sense::hover());
        self.picker_modal(ui, host, &mut out);

        for op in out.ops {
            host.apply(op);
        }
        for req in out.picks {
            host.request_pick(req);
        }
        if let Some(decl) = out.select {
            self.last_host = Some(decl.clone());
            host.select(decl);
        }
    }

    /// Follows the Studio's selection (Hierarchy, Inspector) when it moves
    /// to a decision of this category, or to the category.
    fn follow_host(&mut self, host: &dyn DecisionHost, m: &CategoryModel) {
        let now = host.selected();
        if now == self.last_host {
            return;
        }
        self.last_host = now.clone();
        let Some(now) = now else { return };
        if m.index_of(&now).is_some() {
            self.selected = Selected::Decision(now);
            self.tab = Tab::Decision;
        } else if &now == m.path() {
            self.selected = Selected::Category;
            self.tab = Tab::Category;
        }
    }

    fn select(&mut self, sel: Selected, out: &mut Out) {
        match &sel {
            Selected::Decision(p) => {
                self.tab = Tab::Decision;
                out.select = Some(p.clone());
            }
            Selected::Category => {
                self.tab = Tab::Category;
                out.select = Some(self.decl.clone());
            }
            Selected::Game(_) => self.tab = Tab::Decision,
        }
        self.selected = sel;
    }

    // ----------------------------------------------------------------- preview

    fn look(
        &self,
        d: &DecisionEntry,
        t: &DecisionPanelTemplate,
        schema: Option<&ConstructSchema>,
        host: &dyn DecisionHost,
    ) -> RowLook {
        let field = |name: &str| {
            d.field(name)
                .map(str::to_owned)
                .or_else(|| field_default(schema, name))
                .unwrap_or_default()
        };
        let icon_value = field(&t.icon_field);
        let icon = sprite_name(host, &t.decision_construct, &t.icon_field, &icon_value);
        let data = host.pack().map(|p| p.data());
        let mut lines = Vec::new();
        let mut greyed = false;
        for (clause, label) in [
            ("available", "Available when"),
            ("visible", "Shown when"),
            ("allowed", "Allowed when"),
        ] {
            if let Some(src) = d.clause(clause).filter(|s| !s.trim().is_empty()) {
                lines.push(format!("{label}: {}", summarize(src, data)));
                greyed |= clause == "available";
            }
        }
        RowLook {
            title: d.title(&t.name_field),
            icon,
            cost: field(&t.cost_field).trim().parse().unwrap_or(0),
            days: parse_days(&field(&t.days_field)).unwrap_or(0),
            mission: parse_days(&field(&t.mission_field)).unwrap_or(0),
            good: field(&t.good_field).trim() != "false",
            conditions: (!lines.is_empty()).then(|| lines.join("\n")),
            greyed,
            game: false,
            targeted: t
                .target_field
                .as_ref()
                .map(|f| (field(f), field_default(schema, f).unwrap_or_default()))
                .filter(|(v, none)| !v.is_empty() && v.trim() != none.trim())
                .map(|(v, _)| v.trim().to_owned()),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn preview(
        &mut self,
        ui: &mut Ui,
        host: &mut dyn DecisionHost,
        m: &CategoryModel,
        text: &str,
        t: &DecisionPanelTemplate,
        side: &GameSide,
        cat_schema: Option<&ConstructSchema>,
        dec_schema: Option<&ConstructSchema>,
        check: Option<&CheckOutput>,
        out: &mut Out,
    ) {
        let game = &side.decisions;
        let theme = Theme::current(ui.ctx());
        let heading = theme.heading_font(16.0);
        self.header(ui, m, check);
        ui.add_space(8.0);
        let avail_w = ui.available_width();
        let pw = t.content.w;
        let scale = ((avail_w - 48.0) / pw).clamp(0.6, 1.4);
        let category_field = |name: &str| {
            m.category
                .field_source(name)
                .map(str::to_owned)
                .or_else(|| field_default(cat_schema, name))
                .unwrap_or_default()
        };

        // Description box height (panel units).
        // A game category shows the game's own text and picture.
        let game_cat = side.category.as_ref().filter(|_| self.extend);
        let desc = match (game_cat, m.category.field_text(&t.desc_field)) {
            (Some(c), _) => c.desc.clone(),
            (None, TextValue::Literal(s)) => s,
            (None, TextValue::Code(c)) => c,
            (None, TextValue::Missing) => String::new(),
        };
        let picture_value = category_field(&t.picture_field);
        let picture_default = field_default(cat_schema, &t.picture_field).unwrap_or_default();
        let has_picture = match game_cat {
            Some(c) => c.picture.is_some(),
            None => !picture_value.is_empty() && picture_value != picture_default,
        };
        let text_rect = if has_picture {
            &t.desc_text_beside_picture
        } else {
            &t.desc_text
        };
        let desc_font = font(&t.desc_style, scale, &heading);
        let desc_galley = (!desc.is_empty()).then(|| {
            ui.painter().layout(
                desc.clone(),
                desc_font.clone(),
                color(t.desc_style.color),
                text_rect.w * scale,
            )
        });
        let desc_h = match (&desc_galley, has_picture) {
            (None, false) => 0.0,
            (g, pic) => {
                let text_h = g.as_ref().map_or(0.0, |g| g.size().y / scale);
                let by_text = text_rect.y + text_h + t.desc_pad;
                let by_picture = if pic {
                    t.desc_picture.bottom() + t.desc_pad
                } else {
                    0.0
                };
                by_text.max(by_picture)
            }
        };

        let rows = game.len() + m.decisions.len();
        let entries_y = t.content.y + t.header_height + desc_h;
        let height = entries_y + (rows + 1) as f32 * t.entry_height + t.content.h;
        let size = vec2(pw, height) * scale;
        let (outer, _) = ui.allocate_exact_size(vec2(avail_w, size.y + 24.0), Sense::hover());
        let origin = pos2(outer.center().x - size.x / 2.0, outer.min.y + 6.0);
        let g = Geo { origin, scale };
        let panel = Rect::from_min_size(origin, size);
        self.panel_frame(ui, host, t, &g, panel);

        // Window title.
        ui.painter().text(
            g.at(t.content.x + 6.0, t.content.y / 2.0),
            Align2::LEFT_CENTER,
            "Decisions",
            FontId::new(20.0 * scale, heading.family.clone()),
            color(t.category_name_style.color),
        );

        // Category header.
        let (cx, cy) = (t.content.x, t.content.y);
        self.category_header(ui, host, m, t, &g, cat_schema, game_cat, &heading, out);

        // Description and picture.
        if desc_h > 0.0 {
            let box_rect = Rect::from_min_size(
                g.at(cx, cy + t.header_height),
                vec2(t.width, desc_h) * scale,
            );
            match t
                .desc_sprite
                .as_ref()
                .and_then(|s| host.sprite(ui.ctx(), s))
            {
                Some(tex) => nine_slice(ui, &tex, box_rect, t.desc_border, scale),
                None => {
                    ui.painter().rect(
                        box_rect,
                        CornerRadius::same(2),
                        alpha(color(t.entry_fill), 200),
                        Stroke::new(1.0, alpha(color(t.border), 160)),
                        StrokeKind::Inside,
                    );
                }
            }
            if let Some(sprite) = game_cat.and_then(|c| c.picture.as_ref()) {
                let r = g.rect(cx, cy + t.header_height, &t.desc_picture);
                if let Some(tex) = host.sprite(ui.ctx(), sprite) {
                    ui.painter().image(
                        tex.id(),
                        r,
                        Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)),
                        Color32::WHITE,
                    );
                }
            } else if has_picture {
                let r = g.rect(cx, cy + t.header_height, &t.desc_picture);
                let sprite = sprite_name(
                    host,
                    &t.category_construct,
                    &t.picture_field,
                    &picture_value,
                );
                let tex = host.sprite(ui.ctx(), &sprite);
                self.sprite_slot(
                    ui,
                    r,
                    tex.as_ref(),
                    "Change picture",
                    &picture_value,
                    t,
                    false,
                    || Picker {
                        decl: m.path().clone(),
                        construct: t.category_construct.clone(),
                        field: t.picture_field.clone(),
                        current: picture_value.clone(),
                        search: String::new(),
                        custom: String::new(),
                    },
                );
            }
            if let Some(gal) = desc_galley {
                let pos = g.at(cx + text_rect.x, cy + t.header_height + text_rect.y);
                ui.painter().galley(pos, gal, color(t.desc_style.color));
            }
        }

        // Decisions: the game's first (read-only), then the mod's.
        let step = t.entry_height;
        let x = cx;
        let mut y = entries_y;
        let selected_game = match &self.selected {
            Selected::Game(id) => Some(id.clone()),
            _ => None,
        };
        for gd in game {
            let look = RowLook {
                title: gd.name.clone(),
                icon: gd.icon.clone(),
                cost: gd.cost,
                days: gd.days,
                mission: gd.mission_days,
                good: true,
                conditions: gd
                    .conditional
                    .then(|| "Has conditions in the game's files".to_owned()),
                greyed: true,
                game: true,
                targeted: None,
            };
            let rect = Rect::from_min_size(g.at(x, y), vec2(t.width, step) * scale);
            let selected = selected_game.as_deref() == Some(gd.id.as_str());
            self.draw_row(ui, host, t, &g, rect, &look, selected, None, &heading);
            let resp = ui
                .interact(rect, self.id().with(("game-row", &gd.id)), Sense::click())
                .on_hover_text(format!(
                    "{}\nDefined by the game ({}): read-only.",
                    gd.name, gd.file
                ));
            resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, &gd.name));
            if resp.clicked() {
                self.select(Selected::Game(gd.id.clone()), out);
            }
            y += step;
        }

        let first_mod_y = y;
        let n = m.decisions.len();
        // While dragging, the others make room where it would go.
        let order: Vec<usize> = match self.drag {
            Some(d) if d.to != d.from => {
                let mut o: Vec<usize> = (0..n).collect();
                let moved = o.remove(d.from);
                o.insert(d.to, moved);
                o
            }
            _ => (0..n).collect(),
        };
        let mut dragged_rect = None;
        let mut drop = None;
        for (slot, &i) in order.iter().enumerate() {
            let d = &m.decisions[i];
            let look = self.look(d, t, dec_schema, host);
            let target_y = first_mod_y + slot as f32 * step;
            // Rows glide to their new place.
            let anim_y = ui.ctx().animate_value_with_time(
                self.id().with(("row-y", d.path())),
                target_y,
                0.12,
            );
            let rect = Rect::from_min_size(g.at(x, anim_y), vec2(t.width, step) * scale);
            let id = self.id().with(("row", d.path()));
            let dragging = self.drag.is_some_and(|dr| dr.from == i);
            if dragging {
                dragged_rect = Some((i, look));
                // Still sense, to keep the drag going.
                let resp = ui.interact(rect, id, Sense::click_and_drag());
                if resp.drag_stopped() {
                    drop = Some(i);
                }
                continue;
            }
            let selected = self.selected == Selected::Decision(d.path().clone());
            let editing = self
                .editing
                .as_ref()
                .is_some_and(|e| e.target == Target::Decision(d.path().clone()));
            let resp = ui.interact(rect, id, Sense::click_and_drag());
            resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, &look.title));
            self.draw_row(
                ui,
                host,
                t,
                &g,
                rect,
                &look,
                selected,
                Some(&resp),
                &heading,
            );
            let resp = match &look.conditions {
                Some(c) if !editing => resp.on_hover_text(format!(
                    "{}  Conditional: the game greys it out until\n{c}",
                    icon::FUNNEL
                )),
                _ => resp,
            };
            if resp.hovered() && self.drag.is_none() && !editing {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
            }
            // Name: renamed in place once selected.
            let name_rect = g.rect(x, anim_y, &t.name);
            if editing {
                if let Some(op) = self.edit_slot(ui, name_rect, t, &heading, scale, m) {
                    out.ops.push(op);
                }
            } else if resp.clicked() {
                let on_name = resp
                    .interact_pointer_pos()
                    .is_some_and(|p| name_rect.contains(p));
                if selected && on_name {
                    self.start_edit(Target::Decision(d.path().clone()), &d.model, &t.name_field);
                } else {
                    self.select(Selected::Decision(d.path().clone()), out);
                }
            }
            if resp.double_clicked() && !editing {
                self.start_edit(Target::Decision(d.path().clone()), &d.model, &t.name_field);
            }
            // Icon: click to pick another.
            let icon_rect = g.rect(x, anim_y, &t.icon);
            let icon_value = d
                .field(&t.icon_field)
                .map(str::to_owned)
                .or_else(|| field_default(dec_schema, &t.icon_field))
                .unwrap_or_default();
            let icon_resp = ui
                .interact(icon_rect, id.with("icon"), Sense::click())
                .on_hover_text(format!("{}  Change icon", icon::IMAGES));
            icon_resp.widget_info(|| {
                WidgetInfo::labeled(
                    Role::Button,
                    true,
                    format!("Change the icon of “{}”", look.title),
                )
            });
            if icon_resp.hovered() {
                ui.painter().rect_stroke(
                    icon_rect.expand(2.0),
                    CornerRadius::same(3),
                    Stroke::new(1.5, theme.palette.accent),
                    StrokeKind::Outside,
                );
            }
            if icon_resp.clicked() {
                self.select(Selected::Decision(d.path().clone()), out);
                self.picker = Some(Picker {
                    decl: d.path().clone(),
                    construct: t.decision_construct.clone(),
                    field: t.icon_field.clone(),
                    current: icon_value,
                    search: String::new(),
                    custom: String::new(),
                });
            }
            // Drag to reorder.
            if resp.drag_started()
                && let Some(p) = resp.interact_pointer_pos()
            {
                self.editing = None;
                self.drag = Some(Drag {
                    from: i,
                    to: i,
                    grab: p.y - rect.top(),
                });
            }
            // Hover controls: up, down, remove.
            if ui.rect_contains_pointer(rect) && self.drag.is_none() && !editing {
                self.row_controls(ui, m, text, i, &look.title, rect, t, &g, anim_y, out);
            }
        }

        // The dragged decision floats under the pointer.
        if let (Some(mut d), Some((i, look))) = (self.drag, dragged_rect) {
            let pointer = ui.ctx().pointer_interact_pos();
            if let Some(p) = pointer {
                let top = p.y - d.grab;
                let slot = ((top - g.at(0.0, first_mod_y).y) / (step * scale)).round();
                let want = (slot.max(0.0) as usize).min(n.saturating_sub(1));
                if want == i || m.can_move(i, want) {
                    d.to = want;
                }
                self.drag = Some(d);
                let rect =
                    Rect::from_min_size(pos2(g.at(x, 0.0).x, top), vec2(t.width, step) * scale);
                ui.painter().add(
                    Shadow {
                        offset: [0, 6],
                        blur: 18,
                        spread: 0,
                        color: Color32::from_black_alpha(140),
                    }
                    .as_shape(rect, CornerRadius::same(3)),
                );
                self.draw_row(ui, host, t, &g, rect, &look, true, None, &heading);
                // Where it lands.
                let land = g.at(x, first_mod_y + d.to as f32 * step);
                ui.painter().hline(
                    land.x..=land.x + t.width * scale,
                    land.y + if d.to > d.from { step * scale } else { 0.0 },
                    Stroke::new(2.0, theme.palette.accent),
                );
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
            }
            let released = ui.input(|inp| inp.pointer.any_released()) || drop.is_some();
            if released || pointer.is_none() {
                let d = self.drag.take().unwrap_or(d);
                if d.to != d.from
                    && let Some(op) = ops::move_decision(m, text, d.from, d.to)
                {
                    out.ops.push(op);
                }
            }
        }

        // + New decision.
        let add_y = first_mod_y + n as f32 * step;
        let add_rect = Rect::from_min_size(g.at(x, add_y), vec2(t.width, step - 4.0) * scale)
            .shrink2(vec2(4.0, 3.0) * scale);
        let resp = ui
            .interact(add_rect, self.id().with("add-decision"), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, "New decision"));
        let hover = ui.ctx().animate_bool_responsive(resp.id, resp.hovered());
        let ink = color(t.ink);
        let a = (80.0 + 130.0 * hover) as u8;
        if hover > 0.0 {
            ui.painter().rect_filled(
                add_rect,
                CornerRadius::same(3),
                alpha(ink, (16.0 * hover) as u8),
            );
        }
        dashed_rect(ui, add_rect, Stroke::new(1.2, alpha(ink, a)));
        ui.painter().text(
            add_rect.center(),
            Align2::CENTER_CENTER,
            format!("{}  New decision", icon::PLUS),
            FontId::proportional(14.0 * scale.max(0.85)),
            alpha(ink, a.saturating_add(40)),
        );
        if resp.clicked() {
            self.add_decision(m, t, out);
        }
        let _ = text;
    }

    fn add_decision(&mut self, m: &CategoryModel, t: &DecisionPanelTemplate, out: &mut Out) {
        let taken = |n: &str| m.decisions.iter().any(|d| d.name() == n);
        let name = ops::free_name("NewDecision", &taken);
        out.ops.push(ops::add_decision(
            m,
            &t.decision_construct,
            &name,
            &t.name_field,
            &t.cost_field,
        ));
        let mut path = m.path().clone();
        path.segments.push((t.decision_construct.clone(), name));
        self.select(Selected::Decision(path), out);
    }

    fn header(&self, ui: &mut Ui, m: &CategoryModel, check: Option<&CheckOutput>) {
        let vanilla = self.extend;
        let theme = Theme::current(ui.ctx());
        let id = check.and_then(|c| generated_id(c, &self.decl));
        ui.horizontal(|ui| {
            ui.add_space(4.0);
            widgets::badge(ui, "DECISION CATEGORY", Tone::Accent);
            ui.label(
                RichText::new(&m.category.name)
                    .font(theme.heading_font(20.0))
                    .color(theme.palette.text),
            );
            if let Some(id) = id {
                ui.label(
                    RichText::new(id)
                        .font(FontId::monospace(12.0))
                        .color(theme.palette.text_weak),
                )
                .on_hover_text("Game ID");
            }
            if vanilla {
                labeled_badge(ui, "EXTENDS A GAME CATEGORY", Tone::Info).on_hover_text(
                    "The game defines decisions in this category too; they are listed read-only.",
                );
            }
            if ui.available_width() > 260.0 {
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    ui.add_space(8.0);
                    ui.label(
                        RichText::new("Drag to reorder · click a name to rename")
                            .color(theme.palette.text_faint)
                            .size(12.0),
                    );
                    ui.label(RichText::new(icon::HAND_GRABBING).color(theme.palette.text_faint));
                });
            }
        });
    }

    fn panel_frame(
        &self,
        ui: &mut Ui,
        host: &mut dyn DecisionHost,
        t: &DecisionPanelTemplate,
        g: &Geo,
        panel: Rect,
    ) {
        ui.painter().add(
            Shadow {
                offset: [0, 8],
                blur: 28,
                spread: 2,
                color: Color32::from_black_alpha(110),
            }
            .as_shape(panel.shrink(4.0), CornerRadius::same(6)),
        );
        match t.frame.as_ref().and_then(|s| host.sprite(ui.ctx(), s)) {
            Some(tex) => nine_slice(ui, &tex, panel, t.frame_border, g.scale),
            None => {
                let fill = color(t.panel);
                let painter = ui.painter();
                painter.rect(
                    panel,
                    CornerRadius::same(4),
                    fill,
                    Stroke::new(1.5, color(t.border)),
                    StrokeKind::Inside,
                );
                // A lighter inner rule and a darker title band.
                painter.rect_stroke(
                    panel.shrink(4.0),
                    CornerRadius::same(2),
                    Stroke::new(1.0, Color32::from_white_alpha(14)),
                    StrokeKind::Inside,
                );
                let band = Rect::from_min_max(
                    panel.min + vec2(4.0, 4.0),
                    pos2(panel.right() - 4.0, g.at(0.0, t.content.y - 6.0).y),
                );
                painter.rect_filled(band, CornerRadius::same(2), Color32::from_black_alpha(40));
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn category_header(
        &mut self,
        ui: &mut Ui,
        host: &mut dyn DecisionHost,
        m: &CategoryModel,
        t: &DecisionPanelTemplate,
        g: &Geo,
        schema: Option<&ConstructSchema>,
        game_cat: Option<&GameCategory>,
        heading: &FontId,
        out: &mut Out,
    ) {
        let (x, y) = (t.content.x, t.content.y);
        let header = Rect::from_min_size(g.at(x, y), vec2(t.width, t.header_height) * g.scale);
        let art = g.rect(x, y, &t.header_art);
        match t
            .header_sprite
            .as_ref()
            .and_then(|s| host.sprite(ui.ctx(), s))
        {
            Some(tex) => {
                ui.painter().image(
                    tex.id(),
                    art,
                    Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)),
                    Color32::WHITE,
                );
            }
            None => {
                let fill = color(t.header_fill);
                ui.painter().rect(
                    art,
                    CornerRadius::same(3),
                    fill,
                    Stroke::new(1.0, Color32::from_black_alpha(160)),
                    StrokeKind::Inside,
                );
                let top = Rect::from_min_size(art.min, vec2(art.width(), art.height() * 0.45));
                ui.painter()
                    .rect_filled(top, CornerRadius::same(3), Color32::from_white_alpha(12));
                let inset = Rect::from_min_max(
                    pos2(
                        g.rect(x, y, &t.category_name).left() - 6.0,
                        art.top() + 8.0 * g.scale,
                    ),
                    pos2(art.right() - 10.0 * g.scale, art.bottom() - 8.0 * g.scale),
                );
                ui.painter().rect_filled(
                    inset,
                    CornerRadius::same(2),
                    Color32::from_black_alpha(70),
                );
            }
        }
        let selected = self.selected == Selected::Category;
        let resp = ui.interact(header, self.id().with("category-header"), Sense::click());
        let name = match (game_cat, m.category.field_text(&t.name_field)) {
            (Some(c), _) => c.name.clone(),
            (None, TextValue::Literal(s)) if !s.is_empty() => s,
            (None, TextValue::Code(c)) => c,
            _ => m.category.name.clone(),
        };
        resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, &name));
        if selected {
            ui.painter().rect_stroke(
                art.expand(2.0),
                CornerRadius::same(4),
                Stroke::new(2.0, Theme::current(ui.ctx()).palette.accent),
                StrokeKind::Outside,
            );
        }
        // Icon: the game's (read-only), or the mod's (click to change).
        let icon_rect = g.rect(x, y, &t.category_icon);
        if self.extend {
            let sprite = game_cat.map_or("GFX_decision_category_generic", |c| c.icon.as_str());
            if let Some(tex) = host.sprite(ui.ctx(), sprite) {
                fit_image(ui, &tex, icon_rect, 2.0, Color32::WHITE);
            }
        }
        let icon_value = m
            .category
            .field_source(&t.icon_field)
            .map(str::to_owned)
            .or_else(|| field_default(schema, &t.icon_field))
            .unwrap_or_default();
        let sprite = sprite_name(host, &t.category_construct, &t.icon_field, &icon_value);
        let tex = host.sprite(ui.ctx(), &sprite);
        if !self.extend {
            self.sprite_slot(
                ui,
                icon_rect,
                tex.as_ref(),
                "Change category icon",
                &icon_value,
                t,
                true,
                || Picker {
                    decl: m.path().clone(),
                    construct: t.category_construct.clone(),
                    field: t.icon_field.clone(),
                    current: icon_value.clone(),
                    search: String::new(),
                    custom: String::new(),
                },
            );
        }
        // Name.
        let name_rect = g.rect(x, y, &t.category_name);
        let editing = self
            .editing
            .as_ref()
            .is_some_and(|e| e.target == Target::Category);
        if editing {
            if let Some(op) = self.edit_slot(ui, name_rect, t, heading, g.scale, m) {
                out.ops.push(op);
            }
        } else {
            let style = &t.category_name_style;
            let f = font(style, g.scale, heading);
            let gal = ui
                .painter()
                .layout(name.clone(), f, color(style.color), name_rect.width());
            let pos = pos2(
                match style.align {
                    TextAlign::Left => name_rect.left(),
                    TextAlign::Right => name_rect.right() - gal.size().x,
                    TextAlign::Center => name_rect.center().x - gal.size().x / 2.0,
                },
                name_rect.center().y - gal.size().y / 2.0,
            );
            ui.painter_at(name_rect.expand(4.0))
                .galley(pos, gal, color(style.color));
            if resp.clicked() {
                let on_name = resp
                    .interact_pointer_pos()
                    .is_some_and(|p| name_rect.contains(p));
                if selected && on_name && !self.extend {
                    self.start_edit(Target::Category, &m.category, &t.name_field);
                } else {
                    self.select(Selected::Category, out);
                }
            }
        }
    }

    /// A clickable sprite (icon, picture) opening the picker.
    #[allow(clippy::too_many_arguments)]
    fn sprite_slot(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        tex: Option<&TextureHandle>,
        label: &str,
        value: &str,
        t: &DecisionPanelTemplate,
        icon_like: bool,
        picker: impl FnOnce() -> Picker,
    ) {
        match tex {
            Some(tex) if icon_like => {
                fit_image(ui, tex, rect, 2.0, Color32::WHITE);
            }
            Some(tex) => {
                ui.painter().image(
                    tex.id(),
                    rect,
                    Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)),
                    Color32::WHITE,
                );
            }
            None => {
                let ink = color(t.ink);
                ui.painter().rect(
                    rect.shrink(1.0),
                    CornerRadius::same(3),
                    Color32::from_black_alpha(70),
                    Stroke::new(1.0, alpha(ink, 60)),
                    StrokeKind::Inside,
                );
                ui.painter().text(
                    rect.center(),
                    Align2::CENTER_CENTER,
                    if icon_like { icon::STAMP } else { icon::IMAGE },
                    FontId::proportional(rect.height().min(rect.width()) * 0.45),
                    alpha(ink, 140),
                );
            }
        }
        let resp = ui
            .interact(rect, self.id().with(("sprite", label)), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(if value.is_empty() { label } else { value });
        resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, label));
        let hover = ui.ctx().animate_bool_responsive(resp.id, resp.hovered());
        if hover > 0.0 {
            ui.painter().rect_filled(
                rect,
                CornerRadius::same(3),
                Color32::from_black_alpha((120.0 * hover) as u8),
            );
            ui.painter().text(
                rect.center(),
                Align2::CENTER_CENTER,
                icon::IMAGES,
                FontId::proportional(16.0),
                Color32::from_white_alpha((255.0 * hover) as u8),
            );
        }
        if resp.clicked() {
            self.picker = Some(picker());
        }
    }

    /// One entry of the panel (art, icon, name, cost/timer, select button).
    #[allow(clippy::too_many_arguments)]
    fn draw_row(
        &self,
        ui: &mut Ui,
        host: &mut dyn DecisionHost,
        t: &DecisionPanelTemplate,
        g: &Geo,
        rect: Rect,
        look: &RowLook,
        selected: bool,
        resp: Option<&Response>,
        heading: &FontId,
    ) {
        let theme = Theme::current(ui.ctx());
        let (x, y) = (rect.left(), rect.top());
        let at = |r: &TRect| {
            Rect::from_min_size(
                pos2(x, y) + vec2(r.x, r.y) * g.scale,
                vec2(r.w, r.h) * g.scale,
            )
        };
        let art = at(&t.entry_art);
        match t
            .entry_sprite
            .as_ref()
            .and_then(|s| host.sprite(ui.ctx(), s))
        {
            Some(tex) => {
                ui.painter().image(
                    tex.id(),
                    art,
                    Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)),
                    Color32::WHITE,
                );
            }
            None => {
                let fill = color(t.entry_fill);
                ui.painter().rect(
                    art,
                    CornerRadius::same(3),
                    fill,
                    Stroke::new(1.0, Color32::from_black_alpha(150)),
                    StrokeKind::Inside,
                );
                let top = Rect::from_min_size(art.min, vec2(art.width(), art.height() / 2.0));
                ui.painter()
                    .rect_filled(top, CornerRadius::same(3), Color32::from_white_alpha(9));
            }
        }
        let hover = resp.map_or(0.0, |r| ui.ctx().animate_bool_responsive(r.id, r.hovered()));
        if hover > 0.0 {
            ui.painter().rect_filled(
                art,
                CornerRadius::same(3),
                Color32::from_white_alpha((14.0 * hover) as u8),
            );
        }
        // Conditional: the game greys it out until its conditions hold.
        if look.greyed {
            ui.painter()
                .rect_filled(art, CornerRadius::same(3), Color32::from_black_alpha(70));
        }
        // Icon.
        let icon_rect = at(&t.icon);
        let dim = if look.greyed { 150 } else { 255 };
        match host.sprite(ui.ctx(), &look.icon) {
            Some(tex) => {
                fit_image(ui, &tex, icon_rect, 1.5 * g.scale, Color32::from_gray(dim));
            }
            None => {
                ui.painter().text(
                    icon_rect.center(),
                    Align2::CENTER_CENTER,
                    icon::STAMP,
                    FontId::proportional(18.0 * g.scale),
                    alpha(color(t.ink), dim.min(200)),
                );
            }
        }
        // Cost and timer, right-aligned: [⧗ 30 days]  [PP] 50.
        let cost_rect = at(&t.cost);
        let cost_font = font(&t.cost_style, g.scale, heading);
        let cost_ink = if look.greyed {
            alpha(color(t.cost_style.color), 150)
        } else {
            color(t.cost_style.color)
        };
        let mut right = cost_rect.right();
        let mut cluster_left = right;
        let cy = cost_rect.center().y;
        let painter = ui.painter_at(cost_rect.expand(2.0));
        if look.cost != 0 || look.mission == 0 {
            let r = painter.text(
                pos2(right, cy),
                Align2::RIGHT_CENTER,
                look.cost.to_string(),
                cost_font.clone(),
                cost_ink,
            );
            right = r.left() - 3.0 * g.scale;
            let pp = Rect::from_center_size(
                pos2(right - 9.0 * g.scale, cy),
                Vec2::splat(18.0 * g.scale),
            );
            match t.cost_icon.as_ref().and_then(|s| host.sprite(ui.ctx(), s)) {
                Some(tex) => {
                    fit_image(ui, &tex, pp, g.scale, Color32::from_gray(dim));
                }
                None => {
                    painter.text(
                        pp.center(),
                        Align2::CENTER_CENTER,
                        icon::COIN,
                        FontId::proportional(14.0 * g.scale),
                        alpha(theme.palette.warning, dim),
                    );
                }
            }
            right = pp.left() - 10.0 * g.scale;
            cluster_left = pp.left();
        }
        let days = if look.mission > 0 {
            look.mission
        } else {
            look.days
        };
        if days > 0 {
            let label = if days == 1 {
                "1 day".to_owned()
            } else {
                format!("{days} days")
            };
            let r = painter.text(
                pos2(right, cy),
                Align2::RIGHT_CENTER,
                label,
                FontId::proportional(13.0 * g.scale),
                alpha(cost_ink, 220),
            );
            let glyph = painter.text(
                pos2(r.left() - 3.0 * g.scale, cy),
                Align2::RIGHT_CENTER,
                if look.mission > 0 {
                    icon::TIMER
                } else {
                    icon::HOURGLASS
                },
                FontId::proportional(13.0 * g.scale),
                alpha(cost_ink, 200),
            );
            cluster_left = glyph.left();
        }
        // Name.
        let ink = color(t.name_style.color);
        let ink = if look.greyed { alpha(ink, 150) } else { ink };
        let mut tags = Vec::new();
        if look.game {
            tags.push((icon::LOCK_SIMPLE, "vanilla".to_owned(), theme.palette.info));
        }
        if let Some(kind) = &look.targeted {
            let word = format!("per {}", kind.to_lowercase());
            tags.push((icon::CROSSHAIR, word, theme.palette.accent));
        }
        if look.conditions.is_some() && !look.game {
            tags.push((
                icon::FUNNEL,
                "conditional".to_owned(),
                theme.palette.warning,
            ));
        }
        // The name stops before the tags and the cost; long names wrap to
        // two lines, then end with an ellipsis.
        let f = FontId::proportional(10.5 * g.scale.max(0.85));
        let pills: Vec<_> = tags
            .into_iter()
            .map(|(glyph, word, tone)| {
                let gw = ui
                    .painter()
                    .layout_no_wrap(format!("{glyph} {word}"), f.clone(), tone);
                (gw, tone)
            })
            .collect();
        let gap = 5.0 * g.scale;
        let tags_w: f32 = pills.iter().map(|(gw, _)| gw.size().x + 8.0 + gap).sum();
        let name_rect =
            at(&t.name).with_max_x(at(&t.name).right().min(cluster_left - 8.0 * g.scale));
        let name_w = (name_rect.width() - tags_w).max(40.0);
        let mut job = egui::text::LayoutJob::simple(
            look.title.clone(),
            font(&t.name_style, g.scale, heading),
            ink,
            name_w,
        );
        job.wrap.max_rows = 2;
        job.wrap.overflow_character = Some('…');
        let gal = ui.painter().layout_job(job);
        let name_end = name_rect.left() + gal.size().x;
        ui.painter_at(name_rect).galley(
            pos2(name_rect.left(), name_rect.center().y - gal.size().y / 2.0),
            gal,
            ink,
        );
        let mut tag_x = name_end + 8.0 * g.scale;
        for (gw, tone) in pills {
            let pill = Rect::from_min_size(
                pos2(tag_x, name_rect.center().y - gw.size().y / 2.0 - 1.0),
                gw.size() + vec2(8.0, 2.0),
            );
            tag_x = pill.right() + gap;
            ui.painter().rect(
                pill,
                CornerRadius::same(3),
                Color32::from_black_alpha(150),
                Stroke::new(1.0, alpha(tone, 120)),
                StrokeKind::Inside,
            );
            ui.painter().galley(pill.min + vec2(4.0, 1.0), gw, tone);
        }
        // Select button / mission timer.
        let (sprite, r) = if look.mission > 0 {
            (t.timer_icon.as_ref(), at(&t.timer))
        } else {
            (t.select_icon.as_ref(), at(&t.select))
        };
        match sprite.and_then(|s| host.sprite(ui.ctx(), s)) {
            Some(tex) => {
                // Strips: the first frame (the cache cuts it).
                fit_image(ui, &tex, r, g.scale, Color32::from_gray(dim));
            }
            None => {
                let glyph = if look.mission > 0 {
                    icon::TIMER
                } else {
                    icon::ENVELOPE_SIMPLE
                };
                let b = Rect::from_center_size(r.center(), Vec2::splat(r.height()));
                ui.painter()
                    .rect_filled(b, CornerRadius::same(3), Color32::from_black_alpha(70));
                ui.painter().text(
                    b.center(),
                    Align2::CENTER_CENTER,
                    glyph,
                    FontId::proportional(15.0 * g.scale),
                    alpha(color(t.ink), dim.min(210)),
                );
            }
        }
        // Mission progress bar.
        if look.mission > 0 {
            let bar = at(&t.progress);
            let sprite = if look.good {
                t.progress_good.as_ref()
            } else {
                t.progress_bad.as_ref()
            };
            match sprite.and_then(|s| host.sprite(ui.ctx(), s)) {
                Some(tex) => {
                    ui.painter().image(
                        tex.id(),
                        bar,
                        Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)),
                        Color32::WHITE,
                    );
                }
                None => {
                    let c = if look.good {
                        theme.palette.success
                    } else {
                        theme.palette.error
                    };
                    let h = bar.height().min(4.0 * g.scale);
                    let bar = Rect::from_min_size(
                        pos2(bar.left(), bar.bottom() - h),
                        vec2(bar.width(), h),
                    );
                    ui.painter()
                        .rect_filled(bar, CornerRadius::same(1), alpha(c, 170));
                }
            }
        }
        if selected {
            ui.painter().rect_stroke(
                art.expand(1.5),
                CornerRadius::same(4),
                Stroke::new(2.0, theme.palette.accent),
                StrokeKind::Outside,
            );
        }
    }

    /// Up, down and remove buttons over a hovered decision.
    #[allow(clippy::too_many_arguments)]
    fn row_controls(
        &mut self,
        ui: &mut Ui,
        m: &CategoryModel,
        text: &str,
        i: usize,
        title: &str,
        rect: Rect,
        t: &DecisionPanelTemplate,
        g: &Geo,
        y: f32,
        out: &mut Out,
    ) {
        let n = m.decisions.len();
        let sel = g.rect(t.content.x, y, &t.select);
        let buttons = [
            (
                icon::ARROW_UP,
                format!("Move “{title}” up"),
                i > 0 && m.can_move(i, i - 1),
            ),
            (
                icon::ARROW_DOWN,
                format!("Move “{title}” down"),
                i + 1 < n && m.can_move(i, i + 1),
            ),
            (icon::TRASH, format!("Remove “{title}”"), true),
        ];
        let size = 22.0;
        let right = sel.right();
        // A backing plate over the select button.
        let plate = Rect::from_min_max(
            pos2(right - 3.0 * size - 8.0, rect.center().y - size / 2.0 - 3.0),
            pos2(right + 2.0, rect.center().y + size / 2.0 + 3.0),
        );
        ui.painter().rect(
            plate,
            CornerRadius::same(4),
            Color32::from_black_alpha(190),
            Stroke::new(1.0, Color32::from_white_alpha(28)),
            StrokeKind::Inside,
        );
        for (k, (glyph, label, enabled)) in buttons.into_iter().enumerate() {
            let b = Rect::from_center_size(
                pos2(
                    right - size / 2.0 - (2 - k) as f32 * (size + 2.0),
                    rect.center().y,
                ),
                Vec2::splat(size),
            );
            let resp = ui
                .interact(
                    b,
                    self.id().with(("row-ctl", i, k)),
                    if enabled {
                        Sense::click()
                    } else {
                        Sense::hover()
                    },
                )
                .on_hover_text(&label);
            resp.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, &label));
            if resp.hovered() && enabled {
                ui.painter()
                    .rect_filled(b, CornerRadius::same(3), Color32::from_white_alpha(30));
            }
            let accent = Theme::current(ui.ctx()).palette.accent;
            let c = match (enabled, resp.hovered()) {
                (false, _) => Color32::from_white_alpha(55),
                (true, true) => accent,
                (true, false) => Color32::from_white_alpha(230),
            };
            ui.painter().text(
                b.center(),
                Align2::CENTER_CENTER,
                glyph,
                FontId::proportional(13.5),
                c,
            );
            if resp.clicked() {
                let op = match k {
                    0 => ops::move_decision(m, text, i, i - 1),
                    1 => ops::move_decision(m, text, i, i + 1),
                    _ => ops::remove_decision(m, i),
                };
                out.ops.extend(op);
            }
        }
    }

    fn start_edit(&mut self, target: Target, model: &EventModel, field: &str) {
        let (buffer, code) = match model.field_text(field) {
            TextValue::Literal(s) => (s, false),
            TextValue::Code(c) => (c, true),
            TextValue::Missing => (String::new(), false),
        };
        self.editing = Some(Editing {
            target,
            buffer,
            code,
            started: false,
        });
    }

    /// The in-place rename box. Returns the edit when committed.
    fn edit_slot(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        t: &DecisionPanelTemplate,
        heading: &FontId,
        scale: f32,
        m: &CategoryModel,
    ) -> Option<EditOp> {
        let accent = Theme::current(ui.ctx()).palette.accent;
        let target = self.editing.as_ref()?.target.clone();
        let edit_id = self.id().with(("rename", &target));
        let edit = self.editing.as_mut()?;
        let (style, model) = match &target {
            Target::Category => (&t.category_name_style, &m.category),
            Target::Decision(p) => (&t.name_style, &m.decisions[m.index_of(p)?].model),
        };
        ui.painter().rect(
            rect.expand(3.0),
            CornerRadius::same(3),
            Color32::from_black_alpha(150),
            Stroke::new(1.5, accent),
            StrokeKind::Outside,
        );
        let f = if edit.code {
            FontId::monospace(style.size * scale * 0.85)
        } else {
            font(style, scale, heading)
        };
        let align = match style.align {
            TextAlign::Center => Align2::CENTER_CENTER,
            _ => Align2::LEFT_CENTER,
        };
        let resp = ui.put(
            rect,
            egui::TextEdit::singleline(&mut edit.buffer)
                .id(edit_id)
                .font(f)
                .text_color(color(style.color))
                .frame(egui::Frame::NONE)
                .align(align)
                .desired_width(rect.width())
                .margin(egui::Margin::ZERO),
        );
        name_widget(ui, &resp, "New name");
        if !edit.started {
            edit.started = true;
            resp.request_focus();
            let mut state = egui::TextEdit::load_state(ui.ctx(), edit_id).unwrap_or_default();
            state
                .cursor
                .set_char_range(Some(CCursorRange::select_all_str(&edit.buffer)));
            state.store(ui.ctx(), edit_id);
            return None;
        }
        if ui.input(|i| i.key_pressed(Key::Escape)) {
            self.editing = None;
            return None;
        }
        if resp.lost_focus() {
            let edit = self.editing.take()?;
            let old = match model.field_text(&t.name_field) {
                TextValue::Literal(s) => s,
                TextValue::Code(c) => c,
                TextValue::Missing => String::new(),
            };
            if edit.buffer == old {
                return None;
            }
            return Some(if edit.code {
                eops::set_code(model, &t.name_field, &edit.buffer)
            } else {
                eops::set_text(model, &t.name_field, &edit.buffer)
            });
        }
        None
    }

    // ------------------------------------------------------------- side panel

    #[allow(clippy::too_many_arguments)]
    fn side_panel(
        &mut self,
        ui: &mut Ui,
        host: &mut dyn DecisionHost,
        m: &CategoryModel,
        text: &str,
        t: &DecisionPanelTemplate,
        side: &GameSide,
        cat_schema: Option<&ConstructSchema>,
        dec_schema: Option<&ConstructSchema>,
        out: &mut Out,
    ) {
        let game = &side.decisions;
        ui.spacing_mut().item_spacing.y = 6.0;
        // Tabs.
        ui.horizontal(|ui| {
            for (tab, label, glyph) in [
                (Tab::Decision, "Decision", icon::GAVEL),
                (Tab::Category, "Category", icon::STAMP),
            ] {
                let on = self.tab == tab;
                let r = ui.add(
                    egui::Button::selectable(on, format!("{glyph}  {label}"))
                        .min_size(vec2(110.0, 28.0)),
                );
                if r.clicked() && !on {
                    self.tab = tab;
                }
            }
        });
        ui.add_space(4.0);
        match self.tab {
            Tab::Category => self.category_panel(
                ui,
                host,
                m,
                text,
                t,
                side.category.as_ref(),
                cat_schema,
                out,
            ),
            Tab::Decision => match self.selected.clone() {
                Selected::Decision(p) => match m.index_of(&p) {
                    Some(i) => self.decision_panel(ui, host, m, text, t, i, dec_schema, out),
                    None => self.no_decision(ui, m, t, out),
                },
                Selected::Game(id) => match game.iter().find(|g| g.id == id) {
                    Some(g) => game_panel(ui, host, g),
                    None => self.no_decision(ui, m, t, out),
                },
                Selected::Category => self.no_decision(ui, m, t, out),
            },
        }
    }

    fn no_decision(
        &mut self,
        ui: &mut Ui,
        m: &CategoryModel,
        t: &DecisionPanelTemplate,
        out: &mut Out,
    ) {
        let action = widgets::empty_state(
            ui,
            icon::GAVEL,
            "No decision selected",
            "Click a decision in the panel to edit it, or add one.",
            Some((icon::PLUS, "New decision")),
        );
        if action {
            self.add_decision(m, t, out);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn decision_panel(
        &mut self,
        ui: &mut Ui,
        host: &mut dyn DecisionHost,
        m: &CategoryModel,
        text: &str,
        t: &DecisionPanelTemplate,
        i: usize,
        schema: Option<&ConstructSchema>,
        out: &mut Out,
    ) {
        let theme = Theme::current(ui.ctx());
        let d = &m.decisions[i];
        let model = &d.model;
        let path = d.path().clone();
        let icon_value = d
            .field(&t.icon_field)
            .map(str::to_owned)
            .or_else(|| field_default(schema, &t.icon_field))
            .unwrap_or_default();
        let sprite = sprite_name(host, &t.decision_construct, &t.icon_field, &icon_value);
        // Title row: icon (click to change), name, remove.
        ui.horizontal(|ui| {
            let (r, resp) = ui.allocate_exact_size(Vec2::splat(44.0), Sense::click());
            resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Change icon"));
            let resp = resp.on_hover_text(format!("{}  Change icon ({icon_value})", icon::IMAGES));
            ui.painter().rect(
                r,
                theme.radius(),
                theme.palette.bg_input,
                Stroke::new(
                    1.0,
                    if resp.hovered() {
                        theme.palette.accent
                    } else {
                        theme.palette.border
                    },
                ),
                StrokeKind::Inside,
            );
            match host.sprite(ui.ctx(), &sprite) {
                Some(tex) => {
                    fit_image(ui, &tex, r.shrink(5.0), 2.0, Color32::WHITE);
                }
                None => {
                    ui.painter().text(
                        r.center(),
                        Align2::CENTER_CENTER,
                        icon::STAMP,
                        FontId::proportional(20.0),
                        theme.palette.text_weak,
                    );
                }
            }
            if resp.clicked() {
                self.picker = Some(Picker {
                    decl: path.clone(),
                    construct: t.decision_construct.clone(),
                    field: t.icon_field.clone(),
                    current: icon_value.clone(),
                    search: String::new(),
                    custom: String::new(),
                });
            }
            ui.vertical(|ui| {
                ui.label(
                    RichText::new(d.title(&t.name_field))
                        .font(theme.heading_font(18.0))
                        .color(theme.palette.text),
                );
                ui.label(
                    RichText::new(format!("{} {}", t.decision_construct, d.name()))
                        .font(FontId::monospace(11.5))
                        .color(theme.palette.text_weak),
                );
            });
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                let label = format!("Remove “{}”", d.title(&t.name_field));
                if widgets::icon_button(ui, icon::TRASH, &label).clicked()
                    && let Some(op) = ops::remove_decision(m, i)
                {
                    out.ops.push(op);
                }
            });
        });
        ui.add_space(2.0);

        let shown: Vec<String> = [&t.name_field, &t.desc_field, &t.icon_field]
            .into_iter()
            .cloned()
            .collect();
        let key = |f: &str| format!("{}/{f}", path.segments.last().map_or("", |s| s.1.as_str()));

        // Text.
        widgets::Section::new("Text")
            .icon(icon::TEXT_T)
            .id_salt(("decision-text", &self.decl))
            .show(ui, |ui| {
                for f in [&t.name_field, &t.desc_field] {
                    let current = match model.field_text(f) {
                        TextValue::Literal(s) => s,
                        TextValue::Code(c) => c,
                        TextValue::Missing => String::new(),
                    };
                    let multiline = f == &t.desc_field;
                    widgets::field_row(ui, &humanize(f), |ui| {
                        if let Some(v) =
                            self.text_input(ui, &key(f), &humanize(f), &current, multiline)
                        {
                            out.ops.push(eops::set_text(model, f, &v));
                        }
                    });
                }
            });

        let mission_days = d.field(&t.mission_field).and_then(parse_days).unwrap_or(0);
        let fields: Vec<FieldSchema> = schema.map(|s| s.fields.clone()).unwrap_or_default();
        let field_of = |name: &str| fields.iter().find(|f| f.name == name).cloned();
        let clauses: Vec<String> = schema
            .map(|s| s.clauses.iter().map(|c| c.name.clone()).collect())
            .unwrap_or_else(|| model.clauses.keys().cloned().collect());
        let blocks: Vec<(String, BlockCtx)> = schema
            .map(|s| s.blocks.iter().map(|b| (b.name.clone(), b.ctx)).collect())
            .unwrap_or_default();

        // Targets (targeted decisions), and other typed fields.
        let target = t.target_field.as_ref().and_then(|n| field_of(n));
        let typed: Vec<&FieldSchema> = fields
            .iter()
            .filter(|f| {
                matches!(f.ty, Type::Scope(_) | Type::List(_)) && !is_target_item(t, &f.name)
            })
            .collect();
        if target.is_some() || !typed.is_empty() {
            widgets::Section::new("Targets")
                .icon(icon::CROSSHAIR)
                .id_salt(("decision-targets", &self.decl))
                .show(ui, |ui| {
                    if let Some(f) = &target {
                        self.field_row(ui, host, model, f, text, &key(&f.name), out);
                        let kind = d
                            .field(&f.name)
                            .map(str::to_owned)
                            .or_else(|| f.default.clone())
                            .unwrap_or_default();
                        let none = f.default.clone().unwrap_or_default();
                        if kind.trim() == none.trim() {
                            hint(ui, "No target: one entry for the country. With a target, one entry per target state or country, and `from` is the target.");
                        } else {
                            for (item, for_kind) in &t.target_items {
                                if for_kind.as_ref().is_some_and(|k| k != kind.trim()) {
                                    continue;
                                }
                                if let Some(f) = field_of(item) {
                                    self.field_row(ui, host, model, &f, text, &key(&f.name), out);
                                } else if clauses.contains(item) {
                                    sub_title(ui, &clause_title(item));
                                    let src = model.clauses.get(item).cloned().unwrap_or_default();
                                    host.condition_list(ui, &path, item, &src);
                                }
                            }
                        }
                    }
                    for f in typed {
                        self.field_row(ui, host, model, f, text, &key(&f.name), out);
                    }
                });
        }

        // Cost and time.
        widgets::Section::new("Cost and time")
            .icon(icon::COIN)
            .id_salt(("decision-cost", &self.decl))
            .show(ui, |ui| {
                if schema.is_none() {
                    checking(ui);
                }
                for name in [&t.cost_field, &t.days_field] {
                    if let Some(f) = field_of(name) {
                        self.field_row(ui, host, model, &f, text, &key(&f.name), out);
                    }
                }
                let other: Vec<&FieldSchema> = fields
                    .iter()
                    .filter(|f| {
                        !shown.contains(&f.name)
                            && ![
                                &t.cost_field,
                                &t.days_field,
                                &t.mission_field,
                                &t.good_field,
                                &t.ai_field,
                            ]
                            .contains(&&f.name)
                            && !is_target_item(t, &f.name)
                            && !matches!(f.ty, Type::Scope(_) | Type::List(_))
                    })
                    .collect();
                for f in other {
                    self.field_row(ui, host, model, f, text, &key(&f.name), out);
                }
            });

        // Mission.
        if field_of(&t.mission_field).is_some() {
            widgets::Section::new("Mission")
                .icon(icon::TIMER)
                .id_salt(("decision-mission", &self.decl))
                .show(ui, |ui| {
                    let mut is_mission = mission_days > 0;
                    let r = widgets::toggle_switch(ui, &mut is_mission, "A mission (runs on a timer)");
                    if r.changed() {
                        let v = if is_mission { "30 days" } else { "" };
                        out.ops.push(eops::set_value(model, &t.mission_field, v, Some("0 days")));
                    }
                    if mission_days > 0 {
                        if let Some(f) = field_of(&t.mission_field) {
                            self.field_row(ui, host, model, &f, text, &key(&f.name), out);
                        }
                        if let Some(f) = field_of(&t.good_field) {
                            self.field_row(ui, host, model, &f, text, &key(&f.name), out);
                        }
                        for c in clauses.iter().filter(|c| t.mission_only.contains(c)) {
                            sub_title(ui, &clause_title(c));
                            let src = model.clauses.get(c).cloned().unwrap_or_default();
                            host.condition_list(ui, &path, c, &src);
                        }
                        for (b, _) in blocks.iter().filter(|(b, _)| t.mission_only.contains(b)) {
                            sub_title(ui, &block_title(b));
                            let src = model.blocks.get(b).cloned().unwrap_or_default();
                            host.effect_list(ui, &path, b, &src);
                        }
                    } else {
                        hint(ui, "Missions start on their own when their activation holds and must be completed before the time runs out.");
                    }
                });
        }

        // Conditions.
        widgets::Section::new("Conditions")
            .icon(icon::FUNNEL)
            .id_salt(("decision-conds", &self.decl))
            .show(ui, |ui| {
                for c in clauses
                    .iter()
                    .filter(|c| !t.mission_only.contains(c) && !is_target_item(t, c))
                {
                    sub_title(ui, &clause_title(c));
                    let src = model.clauses.get(c).cloned().unwrap_or_default();
                    host.condition_list(ui, &path, c, &src);
                }
                if clauses.is_empty() {
                    checking(ui);
                }
            });

        // Effects.
        widgets::Section::new("Effects")
            .icon(icon::LIGHTNING_A)
            .id_salt(("decision-effects", &self.decl))
            .show(ui, |ui| {
                for (b, _) in blocks
                    .iter()
                    .filter(|(b, ctx)| *ctx == BlockCtx::Effect && !t.mission_only.contains(b))
                {
                    sub_title(ui, &block_title(b));
                    let src = model.blocks.get(b).cloned().unwrap_or_default();
                    host.effect_list(ui, &path, b, &src);
                }
                if blocks.is_empty() {
                    checking(ui);
                }
            });

        // Modifiers while active.
        for (b, _) in blocks.iter().filter(|(_, ctx)| *ctx == BlockCtx::Modifier) {
            widgets::Section::new("While active")
                .icon(icon::SPARKLE)
                .id_salt(("decision-mods", &self.decl, b))
                .show(ui, |ui| {
                    let src = model.blocks.get(b).cloned().unwrap_or_default();
                    host.modifier_list(ui, &path, b, &src);
                });
        }

        // AI.
        if let Some(f) = field_of(&t.ai_field) {
            widgets::Section::new("AI")
                .icon(icon::ROBOT)
                .id_salt(("decision-ai", &self.decl))
                .show(ui, |ui| {
                    self.field_row(ui, host, model, &f, text, &key(&f.name), out);
                    hint(ui, "How likely the AI is to take it (0: never).");
                });
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn category_panel(
        &mut self,
        ui: &mut Ui,
        host: &mut dyn DecisionHost,
        m: &CategoryModel,
        text: &str,
        t: &DecisionPanelTemplate,
        game_cat: Option<&GameCategory>,
        schema: Option<&ConstructSchema>,
        out: &mut Out,
    ) {
        let theme = Theme::current(ui.ctx());
        let model = &m.category;
        let path = m.path().clone();
        let extend = self.extend;
        let has_field = |f: &str| schema.is_some_and(|s| s.fields.iter().any(|x| x.name == f));
        ui.horizontal(|ui| {
            if extend {
                let (r, _) = ui.allocate_exact_size(vec2(52.0, 44.0), Sense::hover());
                ui.painter().rect(
                    r,
                    theme.radius(),
                    theme.palette.bg_input,
                    Stroke::new(1.0, theme.palette.border),
                    StrokeKind::Inside,
                );
                let sprite = game_cat.map_or("GFX_decision_category_generic", |c| c.icon.as_str());
                if let Some(tex) = host.sprite(ui.ctx(), sprite) {
                    fit_image(ui, &tex, r.shrink(3.0), 2.0, Color32::WHITE);
                }
            }
            for (field, label) in [
                (&t.icon_field, "Change category icon"),
                (&t.picture_field, "Change picture"),
            ] {
                if extend || schema.is_some_and(|s| !s.fields.iter().any(|f| &f.name == field)) {
                    continue;
                }
                let value = model
                    .field_source(field)
                    .map(str::to_owned)
                    .or_else(|| field_default(schema, field))
                    .unwrap_or_default();
                let sprite = sprite_name(host, &t.category_construct, field, &value);
                let size = if field == &t.icon_field {
                    vec2(52.0, 44.0)
                } else {
                    vec2(50.0, 44.0)
                };
                let (r, resp) = ui.allocate_exact_size(size, Sense::click());
                resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, label));
                let resp = resp.on_hover_text(format!("{}  {label} ({value})", icon::IMAGES));
                ui.painter().rect(
                    r,
                    theme.radius(),
                    theme.palette.bg_input,
                    Stroke::new(
                        1.0,
                        if resp.hovered() {
                            theme.palette.accent
                        } else {
                            theme.palette.border
                        },
                    ),
                    StrokeKind::Inside,
                );
                match host.sprite(ui.ctx(), &sprite) {
                    Some(tex) => {
                        fit_image(ui, &tex, r.shrink(3.0), 2.0, Color32::WHITE);
                    }
                    None => {
                        ui.painter().text(
                            r.center(),
                            Align2::CENTER_CENTER,
                            if field == &t.icon_field {
                                icon::STAMP
                            } else {
                                icon::IMAGE
                            },
                            FontId::proportional(18.0),
                            theme.palette.text_weak,
                        );
                    }
                }
                if resp.clicked() {
                    self.picker = Some(Picker {
                        decl: path.clone(),
                        construct: t.category_construct.clone(),
                        field: field.clone(),
                        current: value.clone(),
                        search: String::new(),
                        custom: String::new(),
                    });
                }
            }
            ui.vertical(|ui| {
                let name = match (game_cat, model.field_text(&t.name_field)) {
                    (Some(c), _) => c.name.clone(),
                    (None, TextValue::Literal(s)) if !s.is_empty() => s,
                    _ => model.name.clone(),
                };
                ui.label(
                    RichText::new(name)
                        .font(theme.heading_font(18.0))
                        .color(theme.palette.text),
                );
                ui.label(
                    RichText::new(format!("{} {}", model.keyword, model.name))
                        .font(FontId::monospace(11.5))
                        .color(theme.palette.text_weak),
                );
            });
        });
        ui.add_space(2.0);
        let key = |f: &str| format!("#category/{f}");
        if extend {
            ui.horizontal(|ui| {
                labeled_badge(ui, "GAME CATEGORY", Tone::Info);
            });
            hint(
                ui,
                "The game's own category: its name, icon, picture and conditions stay the game's. Only your decisions are written, added to it.",
            );
        }

        if has_field(&t.name_field) || (schema.is_none() && !extend) {
            widgets::Section::new("Text")
                .icon(icon::TEXT_T)
                .id_salt(("category-text", &self.decl))
                .show(ui, |ui| {
                    for f in [&t.name_field, &t.desc_field] {
                        let current = match model.field_text(f) {
                            TextValue::Literal(s) => s,
                            TextValue::Code(c) => c,
                            TextValue::Missing => String::new(),
                        };
                        let multiline = f == &t.desc_field;
                        widgets::field_row(ui, &humanize(f), |ui| {
                            if let Some(v) =
                                self.text_input(ui, &key(f), &humanize(f), &current, multiline)
                            {
                                out.ops.push(eops::set_text(model, f, &v));
                            }
                        });
                    }
                });
        }

        // Who has it: the `for` target country.
        let target_kind = schema.and_then(|s| match &s.for_kind {
            ForKind::Target(Type::Scope(scope)) => kind_of_scope(scope),
            _ => None,
        });
        if let Some(kind) = target_kind {
            widgets::Section::new("Available to")
                .icon(icon::FLAG)
                .id_salt(("category-for", &self.decl))
                .show(ui, |ui| {
                    let current = for_target(model)
                        .map(|(s, e)| text[s as usize..e as usize].to_owned())
                        .unwrap_or_default();
                    widgets::field_row(ui, "Country", |ui| {
                        if let Some(v) = self.line_input(
                            ui,
                            &key("#for"),
                            "Country",
                            &current,
                            "any, or e.g. BEL",
                            120.0,
                        ) {
                            out.ops.push(set_for_target(model, &v));
                        }
                        if widgets::icon_button(
                            ui,
                            icon::MAP_TRIFOLD,
                            "Pick the country on the map",
                        )
                        .clicked()
                        {
                            out.picks.push(for_request(model, text, kind));
                        }
                    });
                    hint(
                        ui,
                        "Leave it empty for every country (use the conditions to limit it).",
                    );
                });
        }

        let settings = schema.is_none_or(|s| {
            s.fields.iter().any(|f| {
                ![
                    &t.name_field,
                    &t.desc_field,
                    &t.icon_field,
                    &t.picture_field,
                ]
                .contains(&&f.name)
            })
        });
        if settings {
            widgets::Section::new("Settings")
                .icon(icon::SLIDERS_HORIZONTAL)
                .id_salt(("category-settings", &self.decl))
                .show(ui, |ui| match schema {
                    Some(s) => {
                        let skip = [
                            &t.name_field,
                            &t.desc_field,
                            &t.icon_field,
                            &t.picture_field,
                        ];
                        for f in s.fields.iter().filter(|f| !skip.contains(&&f.name)) {
                            self.field_row(ui, host, model, f, text, &key(&f.name), out);
                        }
                    }
                    None => checking(ui),
                });
        }

        let clauses: Vec<String> = schema
            .map(|s| s.clauses.iter().map(|c| c.name.clone()).collect())
            .unwrap_or_else(|| model.clauses.keys().cloned().collect());
        if !clauses.is_empty() {
            widgets::Section::new("Conditions")
                .icon(icon::FUNNEL)
                .id_salt(("category-conds", &self.decl))
                .show(ui, |ui| {
                    for c in &clauses {
                        sub_title(ui, &clause_title(c));
                        let src = model.clauses.get(c).cloned().unwrap_or_default();
                        host.condition_list(ui, &path, c, &src);
                    }
                });
        }

        widgets::Section::new("Decisions")
            .icon(icon::LIST_BULLETS)
            .id_salt(("category-decisions", &self.decl))
            .show(ui, |ui| {
                let n = m.decisions.len();
                for (i, d) in m.decisions.iter().enumerate() {
                    let title = d.title(&t.name_field);
                    let selected = self.selected == Selected::Decision(d.path().clone());
                    let row = vec2(ui.available_width(), 26.0);
                    ui.allocate_ui_with_layout(
                        row,
                        egui::Layout::right_to_left(Align::Center),
                        |ui| {
                            let mut act = |ui: &mut Ui,
                                           glyph: &str,
                                           label: String,
                                           enabled: bool,
                                           k: usize| {
                                let b = ui
                                    .add_enabled_ui(enabled, |ui| {
                                        widgets::icon_button(ui, glyph, &label)
                                    })
                                    .inner;
                                if b.clicked() {
                                    let op = match k {
                                        0 => ops::move_decision(m, text, i, i - 1),
                                        1 => ops::move_decision(m, text, i, i + 1),
                                        _ => ops::remove_decision(m, i),
                                    };
                                    out.ops.extend(op);
                                }
                            };
                            act(ui, icon::TRASH, format!("Remove “{title}”"), true, 2);
                            act(
                                ui,
                                icon::ARROW_DOWN,
                                format!("Move “{title}” down"),
                                i + 1 < n && m.can_move(i, i + 1),
                                1,
                            );
                            act(
                                ui,
                                icon::ARROW_UP,
                                format!("Move “{title}” up"),
                                i > 0 && m.can_move(i, i - 1),
                                0,
                            );
                            let w = ui.available_width();
                            let r = list_row(ui, selected, &format!("{}", i + 1), &title, w);
                            if r.clicked() {
                                self.select(Selected::Decision(d.path().clone()), out);
                            }
                        },
                    );
                }
                if n == 0 {
                    hint(ui, "No decisions yet.");
                }
                if widgets::secondary_button(ui, Some(icon::PLUS), "New decision").clicked() {
                    self.add_decision(m, t, out);
                }
            });
    }

    /// One schema field as a control.
    #[allow(clippy::too_many_arguments)]
    fn field_row(
        &mut self,
        ui: &mut Ui,
        host: &mut dyn DecisionHost,
        model: &EventModel,
        f: &FieldSchema,
        text: &str,
        key: &str,
        out: &mut Out,
    ) {
        let default = f.default.clone();
        let current = model.field_source(&f.name).map(str::to_owned);
        let value = current.or_else(|| default.clone()).unwrap_or_default();
        let label = humanize(&f.name);
        // A literal list of places: named chips.
        if let Some(kind) =
            map_pick::kind_for_type(&f.ty).filter(|k| places::item_kind(*k).is_some())
        {
            let entries = match model.field_spans.get(&f.name) {
                Some(&(s, e)) => places::list_entries(text, s as usize..e as usize, kind),
                None => {
                    let d = default.clone().unwrap_or_else(|| "[]".into());
                    places::list_entries(&d, 0..d.len(), kind)
                }
            };
            if let Some(entries) = entries {
                let items: Vec<PickedItem> = entries.into_iter().map(|e| e.item).collect();
                self.place_row(ui, host, model, f, text, kind, &items, out);
                return;
            }
        }
        if f.ty == Type::Bool {
            // A switch with its label after it (reads as a sentence).
            let mut on = value.trim() == "true";
            ui.add_space(2.0);
            if widgets::toggle_switch(ui, &mut on, &label).changed() {
                let v = if on { "true" } else { "false" };
                out.ops
                    .push(eops::set_value(model, &f.name, v, default.as_deref()));
            }
            return;
        }
        let enum_values: Vec<String> = match &f.ty {
            Type::Enum(name) => self.enums.get(name).cloned().unwrap_or_default(),
            _ => Vec::new(),
        };
        widgets::field_row(ui, &label, |ui| {
            let op = match &f.ty {
                Type::Enum(_) if !enum_values.is_empty() => {
                    let mut chosen = value.trim().to_owned();
                    let r = egui::ComboBox::from_id_salt(self.id().with(("enum", key)))
                        .selected_text(humanize(&chosen))
                        .width(ui.available_width().min(200.0))
                        .show_ui(ui, |ui| {
                            for v in &enum_values {
                                ui.selectable_value(&mut chosen, v.clone(), humanize(v));
                            }
                        });
                    name_widget(ui, &r.response, &label);
                    (chosen != value.trim())
                        .then(|| eops::set_value(model, &f.name, &chosen, default.as_deref()))
                }
                Type::Int(UnitKind::Days) => parse_days(&value).and_then(|days| {
                    self.int_input(ui, key, days, "days", &label).map(|v| {
                        eops::set_value(model, &f.name, &format!("{v} days"), default.as_deref())
                    })
                }),
                Type::Int(_) => value.trim().parse::<i64>().ok().and_then(|n| {
                    self.int_input(ui, key, n, "", &label).map(|v| {
                        eops::set_value(model, &f.name, &v.to_string(), default.as_deref())
                    })
                }),
                Type::String => {
                    let current = match model.field_text(&f.name) {
                        TextValue::Literal(s) => s,
                        _ => value.trim_matches('"').to_owned(),
                    };
                    self.text_input(ui, key, &label, &current, false)
                        .map(|v| eops::set_text(model, &f.name, &v))
                }
                ty if let Some(kind) = map_pick::kind_for_type(ty) => {
                    let r = self
                        .line_input(ui, key, &label, &value, "", ui.available_width() - 34.0)
                        .map(|v| eops::set_value(model, &f.name, &v, default.as_deref()));
                    let tip = format!("Pick {} on the map", label.to_lowercase());
                    if widgets::icon_button(ui, icon::MAP_TRIFOLD, &tip).clicked() {
                        out.picks
                            .push(map_pick::field_request(model, text, &f.name, kind));
                    }
                    r
                }
                _ => self
                    .line_input(ui, key, &label, &value, "", ui.available_width())
                    .map(|v| eops::set_value(model, &f.name, &v, default.as_deref())),
            };
            out.ops.extend(op);
        });
    }

    /// A list of places as chips (`Flanders ×  Wallonia ×  + Add`) and the
    /// 🗺 button: × takes the item out of the source; "+ Add" and 🗺 open
    /// the map picker with the items preselected.
    #[allow(clippy::too_many_arguments)]
    fn place_row(
        &mut self,
        ui: &mut Ui,
        host: &mut dyn DecisionHost,
        model: &EventModel,
        f: &FieldSchema,
        text: &str,
        kind: PickKind,
        items: &[PickedItem],
        out: &mut Out,
    ) {
        let label = humanize(&f.name);
        let lower = label.to_lowercase();
        let lookup = PlaceLookup::from_ctx(ui.ctx(), host.game_data().as_ref());
        let flags = self.flag_textures(ui.ctx(), host, items);
        widgets::field_row(ui, &label, |ui| {
            // Chips over the width left, the 🗺 button in its own column
            // at the top right (as on the single-value rows).
            let (action, map) = ui
                .with_layout(egui::Layout::left_to_right(Align::Min), |ui| {
                    let w = (ui.available_width() - 34.0).max(60.0);
                    let action = ui
                        .allocate_ui_with_layout(
                            vec2(w, 0.0),
                            egui::Layout::left_to_right(Align::Min),
                            |ui| {
                                ui.set_min_width(w);
                                places::place_chips(
                                    ui,
                                    items,
                                    &lookup,
                                    &|tag| flags.get(tag).cloned(),
                                    &format!("Add {lower}"),
                                )
                            },
                        )
                        .inner;
                    let tip = format!("Pick {lower} on the map");
                    let map = widgets::icon_button(ui, icon::MAP_TRIFOLD, &tip).clicked();
                    (action, map)
                })
                .inner;
            match action {
                Some(ChipAction::Remove(i)) => {
                    out.ops
                        .extend(ops::remove_list_item(model, text, &f.name, kind, i));
                }
                Some(ChipAction::Add) => {
                    out.picks
                        .push(map_pick::field_request(model, text, &f.name, kind));
                }
                None if map => {
                    out.picks
                        .push(map_pick::field_request(model, text, &f.name, kind));
                }
                None => {}
            }
        });
    }

    /// Flag textures of the countries among `items` (sprite names looked
    /// up once per tag: the pack reads the game's files for them).
    fn flag_textures(
        &mut self,
        ctx: &egui::Context,
        host: &mut dyn DecisionHost,
        items: &[PickedItem],
    ) -> HashMap<String, TextureHandle> {
        let mut install = None;
        let mut out = HashMap::new();
        for item in items {
            let PickedItem::Country(tag) = item else {
                continue;
            };
            let sprite = match self.flags.get(tag) {
                Some(s) => s.clone(),
                None => {
                    let install = install.get_or_insert_with(|| host.install());
                    let s = host
                        .pack()
                        .and_then(|p| p.visuals())
                        .and_then(|v| v.country_flag(tag, install.as_deref()));
                    self.flags.insert(tag.clone(), s.clone());
                    s
                }
            };
            if let Some(tex) = sprite.and_then(|s| host.sprite(ctx, &s)) {
                out.insert(tag.clone(), tex);
            }
        }
        out
    }

    /// A text input committed when it loses focus (Enter, or clicking
    /// elsewhere); `multiline` keeps Enter for new lines (Ctrl+Enter
    /// commits).
    fn text_input(
        &mut self,
        ui: &mut Ui,
        key: &str,
        label: &str,
        current: &str,
        multiline: bool,
    ) -> Option<String> {
        let id = self.id().with(("input", key));
        let buf = self
            .buffers
            .entry(key.to_owned())
            .or_insert_with(|| current.to_owned());
        let te = if multiline {
            egui::TextEdit::multiline(buf).desired_rows(3)
        } else {
            egui::TextEdit::singleline(buf)
        };
        let r = ui.add(
            te.id(id)
                .desired_width(ui.available_width())
                .margin(egui::Margin::symmetric(8, 4)),
        );
        name_widget(ui, &r, label);
        let ctrl_enter = multiline
            && r.has_focus()
            && ui.input(|i| i.modifiers.command && i.key_pressed(Key::Enter));
        if r.lost_focus() || ctrl_enter {
            let mut v = self.buffers.remove(key).unwrap_or_default();
            if ctrl_enter && v.ends_with('\n') {
                v.pop();
            }
            if ctrl_enter {
                ui.memory_mut(|mem| mem.surrender_focus(id));
            }
            return (v != current).then_some(v);
        }
        if !r.has_focus() {
            self.buffers.insert(key.to_owned(), current.to_owned());
        }
        None
    }

    fn line_input(
        &mut self,
        ui: &mut Ui,
        key: &str,
        label: &str,
        current: &str,
        hint: &str,
        width: f32,
    ) -> Option<String> {
        let id = self.id().with(("line", key));
        let buf = self
            .buffers
            .entry(key.to_owned())
            .or_insert_with(|| current.to_owned());
        let r = ui.add(
            egui::TextEdit::singleline(buf)
                .id(id)
                .hint_text(hint)
                .desired_width(width.max(60.0))
                .margin(egui::Margin::symmetric(8, 4)),
        );
        name_widget(ui, &r, label);
        if r.lost_focus() {
            let v = self.buffers.remove(key).unwrap_or_default();
            return (v.trim() != current.trim()).then_some(v);
        }
        if !r.has_focus() {
            self.buffers.insert(key.to_owned(), current.to_owned());
        }
        None
    }

    fn int_input(
        &mut self,
        ui: &mut Ui,
        key: &str,
        current: i64,
        unit: &str,
        label: &str,
    ) -> Option<i64> {
        let buf = self
            .buffers
            .entry(format!("#int/{key}"))
            .or_insert_with(|| current.to_string());
        let mut v: i64 = buf.parse().unwrap_or(current);
        let r = widgets::number_input_with(
            ui,
            egui::DragValue::new(&mut v).range(0..=100_000).speed(1.0),
            unit,
        );
        r.widget_info(|| WidgetInfo::labeled(Role::SpinButton, true, label));
        *buf = v.to_string();
        let done = r.drag_stopped() || (r.changed() && !r.dragged());
        if done || (!r.dragged() && !r.has_focus() && !r.changed()) {
            self.buffers.remove(&format!("#int/{key}"));
        }
        (done && v != current).then_some(v)
    }

    // ---------------------------------------------------------------- picker

    fn picker_modal(&mut self, ui: &mut Ui, host: &mut dyn DecisionHost, out: &mut Out) {
        let Some(p) = self.picker.clone() else {
            return;
        };
        let cat_key = (p.construct.clone(), p.field.clone());
        if !self.catalogs.contains_key(&cat_key) {
            let install = host.install();
            let mut list = host
                .pack()
                .and_then(|pk| pk.visuals())
                .map(|v| v.sprite_catalog(&p.construct, &p.field, install.as_deref()))
                .unwrap_or_default();
            // The generic ones (the most used) first.
            list.sort_by_key(|n| (!n.starts_with("generic"), n.to_lowercase()));
            self.catalogs.insert(cat_key.clone(), list);
        }
        let catalog = self.catalogs.get(&cat_key).cloned().unwrap_or_default();
        let theme = Theme::current(ui.ctx());
        let picture = p.field != "icon";
        let mut picked = None;
        let mut close = false;
        let ctx = ui.ctx().clone();
        let modal = egui::Modal::new(self.id().with("sprite-picker")).show(&ctx, |ui| {
            let picker = self.picker.as_mut().expect("open");
            ui.set_width(640.0);
            ui.horizontal(|ui| {
                let what = if picture { "picture" } else { "icon" };
                ui.label(
                    RichText::new(
                        format!("{}  Choose an {what}", icon::IMAGES)
                            .replace("an picture", "a picture"),
                    )
                    .font(theme.heading_font(18.0)),
                );
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    if widgets::icon_button(ui, icon::X, "Close").clicked() {
                        close = true;
                    }
                });
            });
            ui.add_space(6.0);
            let search = widgets::search_input(
                ui,
                &mut picker.search,
                &format!("Search {} sprites", catalog.len()),
            );
            if !search.has_focus()
                && picker.search.is_empty()
                && ui.memory(|m| m.focused().is_none())
            {
                search.request_focus();
            }
            ui.add_space(8.0);
            let needle = picker.search.to_lowercase();
            let shown: Vec<&String> = catalog
                .iter()
                .filter(|n| needle.is_empty() || n.to_lowercase().contains(&needle))
                .collect();
            if catalog.is_empty() {
                hint(
                    ui,
                    "Nothing found: the game's install was not found. Type a name below.",
                );
            } else if shown.is_empty() {
                hint(ui, "Nothing matches the search.");
            }
            let cell = if picture {
                vec2(150.0, 138.0)
            } else {
                vec2(122.0, 92.0)
            };
            let cols = ((ui.available_width() + 6.0) / (cell.x + 6.0))
                .floor()
                .max(1.0) as usize;
            let rows = shown.len().div_ceil(cols);
            let visuals = host.pack().and_then(|pk| pk.visuals());
            let names: Vec<(String, String)> = shown
                .iter()
                .map(|n| {
                    let s = visuals.map_or_else(
                        || (*n).clone(),
                        |v| v.sprite_name(&p.construct, &p.field, n),
                    );
                    ((*n).clone(), s)
                })
                .collect();
            egui::ScrollArea::vertical()
                .id_salt("sprite-picker-grid")
                .max_height(420.0)
                .auto_shrink([false, true])
                .show_rows(ui, cell.y + 6.0, rows, |ui, range| {
                    for row in range {
                        ui.horizontal(|ui| {
                            for (name, sprite) in names.iter().skip(row * cols).take(cols) {
                                let (rect, resp) = ui.allocate_exact_size(cell, Sense::click());
                                resp.widget_info(|| {
                                    WidgetInfo::labeled(Role::Button, true, name.as_str())
                                });
                                let resp = resp.on_hover_text(name.as_str());
                                let h = ui.ctx().animate_bool_responsive(resp.id, resp.hovered());
                                let fill = theme
                                    .palette
                                    .bg_surface
                                    .lerp_to_gamma(theme.palette.bg_raised, h);
                                ui.painter().rect_filled(rect, theme.radius(), fill);
                                if *name == picker.current {
                                    ui.painter().rect_stroke(
                                        rect,
                                        theme.radius(),
                                        Stroke::new(2.0, theme.palette.accent),
                                        StrokeKind::Inside,
                                    );
                                }
                                let img = Rect::from_min_max(
                                    rect.min + vec2(6.0, 6.0),
                                    pos2(rect.right() - 6.0, rect.bottom() - 22.0),
                                );
                                match host.sprite(ui.ctx(), sprite) {
                                    Some(tex) => {
                                        fit_image(ui, &tex, img, 2.0, Color32::WHITE);
                                    }
                                    None => {
                                        ui.painter().text(
                                            img.center(),
                                            Align2::CENTER_CENTER,
                                            icon::IMAGE,
                                            FontId::proportional(22.0),
                                            theme.palette.text_faint,
                                        );
                                    }
                                }
                                let label = Rect::from_min_max(
                                    pos2(rect.left() + 6.0, rect.bottom() - 19.0),
                                    rect.max - vec2(6.0, 2.0),
                                );
                                ui.painter_at(label).text(
                                    label.left_center(),
                                    Align2::LEFT_CENTER,
                                    name.as_str(),
                                    FontId::proportional(11.0),
                                    theme.palette.text_weak,
                                );
                                if resp.clicked() {
                                    picked = Some(name.clone());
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
                        .hint_text("a sprite name, or GFX_…")
                        .desired_width(360.0),
                );
                name_widget(ui, &r, "Sprite name");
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
            if name != p.current {
                out.ops.push(EditOp::SetField {
                    decl: p.decl.clone(),
                    field: p.field.clone(),
                    value: Some(name),
                });
            }
            close = true;
        }
        if close || modal.should_close() {
            self.picker = None;
        }
    }
}

/// The side panel for one of the game's own decisions: read-only.
fn game_panel(ui: &mut Ui, host: &mut dyn DecisionHost, g: &GameDecision) {
    let theme = Theme::current(ui.ctx());
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(Vec2::splat(44.0), Sense::hover());
        ui.painter().rect(
            r,
            theme.radius(),
            theme.palette.bg_input,
            Stroke::new(1.0, theme.palette.border),
            StrokeKind::Inside,
        );
        if let Some(tex) = host.sprite(ui.ctx(), &g.icon) {
            fit_image(ui, &tex, r.shrink(5.0), 2.0, Color32::WHITE);
        }
        ui.vertical(|ui| {
            ui.label(
                RichText::new(&g.name)
                    .font(theme.heading_font(18.0))
                    .color(theme.palette.text),
            );
            ui.label(
                RichText::new(&g.id)
                    .font(FontId::monospace(11.5))
                    .color(theme.palette.text_weak),
            );
        });
    });
    ui.horizontal(|ui| {
        labeled_badge(ui, "VANILLA", Tone::Info);
        labeled_badge(ui, "READ-ONLY", Tone::Neutral);
    });
    ui.add_space(4.0);
    widgets::Section::new("From the game")
        .icon(icon::LOCK_SIMPLE)
        .show(ui, |ui| {
            widgets::field_row(ui, "Cost", |ui| ui.label(g.cost.to_string()));
            if g.days > 0 {
                widgets::field_row(ui, "Days", |ui| ui.label(format!("{} days", g.days)));
            }
            if g.mission_days > 0 {
                widgets::field_row(ui, "Mission days", |ui| {
                    ui.label(format!("{} days", g.mission_days))
                });
            }
            widgets::field_row(ui, "File", |ui| {
                ui.label(RichText::new(&g.file).font(FontId::monospace(11.5)))
            });
            hint(
                ui,
                "The game defines this decision: it cannot be edited or moved here. Your own decisions are listed after the game's.",
            );
        });
}

/// A field or clause shown with the target settings.
fn is_target_item(t: &DecisionPanelTemplate, name: &str) -> bool {
    t.target_field.as_deref() == Some(name) || t.target_items.iter().any(|(n, _)| n == name)
}

/// The sprite to look up for `value` of `construct.field` (the pack's
/// naming; the value itself without visuals).
fn sprite_name(host: &dyn DecisionHost, construct: &str, field: &str, value: &str) -> String {
    host.pack().and_then(|p| p.visuals()).map_or_else(
        || value.to_owned(),
        |v| v.sprite_name(construct, field, value),
    )
}

fn field_default(schema: Option<&ConstructSchema>, field: &str) -> Option<String> {
    schema?
        .fields
        .iter()
        .find(|f| f.name == field)?
        .default
        .clone()
}

/// The target of a `for X` clause: its byte range.
fn for_target(m: &EventModel) -> Option<(u32, u32)> {
    let (text, _, end) = m.for_clause.as_ref()?;
    let rest = text.trim().strip_prefix("for")?.trim();
    (!rest.is_empty()).then(|| (end - rest.len() as u32, *end))
}

/// Writes the `for` target (`for BEL`); empty removes the clause.
fn set_for_target(m: &EventModel, target: &str) -> EditOp {
    let target = target.trim();
    let (start, end) = match &m.for_clause {
        Some((_, _, end)) => (m.name_end, *end),
        None => (m.name_end, m.name_end),
    };
    EditOp::ReplaceText {
        file: m.path.file.clone(),
        start,
        end,
        text: if target.is_empty() {
            String::new()
        } else {
            format!(" for {target}")
        },
    }
}

/// The map picker request for the `for` target country.
fn for_request(m: &EventModel, text: &str, kind: PickKind) -> PickRequest {
    let file = m.path.file.clone();
    let doc = text.to_owned();
    match for_target(m) {
        Some((s, e)) => PickRequest {
            kind,
            current: parse_current(&text[s as usize..e as usize], kind),
            constraint: None,
            on_pick: Box::new(move |p| vec![replace_value(&file, &doc, s as usize..e as usize, p)]),
        },
        None => {
            let at = m.name_end;
            PickRequest {
                kind,
                current: None,
                constraint: None,
                on_pick: Box::new(move |p| {
                    vec![EditOp::ReplaceText {
                        file,
                        start: at,
                        end: at,
                        text: format!(" for {}", p.to_march(ends_line(&doc, at as usize))),
                    }]
                }),
            }
        }
    }
}

/// A selectable list row: a muted number, then the text, left aligned.
fn list_row(ui: &mut Ui, selected: bool, number: &str, text: &str, width: f32) -> Response {
    let theme = Theme::current(ui.ctx());
    let p = &theme.palette;
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 26.0), Sense::click());
    resp.widget_info(|| WidgetInfo::selected(Role::ListItem, true, selected, text));
    let hover = ui.ctx().animate_bool_responsive(resp.id, resp.hovered());
    let fill = if selected {
        p.accent_soft
    } else {
        alpha(p.bg_raised, (255.0 * hover) as u8)
    };
    ui.painter().rect_filled(rect, theme.radius_small(), fill);
    if selected {
        let bar = Rect::from_min_size(rect.min, vec2(3.0, rect.height()));
        ui.painter()
            .rect_filled(bar, theme.radius_small(), p.accent);
    }
    let painter = ui.painter_at(rect);
    painter.text(
        rect.left_center() + vec2(10.0, 0.0),
        Align2::LEFT_CENTER,
        number,
        FontId::monospace(11.5),
        p.text_faint,
    );
    painter.text(
        rect.left_center() + vec2(30.0, 0.0),
        Align2::LEFT_CENTER,
        text,
        theme.body_font(13.5),
        if selected { p.text } else { p.text_weak },
    );
    resp
}

/// A badge that screen readers (and tests) can read.
fn labeled_badge(ui: &mut Ui, text: &str, tone: Tone) -> Response {
    let r = widgets::badge(ui, text, tone);
    r.widget_info(|| WidgetInfo::labeled(Role::Label, true, text));
    r
}

/// Gives a text input its accessible name (its label is drawn by the row).
fn name_widget(ui: &Ui, r: &Response, label: &str) {
    ui.ctx()
        .accesskit_node_builder(r.id, |node| node.set_label(label.to_owned()));
}

fn sub_title(ui: &mut Ui, text: &str) {
    let theme = Theme::current(ui.ctx());
    ui.add_space(2.0);
    ui.label(RichText::new(text).strong().color(theme.palette.text));
}

fn hint(ui: &mut Ui, text: &str) {
    let theme = Theme::current(ui.ctx());
    ui.label(
        RichText::new(text)
            .color(theme.palette.text_faint)
            .size(12.0),
    );
}

fn checking(ui: &mut Ui) {
    ui.horizontal(|ui| {
        ui.add(egui::Spinner::new().size(12.0));
        hint(ui, "Checking…");
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels() {
        assert_eq!(humanize("fireOnlyOnce"), "Fire only once");
        assert_eq!(humanize("aiWeight"), "AI weight");
        assert_eq!(clause_title("visible"), "Visible when");
        assert_eq!(clause_title("cancelIf"), "Cancel if");
        assert_eq!(block_title("complete"), "On complete");
        assert_eq!(block_title("onCancel"), "On cancel");
    }

    #[test]
    fn for_target_is_replaced_inserted_or_removed() {
        let path = DeclPath {
            file: "src/d.march".into(),
            segments: vec![("decisionCategory".into(), "C".into())],
        };
        let apply = |text: &str, op: &EditOp| {
            let EditOp::ReplaceText {
                start,
                end,
                text: t,
                ..
            } = op
            else {
                panic!()
            };
            format!("{}{t}{}", &text[..*start as usize], &text[*end as usize..])
        };
        let text = "decisionCategory C for BEL {\n}\n";
        let m = EventModel::read(text, &path, "decision").unwrap();
        assert_eq!(
            for_target(&m).map(|(s, e)| &text[s as usize..e as usize]),
            Some("BEL")
        );
        assert_eq!(
            apply(text, &set_for_target(&m, "HOL")),
            "decisionCategory C for HOL {\n}\n"
        );
        assert_eq!(
            apply(text, &set_for_target(&m, "")),
            "decisionCategory C {\n}\n"
        );
        let text = "decisionCategory C {\n}\n";
        let m = EventModel::read(text, &path, "decision").unwrap();
        assert_eq!(for_target(&m), None);
        assert_eq!(
            apply(text, &set_for_target(&m, "FRA")),
            "decisionCategory C for FRA {\n}\n"
        );
    }
}
