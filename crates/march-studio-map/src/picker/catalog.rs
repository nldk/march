//! What the picker can offer: states, provinces and countries with their
//! names, from the loaded map or (without an install) from the project's
//! own sources, and a search over them.

use march_map::{Layered, ProvinceId};
use march_studio_ui::{PickKind, PickNames, PickedItem};
use std::collections::{BTreeMap, HashMap};

/// The kind of single thing a field takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Base {
    State,
    Province,
    Country,
}

impl Base {
    pub fn of(kind: PickKind) -> Base {
        match kind {
            PickKind::State | PickKind::States => Base::State,
            PickKind::Province | PickKind::Provinces => Base::Province,
            PickKind::Country | PickKind::Countries => Base::Country,
        }
    }

    pub fn of_item(item: &PickedItem) -> Base {
        match item {
            PickedItem::State(_) => Base::State,
            PickedItem::Province(_) => Base::Province,
            PickedItem::Country(_) => Base::Country,
        }
    }

    /// `state`, `province`, `country`.
    pub fn noun(self) -> &'static str {
        match self {
            Base::State => "state",
            Base::Province => "province",
            Base::Country => "country",
        }
    }

    pub fn plural(self) -> &'static str {
        match self {
            Base::State => "states",
            Base::Province => "provinces",
            Base::Country => "countries",
        }
    }
}

/// Whether a field takes a list.
pub fn is_multi(kind: PickKind) -> bool {
    matches!(
        kind,
        PickKind::States | PickKind::Provinces | PickKind::Countries
    )
}

/// One thing that can be picked.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub item: PickedItem,
    /// `Flanders`, `Belgium`, `Flanders, province 1234`; empty if unknown.
    pub name: String,
    /// Owner tag (a country's own tag).
    pub owner: Option<String>,
    /// Provinces it covers on the map (empty without a map).
    pub provinces: Vec<ProvinceId>,
    /// Lower-case name for matching.
    name_lc: String,
    /// Lower-case extra words that match (localisation key, owner).
    extra_lc: String,
}

impl Entry {
    pub fn new(item: PickedItem, name: impl Into<String>) -> Entry {
        let name = name.into();
        Entry {
            name_lc: name.to_lowercase(),
            extra_lc: String::new(),
            item,
            name,
            owner: None,
            provinces: Vec::new(),
        }
    }

    fn with_extra(mut self, extra: &str) -> Entry {
        if !self.extra_lc.is_empty() {
            self.extra_lc.push(' ');
        }
        self.extra_lc.push_str(&extra.to_lowercase());
        self
    }

    /// The id as text: `6`, `1234`, `BEL`.
    pub fn id_text(&self) -> String {
        match &self.item {
            PickedItem::State(i) | PickedItem::Province(i) => i.to_string(),
            PickedItem::Country(t) => t.clone(),
        }
    }

    /// What a row shows: the name, or the value when the name is unknown.
    pub fn title(&self) -> String {
        if self.name.is_empty() {
            self.item.value()
        } else {
            self.name.clone()
        }
    }

    /// How well `q` (lower case, trimmed) matches; lower is better.
    fn score(&self, q: &str, id_query: Option<&str>) -> Option<u8> {
        let id = self.id_text().to_lowercase();
        if let Some(n) = id_query {
            if id == n {
                return Some(0);
            }
            if matches!(self.item, PickedItem::State(_) | PickedItem::Province(_)) {
                return id.starts_with(n).then_some(6);
            }
        }
        if id == q {
            return Some(0);
        }
        if self.name_lc == q {
            return Some(1);
        }
        if self.name_lc.starts_with(q) {
            return Some(2);
        }
        if self
            .name_lc
            .split(|c: char| !c.is_alphanumeric())
            .any(|w| w.starts_with(q))
        {
            return Some(3);
        }
        if self.name_lc.contains(q) {
            return Some(4);
        }
        if self.extra_lc.contains(q) {
            return Some(5);
        }
        None
    }
}

/// Everything the picker offers.
#[derive(Debug, Clone, Default)]
pub struct Catalog {
    states: Vec<Entry>,
    provinces: Vec<Entry>,
    countries: Vec<Entry>,
    index: HashMap<PickedItem, (Base, usize)>,
    /// Built from the game's map (else from the project's sources).
    pub from_map: bool,
}

impl Catalog {
    /// Every state, province and country of the map, with the owners as
    /// the mod starts them (its setups over the game's).
    pub fn from_map(map: Layered<'_>) -> Catalog {
        let mut c = Catalog {
            from_map: true,
            ..Catalog::default()
        };
        let mut owned: BTreeMap<&str, Vec<ProvinceId>> = BTreeMap::new();
        let mut states: Vec<_> = map.states().collect();
        states.sort_by_key(|s| s.id);
        for s in &states {
            if let Some(o) = &s.owner {
                owned
                    .entry(o.as_str())
                    .or_default()
                    .extend(s.provinces.iter().copied());
            }
            let mut e = Entry::new(PickedItem::State(s.id), s.name.clone()).with_extra(&s.key);
            if let Some(o) = &s.owner {
                e = e.with_extra(o);
            }
            e.owner = s.owner.clone();
            e.provinces = s.provinces.clone();
            c.push(Base::State, e);
        }
        for p in map.map.provinces() {
            let id = p.id();
            if id == 0 {
                continue;
            }
            let state = map.state_of(id).and_then(|s| map.state(s));
            let place = match state {
                Some(s) => s.name.clone(),
                None if p.kind().is_water() => "Sea".to_owned(),
                None => String::new(),
            };
            let name = if place.is_empty() {
                format!("Province {id}")
            } else {
                format!("{place}, province {id}")
            };
            let mut e = Entry::new(PickedItem::Province(id), name);
            e.owner = map.owner_of(id).map(str::to_owned);
            e.provinces = vec![id];
            c.push(Base::Province, e);
        }
        let mut countries: Vec<_> = map.map.countries().collect();
        countries.sort_by(|a, b| a.tag.cmp(&b.tag));
        for k in countries {
            let mut e = Entry::new(PickedItem::Country(k.tag.clone()), k.name.clone());
            e.owner = Some(k.tag.clone());
            e.provinces = owned.remove(k.tag.as_str()).unwrap_or_default();
            c.push(Base::Country, e);
        }
        c
    }

    /// Without the game: the states, provinces and tags the project's
    /// sources mention, named by the comments next to them
    /// (`State(6) // Flanders`).
    pub fn from_sources<'a>(texts: impl IntoIterator<Item = &'a str>) -> Catalog {
        let mut c = Catalog::default();
        let mut found: BTreeMap<PickedItem, String> = BTreeMap::new();
        for text in texts {
            for line in text.lines() {
                scan_line(line, &mut found);
            }
        }
        for (item, name) in found {
            let base = Base::of_item(&item);
            c.push(base, Entry::new(item, name));
        }
        c
    }

    fn push(&mut self, base: Base, e: Entry) {
        let list = self.list_mut(base);
        list.push(e);
        let i = list.len() - 1;
        let item = list[i].item.clone();
        self.index.insert(item, (base, i));
    }

    fn list_mut(&mut self, base: Base) -> &mut Vec<Entry> {
        match base {
            Base::State => &mut self.states,
            Base::Province => &mut self.provinces,
            Base::Country => &mut self.countries,
        }
    }

    pub fn entries(&self, base: Base) -> &[Entry] {
        match base {
            Base::State => &self.states,
            Base::Province => &self.provinces,
            Base::Country => &self.countries,
        }
    }

    pub fn get(&self, item: &PickedItem) -> Option<&Entry> {
        let (base, i) = *self.index.get(item)?;
        self.entries(base).get(i)
    }

    /// Adds an entry unless there is one for its item (a typed value
    /// without game data).
    pub fn insert(&mut self, e: Entry) {
        if !self.index.contains_key(&e.item) {
            let base = Base::of_item(&e.item);
            self.push(base, e);
        }
    }

    pub fn is_empty(&self) -> bool {
        self.index.is_empty()
    }

    /// Entries of `base` matching `query` (names, ids, tags, `State(6)`),
    /// best first, at most `limit`. `only`: owned by this tag. An empty
    /// query lists everything (filtered by `only`) in id order.
    pub fn search(&self, base: Base, query: &str, only: Option<&str>, limit: usize) -> Vec<&Entry> {
        let q = normalise_query(query);
        let id_query = q
            .chars()
            .all(|c| c.is_ascii_digit())
            .then_some(q.as_str())
            .filter(|s| !s.is_empty());
        let owned = |e: &Entry| only.is_none_or(|t| e.owner.as_deref() == Some(t));
        let mut hits: Vec<(u8, usize, &Entry)> = self
            .entries(base)
            .iter()
            .enumerate()
            .filter(|(_, e)| owned(e))
            .filter_map(|(i, e)| {
                if q.is_empty() {
                    return Some((0, i, e));
                }
                e.score(&q, id_query).map(|s| (s, i, e))
            })
            .collect();
        hits.sort_by_key(|(s, i, _)| (*s, *i));
        hits.into_iter().take(limit).map(|(_, _, e)| e).collect()
    }

    /// Names for the comments written next to picked values.
    pub fn names(&self) -> PickNames {
        let mut n = PickNames::default();
        for (item, &(base, i)) in &self.index {
            let name = &self.entries(base)[i].name;
            if name.is_empty() {
                continue;
            }
            match item {
                PickedItem::State(id) => {
                    n.states.insert(*id, name.clone());
                }
                PickedItem::Province(id) => {
                    n.provinces.insert(*id, name.clone());
                }
                PickedItem::Country(t) => {
                    n.countries.insert(t.clone(), name.clone());
                }
            }
        }
        n
    }
}

/// Lower case, trimmed, `State(6)` / `Province(6)` → `6`.
fn normalise_query(query: &str) -> String {
    let q = query.trim().to_lowercase();
    for prefix in ["state(", "province("] {
        if let Some(rest) = q.strip_prefix(prefix) {
            return rest.trim_end_matches(')').trim().to_owned();
        }
    }
    q
}

/// A value the user typed that names something even without game data:
/// a number for states/provinces, a tag for countries.
pub fn typed_item(base: Base, query: &str) -> Option<PickedItem> {
    let q = query.trim();
    match base {
        Base::State | Base::Province => {
            let n: u32 = normalise_query(q).parse().ok().filter(|&n| n > 0)?;
            Some(if base == Base::State {
                PickedItem::State(n)
            } else {
                PickedItem::Province(n)
            })
        }
        Base::Country => is_tag(q).then(|| PickedItem::Country(q.to_ascii_uppercase())),
    }
}

/// `BEL`, `D01`: three letters or digits, the first a letter.
pub fn is_tag(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 3 && b[0].is_ascii_alphabetic() && b.iter().all(|c| c.is_ascii_alphanumeric())
}

/// Finds `State(n)`, `Province(n)` and upper-case tags on one line, with
/// the comment right after each as its name.
fn scan_line(line: &str, found: &mut BTreeMap<PickedItem, String>) {
    let bytes = line.as_bytes();
    let mut i = 0;
    let mut in_string = false;
    while i < bytes.len() {
        let c = bytes[i];
        if in_string {
            if c == b'\\' {
                i += 2;
                continue;
            }
            if c == b'"' {
                in_string = false;
            }
            i += 1;
            continue;
        }
        match c {
            b'"' => {
                in_string = true;
                i += 1;
                continue;
            }
            b'/' if bytes.get(i + 1) == Some(&b'/') => return,
            b'/' if bytes.get(i + 1) == Some(&b'*') => {
                i = line[i + 2..]
                    .find("*/")
                    .map_or(bytes.len(), |e| i + 2 + e + 2);
                continue;
            }
            _ => {}
        }
        if !(c.is_ascii_alphanumeric() || c == b'_') {
            i += 1;
            continue;
        }
        // A word.
        let start = i;
        while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
            i += 1;
        }
        let word = &line[start..i];
        let item = match word {
            "State" | "Province" if bytes.get(i) == Some(&b'(') => {
                let digits_end = line[i + 1..]
                    .find(|ch: char| !ch.is_ascii_digit())
                    .map_or(line.len(), |e| i + 1 + e);
                let n: Option<u32> = line[i + 1..digits_end].parse().ok();
                if bytes.get(digits_end) != Some(&b')') {
                    continue;
                }
                i = digits_end + 1;
                match (word, n) {
                    ("State", Some(n)) => PickedItem::State(n),
                    (_, Some(n)) => PickedItem::Province(n),
                    _ => continue,
                }
            }
            w if is_tag(w) && w.bytes().all(|b| !b.is_ascii_lowercase()) => {
                PickedItem::Country(w.to_owned())
            }
            _ => continue,
        };
        let name = comment_after(&line[i..]).unwrap_or_default();
        let slot = found.entry(item).or_default();
        if slot.is_empty() {
            *slot = name;
        }
    }
}

/// `// Flanders` or `/* Flanders */` right after a value (after spaces).
fn comment_after(rest: &str) -> Option<String> {
    let r = rest.trim_start();
    if let Some(c) = r.strip_prefix("//") {
        return Some(c.trim().to_owned()).filter(|s| !s.is_empty());
    }
    let c = r.strip_prefix("/*")?;
    let end = c.find("*/")?;
    Some(c[..end].trim().to_owned()).filter(|s| !s.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sources_give_values_and_comment_names() {
        let c = Catalog::from_sources([
            "event e { effect { State(6) // Flanders\n  transfer(State(34) /* Wallonia */, BEL) } }",
            "x = \"GER in a string\" // HOL in a comment\nfocus f { cost: 10 } PROVINCE Province(1234)",
        ]);
        assert_eq!(c.get(&PickedItem::State(6)).unwrap().name, "Flanders");
        assert_eq!(c.get(&PickedItem::State(34)).unwrap().name, "Wallonia");
        assert!(c.get(&PickedItem::Country("BEL".into())).is_some());
        assert!(c.get(&PickedItem::Province(1234)).is_some());
        assert!(c.get(&PickedItem::Country("GER".into())).is_none());
        assert!(c.get(&PickedItem::Country("HOL".into())).is_none());
        assert!(!c.from_map);
    }

    #[test]
    fn query_normalises_values() {
        assert_eq!(normalise_query(" State(6) "), "6");
        assert_eq!(
            typed_item(Base::State, "State(6)"),
            Some(PickedItem::State(6))
        );
        assert_eq!(
            typed_item(Base::Province, "12"),
            Some(PickedItem::Province(12))
        );
        assert_eq!(
            typed_item(Base::Country, "bel"),
            Some(PickedItem::Country("BEL".into()))
        );
        assert_eq!(typed_item(Base::Country, "Belgium"), None);
        assert_eq!(typed_item(Base::State, "0"), None);
    }
}
