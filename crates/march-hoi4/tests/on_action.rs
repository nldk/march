//! `on <on_action> { … }`: typed on_actions (packs/hoi4/lib/on_action.march,
//! packs/hoi4/data/overlay/on_actions.toml) → common/on_actions/
//! <mod>_on_actions.txt, merged with the startup effects other
//! constructs already write there. Shapes follow the 1.20 game's
//! common/on_actions/*.txt.

mod common;

use common::{Compiled, compile};

const FILE: &str = "common/on_actions/m_on_actions.txt";

/// `attacker`/`defender` are ROOT/FROM of `on_declare_war`, both Country:
/// a Country property type-checks, a State link does not.
#[test]
fn aliases_type_the_body() {
    let ok = compile(
        "on warDeclared {\n    if (defender.stability < 50%) { attacker.addStability(-5%) }\n}\n",
    );
    ok.assert_clean();
    let wrong = compile("on warDeclared {\n    defender.owner.addStability(5%)\n}\n");
    assert!(
        wrong
            .diagnostics
            .iter()
            .any(|d| d.severity == march_diagnostics::Severity::Error),
        "`owner` is a State link, `defender` a Country: {:?}",
        wrong.codes()
    );
}

#[test]
fn on_war_declared_lowers_with_from() {
    let out = compile("on warDeclared {\n    defender.addStability(5%)\n}\n");
    out.assert_clean();
    let text = out.file(FILE);
    assert_eq!(
        text,
        "on_actions = {\n\ton_declare_war = {\n\t\teffect = {\n\t\t\tFROM = {\n\t\t\t\tadd_stability = 0.05\n\t\t\t}\n\t\t}\n\t}\n}\n"
    );
}

/// An unknown on_action is the unknown-object error.
#[test]
fn unknown_on_action_is_an_error() {
    let out = compile("on warDeclaredd {\n    addStability(5%)\n}\n");
    assert!(out.codes().contains(&"E0201"), "{:?}", out.codes());
}

/// Two `on startup` blocks (two files), a character started in BEL and a
/// variable default: one `on_startup = { effect = { … } }`, nothing lost,
/// in declaration order after the variable defaults.
#[test]
fn startup_blocks_merge_with_existing_startup_effects() {
    let out = common::compile_files(&[
        (
            "main",
            "extend Country {\n    var readiness: Percent = 10%\n}\n\ncharacter Leopold for BEL {\n    name = \"Leopold\"\n    recruitAtStart = true\n    countryLeader { ideology = conservatism }\n}\n\non startup {\n    BEL.addStability(5%)\n}\n",
        ),
        ("other", "on startup {\n    HOL.addStability(-5%)\n}\n"),
    ]);
    out.assert_clean();
    let text = out.file(FILE);
    assert_eq!(text.matches("on_startup = {").count(), 1, "{text}");
    assert_eq!(text.matches("effect = {").count(), 1, "{text}");
    let order = [
        "set_variable",
        "recruit_character = m__Leopold",
        "add_stability = 0.05",
        "add_stability = -0.05",
    ];
    let at: Vec<usize> = order
        .iter()
        .map(|w| text.find(w).unwrap_or_else(|| panic!("no {w} in\n{text}")))
        .collect();
    assert!(at.windows(2).all(|w| w[0] < w[1]), "{text}");
}

/// `on startup` runs in no country: a bare country effect has no scope.
#[test]
fn startup_has_no_scope() {
    let out = compile("on startup {\n    addStability(5%)\n}\n");
    assert!(
        out.diagnostics
            .iter()
            .any(|d| d.severity == march_diagnostics::Severity::Error),
        "{:?}",
        out.codes()
    );
}

fn events(src: &str) -> Compiled {
    compile(&format!(
        "event Crisis for Country {{\n    title = \"Crisis\"\n    option \"ok\" {{ }}\n}}\n\n{src}"
    ))
}

#[test]
fn random_events_lower() {
    let out = events("on capitulation {\n    randomEvents { 50 = Crisis\n 25 = Crisis }\n}\n");
    out.assert_clean();
    let text = out.file(FILE);
    assert!(
        text.contains(
            "\ton_capitulation = {\n\t\trandom_events = {\n\t\t\t50 = m.1\n\t\t\t25 = m.1\n\t\t}\n\t}\n"
        ),
        "{text}"
    );
    for bad in ["0", "-5"] {
        let out = events(&format!(
            "on capitulation {{\n    randomEvents {{ {bad} = Crisis }}\n}}\n"
        ));
        assert!(out.codes().contains(&"E1370"), "{bad}: {:?}", out.codes());
    }
}

/// `on_daily_TAG`: `on daily for BEL`; other on_actions take no country (E1371).
#[test]
fn daily_for_a_country() {
    let out = compile("on daily for BEL {\n    addStability(1%)\n}\n");
    out.assert_clean();
    assert!(
        out.file(FILE)
            .contains("on_daily_BEL = {\n\t\teffect = {\n\t\t\tadd_stability = 0.01\n"),
        "{}",
        out.file(FILE)
    );
    let out = compile("on warDeclared for BEL {\n    addStability(1%)\n}\n");
    assert!(out.codes().contains(&"E1371"), "{:?}", out.codes());
}

/// `on_state_control_changed`: FROM.FROM is the state (`state`).
#[test]
fn state_control_changed_names_the_state() {
    let out = compile(
        "on stateControlChanged {\n    if (state.isCoastal) { newController.addStability(1%)\n oldController.addStability(-1%) }\n}\n",
    );
    out.assert_clean();
    let text = out.file(FILE);
    for want in ["FROM.FROM = {", "is_coastal = yes", "FROM = {"] {
        assert!(text.contains(want), "{want} in\n{text}");
    }
}

/// `on_naval_invasion`: THIS is the invaded state, ROOT the invader.
#[test]
fn naval_invasion_root_is_the_invader() {
    let out = compile(
        "on navalInvasion {\n    if (invadedState.isCoastal) { invader.addStability(1%) }\n}\n",
    );
    out.assert_clean();
    assert!(out.file(FILE).contains("ROOT = {"), "{}", out.file(FILE));
}

/// Every on_action of the overlay is one the installed game documents
/// (common/on_actions/_documentation.md) or uses (common/on_actions/*.txt).
#[test]
#[ignore = "needs the installed game"]
fn on_action_names_exist_in_the_game() {
    use march_gamepack::GamePack;
    let install = common::real_install().expect("HOI4 installed");
    let dir = install.join("common/on_actions");
    let mut known = String::new();
    for entry in std::fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        known.push_str(&String::from_utf8_lossy(&std::fs::read(&path).unwrap()));
    }
    let pack = march_hoi4::Hoi4Pack::bundled().unwrap();
    let objects: Vec<_> = pack
        .data()
        .objects
        .iter()
        .filter(|o| o.enum_name == "OnAction")
        .collect();
    assert!(objects.len() > 40, "{}", objects.len());
    let missing: Vec<&str> = objects
        .iter()
        .map(|o| o.game_name.as_str())
        .filter(|g| !known.contains(&format!("`{g}`")) && !known.contains(&format!("{g} = {{")))
        .collect();
    assert!(missing.is_empty(), "not in the game: {missing:?}");
}
