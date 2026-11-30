mod support;

use support::b::*;
use support::*;

#[test]
fn empty_input_checks_clean() {
    let out = run(vec![]);
    assert!(out.diagnostics.is_empty(), "{:#?}", out.diagnostics);
    assert!(out.items.is_empty());
    assert!(out.functions.is_empty());
    assert!(!out.has_errors());
}

#[test]
fn codegen_input_carries_items_functions_and_files() {
    let out = run(vec![decl_item(event(
        "Peace",
        vec![option("Good", vec![add_to(p("politicalPower"), int(50))])],
    ))]);
    assert_clean(&out);
    let cg = out.codegen_input(MOD);
    assert_eq!(cg.mod_id, MOD);
    assert_eq!(cg.items.len(), 1);
    assert_eq!(
        cg.files.get(&march_diagnostics::FileId(0)).map(String::as_str),
        Some("src/main.march")
    );
}
