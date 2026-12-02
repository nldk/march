//! HOI4 `StartData` (crates/march-hoi4/src/start.rs) on a small
//! hand-written install: file lookup, bookmarks, DLC list and the readers.

mod common;

use common::{temp_dir, write_tree};
use march_gamepack::GamePack;
use march_gamepack::start::{Date, DlcSet, StartData};
use std::path::{Path, PathBuf};

pub const BEL: &str = r#"capital = 6
set_stability = 0.7
set_war_support = 0.1
set_research_slots = 3
set_convoys = 20
add_ideas = { BEL_neutrality BEL_language_barriers }
set_technology = {
	infantry_weapons = 1
	tech_support = 1
}
if = {
	limit = { has_dlc = "By Blood Alone" }
	set_technology = { iw_small_airframe = 1 }
}
else = {
	set_technology = { early_fighter = 1 }
}
IF = {
	limit = { NOT = { has_dlc = "Man the Guns" } }
	add_ideas = BEL_legacy_navy
}
set_politics = {
	ruling_party = democratic
	last_election = "1932.11.27"
	election_frequency = 48
	elections_allowed = yes
}
set_popularities = {
	democratic = 75
	fascism = 10
	communism = 5
	neutrality = 10
}
recruit_character = BEL_hubert_pierlot
give_guarantee = LUX
set_country_flag = BEL_flag
1939.1.1 = {
	set_stability = 0.55
	remove_ideas = BEL_language_barriers
	set_politics = { ruling_party = neutrality }
}
"#;

pub const STATE6: &str = r#"state = {
	id = 6
	name = "STATE_6"
	manpower = 1100000
	state_category = city
	resources = { steel = 4 }
	history = {
		owner = BEL
		victory_points = { 516 30 }
		buildings = {
			infrastructure = 3
			arms_factory = 2
			6560 = { naval_base = 3 }
		}
		add_core_of = BEL
		1939.1.1 = { add_claim_by = GER }
	}
	provinces = { 516 6560 }
}
"#;

pub fn fixture_install(name: &str) -> PathBuf {
    let dir = temp_dir(name);
    write_tree(
        &dir,
        &[
            ("history/countries/BEL - Belgium.txt", BEL),
            ("history/countries/BELX - Not Belgium.txt", "capital = 1\n"),
            ("history/states/6-Belgium.txt", STATE6),
            ("history/states/60-Somewhere.txt", "state = { id = 60 }\n"),
            (
                "common/bookmarks/storm.txt",
                "bookmarks = { bookmark = { name = \"STORM\" date = 1936.1.1.12 } }\n",
            ),
            (
                "common/bookmarks/blitz.txt",
                "bookmarks = { bookmark = { name = \"BLITZ\" date = 1939.8.14.12 } }\n",
            ),
            (
                "dlc_metadata/dlc_info/00_dlc_info.txt",
                "dlcs = {\n\tdlc001 = { name = \"Man the Guns\" steam_id = \"1\" }\n\tdlc002 = { name = \"By Blood Alone\" }\n}\n",
            ),
        ],
    );
    dir
}

fn start(install: &Path) -> Box<dyn StartData> {
    march_hoi4::Hoi4Pack::bundled()
        .unwrap()
        .start_data(install)
        .expect("HOI4 has start data")
}

fn parse(text: &str) -> Vec<march_pdx::PdxNode> {
    march_pdx::reader::read_script_verbatim(text, march_diagnostics::FileId(0)).0
}

#[test]
fn files_are_found_by_tag_and_id() {
    let dir = fixture_install("start-files");
    let s = start(&dir);
    assert_eq!(
        s.country_file("BEL"),
        Some(PathBuf::from("history/countries/BEL - Belgium.txt"))
    );
    assert_eq!(
        s.state_file(6),
        Some(PathBuf::from("history/states/6-Belgium.txt"))
    );
    assert_eq!(s.country_file("NED"), None);
    assert_eq!(s.state_file(7), None);
}

#[test]
fn bookmarks_and_dlcs() {
    let dir = fixture_install("start-bookmarks");
    let s = start(&dir);
    let b = s.bookmarks();
    assert_eq!(b.len(), 2);
    assert_eq!((b[0].name.as_str(), b[0].date), ("STORM", Date(1936, 1, 1)));
    assert_eq!(
        (b[1].name.as_str(), b[1].date),
        ("BLITZ", Date(1939, 8, 14))
    );
    assert_eq!(s.dlcs(), vec!["Man the Guns", "By Blood Alone"]);
}

#[test]
fn has_dlc_conditions() {
    let dir = fixture_install("start-cond");
    let s = start(&dir);
    let mtg = DlcSet(["Man the Guns".to_owned()].into());
    let cond = s.conditions(Some(&mtg));
    let limit = |t: &str| parse(t);
    assert!(cond.is_dlc_branch(&limit("has_dlc = \"X\"")));
    assert!(cond.is_dlc_branch(&limit("NOT = { has_dlc = \"X\" }")));
    assert!(cond.is_dlc_branch(&limit("OR = { AND = { HAS_DLC = \"X\" } }")));
    assert!(!cond.is_dlc_branch(&limit("has_government = democratic")));
    assert!(cond.takes(&limit("has_dlc = \"Man the Guns\"")));
    assert!(!cond.takes(&limit("NOT = { has_dlc = \"Man the Guns\" }")));
    assert!(cond.takes(&limit(
        "OR = { has_dlc = \"By Blood Alone\" has_dlc = \"Man the Guns\" }"
    )));
    assert!(!cond.takes(&limit("has_dlc = \"By Blood Alone\"")));
}

#[test]
fn country_start_per_dlc_and_bookmark() {
    let dir = fixture_install("start-country");
    let s = start(&dir);
    let nodes = parse(BEL);
    let all = DlcSet::all(&s.dlcs());
    let c = s.read_country(&nodes, Date(1936, 1, 1), &all);
    assert_eq!(c.capital, Some(6));
    assert_eq!(c.stability, Some(0.7));
    assert_eq!(c.research_slots, Some(3));
    assert_eq!(c.politics.ruling.as_deref(), Some("democratic"));
    assert_eq!(c.politics.last_election, Some(Date(1932, 11, 27)));
    assert_eq!(c.politics.elections_allowed, Some(true));
    assert_eq!(c.politics.popularity["democratic"], 0.75);
    assert_eq!(c.spirits, vec!["BEL_neutrality", "BEL_language_barriers"]);
    assert!(c.research.contains(&"iw_small_airframe".to_owned()));
    assert!(!c.research.contains(&"early_fighter".to_owned()));
    assert_eq!(c.recruited, vec!["BEL_hubert_pierlot"]);
    assert_eq!(c.diplomacy.guarantees, vec!["LUX"]);
    assert_eq!(c.flags, vec!["BEL_flag"]);

    let none = s.read_country(&nodes, Date(1936, 1, 1), &DlcSet::none());
    assert!(none.research.contains(&"early_fighter".to_owned()));
    assert!(none.spirits.contains(&"BEL_legacy_navy".to_owned()));

    let later = s.read_country(&nodes, Date(1939, 1, 1), &all);
    assert_eq!(later.stability, Some(0.55));
    assert_eq!(later.politics.ruling.as_deref(), Some("neutrality"));
    assert_eq!(later.spirits, vec!["BEL_neutrality"]);
}

#[test]
fn state_start() {
    let dir = fixture_install("start-state");
    let s = start(&dir);
    let nodes = parse(STATE6);
    let st = s.read_state(&nodes, Date(1936, 1, 1), &DlcSet::none());
    assert_eq!(st.owner.as_deref(), Some("BEL"));
    assert_eq!(st.cores, vec!["BEL"]);
    assert!(st.claims.is_empty());
    assert_eq!(st.category.as_deref(), Some("city"));
    assert_eq!(st.manpower, Some(1_100_000));
    assert_eq!(st.buildings["arms_factory"], 2);
    assert_eq!(st.province_buildings[&6560]["naval_base"], 3);
    assert_eq!(st.victory_points[&516], 30.0);
    assert_eq!(st.resources["steel"], 4.0);
    let later = s.read_state(&nodes, Date(1939, 1, 1), &DlcSet::none());
    assert_eq!(later.claims, vec!["GER"]);
}

#[test]
#[ignore = "needs the game installed"]
fn real_install_start_data() {
    let Some(install) = common::real_install() else {
        return;
    };
    let s = start(&install);
    assert!(s.dlcs().contains(&"By Blood Alone".to_owned()));
    assert!(s.bookmarks().iter().any(|b| b.date == Date(1936, 1, 1)));
    let bel = s.country_file("BEL").unwrap();
    let text = std::fs::read_to_string(install.join(&bel)).unwrap();
    let c = s.read_country(&parse(&text), Date(1936, 1, 1), &DlcSet::all(&s.dlcs()));
    assert_eq!(c.capital, Some(6));
    assert!(c.politics.ruling.is_some());
    let state = s.state_file(6).unwrap();
    let text = std::fs::read_to_string(install.join(&state)).unwrap();
    let st = s.read_state(&parse(&text), Date(1936, 1, 1), &DlcSet::none());
    assert_eq!(st.owner.as_deref(), Some("BEL"));
}
