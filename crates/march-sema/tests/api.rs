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

#[test]
fn program_for_checks_has_allows_externals_and_used_id_keys() {
    let src = "extern event KrCrisis = \"kaiserreich.123\"\n@allow(neverSet, neverFired)\nevent A for Country BEL {}\n";
    let mut inp = input(&[("main", src)]);
    inp.ids = march_project::ids::IdRegistry::load("[ids]\n\"main::Old\" = 9\n").unwrap();
    let out = check(&inp);
    assert_clean(&out);
    let p = out.program(MOD);
    assert_eq!(p.code.items.len(), 1);
    assert_eq!(p.allows.len(), 1);
    assert_eq!(p.allows[0].lints, vec!["neverSet", "neverFired"]);
    assert!(p.externals.contains("kaiserreich.123"));
    assert_eq!(p.used_id_keys.iter().collect::<Vec<_>>(), vec!["main::A"]);
    // Stale ids are march-check's job (W0702), not the checker's.
    assert!(!codes(&out).contains(&"W0702"));
}

#[test]
fn unknown_allow_names_are_w1107() {
    let src = "@allow(unusedFlag, W1101, missingLoc)\nevent A for Country BEL {}\n";
    let out = run(src);
    assert_clean(&out);
    let d: Vec<_> = out
        .diagnostics
        .iter()
        .filter(|d| d.code == "W1107")
        .collect();
    assert_eq!(d.len(), 1, "{:#?}", out.diagnostics);
    assert!(d[0].message.contains("`unusedFlag`"), "{}", d[0].message);
    assert_eq!(
        &src[d[0].primary.span.start as usize..d[0].primary.span.end as usize],
        "unusedFlag"
    );
    let help = d[0].help.as_deref().unwrap_or_default();
    assert!(
        help.contains("neverFired") && help.contains("missingIcon"),
        "{help}"
    );
}
