//! Functions: effect/trigger specialisation, comptime evaluation, recursion,
//! arguments, emission hints.
mod support;

use march_codegen::{EmitHint, FnBody};
use march_ir::ir::{IrArg, IrEffect, IrScopeRef, IrTrigger};
use march_pdx::PdxValue;
use support::*;

const GIVE: &str = "effect giveFactories(state: State, amount: Int = 1) {\n    state.civilianFactories += amount\n}\n";

#[test]
fn call_site_is_call_scripted_and_body_is_specialised() {
    let out = run(&format!(
        "{GIVE}{}",
        in_option("giveFactories(capital, amount: 2)")
    ));
    assert_clean(&out);
    let site = option_effects(&out, "m.1");
    assert!(matches!(&site[0], IrEffect::CallScripted { name, .. } if name == "m__giveFactories"));
    let body = fn_effects(&out, "m__giveFactories");
    let IrEffect::Scoped { target, body, .. } = &body[0] else {
        panic!("{body:?}")
    };
    assert_eq!(*target, IrScopeRef::Path(vec!["capital_scope".into()]));
    assert!(format!("{body:?}").contains("Int(2)"));
}

#[test]
fn defaults_and_distinct_args_make_distinct_specialisations() {
    let out = run(&format!(
        "{GIVE}{}",
        in_option(
            "giveFactories(capital)\ngiveFactories(capital)\ngiveFactories(capital, amount: 3)"
        )
    ));
    assert_clean(&out);
    let names: Vec<_> = out.functions.iter().map(|f| f.name.as_str()).collect();
    assert_eq!(names, vec!["m__giveFactories", "m__giveFactories_2"]);
}

#[test]
fn unused_functions_are_not_emitted() {
    let out = run(GIVE);
    assert_clean(&out);
    assert!(out.functions.is_empty());
}

#[test]
fn argument_errors_are_e0307() {
    assert_code(
        &run(&format!("{GIVE}{}", in_option("giveFactories()"))),
        "E0307",
    );
    assert_code(
        &run(&format!(
            "{GIVE}{}",
            in_option("giveFactories(capital, bogus: 1)")
        )),
        "E0307",
    );
    assert_code(
        &run(&format!(
            "{GIVE}{}",
            in_option("giveFactories(capital, 1, 2)")
        )),
        "E0307",
    );
}

#[test]
fn argument_type_errors() {
    assert_code(
        &run(&format!("{GIVE}{}", in_option("giveFactories(BEL)"))),
        "E0302",
    );
}

#[test]
fn each_call_is_checked_in_its_callers_scope() {
    let src = format!(
        "effect boost() {{\n    politicalPower += 1\n}}\nfocusTree T for BEL {{\n    focus A {{\n        name = \"A\"\n        reward {{ boost() }}\n    }}\n}}\n{}",
        in_option("for (s in ownedStates) {\n    boost()\n}")
    );
    let out = run(&src);
    let d = diag(&out, "E0301");
    assert!(
        d.secondary.iter().any(|l| l.message == "in this call"),
        "{d:#?}"
    );
}

#[test]
fn recursion_is_e0501_even_when_unused() {
    let out = run("effect a() {\n    b()\n}\neffect b() {\n    a()\n}\n");
    let d = diag(&out, "E0501");
    assert!(d.message.contains("`a` → `b` → `a`"), "{}", d.message);
    let out = run("trigger t() -> Bool {\n    return t()\n}\n");
    assert_code(&out, "E0501");
}

#[test]
fn effect_returning_a_value_is_e0502() {
    assert_code(&run("effect f() {\n    return 1\n}\n"), "E0502");
    assert_code(
        &run("effect f() -> Int {\n    politicalPower += 1\n}\n"),
        "E0502",
    );
}

#[test]
fn trigger_with_effect_statement_is_e0503() {
    assert_code(
        &run("trigger t() -> Bool {\n    politicalPower += 1\n    return true\n}\n"),
        "E0503",
    );
}

#[test]
fn trigger_without_return_is_e0505() {
    assert_code(
        &run("trigger t() -> Bool {\n    let x = atWar\n}\n"),
        "E0505",
    );
}

#[test]
fn trigger_body_lowers_lets_and_returns() {
    let src = "trigger isStrong(country: Country) -> Bool {\n    let industrial = country.factories > 50\n    return industrial && country.stability > 60%\n}\nevent E for Country BEL {\n    when (isStrong(this))\n}\n";
    let out = run(src);
    assert_clean(&out);
    let t = fn_trigger(&out, "m__isStrong");
    let IrTrigger::And(parts) = t else {
        panic!("{t:?}")
    };
    assert!(
        matches!(&parts[0], IrTrigger::Compare { game_name, .. } if game_name == "num_of_factories")
    );
    assert_eq!(parts.len(), 2);
}

#[test]
fn trigger_if_else_returns_become_or_of_ands() {
    let src = "trigger t() -> Bool {\n    if (atWar) {\n        return stability > 50%\n    }\n    return politicalPower > 10\n}\nevent E for Country BEL {\n    when (t())\n}\n";
    let out = run(src);
    assert_clean(&out);
    assert!(matches!(fn_trigger(&out, "m__t"), IrTrigger::Or(alts) if alts.len() == 2));
}

#[test]
fn comptime_fn_result_is_constant() {
    let src = "comptime fn cost(tier: Int) -> Days {\n    return tier * 35 days\n}\nstatic assert(cost(3) == 105 days)\n";
    assert_clean(&run(src));
}

#[test]
fn comptime_fn_may_recurse_up_to_the_limit() {
    let ok = "comptime fn fact(n: Int) -> Int {\n    if (n <= 1) {\n        return 1\n    }\n    return n * fact(n - 1)\n}\nstatic assert(fact(5) == 120)\n";
    assert_clean(&run(ok));
    let endless = "comptime fn f(n: Int) -> Int {\n    return f(n + 1)\n}\nconst X = f(0)\n";
    assert_code(&run(endless), "E0504");
}

#[test]
fn comptime_fn_with_runtime_argument_is_e0401() {
    let src = "comptime fn f(x: Percent) -> Percent {\n    return x\n}\nevent E for Country BEL {\n    option \"O\" {\n        stability += f(stability)\n    }\n}\n";
    assert_code(&run(src), "E0401");
}

#[test]
fn comptime_fn_return_type_is_checked() {
    let src = "comptime fn f() -> Days {\n    return 5\n}\nconst X = f()\n";
    assert_code(&run(src), "E0303");
}

#[test]
fn emission_hints() {
    let src = format!(
        "@inline\neffect small() {{\n    politicalPower += 1\n}}\n@scriptedEffect\neffect big() {{\n    politicalPower += 1\n}}\n{}",
        in_option("small()\nbig()")
    );
    let out = run(&src);
    assert_clean(&out);
    assert_eq!(function(&out, "m__small").hint, EmitHint::Inline);
    assert_eq!(function(&out, "m__big").hint, EmitHint::Scripted);
}

#[test]
fn renamed_from_and_id_name_the_scripted_effect() {
    let src = format!(
        "@renamedFrom(OldName)\neffect a() {{\n    politicalPower += 1\n}}\n@id(\"exact_name\")\neffect b() {{\n    politicalPower += 1\n}}\n{}",
        in_option("a()\nb()")
    );
    let out = run(&src);
    assert_clean(&out);
    function(&out, "m__OldName");
    function(&out, "exact_name");
}

/// Runtime arguments travel in a variable set at the call site; the callee
/// may read it in another scope (`capital.m(x)`, or the body enters a
/// scope), so it is a global variable when the pack has them.
#[test]
fn runtime_argument_is_passed_in_a_variable() {
    let src = format!(
        "effect give(n: Int) {{\n    politicalPower += n\n}}\n{}",
        in_option("var x = 3\ngive(x)")
    );
    let out = run(&src);
    assert_clean(&out);
    let site = option_effects(&out, "m.1");
    assert!(
        matches!(&site[1], IrEffect::SetVar { name, .. } if name == "global.m__give_n"),
        "{site:?}"
    );
    assert!(matches!(&site[2], IrEffect::CallScripted { .. }));
    let FnBody::Effect(body) = &function(&out, "m__give").body else {
        panic!()
    };
    assert!(
        matches!(&body[0], IrEffect::Call { args, .. } if args[0].1 == IrArg::Var("global.m__give_n".into()))
    );
}

#[test]
fn extend_methods_are_called_on_scopes() {
    let src = "extend Country {\n    var r: Percent = 0%\n    effect mobilize(level: Int) {\n        this.r += level * 5%\n    }\n}\nevent E for Country BEL {\n    option \"O\" {\n        BEL.mobilize(2)\n    }\n}\n";
    let out = run(src);
    assert_clean(&out);
    let site = option_effects(&out, "m.1");
    assert!(
        matches!(&site[0], IrEffect::Scoped { target: IrScopeRef::Literal(t), body, .. }
        if t == "BEL" && matches!(&body[0], IrEffect::CallScripted { name, .. } if name == "m__Country_mobilize"))
    );
    let body = fn_effects(&out, "m__Country_mobilize");
    assert!(
        matches!(&body[0], IrEffect::VarOp { value, .. } if *value == IrArg::Const(PdxValue::Fixed(march_pdx::Fixed(100))))
    );
}

#[test]
fn extend_method_on_wrong_scope_is_e0301() {
    let src = "extend Country {\n    effect m() {\n        politicalPower += 1\n    }\n}\nevent E for Country BEL {\n    option \"O\" {\n        capital.m()\n    }\n}\n";
    assert!(run(src).has_errors());
}

#[test]
fn errors_in_unused_functions_are_reported() {
    assert_code(&run("effect f() {\n    stability += 5\n}\n"), "E0303");
}

#[test]
fn fire_takes_an_event_and_a_delay() {
    let src =
        "event A for Country BEL {\n    option \"O\" {\n        fire(A, delay: 3 days)\n    }\n}\n";
    let out = run(src);
    assert_clean(&out);
    let e = option_effects(&out, "m.1");
    assert!(
        matches!(&e[0], IrEffect::Call { game_name, args, .. }
        if game_name == "country_event" && args[0].1 == IrArg::Const(PdxValue::Ident("m.1".into()))
        && args[1].1 == IrArg::Const(PdxValue::Int(3))),
        "{e:?}"
    );
}
