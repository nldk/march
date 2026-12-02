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
}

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

/// Every state setup of some documents, by state (the first one when a
/// state has several; [`Setups::duplicates`] lists the others).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Setups {
    pub states: BTreeMap<u32, StateSetup>,
    pub duplicates: Vec<StateSetup>,
}

impl Setups {
    /// Reads every document (project-relative path, text).
    pub fn read<'a>(docs: impl IntoIterator<Item = (&'a Path, &'a str)>) -> Setups {
        let mut out = Setups::default();
        for (path, text) in docs {
            for s in read_file(path, text) {
                match out.states.entry(s.state) {
                    std::collections::btree_map::Entry::Occupied(_) => out.duplicates.push(s),
                    std::collections::btree_map::Entry::Vacant(v) => {
                        v.insert(s);
                    }
                }
            }
        }
        out
    }

    pub fn get(&self, state: u32) -> Option<&StateSetup> {
        self.states.get(&state)
    }

    /// Where a new state setup goes: the file with the most of them, else
    /// [`DEFAULT_FILE`].
    pub fn target_file(&self) -> PathBuf {
        let mut count: BTreeMap<&Path, usize> = BTreeMap::new();
        for s in self.states.values() {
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

/// The state setups of one file.
fn read_file(path: &Path, text: &str) -> Vec<StateSetup> {
    let m = code_mask(text);
    let mut out = Vec::new();
    let mut depth = 0usize;
    let mut i = 0;
    let kw = KEYWORD.as_bytes();
    while i < m.len() {
        match m[i] {
            b'{' => depth += 1,
            b'}' => depth = depth.saturating_sub(1),
            _ => {}
        }
        if depth == 0
            && m[i..].starts_with(kw)
            && (i == 0 || !is_ident(m[i - 1]))
            && m.get(i + kw.len()).is_some_and(|c| !is_ident(*c))
            && let Some((state, open)) = header(&m, text, i + kw.len())
            && let Some(close) = matching(&m, open)
        {
            let body = open + 1..close;
            let entries = entries(&m, text, body.clone());
            let changes = changes_of(text, &entries);
            let kept = entries.iter().filter(|e| !is_known(e)).count();
            out.push(StateSetup {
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
        i += 1;
    }
    out
}

/// `State(6) {` after the keyword: the state and the `{`.
fn header(m: &[u8], text: &str, at: usize) -> Option<(u32, usize)> {
    let i = skip_blank(m, at);
    let call = STATE_CALL.as_bytes();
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

fn is_known(e: &Entry) -> bool {
    use field::*;
    match &e.kind {
        Kind::Assign { key, op, .. } => match key.as_str() {
            OWNER | CONTROLLER | CATEGORY | MANPOWER => *op == Op::Set,
            CORES | CLAIMS => *op != Op::Set,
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
    masked
        .split([',', ' ', '\n', '\t', '\r'])
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .map(str::to_owned)
        .collect()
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

/// Field values as written, in the order new entries are written.
fn wanted(ch: &Changes) -> Vec<(String, Op, Want)> {
    use field::*;
    let mut v = Vec::new();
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
                    && list_items(value_text(text, value)) != *l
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
    let mut s = format!("{KEYWORD} {STATE_CALL}({state}) {{");
    if let Some(n) = name.filter(|n| !n.is_empty()) {
        s.push_str(&format!(" // {n}"));
    }
    s.push('\n');
    for (key, op, w) in wanted(ch) {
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

/// The range to delete for a whole declaration: its lines, and one blank
/// line around it so no double blank line is left.
fn decl_delete_range(text: &str, span: &Range<usize>) -> Range<usize> {
    let ls = text[..span.start].rfind('\n').map_or(0, |i| i + 1);
    let mut le = text[span.end..]
        .find('\n')
        .map_or(text.len(), |i| span.end + i + 1);
    let before_blank = text[ls..span.start].trim().is_empty();
    let start = if before_blank { ls } else { span.start };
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

/// The text of a file after setting the changes of the given states, which
/// already have a setup in this file (`None`: remove the setup).
fn rewrite_file(text: &str, path: &Path, edits_for: &BTreeMap<u32, Option<Changes>>) -> String {
    let m = code_mask(text);
    let mut edits = Vec::new();
    for s in read_file(path, text) {
        let Some(want) = edits_for.get(&s.state) else {
            continue;
        };
        match want {
            Some(ch) if !ch.is_empty() || s.kept > 0 => {
                let indent = s
                    .entries
                    .first()
                    .map(|e| indent_at(text, e.span.start).to_owned())
                    .filter(|_| !one_line(text, &s.body))
                    .unwrap_or_else(|| format!("{}    ", indent_at(text, s.span.start)));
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
            _ => edits.push((decl_delete_range(text, &s.span), String::new())),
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

/// What one gesture writes: the new changes of some states (`None` or
/// empty: back to the game, the setup goes).
#[derive(Debug, Clone, Default)]
pub struct Write {
    pub states: BTreeMap<u32, Option<Changes>>,
}

impl Write {
    pub fn set(&mut self, state: u32, ch: Changes) {
        self.states.insert(state, Some(ch));
    }

    pub fn reset(&mut self, state: u32) {
        self.states.insert(state, None);
    }

    /// The edits: one per file changed (one undo step each with
    /// `Workspace::apply_all`). `text` gives a file's current text;
    /// `name` a state's name for the comment on a new declaration.
    pub fn ops(
        &self,
        setups: &Setups,
        text: &dyn Fn(&Path) -> Option<String>,
        name: &dyn Fn(u32) -> Option<String>,
    ) -> Vec<EditOp> {
        let mut by_file: BTreeMap<PathBuf, BTreeMap<u32, Option<Changes>>> = BTreeMap::new();
        let mut new: Vec<String> = Vec::new();
        for (state, ch) in &self.states {
            match setups.get(*state) {
                Some(s) => {
                    by_file
                        .entry(s.file.clone())
                        .or_default()
                        .insert(*state, ch.clone());
                }
                None => {
                    if let Some(ch) = ch.as_ref().filter(|c| !c.is_empty()) {
                        new.push(new_decl(*state, name(*state).as_deref(), ch));
                    }
                }
            }
        }
        let target = setups.target_file();
        let mut ops = Vec::new();
        let mut target_done = false;
        for (file, states) in &by_file {
            let Some(old) = text(file) else { continue };
            let mut out = rewrite_file(&old, file, states);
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

/// The project's state setups as the Map tab sees them, published each
/// time they change (`publish`), read by the Inspector (`current`).
#[derive(Debug, Clone, Default)]
pub struct SetupWorld {
    pub setups: Setups,
    /// The states as the mod starts them (only states with a setup).
    pub effective: Arc<march_map::StateOverride>,
    /// The Map tab's "Setup" mode is on: the state card is editable.
    pub editing: bool,
}

impl SetupWorld {
    /// Reads the documents and computes the effective states over `map`.
    pub fn build<'a>(
        docs: impl IntoIterator<Item = (&'a Path, &'a str)>,
        map: Option<&march_map::Map>,
    ) -> SetupWorld {
        let setups = Setups::read(docs);
        let mut effective = march_map::StateOverride::new();
        if let Some(map) = map {
            for (id, s) in &setups.states {
                if let Some(base) = map.state(*id) {
                    let start = apply(&start_of(base), &s.changes);
                    effective.insert(*id, to_map_state(base, &start));
                }
            }
        }
        SetupWorld {
            setups,
            effective: Arc::new(effective),
            editing: false,
        }
    }

    /// The changes written for a state (empty when it has no setup).
    pub fn changes(&self, state: u32) -> Changes {
        self.setups
            .get(state)
            .map(|s| s.changes.clone())
            .unwrap_or_default()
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
