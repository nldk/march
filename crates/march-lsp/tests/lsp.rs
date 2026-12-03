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
fn completion_after_extend_offers_extendable_constructs_and_types() {
    let tmp = tempfile::tempdir().unwrap();
    let uri = uri(&tmp.path().join("a.march"));
    let mut c = Client::start(HOI4_EXTEND);
    c.open(
        &uri,
        "extend ga\n\nevent E for Country BEL {\n    title = \"x\"\n    \n}\n",
    );
    let labels = completion_labels(&mut c, &uri, 0, 9);
    assert!(labels.iter().any(|l| l == "gadget"), "{labels:?}");
    assert!(labels.iter().any(|l| l == "Country"), "{labels:?}");
    assert!(
        !labels.iter().any(|l| l == "event"),
        "not extendable: {labels:?}"
    );
    assert!(!labels.iter().any(|l| l == "politicalPower"), "{labels:?}");
    // Elsewhere completion is unchanged.
    let inside = completion_labels(&mut c, &uri, 4, 4);
    assert!(inside.iter().any(|l| l == "politicalPower"), "{inside:?}");
    c.shutdown();
}

#[test]
fn hover_on_an_extend_shows_the_form_extend_schema() {
    use lsp_types::{HoverContents, TextDocumentPositionParams};
    let tmp = tempfile::tempdir().unwrap();
    let uri = uri(&tmp.path().join("a.march"));
    let mut c = Client::start(HOI4_EXTEND);
    c.open(&uri, "extend gadget infantry_weapons1 { cost = 0.8 }\n");
    let hover = c
        .request::<HoverRequest>(HoverParams {
            text_document_position_params: TextDocumentPositionParams {
                text_document: text_doc(&uri),
                position: pos(0, 9),
            },
            work_done_progress_params: Default::default(),
        })
        .expect("hover");
    let HoverContents::Markup(m) = hover.contents else {
        panic!("{hover:?}")
    };
    assert!(
        m.value.contains("extend gadget <Technology>"),
        "{}",
        m.value
    );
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

/// `on <name>`: the game's on_actions complete as `OnAction` values with
/// the pack's description of who is who (contract 2 §4.10).
#[test]
fn completion_lists_on_actions_with_their_description() {
    let tmp = tempfile::tempdir().unwrap();
    let uri = uri(&tmp.path().join("a.march"));
    let mut c = Client::start(HOI4);
    c.open(&uri, "on w\n");
    let resp = c.request::<lsp_types::request::Completion>(lsp_types::CompletionParams {
        text_document_position: doc_pos(&uri, 0, 4),
        work_done_progress_params: Default::default(),
        partial_result_params: Default::default(),
        context: None,
    });
    let items = match resp {
        Some(lsp_types::CompletionResponse::Array(items)) => items,
        Some(lsp_types::CompletionResponse::List(list)) => list.items,
        None => Vec::new(),
    };
    let war = items
        .iter()
        .find(|i| i.label == "warDeclared")
        .expect("warDeclared");
    assert_eq!(war.detail.as_deref(), Some("OnAction (on_declare_war)"));
    let doc = format!("{:?}", war.documentation);
    assert!(doc.contains("defender"), "{doc}");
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
    assert!(text.contains("addPoliticalPower(value: Fixed)"), "{text}");
    assert!(text.contains("add_political_power"), "{text}");
    assert!(
        text.contains("Add political power to the country"),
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

fn outline(c: &mut Client, uri: &lsp_types::Url) -> Vec<lsp_types::DocumentSymbol> {
    let resp =
        c.request::<lsp_types::request::DocumentSymbolRequest>(lsp_types::DocumentSymbolParams {
            text_document: text_doc(uri),
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        });
    match resp {
        Some(lsp_types::DocumentSymbolResponse::Nested(v)) => v,
        other => panic!("expected nested symbols, got {other:?}"),
    }
}

fn open_example(c: &mut Client, name: &str) -> lsp_types::Url {
    let path = repo_root().join("examples/valid").join(name);
    let uri = uri(&path.canonicalize().unwrap());
    c.open(&uri, &std::fs::read_to_string(&path).unwrap());
    uri
}

#[test]
fn outline_of_focus_tree_basic() {
    let mut c = Client::start(HOI4);
    let uri = open_example(&mut c, "focus_tree_basic.march");
    let symbols = outline(&mut c, &uri);
    assert_eq!(symbols.len(), 1);
    let tree = &symbols[0];
    assert_eq!(tree.name, "Belgium");
    assert_eq!(tree.detail.as_deref(), Some("focusTree"));
    assert_eq!(tree.kind, lsp_types::SymbolKind::OBJECT);
    assert_eq!(tree.range.start, pos(1, 0));
    assert_eq!(tree.selection_range.start, pos(1, 10));
    assert_eq!(tree.selection_range.end, pos(1, 17));
    let children: Vec<(&str, Option<&str>)> = tree
        .children
        .iter()
        .flatten()
        .map(|s| (s.name.as_str(), s.detail.as_deref()))
        .collect();
    assert_eq!(
        children,
        vec![
            ("Industry", Some("focus")),
            ("Factories", Some("focus")),
            ("Neutrality", Some("focus")),
            ("Alliance", Some("focus")),
            ("Fortify", Some("focus")),
        ]
    );
    c.shutdown();
}

#[test]
fn outline_of_functions_example() {
    let mut c = Client::start(HOI4);
    let uri = open_example(&mut c, "functions.march");
    let symbols = outline(&mut c, &uri);
    let names: Vec<&str> = symbols.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(
        names,
        vec![
            "giveFactories",
            "isStrong",
            "cost",
            "smallBoost",
            "bigBoost",
            "StrongBelgium",
            "CostDemo"
        ]
    );
    assert_eq!(symbols[0].kind, lsp_types::SymbolKind::FUNCTION);
    assert_eq!(
        symbols[0].detail.as_deref(),
        Some("effect giveFactories(state: State, amount: Int = 1)")
    );
    let event = &symbols[5];
    let option = &event.children.as_ref().unwrap()[0];
    assert_eq!(option.name, "Build");
    assert_eq!(option.detail.as_deref(), Some("option"));
    c.shutdown();
}

#[test]
fn outline_of_classes_and_extend() {
    let mut c = Client::start(HOI4);
    let uri = open_example(&mut c, "extend_country.march");
    let symbols = outline(&mut c, &uri);
    assert!(
        symbols
            .iter()
            .any(|s| s.kind == lsp_types::SymbolKind::NAMESPACE
                && s.children
                    .iter()
                    .flatten()
                    .any(|v| v.kind == lsp_types::SymbolKind::PROPERTY)),
        "{symbols:#?}"
    );
    let uri = open_example(&mut c, "class_branch.march");
    let symbols = outline(&mut c, &uri);
    assert!(
        symbols
            .iter()
            .any(|s| s.kind == lsp_types::SymbolKind::CLASS),
        "{symbols:#?}"
    );
    c.shutdown();
}

#[test]
fn hover_and_completion_know_project_functions() {
    let mut c = Client::start(HOI4);
    let uri = open_example(&mut c, "functions.march");
    // `giveFactories(capital, amount: 2)` on line 32
    let text = hover_text(&mut c, &uri, 32, 10).expect("hover");
    assert!(
        text.contains("effect giveFactories(state: State, amount: Int = 1)"),
        "{text}"
    );
    let labels = completion_labels(&mut c, &uri, 32, 8);
    assert!(labels.iter().any(|l| l == "bigBoost"), "{labels:?}");
    c.shutdown();
}

const LIB_SRC: &str = "effect boost() {\n    politicalPower += 1\n}\n";
const MAIN_SRC: &str = "effect main() {\n    boost()\n}\n";

#[test]
fn definition_across_files() {
    let tmp = project(
        "hoi4",
        &[("lib.march", LIB_SRC), ("events/main.march", MAIN_SRC)],
    );
    let root = tmp.path().canonicalize().unwrap();
    let main = uri(&root.join("src/events/main.march"));
    let mut c = Client::start(HOI4);
    c.open(&main, MAIN_SRC);
    let locs = definition(&mut c, &main, 1, 6);
    assert_eq!(locs.len(), 1, "{locs:?}");
    assert_eq!(locs[0].uri, uri(&root.join("src/lib.march")));
    assert_eq!(
        locs[0].range,
        Range {
            start: pos(0, 7),
            end: pos(0, 12)
        }
    );
    c.shutdown();
}

#[test]
fn open_buffer_overrides_disk_until_closed() {
    let tmp = project("hoi4", &[("lib.march", LIB_SRC), ("main.march", MAIN_SRC)]);
    let root = tmp.path().canonicalize().unwrap();
    let main = uri(&root.join("src/main.march"));
    let lib = uri(&root.join("src/lib.march"));
    let mut c = Client::start(HOI4);
    c.open(&main, MAIN_SRC);
    c.open(&lib, &LIB_SRC.replace("boost", "renamed"));
    assert!(definition(&mut c, &main, 1, 6).is_empty());
    c.notify::<lsp_types::notification::DidCloseTextDocument>(
        lsp_types::DidCloseTextDocumentParams {
            text_document: text_doc(&lib),
        },
    );
    assert_eq!(definition(&mut c, &main, 1, 6).len(), 1);
    c.shutdown();
}

#[test]
fn definition_of_focus_reference_in_same_file() {
    let mut c = Client::start(HOI4);
    let uri = open_example(&mut c, "focus_tree_basic.march");
    // `focus Factories requires (Industry) {` on line 11
    let locs = definition(&mut c, &uri, 11, 32);
    assert_eq!(locs.len(), 1, "{locs:?}");
    assert_eq!(locs[0].uri, uri);
    assert_eq!(locs[0].range.start, pos(2, 10));
    c.shutdown();
}

#[test]
fn definition_of_construct_keyword_goes_to_pack_lib() {
    let tmp = tempfile::tempdir().unwrap();
    let uri = uri(&tmp.path().join("a.march"));
    let mut c = Client::start(HOI4);
    c.open(&uri, EVENT_SRC);
    let locs = definition(&mut c, &uri, 0, 2);
    assert_eq!(locs.len(), 1, "{locs:?}");
    let path = locs[0].uri.to_file_path().unwrap();
    assert_eq!(path.extension().unwrap(), "march");
    let text = std::fs::read_to_string(&path).unwrap();
    let line = text.lines().nth(locs[0].range.start.line as usize).unwrap();
    assert!(line.contains("construct event"), "{line}");
    c.shutdown();
}

#[test]
fn project_uses_pack_named_by_mod_game() {
    let tmp = project("hoi4", &[("main.march", MAIN_SRC)]);
    let root = tmp.path().canonicalize().unwrap();
    let main = uri(&root.join("src/main.march"));
    let elsewhere = tempfile::tempdir().unwrap();
    let loose = uri(&elsewhere.path().join("loose.march"));
    let mut c = Client::start(BROKEN_THEN_HOI4);
    c.open(&main, MAIN_SRC);
    let labels = completion_labels(&mut c, &main, 1, 4);
    assert!(labels.iter().any(|l| l == "politicalPower"), "{labels:?}");
    c.open(&loose, "\n");
    let labels = completion_labels(&mut c, &loose, 0, 0);
    assert!(!labels.iter().any(|l| l == "politicalPower"), "{labels:?}");
    c.shutdown();
}

#[test]
fn definition_works_with_invalid_manifest() {
    let tmp = project("hoi4", &[("lib.march", LIB_SRC), ("main.march", MAIN_SRC)]);
    std::fs::write(tmp.path().join("mod.toml"), "[mod\nbroken").unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let main = uri(&root.join("src/main.march"));
    let mut c = Client::start(HOI4);
    c.open(&main, MAIN_SRC);
    let locs = definition(&mut c, &main, 1, 6);
    assert_eq!(locs.len(), 1, "{locs:?}");
    assert_eq!(locs[0].uri, uri(&root.join("src/lib.march")));
    c.shutdown();
}

/// (line, start, length, type name) of every semantic token.
fn semantic_tokens(c: &mut Client, uri: &lsp_types::Url) -> Vec<(u32, u32, u32, String)> {
    let legend = match c.init.capabilities.semantic_tokens_provider.clone() {
        Some(lsp_types::SemanticTokensServerCapabilities::SemanticTokensOptions(o)) => o.legend,
        other => panic!("no semantic tokens capability: {other:?}"),
    };
    let resp = c.request::<lsp_types::request::SemanticTokensFullRequest>(
        lsp_types::SemanticTokensParams {
            text_document: text_doc(uri),
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        },
    );
    let data = match resp {
        Some(lsp_types::SemanticTokensResult::Tokens(t)) => t.data,
        other => panic!("expected tokens, got {other:?}"),
    };
    let (mut line, mut start) = (0, 0);
    data.iter()
        .map(|t| {
            if t.delta_line > 0 {
                start = 0;
            }
            line += t.delta_line;
            start += t.delta_start;
            let ty = legend.token_types[t.token_type as usize]
                .as_str()
                .to_owned();
            (line, start, t.length, ty)
        })
        .collect()
}

#[test]
fn semantic_tokens_classify_identifiers() {
    let tmp = tempfile::tempdir().unwrap();
    let uri = uri(&tmp.path().join("a.march"));
    let mut c = Client::start(HOI4);
    c.open(
        &uri,
        "@inline\neffect boost() {}\nevent E for Country BEL {\n    option \"é\" { politicalPower += 1; boost() }\n}\n",
    );
    let tokens = semantic_tokens(&mut c, &uri);
    for want in [
        (0, 1, 6, "decorator"),
        (1, 7, 5, "function"),
        (2, 0, 5, "keyword"),
        (2, 12, 7, "type"),
        (3, 4, 6, "keyword"),
        (3, 17, 14, "property"),
        (3, 38, 5, "function"),
    ] {
        let want = (want.0, want.1, want.2, want.3.to_owned());
        assert!(tokens.contains(&want), "{want:?} missing from {tokens:?}");
    }
    c.shutdown();
}

fn watched(c: &mut Client, uri: &lsp_types::Url, typ: lsp_types::FileChangeType) {
    c.notify::<lsp_types::notification::DidChangeWatchedFiles>(
        lsp_types::DidChangeWatchedFilesParams {
            changes: vec![lsp_types::FileEvent {
                uri: uri.clone(),
                typ,
            }],
        },
    );
}

#[test]
fn watched_file_events_update_the_index() {
    let tmp = project("hoi4", &[("main.march", MAIN_SRC)]);
    let root = tmp.path().canonicalize().unwrap();
    let main = uri(&root.join("src/main.march"));
    let lib_path = root.join("src/lib.march");
    let lib = uri(&lib_path);
    let mut c = Client::start(HOI4);
    c.open(&main, MAIN_SRC);
    assert!(definition(&mut c, &main, 1, 6).is_empty());

    std::fs::write(&lib_path, LIB_SRC).unwrap();
    watched(&mut c, &lib, lsp_types::FileChangeType::CREATED);
    assert_eq!(definition(&mut c, &main, 1, 6).len(), 1, "created");

    std::fs::write(&lib_path, LIB_SRC.replace("boost", "other")).unwrap();
    watched(&mut c, &lib, lsp_types::FileChangeType::CHANGED);
    assert!(definition(&mut c, &main, 1, 6).is_empty(), "changed");

    std::fs::write(&lib_path, LIB_SRC).unwrap();
    watched(&mut c, &lib, lsp_types::FileChangeType::CHANGED);
    std::fs::remove_file(&lib_path).unwrap();
    watched(&mut c, &lib, lsp_types::FileChangeType::DELETED);
    assert!(definition(&mut c, &main, 1, 6).is_empty(), "deleted");
    c.shutdown();
}

/// Ideologies (language gaps 2, Track C): `ideology` completes as a
/// construct at the top and after `extend` (it has a `form extend`), and
/// the extend form's entries complete inside `extend ideology … { }`.
#[test]
fn completion_offers_ideology_new_and_extended() {
    let tmp = tempfile::tempdir().unwrap();
    let uri = uri(&tmp.path().join("a.march"));
    let mut c = Client::start(HOI4);
    c.open(
        &uri,
        "ideo\nextend ideo\nextend ideology democratic {\n    \n}\n",
    );
    let top = completion_labels(&mut c, &uri, 0, 4);
    assert!(top.iter().any(|l| l == "ideology"), "{top:?}");
    let after_extend = completion_labels(&mut c, &uri, 1, 11);
    assert!(
        after_extend.iter().any(|l| l == "ideology"),
        "{after_extend:?}"
    );
    let inside = completion_labels(&mut c, &uri, 3, 4);
    for want in ["colour", "rules", "subIdeology"] {
        assert!(inside.iter().any(|l| l == want), "{want}: {inside:?}");
    }
    c.shutdown();
}
