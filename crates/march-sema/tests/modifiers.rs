//! Modifier blocks (`block x: modifier`) and enums backed by game data.

mod support;

use march_gamepack::GameObject;
use march_ir::ir::{IrBlock, IrModifier};
use march_pdx::{Fixed, PdxValue};
use support::*;

fn mods(out: &march_sema::CheckOutput) -> Vec<(String, PdxValue)> {
    match decl(out, "m__B").blocks.get("mods") {
        Some(IrBlock::Modifiers(m)) => m
            .iter()
            .map(|m| match m {
                IrModifier::Set {
                    game_name, value, ..
                } => (game_name.clone(), value.clone()),
                IrModifier::Raw { text, .. } => ("<raw>".into(), PdxValue::Str(text.trim().into())),
                IrModifier::Remove { game_name, .. } => {
                    (format!("-{game_name}"), PdxValue::Ident(String::new()))
                }
            })
            .collect(),
        other => panic!("no modifier block: {other:?}"),
    }
}

#[test]
fn modifiers_are_typed_and_written_with_game_names() {
    let out = run(
        "buff B {\n mods {\n  stability = -5%\n  politicalPowerGain = 0.1\n  weeklyManpower = 100\n  disableStrategicRedeployment = true\n  paradox { custom_modifier_tooltip = x }\n }\n}\n",
    );
    assert_clean(&out);
    assert_eq!(
        mods(&out),
        vec![
            ("stability_factor".into(), PdxValue::Fixed(Fixed(-50))),
            ("political_power_gain".into(), PdxValue::Fixed(Fixed(100))),
            ("weekly_manpower".into(), PdxValue::Int(100)),
            ("disable_strategic_redeployment".into(), PdxValue::Int(1)),
            (
                "<raw>".into(),
                PdxValue::Str("custom_modifier_tooltip = x".into())
            ),
        ]
    );
}

#[test]
fn modifier_units_are_checked() {
    let out = run("buff B { mods { stability = 5 } }\n");
    assert_code(&out, "E0303");
    let out = run("buff B { mods { weeklyManpower = 1.5 } }\n");
    assert_code(&out, "E0302");
}

#[test]
fn unknown_modifier_names_the_march_name() {
    for name in ["stabilityFactor", "stability_factor"] {
        let out = run(&format!("buff B {{ mods {{ {name} = 5% }} }}\n"));
        let d = diag(&out, "E0611");
        assert!(
            d.help.as_deref().unwrap_or("").contains("`stability`"),
            "{d:?}"
        );
    }
    let out = run("buff B { mods { noSuchThing = 1 } }\n");
    assert_code(&out, "E0611");
}

#[test]
fn modifier_blocks_take_only_constant_assignments() {
    let out = run("buff B { mods { stability += 1% } }\n");
    assert_code(&out, "E0606");
    let out = run("buff B { mods { stability = 1%; stability = 2% } }\n");
    assert_code(&out, "E0606");
    let out = run("buff B { mods { politicalPowerGain = this.politicalPower } }\n");
    assert!(
        codes(&out).iter().any(|c| *c == "E0401" || *c == "E0309"),
        "{:?}",
        out.diagnostics
    );
}

#[test]
fn enum_values_from_game_data() {
    // Degraded mode: any identifier, with W0301.
    let out = run("buff B { leader = career_officer; traits = [brave, lucky] }\n");
    assert_clean(&out);
    assert_code(&out, "W0301");
    let b = decl(&out, "m__B");
    assert_eq!(
        b.fields["leader"].node,
        march_ir::ir::IrArg::Const(PdxValue::Ident("career_officer".into()))
    );

    // With game data: its objects are the values.
    let mut inp = input(&[("main", "buff B { leader = brave; traits = [brave] }\n")]);
    inp.game = game_data();
    inp.game.objects.insert(
        "LeaderTrait".into(),
        vec![GameObject {
            id: "brave".into(),
            name: "brave".into(),
            props: Default::default(),
        }],
    );
    let out = check(&inp);
    assert_clean(&out);
    assert!(!codes(&out).contains(&"W0301"), "{:?}", out.diagnostics);

    let mut inp = input(&[("main", "buff B { leader = coward }\n")]);
    inp.game = game_data();
    inp.game.objects.insert(
        "LeaderTrait".into(),
        vec![GameObject {
            id: "brave".into(),
            name: "brave".into(),
            props: Default::default(),
        }],
    );
    assert_code(&check(&inp), "E0201");
}
