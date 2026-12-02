//! Starting positions end to end (Studio part 4): `setup BEL { … }` and
//! `setup State(6) { … }` compiled with the HOI4 pack and applied by the
//! build to the game's own history files. The "install" is a small
//! hand-written fixture; `bel_one_change_round_trip` reads the real game
//! (ignored, read-only).

use march_build::build::{BuildMode, BuildReport, CheckEnv, build_checked};
use march_build::project::{LoadOptions, Project};
use march_build::variant::{VariantSpec, resolve_variant};
use march_diagnostics::Severity;
use march_driver::{Driver, GameSource};
use march_gamepack::GamePack;
use march_hoi4::Hoi4Pack;
use std::fs;
use std::path::{Path, PathBuf};

const MOD_TOML: &str = "[mod]\nname = \"Widgets\"\nid = \"widgets\"\nversion = \"1.0.0\"\ngame = \"hoi4\"\ngame_version = \"1.20.*\"\n";

const BEL: &str = "\u{feff}capital = 6
set_stability = 0.7
set_war_support = 0.1
add_ideas = { BEL_neutrality BEL_language_barriers }
if = {
\tlimit = { has_dlc = \"By Blood Alone\" }
\tset_stability = 0.72
}
set_politics = {
\truling_party = democratic
\tlast_election = \"1932.11.27\"
\telection_frequency = 48
\telections_allowed = yes
}
1939.1.1 = {
\tset_stability = 0.55
\tset_politics = {
\t\truling_party = neutrality
\t}
\tadd_ideas = BEL_war_plan
}
";

const STATE6: &str = "state = {
\tid = 6
\tname = \"STATE_6\"
\tmanpower = 1100000
\tstate_category = city
\thistory = {
\t\towner = BEL
\t\tvictory_points = { 516 30 }
\t\tbuildings = {
\t\t\tinfrastructure = 3
\t\t}
\t\tadd_core_of = BEL
\t}
\tprovinces = { 516 6560 }
}
";

fn write(root: &Path, rel: &str, text: &str) {
    let p = root.join(rel);
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, text).unwrap();
}

fn fixture_install(root: &Path) -> PathBuf {
    let install = root.join("game");
    write(&install, "history/countries/BEL - Belgium.txt", BEL);
    write(&install, "history/states/6-Belgium.txt", STATE6);
    write(
        &install,
        "launcher-settings.json",
        "{ \"rawVersion\": \"v1.99.1\" }",
    );
    write(
        &install,
        "common/bookmarks/storm.txt",
        "bookmarks = { bookmark = { name = \"STORM\" date = 1936.1.1.12 } }\n",
    );
    install
}

/// Builds `src` into `<root>/project/target/` with `env`.
fn build(root: &Path, src: &str, env: &CheckEnv) -> BuildReport {
    let dir = root.join("project");
    write(&dir, "mod.toml", MOD_TOML);
    write(&dir, "src/main.march", src);
    let pack = Hoi4Pack::bundled().unwrap();
    let (mut project, _) = Project::load(&dir, &LoadOptions::default()).unwrap();
    project.register_pack_lib(&pack);
    let variant = resolve_variant(&project.manifest, &VariantSpec::Default, false).unwrap();
    let driver = Driver {
        game: GameSource::Install(None),
    };
    build_checked(&project, &variant, &pack, &driver, BuildMode::Write, env).unwrap()
}

fn env(install: &Path) -> CheckEnv {
    CheckEnv {
        game_install: Some(install.to_owned()),
        ..CheckEnv::default()
    }
}

fn errors(r: &BuildReport) -> Vec<String> {
    r.diagnostics
        .iter()
        .filter(|d| d.severity == Severity::Error)
        .map(|d| format!("{} {}", d.code, d.message))
        .collect()
}

fn codes(r: &BuildReport) -> Vec<&'static str> {
    r.diagnostics.iter().map(|d| d.code).collect()
}

fn output(r: &BuildReport, rel: &str) -> String {
    let path = r.mod_dir.join(rel);
    fs::read_to_string(&path).unwrap_or_else(|_| panic!("no {rel}; changed: {:?}", r.changed))
}

#[test]
fn change_carries_past_game_reset() {
    let tmp = tempfile::tempdir().unwrap();
    let install = fixture_install(tmp.path());
    let r = build(
        tmp.path(),
        "setup BEL {\n    stability = 65%\n    politics { ruling = fascism }\n}\n",
        &env(&install),
    );
    assert!(errors(&r).is_empty(), "{:?}", r.diagnostics);
    let out = output(&r, "history/countries/BEL - Belgium.txt");
    assert!(out.starts_with('\u{feff}'), "keeps the BOM");
    assert!(
        out.contains("# Patched by MARCH from the hoi4 game file `history/countries/BEL - Belgium.txt`, game version v1.99.1."),
        "{out}"
    );
    // Replaced at the top and in the DLC branch …
    assert!(out.contains("set_stability = 0.65"), "{out}");
    assert!(!out.contains("set_stability = 0.7\n"), "{out}");
    assert!(!out.contains("0.72"), "{out}");
    assert!(out.contains("ruling_party = fascism"), "{out}");
    // … and the game's 1939 re-sets are gone, so the change holds; the
    // rest of that block stays.
    assert!(!out.contains("0.55"), "{out}");
    assert!(!out.contains("ruling_party = neutrality"), "{out}");
    assert!(out.contains("1939.1.1 = {"), "{out}");
    assert!(out.contains("add_ideas = BEL_war_plan"), "{out}");
    // Untouched content is kept.
    assert!(out.contains("\tBEL_language_barriers\n"), "{out}");
    assert!(out.contains("last_election = \"1932.11.27\""), "{out}");
}

#[test]
fn at_date_and_dlc_sections() {
    let tmp = tempfile::tempdir().unwrap();
    let install = fixture_install(tmp.path());
    let src = "setup BEL {\n    spirits -= [BEL_language_barriers]\n    at 1939.1.1 { stability = 40%; spirits += [BEL_rearm] }\n    withDlc \"By Blood Alone\" { research += [iw_small_airframe] }\n}\n";
    let r = build(tmp.path(), src, &env(&install));
    assert!(errors(&r).is_empty(), "{:?}", r.diagnostics);
    let out = output(&r, "history/countries/BEL - Belgium.txt");
    assert!(out.contains("add_ideas = {\n\tBEL_neutrality\n}"), "{out}");
    // The mod's date block comes after the game's block of that date.
    let game = out
        .find("set_stability = 0.55")
        .expect("the game's 1939 block stays");
    let ours = out
        .find("set_stability = 0.4")
        .expect("the mod's 1939 block");
    assert!(ours > game, "{out}");
    assert!(out.contains("add_ideas = BEL_rearm"), "{out}");
    assert!(out.contains("has_dlc = \"By Blood Alone\""), "{out}");
    assert!(out.contains("iw_small_airframe = 1"), "{out}");
}

#[test]
fn removing_what_the_game_lacks_is_w0904() {
    let tmp = tempfile::tempdir().unwrap();
    let install = fixture_install(tmp.path());
    let r = build(
        tmp.path(),
        "setup BEL { spirits -= [BEL_not_there] }\n",
        &env(&install),
    );
    assert!(errors(&r).is_empty(), "{:?}", r.diagnostics);
    assert!(codes(&r).contains(&"W0904"), "{:?}", r.diagnostics);
}

#[test]
fn setup_without_install_is_an_error() {
    let tmp = tempfile::tempdir().unwrap();
    let r = build(
        tmp.path(),
        "setup BEL { stability = 50% }\n",
        &CheckEnv::default(),
    );
    let errs = errors(&r);
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert!(errs[0].starts_with("E0909"), "{errs:?}");
    assert!(errs[0].contains("needs the game install"), "{errs:?}");
    assert!(!r.written);
}

#[test]
fn setup_of_a_missing_country_is_e0910() {
    let tmp = tempfile::tempdir().unwrap();
    let install = fixture_install(tmp.path());
    let r = build(
        tmp.path(),
        "setup NED { stability = 50% }\n",
        &env(&install),
    );
    let errs = errors(&r);
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert!(errs[0].starts_with("E0910"), "{errs:?}");
}

#[test]
fn state_owner_change_output() {
    let tmp = tempfile::tempdir().unwrap();
    let install = fixture_install(tmp.path());
    let src = "setup State(6) {\n    owner = NED\n    manpower = 1200000\n    buildings { infrastructure = 4 }\n    victoryPoints { Province(516) = 10 }\n}\n";
    let r = build(tmp.path(), src, &env(&install));
    assert!(errors(&r).is_empty(), "{:?}", r.diagnostics);
    let out = output(&r, "history/states/6-Belgium.txt");
    assert!(out.contains("\t\towner = NED\n"), "{out}");
    // The controller follows the owner.
    assert!(out.contains("\t\tcontroller = NED\n"), "{out}");
    assert!(out.contains("\tmanpower = 1200000\n"), "{out}");
    assert!(out.contains("infrastructure = 4"), "{out}");
    // Added after the game's, so it wins.
    assert!(
        out.contains("victory_points = {\n\t\t\t516\n\t\t\t10\n"),
        "{out}"
    );
    assert!(out.contains("add_core_of = BEL"), "{out}");
    assert!(out.contains("provinces = {\n\t\t516\n\t\t6560\n"), "{out}");
    // NED has no core on a BEL core state: a warning, not an error.
    assert!(codes(&r).contains(&"W0905"), "{:?}", r.diagnostics);

    let tmp = tempfile::tempdir().unwrap();
    let install = fixture_install(tmp.path());
    let r = build(
        tmp.path(),
        "setup State(6) { owner = NED; cores += [NED] }\n",
        &env(&install),
    );
    assert!(!codes(&r).contains(&"W0905"), "{:?}", r.diagnostics);
    assert!(output(&r, "history/states/6-Belgium.txt").contains("add_core_of = NED"));
}

#[test]
fn variant_mods_are_patched_on_top_of() {
    let tmp = tempfile::tempdir().unwrap();
    let install = fixture_install(tmp.path());
    let other = tmp.path().join("other_mod");
    write(
        &other,
        "history/countries/BEL - Belgium.txt",
        "capital = 7\nset_stability = 0.3\n",
    );
    let env = CheckEnv {
        game_install: Some(install),
        variant_mods: vec![other],
        ..CheckEnv::default()
    };
    let r = build(tmp.path(), "setup BEL { warSupport = 20% }\n", &env);
    assert!(errors(&r).is_empty(), "{:?}", r.diagnostics);
    let out = output(&r, "history/countries/BEL - Belgium.txt");
    assert!(out.contains("capital = 7"), "{out}");
    assert!(out.contains("set_war_support = 0.2"), "{out}");
}

/// One change to the real game's Belgium: the output differs from the
/// game's file only in that value (and the header).
#[test]
#[ignore = "needs the game installed"]
fn bel_one_change_round_trip() {
    let Some(install) = Hoi4Pack::bundled().unwrap().detect_install() else {
        return;
    };
    let tmp = tempfile::tempdir().unwrap();
    let r = build(
        tmp.path(),
        "setup BEL { warSupport = 33% }\n",
        &env(&install),
    );
    assert!(errors(&r).is_empty(), "{:?}", r.diagnostics);
    let out = output(&r, "history/countries/BEL - Belgium.txt");
    let game = fs::read_to_string(install.join("history/countries/BEL - Belgium.txt")).unwrap();
    let (nodes, _) = march_pdx::reader::read_script_verbatim(
        game.trim_start_matches('\u{feff}'),
        march_diagnostics::FileId(0),
    );
    let original = march_pdx::write_script(&nodes);
    let ours: Vec<&str> = out
        .trim_start_matches('\u{feff}')
        .lines()
        .filter(|l| !l.starts_with("# Patched by MARCH") && !l.starts_with("# Rebuild after"))
        .collect();
    let theirs: Vec<&str> = original.lines().collect();
    let changed: Vec<String> = ours
        .iter()
        .zip(&theirs)
        .filter(|(a, b)| a != b)
        .map(|(a, b)| format!("{b}  =>  {a}"))
        .collect();
    assert_eq!(ours.len(), theirs.len(), "{changed:#?}");
    assert!(!changed.is_empty());
    assert!(
        changed.iter().all(|c| c.contains("set_war_support")),
        "{changed:#?}"
    );
}
