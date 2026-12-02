//! How the world looks when the game starts (Studio part 4): a country's
//! starting position, a state's 1936 setup and a country's starting army,
//! as plain data read from the game's own history files (or from those
//! files after a mod's setup changes were applied).
//!
//! Game-agnostic: a pack implements [`StartData`] for its game (e.g.
//! `history/countries`, `history/states`, `history/units`), and the Studio
//! shows the game's value next to the mod's. Spec:
//! docs/superpowers/specs/2026-12-02-march-studio-part4-setup-design.md.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use march_pdx::PdxNode;
use march_pdx::patch::CondEval;

/// A game date, `1936.1.1`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct Date(pub u16, pub u8, pub u8);

impl Date {
    /// Parses `1936.1.1` (also `1936.01.01`).
    pub fn parse(s: &str) -> Option<Date> {
        let mut it = s.trim().split('.');
        let d = Date(
            it.next()?.parse().ok()?,
            it.next()?.parse().ok()?,
            it.next()?.parse().ok()?,
        );
        if it.next().is_some() || !(1..=12).contains(&d.1) || !(1..=31).contains(&d.2) {
            return None;
        }
        Some(d)
    }
}

impl std::fmt::Display for Date {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}.{}.{}", self.0, self.1, self.2)
    }
}

/// Which DLC a player owns, for showing what that player's game starts
/// with. The default view everywhere is [`DlcSet::all`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DlcSet(pub BTreeSet<String>);

impl DlcSet {
    pub fn all(dlcs: &[String]) -> DlcSet {
        DlcSet(dlcs.iter().cloned().collect())
    }
    pub fn none() -> DlcSet {
        DlcSet::default()
    }
    pub fn contains(&self, dlc: &str) -> bool {
        self.0.contains(dlc)
    }
}

/// A start date the player can pick.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bookmark {
    pub name: String,
    pub date: Date,
}

/// A country's starting position as one player sees it at one date.
/// `None` / empty: the file doesn't set it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CountryStart {
    pub capital: Option<u32>,
    /// 0.0–1.0.
    pub stability: Option<f64>,
    pub war_support: Option<f64>,
    pub research_slots: Option<u32>,
    pub convoys: Option<u32>,
    pub politics: Politics,
    /// Character ids (game or mod) recruited at start.
    pub recruited: Vec<String>,
    /// The character promoted to country leader at start, if any.
    pub leader: Option<String>,
    /// Idea ids added at start.
    pub spirits: Vec<String>,
    /// Technology ids set at start.
    pub research: Vec<String>,
    pub diplomacy: Diplomacy,
    pub flags: Vec<String>,
    pub variables: BTreeMap<String, f64>,
    /// `None`: no army set (the country has none or keeps the game's).
    pub army: Option<ArmyStart>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Politics {
    pub ruling: Option<String>,
    pub last_election: Option<Date>,
    /// Months.
    pub election_frequency: Option<u32>,
    pub elections_allowed: Option<bool>,
    /// Ideology → 0.0–1.0.
    pub popularity: BTreeMap<String, f64>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Diplomacy {
    /// Tags this country guarantees.
    pub guarantees: Vec<String>,
    /// Tags that are this country's subjects, with their autonomy level id.
    pub puppets: Vec<(String, String)>,
    /// The faction this country leads or belongs to, if any.
    pub faction: Option<Faction>,
    /// Starting opinion of other countries: tag → value.
    pub opinions: BTreeMap<String, i32>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Faction {
    pub name: String,
    pub leader: String,
    pub members: Vec<String>,
}

/// `0.65` → `65%`.
fn percent(x: f64) -> String {
    let p = (x * 1000.0).round() / 10.0;
    format!("{p}%")
}

fn list(items: &[String]) -> Option<String> {
    (!items.is_empty()).then(|| format!("[{}]", items.join(", ")))
}

fn map<V>(m: &BTreeMap<String, V>, f: impl Fn(&V) -> String) -> Option<String> {
    (!m.is_empty()).then(|| {
        let parts: Vec<String> = m.iter().map(|(k, v)| format!("{k} = {}", f(v))).collect();
        format!("{{ {} }}", parts.join("; "))
    })
}

impl CountryStart {
    /// The value of a country `setup` field as MARCH would write it, for
    /// "game: …" hovers and the Studio: `stability` → `70%`,
    /// `politics.ruling` → `democratic`. `None`: the file doesn't set it
    /// (or no such field).
    pub fn value_text(&self, field: &str) -> Option<String> {
        let d = &self.diplomacy;
        match field {
            "capital" => self.capital.map(|c| format!("State({c})")),
            "stability" => self.stability.map(percent),
            "warSupport" => self.war_support.map(percent),
            "researchSlots" => self.research_slots.map(|x| x.to_string()),
            "convoys" => self.convoys.map(|x| x.to_string()),
            "leader" => self.leader.clone(),
            "recruit" => list(&self.recruited),
            "spirits" => list(&self.spirits),
            "research" => list(&self.research),
            "flags" => list(&self.flags),
            "variables" => map(&self.variables, |v| v.to_string()),
            "politics.ruling" => self.politics.ruling.clone(),
            "politics.lastElection" => self.politics.last_election.map(|d| d.to_string()),
            "politics.electionFrequency" => self.politics.election_frequency.map(|x| x.to_string()),
            "politics.electionsAllowed" => self.politics.elections_allowed.map(|b| b.to_string()),
            "politics.popularity" => map(&self.politics.popularity, |v| percent(*v)),
            "diplomacy.guarantee" => list(&d.guarantees),
            "diplomacy.puppet" => {
                let p: Vec<String> = d.puppets.iter().map(|(t, _)| t.clone()).collect();
                list(&p)
            }
            "diplomacy.opinion" => {
                let m: BTreeMap<String, i32> = d.opinions.clone();
                map(&m, |v| v.to_string())
            }
            "diplomacy.faction" => d.faction.as_ref().map(|f| f.name.clone()),
            "diplomacy.faction.members" => d.faction.as_ref().and_then(|f| list(&f.members)),
            _ => None,
        }
    }
}

impl StateStart {
    /// The value of a state `setup` field as MARCH would write it
    /// (`owner` → `BEL`, `buildings` → `{ infrastructure = 3 }`).
    pub fn value_text(&self, field: &str) -> Option<String> {
        match field {
            "owner" => self.owner.clone(),
            "controller" => self.controller.clone().or_else(|| self.owner.clone()),
            "cores" => list(&self.cores),
            "claims" => list(&self.claims),
            "category" => self.category.clone(),
            "manpower" => self.manpower.map(|m| m.to_string()),
            "buildings" => map(&self.buildings, |v| v.to_string()),
            "resources" => map(&self.resources, |v| v.to_string()),
            "victoryPoints" => {
                let m: BTreeMap<String, f64> = self
                    .victory_points
                    .iter()
                    .map(|(p, v)| (format!("Province({p})"), *v))
                    .collect();
                map(&m, |v| v.to_string())
            }
            _ => None,
        }
    }
}

/// A state's setup at one date.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct StateStart {
    pub owner: Option<String>,
    /// `None`: the owner controls it.
    pub controller: Option<String>,
    pub cores: Vec<String>,
    pub claims: Vec<String>,
    pub category: Option<String>,
    pub manpower: Option<u64>,
    /// Building id → level.
    pub buildings: BTreeMap<String, u32>,
    /// Province → building id → level.
    pub province_buildings: BTreeMap<u32, BTreeMap<String, u32>>,
    /// Province → points.
    pub victory_points: BTreeMap<u32, f64>,
    /// Resource id → amount.
    pub resources: BTreeMap<String, f64>,
}

/// A country's starting army (land OOB, air wings, production lines), as
/// the game's OOB files hold it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ArmyStart {
    pub templates: Vec<TemplateStart>,
    pub divisions: Vec<DivisionStart>,
    pub air_wings: Vec<AirWingStart>,
    pub production: Vec<ProductionStart>,
    /// Paradox text kept as it is (e.g. colonial templates, forced
    /// equipment variants): shown read-only.
    pub verbatim: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct TemplateStart {
    pub name: String,
    /// Columns of sub-unit ids (at most 5 × 5).
    pub regiments: Vec<Vec<String>>,
    /// Support company ids (at most 5).
    pub support: Vec<String>,
    pub names_group: Option<String>,
    /// Other entries of `division_template` as Paradox text (`priority = 2`).
    pub verbatim: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct DivisionStart {
    /// `None`: named from the template's name list (`name_order`).
    pub name: Option<String>,
    pub name_order: Option<u32>,
    pub template: String,
    pub province: u32,
    /// 0.0–1.0.
    pub experience: Option<f64>,
    pub equipment: Option<f64>,
    pub manpower: Option<f64>,
    /// Other entries of `division` as Paradox text
    /// (`force_equipment_variants = { … }`).
    pub verbatim: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct AirWingStart {
    pub state: u32,
    /// Equipment id or design name.
    pub equipment: String,
    pub amount: u32,
    pub name: Option<String>,
    /// The country that designed the planes (`creator`), if given.
    pub creator: Option<String>,
    /// The creator's design (`version_name`), if given.
    pub design: Option<String>,
    /// `owner`, when not the country itself.
    pub owner: Option<String>,
    /// The body of `ace = { … }` after the wing, as Paradox text.
    pub ace: Option<String>,
    /// Other entries of the wing's block as Paradox text.
    pub verbatim: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct ProductionStart {
    pub equipment: String,
    pub factories: u32,
    /// The design (`version_name`).
    pub variant: Option<String>,
    /// Share of the first unit already built (`progress`), 0.0–1.0.
    pub progress: Option<f64>,
    pub efficiency: Option<u32>,
    /// `creator`, when not the country itself.
    pub creator: Option<String>,
    /// Military industrial organisation (`industrial_manufacturer = mio:<id>`).
    pub manufacturer: Option<String>,
    pub amount: Option<u32>,
    pub name: Option<String>,
    /// Other entries of `add_equipment_production` as Paradox text.
    pub verbatim: Vec<String>,
}

/// What a game pack can read about the start of a game. A pack implements it
/// over its history files; other games may not have it ([`crate::GamePack::start_data`]
/// returns `None`).
pub trait StartData: Send + Sync {
    /// Every DLC the pack knows, for [`DlcSet::all`] and the Studio's
    /// "Preview as a player with…" switch.
    fn dlcs(&self) -> Vec<String>;
    /// The game's start dates, earliest first.
    fn bookmarks(&self) -> Vec<Bookmark>;
    /// The file holding country `tag`'s start (relative to the game folder),
    /// e.g. `history/countries/BEL - Belgium.txt`.
    fn country_file(&self, tag: &str) -> Option<PathBuf>;
    /// The file holding state `id`'s setup, e.g. `history/states/6-Flanders.txt`.
    fn state_file(&self, id: u32) -> Option<PathBuf>;
    /// A country's start at `at` for a player with `dlc`, from the parsed
    /// file (the game's, or after a setup was applied).
    fn read_country(&self, nodes: &[PdxNode], at: Date, dlc: &DlcSet) -> CountryStart;
    /// A state's setup at `at` for a player with `dlc`.
    fn read_state(&self, nodes: &[PdxNode], at: Date, dlc: &DlcSet) -> StateStart;
    /// [`StartData::read_country`] of country `tag`, with what lives in
    /// other files filled in too (its starting army). Default: the same as
    /// `read_country`.
    fn read_country_start(
        &self,
        tag: &str,
        nodes: &[PdxNode],
        at: Date,
        dlc: &DlcSet,
    ) -> CountryStart {
        let _ = tag;
        self.read_country(nodes, at, dlc)
    }
    /// The game's conditions for [`march_pdx::patch::apply`] / `view`: which
    /// `if` limits are DLC branches and, with `dlc`, whether that player
    /// takes one. Default: no condition is a DLC branch.
    fn conditions<'a>(&'a self, dlc: Option<&'a DlcSet>) -> Box<dyn CondEval + 'a> {
        let _ = dlc;
        Box::new(NoDlc)
    }
}

/// No DLC branches (the default [`StartData::conditions`]).
pub struct NoDlc;

impl CondEval for NoDlc {
    fn is_dlc_branch(&self, _limit: &[PdxNode]) -> bool {
        false
    }
    fn takes(&self, _limit: &[PdxNode]) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_parse_and_order() {
        assert_eq!(Date::parse("1936.1.1"), Some(Date(1936, 1, 1)));
        assert_eq!(Date::parse("1939.01.01"), Some(Date(1939, 1, 1)));
        assert_eq!(Date::parse("1939.13.1"), None);
        assert_eq!(Date::parse("1939.1"), None);
        assert!(Date(1936, 1, 1) < Date(1939, 1, 1));
        assert_eq!(Date(1936, 1, 1).to_string(), "1936.1.1");
    }

    #[test]
    fn dlc_sets() {
        let all = DlcSet::all(&["Expansion A".into(), "Expansion B".into()]);
        assert!(all.contains("Expansion B"));
        assert!(!DlcSet::none().contains("Expansion B"));
    }
}
