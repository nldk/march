//! The overlay must cover everything the example corpus (`examples/valid`)
//! uses, with the right shapes, even without an installed game.

use march_gamepack::GamePack;
use march_gamepack::data::{PackData, ParamType, ParamUnit, PropertyDef, Sugar};
use march_hoi4::Hoi4Pack;

mod common;

fn data() -> PackData {
    Hoi4Pack::bundled().unwrap().data().clone()
}

fn prop<'a>(d: &'a PackData, scope: &str, name: &str) -> &'a PropertyDef {
    d.property(scope, name)
        .unwrap_or_else(|| panic!("property {scope}.{name} missing"))
}

#[test]
fn example_corpus_properties() {
    let d = data();
    let pp = prop(&d, "Country", "politicalPower");
    assert_eq!(pp.effect.as_deref(), Some("add_political_power"));
    assert_eq!(pp.trigger.as_deref(), Some("has_political_power"));
    assert_eq!(pp.kinds, vec![Sugar::AddAssign, Sugar::Compare]);
    // Decimals allowed (reviewer note).
    assert_eq!(
        d.effect("add_political_power").unwrap().params[0].ty,
        ParamType::Fixed
    );

    for (name, effect, trigger) in [
        ("stability", "add_stability", "has_stability"),
        ("warSupport", "add_war_support", "has_war_support"),
    ] {
        let p = prop(&d, "Country", name);
        assert_eq!(p.effect.as_deref(), Some(effect));
        assert_eq!(p.trigger.as_deref(), Some(trigger));
        assert_eq!(p.kinds, vec![Sugar::AddAssign, Sugar::Compare]);
        assert_eq!(p.unit, Some(ParamUnit::Percent));
        assert!(!p.add_only);
    }

    assert_eq!(
        prop(&d, "Country", "atWar").kinds,
        vec![Sugar::BoolProperty]
    );
    assert_eq!(prop(&d, "Country", "government").kinds, vec![Sugar::Equals]);

    for (name, trigger) in [
        ("factories", "num_of_factories"),
        ("civilianFactories", "num_of_civilian_factories"),
        ("militaryFactories", "num_of_military_factories"),
    ] {
        let p = prop(&d, "Country", name);
        assert_eq!(p.trigger.as_deref(), Some(trigger));
        assert_eq!(p.kinds, vec![Sugar::Compare]);
        assert_eq!(p.ty, Some(ParamType::Int));
    }

    for (name, building) in [
        ("civilianFactories", "industrial_complex"),
        ("militaryFactories", "arms_factory"),
        ("dockyards", "dockyard"),
        ("infrastructure", "infrastructure"),
    ] {
        let p = prop(&d, "State", name);
        assert_eq!(p.effect.as_deref(), Some("add_building_construction"));
        assert_eq!(p.kinds, vec![Sugar::AddAssign]);
        assert!(p.add_only, "{name} must be add-only");
        assert_eq!(p.value_param.as_deref(), Some("level"));
        assert_eq!(p.fixed.get("type").map(String::as_str), Some(building));
        assert_eq!(
            p.fixed.get("instant_build").map(String::as_str),
            Some("yes")
        );
    }
}

/// Properties readable in arithmetic name the game value holding them
/// (contract 2 §4.3 `value`); `manpower` deliberately has none (the game's
/// `manpower` variable may overflow).
#[test]
fn property_game_values() {
    let d = data();
    for (scope, name, value) in [
        ("Country", "politicalPower", "political_power"),
        ("Country", "stability", "stability"),
        ("Country", "warSupport", "has_war_support"),
        ("Country", "commandPower", "command_power"),
        ("Country", "factories", "num_of_factories"),
        ("Country", "civilianFactories", "num_of_civilian_factories"),
        ("Country", "militaryFactories", "num_of_military_factories"),
        ("State", "civilianFactories", "industrial_complex_level"),
        ("State", "militaryFactories", "arms_factory_level"),
        ("State", "dockyards", "building_level@dockyard"),
        ("State", "infrastructure", "infrastructure_level"),
    ] {
        assert_eq!(
            prop(&d, scope, name).value.as_deref(),
            Some(value),
            "{scope}.{name}"
        );
    }
    assert_eq!(prop(&d, "Country", "manpower").value, None);
    assert_eq!(prop(&d, "Country", "atWar").value, None);
}

/// Typed game values without a property.
#[test]
fn typed_game_values() {
    let d = data();
    for (game, march, ty) in [
        ("num_of_naval_factories", "navalFactories", ParamType::Int),
        ("army_experience", "armyExperience", ParamType::Fixed),
        ("navy_experience", "navyExperience", ParamType::Fixed),
        ("air_experience", "airExperience", ParamType::Fixed),
    ] {
        let v = d.value(game).unwrap_or_else(|| panic!("value {game}"));
        assert_eq!(v.march_name, march);
        assert_eq!(v.scopes, vec!["Country".to_string()]);
        assert_eq!(v.ty, Some(ty));
    }
}

#[test]
fn example_corpus_calls() {
    let d = data();
    let fire = d.effect("country_event").unwrap();
    assert_eq!(fire.march_name, "fire");
    assert_eq!(fire.scopes, vec!["Country".to_string()]);
    assert_eq!(fire.params[0].name, "id");
    assert_eq!(fire.params[0].ty, ParamType::Ref("Event".into()));
    assert!(!fire.params[0].optional);
    assert_eq!(fire.params[1].name, "days");
    assert_eq!(fire.params[1].march_name(), "delay");
    assert_eq!(fire.params[1].ty, ParamType::Int);
    assert_eq!(fire.params[1].unit, Some(ParamUnit::Days));
    assert!(fire.params[1].optional);

    let flag = d.trigger("has_country_flag").unwrap();
    assert_eq!(flag.march_name, "hasFlag");
    assert_eq!(flag.params[0].ty, ParamType::Ref("Flag".into()));
    assert_eq!(d.effect("set_country_flag").unwrap().march_name, "setFlag");
    assert_eq!(
        d.effect("clr_country_flag").unwrap().march_name,
        "clearFlag"
    );
    assert_eq!(
        d.effect("add_ideas").unwrap().params[0].ty,
        ParamType::Ref("Idea".into())
    );
}

#[test]
fn example_corpus_links_and_iterators() {
    let d = data();
    let link = |from: &str, name: &str| {
        d.links
            .iter()
            .find(|l| l.from_scope == from && l.march_name == name)
            .unwrap_or_else(|| panic!("link {from}.{name} missing"))
    };
    assert_eq!(link("Country", "capital").game_name, "capital_scope");
    assert_eq!(link("Country", "capital").to_scope, "State");
    assert_eq!(link("State", "owner").to_scope, "Country");
    assert_eq!(link("State", "controller").to_scope, "Country");
    let it = d
        .iterators
        .iter()
        .find(|i| i.march_name == "ownedStates")
        .unwrap();
    assert_eq!(it.effect_form, "every_owned_state");
}

/// Everything the overlay refers to is defined in the overlay itself, so the
/// pack works in degraded mode.
#[test]
fn overlay_is_self_consistent() {
    let d = data();
    let scope_known = |s: &String| d.scopes.iter().any(|x| &x.name == s);
    for call in d.effects.iter().chain(&d.triggers) {
        assert!(call.scopes.iter().all(scope_known), "{}", call.game_name);
        for p in &call.params {
            if let ParamType::Enum(e) = &p.ty {
                assert!(d.enums.iter().any(|x| &x.name == e), "enum {e}");
            }
            if let ParamType::Scope(s) = &p.ty {
                assert!(scope_known(s), "scope {s}");
            }
        }
    }
    for p in &d.properties {
        assert!(scope_known(&p.scope), "{}", p.name);
        if let Some(e) = &p.effect {
            let def = d
                .effect(e)
                .unwrap_or_else(|| panic!("{}: effect {e}", p.name));
            assert!(def.scopes.is_empty() || def.scopes.contains(&p.scope));
            if let Some(vp) = &p.value_param {
                assert!(def.params.iter().any(|x| &x.name == vp));
            }
            for k in p.fixed.keys() {
                assert!(def.params.iter().any(|x| &x.name == k), "{k}");
            }
        }
        if let Some(t) = &p.trigger {
            let def = d
                .trigger(t)
                .unwrap_or_else(|| panic!("{}: trigger {t}", p.name));
            assert!(def.scopes.is_empty() || def.scopes.contains(&p.scope));
        }
        let needs_effect = p
            .kinds
            .iter()
            .any(|k| matches!(k, Sugar::AddAssign | Sugar::Assign));
        assert_eq!(needs_effect, p.effect.is_some(), "{}", p.name);
        assert!(!p.add_only || p.kinds.contains(&Sugar::AddAssign));
    }
    for l in &d.links {
        assert!(scope_known(&l.from_scope) && scope_known(&l.to_scope));
    }
    for i in &d.iterators {
        assert!(scope_known(&i.from_scope) && scope_known(&i.to_scope));
    }
    for v in &d.values {
        assert!(v.scopes.iter().all(scope_known), "{}", v.game_name);
        assert!(
            matches!(v.ty, None | Some(ParamType::Int | ParamType::Fixed)),
            "{}",
            v.game_name
        );
    }
}

/// Every overlay effect/trigger and iterator form exists in the game's docs
/// with compatible scopes (catches typos such as `stability` for
/// `has_stability`).
#[test]
#[ignore = "needs an installed game"]
fn overlay_names_exist_in_game_docs() {
    let Some(install) = common::real_install() else {
        return;
    };
    let read = |f: &str| std::fs::read_to_string(install.join("documentation").join(f)).unwrap();
    let docs = march_hoi4::parse_docs(
        &read("effects_documentation.md"),
        &read("triggers_documentation.md"),
    );
    let d = data();
    for e in &d.effects {
        let g = docs
            .effect(&e.game_name)
            .unwrap_or_else(|| panic!("effect {}", e.game_name));
        for s in &e.scopes {
            assert!(
                g.scopes.is_empty() || g.scopes.contains(s),
                "{} in {s}",
                e.game_name
            );
        }
    }
    for t in &d.triggers {
        let g = docs
            .trigger(&t.game_name)
            .unwrap_or_else(|| panic!("trigger {}", t.game_name));
        for s in &t.scopes {
            assert!(
                g.scopes.is_empty() || g.scopes.contains(s),
                "{} in {s}",
                t.game_name
            );
        }
    }
    // Equality triggers (scope `==`): exist in the scope they are used in.
    let eq = d
        .scopes
        .iter()
        .filter_map(|s| Some((s.equals_trigger.as_ref()?, &s.name)))
        .chain(
            d.links
                .iter()
                .filter_map(|l| Some((l.equals_trigger.as_ref()?, &l.from_scope))),
        );
    for (t, scope) in eq {
        let g = docs.trigger(t).unwrap_or_else(|| panic!("trigger {t}"));
        assert!(
            g.scopes.is_empty() || g.scopes.contains(scope),
            "{t} in {scope}"
        );
    }
    // `every_effect` (startup defaults) runs from any scope.
    for s in &d.scopes {
        if let Some(e) = &s.every_effect {
            let g = docs.effect(e).unwrap_or_else(|| panic!("effect {e}"));
            assert!(g.scopes.is_empty(), "{e} must be usable in any scope");
        }
    }
    // `state_event`'s `trigger_for` values are the documented ones.
    let doc = &docs.effect("state_event").unwrap().description;
    assert!(doc.contains("trigger_for"), "{doc}");
    let recipients = d.enums.iter().find(|e| e.name == "EventRecipient").unwrap();
    for (_, game) in &recipients.values {
        assert!(doc.contains(&format!("# {game} - ")), "trigger_for {game}");
    }
    for i in &d.iterators {
        assert!(docs.effect(&i.effect_form).is_some(), "{}", i.effect_form);
        if let Some(t) = &i.trigger_form {
            assert!(docs.trigger(t).is_some(), "{t}");
        }
    }
    // Game values (`[[value]]` and `[[property]] value`): documented in
    // `dynamic_variables_documentation.md` for the scope they are read in
    // (the part before `@` is the documented name).
    let mut values = PackData::default();
    march_hoi4::parse_values(&read("dynamic_variables_documentation.md"), &mut values);
    let check = |game: &str, scope: &str| {
        let base = game.split('@').next().unwrap();
        let g = values
            .value(base)
            .unwrap_or_else(|| panic!("game value {base}"));
        assert!(
            g.scopes.is_empty() || g.scopes.iter().any(|s| s == scope),
            "{base} in {scope}"
        );
    };
    for v in &d.values {
        for s in &v.scopes {
            check(&v.game_name, s);
        }
    }
    for p in &d.properties {
        if let Some(v) = &p.value {
            check(v, &p.scope);
        }
    }
}
