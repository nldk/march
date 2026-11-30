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

/// One LSP message with its `Content-Length` header.
fn lsp_frame(json: &str) -> String {
    format!("Content-Length: {}\r\n\r\n{json}", json.len())
}

#[test]
fn lsp_serves_a_session_over_stdio() {
    use std::io::Write;
    use std::process::Stdio;
    let tmp = tempfile::tempdir().unwrap();
    assert!(march(tmp.path(), &["new", "m"]).status.success());
    let main = fs::canonicalize(tmp.path().join("m/src/main.march")).unwrap();
    let uri = format!("file://{}", main.display());
    let mut child = Command::new(env!("CARGO_BIN_EXE_march"))
        .arg("lsp")
        .current_dir(tmp.path().join("m"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("run march lsp");
    let text = serde_json_string(&fs::read_to_string(&main).unwrap());
    let input = [
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"capabilities":{}}}"#
            .to_owned(),
        r#"{"jsonrpc":"2.0","method":"initialized","params":{}}"#.to_owned(),
        format!(
            r#"{{"jsonrpc":"2.0","method":"textDocument/didOpen","params":{{"textDocument":{{"uri":"{uri}","languageId":"march","version":1,"text":{text}}}}}}}"#
        ),
        format!(
            r#"{{"jsonrpc":"2.0","id":2,"method":"textDocument/completion","params":{{"textDocument":{{"uri":"{uri}"}},"position":{{"line":0,"character":0}}}}}}"#
        ),
        r#"{"jsonrpc":"2.0","id":3,"method":"shutdown"}"#.to_owned(),
        r#"{"jsonrpc":"2.0","method":"exit"}"#.to_owned(),
    ]
    .iter()
    .map(|m| lsp_frame(m))
    .collect::<String>();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(stdout.contains("documentFormattingProvider"), "{stdout}");
    assert!(
        stdout.contains("\"politicalPower\""),
        "completion uses the bundled game pack: {stdout}"
    );
}

/// `s` as a JSON string literal.
fn serde_json_string(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[test]
fn fmt_formats_project_sources() {
    let tmp = tempfile::tempdir().unwrap();
    assert!(march(tmp.path(), &["new", "m"]).status.success());
    let dir = tmp.path().join("m");
    let messy = dir.join("src/messy.march");
    std::fs::write(&messy, "effect a() {\npoliticalPower += 1\n}\n").unwrap();

    let out = march(&dir, &["fmt", "--check"]);
    assert_eq!(
        out.status.code(),
        Some(1),
        "--check fails on unformatted code"
    );
    assert_eq!(
        std::fs::read_to_string(&messy).unwrap(),
        "effect a() {\npoliticalPower += 1\n}\n"
    );

    let out = march(&dir, &["fmt"]);
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(
        std::fs::read_to_string(&messy).unwrap(),
        "effect a() {\n    politicalPower += 1\n}\n"
    );
    assert!(march(&dir, &["fmt", "--check"]).status.success());
}

#[test]
fn fmt_reports_syntax_errors_with_the_file() {
    let tmp = tempfile::tempdir().unwrap();
    assert!(march(tmp.path(), &["new", "m"]).status.success());
    let dir = tmp.path().join("m");
    std::fs::write(
        dir.join("src/bad.march"),
        "effect a() {\n    paradox { x = \"}\"\n",
    )
    .unwrap();
    let out = march(&dir, &["fmt"]);
    assert_eq!(out.status.code(), Some(1));
    let err = stderr(&out);
    assert!(err.contains("E0101") && err.contains("bad.march"), "{err}");
}

#[test]
fn outside_a_project_is_a_clear_error() {
    let tmp = tempfile::tempdir().unwrap();
    let out = march(tmp.path(), &["build"]);
    assert_eq!(out.status.code(), Some(1));
    assert!(stderr(&out).contains("no mod.toml"), "{}", stderr(&out));
}
