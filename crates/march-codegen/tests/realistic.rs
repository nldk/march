//! Lowering against the real HOI4 pack (tests may name the game; `src/` may not).

use march_codegen::{
    CodegenInput, EmitHint, FnBody, FnDef, LowerCtx, generate, lower_effects, lower_trigger,
    negate_arg,
};
use march_diagnostics::{FileId, Span};
use march_hoi4::Hoi4Pack;
use march_ir::construct::ConstructRegistry;
use march_ir::ir::{IrArg, IrEffect, IrLoc, IrTrigger, VarOp};
use march_pdx::{Fixed, PdxOp, PdxValue, write_script};

fn sp() -> Span {
    Span::new(FileId(0), 0, 1)
}

fn pct(s: &str) -> IrArg {
    IrArg::Const(PdxValue::Fixed(Fixed::parse(s).unwrap()))
}

#[test]
fn stability_ge_on_real_pack() {
    let pack = Hoi4Pack::bundled().unwrap();
    let ctx = LowerCtx::from_pack(&pack);
    // `stability >= 30%`
    let t = IrTrigger::Compare {
        game_name: "stability".into(),
        op: PdxOp::Ge,
        value: pct("0.3"),
        span: sp(),
    };
    assert_eq!(
        write_script(&lower_trigger(&t, &ctx)),
        "NOT = {\n\tstability < 0.3\n}\n"
    );
    // `stability > 30%` is native.
    let t = IrTrigger::Compare {
        game_name: "stability".into(),
        op: PdxOp::Gt,
        value: pct("0.3"),
        span: sp(),
    };
    assert_eq!(write_script(&lower_trigger(&t, &ctx)), "stability > 0.3\n");
}

#[test]
fn variables_and_negative_values_on_real_pack() {
    let pack = Hoi4Pack::bundled().unwrap();
    let ctx = LowerCtx::from_pack(&pack);
    let e = vec![
        // `stability -= 5%`
        IrEffect::Call {
            game_name: "add_stability".into(),
            args: vec![("value".into(), negate_arg(&pct("0.05")).unwrap())],
            span: sp(),
        },
        // `this.warReadiness += 2 * 5%` (folded by the checker)
        IrEffect::VarOp {
            op: VarOp::Add,
            name: "belgium_rework__warReadiness".into(),
            value: pct("0.1"),
            span: sp(),
        },
        IrEffect::If {
            cond: IrTrigger::CompareVar {
                name: "belgium_rework__warReadiness".into(),
                op: PdxOp::Le,
                value: pct("0.5"),
                span: sp(),
            },
            then: vec![IrEffect::Call {
                game_name: "add_political_power".into(),
                args: vec![(
                    "value".into(),
                    IrArg::Var("belgium_rework__warReadiness".into()),
                )],
                span: sp(),
            }],
            els: vec![],
            span: sp(),
        },
    ];
    assert_eq!(
        write_script(&lower_effects(&e, &ctx)),
        "add_stability = -0.05\n\
         add_to_variable = {\n\tbelgium_rework__warReadiness = 0.1\n}\n\
         if = {\n\tlimit = {\n\t\tNOT = {\n\t\t\tcheck_variable = {\n\t\t\t\tbelgium_rework__warReadiness > 0.5\n\t\t\t}\n\t\t}\n\t}\n\
         \tadd_political_power = var:belgium_rework__warReadiness\n}\n"
    );
}

#[test]
fn real_pack_output_paths() {
    let pack = Hoi4Pack::bundled().unwrap();
    let input = CodegenInput {
        mod_id: "belgium_rework".into(),
        functions: vec![FnDef {
            name: "belgium_rework__mobilize".into(),
            body: FnBody::Effect(vec![IrEffect::Call {
                game_name: "add_war_support".into(),
                args: vec![("value".into(), pct("0.02"))],
                span: sp(),
            }]),
            hint: EmitHint::Scripted,
            external_uses: 0,
            span: sp(),
        }],
        loc: vec![IrLoc {
            key: "belgium_rework.1.title".into(),
            text: "Une journée à Liège".into(),
            span: sp(),
        }],
        ..Default::default()
    };
    let out = generate(&input, &ConstructRegistry::default(), &pack);
    assert!(out.diagnostics.is_empty(), "{:?}", out.diagnostics);
    let paths: Vec<_> = out.files.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(
        paths,
        vec![
            "common/scripted_effects/belgium_rework_effects.txt",
            "localisation/english/belgium_rework_l_english.yml",
        ]
    );
    assert_eq!(
        out.files[0].bytes,
        b"belgium_rework__mobilize = {\n\tadd_war_support = 0.02\n}\n"
    );
}
