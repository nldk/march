mod common;

use common::*;
use march_build::tools::{Formatter, run_fmt};
use march_build::watch::{is_relevant, watch};
use march_diagnostics::{Diagnostic, FileId};
use std::fs;
use std::sync::mpsc;
use std::time::Duration;

struct Upper;

impl Formatter for Upper {
    fn format(&self, _file: FileId, source: &str) -> Result<String, Vec<Diagnostic>> {
        Ok(source.to_uppercase())
    }
}

#[test]
fn fmt_rewrites_changed_own_files() {
    let tmp = tempfile::tempdir().unwrap();
    let p = project(
        tmp.path(),
        &[("src/a.march", "abc"), ("src/b.march", "DONE")],
    );
    let report = run_fmt(&p, &Upper, true).unwrap();
    assert_eq!(report.changed, [tmp.path().join("src/a.march")]);
    assert_eq!(
        fs::read_to_string(tmp.path().join("src/a.march")).unwrap(),
        "abc",
        "check mode writes nothing"
    );

    run_fmt(&p, &Upper, false).unwrap();
    assert_eq!(
        fs::read_to_string(tmp.path().join("src/a.march")).unwrap(),
        "ABC"
    );
}

#[test]
fn watch_filter_ignores_output() {
    let root = std::path::Path::new("/p");
    assert!(is_relevant(root, &[], &root.join("src/a.march")));
    assert!(is_relevant(root, &[], &root.join("icons/x.png")));
    assert!(is_relevant(root, &[], &root.join("mod.toml")));
    assert!(!is_relevant(root, &[], &root.join("target/default/x.txt")));
    assert!(!is_relevant(root, &[], &root.join("march.lock")));
    assert!(!is_relevant(root, &[], &root.join("march.ids.toml")));
    let lib = std::path::Path::new("/lib");
    assert!(is_relevant(
        root,
        &[lib.to_owned()],
        &lib.join("src/x.march")
    ));
    assert!(!is_relevant(
        root,
        &[lib.to_owned()],
        &lib.join(".git/index")
    ));
}

#[test]
fn watch_reports_a_source_change() {
    let tmp = tempfile::tempdir().unwrap();
    project(tmp.path(), &[("src/a.march", "1")]);
    let root = tmp.path().to_owned();
    let (tx, rx) = mpsc::channel();
    let watched = root.clone();
    std::thread::spawn(move || {
        watch(&watched, &[], Duration::from_millis(100), |paths| {
            tx.send(paths.to_vec()).unwrap();
            false
        })
        .unwrap();
    });
    std::thread::sleep(Duration::from_millis(300));
    write(&root, "target/x.txt", "ignored");
    write(&root, "src/a.march", "2");
    let paths = rx
        .recv_timeout(Duration::from_secs(10))
        .expect("a change event");
    assert!(
        paths.iter().any(|p| p.ends_with("src/a.march")),
        "{paths:?}"
    );
    assert!(!paths.iter().any(|p| p.ends_with("target/x.txt")));
}
