//! `technology` and `extend technology` (language gaps 2, track B,
//! packs/hoi4/lib/technology.march): MARCH source → the mod's
//! common/technologies file and changes to the game's technology files,
//! checked against a small install laid out like the 1.20 game
//! (common/technologies/infantry.txt with its `@1936 = 2` rows, the
//! research screen's `<tech>_tree` grid boxes in
//! interface/countrytechtreeview.gui).

mod common;

use common::{compile_with, temp_dir, write_tree};
use march_build::build::CheckEnv;
use march_build::game_patch::patched_files;
use march_gamepack::GamePack;
use std::collections::BTreeMap;
use std::path::PathBuf;

const INFANTRY: &str = "technologies = {

\t@1918 = 0
\t@1936 = 2
\t@1938 = 4

\tinfantry_weapons = {
\t\tenable_equipments = { infantry_equipment_0 }
\t\tpath = {
\t\t\tleads_to_tech = infantry_weapons1
\t\t\tresearch_cost_coeff = 1
\t\t}
\t\tresearch_cost = 1.5
\t\tstart_year = 1918
\t\tfolder = {
\t\t\tname = infantry_folder
\t\t\tposition = { x = 0 y = -1 }
\t\t}
\t\tcategories = { infantry_weapons }
\t\tai_will_do = { factor = 1 }
\t}

\tinfantry_weapons1 = {
\t\tenable_equipments = { infantry_equipment_1 }
\t\tpath = {
\t\t\tleads_to_tech = infantry_weapons2
\t\t\tresearch_cost_coeff = 1
\t\t}
\t\tresearch_cost = 1.5
\t\tstart_year = 1936
\t\tfolder = {
\t\t\tname = infantry_folder
\t\t\tposition = { x = 0 y = @1936 }
\t\t}
\t\tcategories = { infantry_weapons }
\t\tai_will_do = { factor = 1 }
\t}

\tinfantry_weapons2 = {
\t\tcategory_light_infantry = {
\t\t\tsoft_attack = 0.05
\t\t}
\t\tcategory_cavalry = {
\t\t\tsoft_attack = 0.05
\t\t}
\t\tresearch_cost = 1.5
\t\tstart_year = 1938
\t\tfolder = {
\t\t\tname = infantry_folder
\t\t\tposition = { x = 0 y = @1938 }
\t\t}
\t\tcategories = { infantry_weapons }
\t\tai_will_do = { factor = 1 }
\t}

\t# In the folder, but no shown technology leads to it.
\tlost_weapons = {
\t\tresearch_cost = 1
\t\tstart_year = 1936
\t\tfolder = {
\t\t\tname = infantry_folder
\t\t\tposition = { x = 6 y = @1936 }
\t\t}
\t}
}
";

const INDUSTRY: &str = "technologies = {
\tbasic_machine_tools = {
\t\tproduction_factory_max_efficiency_factor = 0.1
\t\tequipment_conversion_speed = 0.2
\t\tresearch_cost = 1.5
\t\tstart_year = 1936
\t\tfolder = {
\t\t\tname = industry_folder
\t\t\tposition = { x = 0 y = 0 }
\t\t}
\t\tcategories = { industry }
\t}
}
";

/// A small game install: two technology files, the research screen and the
/// tags the technologies use.
fn install() -> (PathBuf, march_gamepack::GameData) {
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = temp_dir(&format!("technology-game-{n}"));
    write_tree(
        &dir,
        &[
            ("launcher-settings.json", "{ \"rawVersion\": \"v1.20.0\" }"),
            ("common/technologies/infantry.txt", INFANTRY),
            ("common/technologies/industry.txt", INDUSTRY),
            (
                "common/technology_tags/00_technology.txt",
                "technology_categories = {\n\tinfantry_weapons\n\tindustry\n}\n\
                 technology_folders = {\n\tinfantry_folder = { ledger = army }\n\
                 \tindustry_folder = { ledger = civilian }\n}\n",
            ),
            (
                "interface/countrytechtreeview.gui",
                "guiTypes = {\n\tcontainerWindowType = {\n\t\tname = \"infantry_folder\"\n\
                 \t\tgridboxType = { name = \"infantry_weapons_tree\" }\n\t}\n\
                 \tcontainerWindowType = {\n\t\tname = \"industry_folder\"\n\
                 \t\tgridboxType = { name = \"basic_machine_tools_tree\" }\n\t}\n}\n",
            ),
            (
                "common/unit_tags/00_categories.txt",
                "sub_unit_categories = {\n\tcategory_light_infantry\n\tcategory_cavalry\n}\n",
            ),
            (
                "common/units/infantry.txt",
                "sub_units = {\n\tinfantry = {\n\t\tgroup = infantry\n\t}\n}\n",
            ),
            (
                "common/units/equipment/infantry.txt",
                "equipments = {\n\tinfantry_equipment_0 = { }\n\tinfantry_equipment_1 = { }\n\
                 \tinfantry_equipment_2 = { }\n}\n",
            ),
        ],
    );
    let game = march_hoi4::Hoi4Pack::bundled()
        .unwrap()
        .load_game(Some(&dir))
        .unwrap();
    (dir, game)
}

/// The changed game files of `out` (relative path → text).
fn patched(out: &common::Compiled, game_dir: &std::path::Path) -> BTreeMap<String, String> {
    let pack = march_hoi4::Hoi4Pack::bundled().unwrap();
    let env = CheckEnv {
        game_install: Some(game_dir.to_owned()),
        ..CheckEnv::default()
    };
    let (files, diags) = patched_files(&out.patches, &pack, &env);
    assert!(diags.is_empty(), "{diags:#?}");
    files
        .into_iter()
        .map(|(p, b)| (p, String::from_utf8(b).unwrap()))
        .collect()
}

/// The block of technology `tech` in a technologies file's text.
fn tech_block<'a>(text: &'a str, tech: &str) -> &'a str {
    let start = text
        .find(&format!("\t{tech} = {{"))
        .unwrap_or_else(|| panic!("no {tech} in\n{text}"));
    let end = text[start..]
        .find("\n\t}")
        .map_or(text.len(), |e| start + e + 3);
    &text[start..end]
}

const RIFLE: &str = "technology BelgianRifle {
    name = \"Belgian Rifle\"
    desc = \"The FN Model 1938.\"
    folder = infantry_folder
    x = 2
    y = 1938
    cost = 1.5
    year = 1938
    after = [infantry_weapons1]
    categories = [infantry_weapons]
    enables = [infantry_equipment_2]
}
";

#[test]
fn new_tech_writes_its_file_and_a_path_on_the_game_tech() {
    let (dir, game) = install();
    let out = compile_with(RIFLE, game, Vec::new());
    out.assert_clean();
    assert!(out.diagnostics.is_empty(), "{:#?}", out.diagnostics);
    assert_eq!(
        out.file("common/technologies/m_technologies.txt"),
        "technologies = {\n\
         \tm__BelgianRifle = {\n\
         \t\tenable_equipments = {\n\t\t\tinfantry_equipment_2\n\t\t}\n\
         \t\tresearch_cost = 1.5\n\
         \t\tstart_year = 1938\n\
         \t\tfolder = {\n\
         \t\t\tname = infantry_folder\n\
         \t\t\tposition = {\n\t\t\t\tx = 2\n\t\t\t\ty = 4\n\t\t\t}\n\
         \t\t}\n\
         \t\tcategories = {\n\t\t\tinfantry_weapons\n\t\t}\n\
         \t\tai_will_do = {\n\t\t\tfactor = 1\n\t\t}\n\
         \t}\n\
         }\n"
    );
    let loc = out.file("localisation/english/m_l_english.yml");
    assert!(
        loc.contains(" m__BelgianRifle:0 \"Belgian Rifle\"\n"),
        "{loc}"
    );
    assert!(
        loc.contains(" m__BelgianRifle_desc:0 \"The FN Model 1938.\"\n"),
        "{loc}"
    );
    let files = patched(&out, &dir);
    assert_eq!(
        files.keys().collect::<Vec<_>>(),
        ["common/technologies/infantry.txt"]
    );
    let iw1 = tech_block(
        &files["common/technologies/infantry.txt"],
        "infantry_weapons1",
    );
    assert!(
        iw1.contains(
            "\t\tpath = {\n\t\t\tleads_to_tech = m__BelgianRifle\n\t\t\tresearch_cost_coeff = 1\n\t\t}"
        ),
        "{iw1}"
    );
    // The game's own path is kept.
    assert!(iw1.contains("leads_to_tech = infantry_weapons2"), "{iw1}");
}

/// Review Focus 1: two `extend`s of technologies of one game file and a
/// new technology after one of them: one patched `infantry.txt` with all
/// three changes.
#[test]
fn new_tech_after_and_extend_share_one_file() {
    let (dir, game) = install();
    let src = format!(
        "{RIFLE}\nextend technology infantry_weapons1 {{ cost = 0.8 }}\n\
         extend technology infantry_weapons2 {{ year = 1937 }}\n"
    );
    let out = compile_with(&src, game, Vec::new());
    out.assert_clean();
    let files = patched(&out, &dir);
    assert_eq!(files.len(), 1, "{:?}", files.keys());
    let text = &files["common/technologies/infantry.txt"];
    let iw1 = tech_block(text, "infantry_weapons1");
    assert!(iw1.contains("research_cost = 0.8"), "{iw1}");
    assert!(iw1.contains("leads_to_tech = m__BelgianRifle"), "{iw1}");
    let iw2 = tech_block(text, "infantry_weapons2");
    assert!(iw2.contains("start_year = 1937"), "{iw2}");
    assert!(iw2.contains("research_cost = 1.5"), "{iw2}");
    // The rows stay the game's constants.
    assert!(text.contains("@1938 = 4"), "{text}");
    assert!(text.contains("y = @1938"), "{text}");
}

/// Review Focus 3: a new technology reached only through another new one
/// that hangs off a shown game technology is shown too; its path is in
/// the first new technology's block of the mod's file.
#[test]
fn chain_of_new_techs_through_a_game_tech_is_visible() {
    let (_dir, game) = install();
    let src = format!(
        "{RIFLE}\ntechnology BelgianRifle2 {{\n name = \"Belgian Rifle II\"\n \
         folder = infantry_folder\n x = 2\n y = 1938\n after = [BelgianRifle]\n}}\n"
    );
    let src = src.replace("y = 1938\n after", "y = 6\n after");
    let out = compile_with(&src, game, Vec::new());
    out.assert_clean();
    assert!(out.diagnostics.is_empty(), "{:#?}", out.diagnostics);
    let text = out.file("common/technologies/m_technologies.txt");
    let first = tech_block(text, "m__BelgianRifle");
    assert!(
        first.contains(
            "\t\tpath = {\n\t\t\tleads_to_tech = m__BelgianRifle2\n\t\t\tresearch_cost_coeff = 1\n\t\t}"
        ),
        "{text}"
    );
    assert!(text.contains("\tm__BelgianRifle2 = {"), "{text}");
    // Only the game technology the chain starts from is patched.
    assert_eq!(out.patches.len(), 1, "{:?}", out.patches);
}

#[test]
fn unanchored_chain_is_an_error() {
    let (_dir, game) = install();
    let src = "technology A {\n name = \"A\"\n folder = infantry_folder\n x = 4\n y = 1936\n \
               after = [lost_weapons]\n}\n\
               technology B {\n name = \"B\"\n folder = infantry_folder\n x = 4\n y = 1938\n \
               after = [A]\n}\n\
               technology C {\n name = \"C\"\n folder = infantry_folder\n x = 5\n y = 1938\n}\n\
               technology D {\n name = \"D\"\n folder = industry_folder\n x = 3\n y = 0\n \
               after = [infantry_weapons1]\n}\n";
    let out = compile_with(src, game, Vec::new());
    let e1351: Vec<_> = out
        .diagnostics
        .iter()
        .filter(|d| d.code == "E1351")
        .collect();
    assert_eq!(e1351.len(), 4, "{:#?}", out.diagnostics);
    assert!(
        e1351[0]
            .help
            .as_deref()
            .unwrap_or("")
            .contains("infantry_weapons"),
        "{:#?}",
        e1351[0]
    );
}

#[test]
fn hidden_tech_needs_no_anchor() {
    let (_dir, game) = install();
    let src = "technology SecretPlans {\n name = \"Secret Plans\"\n hidden = true\n \
               modifiers { researchSpeed = 3% }\n}\n";
    let out = compile_with(src, game, Vec::new());
    out.assert_clean();
    assert!(out.diagnostics.is_empty(), "{:#?}", out.diagnostics);
    let text = out.file("common/technologies/m_technologies.txt");
    assert!(!text.contains("folder"), "{text}");
    assert!(text.contains("research_speed_factor = 0.03"), "{text}");
    assert!(out.patches.is_empty());
}

/// `allowed`/`allowBranch` are checked in the researching country
/// (`clause … : trigger in Country`): country triggers work without a
/// `for`, and are written as `allow`/`allow_branch`.
#[test]
fn allowed_is_checked_in_the_country() {
    let (_dir, game) = install();
    let src = RIFLE.replace(
        "    enables = [infantry_equipment_2]\n",
        "    enables = [infantry_equipment_2]\n    allowed (originalTag(BEL))\n    \
         allowBranch (stability > 20%)\n",
    );
    let out = compile_with(&src, game, Vec::new());
    out.assert_clean();
    let text = out.file("common/technologies/m_technologies.txt");
    assert!(
        text.contains("\t\tallow = {\n\t\t\toriginal_tag = BEL\n\t\t}"),
        "{text}"
    );
    assert!(
        text.contains("\t\tallow_branch = {\n\t\t\thas_stability > 0.2"),
        "{text}"
    );
}

#[test]
fn stats_blocks_lower_to_unit_keys() {
    let (_dir, game) = install();
    let src = RIFLE.replace(
        "    enables",
        "    stats for category_light_infantry { softAttack = 5% }\n    \
         stats for infantry { maxOrganisation = 5; defense = 10% }\n    enables",
    );
    let out = compile_with(&src, game, Vec::new());
    out.assert_clean();
    let text = out.file("common/technologies/m_technologies.txt");
    assert!(
        text.contains("\t\tcategory_light_infantry = {\n\t\t\tsoft_attack = 0.05\n\t\t}\n"),
        "{text}"
    );
    assert!(
        text.contains("\t\tinfantry = {\n\t\t\tmax_organisation = 5\n\t\t\tdefense = 0.1\n\t\t}\n"),
        "{text}"
    );
}

/// `extend` merges key by key: a stat of one category changes, the other
/// categories and the technology's other keys stay; a modifier is set and
/// another removed.
#[test]
fn extend_sets_one_modifier_and_keeps_the_rest() {
    let (dir, game) = install();
    let src = "extend technology infantry_weapons2 {\n \
               stats for category_light_infantry { softAttack = 10% }\n}\n\
               extend technology basic_machine_tools {\n \
               modifiers { researchSpeed = 2% }\n \
               modifiers -= [productionFactoryMaxEfficiency]\n \
               categories += [infantry_weapons]\n}\n";
    let out = compile_with(src, game, Vec::new());
    out.assert_clean();
    assert!(out.diagnostics.is_empty(), "{:#?}", out.diagnostics);
    let files = patched(&out, &dir);
    let iw2 = tech_block(
        &files["common/technologies/infantry.txt"],
        "infantry_weapons2",
    );
    assert!(
        iw2.contains("\t\tcategory_light_infantry = {\n\t\t\tsoft_attack = 0.1\n\t\t}"),
        "{iw2}"
    );
    assert!(
        iw2.contains("\t\tcategory_cavalry = {\n\t\t\tsoft_attack = 0.05\n\t\t}"),
        "{iw2}"
    );
    assert!(iw2.contains("research_cost = 1.5"), "{iw2}");
    let tools = tech_block(
        &files["common/technologies/industry.txt"],
        "basic_machine_tools",
    );
    assert!(tools.contains("research_speed_factor = 0.02"), "{tools}");
    assert!(
        !tools.contains("production_factory_max_efficiency_factor"),
        "{tools}"
    );
    assert!(
        tools.contains("equipment_conversion_speed = 0.2"),
        "{tools}"
    );
    assert!(
        tools.contains("categories = {\n\t\t\tindustry\n\t\t\tinfantry_weapons\n\t\t}"),
        "{tools}"
    );
}

#[test]
fn year_not_in_folder_is_e1354() {
    let (_dir, game) = install();
    let src = "technology A {\n name = \"A\"\n folder = infantry_folder\n x = 3\n y = 1937\n \
               after = [infantry_weapons1]\n}\n\
               technology B {\n name = \"B\"\n folder = industry_folder\n x = 3\n y = 1938\n}\n";
    let out = compile_with(src, game, Vec::new());
    let e1354: Vec<_> = out
        .diagnostics
        .iter()
        .filter(|d| d.code == "E1354")
        .collect();
    assert_eq!(e1354.len(), 2, "{:#?}", out.diagnostics);
    assert!(e1354[0].message.contains("1937"), "{}", e1354[0].message);
    assert!(
        e1354[0].help.as_deref().unwrap_or("").contains("1938"),
        "{:#?}",
        e1354[0]
    );
}

/// Without the game's data the technology still builds: game names are
/// unchecked (W0301), a year is row 0 with W1351.
#[test]
fn without_game_data_a_year_is_w1351() {
    let out = common::compile(RIFLE);
    out.assert_clean();
    assert!(out.codes().contains(&"W1351"), "{:#?}", out.diagnostics);
    let text = out.file("common/technologies/m_technologies.txt");
    assert!(text.contains("y = 0"), "{text}");
    assert_eq!(out.patches.len(), 1);
}

#[test]
fn same_cell_is_w1350() {
    let (_dir, game) = install();
    // On another new technology's cell, and on infantry_weapons1's
    // (`x = 0 y = @1936`).
    let src = format!(
        "{RIFLE}\ntechnology Other {{\n name = \"Other\"\n folder = infantry_folder\n \
         x = 2\n y = 4\n after = [infantry_weapons1]\n}}\n\
         technology Third {{\n name = \"Third\"\n folder = infantry_folder\n x = 0\n y = 1936\n \
         after = [infantry_weapons1]\n}}\n"
    );
    let out = compile_with(&src, game, Vec::new());
    out.assert_clean();
    let w: Vec<_> = out
        .diagnostics
        .iter()
        .filter(|d| d.code == "W1350")
        .collect();
    assert_eq!(w.len(), 2, "{:#?}", out.diagnostics);
    assert!(w[0].message.contains("BelgianRifle"), "{}", w[0].message);
    assert!(
        w[1].message.contains("infantry_weapons1"),
        "{}",
        w[1].message
    );
}

#[test]
fn after_cycle_is_e1352() {
    let (_dir, game) = install();
    let src = "technology A {\n name = \"A\"\n folder = infantry_folder\n x = 3\n y = 1936\n \
               after = [infantry_weapons1, B]\n}\n\
               technology B {\n name = \"B\"\n folder = infantry_folder\n x = 3\n y = 1938\n \
               after = [A]\n}\n";
    let out = compile_with(src, game, Vec::new());
    assert!(out.codes().contains(&"E1352"), "{:#?}", out.diagnostics);
}

/// An unknown sub-unit or category of `stats for` is E1353 (checked with
/// the game's data); an unknown stat is the checker's unknown field.
#[test]
fn unknown_stat_is_e1353() {
    let (_dir, game) = install();
    let src = RIFLE.replace(
        "    enables",
        "    stats for category_nonsense { softAttack = 5% }\n    enables",
    );
    let out = compile_with(&src, game.clone(), Vec::new());
    assert!(out.codes().contains(&"E1353"), "{:#?}", out.diagnostics);
    let d = out.diagnostics.iter().find(|d| d.code == "E1353").unwrap();
    assert!(d.message.contains("category_nonsense"), "{}", d.message);

    let src = RIFLE.replace(
        "    enables",
        "    stats for infantry { softAtack = 5% }\n    enables",
    );
    let out = compile_with(&src, game, Vec::new());
    let d = out
        .diagnostics
        .iter()
        .find(|d| d.message.contains("softAtack"))
        .unwrap_or_else(|| panic!("{:#?}", out.diagnostics));
    assert_eq!(d.severity, march_diagnostics::Severity::Error);
}

/// `extend` takes the game's technologies only (the mod's own are changed
/// in their declaration); a change `extend` cannot make is E1355.
#[test]
fn extend_of_the_mods_own_technology_is_an_error() {
    let (_dir, game) = install();
    let src = format!("{RIFLE}\nextend technology BelgianRifle {{ cost = 2 }}\n");
    let out = compile_with(&src, game.clone(), Vec::new());
    let d = out
        .diagnostics
        .iter()
        .find(|d| d.code == "E0201")
        .unwrap_or_else(|| panic!("{:#?}", out.diagnostics));
    assert!(d.message.contains("BelgianRifle"), "{}", d.message);

    let src = "extend technology infantry_weapons2 { after -= [infantry_weapons1] }\n";
    let out = compile_with(src, game, Vec::new());
    assert!(out.codes().contains(&"E1355"), "{:#?}", out.diagnostics);
}

/// The real game's `infantry.txt` changed by one `extend`: it differs from
/// the game's (written by the same writer) only in that value.
#[test]
#[ignore = "needs the game installed"]
fn real_game_tech_round_trip() {
    let Some(install) = common::real_install() else {
        eprintln!("skipped: no game install found");
        return;
    };
    let pack = march_hoi4::Hoi4Pack::bundled().unwrap();
    let game = pack.load_game(Some(&install)).unwrap();
    let src = "extend technology infantry_weapons2 {\n \
               stats for category_light_infantry { softAttack = 10% }\n}\n";
    let out = compile_with(src, game, Vec::new());
    out.assert_clean();
    let files = patched(&out, &install);
    assert_eq!(
        files.keys().collect::<Vec<_>>(),
        ["common/technologies/infantry.txt"]
    );
    let ours: Vec<&str> = files["common/technologies/infantry.txt"]
        .trim_start_matches('\u{feff}')
        .lines()
        .filter(|l| !l.starts_with("# Patched by MARCH") && !l.starts_with("# Rebuild after"))
        .collect();
    let text = std::fs::read_to_string(install.join("common/technologies/infantry.txt")).unwrap();
    let (nodes, _) = march_pdx::reader::read_script_verbatim(
        text.trim_start_matches('\u{feff}'),
        march_diagnostics::FileId(0),
    );
    let original = march_pdx::write_script(&nodes);
    let theirs: Vec<&str> = original.lines().collect();
    let changed: Vec<String> = ours
        .iter()
        .zip(&theirs)
        .filter(|(a, b)| a != b)
        .map(|(a, b)| format!("{b}  =>  {a}"))
        .collect();
    assert_eq!(ours.len(), theirs.len(), "{changed:#?}");
    assert_eq!(changed.len(), 1, "{changed:#?}");
    assert!(
        changed[0].contains("soft_attack = 0.05") && changed[0].contains("soft_attack = 0.1"),
        "{changed:#?}"
    );
}

/// The real game's research screen: the folders, rows and shown
/// technologies the checks rely on.
#[test]
#[ignore = "needs the game installed"]
fn real_game_research_screen_data() {
    let Some(install) = common::real_install() else {
        eprintln!("skipped: no game install found");
        return;
    };
    let pack = march_hoi4::Hoi4Pack::bundled().unwrap();
    let game = pack.load_game(Some(&install)).unwrap();
    let get = |kind: &str, id: &str| {
        game.objects[kind]
            .iter()
            .find(|o| o.id == id)
            .unwrap_or_else(|| panic!("no {kind} {id}"))
            .clone()
    };
    assert!(
        get("TechFolder", "infantry_folder").props["rows"].contains("1938:4"),
        "{:?}",
        get("TechFolder", "infantry_folder")
    );
    assert!(
        get("VisibleTechnology", "infantry_weapons2").props["folders"].contains("infantry_folder")
    );
    assert_eq!(
        get("Technology", "infantry_weapons2").props["cells"],
        "infantry_folder:0:4"
    );
    let _ = get("UnitCategory", "category_light_infantry");
    let _ = get("EquipmentModule", "tank_heavy_machine_gun");

    // A new rifle after infantry_weapons1, two columns right of it.
    let src = RIFLE.replace(
        "    enables",
        "    stats for category_light_infantry { softAttack = 5% }\n    enables",
    );
    let out = compile_with(&src, game, Vec::new());
    out.assert_clean();
    assert!(out.diagnostics.is_empty(), "{:#?}", out.diagnostics);
    let text = out.file("common/technologies/m_technologies.txt");
    assert!(text.contains("y = 4"), "{text}");
    let files = patched(&out, &install);
    let iw1 = tech_block(
        &files["common/technologies/infantry.txt"],
        "infantry_weapons1",
    );
    assert!(iw1.contains("leads_to_tech = m__BelgianRifle"), "{iw1}");
}
