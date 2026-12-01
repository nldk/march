//! Checking loads the game pack like `march build`: the generated layer
//! synced from the installed game (`march pack sync`), else a note. The
//! install is a hand-written fixture.

mod common;

use common::*;
use march_build::session::PackRegistration;
use march_diagnostics::Severity;
use march_driver::GameSource;
use march_edit::{CheckSnapshot, Workspace};
use march_gamepack::GamePack;
use march_hoi4::Hoi4Pack;
use std::path::{Path, PathBuf};
use std::sync::Arc;

const EFFECTS: &str = "# Effects\n\n## do_thing\n\n* Supported Scopes: COUNTRY\n* Supported Targets: none\n\n```\nDoes a thing.\n```\n";
const TRIGGERS: &str =
    "# Triggers\n\n## has_thing\n\n* Supported Scopes: COUNTRY\n* Supported Targets: none\n";
const MAIN: &str = "event E for Country BEL {\n    title = \"E\"\n    option \"Go\" {\n        doThing()\n    }\n}\n";

fn load_hoi4() -> Result<Box<dyn GamePack>, String> {
    Ok(Box::new(Hoi4Pack::bundled().map_err(|e| e.to_string())?))
}

fn no_hint(_: &[String]) -> Vec<String> {
    Vec::new()
}

static HOI4: PackRegistration = PackRegistration {
    id: "hoi4",
    load: load_hoi4,
    game_version: "*",
    main_template: "",
    reload_hint: no_hint,
};

fn install(dir: &Path) -> PathBuf {
    let game = dir.join("game");
    write(
        &game,
        "launcher-settings.json",
        r#"{ "rawVersion": "1.20.0.0" }"#,
    );
    write(&game, "documentation/effects_documentation.md", EFFECTS);
    write(&game, "documentation/triggers_documentation.md", TRIGGERS);
    game
}

fn check(dir: &Path, game: &Path, cache: &Path) -> Arc<CheckSnapshot> {
    let root = dir.join("proj");
    write(&root, "mod.toml", MOD_TOML);
    write(&root, "src/main.march", MAIN);
    let mut ws = Workspace::open(&root, pack()).unwrap();
    ws.set_game_source(GameSource::Install(Some(game.to_owned())));
    ws.set_pack_cache(Some(cache.to_owned()));
    ws.request_check();
    wait(120, || {
        ws.check_is_current().then(|| ws.latest_check()).flatten()
    })
    .expect("check finished")
}

fn errors(s: &CheckSnapshot) -> Vec<&'static str> {
    s.diagnostics
        .iter()
        .filter(|(_, d)| d.severity == Severity::Error)
        .map(|(_, d)| d.code)
        .collect()
}

#[test]
fn generated_only_effect_is_known_after_pack_sync() {
    let tmp = tempfile::tempdir().unwrap();
    let game = install(tmp.path());
    let cache = tmp.path().join("cache");
    march_build::pack::sync(&HOI4, Some(&game), Some(&cache)).unwrap();
    let snap = check(tmp.path(), &game, &cache);
    assert!(errors(&snap).is_empty(), "{:?}", snap.diagnostics);
    assert!(snap.notes.is_empty(), "{:?}", snap.notes);
}

#[test]
fn without_pack_sync_the_effect_is_unknown_and_a_note_says_why() {
    let tmp = tempfile::tempdir().unwrap();
    let game = install(tmp.path());
    let snap = check(tmp.path(), &game, &tmp.path().join("cache"));
    assert!(errors(&snap).contains(&"E0201"), "{:?}", snap.diagnostics);
    assert_eq!(snap.notes.len(), 1);
    assert!(
        snap.notes[0].contains("march pack sync"),
        "{:?}",
        snap.notes
    );
}

#[test]
fn snapshot_carries_the_game_data_it_was_checked_with() {
    let tmp = tempfile::tempdir().unwrap();
    let game = install(tmp.path());
    let cache = tmp.path().join("cache");
    let snap = check(tmp.path(), &game, &cache);
    let data = snap.game.as_ref().expect("game data on the snapshot");
    assert_eq!(data.version.as_deref(), Some("1.20.0.0"));
}
