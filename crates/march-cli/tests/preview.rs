//! `march preview`: checks the project and renders its focus trees.
use std::path::Path;
use std::process::{Command, Output};

fn march(cwd: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_march"))
        .current_dir(cwd)
        .args(args)
        .env("NO_COLOR", "1")
        .env("MARCH_CACHE_DIR", cwd.join(".cache"))
        .env("MARCH_GAME_DIR", cwd.join(".no-game"))
        .output()
        .expect("run march")
}

#[test]
fn preview_renders_the_focus_tree() {
    let tmp = tempfile::tempdir().unwrap();
    assert!(march(tmp.path(), &["new", "m"]).status.success());
    let dir = tmp.path().join("m");
    let example = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/valid/focus_tree_basic.march");
    std::fs::copy(example, dir.join("src/main.march")).unwrap();
    let out = march(&dir, &["preview", "--out", "tree.html"]);
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{err}");
    let html = std::fs::read_to_string(dir.join("tree.html")).unwrap();
    for label in [
        "Industrial Effort",
        "Build Factories",
        "Armed Neutrality",
        "Seek Allies",
        "Fortify the Border",
    ] {
        assert!(html.contains(label), "{label} missing");
    }
    assert!(!dir.join("target").exists(), "preview builds nothing");
}

#[test]
fn preview_without_a_focus_tree_or_with_errors_fails() {
    let tmp = tempfile::tempdir().unwrap();
    assert!(march(tmp.path(), &["new", "m"]).status.success());
    let dir = tmp.path().join("m");
    let out = march(&dir, &["preview", "--out", "tree.html"]);
    assert_eq!(out.status.code(), Some(1));
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("nothing to preview"), "{err}");

    std::fs::write(dir.join("src/main.march"), "frobnicate X {}\n").unwrap();
    let out = march(&dir, &["preview", "--out", "tree.html"]);
    assert_eq!(out.status.code(), Some(1));
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("E0601"), "{err}");
    assert!(!dir.join("tree.html").exists());
}

#[test]
fn preview_outside_a_project_is_an_error() {
    let tmp = tempfile::tempdir().unwrap();
    let out = march(tmp.path(), &["preview"]);
    assert_eq!(out.status.code(), Some(1));
}
