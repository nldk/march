//! The whole pipeline through the `march` binary: `march new` → `build` →
//! `install`, the example corpus with the HOI4 pack, lints, rebuilds.
//!
//! `MARCH_GAME_DIR` points at a folder that is not a game install (degraded
//! mode), so these tests never depend on the real game; the one test that
//! uses a real install is `#[ignore]`d.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::SystemTime;

fn march_with(cwd: &Path, args: &[&str], game_dir: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_march"))
        .current_dir(cwd)
        .args(args)
        .env("NO_COLOR", "1")
        .env("MARCH_CACHE_DIR", cwd.join(".cache"))
        .env("MARCH_GAME_DIR", game_dir)
        .output()
        .expect("run march")
}

fn march(cwd: &Path, args: &[&str]) -> Output {
    march_with(cwd, args, &cwd.join(".no-game"))
}

fn stderr(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

fn examples(dir: &str) -> Vec<PathBuf> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples")
        .join(dir);
    let mut files: Vec<PathBuf> = fs::read_dir(root)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "march"))
        .collect();
    files.sort();
    files
}

const MOD_TOML: &str = "[mod]\nname = \"Corpus\"\nid = \"corpus\"\nversion = \"1.0.0\"\ngame = \"hoi4\"\ngame_version = \"1.20.*\"\n\n[mods]\nkaiserreich = { workshop = 1521695605 }\n\n[variants]\nkr = { with = [\"kaiserreich\"] }\n";

/// A project in `dir` with `files` copied into `src/`.
fn corpus_project(dir: &Path, files: &[PathBuf]) {
    fs::create_dir_all(dir.join("src")).unwrap();
    fs::write(dir.join("mod.toml"), MOD_TOML).unwrap();
    for f in files {
        fs::copy(f, dir.join("src").join(f.file_name().unwrap())).unwrap();
    }
}

fn read(path: &Path) -> String {
    fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// Every file below `dir` with its modification time.
fn mtimes(dir: &Path) -> BTreeMap<PathBuf, SystemTime> {
    fn walk(dir: &Path, out: &mut BTreeMap<PathBuf, SystemTime>) {
        for e in fs::read_dir(dir).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                walk(&p, out);
            } else {
                let t = fs::metadata(&p).unwrap().modified().unwrap();
                out.insert(p, t);
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(dir, &mut out);
    out
}

#[test]
fn new_build_install() {
    let tmp = tempfile::tempdir().unwrap();
    let out = march(tmp.path(), &["new", "Belgium Rework"]);
    assert!(out.status.success(), "{}", stderr(&out));
    let dir = tmp.path().join("Belgium Rework");
    let out = march(&dir, &["build"]);
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(!stderr(&out).contains("error["), "{}", stderr(&out));

    let target = dir.join("target/default");
    assert!(target.join("belgium_rework.mod").is_file());
    let mod_dir = target.join("belgium_rework");
    assert!(mod_dir.join("descriptor.mod").is_file());
    let events = read(&mod_dir.join("events/belgium_rework_events.txt"));
    assert!(
        events.starts_with("add_namespace = belgium_rework\n"),
        "{events}"
    );
    assert!(events.contains("country_event = {"), "{events}");
    assert!(events.contains("id = belgium_rework.1"), "{events}");
    let loc = fs::read(mod_dir.join("localisation/english/belgium_rework_l_english.yml")).unwrap();
    assert!(loc.starts_with(b"\xEF\xBB\xBFl_english:\n"), "BOM + header");
    let loc = String::from_utf8(loc).unwrap();
    assert!(
        loc.contains(" belgium_rework.1.title:0 \"Welcome\""),
        "{loc}"
    );
    assert!(read(&dir.join("march.ids.toml")).contains("\"main::Welcome\" = 1"));

    let mods = tmp.path().join("mods");
    let out = march(&dir, &["install", "--mod-dir", mods.to_str().unwrap()]);
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(mods.join("belgium_rework.mod").is_file());
    assert!(
        mods.join("belgium_rework/events/belgium_rework_events.txt")
            .is_file()
    );
}

/// Whether an example changes the game's own files: a `setup` (history
/// files), a new ideology (the pack adds it to the game's
/// 00_ideologies.txt), a technology (its path on a game technology) or an
/// `extend` of a game object (patches the file holding it). Building it
/// needs the install (E0909/E0910 without it), so it is built by
/// `corpus_with_the_real_game` instead.
fn needs_game(file: &Path) -> bool {
    read(file).lines().any(|l| {
        [
            "setup ",
            "state ",
            "province ",
            "ideology ",
            "extend ideology ",
            "technology ",
            "extend technology ",
        ]
        .iter()
        .any(|k| l.starts_with(k))
    })
}

/// Each valid example alone, in the default build and with `--variant kr
/// --debug`: no errors. Examples with a `setup` are left out (no game here).
#[test]
fn valid_examples_build_one_by_one() {
    let mut failures = Vec::new();
    for file in examples("valid").into_iter().filter(|f| !needs_game(f)) {
        let tmp = tempfile::tempdir().unwrap();
        corpus_project(tmp.path(), std::slice::from_ref(&file));
        for args in [&["build"][..], &["build", "--variant", "kr", "--debug"]] {
            let out = march(tmp.path(), args);
            let err = stderr(&out);
            if !out.status.success() || err.contains("error[") {
                failures.push(format!("{} {args:?}:\n{err}", file.display()));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// All valid examples in one project. `class_branch` and `focus_tree_basic`
/// both declare `focus Industry` (E0701 together), so `class_branch` is
/// left out, and so are the examples with a `setup` (no game here).
#[test]
fn valid_examples_build_together() {
    let tmp = tempfile::tempdir().unwrap();
    let files: Vec<PathBuf> = examples("valid")
        .into_iter()
        .filter(|f| !f.ends_with("class_branch.march") && !needs_game(f))
        .collect();
    corpus_project(tmp.path(), &files);
    let out = march(tmp.path(), &["build"]);
    let err = stderr(&out);
    assert!(out.status.success(), "{err}");
    assert!(!err.contains("error["), "{err}");
    let mod_dir = tmp.path().join("target/default/corpus");
    assert!(mod_dir.join("events/corpus_events.txt").is_file());
    assert!(
        mod_dir
            .join("localisation/english/corpus_l_english.yml")
            .is_file()
    );
}

/// The generated script of one example built alone.
fn generated(example: &str, rel: &str) -> String {
    let tmp = tempfile::tempdir().unwrap();
    let file = examples("valid")
        .into_iter()
        .find(|f| f.ends_with(format!("{example}.march")))
        .unwrap();
    corpus_project(tmp.path(), &[file]);
    let out = march(tmp.path(), &["build"]);
    assert!(out.status.success(), "{}", stderr(&out));
    read(&tmp.path().join("target/default/corpus").join(rel))
}

#[test]
fn focus_tree_basic_script() {
    insta::assert_snapshot!(generated(
        "focus_tree_basic",
        "common/national_focus/corpus_Belgium.txt"
    ));
}

#[test]
fn event_conditions_script() {
    insta::assert_snapshot!(generated("event_conditions", "events/corpus_events.txt"));
}

#[test]
fn spirit_basic_script() {
    insta::assert_snapshot!(generated("spirit_basic", "common/ideas/corpus_ideas.txt"));
}

#[test]
fn decisions_basic_script() {
    let categories = generated(
        "decisions_basic",
        "common/decisions/categories/corpus_decision_categories.txt",
    );
    let decisions = generated("decisions_basic", "common/decisions/corpus_decisions.txt");
    insta::assert_snapshot!(format!(
        "# common/decisions/categories/corpus_decision_categories.txt\n{categories}\
         # common/decisions/corpus_decisions.txt\n{decisions}"
    ));
}

#[test]
fn character_basic_script() {
    let tagged = generated("character_basic", "common/characters/corpus_BEL.txt");
    let untagged = generated("character_basic", "common/characters/corpus_characters.txt");
    let start = generated("character_basic", "common/on_actions/corpus_on_actions.txt");
    let loc = generated(
        "character_basic",
        "localisation/english/corpus_l_english.yml",
    );
    insta::assert_snapshot!(format!(
        "# common/characters/corpus_BEL.txt\n{tagged}\
         # common/characters/corpus_characters.txt\n{untagged}\
         # common/on_actions/corpus_on_actions.txt\n{start}\
         # localisation/english/corpus_l_english.yml\n{}",
        loc.trim_start_matches('\u{feff}')
    ));
}

#[test]
fn invalid_examples_fail_with_their_code_and_write_nothing() {
    let mut failures = Vec::new();
    for file in examples("invalid") {
        let text = read(&file);
        let code = text
            .lines()
            .next()
            .and_then(|l| l.strip_prefix("// expect: "))
            .and_then(|l| l.split_whitespace().next())
            .unwrap_or_else(|| panic!("{} has no expect line", file.display()))
            .to_owned();
        let tmp = tempfile::tempdir().unwrap();
        corpus_project(tmp.path(), std::slice::from_ref(&file));
        let out = march(tmp.path(), &["build"]);
        let err = stderr(&out);
        if out.status.code() != Some(1)
            || !err.contains(&format!("error[{code}]"))
            || tmp.path().join("target").exists()
            || tmp.path().join("march.ids.toml").exists()
        {
            failures.push(format!(
                "{} (expect {code}, exit {:?}):\n{err}",
                file.display(),
                out.status.code()
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

const EVENTS: &str = r#"event Fired for Country {
    title = "Fired"
    option "ok" { politicalPower += 1 }
}

event Lonely for Country {
    title = "Lonely"
    option "ok" { fire(Fired) }
}

@allow(neverFired)
event Allowed for Country {
    title = "Allowed"
    option "ok" { politicalPower += 1 }
}
"#;

#[test]
fn lints_run_on_the_checked_program() {
    let tmp = tempfile::tempdir().unwrap();
    assert!(march(tmp.path(), &["new", "m"]).status.success());
    let dir = tmp.path().join("m");
    fs::write(dir.join("src/main.march"), EVENTS).unwrap();
    let out = march(&dir, &["check"]);
    let err = stderr(&out);
    assert!(out.status.success(), "{err}");
    let w1101: Vec<&str> = err
        .lines()
        .filter(|l| l.starts_with("warning[W1101]"))
        .collect();
    assert_eq!(w1101.len(), 1, "{err}");
    assert!(w1101[0].contains("`m.2`"), "{err}");
}

const ABC: &str = r#"event A for Country {
    title = "A"
    option "ok" { politicalPower += 1 }
}

event B for Country {
    title = "B"
    option "ok" { politicalPower += 1 }
}
"#;

const AXB: &str = r#"event A for Country {
    title = "A"
    option "ok" { politicalPower += 1 }
}

event X for Country {
    title = "X"
    option "ok" { politicalPower += 1 }
}

event B for Country {
    title = "B"
    option "ok" { politicalPower += 1 }
}
"#;

#[test]
fn rebuilds_are_stable() {
    let tmp = tempfile::tempdir().unwrap();
    assert!(march(tmp.path(), &["new", "m"]).status.success());
    let dir = tmp.path().join("m");
    fs::write(dir.join("src/main.march"), ABC).unwrap();
    let out = march(&dir, &["build"]);
    assert!(out.status.success(), "{}", stderr(&out));
    let ids = read(&dir.join("march.ids.toml"));
    let before = mtimes(&dir.join("target"));
    let ids_time = fs::metadata(dir.join("march.ids.toml"))
        .unwrap()
        .modified()
        .unwrap();

    let out = march(&dir, &["build"]);
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(mtimes(&dir.join("target")), before, "nothing rewritten");
    assert_eq!(read(&dir.join("march.ids.toml")), ids);
    assert_eq!(
        fs::metadata(dir.join("march.ids.toml"))
            .unwrap()
            .modified()
            .unwrap(),
        ids_time
    );

    // A new event between A and B gets the next number; A and B keep theirs.
    fs::write(dir.join("src/main.march"), AXB).unwrap();
    let out = march(&dir, &["build"]);
    assert!(out.status.success(), "{}", stderr(&out));
    let ids = read(&dir.join("march.ids.toml"));
    assert!(ids.contains("\"main::A\" = 1"), "{ids}");
    assert!(ids.contains("\"main::B\" = 2"), "{ids}");
    assert!(ids.contains("\"main::X\" = 3"), "{ids}");
    let events = read(&dir.join("target/default/m/events/m_events.txt"));
    let order: Vec<&str> = events
        .lines()
        .filter_map(|l| l.trim().strip_prefix("id = "))
        .collect();
    assert_eq!(order, ["m.1", "m.3", "m.2"], "{events}");
}

fn png(width: u32, height: u32) -> Vec<u8> {
    let img = image::RgbaImage::new(width, height);
    let mut out = Vec::new();
    img.write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)
        .unwrap();
    out
}

#[test]
fn icons_are_named_by_their_key() {
    let tmp = tempfile::tempdir().unwrap();
    assert!(march(tmp.path(), &["new", "m"]).status.success());
    let dir = tmp.path().join("m");
    fs::create_dir_all(dir.join("icons/focus")).unwrap();
    fs::write(dir.join("icons/focus/industry.png"), png(64, 64)).unwrap();
    fs::write(
        dir.join("src/main.march"),
        "focusTree T for BEL {\n    focus A {\n        name = \"A\"\n        icon = industry\n    }\n}\n",
    )
    .unwrap();
    let out = march(&dir, &["build"]);
    assert!(out.status.success(), "{}", stderr(&out));
    let tree = read(&dir.join("target/default/m/common/national_focus/m_T.txt"));
    assert!(tree.contains("icon = GFX_m__industry\n"), "{tree}");
    let gfx: Vec<String> = fs::read_dir(dir.join("target/default/m/interface"))
        .unwrap()
        .map(|e| read(&e.unwrap().path()))
        .collect();
    assert!(
        gfx.iter().any(|g| g.contains("\"GFX_m__industry\"")),
        "{gfx:?}"
    );
}

const TESTS: &str = r#"test "Belgium gets power" for BEL {
    setup { politicalPower += 50 }
    expect { politicalPower >= 50 }
    expect {
        stability > 10%
        !atWar
    }
}
"#;

#[test]
fn march_test_builds_the_runner_only_in_debug_builds() {
    let tmp = tempfile::tempdir().unwrap();
    assert!(march(tmp.path(), &["new", "m"]).status.success());
    let dir = tmp.path().join("m");
    fs::write(dir.join("src/tests.march"), TESTS).unwrap();
    let mods = tmp.path().join("mods");
    let out = march(&dir, &["test", "--mod-dir", mods.to_str().unwrap()]);
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(text.contains("1 tests."), "{text}");
    assert!(text.contains("    event m_tests.1"), "{text}");

    let runner = read(&mods.join("m/events/m_tests.txt"));
    assert!(runner.starts_with("add_namespace = m_tests\n"), "{runner}");
    assert!(runner.contains("\tid = m_tests.1\n"), "{runner}");
    assert!(
        runner.contains("\t\tBEL = {\n\t\t\tadd_political_power = 50\n"),
        "{runner}"
    );
    assert!(
        runner.contains("log = \"MARCH_TEST m__Belgium_gets_power 2 FAIL\""),
        "{runner}"
    );
    let index = read(&dir.join("target/default/m.tests.json"));
    assert!(
        index.contains("\"name\": \"Belgium gets power\""),
        "{index}"
    );
    assert!(index.contains("\"file\": \"src/tests.march\""), "{index}");

    let out = march(&dir, &["build"]);
    assert!(out.status.success(), "{}", stderr(&out));
    let mod_dir = dir.join("target/default/m");
    assert!(
        !mod_dir.join("events/m_tests.txt").exists(),
        "no tests in release"
    );
    assert!(
        !read(&mod_dir.join("events/m_events.txt")).contains("MARCH_TEST"),
        "no tests in release"
    );
}

/// The real game's data (country tags, states). Run with
/// `cargo test -p march-cli --test e2e -- --ignored` on a machine with HOI4.
#[test]
#[ignore = "needs a Hearts of Iron IV install"]
fn corpus_with_the_real_game() {
    let game = std::env::var_os("MARCH_REAL_GAME_DIR")
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME").map(|h| {
                PathBuf::from(h).join(".local/share/Steam/steamapps/common/Hearts of Iron IV")
            })
        })
        .filter(|p| p.join("launcher-settings.json").is_file())
        .expect("no game install: set MARCH_REAL_GAME_DIR");
    let tmp = tempfile::tempdir().unwrap();
    let files: Vec<PathBuf> = examples("valid")
        .into_iter()
        .filter(|f| !f.ends_with("class_branch.march"))
        .collect();
    corpus_project(tmp.path(), &files);
    let out = march_with(tmp.path(), &["build"], &game);
    let err = stderr(&out);
    assert!(out.status.success(), "{err}");
    assert!(!err.contains("error["), "{err}");
    assert!(!err.contains("W0301"), "game data is used: {err}");
    assert!(!err.contains("W0903"), "{err}");

    // A tag that does not exist is an error with game data.
    let bad = tmp.path().join("src/zzz_bad.march");
    fs::write(
        &bad,
        "event Nope for Country QQQ {\n    title = \"Q\"\n    option \"ok\" { politicalPower += 1 }\n}\n",
    )
    .unwrap();
    let out = march_with(tmp.path(), &["check"], &game);
    assert_eq!(out.status.code(), Some(1));
    assert!(stderr(&out).contains("error[E0201]"), "{}", stderr(&out));
    fs::remove_file(bad).unwrap();

    // class_branch uses states by number: with game data they must exist.
    let tmp = tempfile::tempdir().unwrap();
    let file = examples("valid")
        .into_iter()
        .find(|f| f.ends_with("class_branch.march"))
        .unwrap();
    corpus_project(tmp.path(), &[file]);
    let out = march_with(tmp.path(), &["build"], &game);
    assert!(out.status.success(), "{}", stderr(&out));
}
