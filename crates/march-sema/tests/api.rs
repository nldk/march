mod support;

use support::*;

#[test]
fn empty_input_checks_clean() {
    let out = run("");
    assert!(out.diagnostics.is_empty(), "{:#?}", out.diagnostics);
    assert!(out.items.is_empty());
    assert!(out.functions.is_empty());
    assert!(!out.has_errors());
}

#[test]
fn codegen_input_carries_items_and_files() {
    let out = run(&in_option("politicalPower += 50"));
    assert_clean(&out);
    let cg = out.codegen_input(MOD);
    assert_eq!(cg.mod_id, MOD);
    assert_eq!(cg.items.len(), 1);
    assert_eq!(
        cg.files
            .get(&march_diagnostics::FileId(0))
            .map(String::as_str),
        Some("src/main.march")
    );
}

#[test]
fn pack_lib_schemas_parse() {
    // The test pack's lib must itself parse and check cleanly.
    let out = run("");
    assert!(!out.has_errors(), "{:#?}", out.diagnostics);
}
