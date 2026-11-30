use march_build::render::{render, render_all};
use march_build::source::{Origin, SourceDb};
use march_diagnostics::{Diagnostic, Span};
use std::path::PathBuf;

fn db() -> (SourceDb, march_diagnostics::FileId) {
    let mut db = SourceDb::default();
    db.add(
        "mod.toml",
        PathBuf::from("/p/mod.toml"),
        "[mod]\n".into(),
        Origin::Manifest,
    );
    let text = "effect f() {\n\tstability += 5\n    let x = 1\n}\n";
    let id = db.add(
        "src/main.march",
        PathBuf::from("/p/src/main.march"),
        text.into(),
        Origin::Own,
    );
    (db, id)
}

#[test]
fn renders_error_with_snippet_labels_and_help() {
    let (db, id) = db();
    // `stability` on line 2 (after a tab), `5` as primary.
    let d = Diagnostic::error("E0303", "unit mismatch", Span::new(id, 27, 28))
        .with_label(Span::new(id, 14, 23), "this is a percentage")
        .with_help("write `5%`");
    let mut d = d;
    d.primary.message = "plain number".into();
    insta::assert_snapshot!(render(&d, &db, false));
}

#[test]
fn renders_warning_on_other_line() {
    let (db, id) = db();
    let d = Diagnostic::warning("W0901", "unused", Span::new(id, 33, 38));
    insta::assert_snapshot!(render(&d, &db, false));
}

#[test]
fn colour_uses_ansi_only_when_asked() {
    let (db, id) = db();
    let d = Diagnostic::error("E0303", "unit mismatch", Span::new(id, 27, 28));
    assert!(!render(&d, &db, false).contains('\x1b'));
    assert!(render(&d, &db, true).contains("\x1b[1;31merror"));
}

#[test]
fn render_all_sums_up() {
    let (db, id) = db();
    let ds = vec![
        Diagnostic::error("E0303", "a", Span::new(id, 27, 28)),
        Diagnostic::warning("W0901", "b", Span::new(id, 27, 28)),
    ];
    let out = render_all(&ds, &db, false);
    assert!(out.ends_with("1 error, 1 warning\n"), "{out}");
}

#[test]
fn span_in_unknown_file_still_renders_message() {
    let (db, _) = db();
    let d = Diagnostic::error(
        "E0901",
        "broken",
        Span::new(march_diagnostics::FileId(99), 0, 0),
    );
    assert!(render(&d, &db, false).starts_with("error[E0901]: broken\n"));
}

#[test]
fn files_without_text_show_only_their_location() {
    let mut db = SourceDb::default();
    let id = db.add(
        "icons/a.png",
        PathBuf::from("/p/icons/a.png"),
        String::new(),
        Origin::Manifest,
    );
    let d = Diagnostic::error("E1001", "not a PNG", Span::new(id, 0, 0)).with_help("re-export it");
    assert_eq!(
        render(&d, &db, false),
        "error[E1001]: not a PNG\n --> icons/a.png\n  = help: re-export it\n"
    );
}
