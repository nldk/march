//! `Province(…)` and `State(…)` in the language server: completion lists
//! the game's ids with what they are, hover says where a province is and
//! who owns it. Same game data as the checker (`march-build`'s
//! `open_game`); the install is a hand-written fixture, never game files.
#[path = "../../march-lsp/tests/common/mod.rs"]
mod common;

use common::*;
use lsp_types::request::{Completion, HoverRequest};
use lsp_types::{CompletionItem, CompletionParams, CompletionResponse, HoverParams};
use march_build::session::PackRegistration;
use march_driver::lsp::SemaSemantics;
use march_gamepack::GamePack;
use march_hoi4::Hoi4Pack;
use std::fs;
use std::path::{Path, PathBuf};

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

/// A tiny install: Belgium with Flanders (provinces 516 Antwerpen and
/// 3576) and Wallonia (province 6000).
fn install(dir: &Path) -> PathBuf {
    let game = dir.join("game");
    for (rel, text) in [
        ("launcher-settings.json", r#"{ "rawVersion": "1.20.0.0" }"#),
        (
            "common/country_tags/00_countries.txt",
            "BEL = \"countries/Belgium.txt\"\nGER = \"countries/Germany.txt\"\n",
        ),
        (
            "history/states/6-Flanders.txt",
            "state = {\n\tid = 6\n\tname = \"STATE_6\"\n\tmanpower = 2947700\n\tstate_category = metropolis\n\
             \thistory = { owner = BEL add_core_of = BEL }\n\tprovinces = { 516 3576 }\n}\n",
        ),
        (
            "history/states/7-Wallonia.txt",
            "state = {\n\tid = 7\n\tname = \"STATE_7\"\n\tstate_category = city\n\
             \thistory = { owner = BEL }\n\tprovinces = { 6000 }\n}\n",
        ),
        (
            "localisation/english/state_names_l_english.yml",
            "\u{feff}l_english:\n STATE_6: \"Flanders\"\n STATE_7: \"Wallonia\"\n",
        ),
        (
            "localisation/english/countries_l_english.yml",
            "\u{feff}l_english:\n BEL: \"Belgium\"\n GER: \"Germany\"\n",
        ),
        (
            "localisation/english/victory_points_l_english.yml",
            "\u{feff}l_english:\n VICTORY_POINTS_516: \"Antwerpen\"\n",
        ),
        (
            "map/definition.csv",
            "0;0;0;0;land;false;unknown;0\n516;1;2;3;land;true;urban;1\n\
             3576;4;5;6;land;false;forest;1\n6000;7;8;9;land;false;hills;1\n\
             9000;10;11;12;sea;true;ocean;0\n",
        ),
        ("map/continent.txt", "continents = {\n\teurope\n}\n"),
    ] {
        let p = game.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, text).unwrap();
    }
    game
}

const MAIN: &str = "const port = Province(516)\nconst home = State(6)\n";

/// A server with the project open and its first check done (the game
/// data arrives with it).
fn ready(tmp: &Path) -> (Client, lsp_types::Url, tempfile::TempDir) {
    let game = install(tmp);
    let proj = project("hoi4", &[("main.march", MAIN)]);
    let main = uri(&proj.path().join("src/main.march"));
    let mut c = Client::start_with(march_lsp::Config {
        packs: REAL_HOI4,
        semantics: || Box::new(SemaSemantics::default()),
        game_dir: Some(game),
        cache_dir: Some(tmp.join("cache")),
    });
    c.open(&main, MAIN);
    let diags = c.wait_diagnostics(&main).diagnostics;
    let errors: Vec<_> = diags
        .iter()
        .filter(|d| d.severity == Some(lsp_types::DiagnosticSeverity::ERROR))
        .collect();
    assert!(errors.is_empty(), "{errors:?}");
    (c, main, proj)
}

fn complete(c: &mut Client, uri: &lsp_types::Url, line: u32, col: u32) -> Vec<CompletionItem> {
    match c.request::<Completion>(CompletionParams {
        text_document_position: doc_pos(uri, line, col),
        work_done_progress_params: Default::default(),
        partial_result_params: Default::default(),
        context: None,
    }) {
        Some(CompletionResponse::Array(items)) => items,
        Some(CompletionResponse::List(list)) => list.items,
        None => Vec::new(),
    }
}

fn hover(c: &mut Client, uri: &lsp_types::Url, line: u32, col: u32) -> String {
    let h = c
        .request::<HoverRequest>(HoverParams {
            text_document_position_params: doc_pos(uri, line, col),
            work_done_progress_params: Default::default(),
        })
        .expect("a hover");
    match h.contents {
        lsp_types::HoverContents::Markup(m) => m.value,
        other => panic!("{other:?}"),
    }
}

#[test]
fn province_completion_lists_ids_with_state_and_terrain() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut c, main, _proj) = ready(tmp.path());
    // Right after `Province(`: every land province, nothing else.
    let items = complete(&mut c, &main, 0, 22);
    let labels: Vec<&str> = items.iter().map(|i| i.label.as_str()).collect();
    assert_eq!(labels, vec!["516", "3576", "6000"]);
    let antwerp = &items[0];
    assert_eq!(
        antwerp.detail.as_deref(),
        Some("Antwerpen · Flanders (6) · urban")
    );
    assert_eq!(antwerp.insert_text.as_deref(), Some("516"));
    assert!(
        antwerp.filter_text.as_deref().unwrap().contains("Flanders"),
        "typing a name finds the id"
    );
    assert_eq!(items[2].detail.as_deref(), Some("Wallonia (7) · hills"));
    // Ids sort as numbers.
    let mut sorted = items.clone();
    sorted.sort_by(|a, b| a.sort_text.cmp(&b.sort_text));
    assert_eq!(sorted[0].label, "516");
    c.shutdown();
}

#[test]
fn province_completion_filters_by_prefix() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut c, main, _proj) = ready(tmp.path());
    // `Province(5|16)`: digits filter by id.
    let labels: Vec<String> = complete(&mut c, &main, 0, 23)
        .into_iter()
        .map(|i| i.label)
        .collect();
    assert_eq!(labels, vec!["516"]);
    // A name filters by what the province is.
    c.change(
        &main,
        2,
        "const port = Province(wall)\nconst home = State(6)\n",
    );
    let labels: Vec<String> = complete(&mut c, &main, 0, 26)
        .into_iter()
        .map(|i| i.label)
        .collect();
    assert_eq!(labels, vec!["6000"]);
    c.shutdown();
}

#[test]
fn state_completion_lists_names() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut c, main, _proj) = ready(tmp.path());
    let items = complete(&mut c, &main, 1, 19);
    let shown: Vec<(String, Option<String>)> =
        items.into_iter().map(|i| (i.label, i.detail)).collect();
    assert_eq!(
        shown,
        vec![
            (
                "6".to_owned(),
                Some("Flanders · BEL · metropolis".to_owned())
            ),
            ("7".to_owned(), Some("Wallonia · BEL · city".to_owned())),
        ]
    );
    // Outside the parentheses completion is the usual one.
    let labels = completion_labels(&mut c, &main, 1, 11);
    assert!(labels.iter().any(|l| l == "const"), "{labels:?}");
    c.shutdown();
}

#[test]
fn hover_on_province_literal() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut c, main, _proj) = ready(tmp.path());
    for col in [14, 22, 25] {
        let md = hover(&mut c, &main, 0, col);
        assert!(md.contains("Province(516)"), "{md}");
        assert!(md.contains("**Antwerpen**"), "{md}");
        assert!(md.contains("State: Flanders (`State(6)`)"), "{md}");
        assert!(md.contains("Owner: Belgium (`BEL`)"), "{md}");
        assert!(md.contains("Terrain: urban"), "{md}");
        assert!(md.contains("Coastal"), "{md}");
    }
    c.shutdown();
}

#[test]
fn hover_on_state_literal() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut c, main, _proj) = ready(tmp.path());
    let md = hover(&mut c, &main, 1, 15);
    assert!(md.contains("State(6)"), "{md}");
    assert!(md.contains("**Flanders**"), "{md}");
    assert!(md.contains("Owner: Belgium (`BEL`)"), "{md}");
    assert!(md.contains("Category: metropolis"), "{md}");
    c.shutdown();
}

const NEW_STATE: &str = "state Kempen {
    name = \"Kempen\"
    provinces = [Province(3576)]
    owner = BEL
}
const home = State(8)
const there = Kempen
const other = Fla
";

/// A new state (Studio part 5) is a State like the game's: numbered after
/// them (8 here), offered in `State(…)` and by name, and hovered.
#[test]
fn new_state_is_offered_and_hovered_with_its_number() {
    let tmp = tempfile::tempdir().unwrap();
    let game = install(tmp.path());
    let proj = project("hoi4", &[("main.march", NEW_STATE)]);
    let main = uri(&proj.path().join("src/main.march"));
    let mut c = Client::start_with(march_lsp::Config {
        packs: REAL_HOI4,
        semantics: || Box::new(SemaSemantics::default()),
        game_dir: Some(game),
        cache_dir: Some(tmp.path().join("cache")),
    });
    c.open(&main, NEW_STATE);
    let diags = c.wait_diagnostics(&main).diagnostics;
    let errors: Vec<_> = diags
        .iter()
        .filter(|d| d.severity == Some(lsp_types::DiagnosticSeverity::ERROR))
        // `Fla` is being typed.
        .filter(|d| d.range.start.line != 7)
        .collect();
    assert!(errors.is_empty(), "{errors:?}");
    let items = complete(&mut c, &main, 5, 19);
    let kempen = items.iter().find(|i| i.label == "8").expect("state 8");
    assert!(
        kempen.detail.as_deref().unwrap_or("").contains("Kempen"),
        "{kempen:?}"
    );
    let labels: Vec<String> = complete(&mut c, &main, 7, 17)
        .into_iter()
        .map(|i| i.label)
        .collect();
    assert!(labels.iter().any(|l| l == "Flanders"), "{labels:?}");
    assert!(labels.iter().any(|l| l == "Kempen"), "{labels:?}");
    let md = hover(&mut c, &main, 6, 16);
    assert!(md.contains("State(8)"), "{md}");
    assert!(md.contains("Kempen"), "{md}");
    c.shutdown();
}
