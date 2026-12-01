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
