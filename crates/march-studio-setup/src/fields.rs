//! The one place that knows how a country setup is written in MARCH: the
//! construct keyword, the field names and blocks, how dates, percents and
//! references are spelled. The setup language (part 4, track B) pins the
//! grammar; when it changes, only this module follows.
//!
//! ```text
//! setup BEL {
//!     capital = State(6)
//!     stability = 65%
//!     politics { ruling = democratic; popularity { democratic = 60% } }
//!     spirits += [WarEconomy]
//!     spirits -= [game.BEL_neutrality_idea]
//!     diplomacy { guarantee += [NED]; opinion { NED = 20 } }
//!     at "1939.1.1" { stability = 55% }
//!     withDlc "By Blood Alone" { … }
//! }
//! ```

use march_gamepack::start::Date;

/// The construct keyword of a country setup.
pub const KEYWORD: &str = "setup";
/// A later bookmark's changes: `at <date> { … }`.
pub const AT: &str = "at";
/// Changes only for players with a DLC: `withDlc "<name>" { … }`.
pub const WITH_DLC: &str = "withDlc";
/// Changes only for players without a DLC.
pub const WITHOUT_DLC: &str = "withoutDlc";
/// The army block (the army tab's, kept as it is here).
pub const ARMY: &str = "army";
/// Prefix of the game's own objects (`game.infantry_weapons1`).
pub const GAME_PREFIX: &str = "game.";

/// How a field holds its value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldKind {
    /// `key = value`.
    Scalar,
    /// `key += [a, b]` / `key -= [c]` against the game's list.
    List,
    /// A block of `key = value` lines replacing the game's map
    /// (`popularity { … }`, `opinion { … }`, `variables { … }`).
    Map,
}

/// Every field the editor shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Field {
    Capital,
    Stability,
    WarSupport,
    ResearchSlots,
    Convoys,
    Ruling,
    LastElection,
    ElectionFrequency,
    ElectionsAllowed,
    Popularity,
    Leader,
    Recruit,
    Spirits,
    Research,
    Guarantees,
    Puppets,
    FactionName,
    FactionMembers,
    Opinions,
    Flags,
    Variables,
}

impl Field {
    pub const ALL: [Field; 21] = [
        Field::Capital,
        Field::Stability,
        Field::WarSupport,
        Field::ResearchSlots,
        Field::Convoys,
        Field::Ruling,
        Field::LastElection,
        Field::ElectionFrequency,
        Field::ElectionsAllowed,
        Field::Popularity,
        Field::Leader,
        Field::Recruit,
        Field::Spirits,
        Field::Research,
        Field::Guarantees,
        Field::Puppets,
        Field::FactionName,
        Field::FactionMembers,
        Field::Opinions,
        Field::Flags,
        Field::Variables,
    ];

    /// Where the field is written: blocks, then the key.
    pub fn path(self) -> &'static [&'static str] {
        match self {
            Field::Capital => &["capital"],
            Field::Stability => &["stability"],
            Field::WarSupport => &["warSupport"],
            Field::ResearchSlots => &["researchSlots"],
            Field::Convoys => &["convoys"],
            Field::Ruling => &["politics", "ruling"],
            Field::LastElection => &["politics", "lastElection"],
            Field::ElectionFrequency => &["politics", "electionFrequency"],
            Field::ElectionsAllowed => &["politics", "electionsAllowed"],
            Field::Popularity => &["politics", "popularity"],
            Field::Leader => &["leader"],
            Field::Recruit => &["recruit"],
            Field::Spirits => &["spirits"],
            Field::Research => &["research"],
            Field::Guarantees => &["diplomacy", "guarantee"],
            Field::Puppets => &["diplomacy", "puppet"],
            Field::FactionName => &["diplomacy", "faction", "name"],
            Field::FactionMembers => &["diplomacy", "faction", "members"],
            Field::Opinions => &["diplomacy", "opinion"],
            Field::Flags => &["flags"],
            Field::Variables => &["variables"],
        }
    }

    pub fn kind(self) -> FieldKind {
        match self {
            Field::Recruit
            | Field::Spirits
            | Field::Research
            | Field::Guarantees
            | Field::Puppets
            | Field::Flags => FieldKind::List,
            Field::Popularity | Field::Opinions | Field::Variables => FieldKind::Map,
            _ => FieldKind::Scalar,
        }
    }

    /// What the editor calls it.
    pub fn label(self) -> &'static str {
        match self {
            Field::Capital => "Capital",
            Field::Stability => "Stability",
            Field::WarSupport => "War support",
            Field::ResearchSlots => "Research slots",
            Field::Convoys => "Convoys",
            Field::Ruling => "Ruling party",
            Field::LastElection => "Last election",
            Field::ElectionFrequency => "Election frequency",
            Field::ElectionsAllowed => "Elections allowed",
            Field::Popularity => "Popularity",
            Field::Leader => "Leader",
            Field::Recruit => "Advisors recruited",
            Field::Spirits => "Spirits",
            Field::Research => "Research",
            Field::Guarantees => "Guarantees",
            Field::Puppets => "Puppets",
            Field::FactionName => "Faction",
            Field::FactionMembers => "Faction members",
            Field::Opinions => "Opinions",
            Field::Flags => "Flags",
            Field::Variables => "Variables",
        }
    }

    /// Items of this list are the game's own objects written `game.<id>`
    /// (countries and flags are written bare).
    pub fn game_items_prefixed(self) -> bool {
        matches!(self, Field::Recruit | Field::Spirits | Field::Research)
    }
}

/// How a date is written (`"1939.1.1"`).
pub fn date_text(d: Date) -> String {
    format!("\"{d}\"")
}

/// A date as written (`"1939.1.1"` or `1939.1.1`).
pub fn parse_date(text: &str) -> Option<Date> {
    Date::parse(text.trim().trim_matches('"'))
}

/// `0.65` → `65%` (one decimal when needed).
pub fn percent_text(v: f64) -> String {
    let p = (v * 1000.0).round() / 10.0;
    if p.fract() == 0.0 {
        format!("{p:.0}%")
    } else {
        format!("{p:.1}%")
    }
}

/// `65%` → 0.65; a plain number is a fraction (`0.65`).
pub fn parse_percent(text: &str) -> Option<f64> {
    let t = text.trim();
    match t.strip_suffix('%') {
        Some(p) => p.trim().parse::<f64>().ok().map(|v| v / 100.0),
        None => t.parse::<f64>().ok(),
    }
}

/// `State(6)` → 6 (a bare number too).
pub fn parse_state(text: &str) -> Option<u32> {
    let t = text.trim();
    let inner = t
        .strip_prefix("State(")
        .and_then(|r| r.strip_suffix(')'))
        .unwrap_or(t);
    inner.trim().parse().ok()
}

pub fn state_text(id: u32) -> String {
    format!("State({id})")
}

pub fn parse_int(text: &str) -> Option<i64> {
    text.trim().parse().ok()
}

pub fn parse_bool(text: &str) -> Option<bool> {
    match text.trim() {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    }
}

/// The id an item stands for: `game.X` → `X`, a mod name as it is.
pub fn item_id(text: &str) -> &str {
    let t = text.trim();
    t.strip_prefix(GAME_PREFIX).unwrap_or(t)
}

/// How an item is written into `field`: the game's objects get `game.`.
pub fn item_text(field: Field, id: &str, from_game: bool) -> String {
    if from_game && field.game_items_prefixed() && !id.starts_with(GAME_PREFIX) {
        format!("{GAME_PREFIX}{id}")
    } else {
        id.to_owned()
    }
}

/// A plain identifier (`neutrality_points`), as map keys need.
pub fn is_ident(s: &str) -> bool {
    let mut c = s.chars();
    c.next()
        .is_some_and(|f| f.is_ascii_alphabetic() || f == '_')
        && c.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// A number as written in a map (`20`, `0.5`).
pub fn number_text(v: f64) -> String {
    if v.fract() == 0.0 {
        format!("{v:.0}")
    } else {
        let s = format!("{v:.3}");
        s.trim_end_matches('0').trim_end_matches('.').to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_round_trip() {
        assert_eq!(percent_text(0.65), "65%");
        assert_eq!(percent_text(0.655), "65.5%");
        assert_eq!(parse_percent("65%"), Some(0.65));
        assert_eq!(parse_percent("0.4"), Some(0.4));
        assert_eq!(parse_state("State(6)"), Some(6));
        assert_eq!(state_text(6), "State(6)");
        assert_eq!(parse_date("\"1939.1.1\""), Some(Date(1939, 1, 1)));
        assert_eq!(date_text(Date(1939, 1, 1)), "\"1939.1.1\"");
        assert_eq!(item_id("game.tech_support"), "tech_support");
        assert_eq!(item_text(Field::Research, "x", true), "game.x");
        assert_eq!(item_text(Field::Guarantees, "NED", true), "NED");
        assert_eq!(number_text(20.0), "20");
        assert_eq!(number_text(0.25), "0.25");
        assert!(is_ident("neutrality_points") && !is_ident("1x") && !is_ident("a b"));
    }

    #[test]
    fn every_field_has_a_path() {
        for f in Field::ALL {
            assert!(!f.path().is_empty(), "{f:?}");
        }
    }
}
