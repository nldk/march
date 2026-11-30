//! The example corpus (`examples/`) against the parser.

use std::path::PathBuf;

use march_diagnostics::{FileId, Severity};

fn examples(dir: &str) -> Vec<(String, String)> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples")
        .join(dir);
    let mut out: Vec<(String, String)> = std::fs::read_dir(&root)
        .unwrap_or_else(|e| panic!("{}: {e}", root.display()))
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|x| x == "march"))
        .map(|p| {
            let name = p.file_stem().unwrap().to_string_lossy().into_owned();
            (name, std::fs::read_to_string(&p).unwrap())
        })
        .collect();
    out.sort();
    assert!(!out.is_empty());
    out
}

fn error_codes(src: &str) -> Vec<&'static str> {
    march_syntax::parse(FileId(0), src)
        .1
        .iter()
        .filter(|d| d.severity == Severity::Error)
        .map(|d| d.code)
        .collect()
}

#[test]
fn valid_examples_parse_without_errors() {
    for (name, src) in examples("valid") {
        let (_, diags) = march_syntax::parse(FileId(0), &src);
        assert!(diags.is_empty(), "{name}: {diags:#?}");
    }
}

#[test]
fn crlf_bom_example_really_has_crlf_and_bom() {
    let src = examples("valid")
        .into_iter()
        .find(|(n, _)| n == "crlf_bom")
        .unwrap()
        .1;
    assert!(src.starts_with('\u{feff}'));
    assert!(src.contains("\r\n"));
}

#[test]
fn invalid_examples_parse_or_fail_as_expected() {
    for (name, src) in examples("invalid") {
        let codes = error_codes(&src);
        match name.as_str() {
            "unterminated_raw_block" => assert!(codes.contains(&"E0101"), "{name}: {codes:?}"),
            "missing_semicolon_ambiguity" => assert_eq!(codes, vec!["E0103"], "{name}"),
            // Type-checker errors (track B): must parse cleanly.
            _ => assert!(codes.is_empty(), "{name}: {codes:?}"),
        }
    }
}

#[test]
fn snapshots() {
    let all = examples("valid");
    for name in [
        "event_conditions",
        "focus_tree_basic",
        "class_branch",
        "raw_paradox",
        "extern_and_if",
        "crlf_bom",
        "functions",
        "extend_country",
        "comptime_loop",
        "attributes",
    ] {
        let src = &all.iter().find(|(n, _)| n == name).unwrap().1;
        let (file, _) = march_syntax::parse(FileId(0), src);
        insta::assert_json_snapshot!(name, file);
    }
}
