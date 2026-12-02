//! Visual condition and effect lists.

use super::style::Palette;
use super::widgets::{self, card, chip, code_editor, commit_text, icon_button};
use crate::BODY;
use crate::actions;
use crate::actions::PickAsk;
use crate::env::InspectorEnv;
use crate::model::catalog::{Catalog, Template};
use crate::model::conds::{
    CallArg, CmpOp, Cond, Logic, RefsModel, parse_cond_list, print_cond_list,
};
use crate::model::lexicon::{self, Lexicon, call_label, humanize, link_label, link_target};
use crate::model::pick;
use crate::model::rows::{Body, Item, Mode, PropOp, Row, parse_block, parses, print_block};
use crate::model::values::{
    ValueKind, display_text, enum_values, kind_of_param, kind_of_property, number_of, number_text,
    source_text,
};
use egui::{Id, RichText, Ui};
use march_edit::DeclPath;
use march_gamepack::data::{CallDef, PackData, ParamDef, Sugar};
use march_ir::construct::{BlockCtx, BodyCtx, ClauseKind, ForKind};
use march_ir::types::Type;
use march_studio_ui::PickKind;
use march_studio_ui::icons as icon;
use march_studio_ui::map_highlight::{FilterPreview, Highlight};
use march_studio_ui::pick::{PickNames, with_names};
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

/// What a list needs while drawing (no mutable access to the host).
pub struct ListEnv<'a> {
    pub data: &'a PackData,
    pub lex: Arc<Lexicon>,
    pub refs: HashMap<String, Vec<String>>,
    pub read_only: bool,
    /// Names of states, provinces and countries (chips next to values).
    pub names: Arc<PickNames>,
    /// A 🗺️ button was pressed this frame: the value it belongs to now
    /// holds [`pick::SENTINEL`]; the caller asks the picker instead of
    /// applying the change ([`actions::request_pick`]).
    ask: RefCell<Option<PickAsk>>,
    /// `where` filter previews of the loops in this list, by their header
    /// without spaces (`for(sinstateswhere(s.owner==BEL))`).
    pub filters: Vec<(String, FilterPreview)>,
    /// A loop row was hovered (`false`) or "Show on map" pressed (`true`).
    highlight: RefCell<Option<(Highlight, bool)>>,
}

/// `for (s in states where (…)) {` without spaces, up to the `{`.
fn loop_header(text: &str) -> String {
    let head = text.split('{').next().unwrap_or_default();
    head.chars().filter(|c| !c.is_whitespace()).collect()
}

impl<'a> ListEnv<'a> {
    /// The pick asked for this frame, if any.
    pub fn take_ask(&self) -> Option<PickAsk> {
        self.ask.borrow_mut().take()
    }

    fn ask(&self, ask: PickAsk) {
        *self.ask.borrow_mut() = Some(ask);
    }

    /// The previews of the loops in `decl` (`text`: its file).
    pub fn set_filters(&mut self, text: &str, previews: Vec<FilterPreview>) {
        self.filters = previews
            .into_iter()
            .map(|p| {
                let head = text.get(p.span.start as usize..).unwrap_or_default();
                (loop_header(head), p)
            })
            .collect();
    }

    /// The preview of a loop row with statement text `row`.
    fn filter_of(&self, row: &str) -> Option<&FilterPreview> {
        if !row.trim_start().starts_with("for") {
            return None;
        }
        let h = loop_header(row);
        self.filters.iter().find(|(k, _)| *k == h).map(|(_, p)| p)
    }

    /// The highlight asked for this frame (`true`: show on the map).
    pub fn take_highlight(&self) -> Option<(Highlight, bool)> {
        self.highlight.borrow_mut().take()
    }

    fn set_highlight(&self, h: Highlight, show: bool) {
        let mut cur = self.highlight.borrow_mut();
        // "Show on map" wins over a hover in the same frame.
        if !cur.as_ref().is_some_and(|(_, s)| *s) {
            *cur = Some((h, show));
        }
    }

    pub fn new(ui: &Ui, env: &'a dyn InspectorEnv, read_only: bool) -> ListEnv<'a> {
        let data = env.data();
        let key = Id::unique((
            "march-lexicon",
            data as *const PackData as usize,
            data.effects.len(),
        ));
        let lex = ui.data_mut(|d| {
            d.get_temp_mut_or_insert_with(key, || Arc::new(Lexicon::new(data)))
                .clone()
        });
        let mut kinds: Vec<String> = env
            .schemas()
            .values()
            .filter_map(|s| s.defines.clone())
            .collect();
        for c in data.effects.iter().chain(&data.triggers) {
            for p in &c.params {
                if let march_gamepack::data::ParamType::Ref(k) = &p.ty
                    && !kinds.contains(k)
                {
                    kinds.push(k.clone());
                }
            }
        }
        let refs = kinds
            .into_iter()
            .map(|k| {
                let v = env.refs_of_kind(&k);
                (k, v)
            })
            .collect();
        ListEnv {
            data,
            lex,
            refs,
            read_only,
            names: env.pick_names(),
            ask: RefCell::new(None),
            filters: Vec::new(),
            highlight: RefCell::new(None),
        }
    }

    fn catalog(&self, ui: &Ui, scope: Option<&str>, mode: Mode) -> Arc<Catalog> {
        let key = Id::unique((
            "march-catalog",
            self.data as *const PackData as usize,
            self.data.effects.len(),
            scope.map(str::to_owned),
            mode == Mode::Effect,
        ));
        ui.data_mut(|d| {
            d.get_temp_mut_or_insert_with(key, || Arc::new(Catalog::build(self.data, scope, mode)))
                .clone()
        })
    }
}

/// The scope type inside `block` of `decl` (`None`: unknown).
pub fn scope_of(env: &dyn InspectorEnv, decl: &DeclPath, block: &str) -> Option<String> {
    let schemas = env.schemas();
    let mut path = decl.clone();
    let mut block = Some(block.to_owned());
    while !path.segments.is_empty() {
        let Ok((_, view)) = actions::load(env, &path) else {
            return None;
        };
        let schema = schemas.get(&view.keyword)?;
        if let Some(b) = block.take()
            && let Some(bs) = schema.blocks.iter().find(|x| x.name == b)
            && let Some(s) = &bs.scope
        {
            return Some(s.clone());
        }
        match &schema.for_kind {
            ForKind::Target(Type::Scope(s)) => return Some(s.clone()),
            ForKind::AnyScope => {
                if let Some(first) = view.for_path.first() {
                    if env.data().scopes.iter().any(|s| &s.name == first) {
                        return Some(first.clone());
                    }
                    return link_target(env.data(), None, first);
                }
                return None;
            }
            _ => {}
        }
        path.segments.pop();
    }
    None
}

fn mode_of(env: &dyn InspectorEnv, decl: &DeclPath, block: &str) -> Mode {
    let Ok((_, view)) = actions::load(env, decl) else {
        return Mode::Effect;
    };
    let schemas = env.schemas();
    let Some(s) = schemas.get(&view.keyword) else {
        return Mode::Effect;
    };
    if crate::is_body(block) {
        return match s.body {
            BodyCtx::Trigger => Mode::Trigger,
            _ => Mode::Effect,
        };
    }
    match s.blocks.iter().find(|b| b.name == block).map(|b| b.ctx) {
        Some(BlockCtx::Trigger) => Mode::Trigger,
        Some(BlockCtx::Modifier) => Mode::Modifier,
        _ => Mode::Effect,
    }
}

/// An effect or trigger block (or the body) of a declaration as rows.
pub fn block_list(
    ui: &mut Ui,
    env: &mut dyn InspectorEnv,
    decl: &DeclPath,
    block: &str,
    mode: Option<Mode>,
) {
    let (doc, view) = match actions::load(env, decl) {
        Ok(v) => v,
        Err(e) => {
            widgets::banner(
                ui,
                icon::WARNING,
                &format!("{e:?}"),
                Palette::of(ui.visuals()).warn,
            );
            return;
        }
    };
    // What the `where` filters of compile-time loops here select.
    let previews = match (doc.orig_node(decl), env.text(&decl.file)) {
        (Some(node), Some(file_text)) => {
            let span = node.span();
            let p = env.filter_previews(&decl.file, span.start..span.end);
            (!p.is_empty()).then_some((file_text, p))
        }
        _ => None,
    };
    let mode = mode.unwrap_or_else(|| mode_of(env, decl, block));
    let text = if crate::is_body(block) {
        view.body.clone()
    } else {
        view.block(block).unwrap_or_default().to_owned()
    };
    let scope = scope_of(env, decl, block);
    let read_only = actions::refusal(env, decl).is_some();
    // Per place in the UI: the same list can show twice (an event's view
    // and the Inspector side by side).
    let id = ui.make_persistent_id(("march-list", decl, block));
    let (new, ask, highlight) = {
        let mut le = ListEnv::new(ui, env, read_only);
        if let Some((file_text, p)) = previews {
            le.set_filters(&file_text, p);
        }
        let new = statements_ui(ui, &le, id, &text, mode, scope.as_deref());
        (new, le.take_ask(), le.take_highlight())
    };
    if let Some((h, show)) = highlight {
        env.highlight(h, show);
    }
    match (new, ask) {
        (Some(new), Some(ask)) => {
            actions::request_pick(env, decl, ask, |e| {
                actions::set_statements(e, decl, block, &new)
            });
        }
        (Some(new), None) => {
            actions::set_statements(env, decl, block, &new);
        }
        _ => {}
    }
}

/// A clause (condition list or reference chips) or a trigger block.
pub fn condition_list(ui: &mut Ui, env: &mut dyn InspectorEnv, decl: &DeclPath, name: &str) {
    let Ok((_, view)) = actions::load(env, decl) else {
        return;
    };
    let schemas = env.schemas();
    let schema = schemas.get(&view.keyword);
    let kind = schema.and_then(|s| {
        s.clauses
            .iter()
            .find(|c| c.name == name)
            .map(|c| c.kind.clone())
    });
    let Some(kind) = kind else {
        return block_list(ui, env, decl, name, Some(Mode::Trigger));
    };
    let text = view.clause(name).unwrap_or_default().to_owned();
    let scope = scope_of(env, decl, BODY);
    let read_only = actions::refusal(env, decl).is_some();
    let id = ui.make_persistent_id(("march-clause", decl, name));
    let (new, ask) = {
        let le = ListEnv::new(ui, env, read_only);
        let new = match &kind {
            ClauseKind::Trigger => clause_ui(ui, &le, id, &text, scope.as_deref()),
            ClauseKind::Refs(k) => refs_ui(ui, &le, id, &text, k, false),
            ClauseKind::RefsAny(k) => refs_ui(ui, &le, id, &text, k, true),
        };
        (new, le.take_ask())
    };
    match (new, ask) {
        (Some(new), Some(ask)) => {
            actions::request_pick(env, decl, ask, |e| actions::set_clause(e, decl, name, &new));
        }
        (Some(new), None) => {
            actions::set_clause(env, decl, name, &new);
        }
        _ => {}
    }
}

fn code_toggle_id(id: Id) -> Id {
    id.with("as-code")
}

/// Rows of statements text, or a code box. Returns the new text.
pub fn statements_ui(
    ui: &mut Ui,
    le: &ListEnv,
    id: Id,
    text: &str,
    mode: Mode,
    scope: Option<&str>,
) -> Option<String> {
    let pal = Palette::of(ui.visuals());
    let items = parse_block(text, mode, &le.lex);
    let representable = items.iter().all(|i| !matches!(i.row, Row::Code(_)));
    let mut as_code = ui
        .data(|d| d.get_temp::<bool>(code_toggle_id(id)))
        .unwrap_or(false);
    let mut out = None;
    ui.add_enabled_ui(!le.read_only, |ui| {
        if as_code {
            let buf_id = id.with("code-buf");
            let mut buf = ui
                .data(|d| d.get_temp::<String>(buf_id))
                .unwrap_or_else(|| text.to_owned());
            let err = parses(&buf).err();
            let resp = code_editor(ui, buf_id.with("edit"), &mut buf, 3, err.as_deref());
            if resp.changed() {
                ui.data_mut(|d| d.insert_temp(buf_id, buf.clone()));
            }
            if resp.lost_focus() && err.is_none() && buf != text {
                out = Some(buf.clone());
                ui.data_mut(|d| d.remove::<String>(buf_id));
            }
            ui.horizontal(|ui| {
                let can_back = err.is_none()
                    && parse_block(&buf, mode, &le.lex)
                        .iter()
                        .all(|i| !matches!(i.row, Row::Code(_)));
                let b = ui
                    .add_enabled(
                        can_back,
                        egui::Button::new(
                            RichText::new(format!("{}  Back to rows", icon::LIST_DASHES))
                                .size(12.0),
                        ),
                    )
                    .on_disabled_hover_text(
                        "Only code that every row can show switches back; the rest stays code.",
                    );
                if b.clicked() {
                    as_code = false;
                    ui.data_mut(|d| d.remove::<String>(buf_id));
                }
            });
        } else {
            let mut items2 = items.clone();
            let changed = items_ui(ui, le, id, &mut items2, mode, scope, 0);
            ui.horizontal(|ui| {
                let label = match mode {
                    Mode::Effect => "Add effect",
                    Mode::Trigger => "Add condition",
                    Mode::Modifier => "Add modifier",
                };
                ui.allocate_ui(egui::vec2(ui.available_width() - 120.0, 24.0), |ui| {
                    if let Some(t) = add_menu(ui, le, id, mode, scope, label) {
                        match t {
                            Template::Text(t) => items2.extend(parse_block(&t, mode, &le.lex)),
                            Template::Code => as_code = true,
                        }
                    }
                });
                let r = ui
                    .add(
                        egui::Button::new(
                            RichText::new(format!("{} MARCH", icon::CODE))
                                .size(12.0)
                                .color(pal.weak),
                        )
                        .frame(false),
                    )
                    .on_hover_text("Switch this list to MARCH code");
                if r.clicked() {
                    as_code = true;
                }
            });
            let _ = representable;
            if changed || items2.len() != items.len() {
                let t = print_block(&items2);
                if t != text {
                    out = Some(t);
                }
            }
        }
    });
    ui.data_mut(|d| d.insert_temp(code_toggle_id(id), as_code));
    out
}

/// A trigger clause: its conditions as rows. Returns the new expression.
pub fn clause_ui(
    ui: &mut Ui,
    le: &ListEnv,
    id: Id,
    text: &str,
    scope: Option<&str>,
) -> Option<String> {
    let mut conds = parse_cond_list(text, &le.lex);
    let before = conds.clone();
    let mut out = None;
    ui.add_enabled_ui(!le.read_only, |ui| {
        conds_ui(ui, le, id, &mut conds, scope, "Add condition");
    });
    if conds != before {
        out = Some(print_cond_list(&conds));
    }
    out
}

/// Reference chips: AND of OR groups. Returns the new clause text.
pub fn refs_ui(
    ui: &mut Ui,
    le: &ListEnv,
    id: Id,
    text: &str,
    kind: &str,
    any: bool,
) -> Option<String> {
    let pal = Palette::of(ui.visuals());
    let Some(mut m) = (if text.trim().is_empty() {
        Some(RefsModel::default())
    } else {
        RefsModel::parse(text)
    }) else {
        // Not chips: edit as an expression.
        return commit_text(
            ui,
            id.with("refs-code"),
            text,
            ui.available_width(),
            true,
            "",
        );
    };
    let before = m.clone();
    let options = le.refs.get(kind).cloned().unwrap_or_default();
    ui.add_enabled_ui(!le.read_only, |ui| {
        let groups = m.groups.len();
        let mut remove_group = None;
        for (gi, g) in m.groups.iter_mut().enumerate() {
            if gi > 0 {
                ui.label(RichText::new("and").color(pal.weak).size(11.0).italics());
            }
            ui.horizontal_wrapped(|ui| {
                let mut remove = None;
                for (k, name) in g.iter().enumerate() {
                    if k > 0 {
                        ui.label(
                            RichText::new("or")
                                .color(pal.accent_text)
                                .size(11.0)
                                .strong(),
                        );
                    }
                    let r = chip(ui, &format!("{}  {name}", icon::LINK), true);
                    if r.interact(egui::Sense::click())
                        .on_hover_text("Click to remove")
                        .clicked()
                    {
                        remove = Some(k);
                    }
                }
                if let Some(k) = remove {
                    g.remove(k);
                }
                let free: Vec<String> =
                    options.iter().filter(|o| !g.contains(o)).cloned().collect();
                if let Some(n) = picker(ui, id.with(("or", gi)), icon::PLUS, &free, "or …") {
                    g.push(n);
                }
            });
            if g.is_empty() && groups > 1 {
                remove_group = Some(gi);
            }
        }
        if let Some(gi) = remove_group {
            m.groups.remove(gi);
        }
        if !any {
            let free: Vec<String> = options.to_vec();
            if let Some(n) = picker(
                ui,
                id.with("and"),
                &if m.groups.is_empty() {
                    format!("{}  add …", icon::PLUS)
                } else {
                    format!("{}  and also …", icon::PLUS)
                },
                &free,
                "",
            ) {
                m.groups.push(vec![n]);
            }
        } else if m.groups.is_empty()
            && let Some(n) = picker(
                ui,
                id.with("first"),
                &format!("{}  add …", icon::PLUS),
                &options,
                "",
            )
        {
            m.groups.push(vec![n]);
        }
    });
    (m != before).then(|| m.print())
}

/// A searchable picker button; returns the chosen (or typed) value.
pub fn picker(ui: &mut Ui, id: Id, button: &str, options: &[String], hint: &str) -> Option<String> {
    let pal = Palette::of(ui.visuals());
    let resp = ui.add(
        egui::Button::new(RichText::new(button).size(12.5).color(pal.text))
            .min_size(egui::vec2(24.0, 20.0)),
    );
    let mut chosen = None;
    let search_id = id.with("search");
    egui::Popup::from_toggle_button_response(&resp)
        .id(id.with("popup"))
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .width(240.0)
        .show(|ui| {
            let mut q = ui
                .data(|d| d.get_temp::<String>(search_id))
                .unwrap_or_default();
            let r = ui.add(
                egui::TextEdit::singleline(&mut q)
                    .hint_text(format!("{}  Search {hint}", icon::MAGNIFYING_GLASS))
                    .desired_width(f32::INFINITY),
            );
            r.request_focus();
            ui.data_mut(|d| d.insert_temp(search_id, q.clone()));
            let ql = q.to_lowercase();
            egui::ScrollArea::vertical()
                .max_height(220.0)
                .show(ui, |ui| {
                    for o in options.iter().filter(|o| o.to_lowercase().contains(&ql)) {
                        if ui.selectable_label(false, o).clicked() {
                            chosen = Some(o.clone());
                        }
                    }
                    if !q.trim().is_empty() && !options.iter().any(|o| o == q.trim()) {
                        let t = q.trim().to_owned();
                        if ui
                            .selectable_label(false, RichText::new(format!("Use “{t}”")).italics())
                            .clicked()
                        {
                            chosen = Some(t);
                        }
                    }
                    if options.is_empty() && q.is_empty() {
                        ui.label(RichText::new("Type a name").color(pal.weak).italics());
                    }
                });
            if r.lost_focus()
                && ui.input(|i| i.key_pressed(egui::Key::Enter))
                && !q.trim().is_empty()
            {
                chosen = Some(q.trim().to_owned());
            }
            if chosen.is_some() {
                ui.data_mut(|d| d.remove::<String>(search_id));
                ui.close();
            }
        });
    chosen
}

/// Group icons for the "+ add" menu and rows.
pub fn group_icon(group: Option<&str>) -> &'static str {
    match group.unwrap_or("") {
        "Logic" => icon::FLOW_ARROW,
        "Politics" => icon::BANK,
        "Stability & war support" => icon::SCALES,
        "Industry & buildings" => icon::FACTORY,
        "Military" => icon::SWORD,
        "Diplomacy" => icon::HANDSHAKE,
        "Ideas & characters" => icon::LIGHTBULB,
        "Flags & variables" => icon::FLAG,
        "Events & flow" => icon::NEWSPAPER,
        _ => icon::LIGHTNING,
    }
}

/// The searchable, grouped "+ add" menu.
pub fn add_menu(
    ui: &mut Ui,
    le: &ListEnv,
    id: Id,
    mode: Mode,
    scope: Option<&str>,
    label: &str,
) -> Option<Template> {
    let pal = Palette::of(ui.visuals());
    // "+ x": a compact link (nested lists); otherwise a full-width button.
    let resp = match label.strip_prefix("+ ") {
        Some(l) => {
            let r = ui.add(
                egui::Button::new(
                    RichText::new(format!("{}  {l}", icon::PLUS))
                        .size(11.5)
                        .color(pal.weak),
                )
                .frame(false),
            );
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
            r
        }
        None => widgets::add_button(ui, label),
    };
    let mut chosen = None;
    let search_id = id.with("add-search");
    egui::Popup::from_toggle_button_response(&resp)
        .id(id.with("add-popup"))
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .width(resp.rect.width().clamp(280.0, 380.0))
        .show(|ui| {
            let mut q = ui
                .data(|d| d.get_temp::<String>(search_id))
                .unwrap_or_default();
            let r = ui.add(
                egui::TextEdit::singleline(&mut q)
                    .hint_text(format!("{}  Search", icon::MAGNIFYING_GLASS))
                    .desired_width(f32::INFINITY)
                    .margin(egui::Margin::symmetric(6, 4)),
            );
            r.request_focus();
            ui.data_mut(|d| d.insert_temp(search_id, q.clone()));
            let cat = le.catalog(ui, scope, mode);
            let shown = if q.trim().is_empty() {
                (*cat).clone()
            } else {
                cat.filter(&q)
            };
            ui.add_space(4.0);
            egui::ScrollArea::vertical()
                .max_height(340.0)
                .show(ui, |ui| {
                    for (g, entries) in &shown.groups {
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(format!("{}  {}", group_icon(Some(g)), g.to_uppercase()))
                                .color(pal.accent_text)
                                .size(10.5)
                                .strong(),
                        );
                        // Long unlabelled groups (the game's raw list) only on search.
                        let limit =
                            if q.trim().is_empty() && g == crate::model::catalog::OTHER_GROUP {
                                12
                            } else {
                                200
                            };
                        for e in entries.iter().take(limit) {
                            let row = ui.horizontal(|ui| {
                                let r =
                                    ui.selectable_label(false, RichText::new(&e.label).size(13.0));
                                // The MARCH name when it fits beside the label.
                                let room = ui.available_width();
                                if (e.detail.chars().count() as f32) * 6.6 + 12.0 < room {
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            ui.label(
                                                RichText::new(&e.detail)
                                                    .color(pal.weak)
                                                    .size(10.5)
                                                    .monospace(),
                                            );
                                        },
                                    );
                                }
                                if e.help.is_empty() {
                                    r
                                } else {
                                    r.on_hover_text(&e.help)
                                }
                            });
                            if row.inner.clicked() {
                                chosen = Some(e.template.clone());
                            }
                        }
                        if entries.len() > limit {
                            ui.label(
                                RichText::new(format!(
                                    "… {} more — type to search",
                                    entries.len() - limit
                                ))
                                .color(pal.weak)
                                .italics()
                                .size(11.0),
                            );
                        }
                    }
                    if shown.is_empty() {
                        ui.label(RichText::new("Nothing found").color(pal.weak).italics());
                    }
                });
            if chosen.is_some() {
                ui.data_mut(|d| d.remove::<String>(search_id));
                ui.close();
            }
        });
    chosen
}

enum RowAction {
    None,
    Delete,
    Up,
    Down,
    ToCode,
    Negate,
}

/// Hover actions at the right of a row.
fn row_actions(ui: &mut Ui, first: bool, last: bool, negate: bool) -> RowAction {
    let mut act = RowAction::None;
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        let more = icon_button(ui, icon::DOTS_THREE, "More");
        egui::Popup::menu(&more).show(|ui| {
            if ui
                .button(format!("{}  Edit as MARCH code", icon::CODE))
                .clicked()
            {
                act = RowAction::ToCode;
            }
            if negate
                && ui
                    .button(format!("{}  Negate (not)", icon::PROHIBIT))
                    .clicked()
            {
                act = RowAction::Negate;
            }
            if ui.button(format!("{}  Delete", icon::TRASH)).clicked() {
                act = RowAction::Delete;
            }
        });
        if !last && icon_button(ui, icon::ARROW_DOWN, "Move down").clicked() {
            act = RowAction::Down;
        }
        if !first && icon_button(ui, icon::ARROW_UP, "Move up").clicked() {
            act = RowAction::Up;
        }
    });
    act
}

/// Draws items; `true` if anything changed.
#[allow(clippy::too_many_arguments)]
// Rows are drawn by index: the closures below borrow the list.
#[allow(clippy::needless_range_loop)]
fn items_ui(
    ui: &mut Ui,
    le: &ListEnv,
    id: Id,
    items: &mut Vec<Item>,
    mode: Mode,
    scope: Option<&str>,
    depth: usize,
) -> bool {
    let pal = Palette::of(ui.visuals());
    let mut changed = false;
    let mut action = None;
    let n = items.len();
    for i in 0..n {
        let rid = id.with(i);
        let fill = if depth.is_multiple_of(2) {
            pal.surface
        } else {
            pal.panel
        };
        let inner = card(&pal, fill)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                row_ui(
                    ui,
                    le,
                    rid,
                    &mut items[i].row,
                    mode,
                    scope,
                    depth,
                    i == 0,
                    i + 1 == n,
                )
            })
            .inner;
        if inner.0 {
            changed = true;
        }
        match inner.1 {
            RowAction::None => {}
            a => action = Some((i, a)),
        }
        ui.add_space(3.0);
    }
    if let Some((i, a)) = action {
        changed = true;
        match a {
            RowAction::Delete => {
                items.remove(i);
            }
            RowAction::Up if i > 0 => items.swap(i, i - 1),
            RowAction::Down if i + 1 < items.len() => items.swap(i, i + 1),
            RowAction::ToCode => {
                let t = crate::model::rows::print_row(&items[i].row).join("\n");
                items[i].row = Row::Code(t);
            }
            RowAction::Negate => {
                if let Row::Cond(c) = &items[i].row {
                    let c = negate(c.clone());
                    items[i].row = Row::Cond(c);
                }
            }
            _ => {}
        }
        if let Some(first) = items.first_mut() {
            first.blank_before = false;
        }
    }
    changed
}

fn negate(c: Cond) -> Cond {
    match c {
        Cond::Not(inner) => *inner,
        c => Cond::Not(Box::new(c)),
    }
}

fn row_icon(ui: &mut Ui, glyph: &str) {
    let pal = Palette::of(ui.visuals());
    ui.label(RichText::new(glyph).color(pal.accent).size(14.0));
}

fn row_label(ui: &mut Ui, text: &str) {
    let pal = Palette::of(ui.visuals());
    ui.label(RichText::new(text).color(pal.text).size(13.0));
}

/// `capital.` → a "Capital state ›" chip per link.
fn target_chips(ui: &mut Ui, le: &ListEnv, target: &[String]) {
    let pal = Palette::of(ui.visuals());
    for t in target {
        chip(
            ui,
            &format!("{}  {}", icon::CROSSHAIR, link_label(le.data, t)),
            false,
        );
        ui.label(RichText::new(icon::CARET_RIGHT).color(pal.weak).size(11.0));
    }
}

/// The scope after following `target` links from `scope`.
fn scope_after(le: &ListEnv, scope: Option<&str>, target: &[String]) -> Option<String> {
    let mut s = scope.map(str::to_owned);
    for t in target {
        s = link_target(le.data, s.as_deref(), t);
    }
    s
}

#[allow(clippy::too_many_arguments)]
fn row_ui(
    ui: &mut Ui,
    le: &ListEnv,
    id: Id,
    row: &mut Row,
    mode: Mode,
    scope: Option<&str>,
    depth: usize,
    first: bool,
    last: bool,
) -> (bool, RowAction) {
    let pal = Palette::of(ui.visuals());
    let mut changed = false;
    let mut act = RowAction::None;
    match row {
        Row::Property {
            target,
            name,
            op,
            value,
        } => {
            ui.horizontal_wrapped(|ui| {
                let s = scope_after(le, scope, target);
                let p = lexicon::property(le.data, s.as_deref(), name);
                row_icon(ui, group_icon(p.and_then(|p| p.group.as_deref())));
                target_chips(ui, le, target);
                row_label(
                    ui,
                    &p.map(lexicon::property_label)
                        .unwrap_or_else(|| humanize(name)),
                );
                let kinds = p.map(|p| p.kinds.clone()).unwrap_or_default();
                let mut ops = Vec::new();
                if kinds.contains(&Sugar::AddAssign) {
                    ops.extend([PropOp::Add, PropOp::Sub]);
                }
                if kinds.contains(&Sugar::Assign) {
                    ops.push(PropOp::Assign);
                }
                if !ops.contains(op) {
                    ops.push(*op);
                }
                let op_word = |o: PropOp| match o {
                    PropOp::Add => "add",
                    PropOp::Sub => "remove",
                    PropOp::Assign => "set to",
                    PropOp::Mul => "multiply by",
                    PropOp::Div => "divide by",
                };
                egui::ComboBox::from_id_salt(id.with("op"))
                    .selected_text(RichText::new(op_word(*op)).color(pal.accent_text))
                    .width(70.0)
                    .show_ui(ui, |ui| {
                        for o in &ops {
                            if ui.selectable_value(op, *o, op_word(*o)).changed() {
                                changed = true;
                            }
                        }
                    });
                let kind = p
                    .map(|p| kind_of_property(p, le.data))
                    .unwrap_or(ValueKind::Raw);
                if value_input(ui, le, id.with("v"), value, &kind) {
                    changed = true;
                }
                act = row_actions(ui, first, last, false);
            });
        }
        Row::Call { target, name, args } => {
            let s = scope_after(le, scope, target);
            let defs = lexicon::calls(&le.data.effects, s.as_deref(), name);
            let def = defs.first().copied();
            ui.horizontal_wrapped(|ui| {
                row_icon(ui, group_icon(def.and_then(|d| d.group.as_deref())));
                target_chips(ui, le, target);
                row_label(ui, &def.map(call_label).unwrap_or_else(|| humanize(name)));
                if args.len() <= 1
                    && def.is_none_or(|d| d.params.len() <= 1)
                    && call_args_ui(ui, le, id, args, def, true)
                {
                    changed = true;
                }
                act = row_actions(ui, first, last, false);
            });
            if args.len() > 1 || def.is_some_and(|d| d.params.len() > 1) {
                ui.indent(id.with("args"), |ui| {
                    if call_args_ui(ui, le, id, args, def, false) {
                        changed = true;
                    }
                });
            }
        }
        Row::If { branches, els } => {
            let nb = branches.len();
            let mut remove_else = false;
            for (k, (conds, body)) in branches.iter_mut().enumerate() {
                ui.horizontal(|ui| {
                    row_icon(ui, icon::GIT_BRANCH);
                    keyword(ui, if k == 0 { "If" } else { "Else if" });
                    if k == 0 {
                        act = row_actions(ui, first, last, false);
                    }
                });
                ui.indent(id.with(("c", k)), |ui| {
                    if conds_ui(ui, le, id.with(("cond", k)), conds, scope, "+ condition") {
                        changed = true;
                    }
                });
                if nested(
                    ui,
                    le,
                    id.with(("then", k)),
                    "then",
                    body,
                    mode,
                    scope,
                    depth,
                ) {
                    changed = true;
                }
            }
            if let Some(b) = els {
                ui.horizontal(|ui| {
                    keyword(ui, "Else");
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if icon_button(ui, icon::X, "Remove else").clicked() {
                            remove_else = true;
                        }
                    });
                });
                if nested(ui, le, id.with("else"), "", b, mode, scope, depth) {
                    changed = true;
                }
            }
            ui.horizontal(|ui| {
                if small_link(ui, "+ else if") {
                    branches.push((vec![Cond::Code("true".into())], Body::default()));
                    changed = true;
                }
                if els.is_none() && small_link(ui, "+ else") {
                    *els = Some(Body::default());
                    changed = true;
                }
            });
            if remove_else {
                *els = None;
                changed = true;
            }
            let _ = nb;
        }
        Row::For {
            var,
            iter,
            filter,
            body,
        } => {
            let it = le
                .data
                .iterators
                .iter()
                .find(|i| &i.march_name == iter && scope.is_none_or(|s| i.from_scope == s))
                .or_else(|| le.data.iterators.iter().find(|i| &i.march_name == iter));
            let inner_scope = it.map(|i| i.to_scope.clone());
            let header = match filter {
                Some(f) => format!("for ({var} in {iter} where ({}))", print_cond_list(f)),
                None => format!("for ({var} in {iter})"),
            };
            let preview = le.filter_of(&header);
            ui.horizontal(|ui| {
                row_icon(ui, icon::REPEAT);
                keyword(ui, "For each");
                if let Some(p) = preview {
                    filter_badge(ui, le, p);
                }
                let label = |i: &march_gamepack::data::IteratorDef| {
                    i.label.clone().unwrap_or_else(|| humanize(&i.march_name))
                };
                egui::ComboBox::from_id_salt(id.with("iter"))
                    .selected_text(it.map(label).unwrap_or_else(|| iter.clone()))
                    .show_ui(ui, |ui| {
                        for i in le
                            .data
                            .iterators
                            .iter()
                            .filter(|i| scope.is_none_or(|s| i.from_scope == s))
                        {
                            if ui
                                .selectable_label(&i.march_name == iter, label(i))
                                .clicked()
                            {
                                *iter = i.march_name.clone();
                                changed = true;
                            }
                        }
                    });
                ui.label(
                    RichText::new(format!("as {var}"))
                        .color(pal.weak)
                        .size(12.0)
                        .italics(),
                );
                act = row_actions(ui, first, last, false);
            });
            match filter {
                Some(_) => {
                    ui.horizontal(|ui| {
                        keyword(ui, "where");
                        if icon_button(ui, icon::X, "Remove filter").clicked() {
                            *filter = None;
                            changed = true;
                        }
                    });
                    if let Some(f) = filter {
                        ui.indent(id.with("f"), |ui| {
                            if conds_ui(
                                ui,
                                le,
                                id.with("where"),
                                f,
                                inner_scope.as_deref(),
                                "+ filter",
                            ) {
                                changed = true;
                            }
                        });
                    }
                }
                None => {
                    if small_link(ui, "+ only where …") {
                        *filter = Some(vec![Cond::Code("true".into())]);
                        changed = true;
                    }
                }
            }
            if nested(
                ui,
                le,
                id.with("body"),
                "do",
                body,
                mode,
                inner_scope.as_deref(),
                depth,
            ) {
                changed = true;
            }
        }
        Row::Modifier { name, value } => {
            ui.horizontal(|ui| {
                let m = le.data.modifiers.iter().find(|m| &m.march_name == name);
                let group = m.map(|m| m.group.as_str()).filter(|g| !g.is_empty());
                row_icon(ui, group_icon(group));
                let label = match m {
                    Some(m) if !m.label.is_empty() => m.label.clone(),
                    _ => humanize(name),
                };
                let r = ui.label(RichText::new(label).color(pal.text).size(13.0));
                if let Some(m) = m {
                    r.on_hover_text(format!("{} · {}", m.march_name, m.game_name));
                }
                let kind = m
                    .map(crate::model::values::kind_of_modifier)
                    .unwrap_or(ValueKind::Raw);
                if value_input(ui, le, id.with("v"), value, &kind) {
                    changed = true;
                }
                act = row_actions(ui, first, last, false);
            });
        }
        Row::Cond(c) => {
            let (ch, a) = cond_ui(ui, le, id, c, scope, first, last, depth);
            changed |= ch;
            act = a;
        }
        Row::Code(t) => {
            let (ch, a) = code_row(ui, le, id, t, mode, first, last);
            changed |= ch;
            act = a;
        }
        Row::Comment(t) => {
            ui.horizontal(|ui| {
                ui.label(RichText::new(icon::CHAT_TEXT).color(pal.weak).size(13.0));
                if let Some(new) = commit_text(
                    ui,
                    id.with("comment"),
                    t,
                    ui.available_width() - 70.0,
                    true,
                    "",
                ) {
                    let n = new.trim();
                    if n.starts_with("//") || (n.starts_with("/*") && n.ends_with("*/")) {
                        *t = n.to_owned();
                        changed = true;
                    }
                }
                act = row_actions(ui, first, last, false);
            });
        }
    }
    (changed, act)
}

fn keyword(ui: &mut Ui, text: &str) {
    let pal = Palette::of(ui.visuals());
    ui.label(
        RichText::new(text)
            .color(pal.accent_text)
            .size(12.5)
            .strong(),
    );
}

fn small_link(ui: &mut Ui, text: &str) -> bool {
    let pal = Palette::of(ui.visuals());
    ui.add(egui::Button::new(RichText::new(text).size(11.5).color(pal.weak)).frame(false))
        .clicked()
}

/// A nested body with a left rail.
#[allow(clippy::too_many_arguments)]
fn nested(
    ui: &mut Ui,
    le: &ListEnv,
    id: Id,
    caption: &str,
    body: &mut Body,
    mode: Mode,
    scope: Option<&str>,
    depth: usize,
) -> bool {
    let pal = Palette::of(ui.visuals());
    let mut changed = false;
    let resp = ui.horizontal(|ui| {
        ui.add_space(10.0);
        ui.vertical(|ui| {
            if !caption.is_empty() {
                ui.label(RichText::new(caption).color(pal.weak).size(11.0).italics());
            }
            let before = body.items.len();
            if items_ui(ui, le, id, &mut body.items, mode, scope, depth + 1) {
                changed = true;
            }
            let label = match mode {
                Mode::Effect => "+ effect",
                Mode::Trigger => "+ condition",
                Mode::Modifier => "+ modifier",
            };
            if let Some(Template::Text(t)) = add_menu(ui, le, id, mode, scope, label) {
                body.items.extend(parse_block(&t, mode, &le.lex));
            }
            if body.items.len() != before {
                changed = true;
            }
        });
    });
    let r = resp.response.rect;
    ui.painter().line_segment(
        [
            egui::pos2(r.left() + 3.0, r.top() + 2.0),
            egui::pos2(r.left() + 3.0, r.bottom() - 2.0),
        ],
        egui::Stroke::new(2.0, pal.accent_soft()),
    );
    if changed && body.items.len() > 1 {
        body.one_line = false;
    }
    changed
}

fn code_row(
    ui: &mut Ui,
    le: &ListEnv,
    id: Id,
    t: &mut String,
    mode: Mode,
    first: bool,
    last: bool,
) -> (bool, RowAction) {
    let pal = Palette::of(ui.visuals());
    let mut changed = false;
    let mut act = RowAction::None;
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(icon::BRACKETS_CURLY)
                .color(pal.weak)
                .size(14.0),
        );
        ui.label(RichText::new("MARCH").color(pal.weak).size(11.0).strong());
        if let Some(p) = le.filter_of(t) {
            filter_badge(ui, le, p);
        }
        act = row_actions(ui, first, last, mode == Mode::Trigger);
    });
    let buf_id = id.with("code");
    let mut buf = ui
        .data(|d| d.get_temp::<String>(buf_id))
        .unwrap_or_else(|| t.clone());
    let err = match mode {
        Mode::Effect | Mode::Modifier => parses(&buf).err(),
        Mode::Trigger => parses(&format!("if ({buf}) {{}}")).err(),
    };
    let rows = buf.lines().count().clamp(1, 12);
    let resp = code_editor(ui, buf_id.with("e"), &mut buf, rows, err.as_deref());
    if resp.has_focus() {
        ui.data_mut(|d| d.insert_temp(buf_id, buf.clone()));
    }
    if resp.lost_focus() {
        ui.data_mut(|d| d.remove::<String>(buf_id));
        if err.is_none() && buf.trim() != t.as_str() && !buf.trim().is_empty() {
            *t = buf.trim().to_owned();
            changed = true;
        }
    }
    let _ = le;
    (changed, act)
}

/// What a loop's `where` filter selects: a badge (`12 states match`) that
/// highlights them on the map while hovered, and "Show on map".
fn filter_badge(ui: &mut Ui, le: &ListEnv, p: &FilterPreview) {
    let pal = Palette::of(ui.visuals());
    let h = &p.highlight;
    let badge = egui::Frame::new()
        .fill(pal.accent_soft())
        .corner_radius(egui::CornerRadius::same(pal.radius.nw.max(3) * 2))
        .inner_margin(egui::Margin::symmetric(6, 1))
        .show(ui, |ui| {
            ui.label(
                RichText::new(format!("{}  {}", icon::FUNNEL, h.label))
                    .color(pal.accent_text)
                    .size(11.5),
            )
        })
        .response;
    let mut tip = format!("for ({} in … where ({}))", p.var, p.filter);
    if let Some(n) = &h.note {
        tip.push_str(&format!("\n{n}"));
    }
    if badge.on_hover_text(tip).hovered() {
        le.set_highlight(h.clone(), false);
    }
    let r = ui.add(
        egui::Button::new(
            RichText::new(format!("{}  Show on map", icon::MAP_TRIFOLD))
                .size(11.5)
                .color(pal.accent_text),
        )
        .frame(false),
    );
    if r.on_hover_text("Highlight what this filter selects on the Map tab")
        .clicked()
    {
        le.set_highlight(h.clone(), true);
    }
}

/// Conditions joined with `&&`, with an add menu. `true` if changed.
// Rows are drawn by index: the closures below borrow the list.
#[allow(clippy::needless_range_loop)]
fn conds_ui(
    ui: &mut Ui,
    le: &ListEnv,
    id: Id,
    conds: &mut Vec<Cond>,
    scope: Option<&str>,
    add: &str,
) -> bool {
    let pal = Palette::of(ui.visuals());
    let mut changed = false;
    let mut action = None;
    let n = conds.len();
    for i in 0..n {
        if i > 0 {
            ui.label(RichText::new("and").color(pal.weak).size(10.5).italics());
        }
        let (ch, a) = card(&pal, pal.panel)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                cond_ui(
                    ui,
                    le,
                    id.with(i),
                    &mut conds[i],
                    scope,
                    i == 0,
                    i + 1 == n,
                    1,
                )
            })
            .inner;
        changed |= ch;
        if !matches!(a, RowAction::None) {
            action = Some((i, a));
        }
    }
    if let Some((i, a)) = action {
        changed = true;
        match a {
            RowAction::Delete => {
                conds.remove(i);
            }
            RowAction::Up if i > 0 => conds.swap(i, i - 1),
            RowAction::Down if i + 1 < conds.len() => conds.swap(i, i + 1),
            RowAction::ToCode => conds[i] = Cond::Code(crate::model::conds::print_cond(&conds[i])),
            RowAction::Negate => conds[i] = negate(conds[i].clone()),
            _ => {}
        }
    }
    if let Some(t) = add_menu(ui, le, id, Mode::Trigger, scope, add) {
        match t {
            Template::Text(t) => conds.extend(parse_cond_list(&t, &le.lex)),
            Template::Code => conds.push(Cond::Code("true".into())),
        }
        changed = true;
    }
    changed
}

#[allow(clippy::too_many_arguments)]
// Rows are drawn by index: the closures below borrow the list.
#[allow(clippy::needless_range_loop)]
fn cond_ui(
    ui: &mut Ui,
    le: &ListEnv,
    id: Id,
    c: &mut Cond,
    scope: Option<&str>,
    first: bool,
    last: bool,
    depth: usize,
) -> (bool, RowAction) {
    let pal = Palette::of(ui.visuals());
    let mut changed = false;
    let mut act = RowAction::None;
    match c {
        Cond::Compare {
            target,
            name,
            op,
            value,
        } => {
            ui.horizontal_wrapped(|ui| {
                let s = scope_after(le, scope, target);
                let p = lexicon::property(le.data, s.as_deref(), name);
                row_icon(ui, group_icon(p.and_then(|p| p.group.as_deref())));
                target_chips(ui, le, target);
                row_label(
                    ui,
                    &p.map(lexicon::property_label)
                        .unwrap_or_else(|| humanize(name)),
                );
                egui::ComboBox::from_id_salt(id.with("op"))
                    .selected_text(RichText::new(op.words()).color(pal.accent_text))
                    .width(70.0)
                    .show_ui(ui, |ui| {
                        for o in CmpOp::ALL {
                            if ui.selectable_value(op, o, o.words()).changed() {
                                changed = true;
                            }
                        }
                    });
                let kind = match p {
                    Some(p) => kind_of_property(p, le.data),
                    None => le
                        .data
                        .values
                        .iter()
                        .find(|v| &v.march_name == name)
                        .map(|v| {
                            crate::model::values::kind_of_param_type(
                                v.ty.as_ref()
                                    .unwrap_or(&march_gamepack::data::ParamType::Fixed),
                                v.unit,
                            )
                        })
                        .unwrap_or(ValueKind::Raw),
                };
                if value_input(ui, le, id.with("v"), value, &kind) {
                    changed = true;
                }
                act = row_actions(ui, first, last, true);
            });
        }
        Cond::Flag { target, name } => {
            ui.horizontal(|ui| {
                let s = scope_after(le, scope, target);
                let p = lexicon::property(le.data, s.as_deref(), name);
                row_icon(ui, icon::CHECK);
                target_chips(ui, le, target);
                row_label(
                    ui,
                    &p.map(lexicon::property_label)
                        .unwrap_or_else(|| humanize(name)),
                );
                act = row_actions(ui, first, last, true);
            });
        }
        Cond::SameScope { left, op, right } => {
            // "From › Controller  is  Root" (or a country / state, with the
            // map button).
            ui.horizontal_wrapped(|ui| {
                row_icon(ui, icon::CROSSHAIR);
                let path_chips = |ui: &mut Ui, parts: &[&str]| {
                    for (k, part) in parts.iter().enumerate() {
                        if k > 0 {
                            ui.label(RichText::new(icon::CARET_RIGHT).color(pal.weak).size(11.0));
                        }
                        chip(ui, &link_label(le.data, part), false);
                    }
                };
                let parts: Vec<&str> = left.iter().map(String::as_str).collect();
                path_chips(ui, &parts);
                egui::ComboBox::from_id_salt(id.with("op"))
                    .selected_text(RichText::new(op.words()).color(pal.accent_text))
                    .width(70.0)
                    .show_ui(ui, |ui| {
                        for o in [CmpOp::Eq, CmpOp::Ne] {
                            if ui.selectable_value(op, o, o.words()).changed() {
                                changed = true;
                            }
                        }
                    });
                let bare = pick::bare(right);
                let object = if crate::model::conds::is_tag(&bare) {
                    Some("Country")
                } else if bare.starts_with("State(") {
                    Some("State")
                } else if bare.starts_with("Province(") {
                    Some("Province")
                } else {
                    None
                };
                match object {
                    Some(kind) => {
                        let kind = ValueKind::Scope(kind.to_owned());
                        if value_input(ui, le, id.with("v"), right, &kind) {
                            changed = true;
                        }
                    }
                    None => {
                        let parts: Vec<&str> = bare.split('.').collect();
                        path_chips(ui, &parts);
                    }
                }
                act = row_actions(ui, first, last, true);
            });
        }
        Cond::Call { target, name, args } => {
            let s = scope_after(le, scope, target);
            let defs = lexicon::calls(&le.data.triggers, s.as_deref(), name);
            let def = defs.first().copied();
            let inline = args.len() <= 1 && def.is_none_or(|d| d.params.len() <= 1);
            ui.horizontal(|ui| {
                row_icon(ui, group_icon(def.and_then(|d| d.group.as_deref())));
                target_chips(ui, le, target);
                row_label(ui, &def.map(call_label).unwrap_or_else(|| humanize(name)));
                if inline && call_args_ui(ui, le, id, args, def, true) {
                    changed = true;
                }
                act = row_actions(ui, first, last, true);
            });
            if !inline {
                ui.indent(id.with("args"), |ui| {
                    if call_args_ui(ui, le, id, args, def, false) {
                        changed = true;
                    }
                });
            }
        }
        Cond::Not(inner) => {
            ui.horizontal(|ui| {
                chip(ui, &format!("{}  not", icon::PROHIBIT), true);
                ui.vertical(|ui| {
                    let (ch, a) = cond_ui(ui, le, id.with("not"), inner, scope, first, last, depth);
                    changed |= ch;
                    act = a;
                });
            });
        }
        Cond::Group { op, items, parens } => {
            ui.horizontal(|ui| {
                row_icon(ui, icon::TREE_STRUCTURE);
                let word = |o: Logic| match o {
                    Logic::Or => "Any of",
                    Logic::And => "All of",
                };
                egui::ComboBox::from_id_salt(id.with("logic"))
                    .selected_text(RichText::new(word(*op)).color(pal.accent_text).strong())
                    .width(80.0)
                    .show_ui(ui, |ui| {
                        for o in [Logic::Or, Logic::And] {
                            if ui.selectable_value(op, o, word(o)).changed() {
                                *parens = true;
                                changed = true;
                            }
                        }
                    });
                act = row_actions(ui, first, last, true);
            });
            ui.horizontal(|ui| {
                ui.add_space(10.0);
                ui.vertical(|ui| {
                    let mut list = std::mem::take(items);
                    let n = list.len();
                    let mut action = None;
                    for i in 0..n {
                        if i > 0 {
                            let w = if *op == Logic::Or { "or" } else { "and" };
                            ui.label(RichText::new(w).color(pal.accent_text).size(10.5).strong());
                        }
                        let (ch, a) = card(
                            &pal,
                            if depth.is_multiple_of(2) {
                                pal.panel
                            } else {
                                pal.surface
                            },
                        )
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            cond_ui(
                                ui,
                                le,
                                id.with(i),
                                &mut list[i],
                                scope,
                                i == 0,
                                i + 1 == n,
                                depth + 1,
                            )
                        })
                        .inner;
                        changed |= ch;
                        if !matches!(a, RowAction::None) {
                            action = Some((i, a));
                        }
                    }
                    if let Some((i, a)) = action {
                        changed = true;
                        match a {
                            RowAction::Delete => {
                                list.remove(i);
                            }
                            RowAction::Up if i > 0 => list.swap(i, i - 1),
                            RowAction::Down if i + 1 < list.len() => list.swap(i, i + 1),
                            RowAction::ToCode => {
                                list[i] = Cond::Code(crate::model::conds::print_cond(&list[i]))
                            }
                            RowAction::Negate => list[i] = negate(list[i].clone()),
                            _ => {}
                        }
                    }
                    if let Some(Template::Text(t)) =
                        add_menu(ui, le, id.with("g"), Mode::Trigger, scope, "+ add")
                    {
                        list.extend(parse_cond_list(&t, &le.lex));
                        changed = true;
                    }
                    *items = list;
                });
            });
            if items.len() == 1 && changed {
                // A group of one is that condition.
                *c = items.remove(0);
            }
        }
        Cond::Code(t) => {
            let (ch, a) = code_row(ui, le, id, t, Mode::Trigger, first, last);
            changed |= ch;
            act = a;
        }
    }
    (changed, act)
}

/// The value inputs of a call's arguments (with labels unless `inline`).
// Rows are drawn by index: the closures below borrow the list.
#[allow(clippy::needless_range_loop)]
fn call_args_ui(
    ui: &mut Ui,
    le: &ListEnv,
    id: Id,
    args: &mut Vec<CallArg>,
    def: Option<&CallDef>,
    inline: bool,
) -> bool {
    let pal = Palette::of(ui.visuals());
    let mut changed = false;
    let param_for = |a: &CallArg, k: usize| -> Option<&ParamDef> {
        let d = def?;
        match &a.name {
            Some(n) => d.params.iter().find(|p| p.march_name() == n),
            None => d.params.get(k),
        }
    };
    let mut remove = None;
    for k in 0..args.len() {
        let p = param_for(&args[k], k);
        let kind = p.map(kind_of_param).unwrap_or(ValueKind::Raw);
        let label = p
            .and_then(|p| p.label.clone())
            .or_else(|| args[k].name.as_deref().map(humanize))
            .unwrap_or_default();
        let optional = p.is_some_and(|p| p.optional);
        let mut draw = |ui: &mut Ui| {
            if value_input(ui, le, id.with(("a", k)), &mut args[k].value, &kind) {
                changed = true;
            }
            if optional && icon_button(ui, icon::X, "Remove").clicked() {
                remove = Some(k);
            }
        };
        if inline || label.is_empty() {
            ui.horizontal(|ui| draw(ui));
        } else {
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(egui::vec2(96.0, 20.0), egui::Sense::hover());
                ui.painter().text(
                    egui::pos2(r.left(), r.center().y),
                    egui::Align2::LEFT_CENTER,
                    &label,
                    egui::FontId::proportional(12.0),
                    pal.weak,
                );
                draw(ui);
            });
        }
    }
    if let Some(k) = remove {
        args.remove(k);
        changed = true;
    }
    // Optional parameters not given: "+ Days" links.
    if let Some(d) = def {
        let missing: Vec<&ParamDef> = d
            .params
            .iter()
            .filter(|p| p.optional)
            .filter(|p| {
                !args
                    .iter()
                    .any(|a| a.name.as_deref() == Some(p.march_name()))
            })
            .collect();
        if !missing.is_empty() {
            ui.horizontal(|ui| {
                for p in missing {
                    let l = p.label.clone().unwrap_or_else(|| humanize(p.march_name()));
                    if small_link(ui, &format!("+ {l}")) {
                        args.push(CallArg {
                            name: Some(p.march_name().to_owned()),
                            value: crate::model::values::default_value(&kind_of_param(p), le.data),
                        });
                        changed = true;
                    }
                }
            });
        }
    }
    changed
}

/// A typed value input; `true` if `value` changed.
pub fn value_input(
    ui: &mut Ui,
    le: &ListEnv,
    id: Id,
    value: &mut String,
    kind: &ValueKind,
) -> bool {
    let pal = Palette::of(ui.visuals());
    if let Some(pk) = pick::pick_kind(kind) {
        return geo_input(ui, le, id, value, pk);
    }
    match kind {
        k if k.is_number() && number_of(value).is_some() => {
            let n = number_of(value).unwrap_or(0.0);
            let unit = match k.unit() {
                crate::model::values::Unit::Percent => "%",
                crate::model::values::Unit::Days => "days",
                crate::model::values::Unit::None => "",
            };
            let step = match k.unit() {
                crate::model::values::Unit::Days => 7.0,
                _ => 1.0,
            };
            let mut ch = false;
            ui.spacing_mut().item_spacing.x = 2.0;
            if icon_button(ui, icon::MINUS, "Less").clicked() {
                ch |= set_value(value, number_text(n - step, k));
            }
            let shown = number_text(n, &ValueKind::Fixed(crate::model::values::Unit::None));
            if let Some(t) = commit_text(ui, id, &shown, 46.0, true, "")
                && let Ok(v) = t
                    .trim()
                    .replace(['%', ' '], "")
                    .trim_end_matches("days")
                    .parse::<f64>()
            {
                ch |= set_value(value, number_text(v, k));
            }
            if !unit.is_empty() {
                ui.label(RichText::new(unit).color(pal.weak).size(12.0));
            }
            if icon_button(ui, icon::PLUS, "More").clicked() {
                ch |= set_value(value, number_text(n + step, k));
            }
            ch
        }
        ValueKind::Bool => {
            let mut b = value.trim() == "true";
            if ui.checkbox(&mut b, "").changed() {
                return set_value(value, b.to_string());
            }
            false
        }
        ValueKind::List(item) => {
            let Some(mut items) = crate::model::values::list_items(value) else {
                return match commit_text(ui, id, value, 160.0, true, "[ … ]") {
                    Some(v) => set_value(value, v.trim().to_owned()),
                    None => false,
                };
            };
            let mut out = false;
            let mut remove = None;
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
                for (i, it) in items.iter().enumerate() {
                    let r = ui.add(
                        egui::Button::new(
                            RichText::new(format!("{it}  {}", icon::X))
                                .size(12.0)
                                .color(pal.text),
                        )
                        .fill(pal.surface)
                        .corner_radius(10.0),
                    );
                    r.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Remove {it}"))
                    });
                    if r.on_hover_text("Remove").clicked() {
                        remove = Some(i);
                    }
                }
                let opts: Vec<String> = match item.as_ref() {
                    ValueKind::Enum(e) => enum_values(le.data, e)
                        .into_iter()
                        .map(|v| v.0.clone())
                        .filter(|o| !items.contains(o))
                        .collect(),
                    ValueKind::Ref(k) => le.refs.get(k).cloned().unwrap_or_default(),
                    _ => Vec::new(),
                };
                if opts.is_empty() {
                    if let Some(v) = commit_text(ui, id.with("add"), "", 110.0, true, "+ add")
                        && !v.trim().is_empty()
                    {
                        items.push(v.trim().to_owned());
                        out = true;
                    }
                } else if let Some(v) = picker(ui, id.with("add"), icon::PLUS, &opts, "add") {
                    items.push(v);
                    out = true;
                }
            });
            if let Some(i) = remove {
                items.remove(i);
                out = true;
            }
            if out {
                *value = crate::model::values::list_text(&items);
            }
            out
        }
        ValueKind::Enum(e) if enum_values(le.data, e).is_empty() => {
            // Values from the installed game only (traits, sub-ideologies).
            match commit_text(ui, id, value, 140.0, true, e) {
                Some(v) => set_value(value, v.trim().to_owned()),
                None => false,
            }
        }
        ValueKind::Enum(e) => {
            let opts: Vec<String> = enum_values(le.data, e)
                .into_iter()
                .map(|v| v.0.clone())
                .collect();
            let mut out = false;
            egui::ComboBox::from_id_salt(id)
                .selected_text(RichText::new(value.as_str()).color(pal.text))
                .show_ui(ui, |ui| {
                    for o in &opts {
                        if ui.selectable_label(o == value, o).clicked() {
                            out = set_value(value, o.clone());
                        }
                    }
                });
            out
        }
        ValueKind::Ref(k) => {
            let opts = le.refs.get(k).cloned().unwrap_or_default();
            let label = format!("{}  {value}  {}", icon::LINK, icon::CARET_DOWN);
            match picker(ui, id, &label, &opts, k) {
                Some(v) => set_value(value, v),
                None => false,
            }
        }
        ValueKind::Scope(s) => match commit_text(ui, id, value, 80.0, true, s) {
            Some(v) => set_value(value, v.trim().to_owned()),
            None => false,
        },
        ValueKind::Text => {
            let shown = display_text(value, kind);
            match commit_text(ui, id, &shown, 160.0, false, "text") {
                Some(v) => set_value(value, source_text(&v, kind)),
                None => false,
            }
        }
        _ => match commit_text(ui, id, value, 120.0, true, "") {
            Some(v) => set_value(value, v.trim().to_owned()),
            None => false,
        },
    }
}

/// What the 🗺️ button of a value of `kind` says.
pub fn map_tip(kind: PickKind) -> &'static str {
    match kind {
        PickKind::State => "Pick a state on the map",
        PickKind::Province => "Pick a province on the map",
        PickKind::Country => "Pick a country on the map",
        PickKind::States => "Pick states on the map",
        PickKind::Provinces => "Pick provinces on the map",
        PickKind::Countries => "Pick countries on the map",
    }
}

/// The 🗺️ button: `true` when clicked.
pub fn map_button(ui: &mut Ui, kind: PickKind, enabled: bool) -> bool {
    let pal = Palette::of(ui.visuals());
    let tip = map_tip(kind);
    let r = ui.add_enabled(
        enabled,
        egui::Button::new(
            RichText::new(icon::MAP_TRIFOLD)
                .size(13.0)
                .color(pal.accent),
        )
        .min_size(egui::vec2(24.0, 20.0)),
    );
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, tip));
    r.on_hover_text(tip)
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}

/// The name of a picked thing next to its value: a small chip.
pub fn name_chip(ui: &mut Ui, name: &str, value: &str) {
    let pal = Palette::of(ui.visuals());
    egui::Frame::new()
        .fill(pal.accent_soft())
        .corner_radius(egui::CornerRadius::same(pal.radius.nw.max(3) * 2))
        .inner_margin(egui::Margin::symmetric(6, 1))
        .show(ui, |ui| {
            ui.label(
                RichText::new(format!("{}  {name}", icon::MAP_PIN))
                    .color(pal.accent_text)
                    .size(11.5),
            )
        })
        .response
        .on_hover_text(format!("{value} · {name}"));
}

/// A State / Province / Country value (or a list of them): its text, the
/// name of what it holds, and the 🗺️ button. Pressing the button puts
/// [`pick::SENTINEL`] in `value` and asks for a pick ([`ListEnv::take_ask`]).
fn geo_input(ui: &mut Ui, le: &ListEnv, id: Id, value: &mut String, kind: PickKind) -> bool {
    let pal = Palette::of(ui.visuals());
    let current = pick::parse_current(value, kind);
    let mut out = false;
    let mut ask = false;
    match (&current, pick::is_list(kind)) {
        (Some(cur), true) => {
            let mut items = cur.items();
            let mut remove = None;
            let mut add = None;
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
                for (i, it) in items.iter().enumerate() {
                    let v = it.value();
                    let label = le.names.get(it).map_or_else(|| v.clone(), str::to_owned);
                    let r = ui.add(
                        egui::Button::new(
                            RichText::new(format!("{}  {label}  {}", icon::MAP_PIN, icon::X))
                                .size(12.0)
                                .color(pal.text),
                        )
                        .fill(pal.surface)
                        .corner_radius(10.0),
                    );
                    r.widget_info(|| {
                        egui::WidgetInfo::labeled(
                            egui::Role::Button,
                            true,
                            format!("Remove {label}"),
                        )
                    });
                    if r.on_hover_text(format!("{v} · remove")).clicked() {
                        remove = Some(i);
                    }
                }
                let hint = match pick::item_of(kind) {
                    PickKind::Country => "+ tag",
                    PickKind::Province => "+ Province(…)",
                    _ => "+ State(…)",
                };
                if let Some(v) = commit_text(ui, id.with("add"), "", 90.0, true, hint)
                    && let Some(p) = pick::parse_current(&v, pick::item_of(kind))
                {
                    add = p.items().into_iter().next();
                }
                ask = map_button(ui, kind, !le.read_only);
            });
            if let Some(i) = remove {
                items.remove(i);
            }
            let added = add.filter(|a| !items.contains(a));
            let grew = added.is_some();
            items.extend(added);
            if (remove.is_some() || grew)
                && let Some(p) = pick::from_items(kind, &items)
            {
                let text = with_names(&le.names, || p.to_march(false));
                out = set_value(value, text);
            }
        }
        _ => {
            // The value without its name comment (the chip shows the name).
            let shown = pick::bare(value);
            let hint = match pick::item_of(kind) {
                PickKind::Country => "TAG",
                PickKind::Province => "Province(…)",
                _ => "State(…)",
            };
            // Wide enough for the value (`Province(12345)`), a tag stays small.
            let width = (shown.chars().count().max(4) as f32 * 8.2 + 20.0).min(180.0);
            if let Some(v) = commit_text(ui, id, &shown, width, true, hint) {
                out = set_value(value, v.trim().to_owned());
            }
            if !out && let Some(name) = pick::value_name(value, kind, &le.names) {
                name_chip(ui, &name, &shown);
            }
            ask = map_button(ui, kind, !le.read_only);
        }
    }
    if ask {
        le.ask(PickAsk {
            kind,
            current: current.clone(),
        });
        *value = pick::SENTINEL.to_owned();
        out = true;
    }
    out
}

fn set_value(value: &mut String, v: String) -> bool {
    if &v != value && !v.is_empty() {
        *value = v;
        true
    } else {
        false
    }
}
