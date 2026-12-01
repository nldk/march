mod common;

use common::*;
use march_check::{LintContext, Program, lint, sprites_in_gfx};
use march_codegen::{FnBody, FnDef, Item};
use march_diagnostics::{Diagnostic, Severity};
use march_ir::ir::{IrEffect, IrLoc, IrTrigger, RefExpr, VarOp};
use march_pdx::PdxOp;
use std::collections::BTreeSet;

fn run(p: &Program) -> Vec<Diagnostic> {
    run_with(p, None)
}

fn run_with(p: &Program, sprites: Option<&BTreeSet<String>>) -> Vec<Diagnostic> {
    let rules = rules();
    let pack = pack();
    let diags = lint(
        p,
        &LintContext {
            rules: &rules,
            pack: &pack,
            known_sprites: sprites,
        },
    );
    assert!(diags.iter().all(|d| d.severity == Severity::Warning));
    diags
}

fn codes(diags: &[Diagnostic]) -> Vec<&str> {
    diags.iter().map(|d| d.code).collect()
}

/// An event with a title (so only W1101 can fire).
fn event(id: &str, start: u32) -> march_ir::ir::IrDecl {
    with_field(
        decl("event", id, sp(start, start + 10)),
        "title",
        string("T"),
    )
}

#[test]
fn unfired_event_warns_fired_does_not() {
    let firing = with_effects(
        decl("other", "m__X", sp(100, 120)),
        "reward",
        vec![call("country_event", "m.2", sp(105, 110))],
    );
    let diags = run(&program(vec![event("m.1", 0), event("m.2", 20), firing]));
    assert_eq!(codes(&diags), ["W1101"], "{diags:?}");
    assert!(diags[0].message.contains("m.1"), "{}", diags[0].message);
    assert_eq!(diags[0].primary.span, sp(0, 10));
}

#[test]
fn events_fired_from_functions_raw_text_or_externally_are_fine() {
    let mut p = program(vec![event("m.1", 0), event("m.2", 20), event("m.3", 40)]);
    p.code.functions = vec![FnDef {
        name: "m__f".into(),
        body: FnBody::Effect(vec![call("country_event", "m.1", sp(60, 70))]),
        hint: Default::default(),
        external_uses: 0,
        span: sp(60, 80),
    }];
    p.code.items.push(Item::Raw {
        path: "common/on_actions/x.txt".into(),
        text: "on_startup = { effect = { country_event = m.2 } }".into(),
        span: sp(90, 99),
    });
    p.externals.insert("m.3".into());
    assert!(run(&p).is_empty(), "{:?}", run(&p));
}

#[test]
fn self_firing_event_is_exempt() {
    let a = with_field(event("m.1", 0), "triggeredOnly", ident("no"));
    let b = with_field(
        event("m.2", 20),
        "mtth",
        march_ir::ir::IrArg::Const(march_pdx::PdxValue::Int(30)),
    );
    let c = with_field(
        event("m.3", 40),
        "mtth",
        march_ir::ir::IrArg::Const(march_pdx::PdxValue::Int(0)),
    );
    assert_eq!(codes(&run(&program(vec![a, b, c]))), ["W1101"]);
}

#[test]
fn event_firing_itself_still_warns() {
    let mut e = event("m.1", 0);
    let mut option = decl("option", "", sp(2, 8));
    option = with_effects(option, "body", vec![call("country_event", "m.1", sp(3, 4))]);
    e.children.push(option);
    assert_eq!(codes(&run(&program(vec![e]))), ["W1101"]);
}

#[test]
fn allow_silences_by_name_and_code() {
    let mut p = program(vec![event("m.1", 0), event("m.2", 20)]);
    p.allows = vec![
        allow(sp(0, 10), &["neverFired"]),
        allow(sp(20, 30), &["W1101"]),
    ];
    assert!(run(&p).is_empty());
}

fn focus(id: &str, start: u32) -> march_ir::ir::IrDecl {
    with_field(
        decl("focus", id, sp(start, start + 10)),
        "name",
        string("N"),
    )
}

#[test]
fn prerequisite_cycle_is_never_available() {
    let a = with_refs(focus("m__A", 0), "requires", id("m__B"));
    let b = with_refs(focus("m__B", 20), "requires", id("m__A"));
    let c = with_refs(focus("m__C", 40), "requires", id("m__A"));
    let d = focus("m__D", 60);
    let diags = run(&program(vec![a, b, c, d]));
    assert_eq!(codes(&diags), ["W1102", "W1102", "W1102"], "{diags:?}");
    assert!(
        diags[0].help.as_deref().unwrap_or("").contains("cycle"),
        "{:?}",
        diags[0]
    );
    assert!(diags[2].message.contains("m__C"));
}

#[test]
fn excluded_prerequisite_is_never_available() {
    let a = focus("m__A", 0);
    let b = with_refs(
        with_refs(focus("m__B", 20), "requires", id("m__A")),
        "excludes",
        id("m__A"),
    );
    // exclusion written on the other side counts too
    let c = focus("m__C", 40);
    let d = with_refs(focus("m__D", 60), "excludes", id("m__E"));
    let e = with_refs(focus("m__E", 80), "requires", id("m__D"));
    // two required focuses that exclude each other
    let f = with_refs(focus("m__F", 100), "excludes", id("m__C"));
    let g = with_refs(
        focus("m__G", 120),
        "requires",
        RefExpr::And(vec![id("m__C"), id("m__F")]),
    );
    let diags = run(&program(vec![a, b, c, d, e, f, g]));
    let flagged: Vec<&str> = diags.iter().map(|d| d.message.as_str()).collect();
    assert_eq!(codes(&diags), ["W1102", "W1102", "W1102"], "{flagged:?}");
    assert!(flagged[0].contains("m__B"));
    assert!(flagged[1].contains("m__E"));
    assert!(flagged[2].contains("m__G"));
    assert!(
        diags[0]
            .help
            .as_deref()
            .unwrap_or("")
            .contains("mutually exclusive")
    );
}

#[test]
fn or_with_one_available_branch_and_unknown_ids_are_fine() {
    let a = with_refs(focus("m__A", 0), "requires", id("m__B"));
    let b = with_refs(focus("m__B", 20), "requires", id("m__A"));
    let c = with_refs(
        focus("m__C", 40),
        "requires",
        RefExpr::Or(vec![id("m__A"), id("other_mod_focus")]),
    );
    let diags = run(&program(vec![a, b, c]));
    assert_eq!(codes(&diags), ["W1102", "W1102"], "{diags:?}");
}

#[test]
fn flag_checked_never_set_and_set_never_checked() {
    let a = with_trigger(
        with_effects(
            decl("other", "m__A", sp(0, 50)),
            "reward",
            vec![
                call("set_flag", "m_both", sp(1, 2)),
                call("set_flag", "m_only_set", sp(3, 4)),
                call("clr_flag", "m_only_set", sp(5, 6)),
            ],
        ),
        "available",
        IrTrigger::And(vec![
            tcall("has_flag", "m_both", sp(10, 11)),
            tcall("has_flag", "m_only_checked", sp(12, 13)),
        ]),
    );
    let diags = run(&program(vec![a]));
    assert_eq!(codes(&diags), ["W1103", "W1104"], "{diags:?}");
    assert!(diags[0].message.contains("flag `m_only_checked`"));
    assert_eq!(diags[0].primary.span, sp(12, 13));
    assert!(diags[1].message.contains("flag `m_only_set`"));
    assert_eq!(diags[1].primary.span, sp(3, 4));
}

#[test]
fn variables_too() {
    let a = with_trigger(
        with_effects(
            decl("other", "m__A", sp(0, 50)),
            "reward",
            vec![
                IrEffect::SetVar {
                    name: "m__read".into(),
                    value: ident("1"),
                    span: sp(1, 2),
                },
                IrEffect::VarOp {
                    op: VarOp::Add,
                    name: "m__unread".into(),
                    value: march_ir::ir::IrArg::Var("m__read".into()),
                    span: sp(3, 4),
                },
            ],
        ),
        "available",
        IrTrigger::CompareVar {
            name: "m__never_set".into(),
            op: PdxOp::Gt,
            value: ident("1"),
            span: sp(10, 11),
        },
    );
    let diags = run(&program(vec![a]));
    assert_eq!(codes(&diags), ["W1103", "W1104"], "{diags:?}");
    assert!(diags[0].message.contains("variable `m__never_set`"));
    assert!(diags[1].message.contains("variable `m__unread`"));
}

#[test]
fn a_variable_with_a_default_is_set_when_the_game_starts() {
    let check = |name: &str| IrTrigger::CompareVar {
        name: name.into(),
        op: PdxOp::Gt,
        value: ident("1"),
        span: sp(10, 11),
    };
    let a = with_trigger(
        decl("other", "m__A", sp(0, 50)),
        "available",
        IrTrigger::And(vec![check("m__ready"), check("m__zero")]),
    );
    let mut p = program(vec![a]);
    let var = |name: &str, v: i64| march_ir::ir::IrVar {
        name: name.into(),
        scope: "Country".into(),
        ty: march_ir::types::Type::Int(march_ir::types::UnitKind::None),
        default: march_ir::ir::IrArg::Const(march_pdx::PdxValue::Int(v)),
        span: sp(20, 21),
    };
    p.code.vars = vec![var("m__ready", 5), var("m__zero", 0)];
    let diags = run(&p);
    assert_eq!(codes(&diags), ["W1103"], "{diags:?}");
    assert!(diags[0].message.contains("variable `m__zero`"));
}

/// Game values are the game's, not variables the mod must set; trigger
/// temporaries are set by the condition that reads them.
#[test]
fn game_values_and_trigger_temporaries() {
    use march_ir::ir::IrArg;
    let gv = |name: &str| IrArg::GameValue {
        name: name.into(),
        scope: None,
    };
    let a = with_trigger(
        decl("other", "m__A", sp(0, 50)),
        "available",
        IrTrigger::And(vec![
            IrTrigger::SetTemp {
                name: "m__tmp_1".into(),
                value: gv("level"),
                span: sp(1, 2),
            },
            IrTrigger::TempOp {
                op: VarOp::Mul,
                name: "m__tmp_1".into(),
                value: ident("2"),
                span: sp(1, 2),
            },
            IrTrigger::CompareGameValue {
                name: "stability".into(),
                scope: None,
                op: PdxOp::Gt,
                value: IrArg::Var("m__tmp_1".into()),
                span: sp(3, 4),
            },
            IrTrigger::CompareVar {
                name: "m__tmp_1".into(),
                op: PdxOp::Gt,
                value: gv("war_support"),
                span: sp(5, 6),
            },
        ]),
    );
    let diags = run(&program(vec![a]));
    assert!(diags.is_empty(), "{diags:?}");
}

#[test]
fn externals_raw_and_allowed_uses_are_not_reported() {
    let a = with_effects(
        decl("other", "m__A", sp(0, 50)),
        "reward",
        vec![
            call("set_flag", "ext_flag", sp(1, 2)),
            call("set_flag", "raw_flag", sp(3, 4)),
            call("set_flag", "allowed_flag", sp(5, 6)),
            IrEffect::Raw {
                text: "if = { limit = { has_country_flag = raw_flag } }".into(),
                span: sp(7, 8),
            },
        ],
    );
    let mut p = program(vec![a]);
    p.externals.insert("ext_flag".into());
    p.allows = vec![allow(sp(5, 6), &["neverChecked"])];
    assert!(run(&p).is_empty(), "{:?}", run(&p));
}

#[test]
fn missing_title_warns_hidden_and_loc_entries_do_not() {
    let fired = |d: march_ir::ir::IrDecl| d; // all exempt from W1101 below
    let no_title = fired(decl("event", "m.1", sp(0, 10)));
    let empty = with_field(decl("event", "m.2", sp(20, 30)), "title", string(""));
    let hidden = with_field(decl("event", "m.3", sp(40, 50)), "hidden", ident("yes"));
    let from_loc = decl("event", "m.4", sp(60, 70));
    let mut p = program(vec![no_title, empty, hidden]);
    p.code.items.push(Item::Decl {
        decl: from_loc,
        loc: vec![IrLoc {
            key: "m.4.title".into(),
            text: "Title".into(),
            span: sp(60, 70),
        }],
    });
    p.externals
        .extend(["m.1", "m.2", "m.3", "m.4"].map(String::from));
    let diags = run(&p);
    assert_eq!(codes(&diags), ["W1105", "W1105"], "{diags:?}");
    assert!(diags[0].message.contains("m.1") && diags[0].message.contains("title"));
    assert!(diags[1].message.contains("m.2"));
}

#[test]
fn missing_icon_only_with_known_sprites() {
    let a = with_field(focus("m__A", 0), "icon", ident("goal_known"));
    let b = with_field(focus("m__B", 20), "icon", ident("GFX_goal_missing"));
    let c = focus("m__C", 40); // default goal_unknown
    let p = program(vec![a, b, c]);
    assert!(run(&p).is_empty());
    let known: BTreeSet<String> = ["GFX_goal_known", "GFX_goal_unknown"]
        .map(String::from)
        .into();
    let diags = run_with(&p, Some(&known));
    assert_eq!(codes(&diags), ["W1106"], "{diags:?}");
    assert!(diags[0].message.contains("GFX_goal_missing"));
}

#[test]
fn sprites_in_gfx_reads_names() {
    let (nodes, _) = march_pdx::reader::read_script(
        "spriteTypes = { spriteType = { name = \"GFX_a\" texturefile = x } frameAnimatedSpriteType = { name = GFX_b } }\nobjectTypes = { x = { name = GFX_not } }",
        march_diagnostics::FileId(0),
    );
    assert_eq!(sprites_in_gfx(&nodes, "spritetypes"), ["GFX_a", "GFX_b"]);
}
