//! `extend <construct> <game object> { … }` (contract 1 §9.2, language
//! gaps 2 Track A): changes to an object of the installed game, through a
//! pack construct declared `form extend`.

mod support;

use march_diagnostics::FileId;
use march_ir::ir::{DeclForm, IrArg, IrBlock};
use march_project::naming::NameOrigin;
use march_sema::{CheckInput, SourceInput};
use march_syntax::ast::{DeclName, ItemKind};
use support::*;

/// A keyword with a plain form (new objects) and a `form extend` (changes
/// to the game's objects), as a pack declares them.
const LIB: &str = r#"
construct gadget {
    name id prefixed
    field cost: Fixed = 1
    lower with hook "gadget"
}

construct gadget {
    form extend
    name object Technology
    body: patch
    field cost: Fixed
    field after: List<Technology>
    lower with hook "gadget"
}
"#;

fn lib_source(index: u32, text: &str) -> SourceInput {
    SourceInput {
        path: format!("lib/extra{index}.march"),
        module: format!("extra{index}"),
        file: FileId(90 + index),
        source: text.into(),
        ast: parse(FileId(90 + index), text),
        origin: NameOrigin::Library {
            name: "test".into(),
            compat: "1".into(),
        },
    }
}

fn input_with(lib: &str, files: &[(&str, &str)]) -> CheckInput {
    let mut inp = input(files);
    inp.pack_lib.push(lib_source(0, lib));
    inp
}

fn run_with(lib: &str, text: &str) -> march_sema::CheckOutput {
    check(&input_with(lib, &[("main", text)]))
}

#[test]
fn extend_construct_parses_and_type_extend_still_works() {
    let ast = parse(
        FileId(0),
        "extend Country { var x: Int }\n\nextend technology infantry_weapons1 { cost = 0.8 }\n",
    );
    assert!(matches!(ast.items[0].kind, ItemKind::Extend(_)));
    let ItemKind::Declaration(g) = &ast.items[1].kind else {
        panic!("not a declaration: {:?}", ast.items[1].kind);
    };
    assert!(g.extend);
    assert_eq!(g.keyword.text, "technology");
    assert!(matches!(&g.name, Some(DeclName::Ident(i)) if i.text == "infantry_weapons1"));
    assert_eq!(g.body.as_ref().map(Vec::len), Some(1));
}

#[test]
fn extend_lowers_through_the_form_extend_schema() {
    let out = run_with(
        LIB,
        "gadget Rifle { }\n\nextend gadget infantry_weapons1 {\n    cost = 0.8\n    after += [infantry_weapons2]\n}\n",
    );
    assert_clean(&out);
    let ext = decl(&out, "infantry_weapons1");
    assert_eq!(ext.form, DeclForm::Extend);
    assert_eq!(ext.construct, "gadget");
    assert!(ext.fields.contains_key("cost"));
    assert!(matches!(ext.blocks.get("after"), Some(IrBlock::Entries(e)) if e.len() == 1));
    // The plain form: a new object with its default filled.
    let plain = decl(&out, "m__Rifle");
    assert_eq!(plain.form, DeclForm::Plain);
    assert!(matches!(
        plain.fields.get("cost").map(|t| &t.node),
        Some(IrArg::Const(_))
    ));
}

#[test]
fn extend_of_a_construct_without_form_extend_is_e0614() {
    let out = run_with(LIB, "extend spirit X { }\n");
    let d = diag(&out, "E0614");
    assert!(
        d.message.contains("`spirit` cannot be extended"),
        "{}",
        d.message
    );
    assert!(d.message.contains("gadget"), "{}", d.message);
}

#[test]
fn form_extend_needs_name_object_and_patch_body() {
    let lib = r#"
construct gizmo {
    form extend
    name id prefixed
    body: patch
    lower with hook "gizmo"
}

construct doohickey {
    form extend
    name object Technology
    body: effect
    lower with hook "doohickey"
}
"#;
    let out = run_with(lib, "");
    let e0615: Vec<_> = out
        .diagnostics
        .iter()
        .filter(|d| d.code == "E0615")
        .collect();
    assert_eq!(e0615.len(), 2, "{:#?}", out.diagnostics);
    assert!(e0615.iter().any(|d| d.message.contains("name object")));
    assert!(e0615.iter().any(|d| d.message.contains("body: patch")));
}

#[test]
fn a_second_extend_of_the_same_object_is_e0612() {
    let out = check(&input_with(
        LIB,
        &[
            ("main", "extend gadget infantry_weapons1 { cost = 0.8 }\n"),
            ("other", "extend gadget infantry_weapons1 { cost = 0.5 }\n"),
        ],
    ));
    let d = diag(&out, "E0612");
    assert!(!d.secondary.is_empty(), "both places are named: {d:#?}");
    assert!(
        d.message.contains("a second `extend gadget`"),
        "{}",
        d.message
    );
}

#[test]
fn extend_with_a_type_name_after_extend_is_a_construct_extend() {
    // `extend gadget X` with no `form extend` for an unknown keyword is
    // E0614 too, not a parse error.
    let out = run_with(LIB, "extend nothing infantry_weapons1 { }\n");
    assert_code(&out, "E0614");
}
