//! Effect context: properties, scopes, game effects, statements, runtime
//! arithmetic, extend variables, raw blocks.
mod support;

use march_ir::ir::{IrArg, IrEffect, IrScopeRef, IrTrigger, VarOp};
use march_pdx::{Fixed, PdxValue};
use support::*;

fn int(i: i64) -> IrArg {
    IrArg::Const(PdxValue::Int(i))
}
fn fixed(t: i64) -> IrArg {
    IrArg::Const(PdxValue::Fixed(Fixed(t)))
}
fn ident(s: &str) -> IrArg {
    IrArg::Const(PdxValue::Ident(s.into()))
}

fn call(e: &IrEffect) -> (&str, &Vec<(String, IrArg)>) {
    match e {
        IrEffect::Call {
            game_name, args, ..
        } => (game_name, args),
        other => panic!("not a call: {other:?}"),
    }
}

fn effects_of(stmts: &str) -> Vec<IrEffect> {
    let out = run(&in_option(stmts));
    assert_clean(&out);
    option_effects(&out, "m.1").clone()
}

#[test]
fn property_add_assign() {
    let e = effects_of("politicalPower += 50");
    assert_eq!(
        call(&e[0]),
        ("add_political_power", &vec![("value".to_string(), int(50))])
    );
}

#[test]
fn property_sub_assign_negates() {
    let e = effects_of("warSupport -= 2%");
    assert_eq!(call(&e[0]).1[0].1, fixed(-20));
}

#[test]
fn link_scope_and_fixed_params() {
    let e = effects_of("capital.civilianFactories += 2");
    let IrEffect::Scoped { target, body, .. } = &e[0] else {
        panic!("{e:?}")
    };
    assert_eq!(*target, IrScopeRef::Path(vec!["capital_scope".into()]));
    let (name, args) = call(&body[0]);
    assert_eq!(name, "add_building_construction");
    assert_eq!(args[0], ("level".into(), int(2)));
    assert!(args.contains(&("type".into(), ident("industrial_complex"))));
}

#[test]
fn wrong_scope_is_e0301() {
    let out = run(&in_option("capital.politicalPower += 50"));
    assert_code(&out, "E0301");
}

#[test]
fn unit_mismatch_has_help() {
    let out = run(&in_option("stability += 5"));
    let d = diag(&out, "E0303");
    assert_eq!(d.help.as_deref(), Some("did you mean `5%`?"));
}

#[test]
fn add_only_property_rejects_decrease_e0306() {
    assert_code(&run(&in_option("capital.civilianFactories -= 1")), "E0306");
    assert_code(&run(&in_option("capital.civilianFactories += -1")), "E0306");
}

#[test]
fn effect_method_call_with_named_args() {
    let e = effects_of("capital.addBuildingConstruction(type: arms_factory, level: 1)");
    let IrEffect::Scoped { body, .. } = &e[0] else {
        panic!()
    };
    let (_, args) = call(&body[0]);
    assert_eq!(args[0], ("type".into(), ident("arms_factory")));
    assert_eq!(args[1], ("level".into(), int(1)));
}

#[test]
fn bad_arguments_are_e0307() {
    assert_code(
        &run(&in_option(
            "capital.addBuildingConstruction(type: arms_factory)",
        )),
        "E0307",
    );
    assert_code(
        &run(&in_option(
            "capital.addBuildingConstruction(type: x, level: 1, bogus: 2)",
        )),
        "E0307",
    );
}

#[test]
fn unknown_effect_is_e0201() {
    assert_code(&run(&in_option("frobnicate(1)")), "E0201");
}

#[test]
fn trigger_as_statement_is_e0310() {
    assert_code(&run(&in_option("hasFlag(x)\n")), "E0310");
}

#[test]
fn const_if_folds_runtime_if_lowers() {
    let e = effects_of("if (1 > 2) { politicalPower += 1 } else { politicalPower += 2 }");
    assert_eq!(e.len(), 1);
    assert_eq!(call(&e[0]).1[0].1, int(2));
    let e = effects_of("if (stability < 20%) { politicalPower += 1 }");
    let IrEffect::If {
        cond, then, els, ..
    } = &e[0]
    else {
        panic!("{e:?}")
    };
    assert!(matches!(cond, IrTrigger::Compare { .. }));
    assert_eq!(then.len(), 1);
    assert!(els.is_empty());
}

#[test]
fn for_over_iterator_lowers_to_iterate_with_filter() {
    let e = effects_of("for (s in ownedStates where (s.isCoastal)) {\n    s.dockyards += 1\n}");
    let IrEffect::Iterate {
        effect_form,
        filter,
        body,
        ..
    } = &e[0]
    else {
        panic!("{e:?}")
    };
    assert_eq!(effect_form, "every_owned_state");
    assert!(matches!(filter, Some(IrTrigger::Call { game_name, .. }) if game_name == "is_coastal"));
    // `s` is the iterated scope: no scope change inside.
    assert!(matches!(&body[0], IrEffect::Call { .. }), "{body:?}");
}

#[test]
fn outer_scope_inside_a_loop_uses_prev() {
    let e = effects_of("for (s in ownedStates) {\n    root.politicalPower += 1\n}");
    let IrEffect::Iterate { body, .. } = &e[0] else {
        panic!()
    };
    assert!(
        matches!(
            &body[0],
            IrEffect::Scoped {
                target: IrScopeRef::Root,
                ..
            }
        ),
        "{body:?}"
    );
    let e = effects_of("let c = this\nfor (s in ownedStates) {\n    c.politicalPower += 1\n}");
    let IrEffect::Iterate { body, .. } = &e[0] else {
        panic!()
    };
    assert!(
        matches!(
            &body[0],
            IrEffect::Scoped {
                target: IrScopeRef::Prev,
                ..
            }
        ),
        "{body:?}"
    );
}

#[test]
fn for_over_const_list_unrolls() {
    let e = effects_of("for (n in [1, 2, 3]) {\n    politicalPower += n\n}");
    assert_eq!(e.len(), 3);
    assert_eq!(call(&e[2]).1[0].1, int(3));
}

#[test]
fn while_at_runtime_is_e0403() {
    assert_code(
        &run(&in_option("while (true) { politicalPower += 1 }")),
        "E0403",
    );
}

#[test]
fn runtime_var_and_arithmetic_use_temps() {
    let e = effects_of("var x = 5\nx += 2\npoliticalPower += x");
    assert!(
        matches!(&e[0], IrEffect::SetTemp { value, .. } if *value == int(5)),
        "{e:?}"
    );
    assert!(matches!(&e[1], IrEffect::TempOp { op: VarOp::Add, .. }));
    let (_, args) = call(&e[2]);
    assert!(matches!(&args[0].1, IrArg::Var(_)));
}

#[test]
fn let_cannot_be_assigned_e0308() {
    assert_code(&run(&in_option("let x = 1\nx = 2")), "E0308");
}

#[test]
fn param_without_variable_support_rejects_runtime_e0401() {
    // add_building_construction's `type` is an ident without accepts_variable.
    let out = run(&in_option(
        "var x = 1\ncapital.addBuildingConstruction(type: x, level: 1)",
    ));
    assert!(out.has_errors());
}

#[test]
fn extend_var_ops_and_defaults() {
    let src = format!(
        "extend Country {{\n    var readiness: Percent = 0%\n}}\n{}",
        in_option("readiness += 5%\nBEL.readiness = 0%")
    );
    let out = run(&src);
    assert_clean(&out);
    let e = option_effects(&out, "m.1");
    assert_eq!(
        e[0],
        IrEffect::VarOp {
            op: VarOp::Add,
            name: "m__readiness".into(),
            value: fixed(50),
            span: match &e[0] {
                IrEffect::VarOp { span, .. } => *span,
                _ => unreachable!(),
            }
        }
    );
    assert!(matches!(&e[1], IrEffect::Scoped { target: IrScopeRef::Literal(t), .. } if t == "BEL"));
    assert_eq!(out.vars[0].name, "m__readiness");
    assert_eq!(out.vars[0].default, fixed(0));
}

#[test]
fn extend_var_defaults_are_set_at_game_start() {
    // Countries and states are set when a game starts (`every_country` /
    // `every_state` in the pack's startup effects); HOI4 has no effect
    // over every character from any scope, so those stay E0311.
    for (scope, decl, bad) in [
        ("Country", "var a: Percent = 10%", false),
        ("Country", "var a: Int = 5", false),
        ("Country", "var a: Bool = true", false),
        ("State", "var a: Int = 5", false),
        ("Country", "var a: Int = 0", false),
        ("Character", "var a: Int = 5", true),
        ("Character", "var a: Int = 0", false),
    ] {
        let out = run(&format!("extend {scope} {{\n    {decl}\n}}\n"));
        let codes = codes(&out);
        assert_eq!(codes.contains(&"E0311"), bad, "{scope} {decl}: {codes:?}");
    }
    let out = run("extend Country {\n    var a: Percent = 10%\n    var b: Int\n}\n");
    assert!(out.vars[0].needs_init());
    assert!(!out.vars[1].needs_init());
    assert_eq!(out.codegen_input("m").vars, out.vars);
    let out = run("extend Character {\n    var a: Int = 5\n}\n");
    let d = diag(&out, "E0311");
    assert!(d.message.contains("Character"), "{}", d.message);
}

/// The HOI4 initialiser, through code generation. Vanilla sets starting
/// variables in `on_startup` (`common/on_actions/00_on_actions.txt`:
/// `set_variable = { RAJ_agrarian_society_value = -0.70 }`).
#[test]
fn extend_var_defaults_in_hoi4_on_startup() {
    let out = run(
        "extend Country {\n    var readiness: Percent = 10%\n    var zero: Int\n}\n\
         extend State {\n    var supply: Int = 3\n}\n",
    );
    assert_clean(&out);
    let pack = pack();
    let code = march_codegen::generate(&out.codegen_input("m"), &out.construct_registry(), &pack);
    assert!(code.diagnostics.is_empty(), "{:?}", code.diagnostics);
    let file = code
        .files
        .iter()
        .find(|f| f.path == "common/on_actions/m_on_actions.txt")
        .expect("on_actions file");
    let text = String::from_utf8(file.bytes.clone()).unwrap();
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    assert_eq!(
        flat,
        "on_actions = { on_startup = { effect = { \
         every_country = { set_variable = { m__readiness = 0.1 } } \
         every_state = { set_variable = { m__supply = 3 } } } } }"
    );
}

#[test]
fn raw_block_interpolates_refs_scopes_and_numbers() {
    let src = format!(
        "const N = 5%\n{}",
        in_option("paradox { a = ${N} b = ${BEL} c = ${30 days} }")
    );
    let out = run(&src);
    assert_clean(&out);
    match &option_effects(&out, "m.1")[0] {
        IrEffect::Raw { text, .. } => assert_eq!(text.trim(), "a = 0.05 b = BEL c = 30"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn raw_block_with_runtime_value_is_e0401() {
    assert_code(&run(&in_option("paradox { a = ${stability} }")), "E0401");
}

#[test]
fn comptime_block_in_effects_unrolls_statements() {
    let e = effects_of(
        "comptime {\n    for (i in range(0, 2)) {\n        politicalPower += i\n    }\n}",
    );
    assert_eq!(e.len(), 2);
}

#[test]
fn effect_at_compile_time_is_e0406() {
    assert_code(
        &run("comptime fn f() -> Int {\n    politicalPower += 1\n    return 1\n}\n"),
        "E0406",
    );
}

#[test]
fn this_outside_a_scope_is_e0301() {
    assert_code(&run("const X = this\n"), "E0301");
}
