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

const SETUP: &str = "setup BEL {\n    stability = 65%\n    politics { ruling = fascism }\n    at 1939.1.1 { stability = 40% }\n}\n\nsetup State(6) {\n    owner = NED\n    \n}\n";

fn hover_at(c: &mut Client, uri: &lsp_types::Url, text: &str, needle: &str, n: usize) -> String {
    use lsp_types::request::HoverRequest;
    let off = text.match_indices(needle).nth(n).expect(needle).0 + 1;
    let before = &text[..off];
    let line = before.matches('\n').count() as u32;
    let col = before.rsplit('\n').next().unwrap().len() as u32;
    let h = c.request::<HoverRequest>(lsp_types::HoverParams {
        text_document_position_params: doc_pos(uri, line, col),
        work_done_progress_params: Default::default(),
    });
    match h.map(|h| h.contents) {
        Some(lsp_types::HoverContents::Markup(m)) => m.value,
        other => format!("{other:?}"),
    }
}

/// Inside a setup, hovering a field shows the game's own value, read from
/// the install's history file (at the first bookmark, or the `at` date).
#[test]
fn setup_hover_shows_the_game_value() {
    let tmp = tempfile::tempdir().unwrap();
    let game = install(tmp.path());
    for (rel, text) in [
        (
            "history/countries/BEL - Belgium.txt",
            "set_stability = 0.7\nset_politics = { ruling_party = democratic }\n1939.1.1 = { set_stability = 0.55 }\n",
        ),
        (
            "history/states/6-Belgium.txt",
            "state = { id = 6 history = { owner = BEL add_core_of = BEL } }\n",
        ),
        (
            "common/bookmarks/storm.txt",
            "bookmarks = { bookmark = { name = \"STORM\" date = 1936.1.1.12 } }\n",
        ),
    ] {
        let p = game.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, text).unwrap();
    }
    let cache = tmp.path().join("cache");
    let proj = project("hoi4", &[("main.march", SETUP)]);
    let main = uri(&proj.path().join("src/main.march"));
    let mut c = start(&game, &cache);
    c.open(&main, SETUP);
    c.wait_diagnostics(&main);
    let h = hover_at(&mut c, &main, SETUP, "stability", 0);
    assert!(h.contains("game: `70%`"), "{h}");
    let h = hover_at(&mut c, &main, SETUP, "ruling", 0);
    assert!(h.contains("game: `democratic`"), "{h}");
    let h = hover_at(&mut c, &main, SETUP, "stability", 1);
    assert!(h.contains("game: `55%`") && h.contains("1939.1.1"), "{h}");
    let h = hover_at(&mut c, &main, SETUP, "owner", 0);
    assert!(h.contains("game: `BEL`"), "{h}");
    // Completion in a state setup offers the state's fields and sections.
    let line = SETUP[..SETUP.rfind("    \n").unwrap()]
        .matches('\n')
        .count() as u32;
    let labels = completion_labels(&mut c, &main, line, 4);
    for want in [
        "owner",
        "cores",
        "buildings",
        "provinceBuildings",
        "at",
        "withDlc",
    ] {
        assert!(labels.contains(&want.to_owned()), "no {want} in {labels:?}");
    }
    c.shutdown();
}
