//! What the mod's setup makes of the game's start, field by field: the
//! game's value, the mod's value, which entry of the MARCH code sets it,
//! and where a later game date changes it again ("carry forward").
//!
//! [`overlay`] follows the patch semantics of spec §3 on the start the
//! game's reader gives (`StartData::read_country`): a plain assignment
//! replaces the value, `+=` / `-=` add and remove list items, `at <date>`
//! groups apply from their date, `withDlc` groups only for players with
//! that DLC. A host that can patch the game's file itself (Track A's
//! `patch::apply` + `view`) may give that result instead; this is the
//! fallback and the reference the tests check.

use crate::fields::{self, Field, FieldKind};
use crate::model::{Entry, Layer, Op, SetupModel};
use march_gamepack::start::{CountryStart, Date, DlcSet, Faction};
use std::collections::BTreeMap;

/// A field's value, comparable across starts.
#[derive(Debug, Clone, PartialEq, Default)]
pub enum Value {
    #[default]
    None,
    Num(f64),
    Int(i64),
    Text(String),
    Bool(bool),
    Date(Date),
    List(Vec<String>),
    Map(Vec<(String, f64)>),
}

impl Value {
    pub fn is_none(&self) -> bool {
        matches!(self, Value::None)
    }
    pub fn num(&self) -> Option<f64> {
        match self {
            Value::Num(v) => Some(*v),
            Value::Int(v) => Some(*v as f64),
            _ => None,
        }
    }
    pub fn int(&self) -> Option<i64> {
        match self {
            Value::Int(v) => Some(*v),
            Value::Num(v) => Some(v.round() as i64),
            _ => None,
        }
    }
    pub fn text(&self) -> Option<&str> {
        match self {
            Value::Text(t) => Some(t),
            _ => None,
        }
    }
    pub fn list(&self) -> &[String] {
        match self {
            Value::List(l) => l,
            _ => &[],
        }
    }
    pub fn map(&self) -> &[(String, f64)] {
        match self {
            Value::Map(m) => m,
            _ => &[],
        }
    }
}

/// The value of `field` in `start`.
pub fn get(start: &CountryStart, field: Field) -> Value {
    let num = |v: Option<f64>| v.map_or(Value::None, Value::Num);
    let int = |v: Option<u32>| v.map_or(Value::None, |v| Value::Int(v.into()));
    let text = |v: &Option<String>| v.clone().map_or(Value::None, Value::Text);
    let p = &start.politics;
    let d = &start.diplomacy;
    match field {
        Field::Capital => int(start.capital),
        Field::Stability => num(start.stability),
        Field::WarSupport => num(start.war_support),
        Field::ResearchSlots => int(start.research_slots),
        Field::Convoys => int(start.convoys),
        Field::Ruling => text(&p.ruling),
        Field::LastElection => p.last_election.map_or(Value::None, Value::Date),
        Field::ElectionFrequency => int(p.election_frequency),
        Field::ElectionsAllowed => p.elections_allowed.map_or(Value::None, Value::Bool),
        Field::Popularity => {
            Value::Map(p.popularity.iter().map(|(k, v)| (k.clone(), *v)).collect())
        }
        Field::Leader => text(&start.leader),
        Field::Recruit => Value::List(start.recruited.clone()),
        Field::Spirits => Value::List(start.spirits.clone()),
        Field::Research => Value::List(start.research.clone()),
        Field::Guarantees => Value::List(d.guarantees.clone()),
        Field::Puppets => Value::List(d.puppets.iter().map(|(t, _)| t.clone()).collect()),
        Field::FactionName => d
            .faction
            .as_ref()
            .map_or(Value::None, |f| Value::Text(f.name.clone())),
        Field::FactionMembers => Value::List(
            d.faction
                .as_ref()
                .map(|f| f.members.clone())
                .unwrap_or_default(),
        ),
        Field::Opinions => Value::Map(
            d.opinions
                .iter()
                .map(|(k, v)| (k.clone(), *v as f64))
                .collect(),
        ),
        Field::Flags => Value::List(start.flags.clone()),
        Field::Variables => Value::Map(
            start
                .variables
                .iter()
                .map(|(k, v)| (k.clone(), *v))
                .collect(),
        ),
    }
}

/// Sets `field` of `start` to `value` (a value of the wrong kind is
/// ignored).
pub fn set(start: &mut CountryStart, field: Field, value: Value) {
    let u32_of = |v: &Value| v.int().and_then(|i| u32::try_from(i).ok());
    let text_of = |v: Value| match v {
        Value::Text(t) => Some(t),
        _ => None,
    };
    let list_of = |v: Value| match v {
        Value::List(l) => l,
        _ => Vec::new(),
    };
    let p = &mut start.politics;
    match field {
        Field::Capital => start.capital = u32_of(&value),
        Field::Stability => start.stability = value.num(),
        Field::WarSupport => start.war_support = value.num(),
        Field::ResearchSlots => start.research_slots = u32_of(&value),
        Field::Convoys => start.convoys = u32_of(&value),
        Field::Ruling => p.ruling = text_of(value),
        Field::LastElection => {
            p.last_election = match value {
                Value::Date(d) => Some(d),
                _ => None,
            }
        }
        Field::ElectionFrequency => p.election_frequency = u32_of(&value),
        Field::ElectionsAllowed => {
            p.elections_allowed = match value {
                Value::Bool(b) => Some(b),
                _ => None,
            }
        }
        Field::Popularity => p.popularity = value.map().iter().cloned().collect(),
        Field::Leader => start.leader = text_of(value),
        Field::Recruit => start.recruited = list_of(value),
        Field::Spirits => start.spirits = list_of(value),
        Field::Research => start.research = list_of(value),
        Field::Guarantees => start.diplomacy.guarantees = list_of(value),
        Field::Puppets => {
            let old: BTreeMap<String, String> = start.diplomacy.puppets.iter().cloned().collect();
            start.diplomacy.puppets = list_of(value)
                .into_iter()
                .map(|t| {
                    let level = old.get(&t).cloned().unwrap_or_default();
                    (t, level)
                })
                .collect();
        }
        Field::FactionName => match text_of(value) {
            Some(name) => {
                let tag = String::new();
                let f = start.diplomacy.faction.get_or_insert_with(|| Faction {
                    leader: tag,
                    ..Faction::default()
                });
                f.name = name;
            }
            None => start.diplomacy.faction = None,
        },
        Field::FactionMembers => {
            let members = list_of(value);
            if let Some(f) = &mut start.diplomacy.faction {
                f.members = members;
            } else if !members.is_empty() {
                start.diplomacy.faction = Some(Faction {
                    members,
                    ..Faction::default()
                });
            }
        }
        Field::Opinions => {
            start.diplomacy.opinions = value
                .map()
                .iter()
                .map(|(k, v)| (k.clone(), v.round() as i32))
                .collect()
        }
        Field::Flags => start.flags = list_of(value),
        Field::Variables => start.variables = value.map().iter().cloned().collect(),
    }
}

/// A scalar entry's value as `field` holds it.
pub fn parse_scalar(field: Field, text: &str) -> Value {
    let t = text.trim();
    let v = match field {
        Field::Capital => fields::parse_state(t).map(|v| Value::Int(v.into())),
        Field::Stability | Field::WarSupport => fields::parse_percent(t).map(Value::Num),
        Field::ResearchSlots | Field::Convoys | Field::ElectionFrequency => {
            fields::parse_int(t).map(Value::Int)
        }
        Field::LastElection => fields::parse_date(t).map(Value::Date),
        Field::ElectionsAllowed => fields::parse_bool(t).map(Value::Bool),
        Field::Ruling | Field::Leader => Some(Value::Text(fields::item_id(t).to_owned())),
        Field::FactionName => Some(Value::Text(t.trim_matches('"').to_owned())),
        _ => None,
    };
    v.unwrap_or(Value::None)
}

/// A map entry's number (`60%` in popularity, `20` in opinions).
fn map_number(field: Field, text: &str) -> Option<f64> {
    match field {
        Field::Popularity => fields::parse_percent(text),
        _ => text.trim().parse().ok(),
    }
}

/// Whether a layer applies to a player with `dlc` at `at` (`start`: the
/// game's start date, when the top level applies).
pub fn applies(layer: &Layer<'_>, at: Date, dlc: &DlcSet) -> bool {
    let when = layer.date.is_none_or(|d| d <= at);
    let who = layer
        .dlc
        .as_ref()
        .is_none_or(|(name, with)| dlc.contains(name) == *with);
    when && who
}

/// Applies the entries of `field` in one layer to `value`.
fn apply_layer(field: Field, entries: &[&Entry], value: &mut Value) {
    match field.kind() {
        FieldKind::Scalar => {
            if let Some(e) = entries.iter().rfind(|e| e.op == Op::Set) {
                *value = match field {
                    Field::FactionMembers => Value::List(
                        e.items
                            .iter()
                            .flatten()
                            .map(|i| i.id().to_owned())
                            .collect(),
                    ),
                    _ => parse_scalar(field, &e.value),
                };
            }
        }
        FieldKind::List => {
            let mut list = value.list().to_vec();
            for e in entries {
                let ids = e.items.iter().flatten().map(|i| i.id().to_owned());
                match e.op {
                    Op::Set => list = ids.collect(),
                    Op::Add => {
                        for id in ids {
                            if !list.contains(&id) {
                                list.push(id);
                            }
                        }
                    }
                    Op::Sub => {
                        let ids: Vec<String> = ids.collect();
                        list.retain(|x| !ids.contains(x));
                    }
                }
            }
            *value = Value::List(list);
        }
        FieldKind::Map => {
            let mut map = value.map().to_vec();
            for e in entries {
                let Some(n) = map_number(field, &e.value) else {
                    continue;
                };
                let at = map.iter().position(|(k, _)| *k == e.key);
                match (e.op, at) {
                    (Op::Set, Some(i)) => map[i].1 = n,
                    (Op::Add, Some(i)) => map[i].1 += n,
                    (Op::Sub, Some(i)) => map[i].1 -= n,
                    (Op::Sub, None) => map.push((e.key.clone(), -n)),
                    (_, None) => map.push((e.key.clone(), n)),
                }
            }
            *value = Value::Map(map);
        }
    }
}

/// The entries of `field` in one layer's body.
pub fn layer_entries<'a>(layer: &Layer<'a>, field: Field) -> Vec<&'a Entry> {
    match field.kind() {
        FieldKind::Map => layer.body.map(field),
        _ => layer.body.entries_at(field.path()),
    }
}

/// The mod's start: the game's start at `at` for a player with `dlc`,
/// with the setup's changes applied.
pub fn overlay(game: &CountryStart, m: &SetupModel, at: Date, dlc: &DlcSet) -> CountryStart {
    let mut out = game.clone();
    let layers: Vec<Layer<'_>> = m
        .layers()
        .into_iter()
        .filter(|l| applies(l, at, dlc))
        .collect();
    for field in Field::ALL {
        let mut value = get(&out, field);
        let mut touched = false;
        for l in &layers {
            let entries = layer_entries(l, field);
            if !entries.is_empty() {
                touched = true;
                apply_layer(field, &entries, &mut value);
            }
        }
        if touched {
            set(&mut out, field, value);
        }
    }
    // The leader is recruited too.
    if let Some(leader) = out.leader.clone()
        && m.layers()
            .iter()
            .any(|l| applies(l, at, dlc) && !layer_entries(l, Field::Leader).is_empty())
        && !out.recruited.contains(&leader)
    {
        out.recruited.push(leader);
    }
    out
}

/// The entries that change `field` for this player at `at`, in the order
/// they apply (the last one decides a scalar). Empty: the game's value.
pub fn sources<'a>(
    m: &'a SetupModel,
    field: Field,
    at: Date,
    dlc: &DlcSet,
) -> Vec<(&'a Entry, Option<Date>)> {
    m.layers()
        .into_iter()
        .filter(|l| applies(l, at, dlc))
        .flat_map(|l| {
            let date = l.date;
            layer_entries(&l, field).into_iter().map(move |e| (e, date))
        })
        .collect()
}

/// "The game changes this again on <date> — your value is kept."
#[derive(Debug, Clone, PartialEq)]
pub struct CarryNote {
    pub field: Field,
    /// The later bookmark where the game sets it again.
    pub date: Date,
    pub bookmark: String,
    /// What the game sets it to then.
    pub game_value: Value,
}

/// For every field the setup changes at `at`: the first later bookmark
/// where the game's own value differs from its value at `at` (the game
/// re-sets it in a date block) and the setup has no `at` change of its
/// own up to then — the mod's value carries past the game's change.
/// `game_at(date)`: the game's start at a bookmark.
pub fn carry_notes(
    m: &SetupModel,
    at: Date,
    dlc: &DlcSet,
    bookmarks: &[(String, Date)],
    game_at: &mut dyn FnMut(Date) -> CountryStart,
) -> Vec<CarryNote> {
    let now = game_at(at);
    let mut later: Vec<(String, Date, CountryStart)> = Vec::new();
    for (name, d) in bookmarks.iter().filter(|(_, d)| *d > at) {
        later.push((name.clone(), *d, game_at(*d)));
    }
    let mut notes = Vec::new();
    for field in Field::ALL {
        if sources(m, field, at, dlc).is_empty() {
            continue;
        }
        let before = get(&now, field);
        for (name, d, start) in &later {
            // The mod already says what happens by then.
            let own = m.layers().iter().any(|l| {
                l.date.is_some_and(|ld| ld > at && ld <= *d) && !layer_entries(l, field).is_empty()
            });
            if own {
                break;
            }
            let then = get(start, field);
            if game_change_touches(m, field, at, dlc, &before, &then) {
                notes.push(CarryNote {
                    field,
                    date: *d,
                    bookmark: name.clone(),
                    game_value: then,
                });
                break;
            }
        }
    }
    notes
}

/// Whether the game's own change of `field` (from `before` to `then`)
/// touches what the setup changes: any change of a scalar; for a list the
/// items the setup adds or removes; for a map the keys it sets.
fn game_change_touches(
    m: &SetupModel,
    field: Field,
    at: Date,
    dlc: &DlcSet,
    before: &Value,
    then: &Value,
) -> bool {
    if before == then {
        return false;
    }
    let src = sources(m, field, at, dlc);
    match field.kind() {
        FieldKind::Scalar => true,
        FieldKind::List => {
            let touched: Vec<&str> = src
                .iter()
                .flat_map(|(e, _)| e.items.iter().flatten().map(|i| i.id()))
                .collect();
            let (b, t) = (before.list(), then.list());
            b.iter()
                .filter(|x| !t.contains(x))
                .chain(t.iter().filter(|x| !b.contains(x)))
                .any(|x| touched.contains(&x.as_str()))
        }
        FieldKind::Map => src.iter().any(|(e, _)| {
            let find = |v: &Value| v.map().iter().find(|(k, _)| *k == e.key).map(|(_, x)| *x);
            find(before) != find(then)
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use march_edit::DeclPath;
    use std::path::PathBuf;

    fn model(text: &str) -> SetupModel {
        let path = DeclPath {
            file: PathBuf::from("src/setup.march"),
            segments: vec![("setup".into(), "BEL".into())],
        };
        SetupModel::read(text, &path).unwrap()
    }

    fn game() -> CountryStart {
        let mut g = CountryStart {
            capital: Some(6),
            stability: Some(0.45),
            spirits: vec!["neutrality".into(), "divided".into()],
            research: vec!["infantry_weapons".into()],
            ..Default::default()
        };
        g.politics.popularity = [("democratic".into(), 0.6), ("fascism".into(), 0.4)]
            .into_iter()
            .collect();
        g
    }

    #[test]
    fn overlay_replaces_adds_removes() {
        let m = model(
            "setup BEL {\n    stability = 65%\n    spirits += [WarEconomy]\n    spirits -= [game.divided]\n    research += [game.tech_support]\n    politics {\n        popularity { democratic = 50%; fascism = 50% }\n    }\n}\n",
        );
        let out = overlay(&game(), &m, Date(1936, 1, 1), &DlcSet::none());
        assert_eq!(out.stability, Some(0.65));
        assert_eq!(out.spirits, ["neutrality", "WarEconomy"]);
        assert_eq!(out.research, ["infantry_weapons", "tech_support"]);
        assert_eq!(out.politics.popularity["democratic"], 0.5);
        assert_eq!(
            out.capital,
            Some(6),
            "untouched fields keep the game's value"
        );
    }

    #[test]
    fn at_block_applies_from_its_date() {
        let m = model(
            "setup BEL {\n    stability = 65%\n    at \"1939.1.1\" {\n        stability = 55%\n    }\n}\n",
        );
        let none = DlcSet::none();
        assert_eq!(
            overlay(&game(), &m, Date(1936, 1, 1), &none).stability,
            Some(0.65)
        );
        assert_eq!(
            overlay(&game(), &m, Date(1939, 1, 1), &none).stability,
            Some(0.55)
        );
    }

    #[test]
    fn with_dlc_applies_only_with_dlc() {
        let m = model(
            "setup BEL {\n    withDlc \"Expansion\" {\n        spirits += [Extra]\n    }\n}\n",
        );
        let at = Date(1936, 1, 1);
        let with = DlcSet::all(&["Expansion".into()]);
        assert!(
            overlay(&game(), &m, at, &with)
                .spirits
                .contains(&"Extra".to_owned())
        );
        assert!(
            !overlay(&game(), &m, at, &DlcSet::none())
                .spirits
                .contains(&"Extra".to_owned())
        );
    }

    #[test]
    fn carry_forward_note_when_game_resets_later() {
        let m = model("setup BEL {\n    stability = 65%\n    capital = State(7)\n}\n");
        let marks = vec![
            ("1936".to_owned(), Date(1936, 1, 1)),
            ("1939".to_owned(), Date(1939, 1, 1)),
        ];
        let mut game_at = |d: Date| {
            let mut g = game();
            if d >= Date(1939, 1, 1) {
                g.stability = Some(0.3);
            }
            g
        };
        let notes = carry_notes(&m, Date(1936, 1, 1), &DlcSet::none(), &marks, &mut game_at);
        assert_eq!(notes.len(), 1, "{notes:?}");
        assert_eq!(notes[0].field, Field::Stability);
        assert_eq!(notes[0].date, Date(1939, 1, 1));
        assert_eq!(notes[0].game_value, Value::Num(0.3));
        // With its own 1939 change there is nothing to say.
        let m =
            model("setup BEL {\n    stability = 65%\n    at \"1939.1.1\" { stability = 50% }\n}\n");
        assert!(
            carry_notes(&m, Date(1936, 1, 1), &DlcSet::none(), &marks, &mut game_at).is_empty()
        );
        // A list: only when the game's change touches the mod's items.
        let mut game_at = |d: Date| {
            let mut g = game();
            if d >= Date(1939, 1, 1) {
                g.spirits.retain(|s| s != "divided");
            }
            g
        };
        let m = model("setup BEL {\n    spirits += [WarEconomy]\n}\n");
        assert!(
            carry_notes(&m, Date(1936, 1, 1), &DlcSet::none(), &marks, &mut game_at).is_empty()
        );
        let m = model("setup BEL {\n    spirits -= [game.divided]\n}\n");
        assert_eq!(
            carry_notes(&m, Date(1936, 1, 1), &DlcSet::none(), &marks, &mut game_at).len(),
            1
        );
    }

    #[test]
    fn leader_is_recruited() {
        let m = model("setup BEL {\n    leader = HubertPierlot\n}\n");
        let out = overlay(&game(), &m, Date(1936, 1, 1), &DlcSet::none());
        assert_eq!(out.leader.as_deref(), Some("HubertPierlot"));
        assert!(out.recruited.contains(&"HubertPierlot".to_owned()));
    }
}
