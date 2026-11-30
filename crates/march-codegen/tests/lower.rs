mod common;

use common::*;
use march_codegen::{lower_effects, lower_trigger, negate_arg};
use march_ir::ir::{IrArg, IrEffect, IrScopeRef, IrTrigger, VarOp};
use march_pdx::{Fixed, PdxOp, PdxValue};

fn cmp(name: &str, op: PdxOp, v: PdxValue) -> IrTrigger {
    IrTrigger::Compare {
        game_name: name.into(),
        op,
        value: IrArg::Const(v),
        span: sp(0, 1),
    }
}

fn call(name: &str, args: Vec<(&str, IrArg)>) -> IrEffect {
    IrEffect::Call {
        game_name: name.into(),
        args: args.into_iter().map(|(k, v)| (k.to_string(), v)).collect(),
        span: sp(0, 1),
    }
}

fn tcall(name: &str, v: &str) -> IrTrigger {
    IrTrigger::Call {
        game_name: name.into(),
        args: vec![("value".into(), IrArg::Const(ident(v)))],
        span: sp(0, 1),
    }
}

fn trig(t: &IrTrigger) -> String {
    script(&lower_trigger(t, &ctx()))
}

fn eff(e: &[IrEffect]) -> String {
    script(&lower_effects(e, &ctx()))
}

#[test]
fn ge_becomes_not_lt() {
    let t = cmp("stability", PdxOp::Ge, fixed("0.3"));
    assert_eq!(trig(&t), "NOT = {\n\tstability < 0.3\n}\n");
}

#[test]
fn le_and_ne_rewrite() {
    assert_eq!(
        trig(&cmp("x", PdxOp::Le, PdxValue::Int(5))),
        "NOT = {\n\tx > 5\n}\n"
    );
    assert_eq!(
        trig(&cmp("x", PdxOp::Ne, PdxValue::Int(5))),
        "NOT = {\n\tx = 5\n}\n"
    );
}

#[test]
fn supported_op_kept() {
    assert_eq!(trig(&cmp("x", PdxOp::Lt, PdxValue::Int(5))), "x < 5\n");
    assert_eq!(trig(&cmp("x", PdxOp::Eq, PdxValue::Int(5))), "x = 5\n");
}

#[test]
fn not_of_compare_negates() {
    let t = IrTrigger::Not(Box::new(cmp("x", PdxOp::Ge, PdxValue::Int(5))));
    assert_eq!(trig(&t), "x < 5\n");
    let t = IrTrigger::Not(Box::new(cmp("x", PdxOp::Lt, PdxValue::Int(5))));
    assert_eq!(trig(&t), "NOT = {\n\tx < 5\n}\n");
    let t = IrTrigger::Not(Box::new(IrTrigger::Not(Box::new(tcall("a", "yes")))));
    assert_eq!(trig(&t), "a = yes\n");
    assert_eq!(
        trig(&IrTrigger::Not(Box::new(IrTrigger::Always(true)))),
        "always = no\n"
    );
}

#[test]
fn not_of_and_wraps_in_and() {
    // Paradox `NOT = { a b }` means "neither a nor b"; `!(a && b)` needs AND.
    let t = IrTrigger::Not(Box::new(IrTrigger::And(vec![
        tcall("a", "yes"),
        tcall("b", "yes"),
    ])));
    assert_eq!(
        trig(&t),
        "NOT = {\n\tAND = {\n\t\ta = yes\n\t\tb = yes\n\t}\n}\n"
    );
}

#[test]
fn and_flattens_in_implicit_and_context() {
    let t = IrTrigger::And(vec![
        tcall("a", "yes"),
        IrTrigger::And(vec![tcall("b", "yes"), tcall("c", "yes")]),
    ]);
    assert_eq!(trig(&t), "a = yes\nb = yes\nc = yes\n");
}

#[test]
fn or_children() {
    let t = IrTrigger::Or(vec![
        tcall("a", "yes"),
        IrTrigger::And(vec![tcall("b", "yes"), tcall("c", "yes")]),
        cmp("x", PdxOp::Ge, PdxValue::Int(1)),
    ]);
    assert_eq!(
        trig(&t),
        "OR = {\n\ta = yes\n\tAND = {\n\t\tb = yes\n\t\tc = yes\n\t}\n\tNOT = {\n\t\tx < 1\n\t}\n}\n"
    );
}

#[test]
fn variable_ops_use_pack_names() {
    let e = vec![
        IrEffect::SetVar {
            name: "m__a".into(),
            value: IrArg::Const(PdxValue::Int(0)),
            span: sp(0, 1),
        },
        IrEffect::VarOp {
            op: VarOp::Add,
            name: "m__a".into(),
            value: IrArg::Const(fixed("0.5")),
            span: sp(0, 1),
        },
        IrEffect::VarOp {
            op: VarOp::Sub,
            name: "m__a".into(),
            value: IrArg::Var("m__b".into()),
            span: sp(0, 1),
        },
        IrEffect::VarOp {
            op: VarOp::Mul,
            name: "m__a".into(),
            value: IrArg::Const(PdxValue::Int(2)),
            span: sp(0, 1),
        },
        IrEffect::VarOp {
            op: VarOp::Div,
            name: "m__a".into(),
            value: IrArg::Const(PdxValue::Int(2)),
            span: sp(0, 1),
        },
    ];
    assert_eq!(
        eff(&e),
        "set_var = {\n\tm__a = 0\n}\nadd_var = {\n\tm__a = 0.5\n}\nsub_var = {\n\tm__a = v:m__b\n}\nmul_var = {\n\tm__a = 2\n}\ndiv_var = {\n\tm__a = 2\n}\n"
    );
}

#[test]
fn compare_var_uses_check() {
    let t = IrTrigger::CompareVar {
        name: "m__a".into(),
        op: PdxOp::Ge,
        value: IrArg::Const(PdxValue::Int(3)),
        span: sp(0, 1),
    };
    assert_eq!(trig(&t), "NOT = {\n\tcheck_var = {\n\t\tm__a < 3\n\t}\n}\n");
    let t = IrTrigger::CompareVar {
        name: "m__a".into(),
        op: PdxOp::Gt,
        value: IrArg::Var("m__b".into()),
        span: sp(0, 1),
    };
    assert_eq!(trig(&t), "check_var = {\n\tm__a > v:m__b\n}\n");
}

#[test]
fn negative_add() {
    let neg = negate_arg(&IrArg::Const(fixed("0.05"))).unwrap();
    assert_eq!(
        eff(&[call("add_x", vec![("value", neg)])]),
        "add_x = -0.05\n"
    );
    assert_eq!(
        negate_arg(&IrArg::Const(PdxValue::Int(-3))),
        Some(IrArg::Const(PdxValue::Int(3)))
    );
    assert_eq!(
        negate_arg(&IrArg::Const(PdxValue::Fixed(Fixed(-50)))),
        Some(IrArg::Const(PdxValue::Fixed(Fixed(50))))
    );
    assert_eq!(negate_arg(&IrArg::Var("x".into())), None);
}

#[test]
fn call_forms() {
    let e = vec![
        call("no_args", vec![]),
        call("single", vec![("value", IrArg::Const(PdxValue::Int(50)))]),
        call(
            "multi",
            vec![
                ("type", IrArg::Const(ident("factory"))),
                ("level", IrArg::Var("m__n".into())),
                (
                    "nested",
                    IrArg::Block(vec![("a".into(), IrArg::Const(PdxValue::Str("x".into())))]),
                ),
            ],
        ),
    ];
    assert_eq!(
        eff(&e),
        "no_args = yes\nsingle = 50\nmulti = {\n\ttype = factory\n\tlevel = v:m__n\n\tnested = {\n\t\ta = \"x\"\n\t}\n}\n"
    );
}

#[test]
fn iterator_with_filter() {
    let e = vec![IrEffect::Iterate {
        effect_form: "every_owned_thing".into(),
        filter: Some(IrTrigger::And(vec![
            tcall("is_coastal", "yes"),
            cmp("size", PdxOp::Ge, PdxValue::Int(3)),
        ])),
        body: vec![call(
            "add_x",
            vec![("value", IrArg::Const(PdxValue::Int(1)))],
        )],
        span: sp(0, 1),
    }];
    assert_eq!(
        eff(&e),
        "every_owned_thing = {\n\tlimit = {\n\t\tis_coastal = yes\n\t\tNOT = {\n\t\t\tsize < 3\n\t\t}\n\t}\n\tadd_x = 1\n}\n"
    );
    let e = vec![IrEffect::Iterate {
        effect_form: "every_owned_thing".into(),
        filter: None,
        body: vec![call(
            "add_x",
            vec![("value", IrArg::Const(PdxValue::Int(1)))],
        )],
        span: sp(0, 1),
    }];
    assert_eq!(eff(&e), "every_owned_thing = {\n\tadd_x = 1\n}\n");
    let t = IrTrigger::Any {
        trigger_form: "any_owned_thing".into(),
        body: Box::new(IrTrigger::And(vec![tcall("a", "yes"), tcall("b", "yes")])),
        span: sp(0, 1),
    };
    assert_eq!(trig(&t), "any_owned_thing = {\n\ta = yes\n\tb = yes\n}\n");
}

#[test]
fn else_if_chain() {
    let set = |n: i64| call("x", vec![("value", IrArg::Const(PdxValue::Int(n)))]);
    let e = vec![IrEffect::If {
        cond: tcall("a", "yes"),
        then: vec![set(1)],
        els: vec![IrEffect::If {
            cond: tcall("b", "yes"),
            then: vec![set(2)],
            els: vec![IrEffect::If {
                cond: tcall("c", "yes"),
                then: vec![set(3)],
                els: vec![set(4)],
                span: sp(0, 1),
            }],
            span: sp(0, 1),
        }],
        span: sp(0, 1),
    }];
    assert_eq!(
        eff(&e),
        "if = {\n\tlimit = {\n\t\ta = yes\n\t}\n\tx = 1\n}\n\
         else_if = {\n\tlimit = {\n\t\tb = yes\n\t}\n\tx = 2\n}\n\
         else_if = {\n\tlimit = {\n\t\tc = yes\n\t}\n\tx = 3\n}\n\
         else = {\n\tx = 4\n}\n"
    );
    // An else that holds more than a single `if` stays a plain else.
    let e = vec![IrEffect::If {
        cond: tcall("a", "yes"),
        then: vec![],
        els: vec![
            IrEffect::If {
                cond: tcall("b", "yes"),
                then: vec![set(2)],
                els: vec![],
                span: sp(0, 1),
            },
            set(5),
        ],
        span: sp(0, 1),
    }];
    assert_eq!(
        eff(&e),
        "if = {\n\tlimit = {\n\t\ta = yes\n\t}\n}\nelse = {\n\tif = {\n\t\tlimit = {\n\t\t\tb = yes\n\t\t}\n\t\tx = 2\n\t}\n\tx = 5\n}\n"
    );
}

#[test]
fn scoped_paths_nest() {
    let body = vec![call("x", vec![("value", IrArg::Const(PdxValue::Int(1)))])];
    let scoped = |target| IrEffect::Scoped {
        target,
        body: body.clone(),
        span: sp(0, 1),
    };
    assert_eq!(eff(&[scoped(IrScopeRef::This)]), "x = 1\n");
    assert_eq!(eff(&[scoped(IrScopeRef::Root)]), "ROOT = {\n\tx = 1\n}\n");
    assert_eq!(eff(&[scoped(IrScopeRef::Prev)]), "PREV = {\n\tx = 1\n}\n");
    assert_eq!(eff(&[scoped(IrScopeRef::From)]), "FROM = {\n\tx = 1\n}\n");
    assert_eq!(
        eff(&[scoped(IrScopeRef::Literal("ABC".into()))]),
        "ABC = {\n\tx = 1\n}\n"
    );
    assert_eq!(
        eff(&[scoped(IrScopeRef::Var("m__s".into()))]),
        "v:m__s = {\n\tx = 1\n}\n"
    );
    assert_eq!(
        eff(&[scoped(IrScopeRef::Path(vec![
            "capital".into(),
            "owner".into()
        ]))]),
        "capital = {\n\towner = {\n\t\tx = 1\n\t}\n}\n"
    );
    let t = IrTrigger::Scoped {
        target: IrScopeRef::Literal("ABC".into()),
        body: Box::new(IrTrigger::And(vec![tcall("a", "yes"), tcall("b", "yes")])),
        span: sp(0, 1),
    };
    assert_eq!(trig(&t), "ABC = {\n\ta = yes\n\tb = yes\n}\n");
}

#[test]
fn raw_is_dedented_and_reindented() {
    let e = vec![IrEffect::If {
        cond: IrTrigger::Raw {
            text: "\n    has_dlc = \"X\"\n  ".into(),
            span: sp(0, 1),
        },
        then: vec![IrEffect::Raw {
            text: "\n        add_ideas = a\n        b = {\n            c = d\n\n        }\n    "
                .into(),
            span: sp(0, 1),
        }],
        els: vec![],
        span: sp(0, 1),
    }];
    assert_eq!(
        eff(&e),
        "if = {\n\tlimit = {\n\t\thas_dlc = \"X\"\n\t}\n\tadd_ideas = a\n\tb = {\n\t    c = d\n\n\t}\n}\n"
    );
    // Tabs are common indentation too.
    assert_eq!(
        eff(&[IrEffect::Raw {
            text: "\t\ta = b\n\t\tc = d".into(),
            span: sp(0, 1)
        }]),
        "a = b\nc = d\n"
    );
}

#[test]
fn always_and_scripted_calls() {
    assert_eq!(trig(&IrTrigger::Always(true)), "always = yes\n");
    assert_eq!(trig(&IrTrigger::Always(false)), "always = no\n");
    assert_eq!(
        trig(&IrTrigger::CallScripted {
            name: "m__is_big".into(),
            span: sp(0, 1)
        }),
        "m__is_big = yes\n"
    );
    assert_eq!(
        eff(&[IrEffect::CallScripted {
            name: "m__grow".into(),
            span: sp(0, 1)
        }]),
        "m__grow = yes\n"
    );
}

fn gv(name: &str, scope: Option<IrScopeRef>) -> IrArg {
    IrArg::GameValue {
        name: name.into(),
        scope,
    }
}

#[test]
fn game_values_are_written_bare_or_scope_qualified() {
    let e = [
        IrEffect::SetVar {
            name: "t".into(),
            value: gv("stability", None),
            span: sp(0, 1),
        },
        IrEffect::VarOp {
            op: VarOp::Add,
            name: "t".into(),
            value: gv("stability", Some(IrScopeRef::Literal("BEL".into()))),
            span: sp(0, 1),
        },
        IrEffect::VarOp {
            op: VarOp::Sub,
            name: "t".into(),
            value: gv("level", Some(IrScopeRef::Prev)),
            span: sp(0, 1),
        },
        IrEffect::VarOp {
            op: VarOp::Mul,
            name: "t".into(),
            value: gv("x", Some(IrScopeRef::Root)),
            span: sp(0, 1),
        },
    ];
    assert_eq!(
        eff(&e),
        "set_var = {\n\tt = stability\n}\nadd_var = {\n\tt = BEL.stability\n}\n\
         sub_var = {\n\tt = PREV.level\n}\nmul_var = {\n\tt = ROOT.x\n}\n"
    );
}

#[test]
fn trigger_temporaries_use_the_temp_syntax() {
    let t = IrTrigger::And(vec![
        IrTrigger::SetTemp {
            name: "t".into(),
            value: gv("level", None),
            span: sp(0, 1),
        },
        IrTrigger::TempOp {
            op: VarOp::Mul,
            name: "t".into(),
            value: IrArg::Const(PdxValue::Int(10)),
            span: sp(0, 1),
        },
        IrTrigger::TempOp {
            op: VarOp::Div,
            name: "t".into(),
            value: IrArg::Const(PdxValue::Int(2)),
            span: sp(0, 1),
        },
        IrTrigger::CompareGameValue {
            name: "power".into(),
            scope: None,
            op: PdxOp::Gt,
            value: IrArg::Var("t".into()),
            span: sp(0, 1),
        },
    ]);
    assert_eq!(
        trig(&t),
        "set_temp = {\n\tt = level\n}\nmul_temp = {\n\tt = 10\n}\ndiv_temp = {\n\tt = 2\n}\n\
         check_var = {\n\tpower > v:t\n}\n"
    );
}

#[test]
fn game_value_comparisons_rewrite_operators() {
    let c = |op| IrTrigger::CompareGameValue {
        name: "stability".into(),
        scope: Some(IrScopeRef::Literal("BEL".into())),
        op,
        value: gv("other", None),
        span: sp(0, 1),
    };
    assert_eq!(
        trig(&c(PdxOp::Ge)),
        "NOT = {\n\tcheck_var = {\n\t\tBEL.stability < other\n\t}\n}\n"
    );
    assert_eq!(
        trig(&IrTrigger::Not(Box::new(c(PdxOp::Gt)))),
        "NOT = {\n\tcheck_var = {\n\t\tBEL.stability > other\n\t}\n}\n"
    );
    assert_eq!(
        trig(&IrTrigger::Not(Box::new(c(PdxOp::Le)))),
        "check_var = {\n\tBEL.stability > other\n}\n"
    );
}
