//! When the server checks: once per project per burst of changes, on a
//! worker thread, so requests are answered while a check runs.
mod common;

use common::*;
use march_diagnostics::Diagnostic;
use march_gamepack::GamePack;
use march_lsp::{Config, ParsedFile, Semantics};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

/// Counts checks of project files in `COUNT`.
struct Counting(&'static AtomicUsize);

impl Semantics for Counting {
    fn check(&mut self, files: &[ParsedFile<'_>], _: Option<&dyn GamePack>) -> Vec<Diagnostic> {
        if files.iter().any(|f| f.text.contains("SLOW")) {
            std::thread::sleep(Duration::from_millis(1500));
        }
        self.0.fetch_add(1, Ordering::SeqCst);
        Vec::new()
    }
}

static OPEN_ALL: AtomicUsize = AtomicUsize::new(0);
static SLOW: AtomicUsize = AtomicUsize::new(0);

fn files(n: usize) -> Vec<(String, String)> {
    (0..n)
        .map(|i| (format!("m{i}.march"), format!("effect f{i}() {{}}\n")))
        .collect()
}

#[test]
fn opening_many_files_and_typing_check_once_per_burst() {
    let files = files(10);
    let refs: Vec<(&str, &str)> = files
        .iter()
        .map(|(p, t)| (p.as_str(), t.as_str()))
        .collect();
    let tmp = project("hoi4", &refs);
    let mut c = Client::start_with(Config {
        semantics: || Box::new(Counting(&OPEN_ALL)),
        ..Config::new(HOI4)
    });
    let uris: Vec<_> = files
        .iter()
        .map(|(p, _)| uri(&tmp.path().join("src").join(p)))
        .collect();
    for (u, (_, text)) in uris.iter().zip(&files) {
        c.open(u, text);
    }
    for u in &uris {
        c.wait_diagnostics(u);
    }
    c.flush();
    assert_eq!(OPEN_ALL.load(Ordering::SeqCst), 1, "one check for 10 opens");

    for v in 2..7 {
        c.change(&uris[0], v, &format!("effect f0() {{}}\n// {v}\n"));
    }
    c.wait_diagnostics(&uris[0]);
    c.flush();
    assert_eq!(OPEN_ALL.load(Ordering::SeqCst), 2, "one check for 5 edits");
    c.shutdown();
}

#[test]
fn hover_in_another_file_is_answered_while_a_check_runs() {
    let tmp = project(
        "hoi4",
        &[
            ("a.march", "effect a() {}\n"),
            ("b.march", "effect b() {}\n"),
        ],
    );
    let a = uri(&tmp.path().join("src/a.march"));
    let b = uri(&tmp.path().join("src/b.march"));
    let mut c = Client::start_with(Config {
        semantics: || Box::new(Counting(&SLOW)),
        ..Config::new(HOI4)
    });
    c.open(&a, "effect a() {}\n");
    c.open(&b, "effect b() {}\n");
    c.wait_diagnostics(&a);
    c.wait_diagnostics(&b);
    c.change(&a, 2, "effect a() {}\n// SLOW\n");
    // Let the debounce pass so the slow check is running.
    std::thread::sleep(Duration::from_millis(400));
    let t = Instant::now();
    let hover = c.request::<lsp_types::request::HoverRequest>(lsp_types::HoverParams {
        text_document_position_params: doc_pos(&b, 0, 8),
        work_done_progress_params: Default::default(),
    });
    let waited = t.elapsed();
    assert!(hover.is_some());
    assert!(
        waited < Duration::from_millis(500),
        "hover waited {waited:?}"
    );
    c.wait_diagnostics(&a);
    c.shutdown();
}
