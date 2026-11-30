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
