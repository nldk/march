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

// ---------------------------------------------------------------------------
// Targeted decisions (1.20 common/decisions/_documentation.md: `FROM` is the
// target country/state in `visible`, `available`, `target_trigger` and the
// effects; shapes of vanilla BEL.txt, IRQ.txt, foreign_influence.txt).
// ---------------------------------------------------------------------------

/// A state target picked on the map: `state_target = yes`, `targets = { … }`
/// of state IDs, and `from` typed as a State in every block.
#[test]
fn targeted_state_decision_script() {
    let out = compile(
        r#"decisionCategory Works for BEL {
    name = "Works"
    decision Fortify {
        name = "Fortify"
        target = State
        targetStates = [State(6), State(7)]
        mapMode = mapAndDecisions
        targetRootIf (stability > 10%)
        targetIf (from.controller == root)
        available (from.isCoastal)
        cost = 25
        complete { from.infrastructure += 1 }
    }
}
"#,
    );
    out.assert_clean();
    assert_eq!(
        out.file("common/decisions/m_decisions.txt"),
        "m__Works = {\n\
         \tm__Fortify = {\n\
         \t\ticon = generic_decision\n\
         \t\tstate_target = yes\n\
         \t\ttargets = {\n\
         \t\t\t6\n\
         \t\t\t7\n\
         \t\t}\n\
         \t\ton_map_mode = map_and_decisions_view\n\
         \t\ttarget_root_trigger = {\n\
         \t\t\thas_stability > 0.1\n\
         \t\t}\n\
         \t\ttarget_trigger = {\n\
         \t\t\tFROM = {\n\
         \t\t\t\tis_controlled_by = ROOT\n\
         \t\t\t}\n\
         \t\t}\n\
         \t\tcost = 25\n\
         \t\tavailable = {\n\
         \t\t\tFROM = {\n\
         \t\t\t\tis_coastal = yes\n\
         \t\t\t}\n\
         \t\t}\n\
         \t\tcomplete_effect = {\n\
         \t\t\tFROM = {\n\
         \t\t\t\tadd_building_construction = {\n\
         \t\t\t\t\tlevel = 1\n\
         \t\t\t\t\tinstant_build = yes\n\
         \t\t\t\t\ttype = infrastructure\n\
         \t\t\t\t}\n\
         \t\t\t}\n\
         \t\t}\n\
         \t\tai_will_do = {\n\
         \t\t\tfactor = 1\n\
         \t\t}\n\
         \t}\n\
         }\n"
    );
}

/// Country targets: no `state_target`; a list, an array of ROOT and the
/// dynamic/non-existing switches.
#[test]
fn targeted_country_decision_script() {
    let out = compile(
        r#"decisionCategory Diplomacy for BEL {
    name = "Diplomacy"
    decision Befriend {
        name = "Befriend"
        target = Country
        targetCountries = [ENG, FRA]
        targetsDynamic = true
        targetIf (from.stability > 50%)
        complete { from.stability += 5% }
    }
    decision Liberate {
        name = "Liberate"
        target = Country
        targetArray = occupiedCountries
        targetNonExisting = true
        complete { from.politicalPower += 10 }
    }
}
"#,
    );
    out.assert_clean();
    let text = out.file("common/decisions/m_decisions.txt");
    for want in [
        "\tm__Befriend = {\n\
         \t\ticon = generic_decision\n\
         \t\ttargets = {\n\
         \t\t\tENG\n\
         \t\t\tFRA\n\
         \t\t}\n\
         \t\ttargets_dynamic = yes\n\
         \t\ttarget_trigger = {\n\
         \t\t\tFROM = {\n\
         \t\t\t\thas_stability > 0.5\n\
         \t\t\t}\n\
         \t\t}\n",
        "\t\tcomplete_effect = {\n\
         \t\t\tFROM = {\n\
         \t\t\t\tadd_stability = 0.05\n\
         \t\t\t}\n\
         \t\t}\n",
        "\tm__Liberate = {\n\
         \t\ticon = generic_decision\n\
         \t\ttarget_array = occupied_countries\n\
         \t\ttarget_non_existing = yes\n",
    ] {
        assert!(text.contains(want), "missing {want:?} in\n{text}");
    }
    assert!(!text.contains("state_target"), "{text}");
}

/// `from` is the target in clauses and blocks, whatever the entry order;
/// without a target it has no type (a State property is then unknown).
#[test]
fn from_is_typed_by_the_target() {
    let typed = compile(
        "decisionCategory C {\n name = \"C\"\n decision D {\n  name = \"D\"\n  available (from.isCoastal)\n  target = State\n }\n}\n",
    );
    typed.assert_clean();
    let wrong = compile(
        "decisionCategory C {\n name = \"C\"\n decision D {\n  name = \"D\"\n  target = Country\n  available (from.isCoastal)\n }\n}\n",
    );
    assert!(
        !wrong.codes().is_empty(),
        "a State property on a Country target"
    );
}

/// E1319: target fields that do not match the decision's `target`.
#[test]
fn target_fields_need_a_matching_target() {
    for body in [
        "targetStates = [State(6)]",
        "target = Country\n targetStates = [State(6)]",
        "target = State\n targetCountries = [ENG]",
        "target = Country\n targetArray = coreStates",
        "target = State\n targetArray = allies",
        "target = Country\n stateTarget = OwnedStates",
        "targetIf (atWar)",
    ] {
        let out = compile(&format!(
            "decisionCategory C {{\n name = \"C\"\n decision D {{\n  name = \"D\"\n {body}\n }}\n}}\n"
        ));
        assert!(out.codes().contains(&"E1319"), "{body}: {:?}", out.codes());
    }
}

/// `stateTarget` narrows the states checked (`any_owned_state`, a continent).
#[test]
fn state_target_modes() {
    for (mode, game) in [
        ("OwnedStates", "any_owned_state"),
        ("ControlledStates", "any_controlled_state"),
        ("Europe", "europe"),
    ] {
        let out = compile(&format!(
            "decisionCategory C {{\n name = \"C\"\n decision D {{\n  name = \"D\"\n  target = State\n  stateTarget = {mode}\n }}\n}}\n"
        ));
        out.assert_clean();
        let text = out.file("common/decisions/m_decisions.txt");
        assert!(text.contains(&format!("state_target = {game}\n")), "{text}");
    }
}

// ---------------------------------------------------------------------------
// Decisions in the game's categories. Vanilla lists the decisions of one
// category in many files (`political_actions = { … }` is in 44 files of
// 1.20 common/decisions); the category itself is defined once, in
// common/decisions/categories. A mod adds decisions the same way.
// ---------------------------------------------------------------------------

fn game_categories(ids: &[&str]) -> march_gamepack::GameData {
    let mut game = march_gamepack::GameData::default();
    game.objects.insert(
        "GameDecisionCategory".into(),
        ids.iter()
            .map(|id| march_gamepack::GameObject {
                id: (*id).into(),
                name: (*id).into(),
                props: Default::default(),
            })
            .collect(),
    );
    game
}

const EXTEND: &str = r#"extendCategory political_actions for BEL {
    decision Reform {
        name = "Reform"
        cost = 50
        allowed (stability > 10%)
        complete { stability += 5% }
    }
    decision Rally {
        name = "Rally"
        complete { warSupport += 5% }
    }
}

extendCategory economy_decisions {
    decision Loans {
        name = "Loans"
        complete { politicalPower += 10 }
    }
}
"#;

/// Only the decisions file: the category is the game's, never redefined.
#[test]
fn extends_a_game_category_without_redefining_it() {
    let out = compile_with(
        EXTEND,
        game_categories(&["political_actions", "economy_decisions"]),
        Vec::new(),
    );
    out.assert_clean();
    assert!(
        !out.files
            .keys()
            .any(|p| p.starts_with("common/decisions/categories/")),
        "{:?}",
        out.files.keys()
    );
    assert_eq!(
        out.file("common/decisions/m_decisions.txt"),
        "political_actions = {\n\
         \tm__Reform = {\n\
         \t\ticon = generic_decision\n\
         \t\tcost = 50\n\
         \t\tallowed = {\n\
         \t\t\toriginal_tag = BEL\n\
         \t\t\thas_stability > 0.1\n\
         \t\t}\n\
         \t\tcomplete_effect = {\n\
         \t\t\tadd_stability = 0.05\n\
         \t\t}\n\
         \t\tai_will_do = {\n\
         \t\t\tfactor = 1\n\
         \t\t}\n\
         \t}\n\
         \tm__Rally = {\n\
         \t\ticon = generic_decision\n\
         \t\tcost = 0\n\
         \t\tallowed = {\n\
         \t\t\toriginal_tag = BEL\n\
         \t\t}\n\
         \t\tcomplete_effect = {\n\
         \t\t\tadd_war_support = 0.05\n\
         \t\t}\n\
         \t\tai_will_do = {\n\
         \t\t\tfactor = 1\n\
         \t\t}\n\
         \t}\n\
         }\n\
         economy_decisions = {\n\
         \tm__Loans = {\n\
         \t\ticon = generic_decision\n\
         \t\tcost = 0\n\
         \t\tcomplete_effect = {\n\
         \t\t\tadd_political_power = 10\n\
         \t\t}\n\
         \t\tai_will_do = {\n\
         \t\t\tfactor = 1\n\
         \t\t}\n\
         \t}\n\
         }\n"
    );
    let loc = out.file("localisation/english/m_l_english.yml");
    assert!(loc.contains(" m__Reform:0 \"Reform\"\n"), "{loc}");
    assert!(!loc.contains("political_actions"), "{loc}");
}

/// The category must be one of the installed game's.
#[test]
fn unknown_game_category_is_an_error() {
    let out = compile_with(
        "extendCategory politcal_actions {\n decision D {\n  name = \"D\"\n }\n}\n",
        game_categories(&["political_actions"]),
        Vec::new(),
    );
    assert!(out.codes().contains(&"E0201"), "{:?}", out.codes());
}

/// Without the game any category name is accepted, with W0301.
#[test]
fn degraded_mode_accepts_any_category() {
    let out = compile("extendCategory political_actions {\n decision D {\n  name = \"D\"\n }\n}\n");
    out.assert_clean();
    assert!(out.codes().contains(&"W0301"), "{:?}", out.codes());
    assert!(
        out.file("common/decisions/m_decisions.txt")
            .starts_with("political_actions = {\n\tm__D = {")
    );
}

/// Decisions of a game category are references like any other.
#[test]
fn decisions_in_game_categories_are_references() {
    let out = compile(&format!(
        "{EXTEND}\nevent E for Country {{\n title = \"E\"\n option \"ok\" {{ activateDecision(Reform) }}\n}}\n"
    ));
    out.assert_clean();
    assert!(
        out.file("events/m_events.txt")
            .contains("activate_decision = m__Reform")
    );
}

/// Every `.txt` file of an install folder, joined, whitespace collapsed.
fn vanilla_text(dir: &std::path::Path) -> String {
    let mut text = String::new();
    for e in std::fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        if p.extension().is_some_and(|x| x == "txt") {
            text.push_str(&String::from_utf8_lossy(&std::fs::read(&p).unwrap()));
            text.push('\n');
        }
    }
    text.split_whitespace().collect::<Vec<_>>().join(" ")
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

/// The game names of the targeting enums (`decisions.toml`) as the 1.20
/// game writes them: `state_target` / `on_map_mode` values used in vanilla
/// common/decisions, `target_array` names documented as arrays.
#[test]
#[ignore = "needs an installed game"]
fn real_install_targeting_names() {
    let Some(install) = common::real_install() else {
        return;
    };
    let vanilla = vanilla_text(&install.join("common/decisions"));
    let arrays =
        std::fs::read_to_string(install.join("documentation/dynamic_variables_documentation.md"))
            .unwrap();
    for (_, game) in enum_values("StateTarget") {
        let want = format!("state_target = {game} ");
        assert!(vanilla.contains(&want), "{want}");
    }
    for (_, game) in enum_values("DecisionMapMode") {
        let want = format!("on_map_mode = {game} ");
        assert!(vanilla.contains(&want), "{want}");
    }
    for (m, game) in enum_values("TargetArray") {
        if m == "None" {
            continue;
        }
        let section = arrays
            .split("\n### ")
            .find(|s| s.starts_with(&format!("{game}\n")))
            .unwrap_or_else(|| panic!("no game value {game}"));
        assert!(section.contains("array"), "{game} is not an array");
    }
}
