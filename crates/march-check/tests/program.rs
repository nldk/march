mod common;

use common::*;
use march_codegen::Item;
use march_diagnostics::{FileId, Span};
use march_ir::LoweringOutput;
use march_ir::ir::IrLoc;

#[test]
fn decls_include_children_in_source_order() {
    let mut tree = decl("focusTree", "m__T", sp(0, 100));
    tree.children = vec![
        decl("focus", "m__A", sp(10, 20)),
        decl("focus", "m__B", sp(30, 40)),
    ];
    let p = program(vec![tree, decl("event", "m.1", sp(200, 300))]);
    let ids: Vec<&str> = p.decls().iter().map(|d| d.generated_id.as_str()).collect();
    assert_eq!(ids, ["m__T", "m__A", "m__B", "m.1"]);
}

#[test]
fn allow_matches_name_or_code_inside_its_span() {
    let mut p = program(vec![]);
    p.allows = vec![allow(sp(10, 50), &["neverFired", "W1104"])];
    assert!(p.is_allowed("neverFired", "W1101", sp(20, 30)));
    assert!(p.is_allowed("neverChecked", "W1104", sp(10, 50)));
    assert!(
        !p.is_allowed("missingLoc", "W1105", sp(20, 30)),
        "other lint"
    );
    assert!(
        !p.is_allowed("neverFired", "W1101", sp(40, 60)),
        "not inside"
    );
    assert!(
        !p.is_allowed("neverFired", "W1101", Span::new(FileId(2), 20, 30)),
        "other file"
    );
}

#[test]
fn loc_entries_come_from_everywhere() {
    let loc = |k: &str| IrLoc {
        key: k.into(),
        text: "x".into(),
        span: sp(0, 1),
    };
    let mut p = program(vec![]);
    p.code.loc = vec![loc("a")];
    p.code.items = vec![
        Item::Decl {
            decl: decl("event", "m.1", sp(0, 1)),
            loc: vec![loc("b")],
        },
        Item::Lowered {
            output: LoweringOutput {
                files: Vec::new(),
                loc: vec![loc("d")],
                ..Default::default()
            },
            loc: vec![loc("c")],
            span: sp(0, 1),
        },
    ];
    let keys: Vec<&str> = p.loc_entries().iter().map(|l| l.key.as_str()).collect();
    assert_eq!(keys, ["a", "b", "c", "d"]);
}
