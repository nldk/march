//! Game values (`stability`, `capital.civilianFactories`, `armyExperience`)
//! in runtime arithmetic, variables and comparisons. Asserted on the script
//! the real HOI4 lowering writes, whitespace collapsed.
mod support;

use march_codegen::{LowerCtx, lower_effects, lower_trigger};
use march_ir::ir::{IrClause, IrEffect, IrTrigger};
use march_sema::CheckOutput;
use support::*;

const EXT: &str = "extend Country {\n    var readiness: Percent = 0%\n    var r: Int = 0\n}\n";

fn flat(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn effects_script(e: &[IrEffect]) -> String {
    let pack = pack();
    let nodes = lower_effects(e, &LowerCtx::from_pack(&pack));
    flat(&march_pdx::write_script(&nodes))
}

fn trigger_script(t: &IrTrigger) -> String {
    let pack = pack();
    let nodes = lower_trigger(t, &LowerCtx::from_pack(&pack));
    flat(&march_pdx::write_script(&nodes))
}

/// Script of an event option holding `stmts` (with [`EXT`] declared).
fn opt(stmts: &str) -> String {
    let out = run(&format!("{EXT}{}", in_option(stmts)));
    assert_clean(&out);
    effects_script(option_effects(&out, "m.1"))
}

/// Script of an event `when` clause.
fn when(cond: &str) -> String {
    let out = run(&format!(
        "{EXT}event E for Country BEL {{\n    when ({cond})\n}}\n"
    ));
    assert_clean(&out);
    match &decl(&out, "m.1").clauses["when"] {
        IrClause::Trigger(t) => trigger_script(t),
        other => panic!("{other:?}"),
    }
}

fn fails(stmts: &str) -> CheckOutput {
    run(&format!("{EXT}{}", in_option(stmts)))
}

#[track_caller]
fn has(script: &str, want: &str) {
    assert!(
        script.contains(&flat(want)),
        "missing `{want}` in:\n{script}"
    );
}

// ---- effect context --------------------------------------------------------

#[test]
fn arithmetic_on_a_game_value() {
    let s = opt("let x = stability * 2\nwarSupport += x");
    assert_eq!(
        s,
        flat(
            "set_variable = { global.m__tmp_1 = stability }
             multiply_variable = { global.m__tmp_1 = 2 }
             add_war_support = var:global.m__tmp_1"
        )
    );
}

#[test]
fn game_value_into_a_variable_and_a_property() {
    has(
        &opt("readiness += stability"),
        "add_to_variable = { m__readiness = stability }",
    );
    has(
        &opt("this.readiness += stability / 2"),
        "set_variable = { global.m__tmp_1 = stability }
         divide_variable = { global.m__tmp_1 = 2 }
         add_to_variable = { m__readiness = var:global.m__tmp_1 }",
    );
    // A parameter gets a variable: the value is copied first.
    assert_eq!(
        opt("warSupport += stability"),
        flat(
            "set_variable = { global.m__tmp_1 = stability }
             add_war_support = var:global.m__tmp_1"
        )
    );
}

#[test]
fn percent_arithmetic_keeps_units() {
    let s = opt("warSupport += (100% - stability) / 10");
    has(
        &s,
        "subtract_from_variable = { global.m__tmp_1 = stability }",
    );
    has(&s, "divide_variable = { global.m__tmp_2 = 10 }");
    has(&s, "add_war_support = var:global.m__tmp_2");
}

#[test]
fn other_scopes_are_read_there() {
    has(
        &opt("warSupport += BEL.stability * 2"),
        "set_variable = { global.m__tmp_1 = BEL.stability }",
    );
    has(
        &opt("politicalPower += root.politicalPower / 10"),
        "set_variable = { global.m__tmp_1 = ROOT.political_power }",
    );
    // A scope link nests the read; the copy is reused for the arithmetic.
    assert_eq!(
        opt("politicalPower += capital.civilianFactories * 10"),
        flat(
            "capital_scope = { set_variable = { global.m__tmp_1 = industrial_complex_level } }
             multiply_variable = { global.m__tmp_1 = 10 }
             add_political_power = var:global.m__tmp_1"
        )
    );
}

#[test]
fn loop_variable_and_outer_scope_variable() {
    // `r` lives on the country (PREV inside the loop); the state's
    // value is read in the state, not inside `PREV = { … }`.
    let s = opt("for (s in ownedStates) {\n    prev.r += s.civilianFactories\n}");
    has(
        &s,
        "every_owned_state = {
             set_variable = { global.m__tmp_1 = industrial_complex_level }
             PREV = { add_to_variable = { m__r = var:global.m__tmp_1 } }
         }",
    );
}

#[test]
fn let_snapshots_a_game_value() {
    assert_eq!(
        opt("let s = stability\nstability += 10%\nwarSupport += s"),
        flat(
            "set_variable = { global.m__tmp_1 = stability }
             add_stability = 0.1
             add_war_support = var:global.m__tmp_1"
        )
    );
}

#[test]
fn var_from_a_game_value() {
    has(
        &opt("var v = politicalPower\nv *= 2\npoliticalPower += v"),
        "set_variable = { global.m__tmp_1_v = political_power }",
    );
}

#[test]
fn values_without_a_property() {
    has(
        &opt("politicalPower += armyExperience + navalFactories"),
        "set_variable = { global.m__tmp_1 = army_experience }
         add_to_variable = { global.m__tmp_1 = num_of_naval_factories }",
    );
}

#[test]
fn effect_function_takes_a_game_value() {
    let out = run(&format!(
        "{EXT}effect boost(x: Percent) {{\n    warSupport += x\n}}\n{}",
        in_option("boost(stability)")
    ));
    assert_clean(&out);
    has(
        &effects_script(option_effects(&out, "m.1")),
        "set_variable = { global.m__boost_x = stability }",
    );
}

// ---- conditions ------------------------------------------------------------

#[test]
fn condition_computes_with_trigger_temporaries() {
    let s = opt("if (politicalPower > capital.civilianFactories * 10) {\n    warSupport += 1%\n}");
    assert_eq!(
        s,
        flat(
            "if = { limit = {
                 capital_scope = { set_temp_variable = { m__tmp_1 = industrial_complex_level } }
                 multiply_temp_variable = { m__tmp_1 = 10 }
                 check_variable = { political_power > var:m__tmp_1 }
             } add_war_support = 0.01 }"
        )
    );
}

#[test]
fn two_game_values_compare_directly() {
    assert_eq!(
        when("stability > warSupport"),
        "check_variable = { stability > has_war_support }"
    );
    assert_eq!(
        when("BEL.stability > stability"),
        "check_variable = { BEL.stability > stability }"
    );
}

#[test]
fn constant_comparisons_keep_their_trigger() {
    assert_eq!(when("stability < 30%"), "has_stability < 0.3");
}

#[test]
fn comparison_without_trigger_uses_the_game_value() {
    assert_eq!(
        when("capital.civilianFactories >= 2"),
        "capital_scope = { NOT = { check_variable = { industrial_complex_level < 2 } } }"
    );
    assert_eq!(
        when("armyExperience > 10"),
        "check_variable = { army_experience > 10 }"
    );
}

#[test]
fn linked_left_side_against_runtime_right_side() {
    assert_eq!(
        when("capital.civilianFactories > factories / 10"),
        flat(
            "set_temp_variable = { m__tmp_1 = num_of_factories }
             divide_temp_variable = { m__tmp_1 = 10 }
             capital_scope = { set_temp_variable = { m__tmp_2 = industrial_complex_level } }
             check_variable = { m__tmp_2 > var:m__tmp_1 }"
        )
    );
}

#[test]
fn variable_arithmetic_in_a_condition() {
    assert_eq!(
        when("r * 2 > 5"),
        flat(
            "set_temp_variable = { m__tmp_1 = var:m__r }
             multiply_temp_variable = { m__tmp_1 = 2 }
             check_variable = { m__tmp_1 > 5 }"
        )
    );
}

#[test]
fn negated_and_alternative_conditions_keep_their_setup() {
    assert_eq!(
        when("!(stability * 2 > 50%)"),
        flat(
            "NOT = { AND = {
                 set_temp_variable = { m__tmp_1 = stability }
                 multiply_temp_variable = { m__tmp_1 = 2 }
                 check_variable = { m__tmp_1 > 0.5 }
             } }"
        )
    );
    assert_eq!(
        when("stability * 2 > 50% || atWar"),
        flat(
            "OR = { AND = {
                 set_temp_variable = { m__tmp_1 = stability }
                 multiply_temp_variable = { m__tmp_1 = 2 }
                 check_variable = { m__tmp_1 > 0.5 }
             } has_war = yes }"
        )
    );
}

#[test]
fn trigger_function_let() {
    let out = run(
        "trigger strong() -> Bool {\n    let s = stability * 2\n    return s > 50%\n}\n\
         event E for Country BEL {\n    when (strong())\n}\n",
    );
    assert_clean(&out);
    // (`m__tmp_1` went to the function's generic check.)
    assert_eq!(
        trigger_script(fn_trigger(&out, "m__strong")),
        flat(
            "set_temp_variable = { m__tmp_2 = stability }
             multiply_temp_variable = { m__tmp_2 = 2 }
             check_variable = { m__tmp_2 > 0.5 }"
        )
    );
}

#[test]
fn temporaries_are_registered() {
    let out = run(&format!(
        "{EXT}{}",
        in_option("if (stability * 2 > 50%) {\n    warSupport += stability * 2\n}")
    ));
    assert_clean(&out);
    assert!(
        out.temporaries.contains("m__tmp_1"),
        "{:?}",
        out.temporaries
    );
    assert!(
        out.temporaries.contains("global.m__tmp_2"),
        "{:?}",
        out.temporaries
    );
}

// ---- another scope's `extend` variable ------------------------------------
//
// Vanilla reads other scopes' variables as `<scope>.<name>` where the game
// reads a variable (`events/*.txt`: `set_variable = { x =
// RAJ.RAJ_agrarian_society_mobilization_speed }`, `check_variable = {
// ETH.ETH_war_escalation_level > 1 }`).

#[test]
fn other_scope_variable_in_arithmetic() {
    assert_eq!(
        opt("readiness += BEL.readiness * 2"),
        flat(
            "set_variable = { global.m__tmp_1 = BEL.m__readiness }
             multiply_variable = { global.m__tmp_1 = 2 }
             add_to_variable = { m__readiness = var:global.m__tmp_1 }"
        )
    );
    assert_eq!(
        opt("readiness = root.readiness"),
        flat("set_variable = { m__readiness = ROOT.m__readiness }")
    );
}

#[test]
fn other_scope_variable_as_an_effect_parameter() {
    // Effect parameters read `var:` references: copied first.
    assert_eq!(
        opt("warSupport += BEL.readiness"),
        flat(
            "set_variable = { global.m__tmp_1 = BEL.m__readiness }
             add_war_support = var:global.m__tmp_1"
        )
    );
}

#[test]
fn other_scope_variable_through_a_link() {
    let out = run(&format!(
        "extend State {{\n    var supply: Int = 0\n}}\n{}",
        in_option("politicalPower += capital.supply * 10")
    ));
    assert_clean(&out);
    assert_eq!(
        effects_script(option_effects(&out, "m.1")),
        flat(
            "capital_scope = { set_variable = { global.m__tmp_1 = var:m__supply } }
             multiply_variable = { global.m__tmp_1 = 10 }
             add_political_power = var:global.m__tmp_1"
        )
    );
}

#[test]
fn other_scope_variable_in_a_condition() {
    assert_eq!(
        when("readiness > BEL.readiness"),
        "check_variable = { m__readiness > BEL.m__readiness }"
    );
    has(
        &when("stability > BEL.readiness * 2"),
        "set_temp_variable = { m__tmp_1 = BEL.m__readiness }
         multiply_temp_variable = { m__tmp_1 = 2 }",
    );
}

// ---- errors ----------------------------------------------------------------

#[test]
fn property_without_a_game_value_is_e0309() {
    let out = fails("politicalPower += manpower * 2");
    let d = diag(&out, "E0309");
    assert!(d.message.contains("`manpower`"), "{}", d.message);
    assert!(d.message.contains("game value"), "{}", d.message);
}

#[test]
fn units_are_checked() {
    let out = fails("warSupport += stability + 5");
    assert_eq!(
        diag(&out, "E0303").help.as_deref(),
        Some("did you mean `5%`?")
    );
    assert_code(&fails("warSupport += stability * 5%"), "E0303");
    assert_code(&fails("politicalPower += stability * 2"), "E0303");
    assert_code(&fails("warSupport += (1 - stability) * 10%"), "E0303");
}

#[test]
fn game_values_cannot_be_assigned() {
    assert_code(&fails("armyExperience += 1"), "E0308");
}
