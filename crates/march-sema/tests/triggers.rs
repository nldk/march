//! Trigger context: conditions, comparisons, property triggers.
mod support;

use march_ir::ir::{IrArg, IrClause, IrTrigger};
use march_pdx::{Fixed, PdxOp, PdxValue};
use support::*;

fn when(cond: &str) -> IrTrigger {
    let out = run(&format!(
        "event E for Country BEL {{\n    when ({cond})\n}}\n"
    ));
    assert_clean(&out);
    match &decl(&out, "m.1").clauses["when"] {
        IrClause::Trigger(t) => t.clone(),
        other => panic!("{other:?}"),
    }
}

fn yes() -> IrArg {
    IrArg::Const(PdxValue::Ident("yes".into()))
}

#[test]
fn boolean_operators_and_property_sugar() {
    let t = when("!atWar && (government == Democratic || stability < 30%)");
    let IrTrigger::And(parts) = t else {
        panic!("{t:?}")
    };
    assert!(
        matches!(&parts[0], IrTrigger::Not(inner) if matches!(&**inner, IrTrigger::Call { game_name, args, .. } if game_name == "has_war" && args[0].1 == yes()))
    );
    let IrTrigger::Or(alts) = &parts[1] else {
        panic!()
    };
    assert!(matches!(&alts[0], IrTrigger::Call { game_name, args, .. }
        if game_name == "has_government" && args[0].1 == IrArg::Const(PdxValue::Ident("democratic".into()))));
    assert!(
        matches!(&alts[1], IrTrigger::Compare { op: PdxOp::Lt, value, .. }
        if *value == IrArg::Const(PdxValue::Fixed(Fixed(300))))
    );
}

#[test]
fn reversed_comparison_is_flipped() {
    let t = when("30% > stability");
    assert!(
        matches!(t, IrTrigger::Compare { op: PdxOp::Lt, .. }),
        "{t:?}"
    );
}

#[test]
fn ge_is_kept_for_codegen_to_rewrite() {
    assert!(matches!(
        when("politicalPower >= 5"),
        IrTrigger::Compare { op: PdxOp::Ge, .. }
    ));
}

#[test]
fn not_equal_on_enum_wraps_not() {
    assert!(matches!(when("government != Fascist"), IrTrigger::Not(_)));
}

#[test]
fn constant_conditions_fold() {
    assert_eq!(when("1 < 2"), IrTrigger::Always(true));
    assert!(
        matches!(when("1 > 2 || atWar"), IrTrigger::Call { game_name, .. } if game_name == "has_war")
    );
}

#[test]
fn comparison_without_trigger_is_e0305() {
    // warSupport has only an effect in the overlay? use a property with no compare kind
    let out = run("event E for Country BEL {\n    when (atWar == 3)\n}\n");
    assert!(out.has_errors());
}

#[test]
fn unit_mismatch_in_comparison_is_e0303() {
    let out = run("event E for Country BEL {\n    when (stability < 30)\n}\n");
    assert_eq!(
        diag(&out, "E0303").help.as_deref(),
        Some("did you mean `30%`?")
    );
}

#[test]
fn extend_var_comparison_is_compare_var() {
    let src = "extend Country {\n    var r: Percent = 0%\n}\nevent E for Country BEL {\n    when (r >= 50%)\n}\n";
    let out = run(src);
    assert_clean(&out);
    let IrClause::Trigger(t) = &decl(&out, "m.1").clauses["when"] else {
        panic!()
    };
    assert!(matches!(t, IrTrigger::CompareVar { name, op: PdxOp::Ge, .. } if name == "m__r"));
}

#[test]
fn raw_condition() {
    let t = when("paradox { has_dlc = \"La Resistance\" }");
    assert!(matches!(t, IrTrigger::Raw { text, .. } if text.contains("has_dlc")));
}

#[test]
fn scope_change_in_condition() {
    let t = when("capital.isCoastal");
    assert!(matches!(t, IrTrigger::Scoped { .. }), "{t:?}");
}

/// Arithmetic in a condition computes with trigger-side temporaries in
/// front of the comparison (more in tests/game_values.rs).
#[test]
fn runtime_arithmetic_in_condition_uses_trigger_temporaries() {
    let src = "extend Country {\n    var r: Int = 0\n}\nevent E for Country BEL {\n    when (r * 2 > 5)\n}\n";
    let out = run(src);
    assert_clean(&out);
    let IrClause::Trigger(IrTrigger::And(parts)) = &decl(&out, "m.1").clauses["when"] else {
        panic!("{:?}", decl(&out, "m.1").clauses)
    };
    assert!(
        matches!(
            parts.as_slice(),
            [
                IrTrigger::SetTemp { name: a, .. },
                IrTrigger::TempOp { name: b, .. },
                IrTrigger::CompareVar { name: c, op: PdxOp::Gt, .. },
            ] if a == b && b == c && !a.starts_with("global.")
        ),
        "{parts:?}"
    );
}

#[test]
fn effect_as_condition_is_e0310() {
    assert_code(
        &run("event E for Country BEL {\n    when (addIdeas(x))\n}\n"),
        "E0310",
    );
}

#[test]
fn non_bool_condition_is_e0302() {
    assert_code(
        &run("event E for Country BEL {\n    when (5)\n}\n"),
        "E0302",
    );
}
