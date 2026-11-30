//! `march loc export / import / report` through the binary. The compile
//! stage is the placeholder, so the default-language text comes from a
//! localisation file passed with `--source`.

use march_assets::loc_csv::{Translation, read_csv, write_csv};
use march_diagnostics::FileId;
use std::fs;
use std::path::Path;
use std::process::{Command, Output};

fn march(cwd: &Path, args: &[&str]) -> Output {
    let no_game = cwd.join("no-game");
    fs::create_dir_all(&no_game).unwrap();
    Command::new(env!("CARGO_BIN_EXE_march"))
        .current_dir(cwd)
        .args(args)
        .env("NO_COLOR", "1")
        .env("MARCH_CACHE_DIR", cwd.join(".cache"))
        .env("MARCH_GAME_DIR", no_game)
        .output()
        .expect("run march")
}

fn stderr(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

fn stdout(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}

const ENGLISH: &str = "\u{feff}l_english:\n m.a:0 \"Hello\"\n m.b:0 \"World\"\n";

fn setup() -> (tempfile::TempDir, std::path::PathBuf) {
    let tmp = tempfile::tempdir().unwrap();
    assert!(march(tmp.path(), &["new", "m"]).status.success());
    let dir = tmp.path().join("m");
    let manifest = dir.join("mod.toml");
    let text = fs::read_to_string(&manifest).unwrap();
    fs::write(
        &manifest,
        format!("{text}\n[localisation]\nlanguages = [\"french\", \"german\"]\n"),
    )
    .unwrap();
    fs::write(dir.join("english.yml"), ENGLISH).unwrap();
    (tmp, dir)
}

#[test]
fn export_import_report_round_trip() {
    let (_tmp, dir) = setup();
    let out = march(&dir, &["loc", "export", "--source", "english.yml"]);
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(
        stdout(&out).contains("loc/translations.csv"),
        "{}",
        stdout(&out)
    );
    let table_path = dir.join("loc/translations.csv");
    let (mut table, diags) = read_csv(&fs::read(&table_path).unwrap(), FileId(0));
    assert!(diags.is_empty());
    assert_eq!(table.languages, ["french", "german"]);
    assert_eq!(table.rows.len(), 2);

    // A translator fills in French for one text and sends the file back.
    table.rows[0].translations.insert(
        "french".into(),
        Translation {
            text: "Bonjour".into(),
            source_hash: None,
        },
    );
    let returned = dir.join("returned.csv");
    fs::write(&returned, write_csv(&table)).unwrap();
    let out = march(&dir, &["loc", "import", "returned.csv"]);
    assert!(out.status.success(), "{}", stderr(&out));
    let (merged, _) = read_csv(&fs::read(&table_path).unwrap(), FileId(0));
    assert_eq!(merged.rows[0].translations["french"].text, "Bonjour");
    assert!(merged.rows[0].translations["french"].source_hash.is_some());

    let out = march(&dir, &["loc", "report", "--source", "english.yml"]);
    assert!(out.status.success(), "{}", stderr(&out));
    let text = stdout(&out);
    assert!(text.contains("french: 1 of 2 translated"), "{text}");
    assert!(text.contains("german: 0 of 2 translated"), "{text}");
    let err = stderr(&out);
    assert!(err.contains("warning[W1003]"), "{err}");
    assert!(err.contains("--> loc/translations.csv"), "{err}");
}

#[test]
fn export_to_another_file() {
    let (_tmp, dir) = setup();
    let out = march(
        &dir,
        &["loc", "export", "--source", "english.yml", "-o", "out.csv"],
    );
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(dir.join("out.csv").is_file());
    assert!(!dir.join("loc/translations.csv").exists());
}

#[test]
fn without_source_the_compiler_is_needed() {
    let (_tmp, dir) = setup();
    let out = march(&dir, &["loc", "export"]);
    assert_eq!(out.status.code(), Some(1));
    assert!(stderr(&out).contains("E0906"), "{}", stderr(&out));
    assert!(!dir.join("loc/translations.csv").exists());
}

#[test]
fn import_of_a_bad_file_is_an_error_pointing_at_it() {
    let (_tmp, dir) = setup();
    fs::write(dir.join("bad.csv"), "nope\n").unwrap();
    let out = march(&dir, &["loc", "import", "bad.csv"]);
    assert_eq!(out.status.code(), Some(1));
    let err = stderr(&out);
    assert!(
        err.contains("error[E1005]") && err.contains("bad.csv"),
        "{err}"
    );
}
