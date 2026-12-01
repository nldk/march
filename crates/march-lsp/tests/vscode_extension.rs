//! The VS Code extension's JSON files parse and cover the language
//! (contract 1 §2). The grammar's regexes are exercised by the extension's
//! own `npm test` (Oniguruma); this checks structure and coverage.

use serde_json::Value;
use std::path::{Path, PathBuf};

fn ext_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../editors/vscode")
}

fn json(rel: &str) -> Value {
    let path = ext_dir().join(rel);
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{rel}: {e}"));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("{rel} is not valid JSON: {e}"))
}

/// Every `match`/`begin`/`end` regex in the grammar.
fn regexes(v: &Value, out: &mut Vec<String>) {
    match v {
        Value::Object(map) => {
            for (k, v) in map {
                match (k.as_str(), v) {
                    ("match" | "begin" | "end", Value::String(s)) => out.push(s.clone()),
                    _ => regexes(v, out),
                }
            }
        }
        Value::Array(a) => a.iter().for_each(|v| regexes(v, out)),
        _ => {}
    }
}

const KEYWORDS: &[&str] = &[
    "import",
    "pub",
    "let",
    "var",
    "const",
    "effect",
    "trigger",
    "comptime",
    "fn",
    "class",
    "extend",
    "construct",
    "extern",
    "static",
    "assert",
    "if",
    "else",
    "for",
    "in",
    "where",
    "while",
    "return",
    "true",
    "false",
    "paradox",
    "this",
];

#[test]
fn grammar_covers_every_keyword() {
    let g = json("syntaxes/march.tmLanguage.json");
    assert_eq!(g["scopeName"], "source.march");
    let mut all = Vec::new();
    regexes(&g, &mut all);
    for kw in KEYWORDS {
        let listed = all.iter().any(|r| {
            [
                format!("({kw}|"),
                format!("|{kw}|"),
                format!("|{kw})"),
                format!("({kw})"),
            ]
            .iter()
            .any(|p| r.contains(p.as_str()))
        });
        assert!(listed, "keyword `{kw}` not in any grammar rule");
    }
}

#[test]
fn grammar_has_rules_for_lexical_features() {
    let g = json("syntaxes/march.tmLanguage.json");
    let repo = &g["repository"];
    let text = |key: &str| {
        let v = &repo[key];
        assert!(!v.is_null(), "repository has no `{key}` rule");
        v.to_string()
    };
    assert!(text("doc-comment").contains("comment.line.documentation"));
    assert!(text("block-comment").contains("#block-comment"), "nests");
    assert!(text("string").contains("#interpolation"));
    assert!(text("interpolation").contains("\\\\$\\\\{"));
    assert!(text("raw-block").contains("#paradox-content"));
    assert!(text("paradox-content").contains("#interpolation"));
    assert!(text("raw-block").contains("meta.embedded.block.paradox"));
    assert!(text("paradox-content").contains("comment.line.number-sign"));
    assert!(text("attribute").contains('@'));
    assert!(text("number").contains("days"));
    assert!(text("number").contains('%'));
}

#[test]
fn package_json_contributes_language_grammar_and_settings() {
    let p = json("package.json");
    let lang = &p["contributes"]["languages"][0];
    assert_eq!(lang["id"], "march");
    assert!(
        lang["extensions"]
            .as_array()
            .unwrap()
            .contains(&Value::from(".march"))
    );
    let config = lang["configuration"].as_str().unwrap();
    assert!(ext_dir().join(config).is_file(), "{config}");
    let grammar = &p["contributes"]["grammars"][0];
    assert_eq!(grammar["language"], "march");
    assert_eq!(grammar["scopeName"], "source.march");
    let path = grammar["path"].as_str().unwrap();
    assert!(ext_dir().join(path).is_file(), "{path}");
    let settings = &p["contributes"]["configuration"]["properties"];
    assert_eq!(settings["march.serverPath"]["default"], "march");
    assert_eq!(p["main"], "./out/extension.js");
    assert!(ext_dir().join("src/extension.ts").is_file());
}

#[test]
fn language_configuration_has_comments_and_brackets() {
    let c = json("language-configuration.json");
    assert_eq!(c["comments"]["lineComment"], "//");
    assert_eq!(c["comments"]["blockComment"][0], "/*");
    let brackets = c["brackets"].to_string();
    for b in ["{", "(", "["] {
        assert!(brackets.contains(b), "{brackets}");
    }
    assert!(c["autoClosingPairs"].to_string().contains("\\\""));
}

#[test]
fn inlay_hint_settings_reach_the_server() {
    let p = json("package.json");
    let props = &p["contributes"]["configuration"]["properties"];
    for key in [
        "march.inlayHints.generatedIds",
        "march.inlayHints.parameterNames",
    ] {
        assert_eq!(props[key]["type"], "boolean", "{key}");
        assert_eq!(props[key]["default"], true, "{key}");
    }
    let ext = std::fs::read_to_string(ext_dir().join("src/extension.ts")).unwrap();
    assert!(ext.contains("initializationOptions: { inlayHints: inlayHints() }"));
    assert!(ext.contains("configurationSection: \"march\""));
}
