//! Check latency on the showcase mod (`showcase/`) with the installed
//! game (detected, or `MARCH_GAME_DIR`) and its synced pack data
//! (`MARCH_CACHE_DIR` or the user cache). Prints numbers; run with
//! `cargo test --release -p march-edit --test showcase_latency -- --ignored --nocapture`.

mod common;

use common::*;
use march_diagnostics::Severity;
use march_edit::{EditOp, Workspace};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

fn showcase() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../showcase")
}

fn checked(ws: &Workspace) {
    let end = Instant::now() + Duration::from_secs(120);
    while !ws.check_is_current() {
        assert!(Instant::now() < end, "check did not finish");
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
#[ignore]
fn showcase_check_latency() {
    let mut ws = Workspace::open(&showcase(), pack()).unwrap();
    let t = Instant::now();
    ws.request_check();
    checked(&ws);
    let first = t.elapsed();
    let snap = ws.latest_check().unwrap();
    let errors = snap
        .diagnostics
        .iter()
        .filter(|(_, d)| d.severity == Severity::Error)
        .count();
    let file = PathBuf::from("src/common.march");
    let mut times = Vec::new();
    for _ in 0..3 {
        ws.apply(EditOp::ReplaceText {
            file: file.clone(),
            start: 0,
            end: 0,
            text: "// edited\n".into(),
        })
        .unwrap();
        let t = Instant::now();
        ws.request_check();
        checked(&ws);
        times.push(t.elapsed());
    }
    eprintln!(
        "showcase: first check {first:?} ({errors} errors), after an edit {:?}",
        times.iter().min().unwrap()
    );
}
