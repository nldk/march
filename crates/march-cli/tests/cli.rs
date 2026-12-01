//! End-to-end runs of the `march` binary. `MARCH_GAME_DIR` points at a
//! folder that is not a game install, so no test depends on the real game.
use std::fs;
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
fn new_project_is_formatted_and_builds_without_warnings() {
    let tmp = tempfile::tempdir().unwrap();
    assert!(march(tmp.path(), &["new", "m"]).status.success());
    let dir = tmp.path().join("m");
    let out = march(&dir, &["fmt", "--check"]);
    assert!(out.status.success(), "{}{}", stdout(&out), stderr(&out));
    // Only the warning that there is no game install in this test.
    let out = march(&dir, &["build", "--game-dir", "."]);
    assert!(out.status.success(), "{}", stderr(&out));
    let warnings: Vec<String> = stderr(&out)
        .lines()
        .filter(|l| l.starts_with("warning["))
        .map(str::to_owned)
        .collect();
    assert!(
        warnings.iter().all(|w| w.starts_with("warning[W0903]")),
        "{warnings:?}"
    );
}

#[test]
fn build_with_errors_writes_nothing() {
    let tmp = tempfile::tempdir().unwrap();
    assert!(march(tmp.path(), &["new", "m"]).status.success());
    let dir = tmp.path().join("m");
    fs::write(
        dir.join("src/main.march"),
        "event E for Country {\n    title = \"E\"\n    option \"x\" { stability += 5 }\n}\n",
    )
    .unwrap();
    for cmd in [&["build"][..], &["check"], &["build", "--debug"]] {
        let out = march(&dir.join("src"), cmd);
        assert_eq!(out.status.code(), Some(1), "{cmd:?}");
        let err = stderr(&out);
        assert!(err.contains("error[E0303]"), "{err}");
        assert!(err.contains("--> src/main.march:3:"), "{err}");
        assert!(!err.contains('\x1b'), "NO_COLOR is honoured");
    }
    assert!(!dir.join("target").exists());
}

#[test]
fn install_with_errors_touches_no_mod_folder() {
    let tmp = tempfile::tempdir().unwrap();
    assert!(march(tmp.path(), &["new", "m"]).status.success());
    fs::write(tmp.path().join("m/src/main.march"), "frobnicate X {}\n").unwrap();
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
    // `file:///C:/…` on Windows, which a plain `file://` + path is not.
    let uri = lsp_types::Url::from_file_path(&main).unwrap();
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

fn put(root: &Path, rel: &str, text: &str) {
    let path = root.join(rel);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn stdout(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}

#[test]
fn check_conflicts_reports_other_mods() {
    let tmp = tempfile::tempdir().unwrap();
    assert!(march(tmp.path(), &["new", "m"]).status.success());
    let dir = tmp.path().join("m");
    let game = tmp.path().join("game");
    fs::create_dir_all(&game).unwrap();
    let mods = tmp.path().join("mods");
    let args = [
        "check",
        "--conflicts",
        "--mod-dir",
        mods.to_str().unwrap(),
        "--game-dir",
        game.to_str().unwrap(),
    ];

    let out = march(&dir, &args);
    assert_eq!(out.status.code(), Some(1));
    assert!(stderr(&out).contains("march build"), "{}", stderr(&out));

    // the last build (the compiler is not wired in yet, so written by hand)
    let built = dir.join("target/default/m");
    put(&built, "descriptor.mod", "name=\"m\"\n");
    put(
        &built,
        "events/m_events.txt",
        "add_namespace = m\ncountry_event = { id = m.1 }\n",
    );
    // our own installed copy is not a conflict
    put(&mods, "m.mod", "name=\"m\"\npath=\"mods/m\"\n");
    put(
        &mods,
        "m/events/m_events.txt",
        "country_event = { id = m.1 }\n",
    );
    // another mod: same file, same event id elsewhere, one broken file
    let other = tmp.path().join("other");
    let other_value = other.to_string_lossy().replace('\\', "/");
    put(
        &mods,
        "other.mod",
        &format!("name=\"Other Mod\"\npath=\"{other_value}\"\n"),
    );
    put(&other, "descriptor.mod", "name=\"Other Mod\"\n");
    put(&other, "events/m_events.txt", "\n");
    put(&other, "events/other.txt", "country_event = { id = m.1 }\n");
    put(&other, "events/broken.txt", "country_event = { id = o.1\n");

    let out = march(&dir, &args);
    let err = stderr(&out);
    assert!(out.status.success(), "{err}");
    assert!(
        err.contains("warning[W1110]: `events/m_events.txt` is also written by mod `Other Mod`"),
        "{err}"
    );
    assert!(err.contains("warning[W1111]: event `m.1`"), "{err}");
    assert!(
        err.contains("warning[W1114]") && err.contains("events/broken.txt"),
        "{err}"
    );
    assert!(err.contains("3 warnings"), "{err}");
    assert!(!err.contains("mod `m`"), "own install: {err}");
}

#[test]
fn log_translates_error_log_lines() {
    let tmp = tempfile::tempdir().unwrap();
    assert!(march(tmp.path(), &["new", "m"]).status.success());
    let dir = tmp.path().join("m");
    let log = tmp.path().join("error.log");
    put(
        tmp.path(),
        "error.log",
        "[10:00:00][1936.01.01.12]: events/m_events.txt:2: Unknown effect-type: foo\n\
         [10:00:00][1936.01.01.12]: events/vanilla.txt:2: not ours\n",
    );
    let args = ["log", "--log", log.to_str().unwrap()];
    let out = march(&dir, &args);
    assert_eq!(out.status.code(), Some(1), "nothing built yet");

    let target = dir.join("target/default");
    put(
        &target,
        "m/events/m_events.txt",
        "add_namespace = m\ncountry_event = { }\n",
    );
    put(
        &target,
        "m.marchmap.json",
        r#"{ "entries": [ { "out_file": "events/m_events.txt", "out_line": 2, "src_file": "src/main.march", "src_start": 0, "src_end": 5 } ] }"#,
    );
    let out = march(&dir, &args);
    let err = stderr(&out);
    assert!(out.status.success(), "{err}");
    assert!(
        err.contains("warning[W1120]: Unknown effect-type: foo"),
        "{err}"
    );
    assert!(err.contains("--> src/main.march:1:1"), "{err}");
    assert!(err.contains("events/m_events.txt line 2"), "{err}");
    assert!(!err.contains("not ours"), "{err}");
    assert!(stdout(&out).contains("1 entry"), "{}", stdout(&out));

    let missing = march(
        &dir,
        &[
            "log",
            "--log",
            tmp.path().join("nope.log").to_str().unwrap(),
        ],
    );
    assert_eq!(missing.status.code(), Some(1));
}

#[test]
fn test_results_report_the_latest_run() {
    let tmp = tempfile::tempdir().unwrap();
    assert!(march(tmp.path(), &["new", "m"]).status.success());
    let dir = tmp.path().join("m");
    let log = tmp.path().join("game.log");
    let args = ["test", "--results", "--log", log.to_str().unwrap()];

    let out = march(&dir, &args);
    assert_eq!(out.status.code(), Some(1));
    assert!(
        stderr(&out).contains("run `march test` first"),
        "{}",
        stderr(&out)
    );

    // the last debug build's index (the compiler is not wired in yet)
    put(
        &dir,
        "target/default/m.tests.json",
        r#"{ "run_id": "r1", "runner_id": "m_tests.1", "command": "event m_tests.1",
             "tests": [
               { "id": "m__A", "name": "Belgium gets factories",
                 "at": { "file": "src/main.march", "line": 3, "column": 1 },
                 "expects": [ { "file": "src/main.march", "line": 5, "column": 5 },
                              { "file": "src/main.march", "line": 6, "column": 5 } ] }
             ] }"#,
    );
    put(tmp.path(), "game.log", "[10:00:00][1936.01.01.12]: hello\n");
    let out = march(&dir, &args);
    assert_eq!(out.status.code(), Some(1), "nothing ran");
    let text = stdout(&out);
    assert!(text.contains("No test run found"), "{text}");
    assert!(text.contains("event m_tests.1"), "{text}");

    put(
        tmp.path(),
        "game.log",
        "[10:00:00][1936.01.01.12]: MARCH_TEST BEGIN r1\n\
         [10:00:00][1936.01.01.12]: MARCH_TEST m__A 1 PASS\n\
         [10:00:00][1936.01.01.12]: MARCH_TEST m__A 2 FAIL\n\
         [10:00:00][1936.01.01.12]: MARCH_TEST END r1\n",
    );
    let out = march(&dir, &args);
    assert_eq!(out.status.code(), Some(1), "a failure");
    let text = stdout(&out);
    assert!(
        text.contains("FAIL     Belgium gets factories  (src/main.march:3:1)"),
        "{text}"
    );
    assert!(
        text.contains("expect 2 failed  (src/main.march:6:5)"),
        "{text}"
    );
    assert!(
        text.contains("1 tests: 0 passed, 1 failed, 0 not run"),
        "{text}"
    );

    put(
        tmp.path(),
        "game.log",
        "[10:00:00][1936.01.01.12]: MARCH_TEST BEGIN r1\n\
         [10:00:00][1936.01.01.12]: MARCH_TEST m__A 1 PASS\n\
         [10:00:00][1936.01.01.12]: MARCH_TEST m__A 2 PASS\n\
         [10:00:00][1936.01.01.12]: MARCH_TEST END r1\n",
    );
    let out = march(&dir, &args);
    assert!(out.status.success(), "{}", stdout(&out));
    assert!(stdout(&out).contains("1 passed"), "{}", stdout(&out));
}

#[test]
fn outside_a_project_is_a_clear_error() {
    let tmp = tempfile::tempdir().unwrap();
    let out = march(tmp.path(), &["build"]);
    assert_eq!(out.status.code(), Some(1));
    assert!(stderr(&out).contains("no mod.toml"), "{}", stderr(&out));
}

/// Every option of every command has a help line.
#[test]
fn every_flag_has_help_text() {
    let tmp = tempfile::tempdir().unwrap();
    let help = |args: &[&str]| {
        let mut a = args.to_vec();
        a.push("--help");
        stdout(&march(tmp.path(), &a))
    };
    let commands = |text: &str| -> Vec<String> {
        text.lines()
            .skip_while(|l| !l.starts_with("Commands:"))
            .skip(1)
            .take_while(|l| l.starts_with("  "))
            .filter_map(|l| l.split_whitespace().next().map(str::to_owned))
            .filter(|c| c != "help")
            .collect()
    };
    let mut missing = Vec::new();
    let mut paths: Vec<Vec<String>> = Vec::new();
    for c in commands(&help(&[])) {
        for n in commands(&help(&[&c])) {
            paths.push(vec![c.clone(), n]);
        }
        paths.push(vec![c]);
    }
    assert!(paths.len() > 10, "{paths:?}");
    for path in paths {
        let args: Vec<&str> = path.iter().map(String::as_str).collect();
        let text = help(&args);
        for line in text
            .lines()
            .skip_while(|l| !l.starts_with("Options:"))
            .skip(1)
        {
            let t = line.trim();
            if !t.starts_with('-') {
                continue;
            }
            // "-C, --project <DIR>  Project folder …": two spaces before the help.
            if !t.contains("  ") {
                missing.push(format!("march {}: {t}", args.join(" ")));
            }
        }
    }
    assert!(
        missing.is_empty(),
        "flags without help:\n{}",
        missing.join("\n")
    );
}

/// VS Code's language client (TransportKind.stdio), Neovim and Helix start
/// servers as `<cmd> --stdio`; the server must accept it.
#[test]
fn lsp_accepts_the_stdio_flag_editors_pass() {
    use std::io::Write;
    use std::process::Stdio;
    let tmp = tempfile::tempdir().unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_march"))
        .args(["lsp", "--stdio"])
        .current_dir(tmp.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("run march lsp --stdio");
    let input = [
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"capabilities":{}}}"#,
        r#"{"jsonrpc":"2.0","method":"initialized","params":{}}"#,
        r#"{"jsonrpc":"2.0","id":2,"method":"shutdown"}"#,
        r#"{"jsonrpc":"2.0","method":"exit"}"#,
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
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(String::from_utf8_lossy(&out.stdout).contains("capabilities"));
}

/// `march studio DIR` starts the Studio program with the folder (absolute).
#[cfg(unix)]
#[test]
fn studio_launches_the_studio_program() {
    use std::os::unix::fs::PermissionsExt;
    let tmp = tempfile::tempdir().unwrap();
    let args_file = tmp.path().join("args.txt");
    let fake = tmp.path().join("fake-studio");
    fs::write(
        &fake,
        format!("#!/bin/sh\necho \"$@\" > '{}'\n", args_file.display()),
    )
    .unwrap();
    fs::set_permissions(&fake, fs::Permissions::from_mode(0o755)).unwrap();
    fs::create_dir(tmp.path().join("proj")).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_march"))
        .current_dir(tmp.path())
        .args(["studio", "proj"])
        .env("MARCH_STUDIO", &fake)
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    let start = std::time::Instant::now();
    while !args_file.is_file() || fs::read_to_string(&args_file).unwrap().is_empty() {
        assert!(start.elapsed().as_secs() < 10, "the studio was not started");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let args = fs::read_to_string(&args_file).unwrap();
    assert_eq!(
        args.trim(),
        tmp.path().join("proj").display().to_string(),
        "absolute folder"
    );
}

#[test]
fn studio_reports_a_missing_program() {
    let tmp = tempfile::tempdir().unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_march"))
        .current_dir(tmp.path())
        .arg("studio")
        .env("MARCH_STUDIO", tmp.path().join("no-such-studio"))
        .output()
        .unwrap();
    assert!(!out.status.success());
    let err = stderr(&out);
    assert!(
        err.contains("not installed") && err.contains("no-such-studio"),
        "{err}"
    );
}
