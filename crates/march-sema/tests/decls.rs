//! Generic declarations: schemas, for clauses, fields, clauses, children,
//! localisation keys, IDs, layout.
mod support;

use march_ir::ir::{IrArg, IrClause, IrScopeRef, LayoutHint, RefExpr};
use march_pdx::PdxValue;
use march_project::ids::IdRegistry;
use support::*;

#[test]
fn event_gets_numeric_id_and_loc_keys() {
    let out = run(
        "event A for Country BEL {\n    title = \"Hi\"\n    option \"OK\" { politicalPower += 1 }\n}\n",
    );
    assert_clean(&out);
    let e = decl(&out, "m.1");
    assert_eq!(e.for_scope.as_deref(), Some("Country"));
    assert_eq!(e.for_target, Some(IrScopeRef::Literal("BEL".into())));
    assert_eq!(e.children[0].generated_id, "m.1.option1");
    let march_codegen::Item::Decl { loc, .. } = &out.items[0] else {
        panic!()
    };
    let keys: Vec<_> = loc
        .iter()
        .map(|l| (l.key.as_str(), l.text.as_str()))
        .collect();
    assert_eq!(keys, vec![("m.1.title", "Hi"), ("m.1.option1", "OK")]);
    assert_eq!(out.ids.get("main::A"), Some(1));
}

#[test]
fn empty_string_fields_have_no_loc() {
    let out = run("event A for Country BEL {\n    title = \"\"\n}\n");
    assert_clean(&out);
    assert_eq!(
        decl(&out, "m.1").fields["title"].node,
        IrArg::Const(PdxValue::Str(String::new()))
    );
}

#[test]
fn numeric_ids_are_stable_and_pinnable() {
    let mut inp = input(&[(
        "main",
        "event A for Country BEL {}\nevent B for Country BEL {}\n@id(12)\nevent C for Country BEL {}\n",
    )]);
    inp.ids = IdRegistry::load("next = 6\n[ids]\n\"main::B\" = 5\n").unwrap();
    let out = check(&inp);
    assert_clean(&out);
    decl(&out, "m.5");
    decl(&out, "m.6");
    decl(&out, "m.12");
    assert_eq!(out.ids.get("main::A"), Some(6));
}

#[test]
fn pinning_a_taken_number_is_e0702() {
    let mut inp = input(&[("main", "@id(5)\nevent A for Country BEL {}\n")]);
    inp.ids = IdRegistry::load("[ids]\n\"main::B\" = 5\n").unwrap();
    assert_code(&check(&inp), "E0702");
}

#[test]
fn renamed_from_keeps_the_number() {
    let mut inp = input(&[("main", "@renamedFrom(Old)\nevent New for Country BEL {}\n")]);
    inp.ids = IdRegistry::load("[ids]\n\"main::Old\" = 7\n").unwrap();
    let out = check(&inp);
    assert_clean(&out);
    decl(&out, "m.7");
}

#[test]
fn renamed_from_another_module_takes_a_string() {
    // Moved from module `events.old` (contract 3 §4).
    let mut inp = input(&[(
        "main",
        "@renamedFrom(\"events.old::BelgiumPeace\")\nevent Peace for Country BEL {}\n",
    )]);
    inp.ids = IdRegistry::load("[ids]\n\"events.old::BelgiumPeace\" = 9\n").unwrap();
    let out = check(&inp);
    assert_clean(&out);
    decl(&out, "m.9");
    assert_eq!(out.ids.get("main::Peace"), Some(9));
    assert_eq!(out.ids.get("events.old::BelgiumPeace"), None);

    // Same module, as a string.
    let mut inp = input(&[(
        "main",
        "@renamedFrom(\"Old\")\nevent New for Country BEL {}\n",
    )]);
    inp.ids = IdRegistry::load("[ids]\n\"main::Old\" = 7\n").unwrap();
    decl(&check(&inp), "m.7");
}

#[test]
fn renamed_focus_from_a_string_keeps_its_name() {
    let out = run(
        "focusTree T for BEL {\n    @renamedFrom(\"focus.old::Industry\")\n    focus Factories { name = \"F\" }\n}\n",
    );
    assert_clean(&out);
    decl(&out, "m__Industry");
}

#[test]
fn bad_id_attribute_is_e0704() {
    assert_code(&run("@id(\"x\")\nevent A for Country BEL {}\n"), "E0704");
    assert_code(
        &run("focusTree T for BEL {\n    @id(3)\n    focus F { name = \"F\" }\n}\n"),
        "E0704",
    );
}

#[test]
fn focus_ids_are_prefixed_and_pinnable() {
    let out = run(
        "focusTree T for BEL {\n    focus Industry { name = \"I\" }\n    @id(\"exact\")\n    focus Other { name = \"O\" }\n}\n",
    );
    assert_clean(&out);
    decl(&out, "m__T");
    decl(&out, "m__Industry");
    decl(&out, "exact");
}

#[test]
fn colliding_generated_names_are_e0701() {
    let out = run(
        "focusTree T for BEL {\n    focus \"Liège\" { name = \"a\" }\n    focus Liege { name = \"b\" }\n}\n",
    );
    let d = diag(&out, "E0701");
    assert_eq!(d.secondary.len(), 1);
}

#[test]
fn empty_generated_name_is_e0703() {
    assert_code(
        &run("focusTree T for BEL {\n    focus \"日本\" { name = \"a\" }\n}\n"),
        "E0703",
    );
}

#[test]
fn for_clause_rules_e0603() {
    assert_code(&run("event A {}\n"), "E0603");
    assert_code(&run("focusTree T for State(6) {}\n"), "E0603");
    assert_code(
        &run("focusTree T for Country BEL {\n    focus F for BEL { name = \"F\" }\n}\n"),
        "E0603",
    );
    assert_clean(&run("focusTree T for Country BEL {}\n"));
}

#[test]
fn state_event_target() {
    let out = run("event A for State State(6) {}\n");
    assert_clean(&out);
    let e = decl(&out, "m.1");
    assert_eq!(e.for_scope.as_deref(), Some("State"));
    assert_eq!(e.for_target, Some(IrScopeRef::Literal("6".into())));
}

#[test]
fn unknown_construct_is_e0601() {
    assert_code(&run("frobnicate X for BEL {}\n"), "E0601");
}

#[test]
fn children_must_be_allowed_e0607() {
    assert_code(&run("option \"x\" {}\n"), "E0607");
    assert_code(
        &run("focusTree T for BEL {\n    option \"x\" {}\n}\n"),
        "E0607",
    );
    assert_code(&run("widget W {\n    cap { }\n    cap { }\n}\n"), "E0607");
}

#[test]
fn missing_required_field_is_e0605() {
    assert_code(&run("focusTree T for BEL {\n    focus F {}\n}\n"), "E0605");
}

#[test]
fn unknown_field_in_decls_body_is_e0606() {
    assert_code(
        &run("event A for Country BEL {\n    colour = 3\n}\n"),
        "E0606",
    );
}

#[test]
fn field_type_is_checked() {
    assert_code(
        &run(
            "focusTree T for BEL {\n    focus F {\n        name = \"F\"\n        time = 70\n    }\n}\n",
        ),
        "E0303",
    );
}

#[test]
fn clause_or_call() {
    // clause in the body
    let out = run("event A for Country BEL {\n    when(atWar)\n}\n");
    assert_clean(&out);
    assert!(decl(&out, "m.1").clauses.contains_key("when"));
    // call in an effect body
    let out = run("event A for Country BEL {\n    option \"O\" {\n        addIdeas(x)\n    }\n}\n");
    assert!(!codes(&out).contains(&"E0604"));
    // neither
    assert_code(
        &run("event A for Country BEL {\n    bogus(1)\n}\n"),
        "E0604",
    );
}

#[test]
fn refs_clauses_build_ref_expressions_with_forward_references() {
    let out = run(
        "focusTree T for BEL {\n    focus A requires (B && (C || D)) { name = \"A\" }\n    focus B { name = \"B\" }\n    focus C { name = \"C\" }\n    focus D excludes (C) { name = \"D\" }\n}\n",
    );
    assert_clean(&out);
    let IrClause::Refs(r) = &decl(&out, "m__A").clauses["requires"] else {
        panic!()
    };
    assert_eq!(
        *r,
        RefExpr::And(vec![
            RefExpr::Id("m__B".into()),
            RefExpr::Or(vec![RefExpr::Id("m__C".into()), RefExpr::Id("m__D".into())])
        ])
    );
}

#[test]
fn refs_of_the_wrong_kind_are_e0302() {
    let out = run(
        "event E for Country BEL {}\nfocusTree T for BEL {\n    focus A requires (E) { name = \"A\" }\n}\n",
    );
    assert_code(&out, "E0302");
}

#[test]
fn trigger_clause_in_header() {
    let out = run("focusTree T for BEL {\n    focus A available (!atWar) { name = \"A\" }\n}\n");
    assert_clean(&out);
    assert!(matches!(
        decl(&out, "m__A").clauses["available"],
        IrClause::Trigger(_)
    ));
}

#[test]
fn layout_hints() {
    let out = run(
        "focusTree T for BEL {\n    focus R { name = \"R\" }\n    @layout(below: R)\n    focus A { name = \"A\" }\n    @layout(x: 4, y: 0)\n    focus B { name = \"B\" }\n}\n",
    );
    assert_clean(&out);
    assert_eq!(
        decl(&out, "m__A").layout,
        Some(LayoutHint::Below("m__R".into()))
    );
    assert_eq!(
        decl(&out, "m__B").layout,
        Some(LayoutHint::At { x: 4, y: 0 })
    );
}

#[test]
fn layout_on_a_construct_without_layout_is_e0608() {
    assert_code(
        &run("@layout(x: 1, y: 1)\nevent A for Country BEL {}\n"),
        "E0608",
    );
    assert_code(
        &run("focusTree T for BEL {\n    @layout(x: 1)\n    focus A { name = \"A\" }\n}\n"),
        "E0608",
    );
}

#[test]
fn layout_offset_form() {
    let out = run(
        "focusTree T for BEL {\n    focus R { name = \"R\" }\n    @layout(dx: -2, dy: 1)\n    focus A { name = \"A\" }\n    @layout(dx: 3)\n    focus B { name = \"B\" }\n}\n",
    );
    assert_clean(&out);
    assert_eq!(
        decl(&out, "m__A").layout,
        Some(LayoutHint::Offset { dx: -2, dy: 1 })
    );
    assert_eq!(
        decl(&out, "m__B").layout,
        Some(LayoutHint::Offset { dx: 3, dy: 0 })
    );
    assert_code(
        &run("focusTree T for BEL {\n    @layout(dx: 1, x: 2)\n    focus A { name = \"A\" }\n}\n"),
        "E0608",
    );
    assert_code(
        &run(
            "focusTree T for BEL {\n    focus R { name = \"R\" }\n    @layout(dx: 1, below: R)\n    focus A { name = \"A\" }\n}\n",
        ),
        "E0608",
    );
}

#[test]
fn runtime_value_in_a_declaration_name_is_e0401() {
    let out = run(
        "focusTree T for BEL {\n    comptime {\n        let s = BEL.stability\n        focus \"F_${s}\" { name = \"F\" }\n    }\n}\n",
    );
    assert_code(&out, "E0401");
}

#[test]
fn conditional_entries() {
    let src = "focusTree T for BEL {\n    @if(debug) {\n        focus D { name = \"D\" }\n    }\n    @debugOnly\n    focus E { name = \"E\" }\n}\n";
    assert_eq!(decl(&run(src), "m__T").children.len(), 0);
    assert_eq!(decl(&run_debug(src), "m__T").children.len(), 2);
}

#[test]
fn effect_body_field_is_an_assignment() {
    // `x = v` in an effect body that has no field `x` is an assignment.
    let out = run(
        "extend Country {\n    var r: Int = 0\n}\nevent A for Country BEL {\n    option \"O\" {\n        r = 3\n    }\n}\n",
    );
    assert_clean(&out);
}

#[test]
fn state_scoped_construct_blocks_run_in_state_scope() {
    assert_clean(&run(
        "statePlan P for State(6) {\n    plan { civilianFactories += 1 }\n}\n",
    ));
    assert_code(
        &run("statePlan P for State(6) {\n    plan { politicalPower += 1 }\n}\n"),
        "E0301",
    );
}

#[test]
fn icon_keys_name_the_project_icons() {
    // icons/focus/industry.png and icons/army/tank.png were built as
    // `m__industry` and `m__army_tank`; other names stay as written.
    let mut inp = input(&[(
        "main",
        "focusTree T for BEL {\n    focus A { name = \"A\"\n        icon = industry }\n    focus B { name = \"B\"\n        icon = army_tank }\n    focus C { name = \"C\"\n        icon = goal_generic_production }\n    focus D { name = \"D\"\n        icon = m__industry }\n}\n",
    )]);
    inp.icons = vec!["m__industry".into(), "m__army_tank".into()];
    let out = check(&inp);
    assert_clean(&out);
    let icon = |id: &str| match &decl(&out, id).fields["icon"].node {
        march_ir::ir::IrArg::Const(march_pdx::PdxValue::Ident(s)) => s.clone(),
        other => panic!("{other:?}"),
    };
    assert_eq!(icon("m__A"), "m__industry");
    assert_eq!(icon("m__B"), "m__army_tank");
    assert_eq!(icon("m__C"), "goal_generic_production");
    assert_eq!(icon("m__D"), "m__industry");
}

fn tree(focuses: &str) -> String {
    format!(
        "focusTree T for BEL {{\n{focuses}    focus B {{ name = \"B\" }}\n    focus C {{ name = \"C\" }}\n}}\n"
    )
}

#[test]
fn and_in_an_alternatives_clause_is_e0302() {
    let out = run(&tree("    focus A excludes (B && C) { name = \"A\" }\n"));
    let d = diag(&out, "E0302");
    assert!(d.message.contains("`||`"), "{}", d.message);
    assert_clean(&run(&tree(
        "    focus A excludes (B || C) { name = \"A\" }\n",
    )));
}

#[test]
fn negated_reference_is_one_clear_error() {
    let out = run(&tree("    focus A requires (!B) { name = \"A\" }\n"));
    assert_eq!(errors(&out).len(), 1, "{:#?}", out.diagnostics);
    assert!(diag(&out, "E0302").message.contains("`!`"));
}

#[test]
fn reference_to_a_child_of_another_parent_is_e0610() {
    let src = "focusTree T for BEL {\n    focus A { name = \"A\" }\n}\nfocusTree U for BEL {\n    focus X requires (A) { name = \"X\" }\n}\n";
    let out = run(src);
    let d = diag(&out, "E0610");
    assert!(d.message.contains("m__T"), "{}", d.message);
}

#[test]
fn unknown_mods_key_is_e0407() {
    let src = "@if(mod(\"kaiserreihc\")) {\n    const X = 1\n}\n@if(mod(\"kaiserreich\")) {\n    const Y = 1\n}\n";
    let mut inp = input(&[("main", src)]);
    inp.variant.known_mods = Some(vec!["kaiserreich".into()]);
    let out = check(&inp);
    let d = diag(&out, "E0407");
    assert!(
        d.help.as_deref().unwrap_or("").contains("`kaiserreich`"),
        "{d:#?}"
    );
    assert_eq!(errors(&out).len(), 1, "{:#?}", out.diagnostics);
    // Without a manifest (tests, scratch files) nothing is checked.
    assert_clean(&run(src));
}
