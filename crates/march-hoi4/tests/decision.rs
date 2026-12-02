//! `decisionCategory` / `decision`: MARCH source → common/decisions, compared
//! with the shape of the 1.20 game's common/decisions(/categories)/*.txt.

mod common;

use common::{compile, compile_with};

const SRC: &str = r#"decisionCategory BelgianPolitics for BEL {
    name = "Belgian Politics"
    desc = "Steer the government."
    icon = generic_political_actions
    priority = 10
    visible (stability < 50%)

    decision Reform {
        name = "Reform the Cabinet"
        desc = "A new cabinet."
        icon = generic_political_discourse
        cost = 50
        days = 30 days
        fireOnlyOnce = true
        available (!atWar)
        complete { stability += 5% }
        remove { politicalPower += 25 }
        modifiers { politicalPowerGain = 0.2 }
    }

    decision Crisis {
        name = "Government Crisis"
        missionDays = 60 days
        isGood = false
        activation (stability < 20%)
        available (stability > 40%)
        timeout { stability -= 10% }
        aiWeight = 5
    }
}

decisionCategory Empty {
    name = "Empty"
    visibleWhenEmpty = true
}

event Start for Country {
    title = "Start"
    option "ok" {
        activateDecision(Reform)
        activateMission(Crisis)
        if (hasDecision(Reform) && hasActiveMission(Crisis)) { removeMission(Crisis) }
    }
}
"#;

#[test]
fn categories_file() {
    let out = compile(SRC);
    out.assert_clean();
    assert_eq!(
        out.file("common/decisions/categories/m_decision_categories.txt"),
        "m__BelgianPolitics = {\n\
         \ticon = generic_political_actions\n\
         \tpriority = 10\n\
         \tallowed = {\n\
         \t\toriginal_tag = BEL\n\
         \t}\n\
         \tvisible = {\n\
         \t\thas_stability < 0.5\n\
         \t}\n\
         }\n\
         m__Empty = {\n\
         \ticon = generic\n\
         \tvisible_when_empty = yes\n\
         }\n"
    );
}

#[test]
fn decisions_file() {
    let out = compile(SRC);
    out.assert_clean();
    assert_eq!(
        out.file("common/decisions/m_decisions.txt"),
        "m__BelgianPolitics = {\n\
         \tm__Reform = {\n\
         \t\ticon = generic_political_discourse\n\
         \t\tcost = 50\n\
         \t\tfire_only_once = yes\n\
         \t\tdays_remove = 30\n\
         \t\tavailable = {\n\
         \t\t\tNOT = {\n\
         \t\t\t\thas_war = yes\n\
         \t\t\t}\n\
         \t\t}\n\
         \t\tmodifier = {\n\
         \t\t\tpolitical_power_gain = 0.2\n\
         \t\t}\n\
         \t\tcomplete_effect = {\n\
         \t\t\tadd_stability = 0.05\n\
         \t\t}\n\
         \t\tremove_effect = {\n\
         \t\t\tadd_political_power = 25\n\
         \t\t}\n\
         \t\tai_will_do = {\n\
         \t\t\tfactor = 1\n\
         \t\t}\n\
         \t}\n\
         \tm__Crisis = {\n\
         \t\ticon = generic_decision\n\
         \t\tdays_mission_timeout = 60\n\
         \t\tis_good = no\n\
         \t\tavailable = {\n\
         \t\t\thas_stability > 0.4\n\
         \t\t}\n\
         \t\tactivation = {\n\
         \t\t\thas_stability < 0.2\n\
         \t\t}\n\
         \t\ttimeout_effect = {\n\
         \t\t\tadd_stability = -0.1\n\
         \t\t}\n\
         \t\tai_will_do = {\n\
         \t\t\tfactor = 5\n\
         \t\t}\n\
         \t}\n\
         }\n"
    );
    let events = out.file("events/m_events.txt");
    for want in [
        "activate_decision = m__Reform",
        "activate_mission = m__Crisis",
        "has_decision = m__Reform",
        "has_active_mission = m__Crisis",
        "remove_mission = m__Crisis",
    ] {
        assert!(events.contains(want), "missing {want:?} in\n{events}");
    }
}

#[test]
fn decision_localisation() {
    let out = compile(SRC);
    let loc = out.file("localisation/english/m_l_english.yml");
    for want in [
        " m__BelgianPolitics:0 \"Belgian Politics\"\n",
        " m__BelgianPolitics_desc:0 \"Steer the government.\"\n",
        " m__Reform:0 \"Reform the Cabinet\"\n",
        " m__Reform_desc:0 \"A new cabinet.\"\n",
        " m__Crisis:0 \"Government Crisis\"\n",
    ] {
        assert!(loc.contains(want), "missing {want:?} in\n{loc}");
    }
    assert!(!loc.contains(".name"), "{loc}");
}

#[test]
fn mission_fields_need_a_mission() {
    for body in ["activation (atWar)", "timeout { stability += 1% }"] {
        let out = compile(&format!(
            "decisionCategory C {{\n name = \"C\"\n decision D {{\n  name = \"D\"\n  {body}\n }}\n}}\n"
        ));
        assert!(out.codes().contains(&"E1317"), "{body}: {:?}", out.codes());
    }
}

#[test]
fn category_picture_names_its_sprite() {
    let out = compile(
        "decisionCategory A {\n name = \"A\"\n picture = gateway_to_europe\n}\n\
         decisionCategory B {\n name = \"B\"\n picture = GFX_my_picture\n}\n",
    );
    out.assert_clean();
    assert_eq!(
        out.file("common/decisions/categories/m_decision_categories.txt"),
        "m__A = {\n\
         \ticon = generic\n\
         \tpicture = GFX_decision_cat_picture_gateway_to_europe\n\
         }\n\
         m__B = {\n\
         \ticon = generic\n\
         \tpicture = GFX_my_picture\n\
         }\n"
    );
}

#[test]
fn project_icons_name_their_sprites() {
    let out = compile_with(
        "decisionCategory C {\n name = \"C\"\n icon = cat\n decision D {\n  name = \"D\"\n  icon = reform\n }\n}\n",
        Default::default(),
        vec!["m__cat".into(), "m__reform".into()],
    );
    out.assert_clean();
    assert!(
        out.file("common/decisions/categories/m_decision_categories.txt")
            .contains("icon = m__cat\n")
    );
    assert!(
        out.file("common/decisions/m_decisions.txt")
            .contains("icon = m__reform\n")
    );
}
