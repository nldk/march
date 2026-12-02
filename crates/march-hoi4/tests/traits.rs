//! `trait` (mod-defined leader traits): MARCH source → common/country_leader
//! and common/unit_leader, compared with the shape of the 1.20 game's
//! common/country_leader/00_traits.txt (`leader_traits = { dictator = {
//! random = no political_power_factor = 0.25 … } }`) and
//! common/unit_leader/00_traits.txt (its header documents `type`,
//! `trait_type`, `attack_skill`, …, `modifier`).

mod common;

use common::{compile, compile_with};

const TRAITS: &str = r#"trait IronWill {
    kind = countryLeader
    name = "Iron Will"
    desc = "Never bends."
    modifiers { stability = 5%; politicalPowerGain = 0.1 }
    targetedModifier for GER {
        modifiers { attackBonusAgainst = 10% }
    }
}

trait TrenchVeteran {
    kind = land
    name = "Trench Veteran"
    attack = 1
    defense = 2
    modifiers { armyCoreDefence = 5% }
}

trait OldSalt {
    kind = navy
    name = "Old Salt"
    traitType = basic
    maneuvering = 1
}
"#;

#[test]
fn country_leader_traits_file() {
    let out = compile(TRAITS);
    out.assert_clean();
    assert_eq!(
        out.file("common/country_leader/m_traits.txt"),
        "leader_traits = {\n\
         \tm__IronWill = {\n\
         \t\trandom = no\n\
         \t\tstability_factor = 0.05\n\
         \t\tpolitical_power_gain = 0.1\n\
         \t\ttargeted_modifier = {\n\
         \t\t\ttag = GER\n\
         \t\t\tattack_bonus_against = 0.1\n\
         \t\t}\n\
         \t}\n\
         }\n"
    );
}

#[test]
fn unit_leader_traits_file() {
    let out = compile(TRAITS);
    out.assert_clean();
    assert_eq!(
        out.file("common/unit_leader/m_traits.txt"),
        "leader_traits = {\n\
         \tm__TrenchVeteran = {\n\
         \t\ttype = land\n\
         \t\ttrait_type = personality_trait\n\
         \t\tattack_skill = 1\n\
         \t\tdefense_skill = 2\n\
         \t\tmodifier = {\n\
         \t\t\tarmy_core_defence_factor = 0.05\n\
         \t\t}\n\
         \t}\n\
         \tm__OldSalt = {\n\
         \t\ttype = navy\n\
         \t\ttrait_type = basic_trait\n\
         \t\tmaneuvering_skill = 1\n\
         \t}\n\
         }\n"
    );
}

#[test]
fn trait_localisation() {
    let out = compile(TRAITS);
    let loc = out.file("localisation/english/m_l_english.yml");
    for want in [
        " m__IronWill:0 \"Iron Will\"\n",
        " m__IronWill_desc:0 \"Never bends.\"\n",
        " m__TrenchVeteran:0 \"Trench Veteran\"\n",
    ] {
        assert!(loc.contains(want), "missing {want:?} in\n{loc}");
    }
}

/// The mod's traits are values of the roles' trait lists, next to the
/// game's own.
#[test]
fn characters_use_mod_traits() {
    let out = compile(&format!(
        "{TRAITS}\ncharacter Leopold for BEL {{\n name = \"Leopold\"\n countryLeader {{\n  ideology = conservatism\n  traits = [IronWill]\n }}\n corpsCommander {{ traits = [TrenchVeteran, career_officer] }}\n}}\n\
         character Admiral for BEL {{\n name = \"Admiral\"\n navyLeader {{ traits = [OldSalt] }}\n}}\n"
    ));
    out.assert_clean();
    let text = out.file("common/characters/m_BEL.txt");
    for want in [
        "\t\tcountry_leader = {\n\t\t\tideology = conservatism\n\t\t\ttraits = {\n\t\t\t\tm__IronWill\n\t\t\t}\n",
        "\t\tcorps_commander = {\n\t\t\ttraits = {\n\t\t\t\tm__TrenchVeteran\n\t\t\t\tcareer_officer\n\t\t\t}\n",
        "\t\tnavy_leader = {\n\t\t\ttraits = {\n\t\t\t\tm__OldSalt\n\t\t\t}\n",
    ] {
        assert!(text.contains(want), "missing {want:?} in\n{text}");
    }
}

/// A trait of another kind than the role takes is an error: a country
/// leader trait on a general, a navy trait on a general, a land trait on
/// an admiral or a country leader.
#[test]
fn trait_kind_mismatch_is_an_error() {
    for role in [
        "corpsCommander { traits = [IronWill] }",
        "fieldMarshal { traits = [OldSalt] }",
        "navyLeader { traits = [TrenchVeteran] }",
        "countryLeader {\n  ideology = conservatism\n  traits = [TrenchVeteran]\n }",
        "advisor {\n  slot = theorist\n  traits = [OldSalt]\n }",
    ] {
        let out = compile(&format!(
            "{TRAITS}\ncharacter C {{\n name = \"C\"\n {role}\n}}\n"
        ));
        let errs: Vec<_> = out
            .diagnostics
            .iter()
            .filter(|d| d.code == "E0302")
            .collect();
        assert!(!errs.is_empty(), "{role}: {:?}", out.codes());
        assert!(errs[0].message.contains("kind"), "{}", errs[0].message);
    }
}

/// `anyUnitLeader` traits fit every commander, `land` both army roles.
#[test]
fn broad_unit_traits_fit_every_matching_role() {
    let out = compile(
        "trait Lucky {\n kind = anyUnitLeader\n name = \"Lucky\"\n}\n\
         trait Steady {\n kind = land\n name = \"Steady\"\n}\n\
         character C {\n name = \"C\"\n corpsCommander { traits = [Lucky, Steady] }\n fieldMarshal { traits = [Lucky, Steady] }\n navyLeader { traits = [Lucky] }\n}\n",
    );
    out.assert_clean();
}

/// E1321: unit leader settings on a country leader trait, bonuses on a
/// unit leader trait.
#[test]
fn trait_fields_must_fit_its_kind() {
    for body in [
        "kind = countryLeader\n attack = 1",
        "kind = countryLeader\n traitType = basic",
        "kind = land\n targetedModifier for GER { modifiers { attackBonusAgainst = 10% } }",
        "kind = navy\n equipmentBonus { equipment = x; reliability = 5% }",
    ] {
        let out = compile(&format!("trait T {{\n name = \"T\"\n {body}\n}}\n"));
        assert!(out.codes().contains(&"E1321"), "{body}: {:?}", out.codes());
    }
}

/// The game's own unit leader traits are checked per role by their `roles`
/// (from the trait's `type`): a navy trait of the game on a general is
/// unknown there.
#[test]
fn game_unit_traits_are_checked_per_role() {
    let mut game = march_gamepack::GameData::default();
    let obj = |id: &str, roles: &str| march_gamepack::GameObject {
        id: id.into(),
        name: id.into(),
        props: [("roles".to_owned(), roles.to_owned())].into(),
    };
    game.objects.insert(
        "UnitLeaderTrait".into(),
        vec![
            obj("career_officer", "corpsCommander fieldMarshal"),
            obj("seawolf", "navyLeader"),
        ],
    );
    let ok = compile_with(
        "character C {\n name = \"C\"\n corpsCommander { traits = [career_officer] }\n navyLeader { traits = [seawolf] }\n}\n",
        game.clone(),
        Vec::new(),
    );
    ok.assert_clean();
    let bad = compile_with(
        "character C {\n name = \"C\"\n corpsCommander { traits = [seawolf] }\n}\n",
        game,
        Vec::new(),
    );
    assert!(bad.codes().contains(&"E0201"), "{:?}", bad.codes());
}

/// Blocks of a role written `advisor { … }` (`onAdd`) are the role's.
#[test]
fn advisor_blocks_inside_roles() {
    let out = compile(
        "character Adv for BEL {\n name = \"Adv\"\n advisor {\n  slot = theorist\n  onAdd { politicalPower += 10 }\n }\n}\n",
    );
    out.assert_clean();
    assert!(
        out.file("common/characters/m_BEL.txt")
            .contains("\t\t\ton_add = {\n\t\t\t\tadd_political_power = 10\n\t\t\t}\n")
    );
}

fn enum_values(name: &str) -> Vec<(String, String)> {
    use march_gamepack::GamePack;
    march_hoi4::Hoi4Pack::bundled()
        .unwrap()
        .data()
        .enums
        .iter()
        .find(|e| e.name == name)
        .unwrap()
        .values
        .clone()
}

/// `TraitKind` (unit kinds) and `UnitTraitType` game names are the `type`
/// and `trait_type` values the 1.20 game's unit leader traits use.
#[test]
#[ignore = "needs an installed game"]
fn real_install_trait_names() {
    let Some(install) = common::real_install() else {
        return;
    };
    let mut text = String::new();
    for e in std::fs::read_dir(install.join("common/unit_leader")).unwrap() {
        let p = e.unwrap().path();
        if p.extension().is_some_and(|x| x == "txt") {
            text.push_str(&String::from_utf8_lossy(&std::fs::read(&p).unwrap()));
            text.push('\n');
        }
    }
    let text: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    for (m, game) in enum_values("TraitKind") {
        if m == "countryLeader" {
            continue;
        }
        let want = format!("type = {game} ");
        assert!(text.contains(&want), "{want}");
    }
    for (_, game) in enum_values("UnitTraitType") {
        let want = format!("trait_type = {game} ");
        assert!(text.contains(&want), "{want}");
    }
}
