//! A state's 1936 setup as MARCH text (Studio part 4, track F): every
//! `setup State(n) { … }` declaration of the project, what it changes on
//! top of the game's state, and the smallest text edits that write a
//! change back.
//!
//! ```text
//! setup State(6) { // Flanders
//!     owner = HOL
//!     cores += [HOL]
//!     cores -= [BEL]
//!     claims += [GER]
//!     category = city
//!     manpower = 1200000
//!     buildings {
//!         arms_factory = 2
//!     }
//!     resources { steel = 6 }
//!     victoryPoints { Province(6446) = 10 }
//!     at 1939.1.1 { owner = GER }      // kept as written
//! }
//! ```
//!
//! Semantics (spec part 4 §3): a plain assignment replaces the game's value,
//! `+=` / `-=` add to or take from the game's list, anything not written is
//! the game's. Entries this module does not edit (`at …`, `withDlc …`,
//! `provinceBuildings …`, comments) are kept byte for byte.
//!
//! The text is read with a small scanner of its own (strings, comments,
//! nesting), not the MARCH parser, so it works before and after the
//! language pins the construct. Keywords and field names are the constants
//! below: the one place to change if the language names them differently.
//!
//! The game's value of a state is the loaded map's (`march_map::State`,
//! read as a player with every DLC), as the pinned
//! [`march_gamepack::start::StateStart`]; [`apply`] gives the state as the
//! mod starts it.

use march_edit::EditOp;
use march_gamepack::start::StateStart;
use march_project::ids::IdRegistry;
use std::collections::BTreeMap;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// The construct keyword.
pub const KEYWORD: &str = "setup";
/// The state reference in the header: `State(6)`.
pub const STATE_CALL: &str = "State";
/// The province reference in `victoryPoints`: `Province(6446)`.
pub const PROVINCE_CALL: &str = "Province";
/// Where new state setups go when the project has none yet.
pub const DEFAULT_FILE: &str = "src/map.march";
/// The construct keyword of a new state: `state Kempen { … }` (Studio
/// part 5).
pub const NEW_STATE_KEYWORD: &str = "state";
/// The construct keyword of a province change: `province Province(6446) {
/// terrain = forest }`.
pub const PROVINCE_KEYWORD: &str = "province";

/// Field names of a state setup.
pub mod field {
    pub const OWNER: &str = "owner";
    pub const CONTROLLER: &str = "controller";
    pub const CORES: &str = "cores";
    pub const CLAIMS: &str = "claims";
    pub const CATEGORY: &str = "category";
    pub const MANPOWER: &str = "manpower";
    pub const BUILDINGS: &str = "buildings";
    pub const RESOURCES: &str = "resources";
    pub const VICTORY_POINTS: &str = "victoryPoints";
    /// `provinces += [Province(a)]` / `-=` in a setup, `provinces = [...]`
    /// in a new state.
    pub const PROVINCES: &str = "provinces";
    /// A new state's name (`name = "Kempen"`).
    pub const NAME: &str = "name";
    /// A province's terrain.
    pub const TERRAIN: &str = "terrain";
    /// `provinceBuildings Province(6446) { naval_base = 3 }`.
    pub const PROVINCE_BUILDINGS: &str = "provinceBuildings";
}

/// Section keywords of a state setup (`at 1939.1.1 { … }`, `withDlc "…" {
/// … }`): entries in them are kept as written, but those for a province
/// move with it.
pub const SECTIONS: &[&str] = &["at", "withDlc", "withoutDlc"];

/// A field of the state card, for "changed" marks and per-field reset.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Field {
    Owner,
    Controller,
    Cores,
    Claims,
    Category,
    Manpower,
    Building(String),
    Resource(String),
    VictoryPoints(u32),
    Provinces,
}

/// What a setup changes, as written.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Changes {
    pub owner: Option<String>,
    pub controller: Option<String>,
    pub cores_add: Vec<String>,
    pub cores_remove: Vec<String>,
    pub claims_add: Vec<String>,
    pub claims_remove: Vec<String>,
    pub category: Option<String>,
    pub manpower: Option<u64>,
    pub buildings: BTreeMap<String, u32>,
    pub resources: BTreeMap<String, f64>,
    pub victory_points: BTreeMap<u32, f64>,
    /// Provinces moved into the state (`provinces += […]`).
    pub provinces_add: Vec<u32>,
    /// Provinces taken out of it (`provinces -= […]`; Studio never writes
    /// these, but keeps them).
    pub provinces_remove: Vec<u32>,
}

impl Changes {
    /// Nothing changed.
    pub fn is_empty(&self) -> bool {
        *self == Changes::default()
    }

    /// Whether `f` differs from the game.
    pub fn changes(&self, f: &Field) -> bool {
        match f {
            Field::Owner => self.owner.is_some(),
            Field::Controller => self.controller.is_some(),
            Field::Cores => !self.cores_add.is_empty() || !self.cores_remove.is_empty(),
            Field::Claims => !self.claims_add.is_empty() || !self.claims_remove.is_empty(),
            Field::Category => self.category.is_some(),
            Field::Manpower => self.manpower.is_some(),
            Field::Building(b) => self.buildings.contains_key(b),
            Field::Resource(r) => self.resources.contains_key(r),
            Field::VictoryPoints(p) => self.victory_points.contains_key(p),
            Field::Provinces => !self.provinces_add.is_empty() || !self.provinces_remove.is_empty(),
        }
    }

    /// Back to the game's value of `f`.
    pub fn reset(&mut self, f: &Field) {
        match f {
            Field::Owner => self.owner = None,
            Field::Controller => self.controller = None,
            Field::Cores => {
                self.cores_add.clear();
                self.cores_remove.clear();
            }
            Field::Claims => {
                self.claims_add.clear();
                self.claims_remove.clear();
            }
            Field::Category => self.category = None,
            Field::Manpower => self.manpower = None,
            Field::Building(b) => {
                self.buildings.remove(b);
            }
            Field::Resource(r) => {
                self.resources.remove(r);
            }
            Field::VictoryPoints(p) => {
                self.victory_points.remove(p);
            }
            Field::Provinces => {
                self.provinces_add.clear();
                self.provinces_remove.clear();
            }
        }
    }

    /// The owner becomes `tag` (written only when the game's differs).
    pub fn set_owner(&mut self, game: &StateStart, tag: Option<&str>) {
        self.owner = tag
            .filter(|t| game.owner.as_deref() != Some(*t))
            .map(str::to_owned);
    }

    /// The controller becomes `tag`; `None`: the owner controls it.
    pub fn set_controller(&mut self, game: &StateStart, tag: Option<&str>) {
        let owner_now = self.owner.as_deref().or(game.owner.as_deref());
        // The game's controller still holds when the owner is the game's.
        let game_controller = if self.owner.is_some() {
            None
        } else {
            game.controller.as_deref()
        };
        let wanted = tag.filter(|t| Some(*t) != owner_now);
        self.controller = (wanted != game_controller)
            .then(|| wanted.or(owner_now).map(str::to_owned))
            .flatten();
    }

    pub fn add_core(&mut self, game: &StateStart, tag: &str) {
        add_item(
            &mut self.cores_add,
            &mut self.cores_remove,
            &game.cores,
            tag,
        );
    }

    pub fn remove_core(&mut self, game: &StateStart, tag: &str) {
        remove_item(
            &mut self.cores_add,
            &mut self.cores_remove,
            &game.cores,
            tag,
        );
    }

    pub fn add_claim(&mut self, game: &StateStart, tag: &str) {
        add_item(
            &mut self.claims_add,
            &mut self.claims_remove,
            &game.claims,
            tag,
        );
    }

    pub fn remove_claim(&mut self, game: &StateStart, tag: &str) {
        remove_item(
            &mut self.claims_add,
            &mut self.claims_remove,
            &game.claims,
            tag,
        );
    }

    /// The cores become exactly `tags`.
    pub fn set_cores(&mut self, game: &StateStart, tags: &[String]) {
        let now = apply(game, self).cores;
        for t in now.iter().filter(|t| !tags.contains(t)) {
            self.remove_core(game, t);
        }
        for t in tags {
            self.add_core(game, t);
        }
    }

    /// The claims become exactly `tags`.
    pub fn set_claims(&mut self, game: &StateStart, tags: &[String]) {
        let now = apply(game, self).claims;
        for t in now.iter().filter(|t| !tags.contains(t)) {
            self.remove_claim(game, t);
        }
        for t in tags {
            self.add_claim(game, t);
        }
    }

    pub fn set_category(&mut self, game: &StateStart, category: &str) {
        self.category = (game.category.as_deref() != Some(category)).then(|| category.to_owned());
    }

    pub fn set_manpower(&mut self, game: &StateStart, manpower: u64) {
        self.manpower = (game.manpower != Some(manpower)).then_some(manpower);
    }

    pub fn set_building(&mut self, game: &StateStart, building: &str, level: u32) {
        if game.buildings.get(building).copied().unwrap_or(0) == level {
            self.buildings.remove(building);
        } else {
            self.buildings.insert(building.to_owned(), level);
        }
    }

    pub fn set_resource(&mut self, game: &StateStart, resource: &str, amount: f64) {
        let was = game.resources.get(resource).copied().unwrap_or(0.0);
        if (was - amount).abs() < 1e-9 {
            self.resources.remove(resource);
        } else {
            self.resources.insert(resource.to_owned(), amount);
        }
    }

    pub fn set_victory_points(&mut self, game: &StateStart, province: u32, points: f64) {
        let was = game.victory_points.get(&province).copied().unwrap_or(0.0);
        if (was - points).abs() < 1e-9 {
            self.victory_points.remove(&province);
        } else {
            self.victory_points.insert(province, points);
        }
    }

    /// The owner brush: the state goes to `tag` (and, with `core`, becomes
    /// its core).
    pub fn paint(&mut self, game: &StateStart, tag: &str, core: bool) {
        let owner_was = self.owner.clone().or_else(|| game.owner.clone());
        if owner_was.as_deref() != Some(tag) {
            self.set_owner(game, Some(tag));
            // A new owner controls the state (spec §3): the old
            // controller entry, if any, goes.
            self.controller = None;
        }
        if core {
            self.add_core(game, tag);
        }
    }
}

fn add_item(add: &mut Vec<String>, remove: &mut Vec<String>, game: &[String], tag: &str) {
    if let Some(i) = remove.iter().position(|t| t == tag) {
        remove.remove(i);
    } else if !game.iter().any(|t| t == tag) && !add.iter().any(|t| t == tag) {
        add.push(tag.to_owned());
    }
}

fn remove_item(add: &mut Vec<String>, remove: &mut Vec<String>, game: &[String], tag: &str) {
    if let Some(i) = add.iter().position(|t| t == tag) {
        add.remove(i);
    } else if game.iter().any(|t| t == tag) && !remove.iter().any(|t| t == tag) {
        remove.push(tag.to_owned());
    }
}

/// The state as the mod starts it: the game's with `ch` applied.
pub fn apply(game: &StateStart, ch: &Changes) -> StateStart {
    let mut s = game.clone();
    if let Some(o) = &ch.owner {
        if game.owner.as_ref() != Some(o) {
            // A new owner controls it unless a controller is written.
            s.controller = None;
        }
        s.owner = Some(o.clone());
    }
    if let Some(c) = &ch.controller {
        s.controller = (s.owner.as_ref() != Some(c)).then(|| c.clone());
    }
    let list = |base: &mut Vec<String>, add: &[String], remove: &[String]| {
        base.retain(|t| !remove.contains(t));
        for t in add {
            if !base.contains(t) {
                base.push(t.clone());
            }
        }
    };
    list(&mut s.cores, &ch.cores_add, &ch.cores_remove);
    list(&mut s.claims, &ch.claims_add, &ch.claims_remove);
    if let Some(c) = &ch.category {
        s.category = Some(c.clone());
    }
    if let Some(m) = ch.manpower {
        s.manpower = Some(m);
    }
    for (k, v) in &ch.buildings {
        if *v == 0 {
            s.buildings.remove(k);
        } else {
            s.buildings.insert(k.clone(), *v);
        }
    }
    for (k, v) in &ch.resources {
        if *v == 0.0 {
            s.resources.remove(k);
        } else {
            s.resources.insert(k.clone(), *v);
        }
    }
    for (k, v) in &ch.victory_points {
        if *v == 0.0 {
            s.victory_points.remove(k);
        } else {
            s.victory_points.insert(*k, *v);
        }
    }
    s
}

/// The game's setup of a loaded map state.
pub fn start_of(s: &march_map::State) -> StateStart {
    StateStart {
        owner: s.owner.clone(),
        controller: s.controller.clone().filter(|c| Some(c) != s.owner.as_ref()),
        cores: s.cores.clone(),
        claims: s.claims.clone(),
        category: s.category.clone(),
        manpower: Some(s.manpower.max(0) as u64),
        buildings: s
            .buildings
            .iter()
            .map(|(k, v)| (k.clone(), (*v).max(0) as u32))
            .collect(),
        province_buildings: s
            .province_buildings
            .iter()
            .map(|(p, b)| {
                let b = b.iter().map(|(k, v)| (k.clone(), (*v).max(0) as u32));
                (*p, b.collect())
            })
            .collect(),
        victory_points: s.victory_points.iter().copied().collect(),
        resources: s.resources.clone(),
    }
}

/// `base` (a loaded map state) with the setup values of `start`.
pub fn to_map_state(base: &march_map::State, start: &StateStart) -> march_map::State {
    let mut s = base.clone();
    s.owner = start.owner.clone();
    s.controller = start.controller.clone();
    s.cores = start.cores.clone();
    s.claims = start.claims.clone();
    s.category = start.category.clone();
    s.manpower = start.manpower.map_or(base.manpower, |m| m as i64);
    s.buildings = start
        .buildings
        .iter()
        .map(|(k, v)| (k.clone(), *v as i64))
        .collect();
    s.resources = start.resources.clone();
    // The game's order first, new provinces after.
    let mut vps: Vec<(u32, f64)> = base
        .victory_points
        .iter()
        .filter_map(|(p, _)| Some((*p, *start.victory_points.get(p)?)))
        .collect();
    for (p, v) in &start.victory_points {
        if !vps.iter().any(|(q, _)| q == p) {
            vps.push((*p, *v));
        }
    }
    s.victory_points = vps;
    s
}

// ---- reading ------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Op {
    Set,
    Add,
    Remove,
}

#[derive(Debug, Clone, PartialEq)]
enum Kind {
    Assign {
        key: String,
        op: Op,
        value: Range<usize>,
    },
    Block {
        key: String,
        /// Just after `{` .. the `}`.
        body: Range<usize>,
        entries: Vec<Entry>,
    },
    /// Kept as written (dated and DLC blocks, province buildings, …).
    Other,
}

#[derive(Debug, Clone, PartialEq)]
struct Entry {
    /// The entry's own text (no surrounding blanks or trailing comment).
    span: Range<usize>,
    kind: Kind,
}

/// One `setup State(n) { … }` declaration.
#[derive(Debug, Clone, PartialEq)]
pub struct StateSetup {
    pub state: u32,
    pub file: PathBuf,
    /// The declaration, `setup` to `}`.
    pub span: Range<usize>,
    /// Just after `{` .. the `}`.
    body: Range<usize>,
    entries: Vec<Entry>,
    pub changes: Changes,
    /// Entries kept as written (`at …`, `withDlc …`, …).
    pub kept: usize,
}

impl StateSetup {
    /// The line the declaration starts on (1-based), for "show in code".
    pub fn line(&self, text: &str) -> usize {
        text[..self.span.start.min(text.len())]
            .matches('\n')
            .count()
            + 1
    }
}

/// One `state Kempen { … }` declaration: a state the mod adds (Studio
/// part 5). Its fields are a state setup's, against an empty state.
#[derive(Debug, Clone, PartialEq)]
pub struct NewState {
    /// The identifier code refers to it by (`Kempen`).
    pub ident: String,
    pub file: PathBuf,
    /// The declaration, `state` to `}`.
    pub span: Range<usize>,
    body: Range<usize>,
    entries: Vec<Entry>,
    /// `name = "…"`, unquoted.
    pub name: Option<String>,
    /// `provinces = [Province(a), …]`, in the written order.
    pub provinces: Vec<u32>,
    /// Owner, cores, category, buildings… as written.
    pub changes: Changes,
    /// Entries kept as written.
    pub kept: usize,
}

impl NewState {
    /// What it says, as a [`Write`] wants it.
    pub fn decl(&self) -> NewStateDecl {
        NewStateDecl {
            name: self.name.clone(),
            provinces: self.provinces.clone(),
            changes: self.changes.clone(),
        }
    }

    /// The line the declaration starts on (1-based).
    pub fn line(&self, text: &str) -> usize {
        text[..self.span.start.min(text.len())]
            .matches('\n')
            .count()
            + 1
    }
}

/// One `province Province(n) { … }` declaration.
#[derive(Debug, Clone, PartialEq)]
pub struct ProvinceDecl {
    pub province: u32,
    pub file: PathBuf,
    pub span: Range<usize>,
    body: Range<usize>,
    entries: Vec<Entry>,
    /// `terrain = forest`.
    pub terrain: Option<String>,
    pub kept: usize,
}

/// Every state setup of some documents, by state (the first one when a
/// state has several; [`Setups::duplicates`] lists the others), the new
/// states and the province changes.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Setups {
    pub states: BTreeMap<u32, StateSetup>,
    pub duplicates: Vec<StateSetup>,
    /// `state X { … }` declarations, by module then position (the
    /// order the build numbers them in when it has no stored order).
    pub new_states: Vec<NewState>,
    /// `province Province(n) { … }` declarations, by province (the first).
    pub provinces: BTreeMap<u32, ProvinceDecl>,
}

impl Setups {
    /// Reads every document (project-relative path, text).
    pub fn read<'a>(docs: impl IntoIterator<Item = (&'a Path, &'a str)>) -> Setups {
        let mut out = Setups::default();
        for (path, text) in docs {
            let found = scan(path, text);
            for s in found.setups {
                match out.states.entry(s.state) {
                    std::collections::btree_map::Entry::Occupied(_) => out.duplicates.push(s),
                    std::collections::btree_map::Entry::Vacant(v) => {
                        v.insert(s);
                    }
                }
            }
            for n in found.new_states {
                if !out.new_states.iter().any(|o| o.ident == n.ident) {
                    out.new_states.push(n);
                }
            }
            for d in found.provinces {
                out.provinces.entry(d.province).or_insert(d);
            }
        }
        out.new_states
            .sort_by_cached_key(|s| (module_of(&s.file), s.span.start));
        out
    }

    pub fn get(&self, state: u32) -> Option<&StateSetup> {
        self.states.get(&state)
    }

    /// The new state named `ident`.
    pub fn new_state(&self, ident: &str) -> Option<&NewState> {
        self.new_states.iter().find(|n| n.ident == ident)
    }

    /// A province's terrain as the mod sets it.
    pub fn terrain(&self, province: u32) -> Option<&str> {
        self.provinces.get(&province)?.terrain.as_deref()
    }

    /// Where a new state setup goes: the file with the most of them, else
    /// [`DEFAULT_FILE`].
    pub fn target_file(&self) -> PathBuf {
        let mut count: BTreeMap<&Path, usize> = BTreeMap::new();
        for s in self.states.values() {
            *count.entry(&s.file).or_default() += 1;
        }
        for s in &self.new_states {
            *count.entry(&s.file).or_default() += 1;
        }
        for s in self.provinces.values() {
            *count.entry(&s.file).or_default() += 1;
        }
        count
            .into_iter()
            .max_by(|a, b| a.1.cmp(&b.1).then(b.0.cmp(a.0)))
            .map_or_else(|| PathBuf::from(DEFAULT_FILE), |(f, _)| f.to_owned())
    }
}

/// Bytes of `text` with strings and comments blanked out (same length,
/// newlines kept), so the scanner below only sees code.
fn code_mask(text: &str) -> Vec<u8> {
    let b = text.as_bytes();
    let mut out = b.to_vec();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'"' => {
                let start = i;
                i += 1;
                while i < b.len() && b[i] != b'"' && b[i] != b'\n' {
                    if b[i] == b'\\' {
                        i += 1;
                    }
                    i += 1;
                }
                let end = (i + 1).min(b.len());
                // Keep the quotes, blank the inside.
                for x in out.iter_mut().take(end.saturating_sub(1)).skip(start + 1) {
                    *x = b' ';
                }
                i = end;
            }
            b'/' if b.get(i + 1) == Some(&b'/') => {
                while i < b.len() && b[i] != b'\n' {
                    out[i] = b' ';
                    i += 1;
                }
            }
            b'/' if b.get(i + 1) == Some(&b'*') => {
                while i < b.len() && !(b[i] == b'*' && b.get(i + 1) == Some(&b'/')) {
                    if b[i] != b'\n' {
                        out[i] = b' ';
                    }
                    i += 1;
                }
                for x in out.iter_mut().skip(i).take(2) {
                    *x = b' ';
                }
                i += 2;
            }
            _ => i += 1,
        }
    }
    out
}

fn is_ident(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_'
}

/// The `}` closing the `{` at `open` (in the masked bytes).
fn matching(m: &[u8], open: usize) -> Option<usize> {
    let mut depth = 0usize;
    for (i, &c) in m.iter().enumerate().skip(open) {
        match c {
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => {}
        }
    }
    None
}

fn skip_blank(m: &[u8], mut i: usize) -> usize {
    while i < m.len() && (m[i] == b' ' || m[i] == b'\t' || m[i] == b'\r' || m[i] == b'\n') {
        i += 1;
    }
    i
}

/// The declarations of one file this module reads.
#[derive(Default)]
struct Scanned {
    setups: Vec<StateSetup>,
    new_states: Vec<NewState>,
    provinces: Vec<ProvinceDecl>,
}

/// Which declaration an entry is in (what fields it knows).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DeclKind {
    Setup,
    New,
    Province,
}

/// Whether the keyword `kw` starts at `i` (a whole word).
fn keyword_at(m: &[u8], i: usize, kw: &str) -> bool {
    let kw = kw.as_bytes();
    m[i..].starts_with(kw)
        && (i == 0 || !is_ident(m[i - 1]))
        && m.get(i + kw.len()).is_some_and(|c| !is_ident(*c))
}

/// `Kempen {` after the keyword: the identifier and the `{`.
fn ident_header(m: &[u8], text: &str, at: usize) -> Option<(String, usize)> {
    let i = skip_blank(m, at);
    if !m
        .get(i)
        .is_some_and(|c| c.is_ascii_alphabetic() || *c == b'_')
    {
        return None;
    }
    let end = i + m[i..].iter().take_while(|c| is_ident(**c)).count();
    let open = skip_blank(m, end);
    (m.get(open) == Some(&b'{')).then(|| (text[i..end].to_owned(), open))
}

/// The state setups, new states and province changes of one file.
fn scan(path: &Path, text: &str) -> Scanned {
    let m = code_mask(text);
    let mut out = Scanned::default();
    let mut depth = 0usize;
    let mut i = 0;
    while i < m.len() {
        match m[i] {
            b'{' => depth += 1,
            b'}' => depth = depth.saturating_sub(1),
            _ => {}
        }
        if depth != 0 {
            i += 1;
            continue;
        }
        if keyword_at(&m, i, KEYWORD)
            && let Some((state, open)) = header(&m, text, i + KEYWORD.len(), STATE_CALL)
            && let Some(close) = matching(&m, open)
        {
            let body = open + 1..close;
            let entries = entries(&m, text, body.clone());
            let changes = changes_of(text, &entries);
            let kept = entries
                .iter()
                .filter(|e| !is_known(e, DeclKind::Setup))
                .count();
            out.setups.push(StateSetup {
                state,
                file: path.to_owned(),
                span: i..close + 1,
                body,
                entries,
                changes,
                kept,
            });
            i = close + 1;
            continue;
        }
        if keyword_at(&m, i, NEW_STATE_KEYWORD)
            && let Some((ident, open)) = ident_header(&m, text, i + NEW_STATE_KEYWORD.len())
            && let Some(close) = matching(&m, open)
        {
            let body = open + 1..close;
            let entries = entries(&m, text, body.clone());
            let changes = changes_of(text, &entries);
            let kept = entries
                .iter()
                .filter(|e| !is_known(e, DeclKind::New))
                .count();
            let mut name = None;
            let mut provinces = Vec::new();
            for e in &entries {
                if let Kind::Assign {
                    key,
                    op: Op::Set,
                    value,
                } = &e.kind
                {
                    let v = value_text(text, value);
                    match key.as_str() {
                        // As typed: escapes resolved (written back with
                        // `quote`, so a round trip is stable).
                        field::NAME => {
                            name = Some(
                                super::text::unquote(v)
                                    .unwrap_or_else(|| v.trim_matches('"').to_owned()),
                            )
                        }
                        field::PROVINCES => {
                            provinces = list_items(v)
                                .iter()
                                .filter_map(|k| province_key(k))
                                .collect();
                        }
                        _ => {}
                    }
                }
            }
            out.new_states.push(NewState {
                ident,
                file: path.to_owned(),
                span: i..close + 1,
                body,
                entries,
                name,
                provinces,
                changes,
                kept,
            });
            i = close + 1;
            continue;
        }
        if keyword_at(&m, i, PROVINCE_KEYWORD)
            && let Some((province, open)) =
                header(&m, text, i + PROVINCE_KEYWORD.len(), PROVINCE_CALL)
            && let Some(close) = matching(&m, open)
        {
            let body = open + 1..close;
            let entries = entries(&m, text, body.clone());
            let kept = entries
                .iter()
                .filter(|e| !is_known(e, DeclKind::Province))
                .count();
            let terrain = entries.iter().find_map(|e| match &e.kind {
                Kind::Assign {
                    key,
                    op: Op::Set,
                    value,
                } if key == field::TERRAIN => Some(value_text(text, value).to_owned()),
                _ => None,
            });
            out.provinces.push(ProvinceDecl {
                province,
                file: path.to_owned(),
                span: i..close + 1,
                body,
                entries,
                terrain,
                kept,
            });
            i = close + 1;
            continue;
        }
        i += 1;
    }
    out
}

/// `State(6) {` after the keyword (`call`: `State` or `Province`): the
/// number and the `{`.
fn header(m: &[u8], text: &str, at: usize, call: &str) -> Option<(u32, usize)> {
    let i = skip_blank(m, at);
    let call = call.as_bytes();
    if !m[i..].starts_with(call) {
        return None;
    }
    let i = skip_blank(m, i + call.len());
    if m.get(i) != Some(&b'(') {
        return None;
    }
    let close = i + m[i..].iter().position(|&c| c == b')')?;
    let state: u32 = text[i + 1..close].trim().parse().ok()?;
    let open = skip_blank(m, close + 1);
    (m.get(open) == Some(&b'{')).then_some((state, open))
}

/// The entries of a body: separated by newlines or `;` outside nesting.
fn entries(m: &[u8], text: &str, body: Range<usize>) -> Vec<Entry> {
    let mut out = Vec::new();
    let mut depth = 0i32;
    let mut start = body.start;
    let mut i = body.start;
    let flush = |s: usize, e: usize, out: &mut Vec<Entry>| {
        let mut a = s;
        let mut b = e;
        while a < b && m[a].is_ascii_whitespace() {
            a += 1;
        }
        while b > a && m[b - 1].is_ascii_whitespace() {
            b -= 1;
        }
        if a < b {
            out.push(entry(m, text, a..b));
        }
    };
    while i < body.end {
        match m[i] {
            b'{' | b'[' | b'(' => depth += 1,
            b'}' | b']' | b')' => depth -= 1,
            b'\n' | b';' if depth == 0 => {
                flush(start, i, &mut out);
                start = i + 1;
            }
            _ => {}
        }
        i += 1;
    }
    flush(start, body.end, &mut out);
    out
}

fn entry(m: &[u8], text: &str, span: Range<usize>) -> Entry {
    // The first `=` or `{` outside nesting decides the kind.
    let mut depth = 0i32;
    for i in span.clone() {
        match m[i] {
            b'(' | b'[' => depth += 1,
            b')' | b']' => depth -= 1,
            b'{' if depth == 0 => {
                let key = text[span.start..i].trim().to_owned();
                let Some(close) = matching(m, i).filter(|c| *c < span.end) else {
                    break;
                };
                let simple = key.bytes().all(is_ident);
                let kind = if simple && !key.is_empty() {
                    let body = i + 1..close;
                    Kind::Block {
                        key,
                        entries: entries(m, text, body.clone()),
                        body,
                    }
                } else {
                    Kind::Other
                };
                return Entry { span, kind };
            }
            b'=' if depth == 0 => {
                let (op, key_end) = match i.checked_sub(1).map(|j| m[j]) {
                    Some(b'+') => (Op::Add, i - 1),
                    Some(b'-') => (Op::Remove, i - 1),
                    _ => (Op::Set, i),
                };
                let key = text[span.start..key_end].trim().to_owned();
                let mut v = i + 1;
                while v < span.end && m[v].is_ascii_whitespace() {
                    v += 1;
                }
                return Entry {
                    span: span.clone(),
                    kind: Kind::Assign {
                        key,
                        op,
                        value: v..span.end,
                    },
                };
            }
            _ => {}
        }
    }
    Entry {
        span,
        kind: Kind::Other,
    }
}

fn is_known(e: &Entry, kind: DeclKind) -> bool {
    use field::*;
    if kind == DeclKind::Province {
        return matches!(&e.kind, Kind::Assign { key, op: Op::Set, .. } if key == TERRAIN);
    }
    match &e.kind {
        Kind::Assign { key, op, .. } => match key.as_str() {
            OWNER | CONTROLLER | CATEGORY | MANPOWER => *op == Op::Set,
            CORES | CLAIMS => *op != Op::Set,
            PROVINCES => (*op == Op::Set) == (kind == DeclKind::New),
            NAME => kind == DeclKind::New && *op == Op::Set,
            _ => false,
        },
        Kind::Block { key, .. } => matches!(key.as_str(), BUILDINGS | RESOURCES | VICTORY_POINTS),
        Kind::Other => false,
    }
}

/// `[A, B /* name */]` → `["A", "B"]`.
fn list_items(v: &str) -> Vec<String> {
    let v = v.trim();
    let inner = v
        .strip_prefix('[')
        .and_then(|x| x.strip_suffix(']'))
        .unwrap_or(v);
    let masked = String::from_utf8(code_mask(inner)).unwrap_or_default();
    // Items are separated by commas outside parentheses; a call keeps its
    // spaces (`Province( 6446 )`), plain names split on whitespace too.
    let mut items = Vec::new();
    let (mut depth, mut start) = (0i32, 0);
    let mut push = |item: &str| {
        let item = item.trim();
        if item.contains('(') {
            items.push(item.split_whitespace().collect::<String>());
        } else {
            items.extend(item.split_whitespace().map(str::to_owned));
        }
    };
    for (i, c) in masked.char_indices() {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            ',' if depth == 0 => {
                push(&masked[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    push(&masked[start..]);
    items
}

fn number(v: &str) -> Option<f64> {
    v.trim().replace('_', "").parse().ok()
}

/// `Province(6446)` → 6446.
fn province_key(k: &str) -> Option<u32> {
    let k = k.trim();
    let inner = k.strip_prefix(PROVINCE_CALL)?.trim();
    inner
        .strip_prefix('(')?
        .strip_suffix(')')?
        .trim()
        .parse()
        .ok()
}

fn value_text<'t>(text: &'t str, v: &Range<usize>) -> &'t str {
    // Without a trailing comment.
    let raw = &text[v.clone()];
    let masked = code_mask(raw);
    let end = masked
        .iter()
        .rposition(|c| !c.is_ascii_whitespace())
        .map_or(0, |i| i + 1);
    raw[..end].trim()
}

fn changes_of(text: &str, entries: &[Entry]) -> Changes {
    use field::*;
    let mut ch = Changes::default();
    for e in entries {
        match &e.kind {
            Kind::Assign { key, op, value } => {
                let v = value_text(text, value);
                match (key.as_str(), op) {
                    (OWNER, Op::Set) => ch.owner = Some(v.to_owned()),
                    (CONTROLLER, Op::Set) => ch.controller = Some(v.to_owned()),
                    (CATEGORY, Op::Set) => ch.category = Some(v.to_owned()),
                    (MANPOWER, Op::Set) => ch.manpower = number(v).map(|n| n.max(0.0) as u64),
                    (CORES, Op::Add) => ch.cores_add.extend(list_items(v)),
                    (CORES, Op::Remove) => ch.cores_remove.extend(list_items(v)),
                    (CLAIMS, Op::Add) => ch.claims_add.extend(list_items(v)),
                    (CLAIMS, Op::Remove) => ch.claims_remove.extend(list_items(v)),
                    (PROVINCES, Op::Add) => ch
                        .provinces_add
                        .extend(list_items(v).iter().filter_map(|k| province_key(k))),
                    (PROVINCES, Op::Remove) => ch
                        .provinces_remove
                        .extend(list_items(v).iter().filter_map(|k| province_key(k))),
                    _ => {}
                }
            }
            Kind::Block { key, entries, .. } => {
                for inner in entries {
                    let Kind::Assign { key: k, value, .. } = &inner.kind else {
                        continue;
                    };
                    let Some(n) = number(value_text(text, value)) else {
                        continue;
                    };
                    match key.as_str() {
                        BUILDINGS => {
                            ch.buildings.insert(k.clone(), n.max(0.0) as u32);
                        }
                        RESOURCES => {
                            ch.resources.insert(k.clone(), n);
                        }
                        VICTORY_POINTS => {
                            if let Some(p) = province_key(k) {
                                ch.victory_points.insert(p, n);
                            }
                        }
                        _ => {}
                    }
                }
            }
            Kind::Other => {}
        }
    }
    ch
}

// ---- writing ------------------------------------------------------------------

/// `3.0` → `3`, `2.5` → `2.5`.
pub fn amount(v: f64) -> String {
    if v.fract().abs() < 1e-9 {
        format!("{}", v as i64)
    } else {
        let s = format!("{v:.3}");
        s.trim_end_matches('0').trim_end_matches('.').to_owned()
    }
}

fn list_text(items: &[String]) -> String {
    format!("[{}]", items.join(", "))
}

/// `Province(6446)`.
pub fn province_text(p: u32) -> String {
    format!("{PROVINCE_CALL}({p})")
}

fn province_list(ps: &[u32]) -> Want {
    Want::List(ps.iter().map(|p| province_text(*p)).collect())
}

/// Field values as written, in the order new entries are written.
fn wanted(ch: &Changes) -> Vec<(String, Op, Want)> {
    use field::*;
    let mut v = Vec::new();
    v.push((PROVINCES.into(), Op::Add, province_list(&ch.provinces_add)));
    v.push((
        PROVINCES.into(),
        Op::Remove,
        province_list(&ch.provinces_remove),
    ));
    let scalar = |s: &Option<String>| Want::Value(s.clone());
    v.push((OWNER.into(), Op::Set, scalar(&ch.owner)));
    v.push((CONTROLLER.into(), Op::Set, scalar(&ch.controller)));
    let list = |l: &Vec<String>| Want::List(l.clone());
    v.push((CORES.into(), Op::Add, list(&ch.cores_add)));
    v.push((CORES.into(), Op::Remove, list(&ch.cores_remove)));
    v.push((CLAIMS.into(), Op::Add, list(&ch.claims_add)));
    v.push((CLAIMS.into(), Op::Remove, list(&ch.claims_remove)));
    v.push((CATEGORY.into(), Op::Set, scalar(&ch.category)));
    v.push((
        MANPOWER.into(),
        Op::Set,
        Want::Value(ch.manpower.map(|m| m.to_string())),
    ));
    let block = |m: Vec<(String, String)>| Want::Block(m);
    v.push((
        BUILDINGS.into(),
        Op::Set,
        block(
            ch.buildings
                .iter()
                .map(|(k, n)| (k.clone(), n.to_string()))
                .collect(),
        ),
    ));
    v.push((
        RESOURCES.into(),
        Op::Set,
        block(
            ch.resources
                .iter()
                .map(|(k, n)| (k.clone(), amount(*n)))
                .collect(),
        ),
    ));
    v.push((
        VICTORY_POINTS.into(),
        Op::Set,
        block(
            ch.victory_points
                .iter()
                .map(|(p, n)| (format!("{PROVINCE_CALL}({p})"), amount(*n)))
                .collect(),
        ),
    ));
    v
}

/// A new state's entries as written: its name and provinces, then its
/// setup fields.
fn wanted_new(d: &NewStateDecl) -> Vec<(String, Op, Want)> {
    use field::*;
    let mut v = vec![
        (
            NAME.into(),
            Op::Set,
            Want::Value(d.name.as_deref().map(super::text::quote)),
        ),
        (PROVINCES.into(), Op::Set, province_list(&d.provinces)),
    ];
    v.extend(wanted(&d.changes));
    v
}

fn wanted_province(terrain: &Option<String>) -> Vec<(String, Op, Want)> {
    vec![(field::TERRAIN.into(), Op::Set, Want::Value(terrain.clone()))]
}

#[derive(Debug, Clone, PartialEq)]
enum Want {
    Value(Option<String>),
    List(Vec<String>),
    /// Inner key → value; empty: no block.
    Block(Vec<(String, String)>),
}

fn op_text(op: Op) -> &'static str {
    match op {
        Op::Set => "=",
        Op::Add => "+=",
        Op::Remove => "-=",
    }
}

/// The indentation of the line holding byte `at`.
fn indent_at(text: &str, at: usize) -> &str {
    let ls = text[..at].rfind('\n').map_or(0, |i| i + 1);
    let rest = &text[ls..];
    let n = rest.len() - rest.trim_start_matches([' ', '\t']).len();
    &rest[..n]
}

/// Whether `body` (the inside of braces) is written on one line.
fn one_line(text: &str, body: &Range<usize>) -> bool {
    !text[body.clone()].contains('\n')
}

/// The bytes to delete to remove an entry: its whole line when it is alone
/// on it, else the entry and a `;` next to it.
fn delete_range(text: &str, m: &[u8], span: &Range<usize>) -> Range<usize> {
    let ls = text[..span.start].rfind('\n').map_or(0, |i| i + 1);
    let le = text[span.end..]
        .find('\n')
        .map_or(text.len(), |i| span.end + i);
    let before_blank = m[ls..span.start].iter().all(|c| c.is_ascii_whitespace());
    let after_blank = m[span.end..le].iter().all(|c| c.is_ascii_whitespace());
    if before_blank && after_blank && le < text.len() {
        return ls..le + 1;
    }
    // `a = 1; b = 2`: take `b = 2` with the `; ` before it, or `a = 1; `.
    let mut s = span.start;
    let mut e = span.end;
    let mut j = e;
    while j < m.len() && (m[j] == b' ' || m[j] == b'\t') {
        j += 1;
    }
    if m.get(j) == Some(&b';') {
        e = j + 1;
        while e < m.len() && (m[e] == b' ' || m[e] == b'\t') {
            e += 1;
        }
    } else {
        let mut k = s;
        while k > 0 && (m[k - 1] == b' ' || m[k - 1] == b'\t') {
            k -= 1;
        }
        if k > 0 && m[k - 1] == b';' {
            s = k - 1;
        }
    }
    s..e
}

/// Text edits (range, replacement) that make the entries in `body` say
/// `want`, keeping every other byte.
/// The same value however it is written (`2_000_000`, `2000000`).
fn same_value(written: &str, wanted: &str) -> bool {
    if written == wanted {
        return true;
    }
    let num = |s: &str| s.replace('_', "").parse::<f64>().ok();
    matches!((num(written), num(wanted)), (Some(a), Some(b)) if a == b)
}

fn reconcile(
    text: &str,
    m: &[u8],
    body: &Range<usize>,
    entries: &[Entry],
    want: &[(String, Op, Want)],
    indent: &str,
    edits: &mut Vec<(Range<usize>, String)>,
) {
    let mut inserts: Vec<String> = Vec::new();
    let single = one_line(text, body);
    for (key, op, w) in want {
        let found: Vec<&Entry> = entries
            .iter()
            .filter(|e| match &e.kind {
                Kind::Assign { key: k, op: o, .. } => k == key && o == op,
                Kind::Block { key: k, .. } => k == key && matches!(w, Want::Block(_)),
                Kind::Other => false,
            })
            .collect();
        // Several entries for one field: the first is edited, the others go.
        for extra in found.iter().skip(1) {
            edits.push((delete_range(text, m, &extra.span), String::new()));
        }
        let first = found.first();
        match (w, first) {
            (Want::Value(None), Some(e)) => {
                edits.push((delete_range(text, m, &e.span), String::new()));
            }
            (Want::List(l), Some(e)) if l.is_empty() => {
                edits.push((delete_range(text, m, &e.span), String::new()));
            }
            (Want::Block(b), Some(e)) if b.is_empty() => {
                edits.push((delete_range(text, m, &e.span), String::new()));
            }
            (Want::Value(Some(v)), Some(e)) => {
                if let Kind::Assign { value, .. } = &e.kind
                    && !same_value(value_text(text, value), v)
                {
                    let vt = value_text(text, value);
                    edits.push((value.start..value.start + vt.len(), v.clone()));
                }
            }
            (Want::List(l), Some(e)) => {
                if let Kind::Assign { value, .. } = &e.kind
                    && !same_items(&list_items(value_text(text, value)), l)
                    && !list_edits(text, m, value.start, l, indent, edits)
                {
                    let vt = value_text(text, value);
                    edits.push((value.start..value.start + vt.len(), list_text(l)));
                }
            }
            (Want::Block(b), Some(e)) => {
                if let Kind::Block {
                    body: inner,
                    entries: inner_entries,
                    ..
                } = &e.kind
                {
                    let inner_want: Vec<(String, Op, Want)> = inner_wants(text, inner_entries, b);
                    let inner_indent = format!("{}    ", indent_at(text, e.span.start));
                    reconcile(
                        text,
                        m,
                        inner,
                        inner_entries,
                        &inner_want,
                        &inner_indent,
                        edits,
                    );
                }
            }
            (Want::Value(Some(v)), None) => inserts.push(format!("{key} {} {v}", op_text(*op))),
            (Want::List(l), None) if !l.is_empty() => {
                inserts.push(format!("{key} {} {}", op_text(*op), list_text(l)))
            }
            (Want::Block(b), None) if !b.is_empty() => {
                if single {
                    let inner: Vec<String> = b.iter().map(|(k, v)| format!("{k} = {v}")).collect();
                    inserts.push(format!("{key} {{ {} }}", inner.join("; ")));
                } else {
                    let mut s = format!("{key} {{\n");
                    for (k, v) in b {
                        s.push_str(&format!("{indent}    {k} = {v}\n"));
                    }
                    s.push_str(&format!("{indent}}}"));
                    inserts.push(s);
                }
            }
            _ => {}
        }
    }
    if inserts.is_empty() {
        return;
    }
    if single {
        // `{ a = 1 }` → `{ a = 1; b = 2 }`, `{}` → `{ b = 2 }`.
        let last = entries.last().map(|e| e.span.end);
        match last {
            Some(end) => edits.push((end..end, format!("; {}", inserts.join("; ")))),
            None => edits.push((body.clone(), format!(" {} ", inserts.join("; ")))),
        }
        return;
    }
    // Before the first entry kept as written (dated blocks stay last), else
    // at the start of the closing brace's line.
    let at = entries
        .iter()
        .find(|e| matches!(e.kind, Kind::Other))
        .map(|e| text[..e.span.start].rfind('\n').map_or(0, |i| i + 1))
        .unwrap_or_else(|| {
            let close_line = text[..body.end].rfind('\n').map_or(0, |i| i + 1);
            if m[close_line..body.end]
                .iter()
                .all(|c| c.is_ascii_whitespace())
            {
                close_line
            } else {
                body.end
            }
        });
    let mut s = String::new();
    if !text[..at].ends_with('\n') {
        s.push('\n');
    }
    for i in &inserts {
        s.push_str(indent);
        s.push_str(i);
        s.push('\n');
    }
    if at == body.end {
        // The brace goes on its own line at the outer indentation.
        s.push_str(&indent[..indent.len().saturating_sub(4)]);
    }
    edits.push((at..at, s));
}

/// The same items, in any order.
fn same_items(a: &[String], b: &[String]) -> bool {
    let mut a = a.to_vec();
    let mut b = b.to_vec();
    a.sort();
    b.sort();
    a == b
}

/// An item of a written list.
struct ListItem {
    /// The item and block comments right after it (`Province(2) /* x */`).
    chunk: Range<usize>,
    /// Its key, as [`list_items`] gives it.
    key: String,
    /// The `,` after it, if any.
    comma: Option<usize>,
}

/// The items of the list whose `[` is at `open`, and its `]`; `None` when
/// it is not a list that can be edited item by item.
fn list_parts(text: &str, m: &[u8], open: usize) -> Option<(Vec<ListItem>, usize)> {
    if m.get(open) != Some(&b'[') {
        return None;
    }
    let mut depth = 0i32;
    let mut close = None;
    for (i, &c) in m.iter().enumerate().skip(open) {
        match c {
            b'[' | b'(' | b'{' => depth += 1,
            b']' | b')' | b'}' => {
                depth -= 1;
                if depth == 0 {
                    close = Some(i);
                    break;
                }
            }
            _ => {}
        }
    }
    let close = close.filter(|c| m[*c] == b']')?;
    // Pieces between top-level commas.
    let mut pieces: Vec<(usize, usize, Option<usize>)> = Vec::new();
    let (mut depth, mut start) = (0i32, open + 1);
    for (i, &c) in m.iter().enumerate().take(close).skip(open + 1) {
        match c {
            b'[' | b'(' | b'{' => depth += 1,
            b']' | b')' | b'}' => depth -= 1,
            b',' if depth == 0 => {
                pieces.push((start, i, Some(i)));
                start = i + 1;
            }
            _ => {}
        }
    }
    pieces.push((start, close, None));
    let bytes = text.as_bytes();
    let mut items = Vec::new();
    for (a, b, comma) in pieces {
        let mut s = a;
        let mut e = b;
        while s < e && m[s].is_ascii_whitespace() {
            s += 1;
        }
        while e > s && m[e - 1].is_ascii_whitespace() {
            e -= 1;
        }
        if s == e {
            // The empty piece after a trailing comma; elsewhere: not a list
            // this can edit.
            if comma.is_some() {
                return None;
            }
            continue;
        }
        let keys = list_items(&text[s..e]);
        let [key] = keys.as_slice() else {
            return None;
        };
        // Block comments right after it belong to it.
        let mut end = e;
        loop {
            let mut k = end;
            while k < b && (bytes[k] == b' ' || bytes[k] == b'\t') {
                k += 1;
            }
            let rest = &text[k..b];
            match rest.starts_with("/*").then(|| rest.find("*/")).flatten() {
                Some(j) => end = k + j + 2,
                None => break,
            }
        }
        items.push(ListItem {
            chunk: s..end,
            key: key.clone(),
            comma,
        });
    }
    Some((items, close))
}

/// Edits that make the list at `open` hold `want`, keeping its layout and
/// comments: an item taken out loses its line (when alone on it) or its
/// place, new items go after the last item kept (one per line in a list
/// written one per line), commas follow the list's style (a trailing comma
/// or not). `false` when the list can't be edited item by item.
fn list_edits(
    text: &str,
    m: &[u8],
    open: usize,
    want: &[String],
    indent: &str,
    edits: &mut Vec<(Range<usize>, String)>,
) -> bool {
    let Some((items, close)) = list_parts(text, m, open) else {
        return false;
    };
    let multi = text[open..close].contains('\n');
    let trailing = items.last().is_some_and(|i| i.comma.is_some());
    // Which items stay (each wanted key once), which are new.
    let mut left: Vec<&String> = want.iter().collect();
    let kept: Vec<bool> = items
        .iter()
        .map(|i| match left.iter().position(|k| **k == i.key) {
            Some(p) => {
                left.remove(p);
                true
            }
            None => false,
        })
        .collect();
    let new = left;
    let total = kept.iter().filter(|k| **k).count() + new.len();
    // Whether the n-th item of the result has a comma after it.
    let needs_comma = |n: usize| n + 1 < total || trailing;
    let line_start = |at: usize| text[..at].rfind('\n').map_or(0, |i| i + 1);
    let line_end = |at: usize| text[at..].find('\n').map_or(text.len(), |i| at + i);
    let region_end = |it: &ListItem| it.comma.map_or(it.chunk.end, |c| c + 1);
    // The items by line.
    let mut lines: Vec<Vec<usize>> = Vec::new();
    for (i, it) in items.iter().enumerate() {
        match lines.last_mut() {
            Some(l) if line_start(items[l[0]].chunk.start) == line_start(it.chunk.start) => {
                l.push(i)
            }
            _ => lines.push(vec![i]),
        }
    }
    let ends = |l: &[usize]| (&items[l[0]], &items[l[l.len() - 1]]);
    // A line holding only items (and a comment), not the `[` or `]` line.
    let only_items = |l: &[usize]| {
        let (first, last) = ends(l);
        let ls = line_start(first.chunk.start);
        let le = line_end(region_end(last));
        multi
            && ls > open
            && le < close
            && m[ls..first.chunk.start]
                .iter()
                .all(|c| c.is_ascii_whitespace())
            && m[region_end(last)..le]
                .iter()
                .all(|c| c.is_ascii_whitespace())
    };
    let item_indent = lines
        .iter()
        .find(|l| only_items(l))
        .map(|l| indent_at(text, items[l[0]].chunk.start).to_owned())
        .unwrap_or_else(|| format!("{indent}    "));
    let mut n = 0usize;
    let mut anchor: Option<&Vec<usize>> = None;
    for l in &lines {
        let keep: Vec<usize> = l.iter().copied().filter(|i| kept[*i]).collect();
        let (first, last) = ends(l);
        if keep.is_empty() && only_items(l) {
            let ls = line_start(first.chunk.start);
            edits.push((ls..line_end(region_end(last)) + 1, String::new()));
            continue;
        }
        let mut parts = Vec::new();
        let mut changed = keep.len() != l.len();
        for &i in &keep {
            let comma = needs_comma(n);
            changed |= comma != items[i].comma.is_some();
            let c = if comma { "," } else { "" };
            parts.push(format!("{}{c}", &text[items[i].chunk.clone()]));
            n += 1;
        }
        if !keep.is_empty() {
            anchor = Some(l);
        }
        // A one-line list: new items join its line.
        if !multi {
            for k in &new {
                let c = if needs_comma(n) { "," } else { "" };
                parts.push(format!("{k}{c}"));
                n += 1;
                changed = true;
            }
        }
        if changed {
            edits.push((first.chunk.start..region_end(last), parts.join(" ")));
        }
    }
    if new.is_empty() || (!multi && !items.is_empty()) {
        return true;
    }
    let mut add = |at: usize, own_lines: bool| {
        let mut s = String::new();
        for k in &new {
            let c = if needs_comma(n) { "," } else { "" };
            if own_lines {
                s.push_str(&format!("{item_indent}{k}{c}\n"));
            } else if multi {
                s.push_str(&format!("\n{item_indent}{k}{c}"));
            } else {
                if !s.is_empty() {
                    s.push(' ');
                }
                s.push_str(&format!("{k}{c}"));
            }
            n += 1;
        }
        edits.push((at..at, s));
    };
    match anchor {
        Some(l) => {
            let last = ends(l).1;
            if only_items(l) {
                add(line_end(region_end(last)) + 1, true);
            } else {
                add(region_end(last), false);
            }
        }
        None => {
            // After the `[` (on lines of their own when it ends its line).
            let le = line_end(open);
            if multi && m[open + 1..le].iter().all(|c| c.is_ascii_whitespace()) {
                add(le + 1, true);
            } else {
                add(open + 1, false);
            }
        }
    }
    true
}

/// The wanted inner entries of a block (`k = v` each), matched against the
/// existing ones by key.
fn inner_wants(
    text: &str,
    entries: &[Entry],
    wanted: &[(String, String)],
) -> Vec<(String, Op, Want)> {
    let _ = text;
    let mut out: Vec<(String, Op, Want)> = wanted
        .iter()
        .map(|(k, v)| (k.clone(), Op::Set, Want::Value(Some(v.clone()))))
        .collect();
    // Keys written but no longer wanted go (same key spelled differently,
    // `Province( 6446 )`, counts as the same).
    for e in entries {
        if let Kind::Assign { key, .. } = &e.kind {
            let same = |k: &str| match (province_key(k), province_key(key)) {
                (Some(a), Some(b)) => a == b,
                _ => k == key,
            };
            if !wanted.iter().any(|(k, _)| same(k)) {
                out.push((key.clone(), Op::Set, Want::Value(None)));
            } else if let Some(i) = out.iter().position(|(k, _, _)| same(k) && k != key) {
                out[i].0 = key.clone();
            }
        }
    }
    out
}

/// A new declaration for `state` saying `ch`.
pub fn new_decl(state: u32, name: Option<&str>, ch: &Changes) -> String {
    decl_text(format!("{KEYWORD} {STATE_CALL}({state})"), name, wanted(ch))
}

/// A new `state <ident> { … }` declaration.
pub fn new_state_decl(ident: &str, d: &NewStateDecl) -> String {
    decl_text(format!("{NEW_STATE_KEYWORD} {ident}"), None, wanted_new(d))
}

/// A new `province Province(n) { terrain = … }` declaration.
pub fn province_decl(p: u32, terrain: &str) -> String {
    decl_text(
        format!("{PROVINCE_KEYWORD} {}", province_text(p)),
        None,
        wanted_province(&Some(terrain.to_owned())),
    )
}

/// `header {` (with ` // comment`), the wanted entries, `}`.
fn decl_text(header: String, comment: Option<&str>, want: Vec<(String, Op, Want)>) -> String {
    let mut s = format!("{header} {{");
    if let Some(n) = comment.filter(|n| !n.is_empty()) {
        s.push_str(&format!(" // {n}"));
    }
    s.push('\n');
    for (key, op, w) in want {
        match w {
            Want::Value(Some(v)) => s.push_str(&format!("    {key} {} {v}\n", op_text(op))),
            Want::List(l) if !l.is_empty() => {
                s.push_str(&format!("    {key} {} {}\n", op_text(op), list_text(&l)))
            }
            Want::Block(b) if !b.is_empty() => {
                s.push_str(&format!("    {key} {{\n"));
                for (k, v) in b {
                    s.push_str(&format!("        {k} = {v}\n"));
                }
                s.push_str("    }\n");
            }
            _ => {}
        }
    }
    s.push('}');
    s
}

fn apply_edits(text: &str, mut edits: Vec<(Range<usize>, String)>) -> String {
    edits.sort_by(|a, b| b.0.start.cmp(&a.0.start).then(b.0.end.cmp(&a.0.end)));
    let mut out = text.to_owned();
    let mut floor = usize::MAX;
    for (r, s) in edits {
        // Overlapping deletions (two declarations taking the blank line
        // between them): delete up to the one already done.
        let r = if r.end > floor && s.is_empty() && r.start < floor {
            r.start..floor
        } else {
            r
        };
        // Other overlapping edits (should not happen): the later one wins.
        if r.end > floor {
            continue;
        }
        out.replace_range(r.clone(), &s);
        floor = r.start;
    }
    out
}

/// Where the declaration starting at `start` begins with the attributes
/// written before it (`@id(3)`, `@debugOnly`).
fn with_attributes(text: &str, start: usize) -> usize {
    let m = code_mask(text);
    let mut s = start;
    loop {
        let mut k = s;
        while k > 0 && m[k - 1].is_ascii_whitespace() {
            k -= 1;
        }
        if k > 0 && m[k - 1] == b')' {
            // The arguments: back to their `(`.
            let mut depth = 0usize;
            let mut open = None;
            for i in (0..k).rev() {
                match m[i] {
                    b')' => depth += 1,
                    b'(' => {
                        depth -= 1;
                        if depth == 0 {
                            open = Some(i);
                            break;
                        }
                    }
                    _ => {}
                }
            }
            match open {
                Some(o) => k = o,
                None => break,
            }
        }
        let name_end = k;
        while k > 0 && is_ident(m[k - 1]) {
            k -= 1;
        }
        if k == name_end || k == 0 || m[k - 1] != b'@' {
            break;
        }
        s = k - 1;
    }
    s
}

/// The range to delete for a whole declaration: its lines (with the
/// attributes before it), and one blank line around it so no double blank
/// line is left.
fn decl_delete_range(text: &str, span: &Range<usize>) -> Range<usize> {
    let begin = with_attributes(text, span.start);
    let ls = text[..begin].rfind('\n').map_or(0, |i| i + 1);
    let mut le = text[span.end..]
        .find('\n')
        .map_or(text.len(), |i| span.end + i + 1);
    let before_blank = text[ls..begin].trim().is_empty();
    let start = if before_blank { ls } else { begin };
    // A blank line after it goes too (else the one before).
    let rest = &text[le..];
    let blank_after = rest
        .split_inclusive('\n')
        .next()
        .is_some_and(|l| l.trim().is_empty() && l.ends_with('\n'));
    if blank_after {
        le += rest.find('\n').map_or(0, |i| i + 1);
        return start..le;
    }
    let mut s = start;
    if s >= 1 && text[..s].ends_with("\n\n") {
        s -= 1;
    }
    s..le
}

/// The indentation of a declaration's entries.
fn body_indent(text: &str, span: &Range<usize>, body: &Range<usize>, entries: &[Entry]) -> String {
    entries
        .first()
        .map(|e| indent_at(text, e.span.start).to_owned())
        .filter(|_| !one_line(text, body))
        .unwrap_or_else(|| format!("{}    ", indent_at(text, span.start)))
}

// ---- entries that move with their province ------------------------------------

/// A declaration a province's entries belong to.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum DeclRef {
    /// `setup State(n)`.
    Setup(u32),
    /// `state Ident`.
    New(String),
}

/// An entry kept as written that names one province: it goes where the
/// province goes.
#[derive(Debug, Clone, PartialEq)]
enum Carried {
    /// `Province(p) = 5` of a `victoryPoints` block inside a section.
    Points { key: String, value: String },
    /// `provinceBuildings Province(p) { … }` (lines after the first without
    /// their indentation).
    Buildings(String),
}

/// A carried entry and the sections it was in (`at 1939.1.1`, `withDlc
/// "…"`), outermost first.
type CarriedAt = (Vec<String>, Carried);

/// What a declaration gives up: entries for provinces that left it.
#[derive(Default)]
struct Gathered {
    items: Vec<(u32, CarriedAt)>,
    edits: Vec<(Range<usize>, String)>,
    /// Entries of the body itself removed whole.
    removed_top: usize,
}

fn entries_of(m: &[u8], text: &str, body: Range<usize>) -> Vec<Entry> {
    entries(m, text, body)
}

/// `{`..`}` of an entry kept as written (`at 1939.1.1 { … }`): its header
/// and body.
fn other_parts(text: &str, m: &[u8], e: &Entry) -> Option<(String, Range<usize>)> {
    let mut depth = 0i32;
    for i in e.span.clone() {
        match m[i] {
            b'(' | b'[' => depth += 1,
            b')' | b']' => depth -= 1,
            b'{' if depth == 0 => {
                let close = matching(m, i).filter(|c| *c < e.span.end)?;
                return Some((text[e.span.start..i].trim().to_owned(), i + 1..close));
            }
            _ => {}
        }
    }
    None
}

/// The section keyword of a header (`at`, `withDlc`, `withoutDlc`).
fn is_section(header: &str) -> bool {
    header
        .split_whitespace()
        .next()
        .is_some_and(|k| SECTIONS.contains(&k))
}

/// The province of `provinceBuildings Province(p)`.
fn buildings_province(header: &str) -> Option<u32> {
    province_key(header.strip_prefix(field::PROVINCE_BUILDINGS)?)
}

/// `header` with its blanks made single, for comparing.
fn same_header(a: &str, b: &str) -> bool {
    a.split_whitespace().eq(b.split_whitespace())
}

/// Collects (and deletes) the entries of `entries` for provinces `leaves`
/// says left; `path`: the sections they are in. Returns how many entries
/// of this body were removed whole.
fn gather(
    text: &str,
    m: &[u8],
    entries: &[Entry],
    path: &[String],
    leaves: &dyn Fn(u32) -> bool,
    g: &mut Gathered,
) -> usize {
    let mut removed = 0;
    for e in entries {
        match &e.kind {
            // A section's victory points (the body's own are `Changes`).
            Kind::Block {
                key,
                entries: inner,
                ..
            } if !path.is_empty() && key == field::VICTORY_POINTS => {
                let mut gone = Vec::new();
                for i in inner {
                    if let Kind::Assign { key, value, .. } = &i.kind
                        && let Some(p) = province_key(key)
                        && leaves(p)
                    {
                        let item = Carried::Points {
                            key: key.clone(),
                            value: value_text(text, value).to_owned(),
                        };
                        g.items.push((p, (path.to_vec(), item)));
                        gone.push(i);
                    }
                }
                if !gone.is_empty() && gone.len() == inner.len() {
                    g.edits
                        .push((delete_range(text, m, &e.span), String::new()));
                    removed += 1;
                } else {
                    for i in gone {
                        g.edits
                            .push((delete_range(text, m, &i.span), String::new()));
                    }
                }
            }
            Kind::Other => {
                let Some((header, body)) = other_parts(text, m, e) else {
                    continue;
                };
                if let Some(p) = buildings_province(&header) {
                    if leaves(p) {
                        let indent = indent_at(text, e.span.start);
                        let own = text[e.span.clone()]
                            .lines()
                            .enumerate()
                            .map(|(n, l)| {
                                if n == 0 {
                                    l
                                } else {
                                    l.strip_prefix(indent).unwrap_or(l)
                                }
                            })
                            .collect::<Vec<_>>()
                            .join("\n");
                        g.items.push((p, (path.to_vec(), Carried::Buildings(own))));
                        g.edits
                            .push((delete_range(text, m, &e.span), String::new()));
                        removed += 1;
                    }
                } else if is_section(&header) {
                    let inner = entries_of(m, text, body);
                    let mut sub = Gathered::default();
                    let mut deeper = path.to_vec();
                    deeper.push(header);
                    let gone = gather(text, m, &inner, &deeper, leaves, &mut sub);
                    g.items.extend(sub.items);
                    if gone > 0 && gone == inner.len() {
                        g.edits
                            .push((delete_range(text, m, &e.span), String::new()));
                        removed += 1;
                    } else {
                        g.edits.extend(sub.edits);
                    }
                }
            }
            _ => {}
        }
    }
    removed
}

/// The lines of `items` (relative indentation): province buildings, victory
/// points, then sections in the order first met.
fn carried_lines(items: &[CarriedAt]) -> Vec<String> {
    let mut out = Vec::new();
    for (path, it) in items {
        if let (true, Carried::Buildings(t)) = (path.is_empty(), it) {
            out.extend(t.lines().map(str::to_owned));
        }
    }
    let points: Vec<String> = items
        .iter()
        .filter(|(path, _)| path.is_empty())
        .filter_map(|(_, it)| match it {
            Carried::Points { key, value } => Some(format!("    {key} = {value}")),
            Carried::Buildings(_) => None,
        })
        .collect();
    if !points.is_empty() {
        out.push(format!("{} {{", field::VICTORY_POINTS));
        out.extend(points);
        out.push("}".into());
    }
    let mut heads: Vec<&String> = Vec::new();
    for (path, _) in items {
        if let Some(h) = path.first()
            && !heads.iter().any(|x| same_header(x, h))
        {
            heads.push(h);
        }
    }
    for h in heads {
        let sub: Vec<CarriedAt> = items
            .iter()
            .filter(|(path, _)| path.first().is_some_and(|x| same_header(x, h)))
            .map(|(path, it)| (path[1..].to_vec(), it.clone()))
            .collect();
        out.push(format!("{h} {{"));
        out.extend(carried_lines(&sub).into_iter().map(|l| format!("    {l}")));
        out.push("}".into());
    }
    out
}

/// Lines written on one line: `a { b = 1; c = 2 }`.
fn compact(lines: &[String]) -> String {
    let mut out = String::new();
    let mut prev = "";
    for l in lines.iter().map(|l| l.trim()) {
        if !out.is_empty() {
            out.push_str(if prev.ends_with('{') || l.starts_with('}') {
                " "
            } else {
                "; "
            });
        }
        out.push_str(l);
        prev = l;
    }
    out
}

/// Edits adding `lines` (relative indentation) at the end of `body`,
/// whose entries are at `indent`.
fn append_lines(
    text: &str,
    m: &[u8],
    body: &Range<usize>,
    entries: &[Entry],
    lines: &[String],
    indent: &str,
    edits: &mut Vec<(Range<usize>, String)>,
) {
    if lines.is_empty() {
        return;
    }
    if one_line(text, body) {
        let c = compact(lines);
        match entries.last() {
            Some(e) => edits.push((e.span.end..e.span.end, format!("; {c}"))),
            None => edits.push((body.clone(), format!(" {c} "))),
        }
        return;
    }
    let close_line = text[..body.end].rfind('\n').map_or(0, |i| i + 1);
    let at = if m[close_line..body.end]
        .iter()
        .all(|c| c.is_ascii_whitespace())
    {
        close_line
    } else {
        body.end
    };
    let mut s = String::new();
    if !text[..at].ends_with('\n') {
        s.push('\n');
    }
    for l in lines {
        s.push_str(indent);
        s.push_str(l);
        s.push('\n');
    }
    if at == body.end {
        s.push_str(&indent[..indent.len().saturating_sub(4)]);
    }
    edits.push((at..at, s));
}

/// The indentation of the entries of `body` (inside a line at `outer`).
fn inner_indent(text: &str, body: &Range<usize>, entries: &[Entry], outer: &str) -> String {
    entries
        .first()
        .filter(|_| !one_line(text, body))
        .map(|e| indent_at(text, e.span.start).to_owned())
        .unwrap_or_else(|| format!("{outer}    "))
}

/// Edits putting `items` into `body`: into its sections and `victoryPoints`
/// block when it has them, else appended.
fn insert_carried(
    text: &str,
    m: &[u8],
    body: &Range<usize>,
    entries: &[Entry],
    indent: &str,
    items: &[CarriedAt],
    edits: &mut Vec<(Range<usize>, String)>,
) {
    let mut rest: Vec<CarriedAt> = Vec::new();
    let mut done: Vec<String> = Vec::new();
    for (path, it) in items {
        let Some(h) = path.first() else {
            match it {
                Carried::Points { .. } => {}
                Carried::Buildings(_) => rest.push((path.clone(), it.clone())),
            }
            continue;
        };
        if done.iter().any(|d| same_header(d, h)) {
            continue;
        }
        done.push(h.clone());
        let sub: Vec<CarriedAt> = items
            .iter()
            .filter(|(p, _)| p.first().is_some_and(|x| same_header(x, h)))
            .map(|(p, it)| (p[1..].to_vec(), it.clone()))
            .collect();
        let section = entries.iter().find_map(|e| {
            let (header, b) = other_parts(text, m, e).filter(|_| e.kind == Kind::Other)?;
            same_header(&header, h).then_some((e, b))
        });
        match section {
            Some((e, b)) => {
                let inner = entries_of(m, text, b.clone());
                let ind = inner_indent(text, &b, &inner, indent_at(text, e.span.start));
                insert_carried(text, m, &b, &inner, &ind, &sub, edits);
            }
            None => rest.extend(sub.into_iter().map(|(mut p, it)| {
                p.insert(0, h.clone());
                (p, it)
            })),
        }
    }
    // Victory points at this level: into the block when there is one.
    let points: Vec<String> = items
        .iter()
        .filter(|(p, _)| p.is_empty())
        .filter_map(|(_, it)| match it {
            Carried::Points { key, value } => Some(format!("{key} = {value}")),
            Carried::Buildings(_) => None,
        })
        .collect();
    if !points.is_empty() {
        let block = entries.iter().find_map(|e| match &e.kind {
            Kind::Block {
                key,
                body: b,
                entries: inner,
            } if key == field::VICTORY_POINTS => Some((e, b, inner)),
            _ => None,
        });
        match block {
            Some((e, b, inner)) => {
                let ind = inner_indent(text, b, inner, indent_at(text, e.span.start));
                append_lines(text, m, b, inner, &points, &ind, edits);
            }
            None => rest.extend(
                items
                    .iter()
                    .filter(|(p, it)| p.is_empty() && matches!(it, Carried::Points { .. }))
                    .cloned(),
            ),
        }
    }
    append_lines(text, m, body, entries, &carried_lines(&rest), indent, edits);
}

/// `decl` (a new declaration's text) with `items` before its `}`.
fn with_carried(decl: String, items: Option<&Vec<CarriedAt>>) -> String {
    let Some(items) = items.filter(|i| !i.is_empty()) else {
        return decl;
    };
    let mut s = decl.strip_suffix('}').unwrap_or(&decl).to_owned();
    for l in carried_lines(items) {
        s.push_str("    ");
        s.push_str(&l);
        s.push('\n');
    }
    s.push('}');
    s
}

/// The text of a file after `w`, for the declarations it already holds
/// (`None`: remove the declaration). Of several declarations of one state
/// or province, only the one `setups` reads (the first) is written.
fn rewrite_file(
    text: &str,
    path: &Path,
    w: &Write,
    setups: &Setups,
    carried: &BTreeMap<DeclRef, Vec<CarriedAt>>,
) -> String {
    let m = code_mask(text);
    let mut edits = Vec::new();
    let found = scan(path, text);
    let mut seen_states = std::collections::BTreeSet::new();
    let mut seen_new = std::collections::BTreeSet::new();
    let mut seen_provinces = std::collections::BTreeSet::new();
    for s in &found.setups {
        let live = setups.get(s.state).is_some_and(|l| l.file == path);
        if !seen_states.insert(s.state) || !live {
            continue;
        }
        let me = DeclRef::Setup(s.state);
        let mut out = Gathered::default();
        out.removed_top = gather(text, &m, &s.entries, &[], &w.leaves(&me), &mut out);
        let incoming = carried.get(&me).filter(|i| !i.is_empty());
        let want = w.states.get(&s.state);
        if want.is_none() && out.items.is_empty() && incoming.is_none() {
            continue;
        }
        let ch = match want {
            Some(None) => None,
            Some(Some(ch)) => Some(ch),
            None => Some(&s.changes),
        };
        let kept = s.kept - out.removed_top + usize::from(incoming.is_some());
        match ch {
            Some(ch) if !ch.is_empty() || kept > 0 => {
                let indent = body_indent(text, &s.span, &s.body, &s.entries);
                if let Some(items) = incoming {
                    insert_carried(text, &m, &s.body, &s.entries, &indent, items, &mut edits);
                }
                edits.extend(out.edits);
                if want.is_some() {
                    reconcile(
                        text,
                        &m,
                        &s.body,
                        &s.entries,
                        &wanted(ch),
                        &indent,
                        &mut edits,
                    );
                }
            }
            _ => edits.push((decl_delete_range(text, &s.span), String::new())),
        }
    }
    for s in &found.new_states {
        let live = setups.new_state(&s.ident).is_some_and(|l| l.file == path);
        if !seen_new.insert(s.ident.clone()) || !live {
            continue;
        }
        let me = DeclRef::New(s.ident.clone());
        let mut out = Gathered::default();
        gather(text, &m, &s.entries, &[], &w.leaves(&me), &mut out);
        let incoming = carried.get(&me).filter(|i| !i.is_empty());
        let want = w.new_states.get(&s.ident);
        if want.is_none() && out.items.is_empty() && incoming.is_none() {
            continue;
        }
        match want {
            Some(None) => edits.push((decl_delete_range(text, &s.span), String::new())),
            _ => {
                let indent = body_indent(text, &s.span, &s.body, &s.entries);
                if let Some(items) = incoming {
                    insert_carried(text, &m, &s.body, &s.entries, &indent, items, &mut edits);
                }
                edits.extend(out.edits);
                if let Some(Some(d)) = want {
                    reconcile(
                        text,
                        &m,
                        &s.body,
                        &s.entries,
                        &wanted_new(d),
                        &indent,
                        &mut edits,
                    );
                }
            }
        }
    }
    for s in &found.provinces {
        let live = setups
            .provinces
            .get(&s.province)
            .is_some_and(|l| l.file == path);
        if !seen_provinces.insert(s.province) || !live {
            continue;
        }
        let Some(want) = w.terrain.get(&s.province) else {
            continue;
        };
        if want.is_some() || s.kept > 0 {
            let indent = body_indent(text, &s.span, &s.body, &s.entries);
            reconcile(
                text,
                &m,
                &s.body,
                &s.entries,
                &wanted_province(want),
                &indent,
                &mut edits,
            );
        } else {
            edits.push((decl_delete_range(text, &s.span), String::new()));
        }
    }
    apply_edits(text, edits)
}

/// Appends declarations to a file's text, a blank line before each.
fn append_decls(text: &str, decls: &[String]) -> String {
    let mut out = text.to_owned();
    for d in decls {
        if !out.trim().is_empty() {
            if !out.ends_with('\n') {
                out.push('\n');
            }
            if !out.ends_with("\n\n") {
                out.push('\n');
            }
        }
        out.push_str(d);
        out.push('\n');
    }
    out
}

/// One `ReplaceText` covering only what differs between `old` and `new`.
pub fn replace_op(file: &Path, old: &str, new: &str) -> Option<EditOp> {
    if old == new {
        return None;
    }
    let (a, b) = (old.as_bytes(), new.as_bytes());
    let mut pre = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    while !old.is_char_boundary(pre) || !new.is_char_boundary(pre) {
        pre -= 1;
    }
    let max_suf = a.len().min(b.len()) - pre;
    let mut suf = a
        .iter()
        .rev()
        .zip(b.iter().rev())
        .take(max_suf)
        .take_while(|(x, y)| x == y)
        .count();
    while !old.is_char_boundary(a.len() - suf) || !new.is_char_boundary(b.len() - suf) {
        suf -= 1;
    }
    Some(EditOp::ReplaceText {
        file: file.to_owned(),
        start: pre as u32,
        end: (a.len() - suf) as u32,
        text: new[pre..b.len() - suf].to_owned(),
    })
}

/// What a new state's declaration says.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct NewStateDecl {
    pub name: Option<String>,
    pub provinces: Vec<u32>,
    pub changes: Changes,
}

/// What one gesture writes: the new changes of some states (`None` or
/// empty: back to the game, the setup goes), new states (`None`: the
/// declaration goes) and province terrain (`None`: back to the game).
#[derive(Debug, Clone, Default)]
pub struct Write {
    pub states: BTreeMap<u32, Option<Changes>>,
    pub new_states: BTreeMap<String, Option<NewStateDecl>>,
    pub terrain: BTreeMap<u32, Option<String>>,
    /// Provinces that changed state, and the declaration of the state they
    /// are in now: the entries other declarations give them (province
    /// buildings; victory points and province buildings in `at` / `withDlc`
    /// sections) move there, as the build wants (E1324).
    pub carry: BTreeMap<u32, DeclRef>,
}

impl Write {
    /// Nothing to write.
    pub fn is_empty(&self) -> bool {
        self.states.is_empty()
            && self.new_states.is_empty()
            && self.terrain.is_empty()
            && self.carry.is_empty()
    }

    /// The provinces whose entries leave declaration `me`.
    fn leaves<'a>(&'a self, me: &'a DeclRef) -> impl Fn(u32) -> bool + 'a {
        move |p| self.carry.get(&p).is_some_and(|t| t != me)
    }

    /// The entries that move, by the declaration they go to, and the files
    /// they leave.
    fn gather_carried(
        &self,
        setups: &Setups,
        text: &dyn Fn(&Path) -> Option<String>,
    ) -> (BTreeMap<DeclRef, Vec<CarriedAt>>, Vec<PathBuf>) {
        let mut into: BTreeMap<DeclRef, Vec<CarriedAt>> = BTreeMap::new();
        let mut files = Vec::new();
        if self.carry.is_empty() {
            return (into, files);
        }
        let mut all: Vec<&Path> = setups.states.values().map(|s| s.file.as_path()).collect();
        all.extend(setups.new_states.iter().map(|s| s.file.as_path()));
        all.sort();
        all.dedup();
        for file in all {
            let Some(t) = text(file) else { continue };
            let m = code_mask(&t);
            let found = scan(file, &t);
            let mut decls: Vec<(DeclRef, &Vec<Entry>)> = Vec::new();
            let mut seen = std::collections::BTreeSet::new();
            for s in &found.setups {
                if setups.get(s.state).is_some_and(|l| l.file == file)
                    && seen.insert(DeclRef::Setup(s.state))
                {
                    decls.push((DeclRef::Setup(s.state), &s.entries));
                }
            }
            for s in &found.new_states {
                let me = DeclRef::New(s.ident.clone());
                if setups.new_state(&s.ident).is_some_and(|l| l.file == file)
                    && seen.insert(me.clone())
                {
                    decls.push((me, &s.entries));
                }
            }
            for (me, entries) in decls {
                let mut g = Gathered::default();
                gather(&t, &m, entries, &[], &self.leaves(&me), &mut g);
                if g.items.is_empty() {
                    continue;
                }
                files.push(file.to_owned());
                for (p, item) in g.items {
                    if let Some(to) = self.carry.get(&p) {
                        into.entry(to.clone()).or_default().push(item);
                    }
                }
            }
        }
        (into, files)
    }

    pub fn set(&mut self, state: u32, ch: Changes) {
        self.states.insert(state, Some(ch));
    }

    pub fn reset(&mut self, state: u32) {
        self.states.insert(state, None);
    }

    /// The edits: one per file changed (together one undo step with
    /// `Workspace::apply_all`). `text` gives a file's current text;
    /// `name` a state's name for the comment on a new declaration.
    pub fn ops(
        &self,
        setups: &Setups,
        text: &dyn Fn(&Path) -> Option<String>,
        name: &dyn Fn(u32) -> Option<String>,
    ) -> Vec<EditOp> {
        let mut files: std::collections::BTreeSet<PathBuf> = Default::default();
        let mut new: Vec<String> = Vec::new();
        let (carried, leaving) = self.gather_carried(setups, text);
        files.extend(leaving);
        for (state, ch) in &self.states {
            match setups.get(*state) {
                Some(s) => {
                    files.insert(s.file.clone());
                }
                None => {
                    let incoming = carried.get(&DeclRef::Setup(*state));
                    if let Some(ch) = ch.as_ref().filter(|c| !c.is_empty() || incoming.is_some()) {
                        let d = new_decl(*state, name(*state).as_deref(), ch);
                        new.push(with_carried(d, incoming));
                    }
                }
            }
        }
        for (ident, d) in &self.new_states {
            match setups.new_state(ident) {
                Some(s) => {
                    files.insert(s.file.clone());
                }
                None => {
                    if let Some(d) = d {
                        let incoming = carried.get(&DeclRef::New(ident.clone()));
                        new.push(with_carried(new_state_decl(ident, d), incoming));
                    }
                }
            }
        }
        // Entries going to a state whose declaration this write does not
        // otherwise touch.
        for (to, items) in &carried {
            match to {
                DeclRef::Setup(n) => match setups.get(*n) {
                    Some(s) => {
                        files.insert(s.file.clone());
                    }
                    None if !self.states.contains_key(n) => {
                        let d = new_decl(*n, name(*n).as_deref(), &Changes::default());
                        new.push(with_carried(d, Some(items)));
                    }
                    None => {}
                },
                DeclRef::New(ident) => {
                    if let Some(s) = setups.new_state(ident) {
                        files.insert(s.file.clone());
                    }
                }
            }
        }
        for (p, t) in &self.terrain {
            match setups.provinces.get(p) {
                Some(d) => {
                    files.insert(d.file.clone());
                }
                None => {
                    if let Some(t) = t {
                        new.push(province_decl(*p, t));
                    }
                }
            }
        }
        let target = setups.target_file();
        let mut ops = Vec::new();
        let mut target_done = false;
        for file in &files {
            let Some(old) = text(file) else { continue };
            let mut out = rewrite_file(&old, file, self, setups, &carried);
            if *file == target {
                out = append_decls(&out, &new);
                target_done = true;
            }
            ops.extend(replace_op(file, &old, &out));
        }
        if !target_done && !new.is_empty() {
            match text(&target) {
                Some(old) => ops.extend(replace_op(&target, &old, &append_decls(&old, &new))),
                None => ops.push(EditOp::AddDecl {
                    file: target,
                    parent: None,
                    text: new.join("\n\n"),
                }),
            }
        }
        ops
    }
}

// ---- the setup world, shared with the Inspector ------------------------------

/// The kind new states are numbered as (`[numbered] State = [...]` in
/// `march.ids.toml`).
pub const NUMBERED_KIND: &str = "State";

/// The module of a project file (`src/events/belgium.march` →
/// `events.belgium`), as the build's keys use it.
pub fn module_of(file: &Path) -> String {
    let rel = file.strip_prefix("src").unwrap_or(file);
    let parts: Vec<String> = rel
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect();
    let joined = parts.join(".");
    joined.strip_suffix(".march").unwrap_or(&joined).to_owned()
}

/// The key the build numbers a new state under (`map::Kempen`).
pub fn new_state_key(s: &NewState) -> String {
    format!("{}::{}", module_of(&s.file), s.ident)
}

/// The order the build numbers new states in (1-based positions). With
/// the project's id registry: its stored order for keys still declared,
/// new keys after (what the build does); without one: the declared order.
fn numbered(ids: Option<&IdRegistry>, declared: &[String]) -> Vec<(String, u32)> {
    // A copy: Studio reads the order, the build writes it.
    let mut reg = ids.cloned().unwrap_or_default();
    reg.numbered(NUMBERED_KIND, declared)
}

/// The name key of state `id` written the way the game writes its states'
/// keys: a game state's key with its number in it, that number replaced
/// (`None` when no key holds its state's number). The Studio knows no
/// game's key format; the map data shows it.
fn key_like_the_game(map: &march_map::Map, id: u32) -> Option<String> {
    map.states().find_map(|s| {
        let n = s.id.to_string();
        let at = s.key.rfind(&n)?;
        Some(format!("{}{id}{}", &s.key[..at], &s.key[at + n.len()..]))
    })
}

/// The project's state setups as the Map tab sees them, published each
/// time they change (`publish`), read by the Inspector (`current`).
#[derive(Debug, Clone, Default)]
pub struct SetupWorld {
    pub setups: Setups,
    /// The states as the mod starts them: states with a setup, states
    /// whose provinces changed, and new states; and province terrain.
    pub effective: Arc<march_map::StateOverride>,
    /// The Map tab's "Setup" mode is on: the state card is editable.
    pub editing: bool,
    /// New states' numbers, by identifier.
    pub numbers: BTreeMap<String, u32>,
    /// Game states whose provinces changed.
    pub reshaped: std::collections::BTreeSet<u32>,
}

impl SetupWorld {
    /// Reads the documents and computes the effective states over `map`.
    /// New states are numbered after the map's highest state, in the order
    /// `ids` (the project's `march.ids.toml`) keeps.
    pub fn build<'a>(
        docs: impl IntoIterator<Item = (&'a Path, &'a str)>,
        map: Option<&march_map::Map>,
        ids: Option<&IdRegistry>,
    ) -> SetupWorld {
        let setups = Setups::read(docs);
        let mut world = SetupWorld {
            setups,
            ..SetupWorld::default()
        };
        let Some(map) = map else {
            return world;
        };
        let highest = map.states().map(|s| s.id).max().unwrap_or(0);
        let keys = world.new_state_keys();
        let order = numbered(ids, &keys);
        for (s, key) in world.setups.new_states.iter().zip(&keys) {
            if let Some((_, n)) = order.iter().find(|(k, _)| k == key) {
                world.numbers.insert(s.ident.clone(), highest + n);
            }
        }
        // The states as set up, before provinces move.
        let mut states: BTreeMap<u32, march_map::State> = BTreeMap::new();
        for (id, s) in &world.setups.states {
            if let Some(base) = map.state(*id) {
                let start = apply(&start_of(base), &s.changes);
                states.insert(*id, to_map_state(base, &start));
            }
        }
        for s in &world.setups.new_states {
            let Some(&id) = world.numbers.get(&s.ident) else {
                continue;
            };
            let base = march_map::State {
                id,
                key: key_like_the_game(map, id).unwrap_or_else(|| s.ident.clone()),
                name: s.name.clone().unwrap_or_else(|| s.ident.clone()),
                ..march_map::State::default()
            };
            let start = apply(&StateStart::default(), &s.changes);
            let mut st = to_map_state(&base, &start);
            st.manpower = start.manpower.map_or(0, |m| m as i64);
            states.insert(id, st);
        }
        // Where each mentioned province ends: taken out first, then put in.
        let mut moved: BTreeMap<u32, Option<u32>> = BTreeMap::new();
        for (id, s) in &world.setups.states {
            for &p in &s.changes.provinces_remove {
                if map.state_of(p) == Some(*id) {
                    moved.insert(p, None);
                }
            }
        }
        for (id, s) in &world.setups.states {
            for &p in &s.changes.provinces_add {
                moved.insert(p, Some(*id));
            }
        }
        for s in &world.setups.new_states {
            if let Some(&id) = world.numbers.get(&s.ident) {
                for &p in &s.provinces {
                    moved.insert(p, Some(id));
                }
            }
        }
        for (&p, &to) in &moved {
            let from = map.state_of(p);
            if from == to || map.province(p).is_none() {
                continue;
            }
            let take = |id: u32, states: &mut BTreeMap<u32, march_map::State>| {
                if !states.contains_key(&id)
                    && let Some(base) = map.state(id)
                {
                    states.insert(id, base.clone());
                }
            };
            if let Some(f) = from {
                take(f, &mut states);
                world.reshaped.insert(f);
            }
            if let Some(t) = to {
                take(t, &mut states);
                if map.state(t).is_some() {
                    world.reshaped.insert(t);
                }
            }
            // Its victory points and province buildings go with it.
            let (mut vps, mut buildings) = (Vec::new(), None);
            if let Some(old) = from.and_then(|f| states.get_mut(&f)) {
                old.provinces.retain(|q| *q != p);
                old.victory_points.retain(|v| {
                    let here = v.0 == p;
                    if here {
                        vps.push(*v);
                    }
                    !here
                });
                buildings = old.province_buildings.remove(&p);
            }
            if let Some(new) = to.and_then(|t| states.get_mut(&t)) {
                if !new.provinces.contains(&p) {
                    new.provinces.push(p);
                    new.provinces.sort_unstable();
                }
                for v in vps {
                    if !new.victory_points.iter().any(|w| w.0 == p) {
                        new.victory_points.push(v);
                    }
                }
                if let Some(b) = buildings {
                    new.province_buildings.entry(p).or_insert(b);
                }
            }
        }
        let mut over: march_map::StateOverride = states.into_iter().collect();
        for (p, d) in &world.setups.provinces {
            if let Some(t) = &d.terrain {
                over.set_terrain(*p, Some(t.clone()));
            }
        }
        world.effective = Arc::new(over);
        world
    }

    /// The changes written for a state (empty when it has no setup).
    pub fn changes(&self, state: u32) -> Changes {
        self.setups
            .get(state)
            .map(|s| s.changes.clone())
            .unwrap_or_default()
    }

    /// The number of new state `ident`.
    pub fn new_state_id(&self, ident: &str) -> Option<u32> {
        self.numbers.get(ident).copied()
    }

    /// The new state numbered `id`.
    pub fn new_state_at(&self, id: u32) -> Option<&NewState> {
        let ident = self
            .numbers
            .iter()
            .find(|(_, n)| **n == id)
            .map(|(i, _)| i)?;
        self.setups.new_state(ident)
    }

    /// The keys the build numbers the new states under, in declared order.
    pub fn new_state_keys(&self) -> Vec<String> {
        self.setups.new_states.iter().map(new_state_key).collect()
    }

    /// A game state the mod changes: it has a setup, or its provinces
    /// changed.
    pub fn is_changed(&self, state: u32) -> bool {
        self.setups.states.contains_key(&state) || self.reshaped.contains(&state)
    }
}

fn world_key() -> egui::Id {
    egui::Id::unique("march-studio-state-setup-world")
}

/// Publishes the setup world to every view (`None` clears it).
pub fn publish(ctx: &egui::Context, world: Option<Arc<SetupWorld>>) {
    ctx.data_mut(|d| match world {
        Some(w) => {
            d.insert_temp(world_key(), w);
        }
        None => {
            d.remove::<Arc<SetupWorld>>(world_key());
        }
    });
}

/// The setup world the Map tab published, if any.
pub fn current(ctx: &egui::Context) -> Option<Arc<SetupWorld>> {
    ctx.data(|d| d.get_temp::<Arc<SetupWorld>>(world_key()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const F: &str = "src/map.march";

    fn game() -> StateStart {
        StateStart {
            owner: Some("BEL".into()),
            cores: vec!["BEL".into()],
            category: Some("city".into()),
            manpower: Some(100_000),
            buildings: [
                ("infrastructure".to_string(), 3),
                ("arms_factory".into(), 2),
            ]
            .into_iter()
            .collect(),
            victory_points: [(6446, 30.0)].into_iter().collect(),
            resources: [("steel".to_string(), 4.0)].into_iter().collect(),
            ..StateStart::default()
        }
    }

    fn read(text: &str) -> Setups {
        Setups::read([(Path::new(F), text)])
    }

    /// Writes `ch` for state 6 into `text` and returns the new text.
    fn write(text: &str, state: u32, ch: Option<Changes>) -> String {
        let setups = read(text);
        let mut w = Write::default();
        w.states.insert(state, ch);
        let ops = w.ops(
            &setups,
            &|p| (p == Path::new(F)).then(|| text.to_owned()),
            &|_| Some("Flanders".into()),
        );
        let mut out = text.to_owned();
        for op in ops {
            match op {
                EditOp::ReplaceText {
                    start, end, text, ..
                } => out.replace_range(start as usize..end as usize, &text),
                other => panic!("unexpected {other:?}"),
            }
        }
        out
    }

    fn parses(text: &str) {
        let (_, diags) = march_syntax::parse(march_diagnostics::FileId(0), text);
        assert!(diags.is_empty(), "{text}\n{diags:?}");
    }

    #[test]
    fn reads_every_field_and_keeps_the_rest() {
        let text = "event A for BEL {\n    title = \"setup State(9) { owner = X }\"\n}\n\n\
            setup State(6) { // Flanders\n    owner = HOL\n    controller = GER\n    cores += [HOL, LUX /* Luxembourg */]\n    cores -= [BEL]\n    claims += [GER]\n    category = metropolis\n    manpower = 1_200_000\n    buildings {\n        arms_factory = 4\n    }\n    resources { steel = 6; oil = 2 }\n    victoryPoints { Province(6446) = 10 }\n    provinceBuildings Province(6446) { naval_base = 3 }\n    withDlc \"Arms Against Tyranny\" { cores += [FRA] }\n    at 1939.1.1 { owner = GER }\n}\n";
        parses(text);
        let s = read(text);
        assert_eq!(s.states.len(), 1, "not inside a string");
        let st = &s.states[&6];
        let ch = &st.changes;
        assert_eq!(ch.owner.as_deref(), Some("HOL"));
        assert_eq!(ch.controller.as_deref(), Some("GER"));
        assert_eq!(ch.cores_add, vec!["HOL", "LUX"]);
        assert_eq!(ch.cores_remove, vec!["BEL"]);
        assert_eq!(ch.claims_add, vec!["GER"]);
        assert_eq!(ch.category.as_deref(), Some("metropolis"));
        assert_eq!(ch.manpower, Some(1_200_000));
        assert_eq!(ch.buildings.get("arms_factory"), Some(&4));
        assert_eq!(ch.resources.get("oil"), Some(&2.0));
        assert_eq!(ch.victory_points.get(&6446), Some(&10.0));
        assert_eq!(
            st.kept, 3,
            "province buildings, the DLC and the dated block"
        );
        assert_eq!(st.line(text), 5);
        let e = apply(&game(), ch);
        assert_eq!(e.owner.as_deref(), Some("HOL"));
        assert_eq!(e.controller.as_deref(), Some("GER"));
        assert_eq!(e.cores, vec!["HOL", "LUX"]);
        assert_eq!(e.buildings.get("infrastructure"), Some(&3), "kept");
        assert_eq!(e.buildings.get("arms_factory"), Some(&4));
    }

    #[test]
    fn new_setup_appended_with_a_name() {
        let text = "event A for BEL {\n    title = \"A\"\n}\n";
        let mut ch = Changes::default();
        ch.paint(&game(), "HOL", true);
        let out = write(text, 6, Some(ch));
        assert_eq!(
            out,
            "event A for BEL {\n    title = \"A\"\n}\n\nsetup State(6) { // Flanders\n    owner = HOL\n    cores += [HOL]\n}\n"
        );
        parses(&out);
    }

    #[test]
    fn edits_touch_only_their_value() {
        let text = "// head\nsetup State(6) {\n    owner = HOL // why\n    manpower = 5\n    at 1939.1.1 { owner = GER }\n}\n// tail\n";
        let mut ch = read(text).states[&6].changes.clone();
        ch.owner = Some("LUX".into());
        let out = write(text, 6, Some(ch.clone()));
        assert_eq!(out, text.replace("owner = HOL", "owner = LUX"));
        // A new field goes before the dated block; a removed one takes its line.
        ch.manpower = None;
        ch.set_building(&game(), "arms_factory", 5);
        ch.add_core(&game(), "LUX");
        let out = write(text, 6, Some(ch));
        assert_eq!(
            out,
            "// head\nsetup State(6) {\n    owner = LUX // why\n    cores += [LUX]\n    buildings {\n        arms_factory = 5\n    }\n    at 1939.1.1 { owner = GER }\n}\n// tail\n"
        );
        parses(&out);
    }

    #[test]
    fn block_entries_edited_in_place() {
        let text = "setup State(6) {\n    buildings {\n        infrastructure = 5\n        arms_factory = 4\n    }\n}\n";
        let g = game();
        let mut ch = read(text).states[&6].changes.clone();
        ch.set_building(&g, "arms_factory", 2); // the game's: goes
        ch.set_building(&g, "air_base", 1);
        let out = write(text, 6, Some(ch.clone()));
        assert_eq!(
            out,
            "setup State(6) {\n    buildings {\n        infrastructure = 5\n        air_base = 1\n    }\n}\n"
        );
        parses(&out);
        // Last building back to the game: the block goes; nothing left: the
        // setup goes.
        let mut ch = read(&out).states[&6].changes.clone();
        ch.set_building(&g, "infrastructure", 3);
        ch.set_building(&g, "air_base", 0);
        assert!(ch.is_empty());
        assert_eq!(write(&out, 6, Some(ch)), "");
    }

    #[test]
    fn one_line_setups_stay_on_one_line() {
        let text = "setup State(6) { owner = HOL }\n";
        let mut ch = read(text).states[&6].changes.clone();
        ch.manpower = Some(7);
        ch.set_resource(&game(), "steel", 9.0);
        let out = write(text, 6, Some(ch.clone()));
        assert_eq!(
            out,
            "setup State(6) { owner = HOL; manpower = 7; resources { steel = 9 } }\n"
        );
        parses(&out);
        ch.owner = None;
        let out2 = write(&out, 6, Some(ch));
        assert_eq!(
            out2,
            "setup State(6) { manpower = 7; resources { steel = 9 } }\n"
        );
    }

    #[test]
    fn new_field_before_a_closing_brace_at_the_line_start() {
        let text = "setup State(34) {\n    owner = GER\n}\n";
        let mut ch = read(text).states[&34].changes.clone();
        ch.set_building(&game(), "infrastructure", 4);
        assert_eq!(
            write(text, 34, Some(ch)),
            "setup State(34) {\n    owner = GER\n    buildings {\n        infrastructure = 4\n    }\n}\n"
        );
    }

    #[test]
    fn neighbouring_setups_reset_together() {
        let text =
            "setup State(34) {\n    owner = GER\n}\n\nsetup State(6) {\n    owner = HOL\n}\n";
        let setups = read(text);
        let mut w = Write::default();
        w.reset(34);
        w.reset(6);
        let ops = w.ops(&setups, &|_| Some(text.to_owned()), &|_| None);
        let mut out = text.to_owned();
        for op in ops {
            if let EditOp::ReplaceText {
                start, end, text, ..
            } = op
            {
                out.replace_range(start as usize..end as usize, &text);
            }
        }
        assert_eq!(out, "");
    }

    #[test]
    fn reset_removes_the_declaration_and_its_blank_line() {
        let text = "event A for BEL {\n}\n\nsetup State(6) {\n    owner = HOL\n}\n\nsetup State(7) {\n    owner = HOL\n}\n";
        let out = write(text, 6, None);
        assert_eq!(
            out,
            "event A for BEL {\n}\n\nsetup State(7) {\n    owner = HOL\n}\n"
        );
        let out = write(text, 7, None);
        assert_eq!(
            out,
            "event A for BEL {\n}\n\nsetup State(6) {\n    owner = HOL\n}\n"
        );
        // A setup with entries kept as written stays, emptied of the rest.
        let text = "setup State(6) {\n    owner = HOL\n    at 1939.1.1 { owner = GER }\n}\n";
        let out = write(text, 6, Some(Changes::default()));
        assert_eq!(
            out,
            "setup State(6) {\n    at 1939.1.1 { owner = GER }\n}\n"
        );
    }

    #[test]
    fn core_bookkeeping_against_the_game() {
        let g = game();
        let mut ch = Changes::default();
        ch.remove_core(&g, "BEL");
        assert_eq!(ch.cores_remove, vec!["BEL"]);
        ch.add_core(&g, "BEL");
        assert!(ch.is_empty(), "adding it back undoes the removal");
        ch.add_core(&g, "HOL");
        ch.add_core(&g, "HOL");
        assert_eq!(ch.cores_add, vec!["HOL"]);
        ch.remove_core(&g, "HOL");
        assert!(ch.is_empty());
        ch.set_cores(&g, &["HOL".into()]);
        assert_eq!(ch.cores_add, vec!["HOL"]);
        assert_eq!(ch.cores_remove, vec!["BEL"]);
        // Owner back to the game's: nothing written.
        ch = Changes::default();
        ch.paint(&g, "BEL", false);
        assert!(ch.is_empty());
        ch.paint(&g, "HOL", false);
        assert_eq!(ch.owner.as_deref(), Some("HOL"));
        ch.paint(&g, "BEL", false);
        assert!(ch.is_empty());
    }

    #[test]
    fn controller_defaults_to_the_owner() {
        let mut g = game();
        g.controller = Some("GER".into());
        let mut ch = Changes::default();
        ch.paint(&g, "HOL", false);
        let e = apply(&g, &ch);
        assert_eq!(e.owner.as_deref(), Some("HOL"));
        assert_eq!(e.controller, None, "a new owner controls it");
        ch.set_controller(&g, Some("FRA"));
        assert_eq!(apply(&g, &ch).controller.as_deref(), Some("FRA"));
        ch.set_controller(&g, None);
        assert_eq!(ch.controller, None);
        // The game's owner: its controller is the game's unless changed.
        let mut ch = Changes::default();
        ch.set_controller(&g, Some("GER"));
        assert_eq!(ch.controller, None);
        ch.set_controller(&g, None);
        assert_eq!(
            ch.controller.as_deref(),
            Some("BEL"),
            "the owner takes it back"
        );
    }

    #[test]
    fn several_states_in_one_write() {
        let text = "setup State(6) {\n    owner = HOL\n}\n";
        let setups = read(text);
        let mut w = Write::default();
        let mut a = Changes::default();
        a.paint(&game(), "LUX", false);
        w.set(6, a.clone());
        w.set(7, a.clone());
        w.set(8, a);
        let ops = w.ops(
            &setups,
            &|p| (p == Path::new(F)).then(|| text.to_owned()),
            &|s| Some(format!("S{s}")),
        );
        assert_eq!(ops.len(), 1, "one edit for the file");
        let EditOp::ReplaceText { text: t, start, .. } = &ops[0] else {
            panic!()
        };
        assert_eq!(*start as usize, text.find("HOL").unwrap());
        assert!(t.contains("setup State(7) { // S7") && t.contains("setup State(8)"));
        // Without any setup file: a new file.
        let ops = w.ops(&Setups::default(), &|_| None, &|_| None);
        assert!(
            matches!(&ops[..], [EditOp::AddDecl { file, .. }] if file == Path::new(DEFAULT_FILE))
        );
    }
}
