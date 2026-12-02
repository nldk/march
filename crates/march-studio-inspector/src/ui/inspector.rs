//! The schema-driven Inspector.

use super::lists::{self, ListEnv, value_input};
use super::style::Palette;
use super::widgets::{
    self, banner, card, chip, code_editor, commit_text, field_row, icon_button, section,
};
use crate::BODY;
use crate::actions;
use crate::env::InspectorEnv;
use crate::model::lexicon::humanize;
use crate::model::pick;
use crate::model::source::{DeclView, Doc, SourceError};
use crate::model::values::{ValueKind, kind_of_type};
use egui::{Id, RichText, Ui};
use march_diagnostics::Severity;
use march_edit::DeclPath;
use march_ir::construct::{BodyCtx, ClauseKind, ConstructSchema, FieldSchema, ForKind, NameKind};
use march_studio_ui::icons as icon;

#[derive(Default)]
pub struct InspectorState {
    /// The last view that parsed, shown while the file has syntax errors.
    last_good: Option<(DeclPath, DeclView)>,
    /// Advanced code box buffer.
    code: Option<(DeclPath, String)>,
    renaming: Option<(DeclPath, String)>,
}

/// Editor label of a schema name: `aiWeight` → "AI weight".
pub fn label_of(name: &str) -> String {
    let h = humanize(name);
    match h.strip_prefix("Ai ") {
        Some(rest) => format!("AI {rest}"),
        None => h,
    }
}

fn keyword_icon(keyword: &str, schema: Option<&ConstructSchema>) -> &'static str {
    match keyword {
        "focusTree" => icon::TREE_STRUCTURE,
        "focus" => icon::TARGET,
        "event" => icon::NEWSPAPER,
        "option" => icon::LIST_DASHES,
        "test" => icon::BUG,
        "expect" => icon::CHECK,
        "spirit" => icon::FLAG_BANNER,
        "decisionCategory" => icon::STAMP,
        "decision" => icon::GAVEL,
        "character" => icon::USER,
        "countryLeader" => icon::CROWN,
        "advisor" => icon::IDENTIFICATION_BADGE,
        "corpsCommander" | "fieldMarshal" => icon::SHIELD_STAR,
        "navyLeader" => icon::ANCHOR,
        _ if schema.is_some_and(|s| s.defines.is_some()) => icon::STACK,
        _ => icon::PUZZLE_PIECE,
    }
}

fn empty_state(ui: &mut Ui, glyph: &str, title: &str, hint: &str) {
    let pal = Palette::of(ui.visuals());
    ui.add_space(40.0);
    ui.vertical_centered(|ui| {
        ui.label(RichText::new(glyph).size(40.0).color(pal.border));
        ui.add_space(6.0);
        ui.label(RichText::new(title).size(15.0).color(pal.text));
        ui.label(RichText::new(hint).size(12.5).color(pal.weak));
    });
}

pub fn show(state: &mut InspectorState, ui: &mut Ui, env: &mut dyn InspectorEnv) {
    let selected = env.selected();
    if super::world::show(ui, env, &selected) {
        return;
    }
    let Some(decl) = env.selection() else {
        empty_state(
            ui,
            icon::SLIDERS,
            "Nothing selected",
            "Select a focus, an event or another declaration to edit it here.",
        );
        return;
    };
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.add_space(4.0);
            decl_ui(state, ui, env, &decl);
        });
}

fn decl_ui(state: &mut InspectorState, ui: &mut Ui, env: &mut dyn InspectorEnv, decl: &DeclPath) {
    let pal = Palette::of(ui.visuals());
    let (view, broken) = match actions::load(env, decl) {
        Ok((_, v)) => {
            state.last_good = Some((decl.clone(), v.clone()));
            (v, None)
        }
        Err(SourceError::Broken(m)) => match &state.last_good {
            Some((p, v)) if p == decl => (v.clone(), Some(m)),
            _ => {
                banner(
                    ui,
                    icon::WARNING,
                    &format!("This file has a syntax error, so it cannot be shown: {m}"),
                    pal.error,
                );
                return;
            }
        },
        Err(SourceError::NotFound) => {
            empty_state(
                ui,
                icon::MAGNIFYING_GLASS,
                "Not found",
                "The declaration is no longer in its file.",
            );
            return;
        }
    };
    let schemas = env.schemas();
    let schema = schemas.get(&view.keyword).cloned();
    let read_only = env.read_only(decl);
    let editable = read_only.is_none() && broken.is_none();
    header(state, ui, env, decl, &view, schema.as_ref(), editable);
    if let Some(m) = &broken {
        banner(
            ui,
            icon::WARNING,
            &format!(
                "Syntax error in this file — showing the last good version; editing is off until it is fixed. {m}"
            ),
            pal.error,
        );
        ui.add_space(4.0);
    }
    if let Some(why) = &read_only {
        banner(ui, icon::LOCK, why, pal.warn);
        ui.add_space(4.0);
    }
    diagnostics(ui, env, decl);
    let Some(schema) = schema else {
        banner(
            ui,
            icon::CODE,
            "This declaration has no construct schema; edit it as MARCH code.",
            pal.weak,
        );
        widgets::code_view(ui, &view.text);
        return;
    };
    ui.add_enabled_ui(editable, |ui| {
        sections(ui, env, decl, &view, &schema, 0);
        attributes(ui, env, decl, &view, &schema);
    });
    advanced(state, ui, env, decl, &view, editable);
}

fn header(
    state: &mut InspectorState,
    ui: &mut Ui,
    env: &mut dyn InspectorEnv,
    decl: &DeclPath,
    view: &DeclView,
    schema: Option<&ConstructSchema>,
    editable: bool,
) {
    let pal = Palette::of(ui.visuals());
    card(&pal, pal.surface)
        .inner_margin(egui::Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(keyword_icon(&view.keyword, schema))
                        .size(26.0)
                        .color(pal.accent),
                );
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new(label_of(&view.keyword).to_uppercase())
                            .size(10.5)
                            .color(pal.accent_text)
                            .strong()
                            .extra_letter_spacing(1.0),
                    );
                    let renaming = state.renaming.as_ref().filter(|(p, _)| p == decl).is_some();
                    if renaming {
                        let id = Id::unique(("rename", decl));
                        let cur = view.name.clone();
                        if let Some(new) = commit_text(ui, id, &cur, 200.0, false, "name") {
                            if !new.trim().is_empty() {
                                actions::rename(env, decl, new.trim());
                            }
                            state.renaming = None;
                        }
                    } else {
                        ui.horizontal(|ui| {
                            let name = if view.name.is_empty() {
                                label_of(&view.keyword)
                            } else {
                                view.name.clone()
                            };
                            ui.label(
                                RichText::new(name)
                                    .text_style(egui::TextStyle::Heading)
                                    .color(pal.text),
                            );
                            if editable
                                && schema.is_some_and(|s| s.name != NameKind::None)
                                && icon_button(ui, icon::PENCIL_SIMPLE, "Rename").clicked()
                            {
                                state.renaming = Some((decl.clone(), view.name.clone()));
                            }
                        });
                    }
                    let crumbs: Vec<String> = decl
                        .segments
                        .iter()
                        .map(|(k, n)| format!("{k} {n}"))
                        .collect();
                    ui.label(
                        RichText::new(format!(
                            "{}  ·  {}",
                            decl.file.display(),
                            crumbs.join(" › ")
                        ))
                        .size(11.0)
                        .color(pal.weak),
                    );
                });
                if let Some(id) = view.attr("id") {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                        chip(
                            ui,
                            &format!("@id {}", id.args.clone().unwrap_or_default()),
                            false,
                        );
                    });
                }
            });
        });
    ui.add_space(6.0);
}

fn diagnostics(ui: &mut Ui, env: &dyn InspectorEnv, decl: &DeclPath) {
    let pal = Palette::of(ui.visuals());
    let Some(text) = env.text(&decl.file) else {
        return;
    };
    let Ok(doc) = Doc::parse_with(&text, &env.schemas()) else {
        return;
    };
    let Some(node) = doc.orig_node(decl) else {
        return;
    };
    let span = node.span();
    let diags: Vec<_> = env
        .diagnostics(&decl.file)
        .into_iter()
        .filter(|d| d.primary.span.start >= span.start && d.primary.span.end <= span.end)
        .collect();
    for d in diags.iter().take(5) {
        let (glyph, color) = match d.severity {
            Severity::Error => (icon::X, pal.error),
            _ => (icon::WARNING, pal.warn),
        };
        banner(ui, glyph, &format!("{} {}", d.code, d.message), color);
        ui.add_space(3.0);
    }
}

fn sections(
    ui: &mut Ui,
    env: &mut dyn InspectorEnv,
    decl: &DeclPath,
    view: &DeclView,
    schema: &ConstructSchema,
    depth: usize,
) {
    let sid = |s: &str| Id::unique(("insp-section", decl, s));
    // Properties: the `for` target and fields.
    if !schema.fields.is_empty() || schema.for_kind != ForKind::None {
        section(
            ui,
            sid("props"),
            icon::SLIDERS,
            "Properties",
            None,
            true,
            |ui| {
                if schema.for_kind != ForKind::None {
                    for_row(ui, env, decl, view, schema);
                }
                for f in &schema.fields {
                    field_ui(ui, env, decl, view, f);
                }
            },
        );
    }
    for c in &schema.clauses {
        let (glyph, count) = match &c.kind {
            ClauseKind::Trigger => (icon::CHECK, None),
            _ => (icon::LINK, None),
        };
        section(
            ui,
            sid(&c.name),
            glyph,
            &label_of(&c.name),
            count,
            true,
            |ui| {
                lists::condition_list(ui, env, decl, &c.name);
            },
        );
    }
    for b in &schema.blocks {
        let glyph = match b.ctx {
            march_ir::construct::BlockCtx::Effect => icon::LIGHTNING,
            march_ir::construct::BlockCtx::Trigger => icon::CHECK,
            march_ir::construct::BlockCtx::Modifier => icon::GAUGE,
            march_ir::construct::BlockCtx::Map => icon::LIST_BULLETS,
        };
        section(
            ui,
            sid(&b.name),
            glyph,
            &label_of(&b.name),
            None,
            true,
            |ui| {
                lists::block_list(ui, env, decl, &b.name, None);
            },
        );
    }
    match schema.body {
        BodyCtx::Effect => {
            section(
                ui,
                sid("body"),
                icon::LIGHTNING,
                "Effects",
                None,
                true,
                |ui| {
                    lists::block_list(ui, env, decl, BODY, None);
                },
            );
        }
        BodyCtx::Trigger => {
            section(
                ui,
                sid("body"),
                icon::CHECK,
                "Conditions",
                None,
                true,
                |ui| {
                    lists::block_list(ui, env, decl, BODY, None);
                },
            );
        }
        _ => {}
    }
    for child in &schema.children {
        let kids: Vec<_> = view
            .children
            .iter()
            .filter(|c| c.keyword == child.keyword)
            .collect();
        let title = if child.many {
            format!("{}s", label_of(&child.keyword))
        } else {
            label_of(&child.keyword)
        };
        section(
            ui,
            sid(&format!("child-{}", child.keyword)),
            icon::STACK,
            &title,
            Some(kids.len()),
            true,
            |ui| {
                children_ui(ui, env, decl, &child.keyword, child.many, &kids, depth);
            },
        );
    }
}

fn for_row(
    ui: &mut Ui,
    env: &mut dyn InspectorEnv,
    decl: &DeclPath,
    view: &DeclView,
    schema: &ConstructSchema,
) {
    let pal = Palette::of(ui.visuals());
    let scope = match &schema.for_kind {
        ForKind::Target(t) => t.to_string(),
        _ => view.for_path.first().cloned().unwrap_or_default(),
    };
    let target = view
        .for_target
        .clone()
        .or_else(|| match &schema.for_kind {
            ForKind::Target(_) => view.for_path.first().cloned(),
            _ => None,
        })
        .unwrap_or_default();
    let mut new = None;
    let pick_kind = pick::kind_of_scope(&scope);
    let names = env.pick_names();
    let read_only = actions::refusal(env, decl).is_some();
    let mut ask = false;
    field_row(
        ui,
        "For",
        Some("The scope this runs in, and its target"),
        |ui| {
            chip(ui, &format!("{}  {scope}", icon::GLOBE), true);
            let id = Id::unique(("for-target", decl));
            if let Some(t) = commit_text(ui, id, &target, 70.0, true, "target") {
                new = Some(t);
            }
            match pick_kind {
                Some(k) => {
                    if let Some(name) = pick::value_name(&target, k, &names) {
                        lists::name_chip(ui, &name, &target);
                    }
                    ask = lists::map_button(ui, k, !read_only);
                }
                None => {
                    ui.add_enabled(
                        false,
                        egui::Button::new(RichText::new(icon::MAP_TRIFOLD).size(13.0)),
                    )
                    .on_disabled_hover_text(format!("{scope} is not picked on the map"));
                }
            }
            let _ = pal;
        },
    );
    if ask && let Some(kind) = pick_kind {
        let current = pick::parse_current(&target, kind);
        // `for BEL` (target only): the single path is the target.
        let path_is_target =
            view.for_target.is_none() && matches!(schema.for_kind, ForKind::Target(_));
        actions::request_pick(env, decl, actions::PickAsk { kind, current }, |e| {
            actions::set_for_target_to_pick(e, decl, path_is_target)
        });
        return;
    }
    if let Some(t) = new.filter(|t| !t.trim().is_empty()) {
        // `for BEL` (target only): the single path is the target.
        if view.for_target.is_none() && matches!(schema.for_kind, ForKind::Target(_)) {
            let text = env.text(&decl.file).unwrap_or_default();
            if let Ok(doc) = Doc::parse(&text)
                && let Some(crate::model::source::Node::Decl { decl: d, .. }) = doc.orig_node(decl)
                && let Some(f) = &d.for_clause
                && let Some(last) = f.path.last()
            {
                let op = march_edit::EditOp::ReplaceText {
                    file: decl.file.clone(),
                    start: last.span.start,
                    end: last.span.end,
                    text: t.trim().to_owned(),
                };
                actions::apply(env, decl, op);
            }
        } else {
            actions::set_for_target(env, decl, t.trim());
        }
    }
}

fn is_sprite_field(name: &str) -> bool {
    let n = name.to_lowercase();
    ["icon", "picture", "image", "sprite", "portrait"]
        .iter()
        .any(|k| n.contains(k))
}

fn field_ui(
    ui: &mut Ui,
    env: &mut dyn InspectorEnv,
    decl: &DeclPath,
    view: &DeclView,
    f: &FieldSchema,
) {
    let pal = Palette::of(ui.visuals());
    let kind = kind_of_type(&f.ty);
    let written = view.field(&f.name).map(str::to_owned);
    let default = match &kind {
        // A list default the schema cannot print (`[…]`) is shown empty.
        ValueKind::List(_) => f
            .default
            .clone()
            .filter(|d| crate::model::values::list_items(d).is_some())
            .or_else(|| Some("[]".into())),
        _ => f.default.clone(),
    };
    let shown = written.clone().or(default).unwrap_or_default();
    let sprite_field = kind == ValueKind::Ident && is_sprite_field(&f.name);
    let sprite = sprite_field.then(|| env.sprite(ui.ctx(), &shown)).flatten();
    let mut change: Option<Option<String>> = None;
    let ask = {
        let read_only = actions::refusal(env, decl).is_some();
        let le = ListEnv::new(ui, env, read_only);
        let help = match &f.default {
            Some(d) => format!("{} · default {d}", f.ty),
            None => format!("{} · required", f.ty),
        };
        field_row(ui, &label_of(&f.name), Some(&help), |ui| {
            let size = egui::vec2(30.0, 30.0);
            if let Some(tex) = &sprite {
                ui.add(
                    egui::Image::new(tex)
                        .fit_to_exact_size(size)
                        .corner_radius(pal.radius),
                );
            } else if sprite_field {
                // No image available (no game install): a placeholder.
                let (r, resp) = ui.allocate_exact_size(size, egui::Sense::hover());
                ui.painter().rect(
                    r,
                    pal.radius,
                    pal.field,
                    egui::Stroke::new(1.0, pal.border),
                    egui::StrokeKind::Inside,
                );
                ui.painter().text(
                    r.center(),
                    egui::Align2::CENTER_CENTER,
                    icon::IMAGE,
                    egui::FontId::proportional(16.0),
                    pal.weak,
                );
                resp.on_hover_text("No image: the game install or the mod icon was not found");
            }
            let mut v = shown.clone();
            let id = Id::unique(("field", decl, &f.name));
            let multiline = kind == ValueKind::Text && f.name.to_lowercase().contains("desc");
            if multiline {
                let cur = crate::model::values::display_text(&v, &kind);
                let buf_id = id.with("ml");
                let mut buf = ui
                    .data(|d| d.get_temp::<String>(buf_id))
                    .unwrap_or(cur.clone());
                let r = ui.add(
                    egui::TextEdit::multiline(&mut buf)
                        .desired_rows(2)
                        .desired_width(ui.available_width() - 64.0),
                );
                if r.has_focus() {
                    ui.data_mut(|d| d.insert_temp(buf_id, buf.clone()));
                }
                if r.lost_focus() {
                    ui.data_mut(|d| d.remove::<String>(buf_id));
                    if buf != cur {
                        change = Some(Some(crate::model::values::source_text(&buf, &kind)));
                    }
                }
            } else if sprite_field {
                if let Some(t) = commit_text(ui, id, &v, 190.0, true, "sprite name")
                    && !t.trim().is_empty()
                {
                    change = Some(Some(t.trim().to_owned()));
                }
            } else if value_input(ui, &le, id, &mut v, &kind) {
                change = Some(Some(v));
            }
            if written.is_some() && f.default.is_some() {
                if icon_button(ui, icon::ARROW_COUNTER_CLOCKWISE, "Reset to default").clicked() {
                    change = Some(None);
                }
            } else if written.is_none() {
                ui.label(
                    RichText::new("default")
                        .color(pal.weak)
                        .size(10.5)
                        .italics(),
                );
            }
        });
        le.take_ask()
    };
    match (change, ask) {
        (Some(Some(v)), Some(ask)) => {
            actions::request_pick(env, decl, ask, |e| {
                actions::set_field(e, decl, &f.name, Some(v))
            });
        }
        (Some(c), _) => {
            actions::set_field(env, decl, &f.name, c);
        }
        _ => {}
    }
}

fn children_ui(
    ui: &mut Ui,
    env: &mut dyn InspectorEnv,
    decl: &DeclPath,
    keyword: &str,
    many: bool,
    kids: &[&crate::model::source::ChildView],
    depth: usize,
) {
    let pal = Palette::of(ui.visuals());
    let schemas = env.schemas();
    let child_schema = schemas.get(keyword).cloned();
    let n = kids.len();
    let mut action: Option<(usize, &str)> = None;
    for (i, c) in kids.iter().enumerate() {
        let mut path = decl.clone();
        path.segments.push((c.keyword.clone(), c.segment.clone()));
        let id = Id::unique(("child", &path));
        let mut st = egui::collapsing_header::CollapsingState::load_with_default_open(
            ui.ctx(),
            id,
            depth == 0 && n <= 4,
        );
        card(&pal, pal.surface).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let caret = if st.is_open() {
                    icon::CARET_DOWN
                } else {
                    icon::CARET_RIGHT
                };
                if icon_button(ui, caret, "Expand").clicked() {
                    st.toggle(ui);
                }
                ui.label(
                    RichText::new(keyword_icon(keyword, child_schema.as_ref()))
                        .color(pal.accent)
                        .size(14.0),
                );
                let r = ui.add(
                    egui::Label::new(
                        RichText::new(&c.display)
                            .size(13.5)
                            .strong()
                            .color(pal.text),
                    )
                    .sense(egui::Sense::click()),
                );
                if r.on_hover_text("Click to select").clicked() {
                    action = Some((i, "select"));
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if icon_button(ui, icon::TRASH, "Delete").clicked() {
                        action = Some((i, "delete"));
                    }
                    if i + 1 < n && icon_button(ui, icon::ARROW_DOWN, "Move down").clicked() {
                        action = Some((i, "down"));
                    }
                    if i > 0 && icon_button(ui, icon::ARROW_UP, "Move up").clicked() {
                        action = Some((i, "up"));
                    }
                    if icon_button(ui, icon::ARROW_SQUARE_OUT, "Open in the Inspector").clicked() {
                        action = Some((i, "select"));
                    }
                });
            });
            st.show_body_unindented(ui, |ui| {
                if let (Some(cs), Ok((_, cv))) = (&child_schema, actions::load(env, &path)) {
                    ui.add_space(4.0);
                    if depth < 2 {
                        sections(ui, env, &path, &cv, cs, depth + 1);
                    }
                }
            });
        });
        ui.add_space(3.0);
    }
    if let Some((i, what)) = action {
        let mut path = decl.clone();
        path.segments
            .push((kids[i].keyword.clone(), kids[i].segment.clone()));
        match what {
            "select" => env.select(path),
            "delete" => {
                actions::remove(env, &path);
            }
            "up" => {
                actions::move_child(env, decl, keyword, i, true);
            }
            "down" => {
                actions::move_child(env, decl, keyword, i, false);
            }
            _ => {}
        }
    }
    // A `one` child (a character's general role) is added once.
    if (many || kids.is_empty())
        && widgets::add_button(ui, &format!("Add {}", label_of(keyword).to_lowercase())).clicked()
    {
        actions::add_child(env, decl, keyword);
    }
}

/// `@id`, `@layout`, `@debugOnly`, `@allow(…)`, `@deprecated`.
fn attributes(
    ui: &mut Ui,
    env: &mut dyn InspectorEnv,
    decl: &DeclPath,
    view: &DeclView,
    schema: &ConstructSchema,
) {
    let pal = Palette::of(ui.visuals());
    let mut change: Option<(&str, Option<String>)> = None;
    let count = view.attrs.len();
    section(
        ui,
        Id::unique(("insp-attrs", decl)),
        icon::AT,
        "Attributes",
        Some(count),
        count > 0,
        |ui| {
            let args = |n: &str| view.attr(n).map(|a| a.args.clone().unwrap_or_default());
            if !matches!(
                schema.name,
                NameKind::None | NameKind::Text | NameKind::TextOptional
            ) {
                field_row(
                    ui,
                    "Pinned ID",
                    Some("@id: keep the generated ID (save compatibility)"),
                    |ui| {
                        let cur = args("id").unwrap_or_default();
                        if let Some(v) = commit_text(
                            ui,
                            Id::unique(("attr-id", decl)),
                            &cur,
                            160.0,
                            true,
                            "automatic",
                        ) {
                            change =
                                Some(("id", (!v.trim().is_empty()).then(|| v.trim().to_owned())));
                        }
                    },
                );
            }
            if schema.layout {
                field_row(
                    ui,
                    "Layout",
                    Some("@layout: below: X, rightOf: X, leftOf: X, x:/y:, dx:/dy:"),
                    |ui| {
                        let cur = args("layout").unwrap_or_default();
                        if let Some(v) = commit_text(
                            ui,
                            Id::unique(("attr-layout", decl)),
                            &cur,
                            160.0,
                            true,
                            "automatic",
                        ) {
                            change = Some((
                                "layout",
                                (!v.trim().is_empty()).then(|| v.trim().to_owned()),
                            ));
                        }
                    },
                );
            }
            field_row(
                ui,
                "Debug only",
                Some("@debugOnly: only in --debug builds"),
                |ui| {
                    let mut on = view.attr("debugOnly").is_some();
                    if ui.checkbox(&mut on, "").changed() {
                        change = Some(("debugOnly", on.then(String::new)));
                    }
                },
            );
            field_row(
                ui,
                "Allowed warnings",
                Some("@allow(…): lint names or codes"),
                |ui| {
                    let cur = args("allow").unwrap_or_default();
                    if let Some(v) = commit_text(
                        ui,
                        Id::unique(("attr-allow", decl)),
                        &cur,
                        160.0,
                        true,
                        "none",
                    ) {
                        change =
                            Some(("allow", (!v.trim().is_empty()).then(|| v.trim().to_owned())));
                    }
                },
            );
            for a in &view.attrs {
                if !["id", "layout", "debugOnly", "allow"].contains(&a.name.as_str()) {
                    field_row(ui, &format!("@{}", a.name), None, |ui| {
                        ui.label(
                            RichText::new(a.args.clone().unwrap_or_default())
                                .monospace()
                                .color(pal.weak),
                        );
                    });
                }
            }
        },
    );
    if let Some((name, args)) = change {
        actions::set_attribute(env, decl, name, args);
    }
}

fn advanced(
    state: &mut InspectorState,
    ui: &mut Ui,
    env: &mut dyn InspectorEnv,
    decl: &DeclPath,
    view: &DeclView,
    editable: bool,
) {
    let pal = Palette::of(ui.visuals());
    let mut apply = None;
    section(
        ui,
        Id::unique(("insp-advanced", decl)),
        icon::CODE,
        "Advanced (MARCH)",
        None,
        false,
        |ui| {
            let mut buf = match &state.code {
                Some((p, b)) if p == decl => b.clone(),
                _ => view.text.clone(),
            };
            let err = Doc::parse(&buf).err().map(|e| match e {
                SourceError::Broken(m) => m,
                SourceError::NotFound => String::new(),
            });
            ui.add_enabled_ui(editable, |ui| {
                let rows = buf.lines().count().clamp(4, 24);
                let r = code_editor(
                    ui,
                    Id::unique(("adv-code", decl)),
                    &mut buf,
                    rows,
                    err.as_deref(),
                );
                if r.changed() {
                    state.code = Some((decl.clone(), buf.clone()));
                }
                let dirty = buf != view.text;
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(
                            dirty && err.is_none(),
                            egui::Button::new(format!("{}  Apply", icon::CHECK)),
                        )
                        .clicked()
                    {
                        apply = Some(buf.clone());
                    }
                    if ui.add_enabled(dirty, egui::Button::new("Revert")).clicked() {
                        state.code = None;
                    }
                    if !dirty {
                        ui.label(
                            RichText::new("The whole declaration as MARCH.")
                                .color(pal.weak)
                                .size(11.5),
                        );
                    }
                });
            });
        },
    );
    if let Some(t) = apply
        && actions::replace_decl(env, decl, &t)
    {
        state.code = None;
    }
}
