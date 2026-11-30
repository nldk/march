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
    assert_eq!(edits[0].new_text, "effect a() {\n    politicalPower += 1\n}\n");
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
