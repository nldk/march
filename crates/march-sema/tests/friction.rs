//! Fixes for friction the showcase mod ran into: imports of declarations by
//! name, visibility of nested declarations and `extend` members, Bool
//! variables, bare method calls, calls in other scopes.
mod support;

use march_ir::ir::{IrArg, IrEffect, IrTrigger};
use march_pdx::PdxValue;
use support::*;

const EVENTS: &str = "pub event DeManPlan for Country BEL {\n    title = \"T\"\n    desc = \"D\"\n    option \"O\" { politicalPower += 1 }\n}\n";

#[test]
fn import_event_by_name() {
    let out = check(&input(&[
        ("events.politics", EVENTS),
        (
            "main",
            "import events.politics.{DeManPlan}\nevent E for Country BEL {\n    title = \"T\"\n    desc = \"D\"\n    option \"O\" { fire(DeManPlan) }\n}\n",
        ),
    ]));
    assert_clean(&out);
}

#[test]
fn import_by_name_from_a_later_module() {
    // `a` sorts before `z.events`: its imports are resolved before the
    // declarations of `z.events` got their names.
    let out = check(&input(&[
        ("z.events", EVENTS),
        (
            "a",
            "import z.events.DeManPlan\nevent E for Country BEL {\n    title = \"T\"\n    desc = \"D\"\n    option \"O\" { fire(DeManPlan) }\n}\n",
        ),
    ]));
    assert_clean(&out);
}

#[test]
fn import_of_focus_of_a_public_tree_by_name() {
    let out = check(&input(&[
        (
            "tree",
            "pub focusTree T for BEL {\n    focus A { name = \"A\" }\n}\n",
        ),
        (
            "main",
            "import tree.{A}\nevent E for Country BEL {\n    title = \"T\"\n    desc = \"D\"\n    option \"O\" when (paradox { has_completed_focus = ${A} }) { politicalPower += 1 }\n}\n",
        ),
    ]));
    assert_clean(&out);
}

#[test]
fn import_of_unknown_name_still_e0201() {
    let out = check(&input(&[
        ("events.politics", EVENTS),
        ("main", "import events.politics.{Nope}\n"),
    ]));
    assert_eq!(
        diag(&out, "E0201").message,
        "module `events.politics` has no item `Nope`"
    );
}

#[test]
fn import_of_private_event_is_e0202() {
    let out = check(&input(&[
        ("events.politics", &EVENTS[4..]),
        ("main", "import events.politics.{DeManPlan}\n"),
    ]));
    assert_eq!(
        diag(&out, "E0202").message,
        "`DeManPlan` is private to module `events.politics`; mark it `pub`"
    );
}

#[test]
fn pub_focus_inside_a_private_tree_is_importable() {
    let out = check(&input(&[
        (
            "tree",
            "focusTree T for BEL {\n    pub focus A { name = \"A\" }\n    focus B { name = \"B\" }\n}\n",
        ),
        ("main", "import tree.{A}\nimport tree.{B}\n"),
    ]));
    let errs = errors(&out);
    assert_eq!(errs.len(), 1, "{errs:#?}");
    assert_eq!(
        errs[0].message,
        "`B` is private to module `tree`; mark it `pub`"
    );
}

#[test]
fn private_extend_method_from_another_module_says_private() {
    let out = check(&input(&[
        (
            "common",
            "extend Country {\n    var hidden: Int = 0\n    effect secret() { politicalPower += 1 }\n}\n",
        ),
        ("main", &in_option("this.secret()\nthis.hidden += 1")),
    ]));
    let msgs: Vec<&str> = errors(&out).iter().map(|d| d.message.as_str()).collect();
    assert!(
        msgs.contains(&"`secret` is private to module `common`; mark it `pub`"),
        "{msgs:#?}"
    );
    assert!(
        msgs.contains(&"`hidden` is private to module `common`; mark it `pub`"),
        "{msgs:#?}"
    );
    assert!(out.diagnostics.iter().all(|d| d.code != "E0301"));
}

#[test]
fn pub_on_one_extend_member() {
    let out = check(&input(&[
        (
            "common",
            "extend Country {\n    pub var shown: Int = 0\n    pub effect open() { politicalPower += 1 }\n}\n",
        ),
        ("main", &in_option("this.open()\nshown += 1")),
    ]));
    assert_clean(&out);
}

// ---- Bool variables (0/1) -------------------------------------------------

const BANNED: &str = "extend Country {\n    var banned: Bool = false\n}\n";

fn bool_var_program(stmts: &str) -> String {
    format!("{BANNED}{}", in_option(stmts))
}

#[test]
fn assigning_a_bool_variable_writes_one_or_zero() {
    let out = run(&bool_var_program("banned = true\nBEL.banned = false"));
    assert_clean(&out);
    let e = option_effects(&out, "m.1");
    assert_eq!(
        e[0],
        IrEffect::SetVar {
            name: "m__banned".into(),
            value: IrArg::Const(PdxValue::Int(1)),
            span: match &e[0] {
                IrEffect::SetVar { span, .. } => *span,
                _ => panic!("{e:?}"),
            },
        }
    );
    let IrEffect::Scoped { body, .. } = &e[1] else {
        panic!("{e:?}")
    };
    assert!(
        matches!(
            &body[0],
            IrEffect::SetVar {
                value: IrArg::Const(PdxValue::Int(0)),
                ..
            }
        ),
        "{body:?}"
    );
}

#[test]
fn a_bool_variable_is_a_condition() {
    let text = format!(
        "{BANNED}event E for Country BEL {{\n    title = \"T\"\n    desc = \"D\"\n    option \"A\" when (banned) {{ politicalPower += 1 }}\n    option \"B\" when (!banned) {{ politicalPower += 1 }}\n}}\n"
    );
    let out = run(&text);
    assert_clean(&out);
    let a = decl(&out, "m.1.option1");
    let b = decl(&out, "m.1.option2");
    let cond = |d: &march_ir::ir::IrDecl| match d.clauses.get("when") {
        Some(march_ir::ir::IrClause::Trigger(t)) => t.clone(),
        other => panic!("{other:?}"),
    };
    match cond(a) {
        IrTrigger::CompareVar {
            name, op, value, ..
        } => {
            assert_eq!(name, "m__banned");
            assert_eq!(op, march_pdx::PdxOp::Gt);
            assert_eq!(value, IrArg::Const(PdxValue::Int(0)));
        }
        other => panic!("{other:?}"),
    }
    assert!(
        matches!(cond(b), IrTrigger::Not(t) if matches!(*t, IrTrigger::CompareVar { .. })),
        "{:?}",
        cond(b)
    );
}

#[test]
fn bool_variable_in_if() {
    let out = run(&bool_var_program(
        "if (banned && BEL.banned) { politicalPower += 1 }",
    ));
    assert_clean(&out);
}

// ---- calls ---------------------------------------------------------------

const GROW: &str = "extend Country {\n    effect grow() { politicalPower += 1 }\n    effect growTwice() {\n        grow()\n        grow()\n    }\n}\n";

#[test]
fn bare_extend_method_call_in_the_current_scope() {
    let out = run(&format!("{GROW}{}", in_option("grow()\ngrowTwice()")));
    assert_clean(&out);
    let e = option_effects(&out, "m.1");
    assert!(
        e.iter().all(|x| matches!(x, IrEffect::CallScripted { .. })),
        "{e:?}"
    );
}

#[test]
fn bare_extend_method_of_another_scope_type_is_an_error() {
    let text = format!(
        "extend State {{\n    effect develop() {{ infrastructure += 1 }}\n}}\n{}",
        in_option("develop()")
    );
    let out = run(&text);
    assert_code(&out, "E0301");
}

#[test]
fn free_effect_runs_in_another_scope() {
    let text = "effect dividend() { politicalPower += 1 }\ntrigger rich() -> Bool {\n    return politicalPower > 100\n}\nevent S for State State(6) {\n    title = \"T\"\n    desc = \"D\"\n    option \"O\" when (owner.rich()) { owner.dividend() }\n}\n";
    let out = run(text);
    assert_clean(&out);
    let e = option_effects(&out, "m.1");
    let IrEffect::Scoped { body, .. } = &e[0] else {
        panic!("{e:?}")
    };
    assert!(matches!(body[0], IrEffect::CallScripted { .. }), "{body:?}");
    let Some(march_ir::ir::IrClause::Trigger(t)) = decl(&out, "m.1.option1").clauses.get("when")
    else {
        panic!()
    };
    assert!(matches!(t, IrTrigger::Scoped { .. }), "{t:?}");
}

// ---- pack data: all countries, provinces, own flags -------------------------

#[test]
fn all_countries_iterator() {
    let out = run(&in_option(
        "for (c in allCountries where (c.stability < 50%)) { c.politicalPower += 1 }\nfor (s in allStates) { s.infrastructure += 1 }",
    ));
    assert_clean(&out);
    let e = option_effects(&out, "m.1");
    assert!(
        matches!(&e[0], IrEffect::Iterate { effect_form, .. } if effect_form == "every_country"),
        "{e:?}"
    );
    assert!(
        matches!(&e[1], IrEffect::Iterate { effect_form, .. } if effect_form == "every_state"),
        "{e:?}"
    );
}

fn province_game() -> march_gamepack::GameData {
    let mut g = game_data();
    let mut props = std::collections::BTreeMap::new();
    props.insert("state".to_string(), "6".to_string());
    props.insert("coastal".to_string(), "yes".to_string());
    g.objects.insert(
        "Province".into(),
        vec![march_gamepack::GameObject {
            id: "4135".into(),
            name: "Antwerp".into(),
            props,
        }],
    );
    g
}

#[test]
fn building_in_one_province() {
    let mut inp = input(&[(
        "main",
        &in_option(
            "State(6).addBuildingConstruction(type: bunker, level: 2, province: Province(4135), instantBuild: true)",
        ),
    )]);
    inp.game = province_game();
    let out = check(&inp);
    assert_clean(&out);
    let e = option_effects(&out, "m.1");
    let IrEffect::Scoped { body, .. } = &e[0] else {
        panic!("{e:?}")
    };
    let IrEffect::Call {
        game_name, args, ..
    } = &body[0]
    else {
        panic!("{body:?}")
    };
    assert_eq!(game_name, "add_building_construction");
    let province = args.iter().find(|(k, _)| k == "province").unwrap();
    assert_eq!(province.1, IrArg::Const(PdxValue::Ident("4135".into())));
}

#[test]
fn unknown_province_is_e0201_with_game_data() {
    let mut inp = input(&[("main", "const P = Province(99999)\n")]);
    inp.game = province_game();
    assert_eq!(
        diag(&check(&inp), "E0201").message,
        "the game has no Province `99999`"
    );
}

#[test]
fn province_without_game_data_is_w0301() {
    let out = run("const P = Province(4135)\n");
    assert_clean(&out);
    assert_code(&out, "W0301");
}

#[test]
fn a_province_is_not_a_scope_to_enter() {
    let out = run(&in_option("Province(4135).politicalPower += 1"));
    assert_code(&out, "E0301");
    // An effect valid in any scope still needs a scope the game can enter.
    let out = run(&in_option(
        "Province(4135).setVictoryPoints(province: Province(4135), value: 5)",
    ));
    assert_eq!(
        diag(&out, "E0301").message,
        "a Province is a value, not a scope the game can enter; pass it to a parameter instead"
    );
}

#[test]
fn controls_province_trigger() {
    let out = run(
        "event E for Country BEL {\n    title = \"T\"\n    desc = \"D\"\n    option \"O\" when (controlsProvince(Province(4135))) { }\n}\n",
    );
    assert_clean(&out);
}

#[test]
fn own_flag_declaration() {
    let out = run(&format!(
        "flag RexBanned for Country\nflag Fortified for State\n{}",
        in_option("setFlag(RexBanned)\ncapital.setStateFlag(Fortified)")
    ));
    assert_clean(&out);
    let e = option_effects(&out, "m.1");
    let IrEffect::Call {
        game_name, args, ..
    } = &e[0]
    else {
        panic!("{e:?}")
    };
    assert_eq!(game_name, "set_country_flag");
    assert_eq!(
        args[0].1,
        IrArg::Const(PdxValue::Ident("m__RexBanned".into()))
    );
    let IrEffect::Scoped { body, .. } = &e[1] else {
        panic!("{e:?}")
    };
    assert!(
        matches!(&body[0], IrEffect::Call { game_name, .. } if game_name == "set_state_flag"),
        "{body:?}"
    );
}

#[test]
fn state_flag_with_the_country_flag_effect_is_an_error() {
    let out = run(&format!(
        "flag Fortified for State\n{}",
        in_option("setFlag(Fortified)")
    ));
    assert_eq!(
        diag(&out, "E0302").message,
        "`setFlag` has no form for `m__Fortified` (a State flag)"
    );
}

// ---- compile-time game data types ------------------------------------------

fn typed_game() -> march_gamepack::GameData {
    let mut g = province_game();
    let states = g.objects.get_mut("State").unwrap();
    // 7 is also a state id: still a number.
    states[0].props.insert("manpower".into(), "7".into());
    states[0].props.insert("coastal".into(), "yes".into());
    states[0].props.insert("continent".into(), "europe".into());
    for s in states.iter_mut().skip(1) {
        s.props.insert("coastal".into(), "no".into());
    }
    g
}

#[test]
fn comptime_ids_and_numeric_props_are_numbers() {
    let mut inp = input(&[(
        "main",
        "static assert(State(6).id == 6)\nconst Next: Int = State(6).id + 1\nstatic assert(State(6).manpower == 7)\nstatic assert(BEL.id == \"BEL\")\nstatic assert(State(6).coastal)\nstatic assert(Province(4135).id == 4135)\nstatic assert(Province(4135).state == State(6))\nstatic assert(Province(4135).coastal)\n",
    )]);
    inp.game = typed_game();
    let out = check(&inp);
    assert_clean(&out);
}

#[test]
fn comptime_loop_over_coastal_states() {
    let mut inp = input(&[(
        "main",
        "comptime fn coastalIds() -> List<Int> {\n    var out: List<Int> = []\n    for (s in states where (s.coastal)) {\n        out = out + [s.id]\n    }\n    return out\n}\nstatic assert(len(coastalIds()) == 1)\n",
    )]);
    inp.game = typed_game();
    let out = check(&inp);
    assert_clean(&out);
}

#[test]
fn degraded_ids_are_numbers_too() {
    let out = run("static assert(State(6).id == 6)\n");
    assert_clean(&out);
}

// ---- Percent / Days as plain numbers --------------------------------------

#[test]
fn value_of_percent_and_days() {
    let out = run(
        "const P: Fixed = 5%.value\nstatic assert(P == 0.05)\nconst D: Int = (2 weeks).value\nstatic assert(D == 14)\n",
    );
    assert_clean(&out);
}

#[test]
fn value_of_a_percent_variable_in_arithmetic() {
    let text = format!(
        "extend Country {{\n    var strength: Percent = 0%\n}}\n{}",
        in_option("politicalPower += strength.value * 100")
    );
    let out = run(&text);
    assert_clean(&out);
    // Without `.value` the units differ.
    let text = format!(
        "extend Country {{\n    var strength: Percent = 0%\n}}\n{}",
        in_option("politicalPower += strength * 100")
    );
    assert_code(&run(&text), "E0303");
}

#[test]
fn value_of_a_plain_number_is_an_error() {
    let out = run("const X = (5).value\n");
    assert_code(&out, "E0302");
}

// ---- effect-side temporaries ------------------------------------------------

#[test]
fn effect_temporaries_are_temp_variables() {
    let text = "extend Country {\n    var r: Fixed = 0\n}\neffect give(n: Fixed) {\n    politicalPower += n\n}\nevent E for Country BEL {\n    title = \"T\"\n    desc = \"D\"\n    option \"O\" {\n        var x = stability\n        x += 1%\n        r += capital.civilianFactories * 2\n        give(r)\n    }\n}\n";
    let out = run(text);
    assert_clean(&out);
    fn walk(e: &[IrEffect], sets: &mut Vec<String>, temps: &mut Vec<String>) {
        for x in e {
            match x {
                IrEffect::SetVar { name, .. } | IrEffect::VarOp { name, .. } => {
                    sets.push(name.clone())
                }
                IrEffect::SetTemp { name, .. } | IrEffect::TempOp { name, .. } => {
                    temps.push(name.clone())
                }
                IrEffect::Scoped { body, .. } => walk(body, sets, temps),
                _ => {}
            }
        }
    }
    let (mut sets, mut temps) = (Vec::new(), Vec::new());
    walk(option_effects(&out, "m.1"), &mut sets, &mut temps);
    // Only the `extend` variable is persistent.
    assert!(sets.iter().all(|s| s == "m__r"), "{sets:?}");
    assert!(!temps.is_empty());
    assert!(temps.iter().all(|t| !t.starts_with("global.")), "{temps:?}");
    assert!(
        temps.iter().all(|t| out.temporaries.contains(t)),
        "{temps:?}"
    );
}

// ---- silent mistakes: unused imports, shadowed imports ------------------------

#[test]
fn unused_import_warns() {
    let out = check(&input(&[
        (
            "util",
            "pub const A = 1\npub const B = 2\npub const C = 3\n",
        ),
        (
            "main",
            "import util\nimport util.{A, B}\nimport util.C\nstatic assert(A == 1)\n",
        ),
    ]));
    assert_clean(&out);
    let msgs: Vec<&str> = out
        .diagnostics
        .iter()
        .filter(|d| d.code == "W0202")
        .map(|d| d.message.as_str())
        .collect();
    assert_eq!(
        msgs,
        [
            "unused import `util`",
            "unused import `B`",
            "unused import `C`"
        ]
    );
}

#[test]
fn imports_used_in_functions_raw_blocks_and_aliases_do_not_warn() {
    let out = check(&input(&[
        ("events.p", EVENTS),
        (
            "util",
            "pub const A = 1\npub effect give() { politicalPower += 1 }\n",
        ),
        (
            "main",
            "import util\nimport util.{give}\nimport events.p.{DeManPlan}\neffect go() {\n    give()\n    politicalPower += util.A\n}\n@file(\"common/x.txt\")\nparadox {\n    x = ${DeManPlan}\n}\n",
        ),
    ]));
    assert_clean(&out);
    assert!(
        out.diagnostics.iter().all(|d| d.code != "W0202"),
        "{:#?}",
        out.diagnostics
    );
}

#[test]
fn local_declaration_shadowing_an_import_warns() {
    let out = check(&input(&[
        ("events.p", EVENTS),
        (
            "main",
            "import events.p.{DeManPlan}\nevent DeManPlan for Country BEL {\n    title = \"T\"\n    desc = \"D\"\n    option \"O\" { fire(DeManPlan) }\n}\n",
        ),
    ]));
    assert_eq!(
        diag(&out, "W0203").message,
        "`DeManPlan` is defined here and imported from module `events.p`; this module uses its own"
    );
}

#[test]
fn a_province_parameter_passed_on_to_an_effect() {
    let out = run(&format!(
        "effect bunkers(state: State, province: Province) {{\n    state.addBuildingConstruction(type: bunker, level: 1, province: province)\n}}\n{}",
        in_option("bunkers(State(6), Province(516))")
    ));
    assert_clean(&out);
}
