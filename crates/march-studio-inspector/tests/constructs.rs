//! The Inspector on national spirits (modifier rows), decisions and
//! characters (role children), against the real workspace.

mod common;

use common::*;
use march_gamepack::GamePack;
use march_studio_inspector::actions;
use march_studio_inspector::model::catalog::{Catalog, Template};
use march_studio_inspector::model::lexicon::Lexicon;
use march_studio_inspector::model::rows::{Mode, Row, parse_block, print_block};
use march_studio_inspector::model::values::{ValueKind, kind_of_type};

fn example(name: &str) -> String {
    std::fs::read_to_string(examples_dir().join(name)).unwrap()
}

#[test]
fn spirit_modifiers_are_rows() {
    let env = WsEnv::new("s.march", &example("spirit_basic.march"));
    let s = path("src/s.march", &[("spirit", "WarEconomy")]);
    let (_, v) = actions::load(&env, &s).unwrap();
    assert_eq!(v.field("name"), Some("\"War Economy\""));
    assert_eq!(v.clause("cancelIf"), Some("stability < 20%"));
    let mods = v.block("modifiers").unwrap();
    let lex = Lexicon::new(pack().data());
    let items = parse_block(mods, Mode::Modifier, &lex);
    let names: Vec<&str> = items
        .iter()
        .filter_map(|i| match &i.row {
            Row::Modifier { name, .. } => Some(name.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(
        names,
        [
            "stability",
            "productionSpeedIndustrialComplex",
            "politicalPowerGain"
        ]
    );
    assert_eq!(print_block(&items), mods);
    // The add menu lists modifiers by group, labelled.
    let cat = Catalog::build(pack().data(), Some("Country"), Mode::Modifier);
    let stab = cat
        .groups
        .iter()
        .flat_map(|(_, e)| e)
        .find(|e| e.detail == "stability")
        .expect("stability modifier");
    assert_eq!(stab.label, "Stability");
    assert!(matches!(&stab.template, Template::Text(t) if t.starts_with("stability = ")));
}

#[test]
fn spirit_modifier_edit_applies() {
    let mut env = WsEnv::new("s.march", &example("spirit_basic.march"));
    let s = path("src/s.march", &[("spirit", "WarEconomy")]);
    let new = "stability = -10%\nproductionSpeedIndustrialComplex = 10%\npoliticalPowerGain = 0.1\nwarSupport = 5%";
    assert!(
        actions::set_statements(&mut env, &s, "modifiers", new),
        "{:?}",
        env.errors
    );
    let (_, v) = actions::load(&env, &s).unwrap();
    assert_eq!(v.block("modifiers"), Some(new));
    assert!(
        env.text("src/s.march")
            .contains("    onAdd { politicalPower += 10 }\n")
    );
}

#[test]
fn decision_inside_category() {
    let mut env = WsEnv::new("d.march", &example("decisions_basic.march"));
    let cat = path("src/d.march", &[("decisionCategory", "BelgianPolitics")]);
    let (_, v) = actions::load(&env, &cat).unwrap();
    let kids: Vec<&str> = v.children.iter().map(|c| c.segment.as_str()).collect();
    assert_eq!(kids, ["ReformCabinet", "GovernmentCrisis"]);
    let d = path(
        "src/d.march",
        &[
            ("decisionCategory", "BelgianPolitics"),
            ("decision", "ReformCabinet"),
        ],
    );
    let (_, v) = actions::load(&env, &d).unwrap();
    assert_eq!(v.field("cost"), Some("50"));
    assert_eq!(v.block("complete"), Some("stability += 5%"));
    assert_eq!(v.block("modifiers"), Some("politicalPowerGain = 0.2"));
    assert!(actions::set_field(&mut env, &d, "cost", Some("75".into())));
    assert!(actions::set_statements(
        &mut env,
        &d,
        "complete",
        "stability += 5%\nwarSupport += 2%"
    ));
    assert!(env.errors.is_empty(), "{:?}", env.errors);
    let (_, v) = actions::load(&env, &d).unwrap();
    assert_eq!(v.field("cost"), Some("75"));
    assert_eq!(
        v.block("complete"),
        Some("stability += 5%\nwarSupport += 2%")
    );
}

#[test]
fn character_roles_are_children_with_fields() {
    let mut env = WsEnv::new("c.march", &example("character_basic.march"));
    let c = path("src/c.march", &[("character", "LeopoldIII")]);
    let (_, v) = actions::load(&env, &c).unwrap();
    let kids: Vec<(&str, &str)> = v
        .children
        .iter()
        .map(|c| (c.keyword.as_str(), c.segment.as_str()))
        .collect();
    assert_eq!(kids, [("countryLeader", ""), ("corpsCommander", "")]);
    let general = path(
        "src/c.march",
        &[("character", "LeopoldIII"), ("corpsCommander", "")],
    );
    let (_, v) = actions::load(&env, &general).unwrap();
    assert_eq!(v.field("skill"), Some("3"));
    assert_eq!(v.field("traits"), Some("[career_officer, organizer]"));
    // Trait lists are list values of the trait enum.
    let schemas = schemas();
    let ty = &schemas["corpsCommander"]
        .fields
        .iter()
        .find(|f| f.name == "traits")
        .unwrap()
        .ty;
    assert!(matches!(kind_of_type(ty), ValueKind::List(k) if matches!(*k, ValueKind::Enum(_))));

    // Role fields are edited as text (march-edit does not list roles).
    assert!(actions::set_field(
        &mut env,
        &general,
        "skill",
        Some("4".into())
    ));
    assert!(actions::set_field(
        &mut env,
        &general,
        "traits",
        Some("[career_officer, organizer, brilliant_strategist]".into())
    ));
    assert!(actions::set_field(&mut env, &general, "attack", None));
    let leader = path(
        "src/c.march",
        &[("character", "LeopoldIII"), ("countryLeader", "")],
    );
    assert!(actions::set_field(
        &mut env,
        &leader,
        "traits",
        Some("[dictator]".into())
    ));
    assert!(env.errors.is_empty(), "{:?}", env.errors);
    let text = env.text("src/c.march");
    assert!(
        text.contains(
            "    countryLeader {\n        ideology = conservatism\n        traits = [dictator]\n    }\n"
        ),
        "{text}"
    );
    assert!(
        text.contains("        skill = 4\n        defense = 3\n"),
        "{text}"
    );
    let (_, v) = actions::load(&env, &general).unwrap();
    assert_eq!(
        v.field("traits"),
        Some("[career_officer, organizer, brilliant_strategist]")
    );
    // An invalid value is refused, not written.
    assert!(!actions::set_field(
        &mut env,
        &general,
        "skill",
        Some("4 +".into())
    ));
    assert_eq!(env.errors.len(), 1);
}

#[test]
fn advisor_clause_and_block() {
    let mut env = WsEnv::new("c.march", &example("character_basic.march"));
    let adv = path(
        "src/c.march",
        &[("character", "PaulVanZeeland"), ("advisor", "")],
    );
    let (_, v) = actions::load(&env, &adv).unwrap();
    assert_eq!(v.field("slot"), Some("politicalAdvisor"));
    assert_eq!(v.clause("available"), Some("stability > 30%"));
    assert!(v.body.is_empty(), "{:?}", v.body);
    assert!(actions::set_clause(
        &mut env,
        &adv,
        "available",
        "stability > 40%"
    ));
    assert!(actions::set_statements(
        &mut env,
        &adv,
        "onAdd",
        "politicalPower += 10"
    ));
    assert!(env.errors.is_empty(), "{:?}", env.errors);
    let (_, v) = actions::load(&env, &adv).unwrap();
    assert_eq!(v.clause("available"), Some("stability > 40%"));
    assert_eq!(v.block("onAdd"), Some("politicalPower += 10"));
    // The checker still accepts the file.
    let text = env.text("src/c.march");
    march_studio_inspector::model::source::Doc::parse(&text).unwrap();
    assert!(
        text.contains("        onAdd { politicalPower += 10 }\n"),
        "{text}"
    );
}

#[test]
fn add_and_remove_roles() {
    let mut env = WsEnv::new("c.march", &example("character_basic.march"));
    let c = path("src/c.march", &[("character", "PaulVanZeeland")]);
    let second = actions::add_child(&mut env, &c, "advisor").unwrap();
    assert_eq!(second.segments[1], ("advisor".into(), "#2".into()));
    let general = actions::add_child(&mut env, &c, "fieldMarshal").unwrap();
    assert_eq!(general.segments[1], ("fieldMarshal".into(), "".into()));
    assert!(env.errors.is_empty(), "{:?}", env.errors);
    let (_, v) = actions::load(&env, &c).unwrap();
    let kids: Vec<&str> = v.children.iter().map(|c| c.display.as_str()).collect();
    assert_eq!(kids, ["Advisor", "Advisor 2", "Field marshal"]);
    assert!(actions::set_field(
        &mut env,
        &general,
        "skill",
        Some("2".into())
    ));
    assert!(actions::remove(&mut env, &second));
    assert!(env.errors.is_empty(), "{:?}", env.errors);
    let (_, v) = actions::load(&env, &c).unwrap();
    let kids: Vec<&str> = v.children.iter().map(|c| c.display.as_str()).collect();
    assert_eq!(kids, ["Advisor", "Field marshal"]);
    let (_, v) = actions::load(&env, &general).unwrap();
    assert_eq!(v.field("skill"), Some("2"));
    march_studio_inspector::model::source::Doc::parse(&env.text("src/c.march")).unwrap();
}

/// `opinionModifier` (language gaps 2, track E): its fields show and edit
/// through the generic field editing, typed from the schema.
#[test]
fn opinion_modifier_fields_show_and_edit() {
    let mut env = WsEnv::new("o.march", &example("opinion_modifiers.march"));
    let m = path("src/o.march", &[("opinionModifier", "DutchRivalry")]);
    let (_, v) = actions::load(&env, &m).unwrap();
    assert_eq!(v.field("name"), Some("\"Old Rivalry\""));
    assert_eq!(v.field("value"), Some("-20"));
    assert_eq!(v.field("months"), Some("12"));
    assert_eq!(v.field("min"), Some("-50"));
    let schemas = schemas();
    let kind = |name: &str| {
        let ty = &schemas["opinionModifier"]
            .fields
            .iter()
            .find(|f| f.name == name)
            .unwrap_or_else(|| panic!("no field {name}"))
            .ty;
        kind_of_type(ty)
    };
    assert!(matches!(kind("value"), ValueKind::Int(_)));
    assert!(matches!(kind("decay"), ValueKind::Fixed(_)));
    assert!(matches!(kind("trade"), ValueKind::Bool));
    assert!(matches!(kind("name"), ValueKind::Text));

    assert!(actions::set_field(
        &mut env,
        &m,
        "value",
        Some("-30".into())
    ));
    assert!(actions::set_field(&mut env, &m, "months", None));
    assert!(actions::set_field(&mut env, &m, "years", Some("1".into())));
    assert!(actions::set_field(
        &mut env,
        &m,
        "trade",
        Some("true".into())
    ));
    assert!(env.errors.is_empty(), "{:?}", env.errors);
    let (_, v) = actions::load(&env, &m).unwrap();
    assert_eq!(v.field("value"), Some("-30"));
    assert_eq!(v.field("months"), None);
    assert_eq!(v.field("years"), Some("1"));
    assert_eq!(v.field("trade"), Some("true"));
    march_studio_inspector::model::source::Doc::parse(&env.text("src/o.march")).unwrap();
}

/// `on <on_action>` (typed on_actions): the body's effects and the
/// `randomEvents` block show and edit through the generic editing (editing
/// the body keeps the block); the `for` country shows.
#[test]
fn on_action_body_and_random_events() {
    use march_studio_inspector::BODY;
    let mut env = WsEnv::new("o.march", &example("on_actions_basic.march"));
    let war = path("src/o.march", &[("on", "warDeclared")]);
    let (_, v) = actions::load(&env, &war).unwrap();
    assert!(v.body.starts_with("if (defender == BEL) {"), "{}", v.body);
    assert_eq!(v.block("randomEvents"), Some("100 = WarDeclared"));

    let body =
        "if (defender == BEL) {\n    defender.addStability(10%)\n    attacker.addStability(-5%)\n}";
    assert!(actions::set_statements(&mut env, &war, BODY, body));
    assert!(actions::set_statements(
        &mut env,
        &war,
        "randomEvents",
        "60 = WarDeclared"
    ));
    assert!(env.errors.is_empty(), "{:?}", env.errors);
    let (_, v) = actions::load(&env, &war).unwrap();
    assert_eq!(v.body, body);
    assert_eq!(v.block("randomEvents"), Some("60 = WarDeclared"));

    let text = env.text("src/o.march");
    march_studio_inspector::model::source::Doc::parse(&text).unwrap();
    assert!(
        text.contains("    randomEvents { 60 = WarDeclared }\n"),
        "{text}"
    );

    // `on monthly for BEL` (`on_monthly_BEL`): the country is the `for` path.
    let monthly = path("src/o.march", &[("on", "monthly")]);
    let (_, v) = actions::load(&env, &monthly).unwrap();
    assert_eq!(v.for_path, ["BEL"]);
    assert_eq!(v.body, "politicalPower += 5");
}

/// `ideology` (language gaps 2, track C): its fields, rule and modifier
/// blocks and sub-ideology children show and edit through the generic
/// editing, typed from the schema. (`extend ideology` is the extend form,
/// shown by the Inspector's `extend <keyword>` schemas.)
#[test]
fn ideology_fields_blocks_and_children_show_and_edit() {
    let mut env = WsEnv::new("i.march", &example("ideologies.march"));
    let m = path("src/i.march", &[("ideology", "Monarchism")]);
    let (_, v) = actions::load(&env, &m).unwrap();
    assert_eq!(v.field("name"), Some("\"Monarchist\""));
    assert_eq!(v.field("colour"), Some("rgb(130, 60, 160)"));
    assert_eq!(v.field("ai"), Some("neutral"));
    assert_eq!(v.block("modifiers"), Some("stability = 5%"));
    let kids: Vec<(&str, &str)> = v
        .children
        .iter()
        .map(|c| (c.keyword.as_str(), c.segment.as_str()))
        .collect();
    assert_eq!(
        kids,
        [
            ("subIdeology", "absoluteMonarchy"),
            ("subIdeology", "constitutionalMonarchy"),
            ("party", "BEL"),
        ]
    );
    let schemas = schemas();
    let kind = |construct: &str, name: &str| {
        let ty = &schemas[construct]
            .fields
            .iter()
            .find(|f| f.name == name)
            .unwrap_or_else(|| panic!("no field {name}"))
            .ty;
        kind_of_type(ty)
    };
    assert!(matches!(
        kind("ideology", "canCollaborate"),
        ValueKind::Bool
    ));
    assert!(matches!(kind("ideology", "ai"), ValueKind::Enum(_)));
    assert!(matches!(
        kind("ideology", "warImpactOnWorldTension"),
        ValueKind::Fixed(_)
    ));
    assert!(matches!(
        kind("subIdeology", "canBeRandomlySelected"),
        ValueKind::Bool
    ));

    assert!(actions::set_field(
        &mut env,
        &m,
        "colour",
        Some("rgb(120, 50, 150)".into())
    ));
    assert!(actions::set_field(
        &mut env,
        &m,
        "canHostGovernmentInExile",
        Some("true".into())
    ));
    assert!(actions::set_statements(
        &mut env,
        &m,
        "rules",
        "canCreateFactions = true\ncanPuppet = false"
    ));
    let sub = path(
        "src/i.march",
        &[
            ("ideology", "Monarchism"),
            ("subIdeology", "absoluteMonarchy"),
        ],
    );
    assert!(actions::set_field(
        &mut env,
        &sub,
        "canBeRandomlySelected",
        Some("false".into())
    ));
    assert!(env.errors.is_empty(), "{:?}", env.errors);
    let (_, v) = actions::load(&env, &m).unwrap();
    assert_eq!(v.field("colour"), Some("rgb(120, 50, 150)"));
    assert_eq!(v.field("canHostGovernmentInExile"), Some("true"));
    assert_eq!(
        v.block("rules"),
        Some("canCreateFactions = true\ncanPuppet = false")
    );
    let (_, s) = actions::load(&env, &sub).unwrap();
    assert_eq!(s.field("canBeRandomlySelected"), Some("false"));
    march_studio_inspector::model::source::Doc::parse(&env.text("src/i.march")).unwrap();

    // `extend ideology democratic`: its block and its new sub-ideology
    // show and edit under the `extend ideology` key.
    let dem = path("src/i.march", &[("extend ideology", "democratic")]);
    let (_, v) = actions::load(&env, &dem).unwrap();
    assert_eq!(v.keyword, "extend ideology");
    assert_eq!(v.block("rules"), Some("canPuppet = true"));
    assert!(actions::set_statements(
        &mut env,
        &dem,
        "rules",
        "canPuppet = false"
    ));
    let cd = path(
        "src/i.march",
        &[
            ("extend ideology", "democratic"),
            ("subIdeology", "christianDemocracy"),
        ],
    );
    assert!(actions::set_field(
        &mut env,
        &cd,
        "name",
        Some("\"Christian Democrats\"".into())
    ));
    assert!(env.errors.is_empty(), "{:?}", env.errors);
    let (_, v) = actions::load(&env, &dem).unwrap();
    assert_eq!(v.block("rules"), Some("canPuppet = false"));
    let (_, s) = actions::load(&env, &cd).unwrap();
    assert_eq!(s.field("name"), Some("\"Christian Democrats\""));
}

/// `technology` and `extend technology` (language gaps 2, track B): the
/// fields of both show and edit through the generic field editing, typed
/// from their own schema; an `extend` goes by `extend technology` in its
/// path and in the schemas.
#[test]
fn technology_and_extend_fields_show_and_edit() {
    let mut env = WsEnv::new("t.march", &example("technologies.march"));
    let rifle = path("src/t.march", &[("technology", "BelgianRifle")]);
    let (_, v) = actions::load(&env, &rifle).unwrap();
    assert_eq!(v.field("folder"), Some("infantry_folder"));
    assert_eq!(v.field("y"), Some("1938"));
    assert_eq!(v.field("after"), Some("[infantry_weapons1]"));
    let schemas = schemas();
    let kind = |key: &str, name: &str| {
        let ty = &schemas[key]
            .fields
            .iter()
            .find(|f| f.name == name)
            .unwrap_or_else(|| panic!("no field {name} in {key}"))
            .ty;
        kind_of_type(ty)
    };
    assert!(matches!(kind("technology", "x"), ValueKind::Int(_)));
    assert!(matches!(kind("technology", "hidden"), ValueKind::Bool));
    assert!(matches!(
        kind("extend technology", "cost"),
        ValueKind::Fixed(_)
    ));
    assert!(
        !schemas["extend technology"]
            .fields
            .iter()
            .any(|f| f.name == "name"),
        "the extend schema is its own"
    );
    assert!(actions::set_field(&mut env, &rifle, "x", Some("3".into())));

    let iw2 = path("src/t.march", &[("extend technology", "infantry_weapons2")]);
    let (_, v) = actions::load(&env, &iw2).unwrap();
    assert_eq!(v.keyword, "extend technology");
    assert_eq!(v.field("cost"), Some("1.4"));
    assert!(actions::set_field(
        &mut env,
        &iw2,
        "cost",
        Some("1.2".into())
    ));
    assert!(actions::set_field(
        &mut env,
        &iw2,
        "year",
        Some("1937".into())
    ));
    assert!(env.errors.is_empty(), "{:?}", env.errors);
    let (_, v) = actions::load(&env, &iw2).unwrap();
    assert_eq!(v.field("cost"), Some("1.2"));
    assert_eq!(v.field("year"), Some("1937"));
    let (_, v) = actions::load(&env, &rifle).unwrap();
    assert_eq!(v.field("x"), Some("3"));
    let text = env.text("src/t.march");
    march_studio_inspector::model::source::Doc::parse(&text).unwrap();
    assert!(
        text.contains("extend technology infantry_weapons2 {\n    cost = 1.2\n"),
        "{text}"
    );
}
