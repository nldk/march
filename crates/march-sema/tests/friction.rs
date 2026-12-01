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
