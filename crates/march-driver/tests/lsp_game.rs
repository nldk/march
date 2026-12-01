//! The language server loads the game pack like `march build`: the
//! generated layer synced from the installed game (`march pack sync`) and
//! the note telling the user to sync. The install is a hand-written
//! fixture, never a copy of game files.
#[path = "../../march-lsp/tests/common/mod.rs"]
mod common;

use common::*;
use lsp_types::notification::{Notification as _, ShowMessage};
use march_build::session::PackRegistration;
use march_driver::lsp::SemaSemantics;
use march_gamepack::GamePack;
use march_hoi4::Hoi4Pack;
use std::fs;
use std::path::{Path, PathBuf};

const EFFECTS: &str = "# Effects\n\n## do_thing\n\n* Supported Scopes: COUNTRY\n* Supported Targets: none\n\n```\nDoes a thing.\n```\n";
const TRIGGERS: &str =
    "# Triggers\n\n## has_thing\n\n* Supported Scopes: COUNTRY\n* Supported Targets: none\n";

fn load_hoi4() -> Result<Box<dyn GamePack>, String> {
    Ok(Box::new(Hoi4Pack::bundled().map_err(|e| e.to_string())?))
}

fn no_hint(_: &[String]) -> Vec<String> {
    Vec::new()
}

static REAL_HOI4: &[PackRegistration] = &[PackRegistration {
    id: "hoi4",
    load: load_hoi4,
    game_version: "*",
    main_template: "",
    reload_hint: no_hint,
}];

/// A fake game install whose effect list has `do_thing` (no typed pack
/// data: only the generated layer knows it).
fn install(dir: &Path) -> PathBuf {
    let game = dir.join("game");
    for (rel, text) in [
        ("launcher-settings.json", r#"{ "rawVersion": "1.20.0.0" }"#),
        ("documentation/effects_documentation.md", EFFECTS),
        ("documentation/triggers_documentation.md", TRIGGERS),
    ] {
        let p = game.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, text).unwrap();
    }
    game
}

const MAIN: &str = "event E for Country BEL {\n    title = \"E\"\n    option \"Go\" {\n        doThing()\n    }\n}\n";

fn start(game: &Path, cache: &Path) -> Client {
    Client::start_with(march_lsp::Config {
        packs: REAL_HOI4,
        semantics: || Box::new(SemaSemantics::default()),
        game_dir: Some(game.to_owned()),
        cache_dir: Some(cache.to_owned()),
    })
}

fn codes(diags: &[lsp_types::Diagnostic]) -> Vec<String> {
    diags
        .iter()
        .map(|d| match &d.code {
            Some(lsp_types::NumberOrString::String(s)) => s.clone(),
            other => format!("{other:?}"),
        })
        .collect()
}

#[test]
fn generated_only_effect_is_known_after_pack_sync() {
    let tmp = tempfile::tempdir().unwrap();
    let game = install(tmp.path());
    let cache = tmp.path().join("cache");
    march_build::pack::sync(&REAL_HOI4[0], Some(&game), Some(&cache)).unwrap();
    let proj = project("hoi4", &[("main.march", MAIN)]);
    let main = uri(&proj.path().join("src/main.march"));
    let mut c = start(&game, &cache);
    c.open(&main, MAIN);
    let diags = c.wait_diagnostics(&main).diagnostics;
    // Warnings only (no game objects in the fixture, an event never fired).
    let errors: Vec<_> = diags
        .iter()
        .filter(|d| d.severity == Some(lsp_types::DiagnosticSeverity::ERROR))
        .collect();
    assert!(errors.is_empty(), "{:?}", codes(&diags));
    c.flush();
    assert!(c.notifications(ShowMessage::METHOD).is_empty());
    c.shutdown();
}

#[test]
fn without_pack_sync_the_effect_is_unknown_and_the_user_is_told() {
    let tmp = tempfile::tempdir().unwrap();
    let game = install(tmp.path());
    let cache = tmp.path().join("cache");
    let proj = project("hoi4", &[("main.march", MAIN)]);
    let main = uri(&proj.path().join("src/main.march"));
    let mut c = start(&game, &cache);
    c.open(&main, MAIN);
    let diags = c.wait_diagnostics(&main).diagnostics;
    assert!(codes(&diags).contains(&"E0201".to_owned()), "{diags:?}");
    c.flush();
    let shown = c.notifications(ShowMessage::METHOD);
    assert_eq!(shown.len(), 1, "{shown:?}");
    let text = shown[0].params.to_string();
    assert!(
        text.contains("march pack sync") && text.contains("1.20.0.0"),
        "{text}"
    );
    c.shutdown();
}
