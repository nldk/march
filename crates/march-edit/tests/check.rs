//! Background checking on a worker thread with the editor's texts.

mod common;

use common::*;
use march_diagnostics::Severity;
use march_edit::{CheckSnapshot, EditOp, Workspace};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const EVENT: &str = "event Hello for Country BEL {\n    title = \"Hello\"\n    desc = \"World\"\n    option \"Fine\" {\n        politicalPower += 10\n    }\n}\n";

fn current(ws: &Workspace) -> Arc<CheckSnapshot> {
    wait(120, || {
        ws.check_is_current().then(|| ws.latest_check()).flatten()
    })
    .expect("check finished")
}

/// Like [`current`], polling every millisecond (for timing).
fn current_fast(ws: &Workspace) -> Arc<CheckSnapshot> {
    let end = Instant::now() + Duration::from_secs(120);
    while Instant::now() < end {
        if ws.check_is_current()
            && let Some(s) = ws.latest_check()
        {
            return s;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    panic!("check did not finish");
}

fn codes(s: &CheckSnapshot, file: &str) -> Vec<&'static str> {
    s.diagnostics
        .iter()
        .filter(|(p, _)| p == Path::new(file))
        .map(|(_, d)| d.code)
        .collect()
}

#[test]
fn check_runs_off_thread() {
    let (_tmp, mut ws) = single(EVENT);
    let seen: Arc<Mutex<Vec<std::thread::ThreadId>>> = Arc::default();
    let s = seen.clone();
    ws.set_check_notify(Arc::new(move || {
        s.lock().unwrap().push(std::thread::current().id());
    }));
    assert!(ws.latest_check().is_none());
    let t = Instant::now();
    ws.request_check();
    let queued = t.elapsed();
    assert!(
        queued < Duration::from_millis(50),
        "request took {queued:?}"
    );
    let snap = current(&ws);
    eprintln!("check of one file: {:?}", t.elapsed());
    let seen = seen.lock().unwrap();
    assert!(!seen.is_empty());
    assert!(seen.iter().all(|id| *id != std::thread::current().id()));
    assert!(snap.output.is_some());
    let errors: Vec<_> = snap
        .diagnostics
        .iter()
        .filter(|(_, d)| d.severity == Severity::Error)
        .collect();
    assert!(errors.is_empty(), "{errors:?}");
}

/// Snapshots carry the game data the check used (views name states and
/// countries from it), shared between checks of the same game source.
#[test]
fn snapshot_carries_game_data() {
    let (_tmp, mut ws) = single(EVENT);
    ws.request_check();
    let first = current(&ws);
    let game = first.game.clone().expect("game data");
    ws.apply(EditOp::SetBlock {
        decl: decl(&[("event", "Hello"), ("option", "Fine")]),
        block: "body".into(),
        body: Some("politicalPower += 5".into()),
    })
    .unwrap();
    ws.request_check();
    let second = current(&ws);
    assert!(Arc::ptr_eq(&game, second.game.as_ref().unwrap()));
}

#[test]
fn check_sees_unsaved_text() {
    let (tmp, mut ws) = single(EVENT);
    ws.apply(EditOp::SetBlock {
        decl: decl(&[("event", "Hello"), ("option", "Fine")]),
        block: "body".into(),
        body: Some("stability += 5".into()),
    })
    .unwrap();
    ws.request_check();
    let snap = current(&ws);
    assert!(
        codes(&snap, "src/main.march").contains(&"E0303"),
        "{:?}",
        snap.diagnostics
    );
    // The file on disk was not touched.
    assert_eq!(
        std::fs::read_to_string(tmp.path().join("src/main.march")).unwrap(),
        EVENT
    );
}

#[test]
fn check_includes_new_unsaved_files() {
    let (_tmp, mut ws) = single(EVENT);
    ws.apply(EditOp::AddDecl {
        file: "src/more.march".into(),
        parent: None,
        text: "event More for Country BEL {\n    title = \"More\"\n    option \"x\" { stability += 5 }\n}"
            .into(),
    })
    .unwrap();
    ws.request_check();
    let snap = current(&ws);
    assert!(codes(&snap, "src/more.march").contains(&"E0303"));
}

#[test]
fn stale_check_results_are_dropped() {
    let (_tmp, mut ws) = single(EVENT);
    let fine = decl(&[("event", "Hello"), ("option", "Fine")]);
    let mut versions = Vec::new();
    for i in 0..5 {
        ws.apply(EditOp::SetBlock {
            decl: fine.clone(),
            block: "body".into(),
            body: Some(format!("politicalPower += {i}")),
        })
        .unwrap();
        ws.request_check();
        if let Some(s) = ws.latest_check() {
            versions.push(s.version);
        }
    }
    let last = current(&ws);
    versions.push(last.version);
    assert!(versions.windows(2).all(|w| w[0] <= w[1]), "{versions:?}");
    assert_eq!(last.version, ws.document(&main_file()).unwrap().version);
}

#[test]
fn check_reports_parse_errors_of_broken_file() {
    let (_tmp, mut ws) = single("event E for Country BEL {\n    title =\n}\n");
    ws.request_check();
    let snap = current(&ws);
    let c = codes(&snap, "src/main.march");
    assert!(c.iter().any(|c| c.starts_with("E01")), "{c:?}");
}

#[test]
fn generated_ids_after_check() {
    let (_tmp, mut ws) = single(include_str!(
        "../../../examples/valid/focus_tree_basic.march"
    ));
    assert!(ws.decls().iter().all(|d| d.generated_id.is_none()));
    ws.request_check();
    current(&ws);
    let decls = ws.decls();
    let industry = decls.iter().find(|d| d.name == "Industry").unwrap();
    let id = industry.generated_id.as_deref().expect("generated id");
    assert!(id.contains("Industry"), "{id}");
}

#[test]
fn checker_follows_mod_toml_variant_errors() {
    let (_tmp, mut ws) = single(EVENT);
    ws.set_variant(
        march_build::variant::VariantSpec::Named("nope".into()),
        false,
    );
    ws.request_check();
    let snap = current(&ws);
    assert!(
        codes(&snap, "mod.toml").contains(&"E0903"),
        "{:?}",
        snap.diagnostics
    );
}

/// Every valid example checks without errors (each as its own project, as
/// the Studio would after opening it); prints the latency.
#[test]
fn check_every_valid_example() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/valid");
    let mut paths: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "march"))
        .collect();
    paths.sort();
    let mut worst = Duration::ZERO;
    for p in paths {
        let text = std::fs::read_to_string(&p).unwrap();
        let tmp = tempfile::tempdir().unwrap();
        write(
            tmp.path(),
            "mod.toml",
            &format!("{MOD_TOML}\n[mods]\nkaiserreich = {{ workshop = 1 }}\n"),
        );
        write(tmp.path(), "src/main.march", &text);
        let mut ws = Workspace::open(tmp.path(), pack()).unwrap();
        ws.set_game_source(march_driver::GameSource::Install(None));
        let t = Instant::now();
        ws.request_check();
        let snap = current_fast(&ws);
        worst = worst.max(t.elapsed());
        let errors: Vec<_> = snap
            .diagnostics
            .iter()
            .filter(|(_, d)| d.severity == Severity::Error)
            .collect();
        assert!(errors.is_empty(), "{}: {errors:?}", p.display());
        assert!(snap.output.is_some());
        // An edit and a re-check.
        ws.apply(EditOp::ReplaceText {
            file: main_file(),
            start: 0,
            end: 0,
            text: "// edited\n".into(),
        })
        .unwrap();
        let t = Instant::now();
        ws.request_check();
        current_fast(&ws);
        worst = worst.max(t.elapsed());
    }
    eprintln!("slowest check of a valid example: {worst:?}");
}

/// A large mod (500 focuses, 300 events): requesting a check returns at
/// once; the latency is printed.
#[test]
fn check_large_project_latency() {
    let mut tree = String::from("focusTree Big for BEL {\n");
    for i in 0..500 {
        let req = if i == 0 {
            String::new()
        } else {
            format!(" requires (F{})", i - 1)
        };
        tree.push_str(&format!(
            "    focus F{i}{req} {{\n        name = \"Focus {i}\"\n        time = 70 days\n        reward {{ politicalPower += {i} }}\n    }}\n"
        ));
    }
    tree.push_str("}\n");
    let mut events = String::new();
    for i in 0..300 {
        events.push_str(&format!(
            "event E{i} for Country BEL {{\n    title = \"E{i}\"\n    desc = \"D\"\n    option \"OK\" {{ stability += 1% }}\n}}\n"
        ));
    }
    let (_tmp, mut ws) = project(&[("src/tree.march", &tree), ("src/events.march", &events)]);
    let t = Instant::now();
    ws.request_check();
    let queued = t.elapsed();
    let snap = current_fast(&ws);
    let first = t.elapsed();
    let errors: Vec<_> = snap
        .diagnostics
        .iter()
        .filter(|(_, d)| d.severity == Severity::Error)
        .collect();
    assert!(errors.is_empty(), "{:?}", &errors[..errors.len().min(3)]);
    ws.apply(EditOp::SetField {
        decl: path("src/tree.march", &[("focusTree", "Big"), ("focus", "F250")]),
        field: "time".into(),
        value: Some("35 days".into()),
    })
    .unwrap();
    let t = Instant::now();
    ws.request_check();
    let queued2 = t.elapsed();
    current_fast(&ws);
    eprintln!(
        "large project: request {queued:?}, first check {first:?}, after an edit {:?}",
        t.elapsed()
    );
    assert!(queued < Duration::from_millis(50), "{queued:?}");
    assert!(queued2 < Duration::from_millis(50), "{queued2:?}");
}

#[test]
fn snapshot_carries_game_data_and_pack_for_queries() {
    let src = "event E for Country BEL {\n    title = \"T\"\n    option \"O\" {\n        for (s in states where (s.id < 3)) { s.infrastructure += 1 }\n    }\n}\n";
    let (_tmp, mut ws) = single(src);
    ws.request_check();
    let snap = current(&ws);
    let game = snap.game.clone().expect("game data");
    let pack = snap.pack.clone().expect("pack");
    // No install in tests: degraded mode, nothing to keep.
    let q = march_sema::filter::GameQuery::new(&game, pack.as_ref());
    assert_eq!(q.filter("states", "s", "s.id < 3"), Ok(Vec::new()));
    // The build's loop is recorded for previews.
    let out = snap.output.as_ref().unwrap();
    assert_eq!(out.symbols.filters.len(), 1, "{:?}", out.symbols.filters);
    assert_eq!(out.symbols.filters[0].kind.as_deref(), Some("State"));
}
