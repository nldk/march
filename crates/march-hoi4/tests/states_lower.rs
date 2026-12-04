//! Studio part 5: the state layout lowered to state files, on a small
//! fake install (states_common::fake_install): changed game states are
//! patched, new states are new files with `STATE_<id>`, and a moved
//! province takes its victory points and province buildings along, date
//! blocks included.

mod states_common;

use march_ir::ir::PatchTarget;
use states_common::*;

fn kempen(provinces: &str) -> String {
    format!(
        "state Kempen {{\n    name = \"Kempen\"\n    provinces = [{provinces}]\n    category = rural\n    owner = BEL\n    cores += [BEL]\n}}\n"
    )
}

#[test]
fn moved_province_takes_vp_and_naval_base() {
    let install = fake_install("moved-vp");
    let built = build(&kempen("Province(6560)"), fake_game(), Some(&install));
    clean(&built.diagnostics);
    let new = &flat(&built.files["history/states/8-m_Kempen.txt"]);
    assert!(new.contains("6560 5"), "{new}");
    assert!(new.contains("naval_base = 3"), "{new}");
    let flanders = flat(&patched(FLANDERS, &built, 6));
    assert!(!flanders.contains("6560"), "{flanders}");
    assert!(flanders.contains("516 30"), "{flanders}");
    assert!(flanders.contains("infrastructure = 3"), "{flanders}");
    // Holland is not touched.
    assert!(
        !built
            .patches
            .iter()
            .any(|p| p.target == PatchTarget::State(7))
    );
}

#[test]
fn dated_province_building_moves_at_its_date() {
    let install = fake_install("dated");
    let built = build(
        "setup State(7) { provinces += [Province(6446)] }\n",
        fake_game(),
        Some(&install),
    );
    clean(&built.diagnostics);
    let holland = flat(&patched(HOLLAND, &built, 7));
    let at = holland
        .find("1939.1.1")
        .unwrap_or_else(|| panic!("{holland}\n{:#?}", built.patches));
    assert!(holland[at..].contains("6446"), "{holland}");
    assert!(holland[at..].contains("naval_base = 1"), "{holland}");
    assert!(holland.contains("11506 6446"), "{holland}");
    let flanders = patched(FLANDERS, &built, 6);
    assert!(!flanders.contains("6446"), "{flanders}");
    assert!(!flanders.contains("1939.1.1"), "{flanders}");
}

#[test]
fn new_state_file_and_loc() {
    let install = fake_install("new-file");
    let built = build(
        &kempen("Province(6446), Province(6560)"),
        fake_game(),
        Some(&install),
    );
    clean(&built.diagnostics);
    let new = &flat(&built.files["history/states/8-m_Kempen.txt"]);
    for want in [
        "id = 8",
        "name = \"STATE_8\"",
        "state_category = rural",
        "owner = BEL",
        "add_core_of = BEL",
        "6446 6560",
    ] {
        assert!(new.contains(want), "{want}: {new}");
    }
    // The moved province's dated building, at its date.
    let at = new.find("1939.1.1").expect(new);
    assert!(new[at..].contains("6446"), "{new}");
    let loc = built
        .files
        .iter()
        .find(|(p, _)| p.starts_with("localisation/"))
        .map(|(_, t)| t.as_str())
        .unwrap();
    assert!(loc.contains("STATE_8:0 \"Kempen\""), "{loc}");
    assert!(!loc.contains("8.name"), "{loc}");
}

#[test]
fn new_state_without_name_is_localised_with_its_march_name() {
    let install = fake_install("no-name");
    let src = "state NewKempen {\n    provinces = [Province(6446)]\n    category = rural\n    owner = BEL\n}\n";
    let built = build(src, fake_game(), Some(&install));
    clean(&built.diagnostics);
    assert!(
        codes(&built.diagnostics).contains(&"W1393"),
        "{:#?}",
        built.diagnostics
    );
    let loc = built
        .files
        .iter()
        .find(|(p, _)| p.starts_with("localisation/"))
        .map(|(_, t)| t.as_str())
        .unwrap_or_else(|| panic!("{:?}", built.files.keys()));
    assert!(loc.contains("STATE_8:0 \"NewKempen\""), "{loc}");
}

#[test]
fn province_back_home_writes_nothing() {
    let install = fake_install("back-home");
    let built = build(
        "setup State(6) { provinces += [Province(6446)] }\n",
        fake_game(),
        Some(&install),
    );
    clean(&built.diagnostics);
    assert!(built.patches.is_empty(), "{:#?}", built.patches);
    assert!(
        !built
            .files
            .keys()
            .any(|p| p.starts_with("map/") || p.starts_with("history/")),
        "{:?}",
        built.files.keys()
    );
}

#[test]
fn without_install_checking_is_fine_and_the_build_says_e0909() {
    let built = build(&kempen("Province(6560)"), fake_game(), None);
    clean(&built.diagnostics);
    assert!(!built.files.keys().any(|p| p.starts_with("history/")));
    let pack = march_hoi4::Hoi4Pack::bundled().unwrap();
    let env = march_build::build::CheckEnv::default();
    let (files, diags) = march_build::game_patch::patched_files(&built.patches, &pack, &env);
    assert!(files.is_empty());
    assert!(codes(&diags).contains(&"E0909"), "{diags:#?}");
}

/// The real game: province 6446 leaves state 6 for a new state; the
/// patched `history/states/6-*.txt` differs from the game's only in the
/// `provinces` list and that province's victory points and buildings.
#[test]
#[ignore = "needs the game installed"]
fn real_game_moved_province_round_trip() {
    let install = dirs_install();
    let pack = march_hoi4::Hoi4Pack::bundled().unwrap();
    let game = march_gamepack::GamePack::load_game(&pack, Some(&install)).unwrap();
    let built = build(&kempen("Province(6446)"), game, Some(&install));
    clean(&built.diagnostics);
    let file = std::fs::read_dir(install.join("history/states"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .find(|p| p.file_name().unwrap().to_string_lossy().starts_with("6-"))
        .unwrap();
    let text = String::from_utf8_lossy(&std::fs::read(&file).unwrap()).into_owned();
    let text = text.trim_start_matches('\u{feff}');
    let before = {
        let (nodes, _) =
            march_pdx::reader::read_script_verbatim(text, march_diagnostics::FileId(0));
        march_pdx::write_script(&nodes)
    };
    let after = patched(text, &built, 6);
    // 6446 has no victory points or buildings in the game's state 6, so
    // only the province list differs, token for token.
    let (before, after) = (flat(&before), flat(&after));
    let without_provinces = |t: &str| {
        let at = t.find("provinces = {").unwrap();
        let end = at + t[at..].find('}').unwrap();
        (t[..at].to_owned() + &t[end..], t[at..=end].to_owned())
    };
    let (b_rest, b_list) = without_provinces(&before);
    let (a_rest, a_list) = without_provinces(&after);
    assert_eq!(b_rest, a_rest);
    assert_eq!(b_list.replace(" 6446", ""), a_list);
    assert!(!after.contains("6446"), "{after}");
    let new = built
        .files
        .iter()
        .find(|(p, _)| p.starts_with("history/states/") && p.ends_with("_Kempen.txt"))
        .map(|(_, t)| t)
        .unwrap();
    assert!(new.contains("6446"), "{new}");
}

fn dirs_install() -> std::path::PathBuf {
    std::path::PathBuf::from(std::env::var("HOME").unwrap())
        .join(".local/share/Steam/steamapps/common/Hearts of Iron IV")
}

#[test]
fn dlc_branch_victory_points_move_in_their_branch() {
    let install = fake_install("dlc-branch");
    let built = build(
        "setup State(7) { provinces += [Province(6446)] }\n",
        fake_game(),
        Some(&install),
    );
    clean(&built.diagnostics);
    let holland = flat(&patched(HOLLAND, &built, 7));
    assert!(
        holland.contains(
            "if = { limit = { has_dlc = \"La Resistance\" } victory_points = { 6446 3 } }"
        ),
        "{holland}"
    );
    let flanders = flat(&patched(FLANDERS, &built, 6));
    assert!(!flanders.contains("6446"), "{flanders}");
}

#[test]
fn setup_of_a_new_state_is_e1398() {
    let install = fake_install("new-setup");
    let src = kempen("Province(6560)") + "setup State(8) { provinces += [Province(516)] }\n";
    let built = build(&src, fake_game(), Some(&install));
    assert!(
        codes(&built.diagnostics).contains(&"E1398"),
        "{:#?}",
        built.diagnostics
    );
}
