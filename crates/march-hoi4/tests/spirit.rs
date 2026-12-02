//! `spirit` (national spirits): MARCH source → common/ideas, compared with
//! the shape of the 1.20 game's common/ideas/*.txt.

mod common;

use common::{compile, compile_with};

const SRC: &str = r#"spirit WarEconomy for BEL {
    name = "War Economy"
    desc = "The nation prepares."
    picture = generic_production_bonus
    modifiers {
        stability = -5%
        productionSpeedIndustrialComplex = 10%
        politicalPowerGain = 0.1
    }
    available (!atWar)
    cancelIf (stability < 20%)
    onAdd { politicalPower += 10 }
}

spirit Calm {
    name = "Calm"
    modifiers { warSupport = -10% }
}

event Start for Country {
    title = "Start"
    option "ok" {
        addIdeas(WarEconomy)
        addTimedIdea(Calm, 180 days)
        swapIdeas(remove: WarEconomy, add: Calm)
        if (hasIdea(Calm)) { removeIdeas(Calm) }
    }
}
"#;

#[test]
fn spirits_are_written_to_one_ideas_file() {
    let out = compile(SRC);
    out.assert_clean();
    assert_eq!(
        out.file("common/ideas/m_ideas.txt"),
        "ideas = {\n\
         \tcountry = {\n\
         \t\tm__WarEconomy = {\n\
         \t\t\tpicture = generic_production_bonus\n\
         \t\t\tallowed = {\n\
         \t\t\t\toriginal_tag = BEL\n\
         \t\t\t}\n\
         \t\t\tavailable = {\n\
         \t\t\t\tNOT = {\n\
         \t\t\t\t\thas_war = yes\n\
         \t\t\t\t}\n\
         \t\t\t}\n\
         \t\t\tcancel = {\n\
         \t\t\t\thas_stability < 0.2\n\
         \t\t\t}\n\
         \t\t\tmodifier = {\n\
         \t\t\t\tstability_factor = -0.05\n\
         \t\t\t\tproduction_speed_industrial_complex_factor = 0.1\n\
         \t\t\t\tpolitical_power_gain = 0.1\n\
         \t\t\t}\n\
         \t\t\ton_add = {\n\
         \t\t\t\tadd_political_power = 10\n\
         \t\t\t}\n\
         \t\t}\n\
         \t\tm__Calm = {\n\
         \t\t\tpicture = generic_production_bonus\n\
         \t\t\tmodifier = {\n\
         \t\t\t\twar_support_factor = -0.1\n\
         \t\t\t}\n\
         \t\t}\n\
         \t}\n\
         }\n"
    );
    let events = out.file("events/m_events.txt");
    for want in [
        "add_ideas = m__WarEconomy",
        "add_timed_idea = {\n\t\t\tidea = m__Calm\n\t\t\tdays = 180\n\t\t}",
        "swap_ideas = {\n\t\t\tremove_idea = m__WarEconomy\n\t\t\tadd_idea = m__Calm\n\t\t}",
        "has_idea = m__Calm",
        "remove_ideas = m__Calm",
    ] {
        assert!(events.contains(want), "missing {want:?} in\n{events}");
    }
}

#[test]
fn spirit_localisation_uses_the_idea_keys() {
    let out = compile(SRC);
    let loc = out.file("localisation/english/m_l_english.yml");
    assert!(loc.contains(" m__WarEconomy:0 \"War Economy\"\n"), "{loc}");
    assert!(
        loc.contains(" m__WarEconomy_desc:0 \"The nation prepares.\"\n"),
        "{loc}"
    );
    assert!(loc.contains(" m__Calm:0 \"Calm\"\n"), "{loc}");
    assert!(!loc.contains("m__Calm_desc"), "{loc}");
    assert!(!loc.contains(".name"), "{loc}");
}

#[test]
fn hidden_spirits_and_sprite_names() {
    let out = compile_with(
        "spirit Secret {\n name = \"S\"\n hidden = true\n picture = GFX_idea_custom\n}\n\
         spirit Own {\n name = \"O\"\n picture = war\n allowedCivilWar (stability > 50%)\n}\n",
        Default::default(),
        vec!["m__war".into()],
    );
    out.assert_clean();
    let ideas = out.file("common/ideas/m_ideas.txt");
    assert!(
        ideas.starts_with(
            "ideas = {\n\thidden_ideas = {\n\t\tm__Secret = {\n\t\t\tpicture = GFX_idea_custom\n"
        ),
        "{ideas}"
    );
    assert!(
        ideas.contains("\tcountry = {\n\t\tm__Own = {\n\t\t\tpicture = m__war\n\t\t\tallowed_civil_war = {\n\t\t\t\thas_stability > 0.5\n"),
        "{ideas}"
    );
}

// ---------------------------------------------------------------------------
// Research and equipment bonuses, targeted modifiers: the shapes of 1.20
// common/ideas (army_spirits.txt `equipment_bonus = { armored_car_equipment
// = { instant = yes build_cost_ic = -0.15 } }`, `research_bonus = { armor =
// 0.15 }`, argentina.txt `targeted_modifier = { tag = SOV
// attack_bonus_against = 0.1 }`).
// ---------------------------------------------------------------------------

fn objects(kinds: &[(&str, &[&str])]) -> march_gamepack::GameData {
    let mut game = march_gamepack::GameData::default();
    for (kind, ids) in kinds {
        game.objects.insert(
            (*kind).into(),
            ids.iter()
                .map(|id| march_gamepack::GameObject {
                    id: (*id).into(),
                    name: (*id).into(),
                    props: Default::default(),
                })
                .collect(),
        );
    }
    game
}

const BONUSES: &str = r#"spirit Arsenal for BEL {
    name = "Arsenal"
    modifiers { stability = 5% }
    researchBonus { category = industry; bonus = 20% }
    researchBonus { category = electronics; bonus = 10% }
    equipmentBonus {
        equipment = infantry_equipment
        instant = true
        buildCostIc = -10%
        reliability = 5%
    }
    equipmentBonus { equipment = light_tank_chassis; softAttack = 15% }
    targetedModifier for GER {
        modifiers { attackBonusAgainst = 10%; defenseBonusAgainst = 10% }
    }
}
"#;

#[test]
fn spirit_research_and_equipment_bonuses() {
    let out = compile_with(
        BONUSES,
        objects(&[
            ("ResearchCategory", &["industry", "electronics"]),
            (
                "EquipmentType",
                &["infantry_equipment", "light_tank_chassis"],
            ),
        ]),
        Vec::new(),
    );
    out.assert_clean();
    assert_eq!(
        out.file("common/ideas/m_ideas.txt"),
        "ideas = {\n\
         \tcountry = {\n\
         \t\tm__Arsenal = {\n\
         \t\t\tpicture = generic_production_bonus\n\
         \t\t\tallowed = {\n\
         \t\t\t\toriginal_tag = BEL\n\
         \t\t\t}\n\
         \t\t\tmodifier = {\n\
         \t\t\t\tstability_factor = 0.05\n\
         \t\t\t}\n\
         \t\t\tresearch_bonus = {\n\
         \t\t\t\tindustry = 0.2\n\
         \t\t\t\telectronics = 0.1\n\
         \t\t\t}\n\
         \t\t\tequipment_bonus = {\n\
         \t\t\t\tinfantry_equipment = {\n\
         \t\t\t\t\tinstant = yes\n\
         \t\t\t\t\tbuild_cost_ic = -0.1\n\
         \t\t\t\t\treliability = 0.05\n\
         \t\t\t\t}\n\
         \t\t\t\tlight_tank_chassis = {\n\
         \t\t\t\t\tsoft_attack = 0.15\n\
         \t\t\t\t}\n\
         \t\t\t}\n\
         \t\t\ttargeted_modifier = {\n\
         \t\t\t\ttag = GER\n\
         \t\t\t\tattack_bonus_against = 0.1\n\
         \t\t\t\tdefense_bonus_against = 0.1\n\
         \t\t\t}\n\
         \t\t}\n\
         \t}\n\
         }\n"
    );
}

/// Research categories and equipment are the installed game's (E0201
/// otherwise); without the game any name is accepted with W0301.
#[test]
fn bonus_names_come_from_the_game() {
    let game = || {
        objects(&[
            ("ResearchCategory", &["industry"]),
            ("EquipmentType", &["infantry_equipment"]),
        ])
    };
    for body in [
        "researchBonus { category = industri; bonus = 5% }",
        "equipmentBonus { equipment = infantry_equipmnt; reliability = 5% }",
    ] {
        let out = compile_with(
            &format!("spirit S {{\n name = \"S\"\n {body}\n}}\n"),
            game(),
            Vec::new(),
        );
        assert!(out.codes().contains(&"E0201"), "{body}: {:?}", out.codes());
    }
    let out = compile(
        "spirit S {\n name = \"S\"\n researchBonus { category = industry; bonus = 5% }\n}\n",
    );
    out.assert_clean();
    assert!(out.codes().contains(&"W0301"), "{:?}", out.codes());
}

/// Bonuses are percentages: `bonus = 20` is a unit error, like modifiers.
#[test]
fn bonuses_are_percentages() {
    let out = compile(
        "spirit S {\n name = \"S\"\n equipmentBonus { equipment = x; buildCostIc = -10 }\n}\n",
    );
    assert!(out.codes().contains(&"E0303"), "{:?}", out.codes());
}

/// A targeted modifier names a country (`for`), and needs one.
#[test]
fn targeted_modifier_names_its_country() {
    let out = compile(
        "spirit S {\n name = \"S\"\n targetedModifier { modifiers { attackBonusAgainst = 10% } }\n}\n",
    );
    assert!(out.codes().contains(&"E1320"), "{:?}", out.codes());
}

/// Every `.txt` file under `dir`, whitespace collapsed.
fn vanilla_text(dir: &std::path::Path, out: &mut String) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() {
            vanilla_text(&p, out);
        } else if p.extension().is_some_and(|x| x == "txt") {
            let text = String::from_utf8_lossy(&std::fs::read(&p).unwrap()).into_owned();
            out.push_str(&text.split_whitespace().collect::<Vec<_>>().join(" "));
            out.push(' ');
        }
    }
}

/// Each equipment stat of `equipmentBonus` (packs/hoi4/lib/bonus.march) is
/// a key the 1.20 game writes (`build_cost_ic = …` in common/).
#[test]
#[ignore = "needs an installed game"]
fn real_install_equipment_stat_names() {
    let Some(install) = common::real_install() else {
        return;
    };
    let mut vanilla = String::new();
    vanilla_text(&install.join("common"), &mut vanilla);
    let lib = std::fs::read_to_string(march_hoi4::Hoi4Pack::bundled_root().join("lib/bonus.march"))
        .unwrap();
    let start = lib.find("construct equipmentBonus").unwrap();
    let body = &lib[start..start + lib[start..].find("\n}").unwrap()];
    let mut n = 0;
    for line in body.lines() {
        let Some(name) = line
            .trim()
            .strip_prefix("field ")
            .and_then(|l| l.strip_suffix(": Percent = 0%"))
        else {
            continue;
        };
        let game: String = name
            .chars()
            .flat_map(|c| {
                if c.is_ascii_uppercase() {
                    vec!['_', c.to_ascii_lowercase()]
                } else {
                    vec![c]
                }
            })
            .collect();
        assert!(vanilla.contains(&format!(" {game} = ")), "{game}");
        n += 1;
    }
    assert!(n > 25, "{n} stats");
}
