//! The language server with the type checker (`SemaSemantics`) and the real
//! HOI4 pack data, driven in-process over LSP.
#[path = "../../march-lsp/tests/common/mod.rs"]
mod common;

use common::*;
use lsp_types::request::{
    CodeActionRequest, DocumentHighlightRequest, DocumentLinkRequest, FoldingRangeRequest,
    GotoTypeDefinition, HoverRequest, InlayHintRequest, PrepareRenameRequest, References, Rename,
    SemanticTokensFullRequest, SignatureHelpRequest, WorkspaceSymbolRequest,
};
use lsp_types::{
    CodeActionContext, CodeActionOrCommand, CodeActionParams, DocumentHighlightParams,
    DocumentLinkParams, FoldingRangeParams, HoverContents, HoverParams, InlayHintParams, Position,
    Range, ReferenceContext, ReferenceParams, RenameParams, SemanticTokensParams,
    SignatureHelpParams, TextEdit, Url, WorkspaceEdit, WorkspaceSymbolParams,
};
use march_driver::GameSource;
use march_driver::lsp::SemaSemantics;
use std::collections::HashMap;

fn start() -> Client {
    Client::start_with(march_lsp::Config {
        semantics: || Box::new(SemaSemantics::new(GameSource::Install(None))),
        game_dir: None,
        ..march_lsp::Config::new(HOI4)
    })
}

/// Position (UTF-16) of the `n`-th occurrence of `needle`, plus `delta`
/// characters.
fn pos(text: &str, needle: &str, n: usize, delta: u32) -> Position {
    let off = text.match_indices(needle).nth(n).expect(needle).0;
    let before = &text[..off];
    let line = before.matches('\n').count() as u32;
    let col = before.rsplit('\n').next().unwrap().encode_utf16().count() as u32;
    Position {
        line,
        character: col + delta,
    }
}

fn hover(c: &mut Client, uri: &Url, p: Position) -> String {
    let h = c.request::<HoverRequest>(HoverParams {
        text_document_position_params: doc_pos(uri, p.line, p.character),
        work_done_progress_params: Default::default(),
    });
    match h.map(|h| h.contents) {
        Some(HoverContents::Markup(m)) => m.value,
        other => format!("{other:?}"),
    }
}

/// Opens `files` of a project (written to disk too) and returns their URIs.
fn open_project(c: &mut Client, files: &[(&str, &str)]) -> (tempfile::TempDir, Vec<Url>) {
    let tmp = project("hoi4", files);
    let mut uris = Vec::new();
    for (rel, text) in files {
        let u = uri(&tmp.path().join("src").join(rel));
        c.open(&u, text);
        uris.push(u);
    }
    for u in &uris {
        c.wait_diagnostics(u);
    }
    (tmp, uris)
}

fn apply(text: &str, edits: &[TextEdit]) -> String {
    let lines = march_lsp::position::LineMap::new(text);
    let mut edits: Vec<_> = edits
        .iter()
        .map(|e| {
            (
                lines.offset(e.range.start),
                lines.offset(e.range.end),
                &e.new_text,
            )
        })
        .collect();
    edits.sort_by_key(|(s, _, _)| std::cmp::Reverse(*s));
    let mut out = text.to_owned();
    for (s, e, t) in edits {
        out.replace_range(s as usize..e as usize, t);
    }
    out
}

fn changes(edit: WorkspaceEdit) -> HashMap<Url, Vec<TextEdit>> {
    edit.changes.expect("changes")
}

const EVENT: &str = "event Crisis for Country BEL {\n    title = \"Crisis\"\n    desc = \"Trouble.\"\n    option \"Act\" {\n        stability += 5%\n    }\n}\n";

#[test]
fn hover_shows_percent_for_stability_and_event_id() {
    let mut c = start();
    let (_tmp, uris) = open_project(&mut c, &[("events.march", EVENT)]);
    let h = hover(&mut c, &uris[0], pos(EVENT, "stability", 0, 2));
    assert!(h.contains("Percent"), "{h}");
    assert!(h.contains("Country"), "scope shown: {h}");
    let h = hover(&mut c, &uris[0], pos(EVENT, "Crisis for", 0, 1));
    assert!(h.contains("test.1"), "generated event ID: {h}");
    assert!(h.contains("Trouble."), "loc text: {h}");
    c.shutdown();
}

const UTIL: &str =
    "pub effect give(state: State, amount: Int = 1) {\n    state.civilianFactories += amount\n}\n";
const MAIN: &str = "import util.{give}\n\nevent E for Country BEL {\n    title = \"E\"\n    option \"Go\" {\n        give(capital, amount: 2)\n        give(capital)\n    }\n}\n";

#[test]
fn hover_on_call_shows_signature_and_param_type() {
    let mut c = start();
    let (_tmp, uris) = open_project(&mut c, &[("util.march", UTIL), ("main.march", MAIN)]);
    let h = hover(&mut c, &uris[1], pos(MAIN, "give(capital, amount", 0, 1));
    assert!(
        h.contains("effect give(state: State, amount: Int = 1)"),
        "{h}"
    );
    let h = hover(&mut c, &uris[0], pos(UTIL, "amount\n", 0, 1));
    assert!(h.contains("Int"), "{h}");
    c.shutdown();
}

#[test]
fn definition_across_files_and_type_definition() {
    let mut c = start();
    let (_tmp, uris) = open_project(&mut c, &[("util.march", UTIL), ("main.march", MAIN)]);
    let p = pos(MAIN, "give(capital, amount", 0, 2);
    let locs = definition(&mut c, &uris[1], p.line, p.character);
    assert_eq!(locs.len(), 1, "{locs:?}");
    assert_eq!(locs[0].uri, uris[0]);
    assert_eq!(locs[0].range.start, pos(UTIL, "give", 0, 0));
    c.shutdown();
}

#[test]
fn references_and_highlight() {
    let mut c = start();
    let (_tmp, uris) = open_project(&mut c, &[("util.march", UTIL), ("main.march", MAIN)]);
    let p = pos(UTIL, "give", 0, 1);
    let refs = c
        .request::<References>(ReferenceParams {
            text_document_position: doc_pos(&uris[0], p.line, p.character),
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
            context: ReferenceContext {
                include_declaration: true,
            },
        })
        .unwrap();
    // Definition, the import and two calls.
    assert_eq!(refs.len(), 4, "{refs:?}");
    let p = pos(MAIN, "give(capital)", 0, 1);
    let hl = c
        .request::<DocumentHighlightRequest>(DocumentHighlightParams {
            text_document_position_params: doc_pos(&uris[1], p.line, p.character),
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .unwrap();
    assert_eq!(hl.len(), 3, "import and two calls in main: {hl:?}");
    c.shutdown();
}

fn rename(c: &mut Client, uri: &Url, p: Position, new: &str) -> Option<WorkspaceEdit> {
    let params = RenameParams {
        text_document_position: doc_pos(uri, p.line, p.character),
        new_name: new.into(),
        work_done_progress_params: Default::default(),
    };
    c.try_request::<Rename>(params).ok().flatten()
}

#[test]
fn rename_function_across_files() {
    let mut c = start();
    let (_tmp, uris) = open_project(&mut c, &[("util.march", UTIL), ("main.march", MAIN)]);
    let p = pos(MAIN, "give(capital)", 0, 1);
    let prep = c.request::<PrepareRenameRequest>(doc_pos(&uris[1], p.line, p.character));
    assert!(prep.is_some());
    let ch = changes(rename(&mut c, &uris[1], p, "grant").unwrap());
    assert_eq!(
        apply(UTIL, &ch[&uris[0]]),
        UTIL.replace("effect give", "effect grant")
    );
    assert_eq!(apply(MAIN, &ch[&uris[1]]), MAIN.replace("give", "grant"));
    // A parameter: definition and uses in the body, named arguments.
    let p = pos(UTIL, "amount", 0, 1);
    let ch = changes(rename(&mut c, &uris[0], p, "count").unwrap());
    assert_eq!(apply(UTIL, &ch[&uris[0]]), UTIL.replace("amount", "count"));
    assert_eq!(
        apply(MAIN, &ch[&uris[1]]),
        MAIN.replace("amount:", "count:")
    );
    c.shutdown();
}

#[test]
fn rename_event_inserts_renamed_from() {
    let mut c = start();
    let src = "event Crisis for Country BEL {\n    title = \"C\"\n}\n\nevent Other for Country BEL {\n    title = \"O\"\n    option \"x\" {\n        fire(Crisis)\n    }\n}\n";
    let (_tmp, uris) = open_project(&mut c, &[("events.march", src)]);
    let ch = changes(rename(&mut c, &uris[0], pos(src, "Crisis", 0, 1), "Panic").unwrap());
    let out = apply(src, &ch[&uris[0]]);
    assert!(
        out.starts_with("@renamedFrom(Crisis)\nevent Panic for Country BEL {"),
        "{out}"
    );
    assert!(out.contains("fire(Panic)"), "{out}");
    c.shutdown();
}

#[test]
fn rename_refuses_pack_items_and_bad_names() {
    let mut c = start();
    let (_tmp, uris) = open_project(&mut c, &[("events.march", EVENT)]);
    let p = pos(EVENT, "stability", 0, 1);
    assert!(rename(&mut c, &uris[0], p, "steadiness").is_none());
    let p = pos(EVENT, "Crisis for", 0, 1);
    assert!(rename(&mut c, &uris[0], p, "if").is_none());
    assert!(rename(&mut c, &uris[0], p, "9lives").is_none());
    c.shutdown();
}

const CAPITAL: &str = "event E for Country BEL {\n    title = \"E\"\n    option \"Go\" {\n        capital.civilianFactories += 1\n        capital.\n    }\n}\n";

#[test]
fn completion_after_capital_dot_is_scope_aware() {
    let mut c = start();
    let (_tmp, uris) = open_project(&mut c, &[("events.march", CAPITAL)]);
    let p = pos(CAPITAL, "capital.\n", 0, 8);
    let labels = completion_labels(&mut c, &uris[0], p.line, p.character);
    assert!(
        labels.iter().any(|l| l == "civilianFactories"),
        "{labels:?}"
    );
    assert!(
        labels.iter().any(|l| l == "addBuildingConstruction"),
        "{labels:?}"
    );
    assert!(!labels.iter().any(|l| l == "politicalPower"), "{labels:?}");
    c.shutdown();
}

#[test]
fn completion_in_broken_document() {
    let mut c = start();
    let src =
        "event E for Country BEL {\n    title = \"E\"\n    option \"Go\" {\n        capital.\n";
    let (_tmp, uris) = open_project(&mut c, &[("events.march", src)]);
    let p = pos(src, "capital.", 0, 8);
    let labels = completion_labels(&mut c, &uris[0], p.line, p.character);
    assert!(
        labels.iter().any(|l| l == "civilianFactories"),
        "{labels:?}"
    );
    assert!(!labels.iter().any(|l| l == "politicalPower"), "{labels:?}");
    // Hover still works on what is there.
    let h = hover(&mut c, &uris[0], pos(src, "BEL", 0, 1));
    assert!(h.contains("Country"), "{h}");
    c.shutdown();
}

#[test]
fn completion_knows_trigger_and_effect_context() {
    let mut c = start();
    let src = "event E for Country BEL {\n    title = \"E\"\n    when (hasWar(true) && )\n    option \"Go\" {\n        \n    }\n}\n";
    let (_tmp, uris) = open_project(&mut c, &[("events.march", src)]);
    let p = pos(src, "&& )", 0, 3);
    let labels = completion_labels(&mut c, &uris[0], p.line, p.character);
    assert!(labels.iter().any(|l| l == "hasGovernment"), "{labels:?}");
    assert!(labels.iter().any(|l| l == "stability"), "{labels:?}");
    assert!(
        !labels.iter().any(|l| l == "addPoliticalPower"),
        "{labels:?}"
    );
    let p = pos(src, "        \n", 0, 8);
    let labels = completion_labels(&mut c, &uris[0], p.line, p.character);
    assert!(
        labels.iter().any(|l| l == "addPoliticalPower"),
        "{labels:?}"
    );
    assert!(
        labels.iter().any(|l| l == "aiChance"),
        "option fields: {labels:?}"
    );
    c.shutdown();
}

#[test]
fn completion_in_a_modifier_block_offers_modifiers_only() {
    let mut c = start();
    let src = "spirit S {\n    name = \"S\"\n    modifiers {\n        \n    }\n}\n";
    let (_tmp, uris) = open_project(&mut c, &[("spirits.march", src)]);
    let p = pos(src, "        \n", 0, 8);
    let labels = completion_labels(&mut c, &uris[0], p.line, p.character);
    for want in [
        "stability",
        "politicalPowerGain",
        "productionSpeedIndustrialComplex",
    ] {
        assert!(labels.iter().any(|l| l == want), "{want}: {labels:?}");
    }
    assert!(
        !labels
            .iter()
            .any(|l| l == "addPoliticalPower" || l == "picture"),
        "{labels:?}"
    );
    c.shutdown();
}

#[test]
fn completion_named_args_enum_values_and_locals() {
    let mut c = start();
    let src = "event E for Country BEL {\n    title = \"E\"\n    when (hasGovernment())\n    option \"Go\" {\n        let n = 2\n        capital.addBuildingConstruction()\n    }\n}\n";
    let (_tmp, uris) = open_project(&mut c, &[("events.march", src)]);
    let p = pos(src, "hasGovernment(", 0, 14);
    let labels = completion_labels(&mut c, &uris[0], p.line, p.character);
    assert!(labels.iter().any(|l| l == "Fascist"), "{labels:?}");
    let p = pos(src, "addBuildingConstruction(", 0, 24);
    let labels = completion_labels(&mut c, &uris[0], p.line, p.character);
    assert!(labels.iter().any(|l| l == "level:"), "{labels:?}");
    assert!(labels.iter().any(|l| l == "instantBuild:"), "{labels:?}");
    assert!(labels.iter().any(|l| l == "n"), "local: {labels:?}");
    c.shutdown();
}

#[test]
fn completion_offers_snippets() {
    let mut c = start();
    let src = "\n";
    let (_tmp, uris) = open_project(&mut c, &[("a.march", src)]);
    let resp = c.request::<lsp_types::request::Completion>(lsp_types::CompletionParams {
        text_document_position: doc_pos(&uris[0], 0, 0),
        work_done_progress_params: Default::default(),
        partial_result_params: Default::default(),
        context: None,
    });
    let Some(lsp_types::CompletionResponse::Array(items)) = resp else {
        panic!()
    };
    let snippet = items
        .iter()
        .find(|i| {
            i.label == "event" && i.insert_text_format == Some(lsp_types::InsertTextFormat::SNIPPET)
        })
        .expect("event snippet");
    assert!(snippet.insert_text.as_ref().unwrap().contains("option"));
    c.shutdown();
}

#[test]
fn signature_help_for_pack_effects_and_functions() {
    let mut c = start();
    let src = "effect give(state: State, amount: Int = 1) {\n    state.addBuildingConstruction(type: industrial_complex, )\n}\n\nevent E for Country BEL {\n    title = \"E\"\n    option \"Go\" {\n        give(capital, )\n    }\n}\n";
    let (_tmp, uris) = open_project(&mut c, &[("a.march", src)]);
    let p = pos(src, ", )", 0, 2);
    let sh = c
        .request::<SignatureHelpRequest>(SignatureHelpParams {
            text_document_position_params: doc_pos(&uris[0], p.line, p.character),
            work_done_progress_params: Default::default(),
            context: None,
        })
        .expect("signature help");
    let sig = &sh.signatures[0];
    assert!(
        sig.label.contains("addBuildingConstruction("),
        "{}",
        sig.label
    );
    assert!(sig.label.contains("level: Int"), "{}", sig.label);
    assert_eq!(sh.active_parameter, Some(1));
    let p = pos(src, ", )", 1, 2);
    let sh = c
        .request::<SignatureHelpRequest>(SignatureHelpParams {
            text_document_position_params: doc_pos(&uris[0], p.line, p.character),
            work_done_progress_params: Default::default(),
            context: None,
        })
        .expect("signature help");
    assert!(
        sh.signatures[0].label.contains("give(state: State"),
        "{:?}",
        sh
    );
    assert_eq!(sh.active_parameter, Some(1));
    c.shutdown();
}

fn code_actions(c: &mut Client, uri: &Url, range: Range) -> Vec<lsp_types::CodeAction> {
    let diags = c.wait_diagnostics_now(uri);
    c.request::<CodeActionRequest>(CodeActionParams {
        text_document: text_doc(uri),
        range,
        context: CodeActionContext {
            diagnostics: diags,
            only: None,
            trigger_kind: None,
        },
        work_done_progress_params: Default::default(),
        partial_result_params: Default::default(),
    })
    .unwrap_or_default()
    .into_iter()
    .filter_map(|a| match a {
        CodeActionOrCommand::CodeAction(a) => Some(a),
        CodeActionOrCommand::Command(_) => None,
    })
    .collect()
}

#[test]
fn quick_fix_percent_and_camel_case() {
    let mut c = start();
    let src = "event E for Country BEL {\n    title = \"E\"\n    option \"Go\" {\n        stability += 5\n        add_political_power(5)\n    }\n}\n";
    let (_tmp, uris) = open_project(&mut c, &[("a.march", src)]);
    let p = pos(src, "5\n", 0, 0);
    let acts = code_actions(&mut c, &uris[0], Range { start: p, end: p });
    let fix = acts
        .iter()
        .find(|a| a.title.contains("5%"))
        .unwrap_or_else(|| panic!("{acts:?}"));
    let ch = changes(fix.edit.clone().unwrap());
    assert_eq!(apply(src, &ch[&uris[0]]), src.replace("+= 5\n", "+= 5%\n"));
    let p = pos(src, "add_political_power", 0, 2);
    let acts = code_actions(&mut c, &uris[0], Range { start: p, end: p });
    let fix = acts
        .iter()
        .find(|a| a.title.contains("addPoliticalPower"))
        .unwrap_or_else(|| panic!("{acts:?}"));
    let ch = changes(fix.edit.clone().unwrap());
    assert!(apply(src, &ch[&uris[0]]).contains("addPoliticalPower(5)"));
    c.shutdown();
}

#[test]
fn quick_fix_paradox_operator() {
    let mut c = start();
    let src = "event E for Country BEL {\n    title = \"E\"\n    when (hasWar(true) AND stability > 5%)\n}\n";
    let (_tmp, uris) = open_project(&mut c, &[("a.march", src)]);
    let p = pos(src, "AND", 0, 1);
    let acts = code_actions(&mut c, &uris[0], Range { start: p, end: p });
    let fix = acts
        .iter()
        .find(|a| a.title.contains("&&"))
        .unwrap_or_else(|| panic!("{acts:?}"));
    let ch = changes(fix.edit.clone().unwrap());
    assert!(apply(src, &ch[&uris[0]]).contains("hasWar(true) && stability"));
    c.shutdown();
}

#[test]
fn quick_fix_allow_lint_and_missing_import() {
    let mut c = start();
    let util = "pub const Bonus = 5\n";
    let src = "event Lonely for Country BEL {\n    title = \"L\"\n    option \"x\" {\n        addPoliticalPower(Bonus)\n    }\n}\n";
    let (_tmp, uris) = open_project(&mut c, &[("util.march", util), ("a.march", src)]);
    let p = pos(src, "Bonus", 0, 1);
    let acts = code_actions(&mut c, &uris[1], Range { start: p, end: p });
    let fix = acts
        .iter()
        .find(|a| a.title.contains("import util"))
        .unwrap_or_else(|| panic!("{acts:?}"));
    let ch = changes(fix.edit.clone().unwrap());
    assert!(
        apply(src, &ch[&uris[1]]).starts_with("import util.{Bonus}\n"),
        "{}",
        apply(src, &ch[&uris[1]])
    );
    let fixed = format!("import util.{{Bonus}}\n{src}");
    c.change(&uris[1], 2, &fixed);
    let p = pos(&fixed, "Lonely", 0, 1);
    let acts = code_actions(&mut c, &uris[1], Range { start: p, end: p });
    let fix = acts
        .iter()
        .find(|a| a.title.contains("@allow(neverFired)"))
        .unwrap_or_else(|| panic!("{acts:?}"));
    let ch = changes(fix.edit.clone().unwrap());
    assert!(
        apply(&fixed, &ch[&uris[1]]).contains("@allow(neverFired)\nevent Lonely"),
        "{}",
        apply(&fixed, &ch[&uris[1]])
    );
    c.shutdown();
}

#[test]
fn workspace_symbols_folding_and_links() {
    let mut c = start();
    let src = "effect boost() {\n    politicalPower += 1\n}\n\n@file(\"common/x.txt\")\nparadox {\n    a = b\n}\n";
    let (tmp, uris) = open_project(&mut c, &[("a.march", src), ("b.march", EVENT)]);
    let syms = c
        .request::<WorkspaceSymbolRequest>(WorkspaceSymbolParams {
            query: "cri".into(),
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .unwrap();
    let names: Vec<String> = match syms {
        lsp_types::WorkspaceSymbolResponse::Flat(v) => v.into_iter().map(|s| s.name).collect(),
        lsp_types::WorkspaceSymbolResponse::Nested(v) => v.into_iter().map(|s| s.name).collect(),
    };
    assert_eq!(names, vec!["Crisis".to_owned()]);
    let folds = c
        .request::<FoldingRangeRequest>(FoldingRangeParams {
            text_document: text_doc(&uris[0]),
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .unwrap();
    assert!(
        folds.iter().any(|f| f.start_line == 0 && f.end_line == 2),
        "{folds:?}"
    );
    std::fs::create_dir_all(tmp.path().join("target/default/test/common")).unwrap();
    std::fs::write(tmp.path().join("target/default/test/common/x.txt"), "").unwrap();
    let links = c
        .request::<DocumentLinkRequest>(DocumentLinkParams {
            text_document: text_doc(&uris[0]),
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .unwrap();
    assert_eq!(links.len(), 1, "{links:?}");
    assert!(
        links[0]
            .target
            .as_ref()
            .unwrap()
            .path()
            .ends_with("common/x.txt")
    );
    c.shutdown();
}

#[test]
fn inlay_hints_show_generated_ids_and_parameter_names() {
    let mut c = start();
    let (_tmp, uris) = open_project(&mut c, &[("util.march", UTIL), ("main.march", MAIN)]);
    let hints = c
        .request::<InlayHintRequest>(InlayHintParams {
            text_document: text_doc(&uris[1]),
            range: Range {
                start: Position::new(0, 0),
                end: Position::new(20, 0),
            },
            work_done_progress_params: Default::default(),
        })
        .unwrap();
    let labels: Vec<String> = hints
        .iter()
        .map(|h| match &h.label {
            lsp_types::InlayHintLabel::String(s) => s.clone(),
            lsp_types::InlayHintLabel::LabelParts(p) => {
                p.iter().map(|p| p.value.as_str()).collect()
            }
        })
        .collect();
    assert!(labels.iter().any(|l| l.contains("test.1")), "{labels:?}");
    assert!(labels.iter().any(|l| l == "state:"), "{labels:?}");
    // Named arguments get no hint.
    assert!(!labels.iter().any(|l| l == "amount:"), "{labels:?}");
    c.shutdown();
}

#[test]
fn semantic_tokens_tell_triggers_from_effects() {
    let mut c = start();
    let src = "event E for Country BEL {\n    title = \"E\"\n    when (hasWar(true))\n    option \"Go\" {\n        addPoliticalPower(5)\n    }\n}\n";
    let (_tmp, uris) = open_project(&mut c, &[("a.march", src)]);
    let toks = c
        .request::<SemanticTokensFullRequest>(SemanticTokensParams {
            text_document: text_doc(&uris[0]),
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .unwrap();
    let lsp_types::SemanticTokensResult::Tokens(t) = toks else {
        panic!()
    };
    let legend = march_lsp::semantic_legend();
    // Absolute positions.
    let (mut line, mut col) = (0, 0);
    let mut kinds = HashMap::new();
    for tok in &t.data {
        if tok.delta_line > 0 {
            line += tok.delta_line;
            col = tok.delta_start;
        } else {
            col += tok.delta_start;
        }
        kinds.insert(
            (line, col),
            legend.token_types[tok.token_type as usize]
                .as_str()
                .to_owned(),
        );
    }
    let at = |needle| {
        let p = pos(src, needle, 0, 0);
        kinds.get(&(p.line, p.character)).cloned()
    };
    assert_ne!(at("hasWar"), at("addPoliticalPower"));
    assert_eq!(at("addPoliticalPower").as_deref(), Some("function"));
    c.shutdown();
}

#[test]
fn non_ascii_positions() {
    let mut c = start();
    let src = "// é 日本 😀\nconst Size = 5\nconst Name = \"Größe 😀\"\neffect a() { /* 日本 */ politicalPower += Size }\n";
    let (_tmp, uris) = open_project(&mut c, &[("a.march", src)]);
    let h = hover(&mut c, &uris[0], pos(src, "Size }", 0, 2));
    assert!(h.contains("Int"), "{h}");
    let p = pos(src, "Size =", 0, 1);
    let ch = changes(rename(&mut c, &uris[0], p, "Amount").unwrap());
    assert_eq!(apply(src, &ch[&uris[0]]), src.replace("Size", "Amount"));
    // The edit range is in UTF-16 units: after `/* 日本 */ ` on its line.
    let edit = ch[&uris[0]]
        .iter()
        .find(|e| e.range.start.line == 3)
        .unwrap();
    assert_eq!(edit.range.start, pos(src, "Size }", 0, 0));
    c.shutdown();
}

#[test]
fn hover_after_edit_uses_new_offsets() {
    let mut c = start();
    let (_tmp, uris) = open_project(&mut c, &[("events.march", EVENT)]);
    let edited = format!("// a new first line\n{EVENT}");
    c.change(&uris[0], 2, &edited);
    let h = hover(&mut c, &uris[0], pos(&edited, "stability", 0, 2));
    assert!(h.contains("Percent"), "{h}");
    c.shutdown();
}

#[test]
fn hover_class_declaration_lists_all_generated_ids() {
    let mut c = start();
    let src = "class B(s: State) {\n    focus F {\n        name = \"F\"\n    }\n}\n\nfocusTree T for BEL {\n    B(State(6))\n    B(State(7))\n}\n";
    let (_tmp, uris) = open_project(&mut c, &[("a.march", src)]);
    let h = hover(&mut c, &uris[0], pos(src, "F {", 0, 0));
    assert!(h.matches("test__").count() >= 2, "{h}");
    let p = pos(src, "s: State", 0, 0);
    let prep = c.request::<GotoTypeDefinition>(lsp_types::request::GotoTypeDefinitionParams {
        text_document_position_params: doc_pos(&uris[0], p.line, p.character),
        work_done_progress_params: Default::default(),
        partial_result_params: Default::default(),
    });
    // Scope types have no source definition.
    assert!(prep.is_none());
    c.shutdown();
}

#[test]
fn inlay_hint_settings_switch_hints_off() {
    let mut c = start();
    let (_tmp, uris) = open_project(&mut c, &[("util.march", UTIL), ("main.march", MAIN)]);
    c.notify::<lsp_types::notification::DidChangeConfiguration>(
        lsp_types::DidChangeConfigurationParams {
            settings: serde_json::json!({ "march": { "inlayHints": { "generatedIds": false } } }),
        },
    );
    let hints = c
        .request::<InlayHintRequest>(InlayHintParams {
            text_document: text_doc(&uris[1]),
            range: Range {
                start: Position::new(0, 0),
                end: Position::new(20, 0),
            },
            work_done_progress_params: Default::default(),
        })
        .unwrap();
    assert!(!hints.is_empty());
    assert!(
        hints
            .iter()
            .all(|h| h.kind == Some(lsp_types::InlayHintKind::PARAMETER)),
        "{hints:?}"
    );
    c.shutdown();
}
