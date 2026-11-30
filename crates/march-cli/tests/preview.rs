//! `march preview`: until the type checker hands over typed IR, the command
//! says so and writes nothing.
use std::path::Path;
use std::process::{Command, Output};

fn march(cwd: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_march"))
        .current_dir(cwd)
        .args(args)
        .env("NO_COLOR", "1")
        .env("MARCH_CACHE_DIR", cwd.join(".cache"))
        .output()
        .expect("run march")
}

#[test]
fn preview_needs_the_type_checker() {
    let tmp = tempfile::tempdir().unwrap();
    assert!(march(tmp.path(), &["new", "m"]).status.success());
    let dir = tmp.path().join("m");
    let out = march(&dir, &["preview", "--out", "tree.html"]);
    assert_eq!(out.status.code(), Some(1));
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("needs the type checker"), "{err}");
    assert!(!dir.join("tree.html").exists());
    assert!(!dir.join("target").exists());
}

#[test]
fn preview_outside_a_project_is_an_error() {
    let tmp = tempfile::tempdir().unwrap();
    let out = march(tmp.path(), &["preview"]);
    assert_eq!(out.status.code(), Some(1));
}
