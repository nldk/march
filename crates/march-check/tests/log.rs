use march_check::{LogEntry, LogTarget, UNLOCATED, lookup, parse_log_line, translate_log};
use march_diagnostics::{FileId, Span};
use march_project::paths::{SourceMap, SourceMapEntry};
use std::collections::{BTreeMap, BTreeSet};

fn entry(file: &str, line: u32, message: &str) -> Option<LogEntry> {
    Some(LogEntry {
        file: file.into(),
        line,
        message: message.into(),
    })
}

#[test]
fn parses_in_file_near_line() {
    assert_eq!(
        parse_log_line(
            "[13:36:01][1936.01.01.12]: Error: \"Unknown effect-type: foo, near line: 116\" in file: \"history/countries/IRQ - Iraq.txt\" near line: 127"
        ),
        entry(
            "history/countries/IRQ - Iraq.txt",
            127,
            "Unknown effect-type: foo, near line: 116"
        )
    );
    // older engine prefix with the C++ source file
    assert_eq!(
        parse_log_line(
            "[12:00:00][persistent.cpp:44]: Error: \"Malformed token: x\" in file: \"events\\m_events.txt\" near line: 3"
        ),
        entry("events/m_events.txt", 3, "Malformed token: x")
    );
}

#[test]
fn parses_path_colon_line() {
    assert_eq!(
        parse_log_line(
            "[13:40:02][1936.01.01.12]: events/m_events.txt:12: add_political_power: Invalid Scope, supported: Country, provided: None"
        ),
        entry(
            "events/m_events.txt",
            12,
            "add_political_power: Invalid Scope, supported: Country, provided: None"
        )
    );
}

#[test]
fn parses_in_path_line_colon() {
    assert_eq!(
        parse_log_line(
            "[13:36:01][1936.01.01.12]: Invalid effect 'IRQ_x' in history/countries/IRQ - Iraq.txt line : 116"
        ),
        entry(
            "history/countries/IRQ - Iraq.txt",
            116,
            "Invalid effect 'IRQ_x'"
        )
    );
}

#[test]
fn other_lines_are_none() {
    for line in [
        "[13:35:55][no_game_date]: Entity referenced in equipment graphic database does not exist",
        "[13:44:21][1942.01.15.12]: Couldn't find texture file: 'gfx/leaders/x.dds'",
        "",
        "garbage",
    ] {
        assert_eq!(parse_log_line(line), None, "{line}");
    }
}

/// Against a real log: `MARCH_ERROR_LOG=<path> cargo test -p march-check
/// --test log -- --ignored`. Every line that names a script file and a
/// line number must parse.
#[test]
#[ignore = "needs a real error.log in MARCH_ERROR_LOG"]
fn real_error_log_lines_parse() {
    let path = std::env::var("MARCH_ERROR_LOG").expect("MARCH_ERROR_LOG");
    let bytes = std::fs::read(path).unwrap();
    let text = String::from_utf8_lossy(&bytes);
    let mut with_line = 0;
    for line in text.lines() {
        let names_file_line = [".txt:", ".txt\" near line:", ".txt line :"]
            .iter()
            .any(|m| line.contains(m));
        if names_file_line {
            with_line += 1;
            let e = parse_log_line(line).unwrap_or_else(|| panic!("unparsed: {line}"));
            assert!(e.file.ends_with(".txt") && !e.message.is_empty(), "{e:?}");
        }
    }
    assert!(with_line > 0, "no file:line entries in this log");
}

fn map() -> SourceMap {
    let e = |out_line, start, end| SourceMapEntry {
        out_file: "events/m_events.txt".into(),
        out_line,
        src_file: "src/main.march".into(),
        src_start: start,
        src_end: end,
    };
    SourceMap {
        entries: vec![e(2, 0, 50), e(5, 10, 20), e(9, 30, 40)],
    }
}

#[test]
fn lookup_takes_nearest_before() {
    let m = map();
    assert_eq!(lookup(&m, "events/m_events.txt", 6).unwrap().out_line, 5);
    assert_eq!(lookup(&m, "events/m_events.txt", 5).unwrap().out_line, 5);
    assert_eq!(lookup(&m, "events/m_events.txt", 100).unwrap().out_line, 9);
    assert!(lookup(&m, "events/m_events.txt", 1).is_none());
    assert!(lookup(&m, "events/other.txt", 6).is_none());
}

#[test]
fn translate_keeps_only_our_files_maps_spans_and_dedupes() {
    let log = "\
[1][d]: events/m_events.txt:6: add_political_power: Invalid Scope
[2][d]: events/vanilla.txt:6: something else
[3][d]: Error: \"Unexpected token: }\" in file: \"events/m_events.txt\" near line: 9
[4][d]: events/m_events.txt:6: add_political_power: Invalid Scope
[5][d]: Error: \"bad\" in file: \"C:/Users/u/Documents/Paradox Interactive/Hearts/mod/m/common/x.txt\" near line: 1
[6][d]: events/m_events.txt:1: before any mapped line
";
    let mod_files = BTreeSet::from(["events/m_events.txt".to_owned(), "common/x.txt".to_owned()]);
    let file_ids = BTreeMap::from([("src/main.march".to_owned(), FileId(3))]);
    let m = map();
    let diags = translate_log(
        log,
        &LogTarget {
            mod_files: &mod_files,
            source_map: &m,
            file_ids: &file_ids,
        },
    );
    let msgs: Vec<&str> = diags.iter().map(|d| d.message.as_str()).collect();
    assert_eq!(
        msgs,
        [
            "add_political_power: Invalid Scope",
            "Unexpected token: }",
            "bad",
            "before any mapped line"
        ]
    );
    assert!(diags.iter().all(|d| d.code == "W1120"));
    assert_eq!(diags[0].primary.span, Span::new(FileId(3), 10, 20));
    assert_eq!(diags[1].primary.span, Span::new(FileId(3), 30, 40));
    assert_eq!(diags[2].primary.span, UNLOCATED, "no source map entry");
    assert_eq!(diags[3].primary.span, UNLOCATED);
    assert!(
        diags[0]
            .help
            .as_deref()
            .unwrap()
            .contains("events/m_events.txt line 6")
    );
}
