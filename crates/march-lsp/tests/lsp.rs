mod common;

use common::*;
use lsp_types::request::{Formatting, GotoDefinition, HoverRequest};
use lsp_types::{
    DiagnosticSeverity, DocumentFormattingParams, FormattingOptions, GotoDefinitionParams,
    HoverParams, NumberOrString, Position, Range,
};

fn pos(line: u32, character: u32) -> Position {
    Position { line, character }
}

fn format_params(uri: &lsp_types::Url) -> DocumentFormattingParams {
    DocumentFormattingParams {
        text_document: text_doc(uri),
        options: FormattingOptions {
            tab_size: 4,
            insert_spaces: true,
            ..Default::default()
        },
        work_done_progress_params: Default::default(),
    }
}

#[test]
fn diagnostics_use_utf16_columns() {
    let tmp = tempfile::tempdir().unwrap();
    let uri = uri(&tmp.path().join("a.march"));
    let mut c = Client::start(&[]);
    c.open(&uri, "// é 日本\nconst s = \"日本é\" }\n");
    let diags = c.wait_diagnostics(&uri).diagnostics;
    assert!(!diags.is_empty());
    let d = &diags[0];
    assert_eq!(d.code, Some(NumberOrString::String("E0102".into())));
    assert_eq!(d.source.as_deref(), Some("march"));
    assert_eq!(d.severity, Some(DiagnosticSeverity::ERROR));
    assert_eq!(d.range.start, pos(1, 16), "UTF-16 column, not bytes (21)");
    c.shutdown();
}

#[test]
fn diagnostics_clear_after_fix() {
    let tmp = tempfile::tempdir().unwrap();
    let uri = uri(&tmp.path().join("a.march"));
    let mut c = Client::start(&[]);
    c.open(&uri, "const s = 1 }\n");
    assert!(!c.wait_diagnostics(&uri).diagnostics.is_empty());
    c.change(&uri, 2, "const s = 1\n");
    assert_eq!(c.wait_diagnostics(&uri).diagnostics, vec![]);
    c.shutdown();
}

#[test]
fn formatting_returns_whole_document_edit() {
    let tmp = tempfile::tempdir().unwrap();
    let uri = uri(&tmp.path().join("a.march"));
    let mut c = Client::start(&[]);
    c.open(&uri, "effect a() {\npoliticalPower += 1\n}\n");
    let edits = c.request::<Formatting>(format_params(&uri)).unwrap();
    assert_eq!(edits.len(), 1);
    assert_eq!(
        edits[0].range,
        Range {
            start: pos(0, 0),
            end: pos(3, 0)
        }
    );
    assert_eq!(
        edits[0].new_text,
        "effect a() {\n    politicalPower += 1\n}\n"
    );
    c.shutdown();
}

#[test]
fn formatting_with_syntax_error_returns_no_edits() {
    let tmp = tempfile::tempdir().unwrap();
    let uri = uri(&tmp.path().join("a.march"));
    let mut c = Client::start(&[]);
    c.open(&uri, "effect a( {\n");
    let edits = c.request::<Formatting>(format_params(&uri));
    assert!(edits.unwrap_or_default().is_empty());
    c.shutdown();
}

const EVENT_SRC: &str = "event E for Country BEL {\n    title = \"x\"\n    \n}\n";

#[test]
fn completion_has_properties_and_constructs() {
    let tmp = tempfile::tempdir().unwrap();
    let uri = uri(&tmp.path().join("a.march"));
    let mut c = Client::start(HOI4);
    c.open(&uri, EVENT_SRC);
    let labels = completion_labels(&mut c, &uri, 2, 4);
    for want in [
        "politicalPower",
        "event",
        "addPoliticalPower",
        "if",
        "focusTree",
    ] {
        assert!(
            labels.iter().any(|l| l == want),
            "{want} missing: {labels:?}"
        );
    }
    c.shutdown();
}

#[test]
fn completion_inside_event_offers_schema_entries() {
    let tmp = tempfile::tempdir().unwrap();
    let uri = uri(&tmp.path().join("a.march"));
    let mut c = Client::start(HOI4);
    c.open(&uri, EVENT_SRC);
    let labels = completion_labels(&mut c, &uri, 2, 4);
    for want in ["desc", "option", "immediate", "when"] {
        assert!(
            labels.iter().any(|l| l == want),
            "{want} missing: {labels:?}"
        );
    }
    let outside = completion_labels(&mut c, &uri, 4, 0);
    assert!(!outside.iter().any(|l| l == "desc"), "{outside:?}");
    c.shutdown();
}

#[test]
fn completion_after_at_lists_attributes_only() {
    let tmp = tempfile::tempdir().unwrap();
    let uri = uri(&tmp.path().join("a.march"));
    let mut c = Client::start(HOI4);
    c.open(&uri, "@la\neffect a() {}\n");
    let labels = completion_labels(&mut c, &uri, 0, 3);
    assert!(labels.iter().any(|l| l == "layout"), "{labels:?}");
    assert!(labels.iter().any(|l| l == "scriptedEffect"), "{labels:?}");
    assert!(!labels.iter().any(|l| l == "event"), "{labels:?}");
    c.shutdown();
}

#[test]
fn completion_in_comment_is_empty() {
    let tmp = tempfile::tempdir().unwrap();
    let uri = uri(&tmp.path().join("a.march"));
    let mut c = Client::start(HOI4);
    c.open(&uri, "// pol\n");
    assert!(completion_labels(&mut c, &uri, 0, 6).is_empty());
    c.shutdown();
}

#[test]
fn completion_without_pack_still_offers_keywords() {
    let tmp = tempfile::tempdir().unwrap();
    let uri = uri(&tmp.path().join("a.march"));
    let mut c = Client::start(BROKEN);
    c.open(&uri, "\n");
    let labels = completion_labels(&mut c, &uri, 0, 0);
    assert!(labels.iter().any(|l| l == "effect"), "{labels:?}");
    assert!(!labels.iter().any(|l| l == "politicalPower"), "{labels:?}");
    c.shutdown();
}

#[test]
fn requests_on_unknown_uri_return_null() {
    let tmp = tempfile::tempdir().unwrap();
    let uri = uri(&tmp.path().join("never_opened.march"));
    let mut c = Client::start(&[]);
    let hover = c.request::<HoverRequest>(HoverParams {
        text_document_position_params: doc_pos(&uri, 0, 0),
        work_done_progress_params: Default::default(),
    });
    assert!(hover.is_none());
    let def = c.request::<GotoDefinition>(GotoDefinitionParams {
        text_document_position_params: doc_pos(&uri, 3, 7),
        work_done_progress_params: Default::default(),
        partial_result_params: Default::default(),
    });
    assert!(def.is_none());
    let fmt = c.request::<Formatting>(format_params(&uri));
    assert!(fmt.unwrap_or_default().is_empty());
    c.shutdown();
}

fn hover_text(c: &mut Client, uri: &lsp_types::Url, line: u32, character: u32) -> Option<String> {
    let h = c.request::<HoverRequest>(HoverParams {
        text_document_position_params: doc_pos(uri, line, character),
        work_done_progress_params: Default::default(),
    })?;
    match h.contents {
        lsp_types::HoverContents::Markup(m) => Some(m.value),
        other => panic!("expected markup, got {other:?}"),
    }
}

#[test]
fn hover_effect_shows_description() {
    let tmp = tempfile::tempdir().unwrap();
    let uri = uri(&tmp.path().join("a.march"));
    let mut c = Client::start(HOI4);
    c.open(&uri, "effect a() {\n    addPoliticalPower(5)\n}\n");
    let text = hover_text(&mut c, &uri, 1, 8).expect("hover");
    assert!(text.contains("addPoliticalPower(value: Int)"), "{text}");
    assert!(text.contains("add_political_power"), "{text}");
    assert!(
        text.contains("Add political power to the country."),
        "{text}"
    );
    c.shutdown();
}

#[test]
fn hover_property_shows_type_and_scope() {
    let tmp = tempfile::tempdir().unwrap();
    let uri = uri(&tmp.path().join("a.march"));
    let mut c = Client::start(HOI4);
    c.open(&uri, "effect a() {\n    stability += 5%\n}\n");
    let text = hover_text(&mut c, &uri, 1, 4).expect("hover at start of word");
    assert!(text.contains("Country.stability: Percent"), "{text}");
    c.shutdown();
}

#[test]
fn hover_construct_keyword_shows_schema() {
    let tmp = tempfile::tempdir().unwrap();
    let uri = uri(&tmp.path().join("a.march"));
    let mut c = Client::start(HOI4);
    c.open(&uri, EVENT_SRC);
    let text = hover_text(&mut c, &uri, 0, 2).expect("hover");
    assert!(text.contains("construct event"), "{text}");
    assert!(text.contains("field `title: String`"), "{text}");
    c.shutdown();
}

#[test]
fn hover_attribute_and_nothing_on_whitespace() {
    let tmp = tempfile::tempdir().unwrap();
    let uri = uri(&tmp.path().join("a.march"));
    let mut c = Client::start(HOI4);
    c.open(&uri, "@inline\neffect a() {}\n\n");
    let text = hover_text(&mut c, &uri, 0, 3).expect("hover");
    assert!(text.contains("Always inline"), "{text}");
    assert!(hover_text(&mut c, &uri, 2, 0).is_none());
    c.shutdown();
}
