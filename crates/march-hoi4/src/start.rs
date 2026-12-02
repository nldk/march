//! Starting positions read from the game's history files (Studio part 4,
//! [`march_gamepack::start::StartData`]): `history/countries/<TAG> - *.txt`,
//! `history/states/<id>-*.txt`, the bookmarks of `common/bookmarks` and the
//! DLC list of `dlc_metadata/dlc_info`.
//!
//! DLC conditions ([`Hoi4Cond`]): an `if`'s `limit` is a DLC branch when it
//! tests `has_dlc`, also inside `NOT` / `OR` / `AND` (any case); the player
//! takes it when the condition holds for their [`DlcSet`]. Other conditions
//! in such a limit count as true.

use march_gamepack::start::{Bookmark, CountryStart, Date, DlcSet, Faction, StartData, StateStart};
use march_pdx::patch::{CondEval, view};
use march_pdx::{PdxNode, PdxValue};
use std::path::{Path, PathBuf};

/// The game's DLC conditions for a player owning `dlc` (`None`: only
/// [`CondEval::is_dlc_branch`] is asked, e.g. when patching).
pub struct Hoi4Cond<'a> {
    pub dlc: Option<&'a DlcSet>,
}

fn is_key(node: &PdxNode, key: &str) -> bool {
    node.key.eq_ignore_ascii_case(key)
}

fn block(value: &PdxValue) -> &[PdxNode] {
    match value {
        PdxValue::Block(nodes) => nodes,
        _ => &[],
    }
}

fn text(value: &PdxValue) -> Option<String> {
    match value {
        PdxValue::Ident(s) | PdxValue::Str(s) => Some(s.clone()),
        PdxValue::Int(i) => Some(i.to_string()),
        PdxValue::Fixed(f) => Some(f.to_string()),
        _ => None,
    }
}

fn number(value: &PdxValue) -> Option<f64> {
    match value {
        PdxValue::Int(i) => Some(*i as f64),
        PdxValue::Fixed(f) => Some(f.0 as f64 / 1000.0),
        PdxValue::Ident(s) | PdxValue::Str(s) => s.parse().ok(),
        _ => None,
    }
}

fn yes(value: &PdxValue) -> Option<bool> {
    match text(value)?.as_str() {
        "yes" => Some(true),
        "no" => Some(false),
        _ => None,
    }
}

/// Whether `nodes` (a limit, or the body of `NOT` / `OR` / `AND`) tests
/// `has_dlc` anywhere.
fn has_dlc_test(nodes: &[PdxNode]) -> bool {
    nodes.iter().any(|n| {
        is_key(n, "has_dlc")
            || (["NOT", "OR", "AND"].iter().any(|k| is_key(n, k)) && has_dlc_test(block(&n.value)))
    })
}

/// `nodes` as an AND of conditions; `has_dlc` against `dlc`, anything else
/// true.
fn holds(nodes: &[PdxNode], dlc: &DlcSet) -> bool {
    nodes.iter().all(|n| one_holds(n, dlc))
}

fn one_holds(n: &PdxNode, dlc: &DlcSet) -> bool {
    if is_key(n, "has_dlc") {
        return text(&n.value).is_some_and(|d| dlc.contains(&d));
    }
    if is_key(n, "NOT") {
        return !block(&n.value).iter().any(|c| one_holds(c, dlc));
    }
    if is_key(n, "OR") {
        return block(&n.value).iter().any(|c| one_holds(c, dlc));
    }
    if is_key(n, "AND") {
        return holds(block(&n.value), dlc);
    }
    true
}

impl CondEval for Hoi4Cond<'_> {
    fn is_dlc_branch(&self, limit: &[PdxNode]) -> bool {
        has_dlc_test(limit)
    }

    fn takes(&self, limit: &[PdxNode]) -> bool {
        match self.dlc {
            Some(dlc) => holds(limit, dlc),
            None => true,
        }
    }
}

/// HOI4's [`StartData`] over one install.
pub struct Hoi4Start {
    install: PathBuf,
}

impl Hoi4Start {
    pub fn new(install: &Path) -> Hoi4Start {
        Hoi4Start {
            install: install.to_owned(),
        }
    }

    /// The file of `dir` (relative to the install) whose name is `id`
    /// followed by `sep` characters (`BEL - Belgium.txt`, `6-Belgium.txt`).
    fn named_file(&self, dir: &str, id: &str, digits: bool) -> Option<PathBuf> {
        let found = super::game::files(&self.install.join(dir), "txt")
            .into_iter()
            .filter_map(|p| Some(p.file_name()?.to_str()?.to_owned()))
            .find(|name| {
                let Some(rest) = name.strip_prefix(id) else {
                    return false;
                };
                let next = rest.chars().next();
                if digits {
                    // `6-…`, not `60-…`.
                    !next.is_some_and(|c| c.is_ascii_digit())
                } else {
                    // `BEL - …` / `BEL-…`, not `BELX…`.
                    next.is_some_and(|c| c == ' ' || c == '-' || c == '.')
                }
            })?;
        Some(Path::new(dir).join(found))
    }
}

/// `1936.1.1.12` → 1936.1.1.
fn bookmark_date(text: &str) -> Option<Date> {
    let parts: Vec<&str> = text.split('.').take(3).collect();
    Date::parse(&parts.join("."))
}

impl StartData for Hoi4Start {
    fn dlcs(&self) -> Vec<String> {
        super::game_enums::dlc_names(&self.install)
    }

    fn bookmarks(&self) -> Vec<Bookmark> {
        let mut out: Vec<Bookmark> = Vec::new();
        for path in super::game::files(&self.install.join("common/bookmarks"), "txt") {
            for top in super::game::script(&path) {
                if top.key != "bookmarks" {
                    continue;
                }
                for b in block(&top.value).iter().filter(|b| b.key == "bookmark") {
                    let field = |k: &str| {
                        block(&b.value)
                            .iter()
                            .find(|n| n.key == k)
                            .and_then(|n| text(&n.value))
                    };
                    let (Some(name), Some(date)) =
                        (field("name"), field("date").and_then(|d| bookmark_date(&d)))
                    else {
                        continue;
                    };
                    if !out.iter().any(|o| o.date == date && o.name == name) {
                        out.push(Bookmark { name, date });
                    }
                }
            }
        }
        out.sort_by(|a, b| a.date.cmp(&b.date).then_with(|| a.name.cmp(&b.name)));
        out
    }

    fn country_file(&self, tag: &str) -> Option<PathBuf> {
        self.named_file("history/countries", tag, false)
    }

    fn state_file(&self, id: u32) -> Option<PathBuf> {
        self.named_file("history/states", &id.to_string(), true)
    }

    fn read_country(&self, nodes: &[PdxNode], at: Date, dlc: &DlcSet) -> CountryStart {
        read_country(nodes, at, dlc)
    }

    fn read_state(&self, nodes: &[PdxNode], at: Date, dlc: &DlcSet) -> StateStart {
        read_state(nodes, at, dlc)
    }

    /// With the starting army of the OOB files the country file names
    /// (`crate::army::read_army_start`).
    fn read_country_start(
        &self,
        tag: &str,
        nodes: &[PdxNode],
        at: Date,
        dlc: &DlcSet,
    ) -> CountryStart {
        let mut c = read_country(nodes, at, dlc);
        c.army = crate::army::read_army_start(&self.install, tag, nodes, at, dlc);
        c
    }

    fn conditions<'a>(&'a self, dlc: Option<&'a DlcSet>) -> Box<dyn CondEval + 'a> {
        Box::new(Hoi4Cond { dlc })
    }
}

/// Items of `key = X` or `key = { X Y }`.
fn items(value: &PdxValue) -> Vec<String> {
    match value {
        PdxValue::Block(nodes) => nodes
            .iter()
            .filter(|n| n.key.is_empty())
            .filter_map(|n| text(&n.value))
            .collect(),
        v => text(v).into_iter().collect(),
    }
}

fn push_unique(list: &mut Vec<String>, item: String) {
    if !list.contains(&item) {
        list.push(item);
    }
}

fn remove(list: &mut Vec<String>, item: &str) {
    list.retain(|x| x != item);
}

/// A country's start (contract 2 §8): the file's effects in order, as far
/// as they set something [`CountryStart`] holds.
pub fn read_country(nodes: &[PdxNode], at: Date, dlc: &DlcSet) -> CountryStart {
    let cond = Hoi4Cond { dlc: Some(dlc) };
    let nodes = view(nodes, &at.to_string(), &cond);
    let mut c = CountryStart::default();
    country_effects(&nodes, &mut c);
    c
}

fn country_effects(nodes: &[PdxNode], c: &mut CountryStart) {
    for n in nodes {
        let v = &n.value;
        match n.key.as_str() {
            "capital" => c.capital = number(v).map(|x| x as u32),
            "set_stability" => c.stability = number(v),
            "set_war_support" => c.war_support = number(v),
            "set_research_slots" => c.research_slots = number(v).map(|x| x as u32),
            "set_convoys" => c.convoys = number(v).map(|x| x as u32),
            "set_politics" => {
                for p in block(v) {
                    match p.key.as_str() {
                        "ruling_party" => c.politics.ruling = text(&p.value),
                        "last_election" => {
                            c.politics.last_election = text(&p.value).and_then(|d| Date::parse(&d))
                        }
                        "election_frequency" => {
                            c.politics.election_frequency = number(&p.value).map(|x| x as u32)
                        }
                        "elections_allowed" => c.politics.elections_allowed = yes(&p.value),
                        _ => {}
                    }
                }
            }
            "set_popularities" => {
                c.politics.popularity = block(v)
                    .iter()
                    .filter_map(|p| Some((p.key.clone(), number(&p.value)? / 100.0)))
                    .collect();
            }
            "recruit_character" => {
                for i in items(v) {
                    push_unique(&mut c.recruited, i);
                }
            }
            "retire_character" => {
                for i in items(v) {
                    remove(&mut c.recruited, &i);
                }
            }
            "promote_character" => {
                let id = match v {
                    PdxValue::Block(b) => b
                        .iter()
                        .find(|n| n.key == "character")
                        .and_then(|n| text(&n.value)),
                    v => text(v),
                };
                if let Some(id) = id {
                    push_unique(&mut c.recruited, id.clone());
                    c.leader = Some(id);
                }
            }
            "add_ideas" => {
                for i in items(v) {
                    push_unique(&mut c.spirits, i);
                }
            }
            "remove_ideas" => {
                for i in items(v) {
                    remove(&mut c.spirits, &i);
                }
            }
            "set_technology" => {
                for t in block(v) {
                    if !t.key.is_empty() && number(&t.value).is_some_and(|x| x > 0.0) {
                        push_unique(&mut c.research, t.key.clone());
                    }
                }
            }
            "give_guarantee" => {
                for i in items(v) {
                    push_unique(&mut c.diplomacy.guarantees, i);
                }
            }
            "set_autonomy" => {
                let field = |k: &str| {
                    block(v)
                        .iter()
                        .find(|n| n.key == k)
                        .and_then(|n| text(&n.value))
                };
                if let (Some(target), Some(level)) = (field("target"), field("autonomous_state")) {
                    c.diplomacy.puppets.retain(|(t, _)| t != &target);
                    c.diplomacy.puppets.push((target, level));
                }
            }
            "create_faction" | "create_faction_from_template" => {
                let name = match v {
                    PdxValue::Block(b) => b
                        .iter()
                        .find(|n| n.key == "name" || n.key == "template")
                        .and_then(|n| text(&n.value)),
                    v => text(v),
                };
                c.diplomacy.faction = Some(Faction {
                    name: name.unwrap_or_default(),
                    leader: String::new(),
                    members: Vec::new(),
                });
            }
            "add_to_faction" => {
                if let Some(f) = &mut c.diplomacy.faction {
                    for i in items(v) {
                        push_unique(&mut f.members, i);
                    }
                }
            }
            "add_opinion_modifier" => {
                if let Some(target) = block(v)
                    .iter()
                    .find(|n| n.key == "target")
                    .and_then(|n| text(&n.value))
                {
                    c.diplomacy.opinions.entry(target).or_insert(0);
                }
            }
            "set_country_flag" => {
                let flag = match v {
                    PdxValue::Block(b) => b
                        .iter()
                        .find(|n| n.key == "flag")
                        .and_then(|n| text(&n.value)),
                    v => text(v),
                };
                if let Some(f) = flag {
                    push_unique(&mut c.flags, f);
                }
            }
            "clr_country_flag" => {
                if let Some(f) = text(v) {
                    remove(&mut c.flags, &f);
                }
            }
            "set_variable" => {
                let b = block(v);
                let named = |k: &str| b.iter().find(|n| n.key == k);
                match (named("var"), named("value")) {
                    (Some(var), Some(value)) => {
                        if let (Some(k), Some(x)) = (text(&var.value), number(&value.value)) {
                            c.variables.insert(k, x);
                        }
                    }
                    _ => {
                        for n in b.iter().filter(|n| !n.key.is_empty()) {
                            if let Some(x) = number(&n.value) {
                                c.variables.insert(n.key.clone(), x);
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }
}

/// A state's setup: `state = { … history = { … } }`.
pub fn read_state(nodes: &[PdxNode], at: Date, dlc: &DlcSet) -> StateStart {
    let mut s = StateStart::default();
    let Some(state) = nodes.iter().find(|n| n.key == "state") else {
        return s;
    };
    for n in block(&state.value) {
        match n.key.as_str() {
            "manpower" => s.manpower = number(&n.value).map(|x| x as u64),
            "state_category" => s.category = text(&n.value),
            "resources" => {
                s.resources = block(&n.value)
                    .iter()
                    .filter_map(|r| Some((r.key.clone(), number(&r.value)?)))
                    .collect();
            }
            _ => {}
        }
    }
    let Some(history) = block(&state.value).iter().find(|n| n.key == "history") else {
        return s;
    };
    let cond = Hoi4Cond { dlc: Some(dlc) };
    for n in view(block(&history.value), &at.to_string(), &cond) {
        let v = &n.value;
        match n.key.as_str() {
            "owner" => s.owner = text(v),
            "controller" => s.controller = text(v),
            "add_core_of" => {
                if let Some(t) = text(v) {
                    push_unique(&mut s.cores, t);
                }
            }
            "remove_core_of" => {
                if let Some(t) = text(v) {
                    remove(&mut s.cores, &t);
                }
            }
            "add_claim_by" => {
                if let Some(t) = text(v) {
                    push_unique(&mut s.claims, t);
                }
            }
            "remove_claim_by" => {
                if let Some(t) = text(v) {
                    remove(&mut s.claims, &t);
                }
            }
            "victory_points" => {
                let vals: Vec<f64> = block(v).iter().filter_map(|i| number(&i.value)).collect();
                if let [p, x] = vals[..] {
                    s.victory_points.insert(p as u32, x);
                }
            }
            "buildings" => {
                for b in block(v) {
                    match &b.value {
                        PdxValue::Block(inner) => {
                            let Ok(p) = b.key.parse::<u32>() else {
                                continue;
                            };
                            let entry = s.province_buildings.entry(p).or_default();
                            for pb in inner {
                                if let Some(x) = number(&pb.value) {
                                    entry.insert(pb.key.clone(), x as u32);
                                }
                            }
                        }
                        value => {
                            if let Some(x) = number(value) {
                                s.buildings.insert(b.key.clone(), x as u32);
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }
    s
}
