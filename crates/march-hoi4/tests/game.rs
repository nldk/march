use march_gamepack::{GameData, GameObject, GamePack};
use march_hoi4::Hoi4Pack;

mod common;

fn fixture(name: &str) -> std::path::PathBuf {
    let dir = common::temp_dir(name);
    common::write_tree(
        &dir,
        &[
            ("launcher-settings.json", r#"{ "rawVersion": "1.20.0.0" }"#),
            (
                "common/country_tags/00_countries.txt",
                "GER\t= \"countries/Germany.txt\"\nBEL = \"countries/Belgium.txt\" # comment\n\
                 HOL = \"countries/Holland.txt\"\n",
            ),
            (
                "common/country_tags/zz_dynamic_countries.txt",
                "dynamic_tags = yes\nD01 = \"countries/D01.txt\"\n",
            ),
            (
                "history/states/6-Flanders.txt",
                "state = {\n\tid = 6\n\tname = \"STATE_6\"\n\tmanpower = 2947700\n\tstate_category = metropolis\n\
                 \thistory = {\n\t\towner = BEL\n\t\tadd_core_of = BEL\n\t\t1939.1.1 = { owner = GER }\n\t}\n\
                 \tprovinces = { 516 3576 }\n}\n",
            ),
            (
                "history/states/7-Wallonia.txt",
                "\u{feff}state={ id=7 name=\"STATE_7\" manpower=100 state_category=city history={ owner=BEL } }",
            ),
            (
                "history/states/8-Dup.txt",
                "state={ id=8 name=\"STATE_8\" history={ owner=HOL } }",
            ),
            (
                "history/states/9-Dup.txt",
                "state={ id=9 name=\"STATE_9\" history={ owner=HOL } }",
            ),
            (
                "history/states/10-Broken.txt",
                "state={ id=10 name=\"STATE_10\" history={ owner=GER }",
            ),
            ("history/states/readme.md", "not a state"),
            (
                "localisation/english/state_names_l_english.yml",
                "\u{feff}l_english:\n STATE_6: \"Flanders\"\n BEL_STATE_6: \"Vlaanderen\"\n \
                 STATE_7:0 \"Île-de-Wallonie\"\n STATE_8: \"Same Name\"\n STATE_9: \"Same Name\"\n",
            ),
            (
                "localisation/english/countries_l_english.yml",
                "\u{feff}l_english:\n GER: \"Germany\"\n BEL: \"Belgium\"\n BEL_DEF: \"Belgium\"\n",
            ),
            (
                "localisation/english/replace/override_l_english.yml",
                "\u{feff}l_english:\n BEL: \"Kingdom of Belgium\"\n",
            ),
            (
                "localisation/french/countries_l_french.yml",
                "\u{feff}l_french:\n BEL: \"Belgique\"\n",
            ),
            (
                "common/ideologies/00_ideologies.txt",
                "ideologies = {\n\tred = {\n\t\ttypes = {\n\t\t\tred_one = { }\n\t\t\tred_two = { }\n\t\t}\n\t\tcolor = { 1 0 0 }\n\t}\n\tblue = { types = { blue_one = { } } }\n}\n",
            ),
            (
                "common/country_leader/00_traits.txt",
                "@cost = 5\nleader_traits = {\n\twise = { stability_factor = 0.1 }\n\tsilent_type = { sprite = 1 }\n}\n",
            ),
            (
                "common/decisions/categories/00_decision_categories.txt",
                "political_actions = {\n\ticon = generic_political_actions\n}\n@x = 1\neconomy_decisions = { }\n",
            ),
            (
                "common/decisions/categories/BEL_decision_categories.txt",
                "BEL_politics = { icon = generic }\npolitical_actions = { }\n",
            ),
            (
                "common/technology_tags/00_technology.txt",
                "technology_categories = {\n\tindustry\n\telectronics\n}\ntechnology_folders = {\n\tindustry_folder = { }\n}\n",
            ),
            (
                "common/units/equipment/infantry.txt",
                "equipments = {\n\tinfantry_equipment = { year = 1918 }\n\tinfantry_equipment_1 = { archetype = infantry_equipment }\n}\n",
            ),
            (
                "common/units/equipment/modules/00_modules.txt",
                "equipment_modules = { tank_gun = { } }\n",
            ),
            (
                "common/equipment_groups/mio_equipment_groups.txt",
                "mio_cat_eq_all_small_plane = {\n\tequipment_type = { small_plane_airframe }\n}\n",
            ),
            (
                "common/unit_leader/00_traits.txt",
                "leader_traits = {\n\tbold = { type = land }\n\tsea_dog = { type = navy }\n\
                 \tbrave = { type = { land navy } }\n\tstaff = { type = field_marshal }\n\
                 \tspy = { type = operative }\n\tlucky = { type = all }\n\
                 \tcorps = { type = corps_commander }\n}\n",
            ),
            (
                "common/characters/BEL.txt",
                "characters = {\n\tBEL_a = {\n\t\tcountry_leader = { ideology = red_one traits = { wise } }\n\t}\n\
                 \tBEL_b = { advisor = { slot = political_advisor traits = { silent_type } } }\n\
                 \tBEL_c = { country_leader = { traits = { silent_type } } }\n}\n",
            ),
            (
                "localisation/english/traits_l_english.yml",
                "\u{feff}l_english:\n wise: \"Wise §YOld§! One\"\n sea_dog:0 \"Sea Dog\"\n \
                 bold: \"$brave_key$\"\n brave_key: \"Brave\"\n staff: \"$missing$\"\n",
            ),
            (
                "map/definition.csv",
                "0;0;0;0;land;false;unknown;0\n516;1;2;3;land;true;urban;1\n3576;4;5;6;land;false;forest;1\n\
                 9000;7;8;9;sea;true;ocean;0\n",
            ),
            (
                "map/continent.txt",
                "continents = {\n\teurope\n\tnorth_america\n}\n",
            ),
            (
                "localisation/english/victory_points_l_english.yml",
                "\u{feff}l_english:\n VICTORY_POINTS_516: \"Antwerpen\"\n",
            ),
            (
                "common/unit_leader/00_skills.txt",
                "leader_skills = {\n\tnot_a_trait = { }\n}\n",
            ),
        ],
    );
    dir
}

fn find<'a>(data: &'a GameData, kind: &str, id: &str) -> &'a GameObject {
    data.objects[kind]
        .iter()
        .find(|o| o.id == id)
        .unwrap_or_else(|| panic!("{kind} {id} missing"))
}

#[test]
fn reads_tags_and_states() {
    let pack = Hoi4Pack::bundled().unwrap();
    let data = pack.load_game(Some(&fixture("game-basic"))).unwrap();
    assert_eq!(data.version.as_deref(), Some("1.20.0.0"));

    let tags: Vec<&str> = data.objects["Country"]
        .iter()
        .map(|o| o.id.as_str())
        .collect();
    assert_eq!(tags, vec!["GER", "BEL", "HOL"]);
    assert_eq!(find(&data, "Country", "BEL").name, "Kingdom of Belgium");
    // No localisation: the tag is the name.
    assert_eq!(find(&data, "Country", "HOL").name, "HOL");

    let ids: Vec<&str> = data.objects["State"]
        .iter()
        .map(|o| o.id.as_str())
        .collect();
    assert_eq!(ids, vec!["6", "7", "8", "9", "10"]);
    let flanders = find(&data, "State", "6");
    assert_eq!(flanders.name, "Flanders");
    assert_eq!(flanders.props["owner"], "BEL");
    assert_eq!(flanders.props["category"], "metropolis");
    assert_eq!(flanders.props["manpower"], "2947700");
    assert_eq!(flanders.props["march_name"], "Flanders");
    // Unclosed braces are tolerated.
    assert_eq!(find(&data, "State", "10").props["owner"], "GER");
    // No localisation: the key is the name, nothing predeclared.
    assert_eq!(find(&data, "State", "10").name, "STATE_10");
    assert!(!find(&data, "State", "10").props.contains_key("march_name"));
}

#[test]
fn reads_land_provinces_and_state_geography() {
    let pack = Hoi4Pack::bundled().unwrap();
    let data = pack.load_game(Some(&fixture("game-provinces"))).unwrap();
    assert_eq!(ids(&data, "Province"), vec!["516", "3576"]);
    let antwerp = find(&data, "Province", "516");
    assert_eq!(antwerp.name, "Antwerpen");
    assert_eq!(antwerp.props["coastal"], "yes");
    assert_eq!(antwerp.props["terrain"], "urban");
    assert_eq!(antwerp.props["continent"], "europe");
    assert_eq!(antwerp.props["state"], "6");
    assert_eq!(find(&data, "Province", "3576").name, "3576");
    let flanders = find(&data, "State", "6");
    assert_eq!(flanders.props["coastal"], "yes");
    assert_eq!(flanders.props["continent"], "europe");
    // No provinces listed: not coastal, no continent.
    assert_eq!(find(&data, "State", "7").props["coastal"], "no");
    assert!(!find(&data, "State", "7").props.contains_key("continent"));
}

#[test]
fn dynamic_tags_skipped() {
    let pack = Hoi4Pack::bundled().unwrap();
    let data = pack.load_game(Some(&fixture("game-dyn"))).unwrap();
    assert!(data.objects["Country"].iter().all(|o| o.id != "D01"));
}

#[test]
fn pascal_names_unique_only() {
    let pack = Hoi4Pack::bundled().unwrap();
    let data = pack.load_game(Some(&fixture("game-pascal"))).unwrap();
    assert_eq!(
        find(&data, "State", "7").props["march_name"],
        "IleDeWallonie"
    );
    assert!(!find(&data, "State", "8").props.contains_key("march_name"));
    assert!(!find(&data, "State", "9").props.contains_key("march_name"));
}

fn ids(data: &GameData, kind: &str) -> Vec<String> {
    data.objects[kind].iter().map(|o| o.id.clone()).collect()
}

/// Enum values the character construct uses (`[[enum]] objects`).
#[test]
fn reads_sub_ideologies_and_traits() {
    let data = Hoi4Pack::bundled()
        .unwrap()
        .load_game(Some(&fixture("game-traits")))
        .unwrap();
    assert_eq!(
        ids(&data, "SubIdeology"),
        ["red_one", "red_two", "blue_one"]
    );
    assert_eq!(ids(&data, "LeaderTrait"), ["wise", "silent_type"]);
    assert_eq!(
        ids(&data, "UnitLeaderTrait"),
        ["bold", "sea_dog", "brave", "staff", "spy", "lucky", "corps"]
    );
    // `roles`: the character role constructs a trait is offered for
    // (Studio's trait picker): unit leader traits by `type`, country leader
    // traits by where the game's characters use them.
    let roles = |kind: &str, id: &str| {
        find(&data, kind, id)
            .props
            .get("roles")
            .cloned()
            .unwrap_or_default()
    };
    assert_eq!(
        roles("UnitLeaderTrait", "bold"),
        "corpsCommander fieldMarshal"
    );
    assert_eq!(roles("UnitLeaderTrait", "sea_dog"), "navyLeader");
    assert_eq!(
        roles("UnitLeaderTrait", "brave"),
        "corpsCommander fieldMarshal navyLeader"
    );
    assert_eq!(roles("UnitLeaderTrait", "staff"), "fieldMarshal");
    assert_eq!(roles("UnitLeaderTrait", "spy"), "operative");
    assert_eq!(
        roles("UnitLeaderTrait", "lucky"),
        "corpsCommander fieldMarshal navyLeader"
    );
    assert_eq!(roles("LeaderTrait", "wise"), "countryLeader");
    assert_eq!(roles("LeaderTrait", "silent_type"), "countryLeader advisor");
    // Names from the English localisation, formatting removed.
    assert_eq!(find(&data, "LeaderTrait", "wise").name, "Wise Old One");
    assert_eq!(find(&data, "UnitLeaderTrait", "sea_dog").name, "Sea Dog");
    // `$key$` names another key; unknown references keep the id.
    assert_eq!(find(&data, "UnitLeaderTrait", "bold").name, "Brave");
    assert_eq!(find(&data, "UnitLeaderTrait", "staff").name, "staff");
    assert_eq!(find(&data, "UnitLeaderTrait", "lucky").name, "lucky");
    // Field marshals also take corps commander traits.
    assert_eq!(
        roles("UnitLeaderTrait", "corps"),
        "corpsCommander fieldMarshal"
    );
}

/// Research categories and equipment (spirit and trait bonuses).
#[test]
fn reads_research_categories_and_equipment() {
    let data = Hoi4Pack::bundled()
        .unwrap()
        .load_game(Some(&fixture("game-bonuses")))
        .unwrap();
    assert_eq!(ids(&data, "ResearchCategory"), ["industry", "electronics"]);
    assert_eq!(
        ids(&data, "EquipmentType"),
        [
            "infantry_equipment",
            "infantry_equipment_1",
            "mio_cat_eq_all_small_plane"
        ]
    );
}

/// The game's decision categories (`extendCategory`, `name object`).
#[test]
fn reads_decision_categories() {
    let data = Hoi4Pack::bundled()
        .unwrap()
        .load_game(Some(&fixture("game-categories")))
        .unwrap();
    assert_eq!(
        ids(&data, "GameDecisionCategory"),
        ["political_actions", "economy_decisions", "BEL_politics"]
    );
}

#[test]
fn missing_folders_give_empty_lists() {
    let dir = common::temp_dir("game-empty");
    common::write_tree(
        &dir,
        &[("launcher-settings.json", r#"{ "rawVersion": "1.0" }"#)],
    );
    let data = Hoi4Pack::bundled().unwrap().load_game(Some(&dir)).unwrap();
    assert!(data.objects["Country"].is_empty());
    assert!(data.objects["State"].is_empty());
    for kind in [
        "SubIdeology",
        "LeaderTrait",
        "UnitLeaderTrait",
        "GameDecisionCategory",
        "ResearchCategory",
        "EquipmentType",
    ] {
        assert!(data.objects[kind].is_empty(), "{kind}");
    }
}

#[test]
fn missing_launcher_settings_is_an_error() {
    let dir = common::temp_dir("game-nolauncher");
    assert!(Hoi4Pack::bundled().unwrap().load_game(Some(&dir)).is_err());
}

#[test]
#[ignore = "needs an installed game"]
fn real_install_game_data() {
    let Some(install) = common::real_install() else {
        return;
    };
    let data = Hoi4Pack::bundled()
        .unwrap()
        .load_game(Some(&install))
        .unwrap();
    assert!(data.version.is_some());
    assert_eq!(find(&data, "Country", "BEL").name, "Belgium");
    let s6 = find(&data, "State", "6");
    assert_eq!(s6.props["owner"], "BEL");
    assert_eq!(s6.name, "Flanders");
    assert!(data.objects["State"].len() > 900);
    assert!(data.objects["Country"].len() > 300);
    assert!(ids(&data, "SubIdeology").contains(&"conservatism".to_string()));
    assert!(ids(&data, "LeaderTrait").contains(&"captain_of_industry".to_string()));
    assert!(ids(&data, "UnitLeaderTrait").contains(&"career_officer".to_string()));
    // career_officer is `type = land`, seawolf `type = navy`.
    let roles = |id: &str| find(&data, "UnitLeaderTrait", id).props["roles"].clone();
    assert_eq!(roles("career_officer"), "corpsCommander fieldMarshal");
    assert_eq!(roles("seawolf"), "navyLeader");
    assert!(data.objects["LeaderTrait"].len() > 500);
    let co = find(&data, "UnitLeaderTrait", "career_officer");
    assert_eq!(co.props["roles"], "corpsCommander fieldMarshal");
    assert_eq!(co.name, "Career Officer");
    assert_eq!(
        find(&data, "UnitLeaderTrait", "seawolf").props["roles"],
        "navyLeader"
    );
    assert!(find(&data, "LeaderTrait", "captain_of_industry").props["roles"].contains("advisor"));
    for cat in ["political_actions", "economy_decisions", "foreign_politics"] {
        assert!(ids(&data, "GameDecisionCategory").contains(&cat.to_string()));
    }
    for cat in ["industry", "electronics", "land_doctrine", "armor"] {
        assert!(ids(&data, "ResearchCategory").contains(&cat.to_string()));
    }
    for eq in [
        "infantry_equipment",
        "light_tank_chassis",
        "armored_car_equipment",
        "small_plane_airframe",
        "mio_cat_eq_all_small_plane",
    ] {
        assert!(
            ids(&data, "EquipmentType").contains(&eq.to_string()),
            "{eq}"
        );
    }
    // Provinces: land only; Brussels (vanilla 6-Belgium.txt
    // lists 516) is in Europe, in state 6.
    assert!(data.objects["Province"].len() > 9000);
    let p = find(&data, "Province", "516");
    assert_eq!(p.props["state"], "6");
    assert_eq!(p.props["continent"], "europe");
    assert_eq!(s6.props["coastal"], "yes");
}

#[test]
#[ignore = "needs an installed game"]
fn real_install_script_reads_cleanly() {
    use march_diagnostics::FileId;
    fn walk(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(&p, out);
            } else if p.extension().is_some_and(|x| x == "txt") {
                out.push(p);
            }
        }
    }
    let Some(install) = common::real_install() else {
        return;
    };
    let mut paths = Vec::new();
    for sub in ["common", "events", "history"] {
        walk(&install.join(sub), &mut paths);
    }
    let mut bad = Vec::new();
    for p in &paths {
        let text = String::from_utf8_lossy(&std::fs::read(p).unwrap()).into_owned();
        let (_, diags) = march_pdx::reader::read_script(&text, FileId(0));
        if !diags.is_empty() {
            bad.push(format!(
                "{}: {} {}",
                p.display(),
                diags[0].code,
                diags[0].message
            ));
        }
    }
    eprintln!("{} files, {} with diagnostics", paths.len(), bad.len());
    for b in bad.iter().take(20) {
        eprintln!("{b}");
    }
    assert!(
        bad.len() * 50 < paths.len(),
        "too many files with diagnostics"
    );
}
