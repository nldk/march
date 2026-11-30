use march_diagnostics::{FileId, Span};
use march_project::naming::*;

#[test]
fn names() {
    assert_eq!(
        generated_name("belgium_rework", &NameOrigin::Own, &["BelgiumPeace"]),
        "belgium_rework__BelgiumPeace"
    );
    let lib = NameOrigin::Library {
        name: "focus_utils".into(),
        compat: "1".into(),
    };
    assert_eq!(
        generated_name("belgium_rework", &lib, &["do_thing"]),
        "belgium_rework__focus_utils_v1__do_thing"
    );
    assert_eq!(
        generated_name(
            "belgium_rework",
            &NameOrigin::Own,
            &["Belgium", "IndustryBranch", "Brabant", "Infra"]
        ),
        "belgium_rework__Belgium_IndustryBranch_Brabant_Infra"
    );
    // library names with hyphens are sanitised
    let lib = NameOrigin::Library {
        name: "focus-utils".into(),
        compat: "2".into(),
    };
    assert_eq!(generated_name("m", &lib, &["x"]), "m__focus_utils_v2__x");
}

#[test]
fn sanitize_unicode() {
    assert_eq!(sanitize("Liège"), "Liege");
    assert_eq!(sanitize("Ça_va"), "Ca_va");
    assert_eq!(sanitize("a b-c"), "a_b_c");
    assert_eq!(sanitize("a__b"), "a_b");
    assert_eq!(sanitize("日本"), "_");
    assert_eq!(sanitize("_x_"), "_x_");
}

#[test]
fn parts_never_produce_separator() {
    // `__` only ever appears as a separator, so ["a__b"] cannot equal ["a", "b"] with a separator
    assert_eq!(generated_name("m", &NameOrigin::Own, &["a__b"]), "m__a_b");
}

#[test]
fn collision() {
    let mut table = NameTable::default();
    let s1 = Span::new(FileId(0), 0, 5);
    let s2 = Span::new(FileId(1), 10, 15);
    let a = generated_name("m", &NameOrigin::Own, &["Liège"]);
    let b = generated_name("m", &NameOrigin::Own, &["Liege"]);
    table.insert(a, s1).unwrap();
    let err = table.insert(b, s2).unwrap_err();
    assert_eq!(err.code, "E0701");
    assert_eq!(err.primary.span, s2);
    assert_eq!(err.secondary[0].span, s1);
}

#[test]
fn part_edges_do_not_create_separators() {
    assert_eq!(
        generated_name("m", &NameOrigin::Own, &["a_", "b"]),
        "m__a_b"
    );
    assert_eq!(generated_name("m", &NameOrigin::Own, &["_x"]), "m__x");
    assert_eq!(generated_name("m", &NameOrigin::Own, &["x_"]), "m__x");
    let lib = NameOrigin::Library {
        name: "lib_".into(),
        compat: "1".into(),
    };
    assert_eq!(generated_name("m", &lib, &["y"]), "m__lib_v1__y");
}

#[test]
fn sanitize_folds_letters_nfd_misses() {
    assert_eq!(sanitize("Łódź"), "Lodz");
    assert_eq!(sanitize("Straße"), "Strasse");
    assert_eq!(sanitize("Øresund"), "Oresund");
    assert_eq!(sanitize("Æther"), "AEther");
}

#[test]
fn empty_segment_is_an_error() {
    assert_eq!(
        try_generated_name("m", &NameOrigin::Own, &["日本"]),
        Err(NameError::Empty("日本".into()))
    );
    assert_eq!(
        try_generated_name("m", &NameOrigin::Own, &["Ok"]).unwrap(),
        "m__Ok"
    );
}

#[test]
fn zero_x_libraries_include_minor() {
    let v03 = NameOrigin::library("focus-utils", &semver::Version::new(0, 3, 1));
    assert_eq!(generated_name("m", &v03, &["x"]), "m__focus_utils_v0_3__x");
    let v14 = NameOrigin::library("focus-utils", &semver::Version::new(1, 4, 0));
    assert_eq!(generated_name("m", &v14, &["x"]), "m__focus_utils_v1__x");
}

#[test]
fn empty_name_is_e0703() {
    use march_diagnostics::{FileId, Span};
    let err = try_generated_name("m", &NameOrigin::Own, &["日本"]).unwrap_err();
    assert_eq!(err.to_diagnostic(Span::new(FileId(0), 0, 1)).code, "E0703");
}
