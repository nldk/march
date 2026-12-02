//! The country setup editor: a header (flag, name, tag, bookmark and DLC
//! preview switches), tabs like the game's country screens, and in every
//! tab the game's value of each field with the mod's change marked (gold
//! dot, "game: X", "↺ Reset to game").
//!
//! Every frame reads the setup from the document text and the game's start
//! from the pack's reader (cached per bookmark and DLC set); every gesture
//! becomes one `EditOp` (see `ops`), applied through the host after
//! drawing. Edits at the first bookmark go to the setup's top level, at a
//! later bookmark into its `at <date> { … }` block.

use crate::effective::{self, CarryNote, Value};
use crate::fields::{self, Field};
use crate::host::SetupHost;
use crate::model::{Entry, ReadError, SetupModel};
use crate::ops::{self, Step, Where};
use crate::popularity::{self, Shares};
use crate::widgets::{self as w, ChipOut, GOLD, Mark};
use egui::{
    Align, Color32, CornerRadius, Id, Layout, Rect, RichText, Sense, Stroke, StrokeKind, Ui,
    WidgetInfo, pos2, vec2,
};
use march_edit::{DeclPath, EditOp};
use march_gamepack::GameObject;
use march_gamepack::start::{Bookmark, CountryStart, Date, DlcSet, StartData};
use march_pdx::PdxNode;
use march_studio_army::ArmyView;
use march_studio_ui::places::PlaceLookup;
use march_studio_ui::{PickKind, PickRequest, Picked, icons as icon, widgets as uw};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

/// The editor's tabs, in the mockup's order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tab {
    #[default]
    Overview,
    Politics,
    Spirits,
    Research,
    Diplomacy,
    Army,
    Flags,
}

impl Tab {
    pub const ALL: [Tab; 7] = [
        Tab::Overview,
        Tab::Politics,
        Tab::Spirits,
        Tab::Research,
        Tab::Diplomacy,
        Tab::Army,
        Tab::Flags,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Tab::Overview => "Overview",
            Tab::Politics => "Politics",
            Tab::Spirits => "Spirits",
            Tab::Research => "Research",
            Tab::Diplomacy => "Diplomacy",
            Tab::Army => "Army",
            Tab::Flags => "Flags & variables",
        }
    }

    /// The fields shown in this tab.
    pub fn fields(self) -> &'static [Field] {
        match self {
            Tab::Overview => &[
                Field::Capital,
                Field::Stability,
                Field::WarSupport,
                Field::ResearchSlots,
                Field::Convoys,
            ],
            Tab::Politics => &[
                Field::Ruling,
                Field::Popularity,
                Field::ElectionFrequency,
                Field::LastElection,
                Field::ElectionsAllowed,
                Field::Leader,
                Field::Recruit,
            ],
            Tab::Spirits => &[Field::Spirits],
            Tab::Research => &[Field::Research],
            Tab::Diplomacy => &[
                Field::Guarantees,
                Field::Puppets,
                Field::FactionName,
                Field::FactionMembers,
                Field::Opinions,
            ],
            Tab::Army => &[],
            Tab::Flags => &[Field::Flags, Field::Variables],
        }
    }
}

/// The game's start as the pack reads it, cached.
struct GameCache {
    start: Arc<dyn StartData>,
    bookmarks: Vec<Bookmark>,
    dlcs: Vec<String>,
    tag: String,
    nodes: Option<Arc<Vec<PdxNode>>>,
    reads: HashMap<(Date, Vec<String>), Arc<CountryStart>>,
}

impl GameCache {
    fn read(&mut self, at: Date, dlc: &DlcSet) -> Option<Arc<CountryStart>> {
        let nodes = self.nodes.clone()?;
        let key = (at, dlc.0.iter().cloned().collect());
        let start = &self.start;
        Some(
            self.reads
                .entry(key)
                .or_insert_with(|| Arc::new(start.read_country(&nodes, at, dlc)))
                .clone(),
        )
    }
}

/// What one frame asks for, done after drawing.
#[derive(Default)]
struct Out {
    ops: Vec<EditOp>,
    picks: Vec<PickRequest>,
    go_to: Option<(PathBuf, u32)>,
    bookmark: Option<usize>,
}

/// Everything a tab reads this frame.
struct Frame<'a> {
    text: &'a str,
    m: &'a SetupModel,
    game: &'a CountryStart,
    eff: &'a CountryStart,
    date: Date,
    dlc: &'a DlcSet,
    /// Where edits go.
    to: Where,
    /// The game's start (the first bookmark).
    first: Date,
    names: &'a Names,
}

/// One field's state for its row.
struct FieldView {
    changed: bool,
    game: Value,
    value: Value,
    /// The MARCH code that changes it, and where.
    code: Option<(String, u32)>,
}

/// Display names of countries, states, spirits, characters, techs.
#[derive(Default)]
struct Names {
    places: PlaceLookup,
    countries: HashMap<String, String>,
    states: HashMap<u32, String>,
    ideas: HashMap<String, String>,
    techs: HashMap<String, String>,
    mod_spirits: BTreeMap<String, ModSpirit>,
    characters: BTreeMap<String, ModCharacter>,
}

/// One of the mod's spirits (`spirit WarEconomy { … }`).
#[derive(Debug, Clone, Default)]
struct ModSpirit {
    name: String,
    /// Lines of its modifiers block.
    modifiers: Vec<String>,
}

/// One of the mod's characters of this country.
#[derive(Debug, Clone, Default)]
struct ModCharacter {
    name: String,
    portrait: Option<String>,
}

impl Names {
    fn country(&self, tag: &str) -> String {
        self.places
            .country_name(tag)
            .or_else(|| self.countries.get(tag).cloned())
            .unwrap_or_else(|| tag.to_owned())
    }
    fn state(&self, id: u32) -> String {
        self.places
            .state_name(id)
            .or_else(|| self.states.get(&id).cloned())
            .unwrap_or_else(|| format!("State {id}"))
    }
    fn spirit(&self, id: &str) -> String {
        self.mod_spirits
            .get(id)
            .map(|s| s.name.clone())
            .or_else(|| self.ideas.get(id).cloned())
            .unwrap_or_else(|| humanize(id))
    }
    fn character(&self, id: &str) -> String {
        self.characters
            .get(id)
            .map(|c| c.name.clone())
            .unwrap_or_else(|| person_name(id))
    }
    fn tech(&self, id: &str) -> String {
        self.techs.get(id).cloned().unwrap_or_else(|| humanize(id))
    }
}

/// `infantry_weapons1` → "Infantry weapons 1", `HubertPierlot` →
/// "Hubert Pierlot"; names already spelled out stay.
pub fn humanize(id: &str) -> String {
    let id = fields::item_id(id);
    let mut out = String::new();
    let mut prev: Option<char> = None;
    for c in id.chars() {
        let sep = c == '_';
        let boundary = prev.is_some_and(|p| {
            (c.is_uppercase() && p.is_lowercase()) || (c.is_ascii_digit() && p.is_alphabetic())
        });
        if sep {
            out.push(' ');
        } else {
            if boundary {
                out.push(' ');
            }
            if out.is_empty() {
                out.extend(c.to_uppercase());
            } else if prev.is_some_and(|p| p.is_lowercase()) && c.is_uppercase() {
                out.extend(c.to_lowercase());
            } else {
                out.push(c);
            }
        }
        prev = Some(c);
    }
    if id.chars().any(char::is_lowercase) && id.chars().any(char::is_uppercase) && !id.contains('_')
    {
        // CamelCase names keep their capitals (`Hubert Pierlot`).
        let mut out = String::new();
        let mut prev: Option<char> = None;
        for c in id.chars() {
            if prev.is_some_and(|p| p.is_lowercase() && c.is_uppercase()) {
                out.push(' ');
            }
            out.push(c);
            prev = Some(c);
        }
        return out;
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A game character's id as a name: `BEL_leopold_iii` → "Leopold III"
/// (the country prefix dropped, words capitalised, Roman numerals upper
/// case).
pub fn person_name(id: &str) -> String {
    let id = fields::item_id(id);
    let rest = match id.split_once('_') {
        Some((tag, rest))
            if tag.len() == 3
                && tag
                    .chars()
                    .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit()) =>
        {
            rest
        }
        _ => id,
    };
    if !rest.contains('_') {
        return humanize(rest);
    }
    const ROMAN: [&str; 8] = ["i", "ii", "iii", "iv", "v", "vi", "vii", "viii"];
    rest.split('_')
        .filter(|w| !w.is_empty())
        .map(|w| {
            if ROMAN.contains(&w) {
                w.to_uppercase()
            } else {
                let mut c = w.chars();
                c.next()
                    .map(|f| f.to_uppercase().chain(c).collect())
                    .unwrap_or_default()
            }
        })
        .collect::<Vec<String>>()
        .join(" ")
}

/// A string field of a declaration's text (`name = "War Economy"`).
fn string_field(text: &str, key: &str) -> Option<String> {
    for line in text.lines() {
        let l = line.trim();
        if let Some(rest) = l.strip_prefix(key) {
            let rest = rest.trim_start();
            if let Some(v) = rest.strip_prefix('=') {
                let v = v.trim();
                if let Some(s) = v.strip_prefix('"') {
                    return s.split('"').next().map(str::to_owned);
                }
                return v.split_whitespace().next().map(str::to_owned);
            }
        }
    }
    None
}

/// The lines of block `name { … }` in a declaration's text.
fn block_lines(text: &str, name: &str) -> Vec<String> {
    let Some(at) = text.find(&format!("{name} {{")) else {
        return Vec::new();
    };
    let body = &text[at..];
    let Some(open) = body.find('{') else {
        return Vec::new();
    };
    let mut depth = 0;
    let mut end = body.len();
    for (i, c) in body.char_indices().skip(open) {
        match c {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    end = i;
                    break;
                }
            }
            _ => {}
        }
    }
    body[open + 1..end]
        .split(['\n', ';'])
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(str::to_owned)
        .collect()
}

/// Colours for the popularity bar: the usual colours of the common
/// ideologies, else a muted palette by position.
fn ideology_color(id: &str, i: usize) -> Color32 {
    match id {
        "democratic" => Color32::from_rgb(0x3f, 0x6f, 0xb5),
        "fascism" => Color32::from_rgb(0x7a, 0x52, 0x2e),
        "communism" => Color32::from_rgb(0xb0, 0x30, 0x30),
        "neutrality" => Color32::from_rgb(0x7a, 0x7a, 0x6a),
        _ => [
            Color32::from_rgb(0x5d, 0x8a, 0x4e),
            Color32::from_rgb(0x7d, 0x5a, 0x9a),
            Color32::from_rgb(0x3e, 0x8a, 0x8a),
            Color32::from_rgb(0x9a, 0x8a, 0x3e),
        ][i % 4],
    }
}

pub struct CountrySetupView {
    pub decl: DeclPath,
    pub tab: Tab,
    /// Index into the bookmarks (0: the game's start).
    pub bookmark: usize,
    /// `None`: a player with every DLC.
    pub dlc: Option<DlcSet>,
    cache: Option<GameCache>,
    buffers: HashMap<String, String>,
    research_search: String,
    open_groups: HashSet<String>,
    /// The popularity bar while a split is dragged.
    pop_drag: Option<Shares>,
    army: Option<ArmyView>,
    /// Flag sprite names by tag (looked up once).
    flag_names: HashMap<String, Option<String>>,
}

impl CountrySetupView {
    pub fn new(decl: DeclPath) -> Self {
        CountrySetupView {
            decl,
            tab: Tab::Overview,
            bookmark: 0,
            dlc: None,
            cache: None,
            buffers: HashMap::new(),
            research_search: String::new(),
            open_groups: HashSet::new(),
            pop_drag: None,
            army: None,
            flag_names: HashMap::new(),
        }
    }

    fn id(&self) -> Id {
        Id::unique(("march-studio-setup", &self.decl))
    }

    /// The country's tag.
    pub fn tag(&self) -> &str {
        self.decl.segments.first().map_or("", |s| s.1.as_str())
    }

    /// The previewed DLC set.
    fn dlc_set(&self) -> DlcSet {
        match (&self.dlc, &self.cache) {
            (Some(d), _) => d.clone(),
            (None, Some(c)) => DlcSet::all(&c.dlcs),
            (None, None) => DlcSet::none(),
        }
    }

    fn flag(
        &mut self,
        ui: &Ui,
        host: &mut dyn SetupHost,
        tag: &str,
    ) -> Option<egui::TextureHandle> {
        let name = match self.flag_names.get(tag) {
            Some(n) => n.clone(),
            None => {
                let install = host.install();
                let n = host
                    .pack()
                    .and_then(|p| p.visuals())
                    .and_then(|v| v.country_flag(tag, install.as_deref()));
                self.flag_names.insert(tag.to_owned(), n.clone());
                n
            }
        };
        host.sprite(ui.ctx(), &name?)
    }

    /// Refreshes the cache of the game's start (a new install or reader).
    fn game(&mut self, host: &mut dyn SetupHost) -> Option<&mut GameCache> {
        let start = host.start_data()?;
        let tag = self.tag().to_owned();
        let stale = self
            .cache
            .as_ref()
            .is_none_or(|c| !Arc::ptr_eq(&c.start, &start) || c.tag != tag);
        if stale {
            let mut bookmarks = start.bookmarks();
            bookmarks.sort_by_key(|b| b.date);
            let nodes = start.country_file(&tag).and_then(|f| host.game_nodes(&f));
            self.cache = Some(GameCache {
                dlcs: start.dlcs(),
                bookmarks,
                start,
                tag,
                nodes,
                reads: HashMap::new(),
            });
            self.bookmark = 0;
        }
        self.cache.as_mut()
    }

    fn names(&self, ui: &Ui, host: &dyn SetupHost) -> Names {
        let mut n = Names {
            places: PlaceLookup::from_ctx(ui.ctx(), None),
            ..Default::default()
        };
        let objs = |kind: &str| -> Vec<GameObject> { host.game_objects(kind) };
        for c in objs("Country") {
            n.countries.insert(c.id, c.name);
        }
        for s in objs("State") {
            if let Ok(id) = s.id.parse() {
                n.states.insert(id, s.name);
            }
        }
        for i in objs("Idea") {
            n.ideas.insert(i.id, i.name);
        }
        for t in objs("Technology") {
            n.techs.insert(t.id, t.name);
        }
        let visuals = host.pack().and_then(|p| p.visuals());
        let spirit = visuals.and_then(|v| v.spirit_tooltip()).map(|t| {
            (
                t.construct.clone(),
                t.name_field.clone(),
                t.modifiers_block.clone(),
            )
        });
        let card = visuals.and_then(|v| v.character_card()).map(|c| {
            (
                c.construct.clone(),
                c.name_field.clone(),
                c.portrait_field.clone(),
                c.portrait_icons.clone(),
            )
        });
        let root = host.project_root();
        let tag = self.tag();
        for d in host.decls() {
            let Some(src) = host.source(&d.path.file) else {
                continue;
            };
            let Some(body) = src.get(d.span.start as usize..d.span.end as usize) else {
                continue;
            };
            if d.path.segments.len() != 1 {
                continue;
            }
            if let Some((construct, name_field, mods)) = &spirit
                && d.keyword == *construct
            {
                n.mod_spirits.insert(
                    d.name.clone(),
                    ModSpirit {
                        name: string_field(body, name_field).unwrap_or_else(|| humanize(&d.name)),
                        modifiers: block_lines(body, mods),
                    },
                );
            }
            if let Some((construct, name_field, portrait_field, dir)) = &card
                && d.keyword == *construct
            {
                let header = body.split('{').next().unwrap_or_default();
                let for_tag = header
                    .split_whitespace()
                    .skip_while(|w| *w != "for")
                    .nth(1)
                    .is_some_and(|t| t == tag);
                if !for_tag {
                    continue;
                }
                let portrait = string_field(body, portrait_field).map(|v| {
                    march_studio_character::portrait::portrait_sprite(
                        &v,
                        root.as_deref().unwrap_or(std::path::Path::new(".")),
                        dir.as_deref(),
                        visuals,
                        construct,
                        portrait_field,
                    )
                });
                n.characters.insert(
                    d.name.clone(),
                    ModCharacter {
                        name: string_field(body, name_field).unwrap_or_else(|| humanize(&d.name)),
                        portrait,
                    },
                );
            }
        }
        n
    }

    /// The editor for a host (the Studio, or a test's fake).
    pub fn ui_with(&mut self, ui: &mut Ui, host: &mut dyn SetupHost) {
        let mut out = Out::default();
        let names = self.names(ui, host);
        let tag = self.tag().to_owned();
        let flag = self.flag(ui, host, &tag);
        let country = names.country(&tag);
        let text = host.source(&self.decl.file);
        let model = text.as_deref().map(|t| SetupModel::read(t, &self.decl));
        let has_game = self.game(host).is_some();
        let has_file = self.cache.as_ref().is_some_and(|c| c.nodes.is_some());

        egui::ScrollArea::vertical()
            .id_salt(self.id().with("scroll"))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let width = ui.available_width().min(980.0);
                let margin = ((ui.available_width() - width) / 2.0).max(0.0);
                ui.horizontal(|ui| {
                    ui.add_space(margin.max(16.0));
                    ui.vertical(|ui| {
                        ui.set_width(width - 32.0_f32.min(width / 4.0));
                        ui.add_space(14.0);
                        self.header(ui, flag.as_ref(), &country, &tag, has_game && has_file, &mut out);
                        ui.add_space(10.0);
                        let (text, model) = match (&text, model) {
                            (Some(t), Some(Ok(m))) => (t.as_str(), m),
                            (None, _) => {
                                uw::empty_state(
                                    ui,
                                    icon::FILE_X,
                                    "File not found",
                                    &format!("{} is not open in this project.", self.decl.file.display()),
                                    None,
                                );
                                return;
                            }
                            (Some(_), Some(Err(ReadError::Broken(msg)))) => {
                                uw::empty_state(
                                    ui,
                                    icon::WARNING,
                                    "The code has an error",
                                    &format!("Fix it in the code first: {msg}"),
                                    None,
                                );
                                return;
                            }
                            (Some(_), None) => return,
                        };
                        if !has_game {
                            uw::empty_state(
                                ui,
                                icon::FLAG_BANNER,
                                "This needs the game",
                                &format!(
                                    "A starting position is shown on top of the game's own files. \
                                     Set the game folder in Settings to see and change {country}'s start."
                                ),
                                None,
                            );
                            return;
                        }
                        if !has_file {
                            uw::empty_state(
                                ui,
                                icon::FLAG_BANNER,
                                &format!("The game has no country {tag}"),
                                "Only countries the game starts with have a starting position.",
                                None,
                            );
                            return;
                        }
                        self.body(ui, host, text, &model, &names, &mut out);
                    });
                });
                ui.add_space(24.0);
            });

        if let Some(b) = out.bookmark {
            self.bookmark = b;
        }
        if let Some((file, offset)) = out.go_to {
            host.go_to(ui.ctx(), &file, offset);
        }
        for p in out.picks {
            host.request_pick(p);
        }
        // One gesture per frame: later ops would have stale spans.
        if let Some(op) = out.ops.into_iter().next() {
            host.apply(op);
        }
    }

    fn header(
        &mut self,
        ui: &mut Ui,
        flag: Option<&egui::TextureHandle>,
        country: &str,
        tag: &str,
        switches: bool,
        out: &mut Out,
    ) {
        let t = w::theme(ui);
        let p = &t.palette;
        ui.horizontal(|ui| {
            let size = vec2(41.0, 27.0);
            let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
            match flag {
                Some(tex) => {
                    egui::Image::new(tex)
                        .corner_radius(CornerRadius::same(2))
                        .paint_at(ui, rect);
                }
                None => {
                    ui.painter()
                        .rect_filled(rect, CornerRadius::same(2), p.bg_surface);
                    ui.painter().text(
                        rect.center(),
                        egui::Align2::CENTER_CENTER,
                        icon::FLAG,
                        egui::FontId::proportional(15.0),
                        p.text_faint,
                    );
                }
            }
            ui.painter().rect_stroke(
                rect,
                CornerRadius::same(2),
                Stroke::new(1.0, p.border_strong),
                StrokeKind::Outside,
            );
            ui.add_space(6.0);
            ui.label(
                RichText::new(country)
                    .font(t.heading_font(t.metrics.heading_size + 3.0))
                    .color(p.text),
            );
            ui.label(
                RichText::new(format!("{tag} \u{b7} starting position"))
                    .color(p.text_weak)
                    .size(13.0),
            );
            if !switches {
                return;
            }
            let Some(cache) = &self.cache else {
                return;
            };
            let bookmarks = cache.bookmarks.clone();
            let dlcs = cache.dlcs.clone();
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                self.dlc_switch(ui, &dlcs);
                ui.add_space(6.0);
                if !bookmarks.is_empty() {
                    let cur = bookmarks
                        .get(self.bookmark)
                        .map_or_else(String::new, |b| b.date.to_string());
                    let r = w::pill(ui, &format!("{}  {cur}", icon::CALENDAR), "Bookmark");
                    egui::Popup::menu(&r).show(|ui| {
                        for (i, b) in bookmarks.iter().enumerate() {
                            let label = if b.name.is_empty() || b.name == b.date.to_string() {
                                b.date.to_string()
                            } else {
                                format!("{}  \u{b7}  {}", b.date, b.name)
                            };
                            if ui.selectable_label(i == self.bookmark, label).clicked() {
                                out.bookmark = Some(i);
                                ui.close();
                            }
                        }
                    });
                }
            });
        });
    }

    /// "Preview as: all DLC ▾": all, none, or any set of DLC.
    fn dlc_switch(&mut self, ui: &mut Ui, dlcs: &[String]) {
        let label = match &self.dlc {
            None => "all DLC".to_owned(),
            Some(d) if d.0.is_empty() => "no DLC".to_owned(),
            Some(d) if dlcs.iter().all(|x| d.contains(x)) => "all DLC".to_owned(),
            Some(d) => format!("{} of {} DLC", d.0.len(), dlcs.len()),
        };
        let r = w::pill(ui, &format!("Preview as: {label}"), "Preview as");
        let r = r.on_hover_text("What a player with these DLC starts with");
        egui::Popup::from_toggle_button_response(&r)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .width(260.0)
            .show(|ui| {
                if ui.selectable_label(self.dlc.is_none(), "All DLC").clicked() {
                    self.dlc = None;
                }
                let none = self.dlc.as_ref().is_some_and(|d| d.0.is_empty());
                if ui.selectable_label(none, "No DLC").clicked() {
                    self.dlc = Some(DlcSet::none());
                }
                if !dlcs.is_empty() {
                    ui.separator();
                }
                egui::ScrollArea::vertical()
                    .max_height(320.0)
                    .show(ui, |ui| {
                        for d in dlcs {
                            let mut on = self.dlc.as_ref().is_none_or(|s| s.contains(d));
                            if ui.checkbox(&mut on, d.as_str()).changed() {
                                let mut set = self.dlc.clone().unwrap_or_else(|| DlcSet::all(dlcs));
                                if on {
                                    set.0.insert(d.clone());
                                } else {
                                    set.0.remove(d);
                                }
                                self.dlc = Some(set);
                            }
                        }
                    });
            });
    }

    fn body(
        &mut self,
        ui: &mut Ui,
        host: &mut dyn SetupHost,
        text: &str,
        m: &SetupModel,
        names: &Names,
        out: &mut Out,
    ) {
        let dlc = self.dlc_set();
        let Some(cache) = self.cache.as_mut() else {
            return;
        };
        let bookmarks: Vec<(String, Date)> = cache
            .bookmarks
            .iter()
            .map(|b| (b.name.clone(), b.date))
            .collect();
        let first = bookmarks.first().map_or(Date(1936, 1, 1), |b| b.1);
        let date = bookmarks.get(self.bookmark).map_or(first, |b| b.1);
        let Some(game) = cache.read(date, &dlc) else {
            return;
        };
        let eff = host
            .patched_country(m, date, &dlc)
            .unwrap_or_else(|| effective::overlay(&game, m, date, &dlc));
        let notes = effective::carry_notes(m, date, &dlc, &bookmarks, &mut |d| {
            cache
                .read(d, &dlc)
                .map(|s| (*s).clone())
                .unwrap_or_default()
        });
        let to = if date == first {
            Where::Base
        } else {
            Where::At(date)
        };
        let f = Frame {
            text,
            m,
            game: &game,
            eff: &eff,
            date,
            dlc: &dlc,
            to,
            first,
            names,
        };
        // Tabs with a dot where the mod changes something.
        let marks: Vec<bool> = Tab::ALL
            .iter()
            .map(|t| t.fields().iter().any(|fl| field_view(&f, *fl).changed))
            .collect();
        let labels: Vec<&str> = Tab::ALL.iter().map(|t| t.label()).collect();
        let cur = Tab::ALL.iter().position(|t| *t == self.tab).unwrap_or(0);
        if let Some(i) = w::tabs(ui, &labels, cur, &marks) {
            self.tab = Tab::ALL[i];
        }
        // The panel joins the tabs.
        ui.add_space(-ui.spacing().item_spacing.y - 1.0);
        let tab = self.tab;
        w::panel(ui, |ui| {
            if to != Where::Base {
                w::hint(
                    ui,
                    &format!(
                        "Changes here apply from {date} on (written as at \"{date}\" {{ … }}); the game starts on {first}."
                    ),
                );
                ui.add_space(4.0);
            }
            match tab {
                Tab::Overview => self.overview(ui, host, &f, out),
                Tab::Politics => self.politics(ui, host, &f, out),
                Tab::Spirits => self.spirits(ui, &f, out),
                Tab::Research => self.research(ui, host, &f, out),
                Tab::Diplomacy => self.diplomacy(ui, host, &f, out),
                Tab::Army => {
                    let decl = self.decl.clone();
                    let army = self.army.get_or_insert_with(|| ArmyView::new(decl));
                    host.army_ui(ui, army);
                }
                Tab::Flags => self.flags_tab(ui, &f, out),
            }
            for note in notes.iter().filter(|n| tab.fields().contains(&n.field)) {
                ui.add_space(8.0);
                self.carry_box(ui, &f, note, &bookmarks, out);
            }
        });
    }

    fn carry_box(
        &self,
        ui: &mut Ui,
        f: &Frame,
        note: &CarryNote,
        marks: &[(String, Date)],
        out: &mut Out,
    ) {
        let label = note.field.label().to_lowercase();
        let msg = format!(
            "The game changes the {label} again on {} — your {} value is kept.",
            note.date, f.date
        );
        let button = format!("Change it in {} too…", note.date.0);
        if w::info_box(ui, &msg, &button) {
            let at = Where::At(note.date);
            let v = value_code(note.field, &note.game_value);
            let op = match (&v, note.field.kind()) {
                (Some(v), fields::FieldKind::Scalar) => {
                    ops::set_scalar(f.text, f.m, at, note.field, v)
                }
                (_, fields::FieldKind::Map) if note.field == Field::Popularity => {
                    let shares = popularity::normalize(note.game_value.map());
                    let entries: Vec<(String, String)> = shares
                        .iter()
                        .map(|(k, v)| (k.clone(), format!("{v}%")))
                        .collect();
                    ops::set_map(f.text, f.m, at, note.field, &entries)
                }
                _ => None,
            };
            out.ops.extend(op);
            out.bookmark = marks.iter().position(|(_, d)| *d == note.date);
        }
    }

    // ---- rows ---------------------------------------------------------------

    /// A field row with the reset and go-to wiring.
    fn row(
        &self,
        ui: &mut Ui,
        f: &Frame,
        field: Field,
        label: &str,
        game: &str,
        out: &mut Out,
        add: impl FnOnce(&mut Ui),
    ) {
        let v = field_view(f, field);
        let code = v.code.as_ref().map(|(c, _)| c.as_str());
        let from = carried_from(f, field);
        let r = w::field_row(ui, label, v.changed, game, code, None, |ui| {
            add(ui);
            if let Some(d) = from {
                ui.label(
                    RichText::new(format!("set on {d}"))
                        .color(w::theme(ui).palette.text_faint)
                        .size(12.0),
                )
                .on_hover_text("Your change at the game's start carries forward to this date");
            }
        });
        if r.reset {
            out.ops.extend(reset_op(f, field));
        }
        if r.show_code
            && let Some((_, off)) = v.code
        {
            out.go_to = Some((f.m.path.file.clone(), off));
        }
    }

    fn percent_row(&mut self, ui: &mut Ui, f: &Frame, field: Field, out: &mut Out) {
        let v = field_view(f, field);
        let game = v.game.num().map_or("—".to_owned(), fields::percent_text);
        let cur = v.value.num().unwrap_or(0.0) * 100.0;
        let label = field.label();
        let mut new = None;
        let mut buffers = std::mem::take(&mut self.buffers);
        self.row(ui, f, field, label, &game, out, |ui| {
            let spec = Num {
                range: (0.0, 100.0),
                speed: 0.5,
                decimals: 1,
                suffix: "%",
            };
            new = num_input(ui, &mut buffers, label, cur, &spec);
            if v.value.is_none() {
                ui.label(RichText::new("not set by the game").weak().size(12.0));
            }
        });
        self.buffers = buffers;
        if let Some(x) = new {
            out.ops.extend(ops::set_scalar(
                f.text,
                f.m,
                f.to,
                field,
                &fields::percent_text(x / 100.0),
            ));
        }
    }

    fn int_row(&mut self, ui: &mut Ui, f: &Frame, field: Field, unit: &str, out: &mut Out) {
        let v = field_view(f, field);
        let game = v
            .game
            .int()
            .map_or("—".to_owned(), |n| format!("{n}{unit}"));
        let cur = v.value.int().unwrap_or(0) as f64;
        let label = field.label();
        let mut new = None;
        let mut buffers = std::mem::take(&mut self.buffers);
        self.row(ui, f, field, label, &game, out, |ui| {
            let spec = Num {
                range: (0.0, 10_000.0),
                speed: 0.2,
                decimals: 0,
                suffix: unit,
            };
            new = num_input(ui, &mut buffers, label, cur, &spec);
        });
        self.buffers = buffers;
        if let Some(x) = new {
            out.ops.extend(ops::set_scalar(
                f.text,
                f.m,
                f.to,
                field,
                &format!("{}", x.round() as i64),
            ));
        }
    }

    // ---- Overview -------------------------------------------------------------

    fn overview(&mut self, ui: &mut Ui, _host: &mut dyn SetupHost, f: &Frame, out: &mut Out) {
        let v = field_view(f, Field::Capital);
        let game = v
            .game
            .int()
            .map_or("—".to_owned(), |id| f.names.state(id as u32));
        let cur = v.value.int().map(|id| id as u32);
        let mut pick = false;
        self.row(ui, f, Field::Capital, "Capital", &game, out, |ui| {
            match cur {
                Some(id) => {
                    ui.label(RichText::new(f.names.state(id)).strong())
                        .on_hover_text(format!("State {id}"));
                }
                None => {
                    ui.label(RichText::new("none").weak());
                }
            }
            pick = uw::icon_button(ui, icon::MAP_TRIFOLD, "Pick the capital on the map").clicked();
        });
        if pick {
            let (text, m, to) = (f.text.to_owned(), f.m.clone(), f.to);
            out.picks.push(PickRequest {
                kind: PickKind::State,
                current: cur.map(Picked::State),
                constraint: None,
                on_pick: Box::new(move |p| match p {
                    Picked::State(id) => {
                        ops::set_scalar(&text, &m, to, Field::Capital, &fields::state_text(*id))
                            .into_iter()
                            .collect()
                    }
                    _ => Vec::new(),
                }),
            });
        }
        self.percent_row(ui, f, Field::Stability, out);
        self.percent_row(ui, f, Field::WarSupport, out);
        self.int_row(ui, f, Field::ResearchSlots, "", out);
        self.int_row(ui, f, Field::Convoys, "", out);
    }

    // ---- Politics -------------------------------------------------------------

    fn politics(&mut self, ui: &mut Ui, host: &mut dyn SetupHost, f: &Frame, out: &mut Out) {
        // Ruling party.
        let v = field_view(f, Field::Ruling);
        let game = v.game.text().map_or("—".to_owned(), humanize);
        let cur = v.value.text().unwrap_or_default().to_owned();
        let mut parties: Vec<String> = f.eff.politics.popularity.keys().cloned().collect();
        for p in f.game.politics.popularity.keys() {
            if !parties.contains(p) {
                parties.push(p.clone());
            }
        }
        if !cur.is_empty() && !parties.contains(&cur) {
            parties.push(cur.clone());
        }
        let mut chosen = None;
        let id = self.id();
        self.row(ui, f, Field::Ruling, "Ruling party", &game, out, |ui| {
            let r = egui::ComboBox::from_id_salt(id.with("ruling"))
                .selected_text(RichText::new(humanize(&cur)).strong())
                .width(180.0)
                .show_ui(ui, |ui| {
                    for p in &parties {
                        if ui.selectable_label(*p == cur, humanize(p)).clicked() && *p != cur {
                            chosen = Some(p.clone());
                        }
                    }
                });
            let name = "Ruling party".to_owned();
            r.response
                .widget_info(|| WidgetInfo::labeled(egui::Role::ComboBox, true, &name));
        });
        if let Some(p) = chosen {
            out.ops
                .extend(ops::set_scalar(f.text, f.m, f.to, Field::Ruling, &p));
        }

        // Popularity.
        ui.add_space(6.0);
        self.popularity(ui, f, out);
        ui.add_space(6.0);

        // Elections.
        self.int_row(ui, f, Field::ElectionFrequency, " months", out);
        let v = field_view(f, Field::LastElection);
        let game = match &v.game {
            Value::Date(d) => d.to_string(),
            _ => "—".to_owned(),
        };
        let cur = match &v.value {
            Value::Date(d) => d.to_string(),
            _ => String::new(),
        };
        let key = "lastElection".to_owned();
        let mut commit = None;
        let mut buffers = std::mem::take(&mut self.buffers);
        self.row(
            ui,
            f,
            Field::LastElection,
            "Last election",
            &game,
            out,
            |ui| {
                let buf = buffers.entry(key.clone()).or_insert_with(|| cur.clone());
                let r = ui.add(
                    egui::TextEdit::singleline(buf)
                        .desired_width(110.0)
                        .hint_text("1936.1.1"),
                );
                let name = "Last election".to_owned();
                r.widget_info(|| WidgetInfo::labeled(egui::Role::TextInput, true, &name));
                if r.lost_focus() {
                    if let Some(d) = Date::parse(buf) {
                        if d.to_string() != cur {
                            commit = Some(d);
                        }
                    }
                    buffers.remove(&key);
                } else if !r.has_focus() {
                    *buf = cur.clone();
                }
                if Date::parse(buffers.get(&key).map_or(&cur, |b| b)).is_none() && !cur.is_empty() {
                    ui.label(RichText::new("year.month.day").weak().size(12.0));
                }
            },
        );
        self.buffers = buffers;
        if let Some(d) = commit {
            out.ops.extend(ops::set_scalar(
                f.text,
                f.m,
                f.to,
                Field::LastElection,
                &fields::date_text(d),
            ));
        }
        let v = field_view(f, Field::ElectionsAllowed);
        let game = match v.game {
            Value::Bool(b) => if b { "yes" } else { "no" }.to_owned(),
            _ => "—".to_owned(),
        };
        let cur = matches!(v.value, Value::Bool(true));
        let mut toggled = None;
        self.row(
            ui,
            f,
            Field::ElectionsAllowed,
            "Elections allowed",
            &game,
            out,
            |ui| {
                let mut on = cur;
                let text = if on { "Yes" } else { "No" };
                if uw::toggle_switch(ui, &mut on, text).changed() {
                    toggled = Some(on);
                }
            },
        );
        if let Some(on) = toggled {
            out.ops.extend(ops::set_scalar(
                f.text,
                f.m,
                f.to,
                Field::ElectionsAllowed,
                if on { "true" } else { "false" },
            ));
        }

        ui.add_space(10.0);
        self.leader(ui, host, f, out);
    }

    fn popularity(&mut self, ui: &mut Ui, f: &Frame, out: &mut Out) {
        let t = w::theme(ui);
        let p = &t.palette;
        let v = field_view(f, Field::Popularity);
        let shares_now = popularity::normalize(&ordered(v.value.map()));
        let game_shares = popularity::normalize(&ordered(v.game.map()));
        let game = game_shares
            .iter()
            .map(|(k, v)| format!("{} {v}", humanize(k)))
            .collect::<Vec<_>>()
            .join(" \u{b7} ");
        let shares = self.pop_drag.clone().unwrap_or_else(|| shares_now.clone());
        let mut done: Option<Shares> = None;
        let mut dragging: Option<Shares> = None;
        let changed = v.changed;
        let code = v.code.clone();
        let r = w::field_row(
            ui,
            "Popularity",
            changed,
            "",
            code.as_ref().map(|c| c.0.as_str()),
            None,
            |ui| {
                ui.label(
                    RichText::new("drag the splits \u{2014} always 100%")
                        .color(p.text_faint)
                        .size(12.0),
                );
            },
        );
        if r.reset {
            out.ops.extend(reset_op(f, Field::Popularity));
        }
        if r.show_code
            && let Some((_, off)) = code
        {
            out.go_to = Some((f.m.path.file.clone(), off));
        }
        if shares.is_empty() {
            w::hint(ui, "The game sets no popularity for this country.");
            return;
        }
        ui.add_space(6.0);
        let width = ui.available_width().min(640.0);
        let (rect, _) = ui.allocate_exact_size(vec2(width, 26.0), Sense::hover());
        let painter = ui.painter().clone();
        let radius = CornerRadius::same(3);
        painter.rect_filled(rect, radius, p.bg_input);
        let mut x = rect.left();
        for (i, (k, v)) in shares.iter().enumerate() {
            let sw = rect.width() * *v as f32 / 100.0;
            let seg = Rect::from_min_max(pos2(x, rect.top()), pos2(x + sw, rect.bottom()));
            painter
                .with_clip_rect(rect)
                .rect_filled(seg, radius, ideology_color(k, i));
            if sw > 34.0 {
                painter.text(
                    seg.center(),
                    egui::Align2::CENTER_CENTER,
                    format!("{v}%"),
                    t.body_font(12.0),
                    Color32::from_white_alpha(235),
                );
            }
            x += sw;
        }
        painter.rect_stroke(
            rect,
            radius,
            Stroke::new(1.0, p.border_strong),
            StrokeKind::Inside,
        );
        // Split handles.
        let splits = popularity::splits(&shares);
        for (i, at) in splits.iter().enumerate() {
            let sx = rect.left() + rect.width() * *at as f32 / 100.0;
            let hr =
                Rect::from_center_size(pos2(sx, rect.center().y), vec2(12.0, rect.height() + 8.0));
            let resp = ui.interact(hr, self.id().with(("split", i)), Sense::drag());
            let name = format!(
                "Split between {} and {}",
                humanize(&shares[i].0),
                humanize(&shares[i + 1].0)
            );
            resp.widget_info(|| WidgetInfo::labeled(egui::Role::Slider, true, &name));
            let hot = resp.hovered() || resp.dragged();
            if hot {
                ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
            }
            let hc = if hot {
                p.accent
            } else {
                Color32::from_white_alpha(200)
            };
            painter.line_segment(
                [pos2(sx, rect.top() - 3.0), pos2(sx, rect.bottom() + 3.0)],
                Stroke::new(if hot { 3.0 } else { 2.0 }, hc),
            );
            painter.circle(
                pos2(sx, rect.bottom() + 3.0),
                3.5,
                hc,
                Stroke::new(1.0, p.bg_app),
            );
            if resp.dragged()
                && let Some(pos) = resp.interact_pointer_pos()
            {
                let mut s = shares.clone();
                popularity::drag_split(&mut s, i, (pos.x - rect.left()) / rect.width() * 100.0);
                dragging = Some(s);
            }
            if resp.drag_stopped() {
                done = Some(self.pop_drag.clone().unwrap_or_else(|| shares.clone()));
            }
        }
        if let Some(s) = dragging {
            self.pop_drag = Some(s);
        }
        // Legend.
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            for (i, (k, v)) in shares.iter().enumerate() {
                let (r, _) = ui.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
                ui.painter()
                    .rect_filled(r, CornerRadius::same(2), ideology_color(k, i));
                ui.label(
                    RichText::new(format!("{} {v}", humanize(k)))
                        .size(12.5)
                        .color(p.text_weak),
                );
                ui.add_space(8.0);
            }
        });
        if changed && game_shares != shares {
            ui.label(
                RichText::new(format!("game: {game}"))
                    .size(12.0)
                    .color(p.text_faint),
            );
        }
        if let Some(s) = done {
            self.pop_drag = None;
            if s != shares_now {
                let entries: Vec<(String, String)> = s
                    .iter()
                    .map(|(k, v)| (k.clone(), format!("{v}%")))
                    .collect();
                out.ops
                    .extend(ops::set_map(f.text, f.m, f.to, Field::Popularity, &entries));
            }
        }
    }

    fn leader(&mut self, ui: &mut Ui, host: &mut dyn SetupHost, f: &Frame, out: &mut Out) {
        let t = w::theme(ui);
        let p = &t.palette;
        let v = field_view(f, Field::Leader);
        let cur = v.value.text().map(str::to_owned);
        let game = v
            .game
            .text()
            .map_or("—".to_owned(), |g| f.names.character(g));
        let portrait = cur
            .as_ref()
            .and_then(|c| f.names.characters.get(c))
            .and_then(|c| c.portrait.clone())
            .and_then(|s| host.sprite(ui.ctx(), &s));
        let mut choose = None;
        let id = self.id();
        // Candidates: the mod's characters of this country, the game's leader.
        let mut candidates: Vec<(String, String, bool)> = f
            .names
            .characters
            .iter()
            .map(|(id, c)| (id.clone(), c.name.clone(), false))
            .collect();
        if let Some(g) = v.game.text()
            && !candidates.iter().any(|c| c.0 == g)
        {
            candidates.push((g.to_owned(), f.names.character(g), true));
        }
        let rv = field_view(f, Field::Recruit);
        let recruited = rv.value.list().to_vec();
        let game_recruited = rv.game.list().to_vec();
        ui.horizontal(|ui| {
            let size = vec2(52.0, 70.0);
            let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
            match &portrait {
                Some(tex) => {
                    egui::Image::new(tex).paint_at(ui, rect);
                }
                None => {
                    ui.painter().rect_filled(rect, CornerRadius::same(2), p.bg_surface);
                    ui.painter().text(
                        rect.center(),
                        egui::Align2::CENTER_CENTER,
                        icon::USER,
                        egui::FontId::proportional(26.0),
                        p.text_faint,
                    );
                }
            }
            ui.painter().rect_stroke(
                rect,
                CornerRadius::same(2),
                Stroke::new(1.0, p.accent.gamma_multiply(0.8)),
                StrokeKind::Outside,
            );
            ui.add_space(8.0);
            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    if v.changed {
                        let (r, _) = ui.allocate_exact_size(vec2(8.0, 8.0), Sense::hover());
                        w::dot(ui, r.center());
                    }
                    ui.label(RichText::new("Leader").strong());
                    let shown = cur
                        .as_deref()
                        .map_or("none".to_owned(), |c| f.names.character(c));
                    let r = egui::ComboBox::from_id_salt(id.with("leader"))
                        .selected_text(shown)
                        .width(200.0)
                        .show_ui(ui, |ui| {
                            for (cid, name, from_game) in &candidates {
                                let label = if *from_game {
                                    format!("{name}  (game)")
                                } else {
                                    name.clone()
                                };
                                if ui
                                    .selectable_label(cur.as_deref() == Some(cid), label)
                                    .clicked()
                                    && cur.as_deref() != Some(cid)
                                {
                                    choose = Some((cid.clone(), *from_game));
                                }
                            }
                            if candidates.is_empty() {
                                ui.label(RichText::new("No characters for this country yet").weak());
                            }
                        });
                    let name = "Leader".to_owned();
                    r.response
                        .widget_info(|| WidgetInfo::labeled(egui::Role::ComboBox, true, &name));
                    if v.changed {
                        ui.label(RichText::new(format!("game: {game}")).color(p.text_faint));
                        if w::reset_button_for(ui, "leader").clicked() {
                            out.ops.extend(reset_op(f, Field::Leader));
                        }
                    }
                });
                ui.label(
                    RichText::new("From your characters of this country (recruited and made leader at start).")
                        .color(p.text_faint)
                        .size(12.0),
                );
                // Advisors recruited at start.
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
                    ui.label(RichText::new("Recruited at start").color(p.text_weak));
                    let mut shown: Vec<(String, Mark)> = recruited
                        .iter()
                        .filter(|r| Some(*r) != cur.as_ref())
                        .map(|r| {
                            let mark = if game_recruited.contains(r) { Mark::Game } else { Mark::Added };
                            (r.clone(), mark)
                        })
                        .collect();
                    for g in &game_recruited {
                        if !recruited.contains(g) {
                            shown.push((g.clone(), Mark::Removed));
                        }
                    }
                    for (rid, mark) in shown {
                        let name = f.names.character(&rid);
                        let item = fields::item_text(Field::Recruit, &rid, game_recruited.contains(&rid));
                        if w::chip(ui, &name, mark, None, &mut |ui: &mut Ui| {
                            ui.label(&name);
                        }) == ChipOut::Toggle
                        {
                            let op = match mark {
                                Mark::Removed => ops::add_item(f.text, f.m, f.to, Field::Recruit, &item),
                                _ => ops::remove_item(f.text, f.m, f.to, Field::Recruit, &item, mark == Mark::Game),
                            };
                            out.ops.extend(op);
                        }
                    }
                    let add = w::add_chip(ui, "Recruit");
                    egui::Popup::menu(&add).show(|ui| {
                        let mut any = false;
                        for (cid, c) in &f.names.characters {
                            if recruited.contains(cid) {
                                continue;
                            }
                            any = true;
                            if ui.button(&c.name).clicked() {
                                out.ops
                                    .extend(ops::add_item(f.text, f.m, f.to, Field::Recruit, cid));
                            }
                        }
                        if !any {
                            ui.label(RichText::new("Every character of this country is recruited").weak());
                        }
                    });
                });
            });
        });
        if let Some((cid, from_game)) = choose {
            let value = if from_game {
                format!("{}{cid}", fields::GAME_PREFIX)
            } else {
                cid
            };
            out.ops
                .extend(ops::set_scalar(f.text, f.m, f.to, Field::Leader, &value));
        }
    }

    // ---- Spirits --------------------------------------------------------------

    fn spirits(&mut self, ui: &mut Ui, f: &Frame, out: &mut Out) {
        let v = field_view(f, Field::Spirits);
        w::caption(ui, "Spirits at start");
        let items = list_marks(&v);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(5.0, 6.0);
            for (id, mark) in &items {
                let name = f.names.spirit(id);
                let spirit = f.names.mod_spirits.get(id).cloned();
                let from = match mark {
                    Mark::Game => "From the game",
                    Mark::Added => "Added by you",
                    Mark::Removed => "Removed by you",
                };
                let mut tip = |ui: &mut Ui| {
                    ui.label(RichText::new(&name).strong());
                    if let Some(s) = &spirit {
                        for m in &s.modifiers {
                            ui.label(RichText::new(m).monospace().size(12.0));
                        }
                    }
                    ui.label(
                        RichText::new(format!("{from} \u{b7} {id}"))
                            .weak()
                            .size(11.5),
                    );
                };
                if w::chip(ui, &name, *mark, None, &mut tip) == ChipOut::Toggle {
                    let in_game = v.game.list().contains(id);
                    let item = fields::item_text(
                        Field::Spirits,
                        id,
                        in_game || !f.names.mod_spirits.contains_key(id),
                    );
                    let op = match mark {
                        Mark::Removed => ops::add_item(f.text, f.m, f.to, Field::Spirits, &item),
                        _ => ops::remove_item(f.text, f.m, f.to, Field::Spirits, &item, in_game),
                    };
                    out.ops.extend(op);
                }
            }
            let add = w::add_chip(ui, "Add spirit");
            let search_id = self.id().with("spirit-search");
            egui::Popup::from_toggle_button_response(&add)
                .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                .width(300.0)
                .show(|ui| {
                    let mut q: String = ui.data(|d| d.get_temp(search_id)).unwrap_or_default();
                    let r = uw::search_input(ui, &mut q, "Search spirits");
                    r.request_focus();
                    ui.data_mut(|d| d.insert_temp(search_id, q.clone()));
                    let ql = q.to_lowercase();
                    let have = v.value.list();
                    egui::ScrollArea::vertical()
                        .max_height(300.0)
                        .show(ui, |ui| {
                            let mut pick = None;
                            let mine: Vec<(&String, &ModSpirit)> = f
                                .names
                                .mod_spirits
                                .iter()
                                .filter(|(id, s)| {
                                    !have.contains(id)
                                        && (id.to_lowercase().contains(&ql)
                                            || s.name.to_lowercase().contains(&ql))
                                })
                                .collect();
                            if !mine.is_empty() {
                                w::caption(ui, "Your spirits");
                                for (id, s) in mine {
                                    if ui
                                        .selectable_label(false, &s.name)
                                        .on_hover_text(id.as_str())
                                        .clicked()
                                    {
                                        pick = Some(id.clone());
                                    }
                                }
                            }
                            let mut game: Vec<(&String, &String)> = f
                                .names
                                .ideas
                                .iter()
                                .filter(|(id, n)| {
                                    !have.contains(id)
                                        && (id.to_lowercase().contains(&ql)
                                            || n.to_lowercase().contains(&ql))
                                })
                                .collect();
                            game.sort_by(|a, b| a.1.cmp(b.1));
                            if !game.is_empty() {
                                w::caption(ui, "The game's spirits");
                                for (id, n) in game.into_iter().take(200) {
                                    if ui
                                        .selectable_label(false, n)
                                        .on_hover_text(id.as_str())
                                        .clicked()
                                    {
                                        pick = Some(fields::item_text(Field::Spirits, id, true));
                                    }
                                }
                            }
                            if let Some(item) = pick {
                                out.ops.extend(ops::add_item(
                                    f.text,
                                    f.m,
                                    f.to,
                                    Field::Spirits,
                                    &item,
                                ));
                                ui.data_mut(|d| d.remove::<String>(search_id));
                                ui.close();
                            }
                        });
                });
        });
        if items.is_empty() {
            w::hint(ui, "The country starts without national spirits.");
        }
        let (code, reset) = list_footer(ui, &v);
        if reset {
            out.ops.extend(reset_op(f, Field::Spirits));
        }
        if code && let Some((_, off)) = v.code {
            out.go_to = Some((f.m.path.file.clone(), off));
        }
    }

    // ---- Research -------------------------------------------------------------

    fn research(&mut self, ui: &mut Ui, host: &mut dyn SetupHost, f: &Frame, out: &mut Out) {
        let t = w::theme(ui);
        let p = &t.palette;
        let v = field_view(f, Field::Research);
        let have: HashSet<&str> = v.value.list().iter().map(String::as_str).collect();
        let game: HashSet<&str> = v.game.list().iter().map(String::as_str).collect();
        let catalog = host.game_objects("Technology");
        let categories: HashMap<String, String> = host
            .game_objects("ResearchCategory")
            .into_iter()
            .map(|c| (c.id, c.name))
            .collect();
        // Category → techs.
        let mut groups: BTreeMap<String, Vec<(String, String)>> = BTreeMap::new();
        let mut known = HashSet::new();
        for t in &catalog {
            let cat = t
                .props
                .get("category")
                .cloned()
                .unwrap_or_else(|| "other".into());
            groups
                .entry(cat)
                .or_default()
                .push((t.id.clone(), t.name.clone()));
            known.insert(t.id.as_str());
        }
        let mut extra: Vec<&str> = have
            .iter()
            .chain(game.iter())
            .copied()
            .filter(|id| !known.contains(id))
            .collect();
        extra.sort_unstable();
        extra.dedup();
        if !extra.is_empty() {
            let label = if catalog.is_empty() {
                "at start"
            } else {
                "other"
            };
            let g = groups.entry(label.to_owned()).or_default();
            for id in extra {
                g.push((id.to_owned(), f.names.tech(id)));
            }
        }
        w::caption(ui, "Research at start");
        ui.horizontal(|ui| {
            ui.set_max_width(360.0);
            uw::search_input(ui, &mut self.research_search, "Search technologies…");
        });
        ui.add_space(6.0);
        let q = self.research_search.trim().to_lowercase();
        let mut toggles: Vec<(String, bool, bool)> = Vec::new();
        for (cat, techs) in &groups {
            let shown: Vec<&(String, String)> = techs
                .iter()
                .filter(|(id, n)| {
                    q.is_empty() || id.to_lowercase().contains(&q) || n.to_lowercase().contains(&q)
                })
                .collect();
            if shown.is_empty() {
                continue;
            }
            let on = techs
                .iter()
                .filter(|(id, _)| have.contains(id.as_str()))
                .count();
            let changes = techs
                .iter()
                .any(|(id, _)| have.contains(id.as_str()) != game.contains(id.as_str()));
            let open = !q.is_empty() || self.open_groups.contains(cat) || groups.len() == 1;
            let name = categories
                .get(cat)
                .cloned()
                .unwrap_or_else(|| humanize(cat));
            let caret = if open {
                icon::CARET_DOWN
            } else {
                icon::CARET_RIGHT
            };
            let r = ui.add(
                egui::Button::new(
                    RichText::new(format!("{caret}  {name}"))
                        .strong()
                        .color(p.text),
                )
                .frame(false),
            );
            let header = name.clone();
            r.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, &header));
            let r_rect = r.rect;
            if changes {
                w::dot(ui, pos2(r_rect.right() + 8.0, r_rect.center().y));
            }
            ui.painter().text(
                pos2(
                    r_rect.right() + if changes { 18.0 } else { 8.0 },
                    r_rect.center().y,
                ),
                egui::Align2::LEFT_CENTER,
                format!("({on} of {})", techs.len()),
                t.body_font(12.0),
                p.text_faint,
            );
            if r.clicked() && q.is_empty() && !self.open_groups.remove(cat) {
                self.open_groups.insert(cat.clone());
            }
            if !open {
                continue;
            }
            ui.indent(("research", cat), |ui| {
                for (id, name) in shown {
                    let checked = have.contains(id.as_str());
                    let in_game = game.contains(id.as_str());
                    ui.horizontal(|ui| {
                        let mut c = checked;
                        let r = ui.checkbox(&mut c, "");
                        let label = name.clone();
                        r.widget_info(|| {
                            WidgetInfo::selected(egui::Role::CheckBox, true, c, &label)
                        });
                        let (rr, _) = ui.allocate_exact_size(vec2(8.0, 8.0), Sense::hover());
                        if checked != in_game {
                            w::dot(ui, rr.center());
                        }
                        let mut text =
                            RichText::new(name).color(if checked { p.text } else { p.text_weak });
                        if in_game && !checked {
                            text = text.strikethrough();
                        }
                        ui.label(text).on_hover_text(id.as_str());
                        let (mark, color) = match (in_game, checked) {
                            (true, true) => ("game", p.text_faint),
                            (false, true) => ("added by you", GOLD),
                            (true, false) => ("removed by you", GOLD),
                            (false, false) => ("", p.text_faint),
                        };
                        if !mark.is_empty() {
                            ui.label(RichText::new(mark).color(color).size(11.5));
                        }
                        if r.changed() {
                            toggles.push((id.clone(), c, in_game));
                        }
                    });
                }
            });
        }
        if groups.is_empty() {
            w::hint(
                ui,
                "No technologies: the game's list loads with the game data.",
            );
        }
        if let Some((id, on, in_game)) = toggles.into_iter().next() {
            let item = fields::item_text(Field::Research, &id, true);
            let op = if on {
                ops::add_item(f.text, f.m, f.to, Field::Research, &item)
            } else {
                ops::remove_item(f.text, f.m, f.to, Field::Research, &item, in_game)
            };
            out.ops.extend(op);
        }
        let (code, reset) = list_footer(ui, &v);
        if reset {
            out.ops.extend(reset_op(f, Field::Research));
        }
        if code && let Some((_, off)) = v.code {
            out.go_to = Some((f.m.path.file.clone(), off));
        }
    }

    // ---- Diplomacy ------------------------------------------------------------

    /// Countries as chips with flags, marked, "+ Add" opening the map
    /// picker with the list preselected.
    fn country_list(
        &mut self,
        ui: &mut Ui,
        host: &mut dyn SetupHost,
        f: &Frame,
        field: Field,
        label: &str,
        out: &mut Out,
    ) {
        let v = field_view(f, field);
        let items = list_marks(&v);
        let game_list = v
            .game
            .list()
            .iter()
            .map(|t| f.names.country(t))
            .collect::<Vec<_>>()
            .join(", ");
        let game = if game_list.is_empty() {
            "none".to_owned()
        } else {
            game_list
        };
        let mut flags = HashMap::new();
        for (tag, _) in &items {
            if let Some(t) = self.flag(ui, host, tag) {
                flags.insert(tag.clone(), t);
            }
        }
        let mut toggled = None;
        let mut add = false;
        self.row(ui, f, field, label, &game, out, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
                for (tag, mark) in &items {
                    let name = f.names.country(tag);
                    let tip_tag = tag.clone();
                    if w::chip(ui, &name, *mark, flags.get(tag), &mut |ui: &mut Ui| {
                        ui.label(format!("{tip_tag} \u{b7} {}", f.names.country(&tip_tag)));
                    }) == ChipOut::Toggle
                    {
                        toggled = Some((tag.clone(), *mark));
                    }
                }
                if w::add_chip(ui, "Add").clicked() {
                    add = true;
                }
                if uw::icon_button(
                    ui,
                    icon::MAP_TRIFOLD,
                    &format!("Pick {} on the map", label.to_lowercase()),
                )
                .clicked()
                {
                    add = true;
                }
            });
        });
        if let Some((tag, mark)) = toggled {
            let in_game = v.game.list().contains(&tag);
            let op = match mark {
                Mark::Removed => ops::add_item(f.text, f.m, f.to, field, &tag),
                _ => ops::remove_item(f.text, f.m, f.to, field, &tag, in_game),
            };
            out.ops.extend(op);
        }
        if add {
            let current: Vec<String> = v.value.list().to_vec();
            let game_list: Vec<String> = v.game.list().to_vec();
            let (text, m, to) = (f.text.to_owned(), f.m.clone(), f.to);
            out.picks.push(PickRequest {
                kind: PickKind::Countries,
                current: Some(Picked::Countries(current.clone())),
                constraint: None,
                on_pick: Box::new(move |p| {
                    let Picked::Countries(tags) = p else {
                        return Vec::new();
                    };
                    let mut steps: Vec<Step<'_>> = Vec::new();
                    for t in tags.iter().filter(|t| !current.contains(t)) {
                        let t = t.clone();
                        steps.push(Box::new(move |s, m| ops::add_item(s, m, to, field, &t)));
                    }
                    for t in current.iter().filter(|t| !tags.contains(t)) {
                        let t = t.clone();
                        let in_game = game_list.contains(&t);
                        steps.push(Box::new(move |s, m| {
                            ops::remove_item(s, m, to, field, &t, in_game)
                        }));
                    }
                    ops::combine(&text, &m, &steps).into_iter().collect()
                }),
            });
        }
    }

    fn diplomacy(&mut self, ui: &mut Ui, host: &mut dyn SetupHost, f: &Frame, out: &mut Out) {
        let t = w::theme(ui);
        let p = &t.palette;
        self.country_list(ui, host, f, Field::Guarantees, "Guarantees", out);
        self.country_list(ui, host, f, Field::Puppets, "Puppets", out);
        // Faction.
        let v = field_view(f, Field::FactionName);
        let game = v.game.text().map_or("none".to_owned(), str::to_owned);
        let cur = v.value.text().map(str::to_owned);
        let key = "factionName".to_owned();
        let mut buffers = std::mem::take(&mut self.buffers);
        let mut commit = None;
        let country = f.names.country(&f.m.tag);
        self.row(
            ui,
            f,
            Field::FactionName,
            "Faction",
            &game,
            out,
            |ui| match &cur {
                Some(name) => {
                    let buf = buffers.entry(key.clone()).or_insert_with(|| name.clone());
                    let r = ui.add(egui::TextEdit::singleline(buf).desired_width(240.0));
                    let label = "Faction name".to_owned();
                    r.widget_info(|| WidgetInfo::labeled(egui::Role::TextInput, true, &label));
                    if r.lost_focus() {
                        if buf.trim() != name && !buf.trim().is_empty() {
                            commit = Some(buf.trim().to_owned());
                        }
                        buffers.remove(&key);
                    } else if !r.has_focus() {
                        *buf = name.clone();
                    }
                }
                None => {
                    ui.label(RichText::new("none").color(p.text_faint));
                    if w::small_button(ui, &format!("{}  Create a faction", icon::PLUS)).clicked() {
                        commit = Some(format!("{country} Pact"));
                    }
                }
            },
        );
        self.buffers = buffers;
        if let Some(name) = commit {
            out.ops.extend(ops::set_scalar(
                f.text,
                f.m,
                f.to,
                Field::FactionName,
                &march_studio_inspector::model::text::quote(&name),
            ));
        }
        if cur.is_some() {
            let mv = field_view(f, Field::FactionMembers);
            let members = mv.value.list().join(", ");
            let game_members = mv.game.list().join(", ");
            let mut pick = false;
            self.row(
                ui,
                f,
                Field::FactionMembers,
                "Faction members",
                &game_members,
                out,
                |ui| {
                    ui.label(if members.is_empty() {
                        "only the leader".to_owned()
                    } else {
                        members.clone()
                    });
                    pick = uw::icon_button(ui, icon::MAP_TRIFOLD, "Pick the members on the map")
                        .clicked();
                },
            );
            if pick {
                let current = mv.value.list().to_vec();
                let (text, m, to) = (f.text.to_owned(), f.m.clone(), f.to);
                out.picks.push(PickRequest {
                    kind: PickKind::Countries,
                    current: Some(Picked::Countries(current)),
                    constraint: None,
                    on_pick: Box::new(move |p| {
                        let Picked::Countries(tags) = p else {
                            return Vec::new();
                        };
                        ops::set_scalar(
                            &text,
                            &m,
                            to,
                            Field::FactionMembers,
                            &format!("[{}]", tags.join(", ")),
                        )
                        .into_iter()
                        .collect()
                    }),
                });
            }
        }
        // Opinions.
        w::caption(ui, "Starting opinions");
        let ov = field_view(f, Field::Opinions);
        let game_map: HashMap<String, f64> = ov.game.map().iter().cloned().collect();
        let mut rows: Vec<(String, f64)> = ov.value.map().to_vec();
        rows.sort_by(|a, b| f.names.country(&a.0).cmp(&f.names.country(&b.0)));
        let mod_keys: HashSet<String> = ops::layer_body(f.m, f.to)
            .map(|b| {
                b.map(Field::Opinions)
                    .iter()
                    .map(|e| e.key.clone())
                    .collect()
            })
            .unwrap_or_default();
        let mut set: Option<(String, Option<String>)> = None;
        for (tag, value) in &rows {
            let flag = self.flag(ui, host, tag);
            let changed = mod_keys.contains(tag);
            let game = game_map
                .get(tag)
                .map_or("none".to_owned(), |g| format!("{g:+}"));
            let name = f.names.country(tag);
            let r = w::field_row(ui, &name, changed, &game, None, flag.as_ref(), |ui| {
                let mut x = *value as i64;
                let r = ui.add(egui::DragValue::new(&mut x).range(-200..=200).speed(0.3));
                let label = format!("Opinion of {name}");
                r.widget_info(|| WidgetInfo::labeled(egui::Role::SpinButton, true, &label));
                if r.changed() && x != *value as i64 {
                    set = Some((tag.clone(), Some(x.to_string())));
                }
            });
            if r.reset {
                set = Some((tag.clone(), None));
            }
        }
        if rows.is_empty() {
            w::hint(ui, "No starting opinions.");
        }
        ui.add_space(4.0);
        if w::add_chip(ui, "Add an opinion").clicked() {
            let (text, m, to) = (f.text.to_owned(), f.m.clone(), f.to);
            out.picks.push(PickRequest {
                kind: PickKind::Country,
                current: None,
                constraint: None,
                on_pick: Box::new(move |p| match p {
                    Picked::Country(tag) => {
                        ops::set_map_key(&text, &m, to, Field::Opinions, tag, Some("10"))
                            .into_iter()
                            .collect()
                    }
                    _ => Vec::new(),
                }),
            });
        }
        if let Some((tag, value)) = set {
            out.ops.extend(ops::set_map_key(
                f.text,
                f.m,
                f.to,
                Field::Opinions,
                &tag,
                value.as_deref(),
            ));
        }
    }

    // ---- Flags & variables ----------------------------------------------------

    fn flags_tab(&mut self, ui: &mut Ui, f: &Frame, out: &mut Out) {
        let t = w::theme(ui);
        let p = &t.palette;
        let v = field_view(f, Field::Flags);
        w::caption(ui, "Flags at start");
        let items = list_marks(&v);
        let key = "newFlag".to_owned();
        let mut buffers = std::mem::take(&mut self.buffers);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(5.0, 6.0);
            for (id, mark) in &items {
                let tip_id = id.clone();
                if w::chip(ui, id, *mark, None, &mut |ui: &mut Ui| {
                    ui.label(RichText::new(&tip_id).monospace());
                }) == ChipOut::Toggle
                {
                    let in_game = v.game.list().contains(id);
                    let op = match mark {
                        Mark::Removed => ops::add_item(f.text, f.m, f.to, Field::Flags, id),
                        _ => ops::remove_item(f.text, f.m, f.to, Field::Flags, id, in_game),
                    };
                    out.ops.extend(op);
                }
            }
            let buf = buffers.entry(key.clone()).or_default();
            let r = ui.add(
                egui::TextEdit::singleline(buf)
                    .desired_width(180.0)
                    .hint_text(format!("{}  Add a flag", icon::PLUS)),
            );
            let label = "New flag".to_owned();
            r.widget_info(|| WidgetInfo::labeled(egui::Role::TextInput, true, &label));
            if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                let name = buf.trim().to_owned();
                if fields::is_ident(&name) {
                    out.ops
                        .extend(ops::add_item(f.text, f.m, f.to, Field::Flags, &name));
                    buf.clear();
                }
            }
        });
        self.buffers = buffers;
        if items.is_empty() {
            w::hint(ui, "No country flags are set at start.");
        }

        w::caption(ui, "Variables at start");
        let vv = field_view(f, Field::Variables);
        let game_map: HashMap<String, f64> = vv.game.map().iter().cloned().collect();
        let mod_keys: HashSet<String> = ops::layer_body(f.m, f.to)
            .map(|b| {
                b.map(Field::Variables)
                    .iter()
                    .map(|e| e.key.clone())
                    .collect()
            })
            .unwrap_or_default();
        let mut set: Option<(String, Option<String>)> = None;
        for (name, value) in vv.value.map() {
            let changed = mod_keys.contains(name);
            let game = game_map
                .get(name)
                .map_or("none".to_owned(), |g| fields::number_text(*g));
            let r = w::field_row(ui, name, changed, &game, None, None, |ui| {
                let mut x = *value;
                let r = ui.add(
                    egui::DragValue::new(&mut x)
                        .speed(0.5)
                        .max_decimals(3)
                        .custom_formatter(|v, _| fields::number_text(v)),
                );
                let label = format!("Variable {name}");
                r.widget_info(|| WidgetInfo::labeled(egui::Role::SpinButton, true, &label));
                if r.changed() && (x - value).abs() > 1e-9 {
                    set = Some((name.clone(), Some(fields::number_text(x))));
                }
            });
            if r.reset {
                set = Some((name.clone(), None));
            }
        }
        let key = "newVariable".to_owned();
        let mut buffers = std::mem::take(&mut self.buffers);
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let buf = buffers.entry(key.clone()).or_default();
            let r = ui.add(
                egui::TextEdit::singleline(buf)
                    .desired_width(180.0)
                    .hint_text(format!("{}  Add a variable", icon::PLUS)),
            );
            let label = "New variable".to_owned();
            r.widget_info(|| WidgetInfo::labeled(egui::Role::TextInput, true, &label));
            if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                let name = buf.trim().to_owned();
                if fields::is_ident(&name) {
                    set = Some((name, Some("0".to_owned())));
                    buf.clear();
                }
            }
        });
        self.buffers = buffers;
        if let Some((k, v)) = set {
            out.ops.extend(ops::set_map_key(
                f.text,
                f.m,
                f.to,
                Field::Variables,
                &k,
                v.as_deref(),
            ));
        }

        // Everything else the setup holds, as code.
        let other = f.m.other_ranges();
        if !other.is_empty() {
            w::caption(ui, "Other code in this setup");
            let mut code: String = other
                .iter()
                .map(|r| f.text[r.clone()].to_owned())
                .collect::<Vec<_>>()
                .join("\n");
            uw::CodeBox::new(&mut code)
                .id_salt(self.id().with("other"))
                .read_only(true)
                .rows(other.len().clamp(2, 10))
                .show(ui);
            ui.add_space(4.0);
            if w::small_button(ui, &format!("{}  Edit in the code", icon::CODE)).clicked() {
                out.go_to = Some((f.m.path.file.clone(), other[0].start as u32));
            }
        } else {
            ui.add_space(8.0);
            ui.label(
                RichText::new("Anything else (effects, raw Paradox blocks) can be written in the setup's code.")
                    .color(p.text_faint)
                    .size(12.0),
            );
        }
    }
}

/// How a number input reads.
struct Num<'a> {
    range: (f64, f64),
    speed: f64,
    decimals: usize,
    suffix: &'a str,
}

/// A number input named `label`: while it is dragged the value lives in
/// `buffers` (one edit when the drag ends, not one per frame); typing
/// commits on Enter. Returns the new value when committed.
fn num_input(
    ui: &mut Ui,
    buffers: &mut HashMap<String, String>,
    label: &str,
    current: f64,
    spec: &Num<'_>,
) -> Option<f64> {
    let key = format!("#num/{label}");
    let mut v: f64 = buffers
        .get(&key)
        .and_then(|b| b.parse().ok())
        .unwrap_or(current);
    let r = ui.add(
        egui::DragValue::new(&mut v)
            .range(spec.range.0..=spec.range.1)
            .speed(spec.speed)
            .max_decimals(spec.decimals)
            .custom_formatter(|x, _| {
                let k = 10f64.powi(spec.decimals as i32);
                fields::number_text((x * k).round() / k)
            })
            .suffix(spec.suffix),
    );
    let name = label.to_owned();
    r.widget_info(|| WidgetInfo::labeled(egui::Role::SpinButton, true, &name));
    buffers.insert(key.clone(), v.to_string());
    let done = r.drag_stopped() || (r.changed() && !r.dragged());
    if done || (!r.dragged() && !r.has_focus() && !r.changed()) {
        buffers.remove(&key);
    }
    (done && (v - current).abs() > 1e-9).then_some(v)
}

/// The state of one field this frame.
fn field_view(f: &Frame, field: Field) -> FieldView {
    let src = effective::sources(f.m, field, f.date, f.dlc);
    let code = match field.kind() {
        fields::FieldKind::List if !src.is_empty() => Some((
            src.iter()
                .map(|(e, _)| f.text[e.range.clone()].trim())
                .collect::<Vec<_>>()
                .join("   "),
            src[0].0.range.start as u32,
        )),
        _ => src.last().map(|(e, _)| {
            let line = f.text[e.range.clone()].trim().to_owned();
            (line, e.range.start as u32)
        }),
    };
    // Map fields: the block's first entry is where the code is.
    let code = match field.kind() {
        fields::FieldKind::Map => ops::layer_body(f.m, f.to)
            .and_then(|b| b.group_at(field.path()))
            .map(|g| {
                (
                    f.text[g.range.clone()].trim().to_owned(),
                    g.range.start as u32,
                )
            })
            .or(code),
        _ => code,
    };
    FieldView {
        changed: !src.is_empty(),
        game: effective::get(f.game, field),
        value: effective::get(f.eff, field),
        code,
    }
}

/// The date of the change a field's value comes from, when it is not the
/// bookmark shown (a 1936 change carried to 1939).
fn carried_from(f: &Frame, field: Field) -> Option<Date> {
    if f.to == Where::Base {
        return None;
    }
    let src = effective::sources(f.m, field, f.date, f.dlc);
    let (_, date) = src.last()?;
    match date {
        Some(d) if *d == f.date => None,
        Some(d) => Some(*d),
        None => Some(f.first),
    }
}

/// Ideologies in the usual order (the common four first), then the rest
/// by name.
fn ordered(map: &[(String, f64)]) -> Vec<(String, f64)> {
    const USUAL: [&str; 4] = ["democratic", "fascism", "communism", "neutrality"];
    let mut v = map.to_vec();
    v.sort_by_key(|(k, _)| {
        (
            USUAL.iter().position(|u| u == k).unwrap_or(USUAL.len()),
            k.clone(),
        )
    });
    v
}

/// The items of a list field with how each reads: the mod's list, then
/// the game's items it removed.
fn list_marks(v: &FieldView) -> Vec<(String, Mark)> {
    let game = v.game.list();
    let mut out: Vec<(String, Mark)> = v
        .value
        .list()
        .iter()
        .map(|id| {
            (
                id.clone(),
                if game.contains(id) {
                    Mark::Game
                } else {
                    Mark::Added
                },
            )
        })
        .collect();
    for id in game {
        if !v.value.list().contains(id) {
            out.push((id.clone(), Mark::Removed));
        }
    }
    out
}

/// "game: …" and the reset for a whole list; `(show code, reset)`.
fn list_footer(ui: &mut Ui, v: &FieldView) -> (bool, bool) {
    if !v.changed {
        return (false, false);
    }
    let t = w::theme(ui);
    let mut out = (false, false);
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(8.0, 8.0), Sense::hover());
        w::dot(ui, r.center());
        let code = v.code.as_ref().map_or("", |c| c.0.as_str());
        let r = ui
            .add(
                egui::Label::new(
                    RichText::new(code)
                        .monospace()
                        .size(12.0)
                        .color(t.palette.text_weak),
                )
                .truncate()
                .sense(Sense::click()),
            )
            .on_hover_text("Click to show it in the code");
        out.0 = r.clicked();
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            out.1 = w::reset_button_for(ui, "list").clicked();
        });
    });
    out
}

/// "Reset to game": the change that decides the field's value goes.
fn reset_op(f: &Frame, field: Field) -> Option<EditOp> {
    let src = effective::sources(f.m, field, f.date, f.dlc);
    let (entry, date): (&Entry, Option<Date>) = *src.last()?;
    let w = match date {
        None => Where::Base,
        Some(d) => Where::At(d),
    };
    ops::reset_field(f.text, f.m, w, field).or_else(|| Some(ops::reset(f.text, f.m, entry)))
}

/// How a value is written in MARCH for `field` (scalars).
fn value_code(field: Field, v: &Value) -> Option<String> {
    Some(match (field, v) {
        (Field::Capital, Value::Int(id)) => fields::state_text(*id as u32),
        (Field::Stability | Field::WarSupport, Value::Num(x)) => fields::percent_text(*x),
        (_, Value::Int(n)) => n.to_string(),
        (_, Value::Num(x)) => fields::number_text(*x),
        (_, Value::Bool(b)) => b.to_string(),
        (_, Value::Date(d)) => fields::date_text(*d),
        (Field::FactionName, Value::Text(t)) => march_studio_inspector::model::text::quote(t),
        (Field::Leader, Value::Text(t)) => format!("{}{t}", fields::GAME_PREFIX),
        (_, Value::Text(t)) => t.clone(),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_read_well() {
        assert_eq!(humanize("infantry_weapons1"), "Infantry weapons 1");
        assert_eq!(humanize("HubertPierlot"), "Hubert Pierlot");
        assert_eq!(humanize("game.democratic"), "Democratic");
        assert_eq!(
            string_field("spirit X {\n    name = \"War Economy\"\n}", "name").as_deref(),
            Some("War Economy")
        );
        assert_eq!(
            block_lines(
                "spirit X {\n  modifiers {\n    stability = 5%\n    war_support = 2%\n  }\n}",
                "modifiers"
            ),
            ["stability = 5%", "war_support = 2%"]
        );
    }
}
