//! The Hierarchy: declarations grouped by construct keyword (the pack's
//! groups first), functions and classes, tests, then the source files.
//! Search filter, unsaved dots, context menus to create and delete.

use crate::actions::Action;
use crate::icons;
use crate::kit;
use crate::packs::{ChildInfo, StudioPackInfo};
use crate::seams::Workspace;
use egui::{RichText, Ui};
use march_edit::{DeclInfo, DeclPath, EditOp};
use march_map::Map;
use march_studio_inspector::model::state_setup::SetupWorld;
use march_studio_ui::Selection;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Keywords shown under "Functions & classes".
const CODE_KEYWORDS: &[&str] = &[
    "fn", "function", "effect", "trigger", "comptime", "class", "extend",
];
const TEST_KEYWORD: &str = "test";

#[derive(Debug, Clone, PartialEq)]
pub struct HierarchyGroup {
    /// Stable id (the keyword, or `#code` / `#tests`).
    pub id: String,
    pub label: String,
    pub icon: &'static str,
    pub items: Vec<DeclInfo>,
    /// Template for "New …" (pack groups only).
    pub new: Option<(String, String)>,
}

/// "focusTree" → "Focus trees", "spirit" → "Spirits", "ability" → "Abilities".
pub fn humanize(keyword: &str) -> String {
    let mut words = String::new();
    for (i, c) in keyword.chars().enumerate() {
        if c.is_uppercase() && i > 0 {
            words.push(' ');
            words.extend(c.to_lowercase());
        } else if c == '_' {
            words.push(' ');
        } else if i == 0 {
            words.extend(c.to_uppercase());
        } else {
            words.push(c);
        }
    }
    if let Some(stem) = words.strip_suffix('y')
        && !stem.ends_with(['a', 'e', 'i', 'o', 'u'])
    {
        format!("{stem}ies")
    } else if words.ends_with(['s', 'x']) || words.ends_with("ch") || words.ends_with("sh") {
        format!("{words}es")
    } else {
        format!("{words}s")
    }
}

fn matches(d: &DeclInfo, filter: &str) -> bool {
    filter.is_empty() || d.name.to_lowercase().contains(&filter.to_lowercase())
}

/// Groups for the Hierarchy. Pack groups are always present (possibly
/// empty, so they can offer "New …"); the others only when they have items
/// after filtering.
pub fn group_decls(decls: &[DeclInfo], info: &StudioPackInfo, filter: &str) -> Vec<HierarchyGroup> {
    let filter = filter.trim();
    let mut groups: Vec<HierarchyGroup> = info
        .groups
        .iter()
        .map(|g| HierarchyGroup {
            id: g.keyword.to_owned(),
            label: g.label.to_owned(),
            icon: g.icon,
            items: Vec::new(),
            new: Some((g.noun.to_owned(), g.template.to_owned())),
        })
        .collect();
    let mut others: Vec<HierarchyGroup> = Vec::new();
    let mut code = HierarchyGroup {
        id: "#code".into(),
        label: "Functions & classes".into(),
        icon: icons::FUNCTION,
        items: Vec::new(),
        new: None,
    };
    let mut tests = HierarchyGroup {
        id: "#tests".into(),
        label: "Tests".into(),
        icon: icons::FLASK,
        items: Vec::new(),
        new: None,
    };
    for d in decls.iter().filter(|d| matches(d, filter)) {
        let kw = d.keyword.as_str();
        if let Some(g) = groups.iter_mut().find(|g| g.id == kw) {
            g.items.push(d.clone());
        } else if CODE_KEYWORDS.contains(&kw) {
            code.items.push(d.clone());
        } else if kw == TEST_KEYWORD {
            tests.items.push(d.clone());
        } else if let Some(g) = others.iter_mut().find(|g| g.id == kw) {
            g.items.push(d.clone());
        } else {
            others.push(HierarchyGroup {
                id: kw.to_owned(),
                label: humanize(kw),
                icon: icons::CUBE,
                items: vec![d.clone()],
                new: None,
            });
        }
    }
    others.sort_by(|a, b| a.label.cmp(&b.label));
    groups.extend(others);
    groups.extend([code, tests].into_iter().filter(|g| !g.items.is_empty()));
    groups
}

#[derive(Default)]
pub struct HierarchyState {
    pub filter: String,
    collapsed: HashSet<String>,
    /// Top-level declarations shown with their nested ones.
    expanded: HashSet<DeclPath>,
    /// Open lists of the "Map & setup" group (closed by default).
    open_lists: HashSet<&'static str>,
    /// Countries `(tag, name)` and states `(id, name)` of the map, sorted
    /// by name, for the map they were made from (its address).
    lists: Option<MapListCache>,
}

/// Map address, countries `(tag, name)`, states `(id, name)`.
type MapListCache = (usize, Vec<(String, String)>, Vec<(u32, String)>);

/// What the "Map & setup" group lists.
#[derive(Clone, Copy)]
pub struct MapLists<'a> {
    /// The project's game has a map (the group is shown).
    pub shown: bool,
    /// The loaded map.
    pub map: Option<&'a Arc<Map>>,
    pub loading: bool,
    /// The project's state code (new states, changed states).
    pub world: Option<&'a SetupWorld>,
}

impl MapLists<'_> {
    pub const NONE: MapLists<'static> = MapLists {
        shown: false,
        map: None,
        loading: false,
        world: None,
    };
}

/// A row of the States list: id, name, and how the mod changes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StateRow {
    pub id: u32,
    pub name: String,
    pub mark: StateMark,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StateMark {
    Game,
    /// The mod changes the game's state (setup or provinces).
    Changed,
    /// A state the mod adds.
    New,
}

/// The States list: the game's states (`game`, sorted by name), marked
/// when the mod changes them, then the mod's new states.
pub fn state_rows(game: &[(u32, String)], world: Option<&SetupWorld>) -> Vec<StateRow> {
    let mut rows: Vec<StateRow> = game
        .iter()
        .map(|(id, name)| StateRow {
            id: *id,
            name: name.clone(),
            mark: if world.is_some_and(|w| w.is_changed(*id)) {
                StateMark::Changed
            } else {
                StateMark::Game
            },
        })
        .collect();
    if let Some(w) = world {
        let mut new: Vec<StateRow> = w
            .setups
            .new_states
            .iter()
            .filter_map(|n| {
                Some(StateRow {
                    id: w.new_state_id(&n.ident)?,
                    name: n.name.clone().unwrap_or_else(|| n.ident.clone()),
                    mark: StateMark::New,
                })
            })
            .collect();
        new.sort_by_key(|a| a.name.to_lowercase());
        rows.extend(new);
    }
    rows
}

/// Nested declarations by parent.
type Children = HashMap<DeclPath, Vec<DeclInfo>>;

/// "countryLeader" → "Country leader".
pub fn singular(keyword: &str) -> String {
    let mut out = String::new();
    for (i, c) in keyword.chars().enumerate() {
        if i == 0 {
            out.extend(c.to_uppercase());
        } else if c.is_uppercase() {
            out.push(' ');
            out.extend(c.to_lowercase());
        } else if c == '_' {
            out.push(' ');
        } else {
            out.push(c);
        }
    }
    out
}

/// How a nested declaration is shown: its name, or for unnamed ones
/// (character roles) the construct ("Advisor", "Advisor 2").
pub fn child_label(d: &DeclInfo) -> String {
    let seg = d.path.segments.last().map_or("", |s| s.1.as_str());
    if !d.name.is_empty() {
        return match seg.rsplit_once('#') {
            Some((_, n)) => format!("{} ({n})", d.name),
            None => d.name.clone(),
        };
    }
    match seg.strip_prefix('#') {
        Some(n) => format!("{} {n}", singular(&d.keyword)),
        None => singular(&d.keyword),
    }
}

/// A nested declaration matches by name or by its label ("Advisor").
fn child_matches(c: &DeclInfo, filter: &str) -> bool {
    matches(c, filter)
        || child_label(c)
            .to_lowercase()
            .contains(&filter.to_lowercase())
}

/// The icon of a nested declaration.
pub fn child_icon(keyword: &str) -> &'static str {
    match keyword {
        "focus" => icons::TARGET,
        "option" => icons::LIST_DASHES,
        "decision" => icons::GAVEL,
        "countryLeader" => icons::CROWN,
        "advisor" => icons::IDENTIFICATION_BADGE,
        "corpsCommander" | "fieldMarshal" => icons::SHIELD_STAR,
        "navyLeader" => icons::ANCHOR,
        "expect" => icons::CHECK,
        _ => icons::DOT,
    }
}

fn new_decl_file(group: &HierarchyGroup, ws: &Workspace) -> PathBuf {
    if let Some(first) = group.items.first() {
        return first.path.file.clone();
    }
    let main = Path::new("src/main.march");
    if ws.document(main).is_some() {
        return main.to_owned();
    }
    ws.documents()
        .next()
        .map_or_else(|| main.to_owned(), |d| d.path.clone())
}

fn file_dirty(ws: &Workspace, file: &Path) -> bool {
    ws.document(file).is_some_and(|d| d.dirty)
}

pub fn ui(
    ui: &mut Ui,
    st: &mut HierarchyState,
    ws: &Workspace,
    selection: &Selection,
    info: &StudioPackInfo,
    map: MapLists<'_>,
    actions: &mut Vec<Action>,
) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(icons::MAGNIFYING_GLASS).color(kit::weak(ui)));
        ui.add(
            egui::TextEdit::singleline(&mut st.filter)
                .hint_text("Filter by name")
                .desired_width(f32::INFINITY),
        );
    });
    ui.add_space(4.0);
    let all = ws.decls();
    // Top-level declarations of the project's own files go in the groups;
    // nested ones (focuses, options, roles) are listed under their parent
    // (expandable); library declarations are listed read-only at the end.
    let filter = st.filter.trim().to_owned();
    let mut children = Children::new();
    for d in all.iter().filter(|d| d.path.segments.len() == 2) {
        let parent = DeclPath {
            file: d.path.file.clone(),
            segments: d.path.segments[..1].to_vec(),
        };
        children.entry(parent).or_default().push(d.clone());
    }
    let (own, libs): (Vec<DeclInfo>, Vec<DeclInfo>) = all
        .into_iter()
        .filter(|d| d.path.segments.len() == 1)
        .partition(|d| ws.document(&d.path.file).is_some());
    // A filter also finds nested declarations: their parent is listed
    // (expanded, with only the matches).
    let own: Vec<DeclInfo> = own
        .into_iter()
        .filter(|d| {
            matches(d, &filter)
                || children
                    .get(&d.path)
                    .is_some_and(|k| k.iter().any(|c| child_matches(c, &filter)))
        })
        .collect();
    let mut groups = group_decls(&own, info, "");
    let libs: Vec<DeclInfo> = libs
        .into_iter()
        .filter(|d| matches(d, st.filter.trim()))
        .collect();
    if !libs.is_empty() {
        groups.push(HierarchyGroup {
            id: "#libraries".into(),
            label: "Libraries".into(),
            icon: icons::PACKAGE,
            items: libs,
            new: None,
        });
    }
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            if map.shown {
                map_group_ui(ui, st, selection, map, info.setup_keyword, actions);
            }
            for group in &groups {
                group_ui(
                    ui,
                    st,
                    ws,
                    selection,
                    group,
                    &children,
                    info.children,
                    actions,
                );
            }
            files_ui(ui, st, ws, selection, actions);
        });
}

fn header(
    ui: &mut Ui,
    st: &mut HierarchyState,
    id: &str,
    icon: &str,
    label: &str,
    count: Option<usize>,
) -> egui::Response {
    let open = !st.collapsed.contains(id) || !st.filter.trim().is_empty();
    let caret = if open {
        icons::CARET_DOWN
    } else {
        icons::CARET_RIGHT
    };
    let resp = kit::list_row(
        ui,
        0.0,
        false,
        caret,
        &format!("{icon}  {label}"),
        count.map(|c| c.to_string()).as_deref(),
        false,
    );
    if resp.clicked() && !st.collapsed.remove(id) {
        st.collapsed.insert(id.to_owned());
    }
    resp
}

#[allow(clippy::too_many_arguments)]
fn group_ui(
    ui: &mut Ui,
    st: &mut HierarchyState,
    ws: &Workspace,
    selection: &Selection,
    group: &HierarchyGroup,
    children: &Children,
    child_kinds: &[ChildInfo],
    actions: &mut Vec<Action>,
) {
    let resp = header(
        ui,
        st,
        &group.id,
        group.icon,
        &group.label,
        Some(group.items.len()),
    );
    let new = group.new.as_ref().map(|(noun, template)| Action::NewDecl {
        keyword: group.id.clone(),
        noun: noun.clone(),
        template: template.clone(),
        file: new_decl_file(group, ws),
    });
    if let Some(new) = &new {
        resp.context_menu(|ui| {
            if ui
                .button(format!(
                    "{}  New {}…",
                    icons::PLUS,
                    group.new.as_ref().unwrap().0
                ))
                .clicked()
            {
                actions.push(new.clone());
            }
        });
    }
    let open = !st.collapsed.contains(&group.id) || !st.filter.trim().is_empty();
    if !open {
        return;
    }
    if group.items.is_empty() {
        if let (Some(new), Some((noun, _))) = (new, &group.new)
            && st.filter.trim().is_empty()
        {
            // Two lines, each cut with an ellipsis in narrow panels (the
            // same height at every width, so rows below never jump).
            ui.horizontal(|ui| {
                ui.add_space(30.0);
                ui.add(
                    egui::Label::new(
                        RichText::new(format!("No {} yet", group.label.to_lowercase()))
                            .color(kit::weak(ui)),
                    )
                    .truncate(),
                );
            });
            ui.horizontal(|ui| {
                ui.add_space(30.0);
                let text = format!("{} New {noun}", icons::PLUS);
                let colour = ui.visuals().hyperlink_color;
                let link = ui
                    .add(
                        egui::Label::new(RichText::new(&text).color(colour))
                            .truncate()
                            .sense(egui::Sense::click()),
                    )
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text(format!("New {noun}"));
                if link.clicked() {
                    actions.push(new);
                }
            });
        }
        return;
    }
    for d in &group.items {
        let selected = *selection == Selection::Decl(d.path.clone());
        let name = if d.name.is_empty() {
            "(unnamed)"
        } else {
            &d.name
        };
        let kids = children.get(&d.path).map_or(&[][..], Vec::as_slice);
        // "+ New decision" under a decision category.
        let new_child = child_kinds
            .iter()
            .find(|c| c.parent == d.keyword && !d.read_only)
            .map(|c| Action::NewChild {
                parent: d.path.clone(),
                keyword: c.keyword.to_owned(),
                noun: c.noun.to_owned(),
                template: c.template.to_owned(),
            });
        let child_noun = child_kinds
            .iter()
            .find(|c| c.parent == d.keyword)
            .map_or("", |c| c.noun);
        let expandable = !kids.is_empty() || new_child.is_some();
        let filter = st.filter.trim().to_owned();
        let selected_inside = matches!(selection, Selection::Decl(s)
            if s.file == d.path.file && s.segments.len() > 1 && s.segments[0] == d.path.segments[0]);
        let open = expandable
            && (st.expanded.contains(&d.path)
                || selected_inside
                || (!filter.is_empty() && !matches(d, &filter)));
        let r = kit::list_row(
            ui,
            18.0,
            selected,
            group.icon,
            name,
            (!kids.is_empty())
                .then(|| kids.len().to_string())
                .as_deref(),
            file_dirty(ws, &d.path.file),
        );
        // Expand caret in the indent, left of the icon.
        let caret_rect = egui::Rect::from_center_size(
            egui::pos2(r.rect.left() + 14.0, r.rect.center().y),
            egui::vec2(18.0, r.rect.height()),
        );
        if expandable {
            let colour = if caret_rect.contains(ui.ctx().pointer_hover_pos().unwrap_or_default()) {
                ui.visuals().strong_text_color()
            } else {
                kit::weak(ui)
            };
            ui.painter().text(
                caret_rect.center(),
                egui::Align2::CENTER_CENTER,
                if open {
                    icons::CARET_DOWN
                } else {
                    icons::CARET_RIGHT
                },
                egui::FontId::proportional(11.0),
                colour,
            );
        }
        let on_caret = r
            .interact_pointer_pos()
            .is_some_and(|p| caret_rect.contains(p));
        let r = r.on_hover_text(format!(
            "{} {}\n{}{}",
            d.keyword,
            d.name,
            d.path.file.display(),
            if d.read_only {
                "\nGenerated: read-only"
            } else {
                ""
            }
        ));
        if r.clicked() && on_caret && expandable {
            if open {
                st.expanded.remove(&d.path);
                if selected_inside {
                    // Collapsing hides the selection: select the parent.
                    actions.push(Action::Select(Selection::Decl(d.path.clone())));
                }
            } else {
                st.expanded.insert(d.path.clone());
            }
        } else if r.clicked() {
            actions.push(Action::Select(Selection::Decl(d.path.clone())));
        }
        if r.double_clicked() && !on_caret {
            actions.push(Action::OpenDecl(d.path.clone()));
        }
        let decl_menu = |ui: &mut Ui, d: &DeclInfo, actions: &mut Vec<Action>| {
            if ui
                .button(format!("{}  Open", icons::ARROW_SQUARE_OUT))
                .clicked()
            {
                actions.push(Action::OpenDecl(d.path.clone()));
            }
            if ui
                .button(format!("{}  Show code", icons::FILE_CODE))
                .clicked()
            {
                actions.push(Action::GoTo {
                    file: d.path.file.clone(),
                    offset: d.span.start,
                });
            }
        };
        if open {
            for c in kids
                .iter()
                .filter(|c| filter.is_empty() || matches(d, &filter) || child_matches(c, &filter))
            {
                let r = kit::list_row(
                    ui,
                    40.0,
                    *selection == Selection::Decl(c.path.clone()),
                    child_icon(&c.keyword),
                    &child_label(c),
                    None,
                    false,
                );
                let r = r.on_hover_text(format!(
                    "{} {}",
                    c.keyword,
                    if c.name.is_empty() { "" } else { &c.name }
                ));
                if r.clicked() {
                    actions.push(Action::Select(Selection::Decl(c.path.clone())));
                }
                if r.double_clicked() {
                    actions.push(Action::OpenDecl(c.path.clone()));
                }
                r.context_menu(|ui| {
                    decl_menu(ui, c, actions);
                    ui.separator();
                    if ui
                        .add_enabled(
                            !c.read_only,
                            egui::Button::new(format!("{}  Delete", icons::X_CIRCLE)),
                        )
                        .clicked()
                    {
                        actions.push(Action::Edit(EditOp::RemoveDecl {
                            decl: c.path.clone(),
                        }));
                    }
                });
            }
            if let Some(new) = &new_child
                && filter.is_empty()
            {
                ui.horizontal(|ui| {
                    ui.add_space(44.0);
                    if ui
                        .link(
                            RichText::new(format!("{} New {child_noun}", icons::PLUS))
                                .color(kit::weak(ui)),
                        )
                        .clicked()
                    {
                        actions.push(new.clone());
                    }
                });
            }
        }
        r.context_menu(|ui| {
            if ui
                .button(format!("{}  Open", icons::ARROW_SQUARE_OUT))
                .clicked()
            {
                actions.push(Action::OpenDecl(d.path.clone()));
            }
            if ui
                .button(format!("{}  Show code", icons::FILE_CODE))
                .clicked()
            {
                actions.push(Action::GoTo {
                    file: d.path.file.clone(),
                    offset: d.span.start,
                });
            }
            if let Some(new) = &new
                && ui
                    .button(format!(
                        "{}  New {}…",
                        icons::PLUS,
                        group.new.as_ref().unwrap().0
                    ))
                    .clicked()
            {
                actions.push(new.clone());
            }
            if let Some(new) = &new_child
                && ui
                    .button(format!("{}  New {child_noun}…", icons::PLUS))
                    .clicked()
            {
                actions.push(new.clone());
            }
            ui.separator();
            let delete = ui.add_enabled(
                !d.read_only,
                egui::Button::new(format!("{}  Delete", icons::X_CIRCLE)),
            );
            if delete.clicked() {
                actions.push(Action::Edit(EditOp::RemoveDecl {
                    decl: d.path.clone(),
                }));
            }
        });
    }
}

/// "Map & setup": the Map tab, then the game's countries and states
/// (click selects, double-click shows it on the map, a country's context
/// menu edits its starting position when the game has them).
fn map_group_ui(
    ui: &mut Ui,
    st: &mut HierarchyState,
    selection: &Selection,
    map: MapLists<'_>,
    setup_keyword: &str,
    actions: &mut Vec<Action>,
) {
    const ID: &str = "#map";
    header(ui, st, ID, icons::MAP_TRIFOLD, "Map & setup", None);
    let filter = st.filter.trim().to_lowercase();
    if st.collapsed.contains(ID) && filter.is_empty() {
        return;
    }
    if let Some(m) = map.map {
        let key = Arc::as_ptr(m) as usize;
        if st.lists.as_ref().is_none_or(|(k, _, _)| *k != key) {
            let mut countries: Vec<(String, String)> = m
                .countries()
                .map(|c| {
                    let name = if c.name.is_empty() { &c.tag } else { &c.name };
                    (c.tag.clone(), name.clone())
                })
                .collect();
            countries.sort_by_key(|c| c.1.to_lowercase());
            let mut states: Vec<(u32, String)> =
                m.states().map(|s| (s.id, s.name.clone())).collect();
            states.sort_by(|a, b| {
                a.1.to_lowercase()
                    .cmp(&b.1.to_lowercase())
                    .then(a.0.cmp(&b.0))
            });
            st.lists = Some((key, countries, states));
        }
    }
    let badge = if map.loading {
        Some("loading…")
    } else {
        None
    };
    let r = kit::list_row(ui, 18.0, false, icons::MAP_TRIFOLD, "Map", badge, false)
        .on_hover_text("Open the game map");
    if r.clicked() || r.double_clicked() {
        actions.push(Action::OpenMap);
    }
    let Some((_, countries, states)) = map.map.and(st.lists.as_ref()) else {
        return;
    };
    let matches = |words: [&str; 2]| {
        filter.is_empty() || words.iter().any(|w| w.to_lowercase().contains(&filter))
    };
    let countries: Vec<&(String, String)> =
        countries.iter().filter(|(t, n)| matches([t, n])).collect();
    let states: Vec<(StateRow, String)> = state_rows(states, map.world)
        .into_iter()
        .map(|r| {
            let badge = match r.mark {
                StateMark::Game => r.id.to_string(),
                StateMark::Changed => format!("{} · changed", r.id),
                StateMark::New => format!("{} · new", r.id),
            };
            (r, badge)
        })
        .filter(|(r, badge)| matches([&r.name, badge]))
        .collect();
    let mut toggle = None;
    for (list, icon, label, count) in [
        ("countries", icons::FLAG, "Countries", countries.len()),
        ("states", icons::SQUARES_FOUR, "States", states.len()),
    ] {
        let open = st.open_lists.contains(list) || (!filter.is_empty() && count > 0);
        let caret = if open {
            icons::CARET_DOWN
        } else {
            icons::CARET_RIGHT
        };
        let r = kit::list_row(
            ui,
            18.0,
            false,
            icon,
            label,
            Some(&count.to_string()),
            false,
        );
        let caret_rect = egui::Rect::from_center_size(
            egui::pos2(r.rect.left() + 14.0, r.rect.center().y),
            egui::vec2(18.0, r.rect.height()),
        );
        ui.painter().text(
            caret_rect.center(),
            egui::Align2::CENTER_CENTER,
            caret,
            egui::FontId::proportional(11.0),
            kit::weak(ui),
        );
        if r.clicked() {
            toggle = Some(list);
        }
        if !open {
            continue;
        }
        if list == "countries" {
            for (tag, name) in &countries {
                let sel = Selection::Country(tag.clone());
                let r = kit::list_row(
                    ui,
                    40.0,
                    *selection == sel,
                    icons::FLAG,
                    name,
                    Some(tag),
                    false,
                )
                .on_hover_text(format!(
                    "{name} ({tag}): double-click to show it on the map"
                ));
                if !setup_keyword.is_empty() {
                    r.context_menu(|ui| {
                        if ui
                            .button(format!("{}  Edit starting position", icons::FLAG_BANNER))
                            .clicked()
                        {
                            actions.push(Action::EditSetup(tag.clone()));
                            ui.close();
                        }
                        if ui
                            .button(format!("{}  Show on map", icons::MAP_PIN))
                            .clicked()
                        {
                            actions.push(Action::ShowOnMap(sel.clone()));
                            ui.close();
                        }
                    });
                }
                if r.double_clicked() {
                    actions.push(Action::ShowOnMap(sel));
                } else if r.clicked() {
                    actions.push(Action::Select(sel));
                }
            }
        } else {
            for (row, badge) in &states {
                let id = row.id;
                let sel = Selection::State(id);
                let r = kit::list_row(
                    ui,
                    40.0,
                    *selection == sel,
                    icons::SQUARES_FOUR,
                    &row.name,
                    Some(badge),
                    row.mark != StateMark::Game,
                )
                .on_hover_text(match row.mark {
                    StateMark::New => {
                        format!(
                            "New state {id}, added by the mod: double-click to show it on the map"
                        )
                    }
                    StateMark::Changed => format!(
                        "State {id}, changed by the mod: double-click to show it on the map"
                    ),
                    StateMark::Game => format!("State {id}: double-click to show it on the map"),
                });
                if r.double_clicked() {
                    actions.push(Action::ShowOnMap(sel));
                } else if r.clicked() {
                    actions.push(Action::Select(sel));
                }
            }
        }
    }
    if let Some(list) = toggle
        && !st.open_lists.remove(list)
    {
        st.open_lists.insert(list);
    }
    ui.add_space(6.0);
}

fn files_ui(
    ui: &mut Ui,
    st: &mut HierarchyState,
    ws: &Workspace,
    selection: &Selection,
    actions: &mut Vec<Action>,
) {
    let filter = st.filter.trim().to_lowercase();
    let mut files: Vec<(PathBuf, bool)> = ws
        .documents()
        .filter(|d| filter.is_empty() || d.path.to_string_lossy().to_lowercase().contains(&filter))
        .map(|d| (d.path.clone(), d.dirty))
        .collect();
    files.sort();
    if files.is_empty() {
        return;
    }
    ui.add_space(6.0);
    header(
        ui,
        st,
        "#files",
        icons::FOLDER_SIMPLE,
        "Source files",
        Some(files.len()),
    );
    if st.collapsed.contains("#files") && filter.is_empty() {
        return;
    }
    for (file, dirty) in files {
        let selected = *selection == Selection::File(file.clone());
        let r = kit::list_row(
            ui,
            18.0,
            selected,
            icons::FILE_CODE,
            &file.to_string_lossy().replace('\\', "/"),
            None,
            dirty,
        );
        if r.clicked() {
            actions.push(Action::Select(Selection::File(file.clone())));
        }
        if r.double_clicked() {
            actions.push(Action::Open(crate::layout::SceneTab::code(&file)));
        }
        r.context_menu(|ui| {
            if ui
                .button(format!("{}  Open", icons::ARROW_SQUARE_OUT))
                .clicked()
            {
                actions.push(Action::Open(crate::layout::SceneTab::code(&file)));
            }
            if ui
                .add_enabled(
                    dirty,
                    egui::Button::new(format!("{}  Save", icons::FLOPPY_DISK)),
                )
                .clicked()
            {
                actions.push(Action::Save(file.clone()));
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packs::GroupInfo;
    use march_diagnostics::{FileId, Span};
    use march_edit::DeclPath;

    fn decl(kw: &str, name: &str) -> DeclInfo {
        DeclInfo {
            path: DeclPath {
                file: "a.march".into(),
                segments: vec![(kw.into(), name.into())],
            },
            keyword: kw.into(),
            name: name.into(),
            span: Span::new(FileId(0), 0, 0),
            generated_id: None,
            read_only: false,
        }
    }

    fn summary(groups: &[HierarchyGroup]) -> Vec<(String, Vec<String>)> {
        groups
            .iter()
            .map(|g| {
                (
                    g.label.clone(),
                    g.items.iter().map(|d| d.name.clone()).collect(),
                )
            })
            .collect()
    }

    #[test]
    fn hierarchy_groups_by_keyword_with_filter() {
        const GROUPS: &[GroupInfo] = &[
            GroupInfo {
                keyword: "focusTree",
                label: "Focus trees",
                noun: "focus tree",
                icon: icons::TREE_STRUCTURE,
                template: "",
            },
            GroupInfo {
                keyword: "event",
                label: "Events",
                noun: "event",
                icon: icons::NEWSPAPER,
                template: "",
            },
        ];
        let info = &StudioPackInfo {
            groups: GROUPS,
            ..StudioPackInfo::GENERIC
        };
        let decls = [
            decl("event", "Crisis"),
            decl("fn", "helper"),
            decl("focusTree", "Belgium"),
            decl("idea", "Neutrality"),
            decl("test", "Works"),
            decl("event", "Peace"),
            decl("decisionCategory", "Politics"),
        ];
        let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        assert_eq!(
            summary(&group_decls(&decls, info, "")),
            [
                ("Focus trees".to_owned(), s(&["Belgium"])),
                ("Events".to_owned(), s(&["Crisis", "Peace"])),
                ("Decision categories".to_owned(), s(&["Politics"])),
                ("Ideas".to_owned(), s(&["Neutrality"])),
                ("Functions & classes".to_owned(), s(&["helper"])),
                ("Tests".to_owned(), s(&["Works"])),
            ]
        );
        assert_eq!(
            summary(&group_decls(&decls, info, "PEA")),
            [
                ("Focus trees".to_owned(), s(&[])),
                ("Events".to_owned(), s(&["Peace"])),
            ]
        );
    }

    #[test]
    fn humanize_pluralises_keywords() {
        assert_eq!(humanize("focusTree"), "Focus trees");
        assert_eq!(humanize("ability"), "Abilities");
        assert_eq!(humanize("key"), "Keys");
        assert_eq!(humanize("branch"), "Branches");
        assert_eq!(humanize("national_spirit"), "National spirits");
    }
}
