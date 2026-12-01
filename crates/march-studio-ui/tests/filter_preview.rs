//! `filter_preview`: the `where` filter under the cursor, from the
//! workspace's latest check (no game installed in tests: the lists are
//! empty, so every filter matches nothing — what matters here is finding
//! the loop, staleness and runtime loops).

use march_edit::{EditOp, Workspace};
use march_studio_ui::map_highlight::{Preview, filter_preview};
use march_studio_ui::{PickKind, Picked};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

const MOD_TOML: &str = "[mod]\nname = \"W\"\nid = \"w\"\nversion = \"1.0.0\"\ngame = \"hoi4\"\ngame_version = \"1.20.*\"\n";

const SRC: &str = "event E for Country BEL {\n    title = \"T\"\n    option \"O\" {\n        for (s in states where (s.id < 3)) { s.infrastructure += 1 }\n        for (c in countries where (c.id == \"BEL\")) { c.politicalPower += 1 }\n        for (o in ownedStates where (o.isCoastal)) { o.infrastructure += 1 }\n    }\n}\n";

fn workspace(text: &str) -> (tempfile::TempDir, Workspace) {
    let tmp = tempfile::tempdir().unwrap();
    std::fs::write(tmp.path().join("mod.toml"), MOD_TOML).unwrap();
    std::fs::create_dir_all(tmp.path().join("src")).unwrap();
    std::fs::write(tmp.path().join("src/main.march"), text).unwrap();
    let pack: Arc<dyn march_gamepack::GamePack> =
        Arc::new(march_hoi4::Hoi4Pack::bundled().unwrap());
    let mut ws = Workspace::open(tmp.path(), pack).unwrap();
    ws.set_game_source(march_driver::GameSource::Install(None));
    (tmp, ws)
}

fn checked(ws: &mut Workspace) {
    ws.request_check();
    let end = Instant::now() + Duration::from_secs(120);
    while !(ws.check_is_current() && ws.latest_check().is_some()) {
        assert!(Instant::now() < end, "check did not finish");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn at(needle: &str) -> u32 {
    SRC.find(needle).unwrap() as u32
}

#[test]
fn finds_the_filter_under_the_cursor() {
    let (_tmp, mut ws) = workspace(SRC);
    let file = Path::new("src/main.march");
    assert_eq!(
        filter_preview(&ws, file, at("s.id")),
        Preview::Stale,
        "no check yet"
    );
    checked(&mut ws);
    let Preview::Filter(p) = filter_preview(&ws, file, at("s.id")) else {
        panic!("{:?}", filter_preview(&ws, file, at("s.id")));
    };
    assert_eq!(p.var, "s");
    assert_eq!(p.filter, "s.id < 3");
    assert_eq!(p.highlight.objects, Picked::States(Vec::new()));
    assert_eq!(p.highlight.label, "No states match");
    assert_eq!(
        p.highlight.note.as_deref(),
        Some("No states in the game data (is the game installed?)")
    );
    assert!(SRC[p.span.start as usize..p.span.end as usize].starts_with("for (s in states"));
    // Cursor in the body counts too.
    assert!(matches!(
        filter_preview(&ws, file, at("s.infrastructure")),
        Preview::Filter(_)
    ));
    let Preview::Filter(c) = filter_preview(&ws, file, at("c.id")) else {
        panic!()
    };
    assert_eq!(c.highlight.kind(), PickKind::Country);
    // A loop the game runs is not previewed; neither is code outside loops.
    assert_eq!(
        filter_preview(&ws, file, at("o.isCoastal")),
        Preview::Nothing
    );
    assert_eq!(filter_preview(&ws, file, at("title")), Preview::Nothing);
}

#[test]
fn stale_check_is_ignored() {
    let (_tmp, mut ws) = workspace(SRC);
    let file = Path::new("src/main.march");
    checked(&mut ws);
    ws.apply(EditOp::ReplaceText {
        file: file.into(),
        start: 0,
        end: 0,
        text: "// moved\n".into(),
    })
    .unwrap();
    assert_eq!(filter_preview(&ws, file, at("s.id")), Preview::Stale);
    checked(&mut ws);
    assert!(matches!(
        filter_preview(&ws, file, at("s.id") + 9),
        Preview::Filter(_)
    ));
}
