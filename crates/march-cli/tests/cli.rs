//! End-to-end runs of the `march` binary. The compile stage is the
//! placeholder until tracks A–C land, so builds stop with E0906.
use std::fs;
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

fn stderr(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

#[test]
fn new_creates_a_project_that_parses() {
    let tmp = tempfile::tempdir().unwrap();
    let out = march(tmp.path(), &["new", "Belgium Rework"]);
    assert!(out.status.success(), "{}", stderr(&out));
    let dir = tmp.path().join("Belgium Rework");
    let m =
        march_project::Manifest::parse(&fs::read_to_string(dir.join("mod.toml")).unwrap()).unwrap();
    assert_eq!(m.r#mod.id, "belgium_rework");
    assert!(
        !fs::read_to_string(dir.join("src/main.march"))
            .unwrap()
            .is_empty()
    );
    assert!(dir.join("icons").is_dir());

    let again = march(tmp.path(), &["new", "Belgium Rework"]);
    assert!(!again.status.success());
    assert!(stderr(&again).contains("not empty"), "{}", stderr(&again));
}

#[test]
fn build_reports_that_the_compiler_is_missing_and_writes_nothing() {
    let tmp = tempfile::tempdir().unwrap();
    assert!(march(tmp.path(), &["new", "m"]).status.success());
    let dir = tmp.path().join("m");
    for cmd in [&["build"][..], &["check"], &["build", "--debug"]] {
        let out = march(&dir.join("src"), cmd);
        assert_eq!(out.status.code(), Some(1), "{cmd:?}");
        let err = stderr(&out);
        assert!(err.contains("error[E0906]"), "{err}");
        assert!(err.contains("--> mod.toml:1:1"), "{err}");
        assert!(!err.contains('\x1b'), "NO_COLOR is honoured");
    }
    assert!(!dir.join("target").exists());
}

#[test]
fn install_with_errors_touches_no_mod_folder() {
    let tmp = tempfile::tempdir().unwrap();
    assert!(march(tmp.path(), &["new", "m"]).status.success());
    let mods = tmp.path().join("mods");
    let out = march(
        &tmp.path().join("m"),
        &["install", "--mod-dir", mods.to_str().unwrap()],
    );
    assert_eq!(out.status.code(), Some(1));
    assert!(!mods.exists());
}

#[test]
fn unknown_variant_and_with_are_errors() {
    let tmp = tempfile::tempdir().unwrap();
    assert!(march(tmp.path(), &["new", "m"]).status.success());
    let dir = tmp.path().join("m");
    let out = march(&dir, &["build", "--variant", "nope"]);
    assert!(stderr(&out).contains("E0903"), "{}", stderr(&out));
    let out = march(&dir, &["build", "--with", "nope"]);
    assert!(stderr(&out).contains("E0903"), "{}", stderr(&out));
    let out = march(&dir, &["build", "--with", "a", "--variant", "b"]);
    assert_eq!(out.status.code(), Some(2), "clap rejects the combination");
}

#[test]
fn fmt_and_lsp_say_they_are_not_available_yet() {
    let tmp = tempfile::tempdir().unwrap();
    assert!(march(tmp.path(), &["new", "m"]).status.success());
    for cmd in ["fmt", "lsp"] {
        let out = march(&tmp.path().join("m"), &[cmd]);
        assert_eq!(out.status.code(), Some(1), "{cmd}");
        assert!(
            stderr(&out).contains("not available yet"),
            "{}",
            stderr(&out)
        );
    }
}

#[test]
fn outside_a_project_is_a_clear_error() {
    let tmp = tempfile::tempdir().unwrap();
    let out = march(tmp.path(), &["build"]);
    assert_eq!(out.status.code(), Some(1));
    assert!(stderr(&out).contains("no mod.toml"), "{}", stderr(&out));
}
