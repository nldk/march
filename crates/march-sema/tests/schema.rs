mod support;

use march_ir::construct::{BlockCtx, BodyCtx, ClauseKind, ForKind, Lowering, NameKind};
use march_ir::types::{Type, UnitKind};
use support::*;

/// The schemas are internal; check them through behaviour and through a
/// second registration (E0801).
#[test]
fn construct_in_user_code_is_e0602() {
    let out =
        run("construct decision for Country {\n    name id prefixed\n    field name: String\n}\n");
    assert_code(&out, "E0602");
}

#[test]
fn duplicate_construct_in_pack_is_e0801() {
    let mut inp = input(&[]);
    inp.pack_lib.push(pack_source(
        "construct widget {\n    name id prefixed\n    lower with hook \"w\"\n}\n",
    ));
    let out = check(&inp);
    assert_code(&out, "E0801");
}

#[test]
fn unknown_type_in_schema_is_e0201() {
    let mut inp = input(&[]);
    inp.pack_lib.push(pack_source(
        "construct gizmo {\n    name id prefixed\n    field size: Gadget\n}\n",
    ));
    assert_code(&check(&inp), "E0201");
}

#[test]
fn focus_schema_defaults_and_kinds_reach_the_ir() {
    let out = run("focusTree T for BEL {\n    focus A {\n        name = \"A\"\n    }\n}\n");
    assert_clean(&out);
    let f = decl(&out, "m__A");
    assert_eq!(f.construct, "focus");
    let time = &f.fields["time"];
    assert_eq!(time.ty, Type::Int(UnitKind::Days));
    assert_eq!(
        time.node,
        march_ir::ir::IrArg::Const(march_pdx::PdxValue::Int(70))
    );
    assert_eq!(
        f.fields["icon"].node,
        march_ir::ir::IrArg::Const(march_pdx::PdxValue::Ident("goal_unknown".into()))
    );
    // `name` is a String field: its value is the loc key.
    assert_eq!(
        f.fields["name"].node,
        march_ir::ir::IrArg::Const(march_pdx::PdxValue::Ident("m__A.name".into()))
    );
}

#[test]
fn schema_conversion_unit() {
    // Indirect check of every schema entry kind through the test construct.
    let out = run(
        "widget W {\n    size = 3\n    label = \"Hi\"\n    check (atWar)\n    onUse { politicalPower += 1 }\n    part { atWar }\n    cap { politicalPower += 2 }\n}\n",
    );
    assert_clean(&out);
    let w = decl(&out, "m__W");
    assert!(matches!(
        w.clauses["check"],
        march_ir::ir::IrClause::Trigger(_)
    ));
    assert!(matches!(
        w.blocks["onUse"],
        march_ir::ir::IrBlock::Effect(_)
    ));
    assert_eq!(w.children.len(), 2);
    assert_eq!(w.children[0].generated_id, "m__W.part1");
    assert!(matches!(
        w.children[0].blocks["body"],
        march_ir::ir::IrBlock::Trigger(_)
    ));
    assert_eq!(w.children[1].generated_id, "m__W.cap1");
    let _ = (
        BlockCtx::Effect,
        BodyCtx::Decls,
        ClauseKind::Trigger,
        ForKind::None,
        Lowering::Hook(String::new()),
        NameKind::None,
    );
}
