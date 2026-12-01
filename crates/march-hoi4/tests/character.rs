//! `character`: MARCH source → common/characters and the on_startup
//! on-action, compared with the shape of the 1.20 game's
//! common/characters/*.txt and common/on_actions/*.txt.

mod common;

use common::compile;

const SRC: &str = r#"character LeopoldIII for BEL {
    name = "Leopold III"
    portrait = portrait_BEL_leopold
    recruitAtStart = true
    promoteAtStart = true
    countryLeader {
        ideology = conservatism
        traits = [dictator]
    }
    corpsCommander {
        skill = 3
        attack = 2
        defense = 3
        planning = 2
        logistics = 2
        traits = [career_officer, organizer]
    }
}

character Marie for BEL {
    name = "Marie"
    gender = Female
    recruitAtStart = true
    advisor {
        slot = politicalAdvisor
        cost = 100
        traits = [captain_of_industry]
        available (stability > 40%)
    }
    advisor {
        slot = theorist
    }
}

character Admiral {
    name = "The Admiral"
    navyLeader {
        skill = 4
        maneuvering = 3
    }
}

event Start for Country {
    title = "Start"
    option "ok" {
        recruitCharacter(Admiral)
        if (hasCharacter(Admiral)) { promoteCharacter(Admiral) }
        retireCharacter(Marie)
    }
}
"#;

#[test]
fn characters_per_tag_file() {
    let out = compile(SRC);
    out.assert_clean();
    assert_eq!(
        out.file("common/characters/m_BEL.txt"),
        "characters = {\n\
         \tm__LeopoldIII = {\n\
         \t\tname = m__LeopoldIII\n\
         \t\tportraits = {\n\
         \t\t\tcivilian = {\n\
         \t\t\t\tlarge = GFX_portrait_BEL_leopold\n\
         \t\t\t}\n\
         \t\t\tarmy = {\n\
         \t\t\t\tlarge = GFX_portrait_BEL_leopold\n\
         \t\t\t}\n\
         \t\t}\n\
         \t\tcountry_leader = {\n\
         \t\t\tideology = conservatism\n\
         \t\t\ttraits = {\n\
         \t\t\t\tdictator\n\
         \t\t\t}\n\
         \t\t}\n\
         \t\tcorps_commander = {\n\
         \t\t\ttraits = {\n\
         \t\t\t\tcareer_officer\n\
         \t\t\t\torganizer\n\
         \t\t\t}\n\
         \t\t\tskill = 3\n\
         \t\t\tattack_skill = 2\n\
         \t\t\tdefense_skill = 3\n\
         \t\t\tplanning_skill = 2\n\
         \t\t\tlogistics_skill = 2\n\
         \t\t}\n\
         \t}\n\
         \tm__Marie = {\n\
         \t\tname = m__Marie\n\
         \t\tportraits = {\n\
         \t\t\tcivilian = {\n\
         \t\t\t\tlarge = GFX_portrait_unknown\n\
         \t\t\t}\n\
         \t\t}\n\
         \t\tgender = female\n\
         \t\tadvisor = {\n\
         \t\t\tslot = political_advisor\n\
         \t\t\tidea_token = m__Marie_political_advisor\n\
         \t\t\tcost = 100\n\
         \t\t\tallowed = {\n\
         \t\t\t\toriginal_tag = BEL\n\
         \t\t\t}\n\
         \t\t\tavailable = {\n\
         \t\t\t\thas_stability > 0.4\n\
         \t\t\t}\n\
         \t\t\ttraits = {\n\
         \t\t\t\tcaptain_of_industry\n\
         \t\t\t}\n\
         \t\t}\n\
         \t\tadvisor = {\n\
         \t\t\tslot = theorist\n\
         \t\t\tidea_token = m__Marie_theorist\n\
         \t\t\tcost = 150\n\
         \t\t\tallowed = {\n\
         \t\t\t\toriginal_tag = BEL\n\
         \t\t\t}\n\
         \t\t}\n\
         \t}\n\
         }\n"
    );
    assert_eq!(
        out.file("common/characters/m_characters.txt"),
        "characters = {\n\
         \tm__Admiral = {\n\
         \t\tname = m__Admiral\n\
         \t\tportraits = {\n\
         \t\t\tnavy = {\n\
         \t\t\t\tlarge = GFX_portrait_unknown\n\
         \t\t\t}\n\
         \t\t}\n\
         \t\tnavy_leader = {\n\
         \t\t\tskill = 4\n\
         \t\t\tattack_skill = 1\n\
         \t\t\tdefense_skill = 1\n\
         \t\t\tmaneuvering_skill = 3\n\
         \t\t\tcoordination_skill = 1\n\
         \t\t}\n\
         \t}\n\
         }\n"
    );
    let events = out.file("events/m_events.txt");
    for want in [
        "recruit_character = m__Admiral",
        "has_character = m__Admiral",
        "promote_character = m__Admiral",
        "retire_character = m__Marie",
    ] {
        assert!(events.contains(want), "missing {want:?} in\n{events}");
    }
}

#[test]
fn starting_characters_are_recruited_on_startup() {
    let out = compile(SRC);
    out.assert_clean();
    assert_eq!(
        out.file("common/on_actions/m_on_actions.txt"),
        "on_actions = {\n\
         \ton_startup = {\n\
         \t\teffect = {\n\
         \t\t\tBEL = {\n\
         \t\t\t\trecruit_character = m__LeopoldIII\n\
         \t\t\t\tpromote_character = m__LeopoldIII\n\
         \t\t\t}\n\
         \t\t\tBEL = {\n\
         \t\t\t\trecruit_character = m__Marie\n\
         \t\t\t}\n\
         \t\t}\n\
         \t}\n\
         }\n"
    );
}

#[test]
fn character_localisation() {
    let out = compile(SRC);
    let loc = out.file("localisation/english/m_l_english.yml");
    assert!(loc.contains(" m__LeopoldIII:0 \"Leopold III\"\n"), "{loc}");
    assert!(loc.contains(" m__Admiral:0 \"The Admiral\"\n"), "{loc}");
    assert!(!loc.contains(".name"), "{loc}");
}

#[test]
fn starting_a_character_needs_a_country_and_a_leader_role() {
    let no_tag = compile("character C {\n name = \"C\"\n recruitAtStart = true\n}\n");
    assert!(no_tag.codes().contains(&"E1318"), "{:?}", no_tag.codes());
    let no_leader = compile(
        "character C for BEL {\n name = \"C\"\n recruitAtStart = true\n promoteAtStart = true\n}\n",
    );
    assert!(
        no_leader.codes().contains(&"E1318"),
        "{:?}",
        no_leader.codes()
    );
}

#[test]
fn base_game_characters_are_externs() {
    let out = compile(
        "extern character GER_erwin_rommel\n\
         event E for Country {\n title = \"E\"\n option \"ok\" { recruitCharacter(GER_erwin_rommel) }\n}\n",
    );
    out.assert_clean();
    assert!(
        out.file("events/m_events.txt")
            .contains("recruit_character = GER_erwin_rommel")
    );
}

#[test]
fn one_commander_role_of_each_kind() {
    let out = compile(
        "character C {\n name = \"C\"\n corpsCommander { skill = 1 }\n corpsCommander { skill = 2 }\n}\n",
    );
    assert!(out.codes().contains(&"E0607"), "{:?}", out.codes());
}
