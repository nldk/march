//! `opinionModifier` (mod-defined opinion modifiers, packs/hoi4/lib/
//! opinion.march): MARCH source → common/opinion_modifiers, compared with
//! the shape of the 1.20 game's common/opinion_modifiers/*.txt
//! (`opinion_modifiers = { protest_action_light = { value = -10 months =
//! 12 decay = 1 } }`, the header documents `value`, `min_trust`,
//! `max_trust`, `decay`, `months/years/days` and `trade`), and their use
//! in the opinion effects and triggers and in a setup's `opinion { … }`.

mod common;

use common::{compile, compile_with};
use march_pdx::patch::PatchOp;

const MODIFIERS: &str = r#"opinionModifier Rivalry {
    name = "Old Rivalry"
    value = -20
    decay = 1
    months = 12
    min = -50
    max = 0
}

opinionModifier TradePartner {
    name = "Trade Partner"
    value = 15
    decay = 0.5
    years = 2
    trade = true
}

opinionModifier Guarantor {
    name = "Our Guarantor"
    value = 30
    target = true
}
"#;

fn game_with_modifiers(names: &[&str]) -> march_gamepack::GameData {
    let mut game = march_gamepack::GameData::default();
    game.objects.insert(
        "OpinionModifier".into(),
        names
            .iter()
            .map(|n| march_gamepack::GameObject {
                id: (*n).into(),
                name: (*n).into(),
                props: Default::default(),
            })
            .collect(),
    );
    game
}

#[test]
fn opinion_modifier_writes_its_file_and_loc() {
    let out = compile(MODIFIERS);
    out.assert_clean();
    assert_eq!(
        out.file("common/opinion_modifiers/m_opinion_modifiers.txt"),
        "opinion_modifiers = {\n\
         \tm__Rivalry = {\n\
         \t\tvalue = -20\n\
         \t\tdecay = 1\n\
         \t\tmonths = 12\n\
         \t\tmin_trust = -50\n\
         \t\tmax_trust = 0\n\
         \t}\n\
         \tm__TradePartner = {\n\
         \t\tvalue = 15\n\
         \t\tdecay = 0.5\n\
         \t\tyears = 2\n\
         \t\ttrade = yes\n\
         \t}\n\
         \tm__Guarantor = {\n\
         \t\tvalue = 30\n\
         \t\ttarget = yes\n\
         \t}\n\
         }\n"
    );
    let loc = out.file("localisation/english/m_l_english.yml");
    for want in [
        " m__Rivalry:0 \"Old Rivalry\"\n",
        " m__TradePartner:0 \"Trade Partner\"\n",
        " m__Guarantor:0 \"Our Guarantor\"\n",
    ] {
        assert!(loc.contains(want), "missing {want:?} in\n{loc}");
    }
}

/// The opinion effects and `hasOpinionModifier` take the mod's modifiers
/// (written by their generated id) and the game's (by their game name);
/// an unknown name is an error with the game's list, W0301 without it.
#[test]
fn add_opinion_modifier_takes_mod_and_game_modifiers() {
    let src = format!(
        "{MODIFIERS}\nspirit Tension for BEL {{\n name = \"Tension\"\n \
         available (hasOpinionModifier(Rivalry))\n \
         onAdd {{\n  addOpinionModifier(target: FRA, modifier: Rivalry)\n  \
         addOpinionModifier(target: GER, modifier: protest_action_light)\n  \
         reverseAddOpinionModifier(target: NED, modifier: TradePartner)\n  \
         removeOpinionModifier(target: FRA, modifier: Rivalry)\n }}\n}}\n"
    );
    let out = compile_with(
        &src,
        game_with_modifiers(&["protest_action_light"]),
        Vec::new(),
    );
    out.assert_clean();
    let ideas = out.file("common/ideas/m_ideas.txt");
    for want in [
        "add_opinion_modifier = {\n\t\t\t\t\ttarget = FRA\n\t\t\t\t\tmodifier = m__Rivalry\n",
        "add_opinion_modifier = {\n\t\t\t\t\ttarget = GER\n\t\t\t\t\tmodifier = protest_action_light\n",
        "reverse_add_opinion_modifier = {\n\t\t\t\t\ttarget = NED\n\t\t\t\t\tmodifier = m__TradePartner\n",
        "remove_opinion_modifier = {\n\t\t\t\t\ttarget = FRA\n\t\t\t\t\tmodifier = m__Rivalry\n",
        "has_opinion_modifier = m__Rivalry",
    ] {
        assert!(ideas.contains(want), "missing {want:?} in\n{ideas}");
    }

    let unknown = "spirit S for BEL {\n name = \"S\"\n onAdd { addOpinionModifier(target: FRA, modifier: no_such_modifier) }\n}\n";
    let with_game = compile_with(
        unknown,
        game_with_modifiers(&["protest_action_light"]),
        Vec::new(),
    );
    assert!(
        with_game.codes().contains(&"E0201"),
        "{:?}",
        with_game.codes()
    );
    let degraded = compile(unknown);
    degraded.assert_clean();
    assert!(
        degraded.codes().contains(&"W0301"),
        "{:?}",
        degraded.codes()
    );
}

/// `opinion { … }` in a setup's `diplomacy`: a number is a static modifier
/// of its own (as before); a modifier name adds that modifier (`-=`
/// removes it).
#[test]
fn setup_opinion_uses_the_mod_modifier() {
    let src = format!(
        "{MODIFIERS}\nsetup BEL {{\n diplomacy {{\n  opinion {{\n   NED += 20\n   \
         FRA += Rivalry\n   GER = protest_action_light\n   LUX -= Rivalry\n  }}\n }}\n}}\n"
    );
    let out = compile_with(
        &src,
        game_with_modifiers(&["protest_action_light"]),
        Vec::new(),
    );
    out.assert_clean();
    let raw: Vec<String> = out.patches[0]
        .steps
        .iter()
        .filter_map(|s| match &s.op {
            PatchOp::Raw(nodes) => Some(march_pdx::write_script(nodes).trim().to_owned()),
            _ => None,
        })
        .collect();
    for want in [
        "add_opinion_modifier = {\n\ttarget = NED\n\tmodifier = m_setup_BEL_NED\n}",
        "add_opinion_modifier = {\n\ttarget = FRA\n\tmodifier = m__Rivalry\n}",
        "add_opinion_modifier = {\n\ttarget = GER\n\tmodifier = protest_action_light\n}",
        "remove_opinion_modifier = {\n\ttarget = LUX\n\tmodifier = m__Rivalry\n}",
    ] {
        assert!(raw.iter().any(|r| r == want), "no {want:?} in {raw:#?}");
    }
    // Only the number makes a static modifier of the setup's own.
    assert_eq!(
        out.file("common/opinion_modifiers/m_setup_opinions.txt"),
        "opinion_modifiers = {\n\tm_setup_BEL_NED = {\n\t\tvalue = 20\n\t}\n}\n"
    );
    // A name that is no opinion modifier is an error.
    let bad = compile_with(
        "setup BEL { diplomacy { opinion { FRA += no_such_modifier } } }\n",
        game_with_modifiers(&["protest_action_light"]),
        Vec::new(),
    );
    assert!(bad.codes().contains(&"E0201"), "{:?}", bad.codes());
}

#[test]
fn two_timers_is_e1380() {
    for timers in [
        "days = 10\n months = 1",
        "months = 6\n years = 1",
        "days = 1\n years = 1",
    ] {
        let out = compile(&format!(
            "opinionModifier M {{\n name = \"M\"\n value = 10\n {timers}\n}}\n"
        ));
        assert!(
            out.codes().contains(&"E1380"),
            "{timers}: {:?}",
            out.codes()
        );
    }
}

#[test]
fn zero_value_is_w1380() {
    let out = compile("opinionModifier M {\n name = \"M\"\n value = 0\n}\n");
    out.assert_clean();
    assert!(out.codes().contains(&"W1380"), "{:?}", out.codes());
    let fine = compile("opinionModifier M {\n name = \"M\"\n value = 5\n}\n");
    assert!(!fine.codes().contains(&"W1380"), "{:?}", fine.codes());
}

/// The game's opinion modifiers are read from common/opinion_modifiers,
/// its files use the keys the hook writes, and the showcase's
/// `large_increase` resolves.
#[test]
#[ignore = "needs an installed game"]
fn real_install_opinion_modifiers() {
    use march_gamepack::GamePack;
    let Some(install) = common::real_install() else {
        return;
    };
    let pack = march_hoi4::Hoi4Pack::bundled().unwrap();
    let game = pack.load_game(Some(&install)).unwrap();
    let names: Vec<&str> = game.objects["OpinionModifier"]
        .iter()
        .map(|o| o.id.as_str())
        .collect();
    for want in ["protest_action_light", "large_increase", "guarantee"] {
        assert!(names.contains(&want), "{want}");
    }
    let mut text = String::new();
    for e in std::fs::read_dir(install.join("common/opinion_modifiers")).unwrap() {
        let p = e.unwrap().path();
        text.push_str(&String::from_utf8_lossy(&std::fs::read(&p).unwrap()));
    }
    let text: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    for key in [
        "value =",
        "decay =",
        "days =",
        "months =",
        "years =",
        "trade = yes",
        "min_trust =",
        "max_trust =",
        "target = yes",
    ] {
        assert!(text.contains(key), "{key}");
    }
    let out = compile_with(
        &format!(
            "{MODIFIERS}\nspirit S for BEL {{\n name = \"S\"\n onAdd {{\n  \
             addOpinionModifier(target: FRA, modifier: large_increase)\n  \
             addOpinionModifier(target: FRA, modifier: Rivalry)\n }}\n}}\n"
        ),
        game,
        Vec::new(),
    );
    out.assert_clean();
    assert!(!out.codes().contains(&"W0301"), "{:?}", out.codes());
}

/// Whole numbers are values only of an enum that takes them (`[[enum]]
/// ints`: the setup's `opinion`), never fractions or percentages, and not
/// of the effects' `OpinionModifier`.
#[test]
fn numbers_only_where_the_enum_takes_them() {
    for bad in [
        "setup BEL { diplomacy { opinion { NED += 1.5 } } }\n",
        "setup BEL { diplomacy { opinion { NED += 20% } } }\n",
        "spirit S for BEL {\n name = \"S\"\n onAdd { addOpinionModifier(target: FRA, modifier: 5) }\n}\n",
    ] {
        let out = compile(bad);
        assert!(
            out.diagnostics
                .iter()
                .any(|d| d.severity == march_diagnostics::Severity::Error),
            "{bad}: {:?}",
            out.codes()
        );
    }
    compile("setup BEL { diplomacy { opinion { NED += 20; FRA -= 10 } } }\n").assert_clean();
}
