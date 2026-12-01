//! The showcase mod (`showcase/`, "Belgium Rework") builds with the real
//! HOI4 pack data: the pack compiled into `march`, the effect list synced
//! from the installed game and the game's states for compile-time code.
//!
//! Needs an installed HOI4 (found like `march` finds it, or
//! `MARCH_GAME_DIR`); without one the test prints a note and passes.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn showcase_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../showcase")
}

/// Copies the project (without `target/`) so the build writes nothing into
/// the repository.
fn copy_project(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let name = entry.file_name();
        if name == "target" {
            continue;
        }
        let path = entry.path();
        if path.is_dir() {
            copy_project(&path, &to.join(&name));
        } else {
            fs::copy(&path, to.join(&name)).unwrap();
        }
    }
}

fn march(project: &Path, cache: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_march"))
        .args(args)
        .arg("-C")
        .arg(project)
        .env("NO_COLOR", "1")
        .env("MARCH_CACHE_DIR", cache)
        .output()
        .expect("run march")
}

fn text(o: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    )
}

fn count(haystack: &str, needle: &str) -> usize {
    haystack.matches(needle).count()
}

#[test]
fn showcase_builds_without_errors() {
    let tmp = tempfile::tempdir().unwrap();
    let project = tmp.path().join("showcase");
    let cache = tmp.path().join("cache");
    copy_project(&showcase_dir(), &project);

    // The effect and trigger list of the installed game (the showcase calls
    // effects such as `addPopularity` that only the synced layer knows).
    let sync = Command::new(env!("CARGO_BIN_EXE_march"))
        .args(["pack", "sync"])
        .current_dir(&project)
        .env("NO_COLOR", "1")
        .env("MARCH_CACHE_DIR", &cache)
        .output()
        .unwrap();
    if !sync.status.success() {
        eprintln!(
            "skipping the showcase build: no installed game ({})",
            text(&sync).trim()
        );
        return;
    }

    let ids_before = fs::read_to_string(project.join("march.ids.toml")).unwrap();

    let build = march(&project, &cache, &["build"]);
    let out = text(&build);
    assert!(build.status.success(), "march build failed:\n{out}");
    assert_eq!(count(&out, "error["), 0, "{out}");
    // The showcase is kept free of warnings; a new one is worth a look.
    assert_eq!(count(&out, "warning["), 0, "{out}");

    // Event numbers are recorded: building again assigns no new ones.
    let ids_after = fs::read_to_string(project.join("march.ids.toml")).unwrap();
    assert_eq!(ids_before, ids_after, "march.ids.toml changed");

    let mod_dir = project.join("target/default/showcase_belgium");
    let tree = fs::read_to_string(
        mod_dir.join("common/national_focus/showcase_belgium_BelgiumRework.txt"),
    )
    .unwrap();
    assert_eq!(count(&tree, "\n\tfocus = {"), 60, "focus count");
    // One development branch per home province, found in the game's states.
    for id in [
        "showcase_belgium__PortDevelopment_6_Harbour",
        "showcase_belgium__StateDevelopment_34_Industry",
        "showcase_belgium__PortDevelopment_977_Harbour",
        "showcase_belgium__StateDevelopment_980_Industry",
    ] {
        assert!(tree.contains(&format!("id = {id}\n")), "missing {id}");
    }
    assert!(tree.contains("mutually_exclusive = {"));

    let events = fs::read_to_string(mod_dir.join("events/showcase_belgium_events.txt")).unwrap();
    let event_count = count(&events, "\ncountry_event = {")
        + count(&events, "\nnews_event = {")
        + count(&events, "\nstate_event = {");
    assert_eq!(event_count, 28, "event count");
    assert!(events.contains("news_event = {"));
    assert!(events.contains("state_event = {"));

    // Province buildings, a loop over every country, a Bool variable and
    // temporaries that stay out of save games.
    assert!(tree.contains("province = 11519"), "bunkers at Liège");
    assert!(tree.contains("every_country = {"));
    assert!(events.contains("showcase_belgium__mobilised = 1"));
    assert!(tree.contains("set_temp_variable = {"));
    assert!(!tree.contains("global.") && !events.contains("global."));

    for file in [
        "common/ideas/showcase_belgium_ideas.txt",
        "common/decisions/showcase_belgium_decisions.txt",
        "common/decisions/categories/showcase_belgium_decision_categories.txt",
        "common/characters/showcase_belgium_BEL.txt",
        "interface/showcase_belgium_goals.gfx",
        "gfx/interface/goals/showcase_belgium/showcase_belgium__crown.dds",
        "localisation/english/showcase_belgium_l_english.yml",
        "localisation/french/showcase_belgium_l_french.yml",
    ] {
        assert!(mod_dir.join(file).is_file(), "missing {file}");
    }
    let ideas =
        fs::read_to_string(mod_dir.join("common/ideas/showcase_belgium_ideas.txt")).unwrap();
    assert_eq!(count(&ideas, "Spirit = {"), 7, "seven spirits");
    let french =
        fs::read_to_string(mod_dir.join("localisation/french/showcase_belgium_l_french.yml"))
            .unwrap();
    assert!(french.contains("\"Le discours du Roi\""), "{french}");

    // The debug build adds the in-game tests.
    let debug = march(&project, &cache, &["build", "--debug"]);
    let out = text(&debug);
    assert!(debug.status.success(), "march build --debug failed:\n{out}");
    assert_eq!(count(&out, "error["), 0, "{out}");
    let tests = fs::read_to_string(mod_dir.join("events/showcase_belgium_tests.txt")).unwrap();
    assert_eq!(count(&tests, "MARCH_TEST BEGIN"), 1);
}
