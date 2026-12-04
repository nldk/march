//! Map picks for State / Province / Country values (Studio part 2).
//!
//! Which values get a 🗺️ button ([`pick_kind`]), what the picker
//! preselects ([`parse_current`]), the names shown next to values
//! ([`names_from_game`], [`value_name`]), and how a pick is written back:
//! the edit is built when the button is pressed, through the usual
//! actions, with [`SENTINEL`] as the value; [`on_pick`] puts the picked
//! value (`Picked::to_march`, with its name comment) in its place.

use super::values::ValueKind;
use march_edit::EditOp;
use march_gamepack::GameData;
use march_studio_ui::pick::{PickNames, PickedItem};
use march_studio_ui::{OnPick, PickKind, Picked};
use std::collections::HashMap;

/// Stands for the picked value in an edit built before the pick (a valid
/// identifier, so the edit parses).
pub const SENTINEL: &str = "__march_map_pick__";

/// The picker kind for a MARCH scope type name.
pub fn kind_of_scope(scope: &str) -> Option<PickKind> {
    Some(match scope {
        "State" => PickKind::State,
        "Province" => PickKind::Province,
        "Country" => PickKind::Country,
        _ => return None,
    })
}

fn list_of(kind: PickKind) -> PickKind {
    match kind {
        PickKind::State => PickKind::States,
        PickKind::Province => PickKind::Provinces,
        PickKind::Country => PickKind::Countries,
        k => k,
    }
}

/// Whether `kind` takes a list.
pub fn is_list(kind: PickKind) -> bool {
    matches!(
        kind,
        PickKind::States | PickKind::Provinces | PickKind::Countries
    )
}

/// The kind of one item of `kind`.
pub fn item_of(kind: PickKind) -> PickKind {
    match kind {
        PickKind::States => PickKind::State,
        PickKind::Provinces => PickKind::Province,
        PickKind::Countries => PickKind::Country,
        k => k,
    }
}

/// The picker kind of a value: State, Province and Country scopes and
/// lists of them; `None` for everything else (no 🗺️ button).
pub fn pick_kind(kind: &ValueKind) -> Option<PickKind> {
    match kind {
        ValueKind::Scope(s) => kind_of_scope(s),
        ValueKind::List(item) => match item.as_ref() {
            ValueKind::Scope(s) => kind_of_scope(s).map(list_of),
            _ => None,
        },
        _ => None,
    }
}

/// `text` without `//` and `/* */` comments.
fn strip_comments(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while !rest.is_empty() {
        if let Some(r) = rest.strip_prefix("/*") {
            rest = r.find("*/").map_or("", |i| &r[i + 2..]);
            out.push(' ');
        } else if let Some(r) = rest.strip_prefix("//") {
            rest = r.find('\n').map_or("", |i| &r[i..]);
        } else {
            let c = rest.chars().next().unwrap_or(' ');
            out.push(c);
            rest = &rest[c.len_utf8()..];
        }
    }
    out
}

/// A value without its comments, trimmed (`State(6) // Flanders` →
/// `State(6)`).
pub fn bare(text: &str) -> String {
    strip_comments(text).trim().to_owned()
}

/// A pick of `kind` holding `items` (single kinds: the first).
pub fn from_items(kind: PickKind, items: &[PickedItem]) -> Option<Picked> {
    let ids = || {
        items
            .iter()
            .filter_map(|i| match i {
                PickedItem::State(n) | PickedItem::Province(n) => Some(*n),
                PickedItem::Country(_) => None,
            })
            .collect()
    };
    let tags = || {
        items
            .iter()
            .filter_map(|i| match i {
                PickedItem::Country(t) => Some(t.clone()),
                _ => None,
            })
            .collect()
    };
    Some(match kind {
        PickKind::States => Picked::States(ids()),
        PickKind::Provinces => Picked::Provinces(ids()),
        PickKind::Countries => Picked::Countries(tags()),
        _ => match items.first()? {
            PickedItem::State(n) => Picked::State(*n),
            PickedItem::Province(n) => Picked::Province(*n),
            PickedItem::Country(t) => Picked::Country(t.clone()),
        },
    })
}

/// `State(6)` → 6 for `ctor = "State"`.
fn ctor_id(text: &str, ctor: &str) -> Option<u32> {
    let inner = text.strip_prefix(ctor)?.trim_start().strip_prefix('(')?;
    inner.strip_suffix(')')?.trim().parse().ok()
}

/// A country tag as written in MARCH: `BEL`, `GER`, `D01`.
fn is_tag(text: &str) -> bool {
    text.len() == 3
        && text.starts_with(|c: char| c.is_ascii_uppercase())
        && text
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
}

/// The value of a field of `kind` as a pick, to preselect it: `State(6)`,
/// `Province(1234) // Flanders, province 1234`, `BEL`,
/// `[State(6) /* Flanders */]`. `None` when it is not a literal of that
/// kind (`capital`, `this`, a variable).
pub fn parse_current(text: &str, kind: PickKind) -> Option<Picked> {
    let t = strip_comments(text);
    let t = t.trim();
    if is_list(kind) {
        let inner = t.strip_prefix('[')?.strip_suffix(']')?;
        let items = inner
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| parse_current(s, item_of(kind)))
            .collect::<Option<Vec<Picked>>>()?;
        let ids = || {
            items
                .iter()
                .filter_map(|i| match i {
                    Picked::State(n) | Picked::Province(n) => Some(*n),
                    _ => None,
                })
                .collect()
        };
        return Some(match kind {
            PickKind::States => Picked::States(ids()),
            PickKind::Provinces => Picked::Provinces(ids()),
            _ => Picked::Countries(
                items
                    .iter()
                    .filter_map(|i| match i {
                        Picked::Country(t) => Some(t.clone()),
                        _ => None,
                    })
                    .collect(),
            ),
        });
    }
    match kind {
        PickKind::State => ctor_id(t, "State").map(Picked::State),
        PickKind::Province => ctor_id(t, "Province").map(Picked::Province),
        _ => is_tag(t).then(|| Picked::Country(t.to_owned())),
    }
}

/// Whether `name` is an unlocalised key rather than a name: one word of
/// identifier characters holding the object's number (`STATE_6`).
fn is_key(name: &str, id: &str) -> bool {
    name.contains(id)
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
}

/// Names of the installed game's states, provinces (`Flanders, province
/// 1234`, as the map picker names them) and countries. Unlocalised state
/// names (the key itself, whatever the game's key format) are left out.
pub fn names_from_game(game: &GameData) -> PickNames {
    let list = |k: &str| game.objects.get(k).map(Vec::as_slice).unwrap_or_default();
    let states: HashMap<u32, String> = list("State")
        .iter()
        .filter(|o| !o.name.is_empty() && !is_key(&o.name, &o.id))
        .filter_map(|o| Some((o.id.parse().ok()?, o.name.clone())))
        .collect();
    let provinces = list("Province")
        .iter()
        .filter_map(|o| {
            let id: u32 = o.id.parse().ok()?;
            let state: u32 = o.props.get("state")?.parse().ok()?;
            Some((id, format!("{}, province {id}", states.get(&state)?)))
        })
        .collect();
    let countries = list("Country")
        .iter()
        .filter(|o| !o.name.is_empty() && o.name != o.id)
        .map(|o| (o.id.clone(), o.name.clone()))
        .collect();
    PickNames {
        states,
        provinces,
        countries,
    }
}

/// The names of what a value of `kind` holds (`Flanders`; lists: each
/// known name), for the chip next to it. Empty when not a literal or not
/// known.
pub fn value_names(text: &str, kind: PickKind, names: &PickNames) -> Vec<String> {
    parse_current(text, kind)
        .map(|p| {
            p.items()
                .iter()
                .filter_map(|i| names.get(i).map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

/// The name of one value of `kind` (`State(6)` → `Flanders`).
pub fn value_name(text: &str, kind: PickKind, names: &PickNames) -> Option<String> {
    let item: PickedItem = parse_current(text, item_of(kind))?
        .items()
        .into_iter()
        .next()?;
    names.get(&item).map(str::to_owned)
}

/// Whether the sentinel in `payload` ends its line: only blanks follow it
/// up to a line break; at the very end of the payload, `at_end`.
fn ends_line(payload: &str, at_end: bool) -> Option<bool> {
    let i = payload.find(SENTINEL)?;
    let after = &payload[i + SENTINEL.len()..];
    let line = match after.find('\n') {
        Some(n) => return Some(after[..n].trim().is_empty()),
        None => after,
    };
    Some(line.trim().is_empty() && at_end)
}

/// `op` with the picked value in place of [`SENTINEL`]. `tail`: the file
/// text after a `ReplaceText` (to know whether the value ends its line).
pub fn substitute(op: &EditOp, picked: &Picked, tail: &str) -> EditOp {
    let fill = |payload: &str, at_end: bool| -> String {
        match ends_line(payload, at_end) {
            Some(eol) => payload.replacen(SENTINEL, &picked.to_march(eol), 1),
            None => payload.to_owned(),
        }
    };
    let rest_of_line_free = tail
        .split('\n')
        .next()
        .unwrap_or_default()
        .trim()
        .is_empty();
    match op.clone() {
        // Field values and block bodies are on their own lines.
        EditOp::SetField {
            decl,
            field,
            value: Some(v),
        } => EditOp::SetField {
            decl,
            field,
            value: Some(fill(&v, true)),
        },
        EditOp::SetBlock {
            decl,
            block,
            body: Some(b),
        } => EditOp::SetBlock {
            decl,
            block,
            body: Some(fill(&b, true)),
        },
        // A clause is `name: expr` on one line.
        EditOp::SetClause {
            decl,
            clause,
            expr: Some(e),
        } => EditOp::SetClause {
            decl,
            clause,
            expr: Some(fill(&e, true)),
        },
        EditOp::ReplaceText {
            file,
            start,
            end,
            text,
        } => EditOp::ReplaceText {
            file,
            start,
            end,
            text: fill(&text, rest_of_line_free),
        },
        other => other,
    }
}

/// Whether an edit holds the [`SENTINEL`].
pub fn has_sentinel(op: &EditOp) -> bool {
    match op {
        EditOp::SetField { value: Some(t), .. }
        | EditOp::SetBlock { body: Some(t), .. }
        | EditOp::SetClause { expr: Some(t), .. }
        | EditOp::ReplaceText { text: t, .. } => t.contains(SENTINEL),
        _ => false,
    }
}

/// The `on_pick` of a request: `ops` (built with the sentinel) with the
/// picked value in place. `file_text`: the file the ops apply to, as it
/// was when they were built.
pub fn on_pick(ops: Vec<EditOp>, file_text: Option<String>) -> OnPick {
    Box::new(move |picked: &Picked| {
        ops.iter()
            .map(|op| {
                let tail = match (op, &file_text) {
                    (EditOp::ReplaceText { end, .. }, Some(t)) => {
                        t.get(*end as usize..).unwrap_or_default()
                    }
                    _ => "",
                };
                substitute(op, picked, tail)
            })
            .collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::values::Unit;
    use march_studio_ui::pick::with_names;

    fn names() -> PickNames {
        let mut n = PickNames::default();
        n.states.insert(6, "Flanders".into());
        n.states.insert(34, "Wallonia".into());
        n.provinces.insert(6555, "Flanders, province 6555".into());
        n.countries.insert("BEL".into(), "Belgium".into());
        n
    }

    #[test]
    fn kinds_of_values() {
        let scope = |s: &str| ValueKind::Scope(s.into());
        assert_eq!(pick_kind(&scope("State")), Some(PickKind::State));
        assert_eq!(pick_kind(&scope("Province")), Some(PickKind::Province));
        assert_eq!(pick_kind(&scope("Country")), Some(PickKind::Country));
        let list = |k: ValueKind| ValueKind::List(Box::new(k));
        assert_eq!(pick_kind(&list(scope("State"))), Some(PickKind::States));
        assert_eq!(
            pick_kind(&list(scope("Province"))),
            Some(PickKind::Provinces)
        );
        assert_eq!(
            pick_kind(&list(scope("Country"))),
            Some(PickKind::Countries)
        );
        // Not geographic: no button.
        for k in [
            scope("Character"),
            ValueKind::Int(Unit::None),
            ValueKind::Ident,
            ValueKind::Text,
            ValueKind::Raw,
            ValueKind::Ref("State".into()),
            ValueKind::Enum("Ideology".into()),
            list(ValueKind::Enum("LeaderTrait".into())),
        ] {
            assert_eq!(pick_kind(&k), None, "{k:?}");
        }
    }

    #[test]
    fn current_values() {
        use PickKind::*;
        assert_eq!(parse_current("State(6)", State), Some(Picked::State(6)));
        assert_eq!(
            parse_current("State( 6 ) // Flanders", State),
            Some(Picked::State(6))
        );
        assert_eq!(
            parse_current("Province(6555) /* x */", Province),
            Some(Picked::Province(6555))
        );
        assert_eq!(
            parse_current("BEL /* Belgium */", Country),
            Some(Picked::Country("BEL".into()))
        );
        assert_eq!(
            parse_current(
                "[State(6) /* Flanders */, State(34) /* Wallonia */]",
                States
            ),
            Some(Picked::States(vec![6, 34]))
        );
        assert_eq!(
            parse_current("[BEL, HOL]", Countries),
            Some(Picked::Countries(vec!["BEL".into(), "HOL".into()]))
        );
        assert_eq!(
            parse_current("[]", Provinces),
            Some(Picked::Provinces(vec![]))
        );
        for (t, k) in [
            ("capital", State),
            ("this", Country),
            ("State(6)", Province),
            ("[State(6), capital]", States),
            ("State(6)", States),
            (SENTINEL, State),
        ] {
            assert_eq!(parse_current(t, k), None, "{t}");
        }
    }

    #[test]
    fn chip_names() {
        let n = names();
        assert_eq!(
            value_name("State(6) // Flanders", PickKind::State, &n).as_deref(),
            Some("Flanders")
        );
        assert_eq!(value_name("State(7)", PickKind::State, &n), None);
        assert_eq!(
            value_names("[State(6), State(34), State(7)]", PickKind::States, &n),
            vec!["Flanders".to_string(), "Wallonia".to_string()]
        );
    }

    #[test]
    fn names_from_game_data() {
        use march_gamepack::GameObject;
        let obj = |id: &str, name: &str, props: &[(&str, &str)]| GameObject {
            id: id.into(),
            name: name.into(),
            props: props
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
        };
        let mut game = GameData::default();
        game.objects.insert(
            "State".into(),
            vec![
                obj("6", "Flanders", &[]),
                obj("7", "STATE_7", &[]),
                obj("8", "region-8.name", &[]),
                obj("9", "Zone 9", &[]),
            ],
        );
        game.objects.insert(
            "Province".into(),
            vec![
                obj("6555", "Brussels", &[("state", "6")]),
                obj("12", "12", &[("state", "7")]),
            ],
        );
        game.objects
            .insert("Country".into(), vec![obj("BEL", "Belgium", &[])]);
        let n = names_from_game(&game);
        assert_eq!(n.states.get(&6).map(String::as_str), Some("Flanders"));
        assert!(!n.states.contains_key(&7));
        assert!(!n.states.contains_key(&8), "any key format");
        assert_eq!(n.states.get(&9).map(String::as_str), Some("Zone 9"));
        assert_eq!(
            n.provinces.get(&6555).map(String::as_str),
            Some("Flanders, province 6555")
        );
        assert!(!n.provinces.contains_key(&12));
        assert_eq!(n.countries.get("BEL").map(String::as_str), Some("Belgium"));
    }

    fn decl() -> march_edit::DeclPath {
        march_edit::DeclPath {
            file: "a.march".into(),
            segments: vec![("event".into(), "E".into())],
        }
    }

    #[test]
    fn picks_fill_the_sentinel_with_name_comments() {
        let n = names();
        let block = EditOp::SetBlock {
            decl: decl(),
            block: "body".into(),
            body: Some(format!("addToFaction({SENTINEL})\npoliticalPower += 5")),
        };
        let field = EditOp::SetField {
            decl: decl(),
            field: "capital".into(),
            value: Some(SENTINEL.into()),
        };
        let last_line = EditOp::SetBlock {
            decl: decl(),
            block: "body".into(),
            body: Some(format!("politicalPower += 5\nx = {SENTINEL}")),
        };
        let ops = with_names(&n, || {
            on_pick(vec![block, field, last_line], None)(&Picked::Country("BEL".into()))
        });
        let texts: Vec<String> = ops
            .iter()
            .map(|op| match op {
                EditOp::SetBlock { body: Some(t), .. } => t.clone(),
                EditOp::SetField { value: Some(t), .. } => t.clone(),
                o => panic!("{o:?}"),
            })
            .collect();
        assert_eq!(
            texts,
            vec![
                "addToFaction(BEL /* Belgium */)\npoliticalPower += 5".to_string(),
                "BEL // Belgium".to_string(),
                "politicalPower += 5\nx = BEL // Belgium".to_string(),
            ]
        );
    }

    #[test]
    fn list_picks_and_replace_text() {
        let n = names();
        let text = format!("event E for {SENTINEL} {{\n}}\n");
        let start = text.find(SENTINEL).unwrap() as u32;
        let op = EditOp::ReplaceText {
            file: "a.march".into(),
            start,
            end: start + SENTINEL.len() as u32,
            text: SENTINEL.into(),
        };
        let ops = with_names(&n, || {
            on_pick(vec![op], Some(text.clone()))(&Picked::Country("BEL".into()))
        });
        // `{` follows on the line: a block comment.
        assert!(matches!(&ops[0], EditOp::ReplaceText { text, .. } if text == "BEL /* Belgium */"));

        let op = EditOp::SetField {
            decl: decl(),
            field: "states".into(),
            value: Some(SENTINEL.into()),
        };
        let ops = with_names(&n, || on_pick(vec![op], None)(&Picked::States(vec![6, 34])));
        assert!(matches!(
            &ops[0],
            EditOp::SetField { value: Some(v), .. }
                if v == "[State(6) /* Flanders */, State(34) /* Wallonia */]"
        ));
        // Without names: bare values.
        let op = EditOp::SetField {
            decl: decl(),
            field: "s".into(),
            value: Some(SENTINEL.into()),
        };
        let ops = on_pick(vec![op], None)(&Picked::Province(6555));
        assert!(
            matches!(&ops[0], EditOp::SetField { value: Some(v), .. } if v == "Province(6555)")
        );
    }
}
