//! Doc parser tests use small hand-written fixtures in the documentation's
//! shape, never copies of the game's files.

use march_gamepack::GamePack;
use march_gamepack::data::{PackData, ParamType, ParamUnit};
use march_hoi4::{Hoi4Pack, parse_docs, parse_modifiers, parse_values, sync_generated};

mod common;

const EFFECTS: &str = "# Effects

## Table of Content

* [THING](#effects-for-scope-thing)

## Effects for scope THING

* [do_thing](#do_thing)

## do_thing

* Supported Scopes: THING_ONE, COUNTRY
* Supported Targets: none

```
Does a thing.
Example: do_thing = 5
```

## any_scope_effect

* Supported Scopes: any
* Supported Targets: THIS, ROOT

```
Works anywhere.
```

## loose_text

* Supported Scopes: STATE
* Supported Targets: any

Plain description without a fence.

### Example:
```
loose_text = yes
```

## empty_scopes

* Supported Scopes:
* Supported Targets: none

## do_thing

* Supported Scopes: STATE
* Supported Targets: none

```
Duplicate: the first one wins.
```
";

const TRIGGERS: &str = "# Triggers

## has_thing

* Supported Scopes: COUNTRY
* Supported Targets: none

```
Checks a thing.
```
";

/// Hand-written in the shape of `dynamic_variables_documentation.md`.
const VARIABLES: &str = "# Dynamic Variables

Read only variables.

## Table of Content

* [global](#dynamic-variables-for-scope-global)
* [country](#dynamic-variables-for-scope-country)

## Dynamic variables for scope country

### thing_count
* description: number of things
* (Auto generated using the trigger with same name)

### thing_score
* description: ![MD]
Compares the score.

### Example
```
thing_score > 4
```

* (Auto generated using the trigger with same name)

### shared_value
* description: in two scopes

## Dynamic variables for scope global

### tick
* description: current tick

## Dynamic variables for scope thing_one

### shared_value
* description: in two scopes
";

#[test]
fn parses_values() {
    let mut data = parse_docs(EFFECTS, TRIGGERS);
    parse_values(VARIABLES, &mut data);
    let names: Vec<&str> = data.values.iter().map(|v| v.game_name.as_str()).collect();
    assert_eq!(
        names,
        vec!["thing_count", "thing_score", "shared_value", "tick"]
    );
    let v = data.value("thing_count").unwrap();
    assert_eq!(v.march_name, "thingCount");
    assert_eq!(v.scopes, vec!["Country".to_string()]);
    assert_eq!(v.ty, None);
    assert_eq!(v.description, "number of things");
    // `### Example` inside an entry is part of its description.
    let score = data.value("thing_score").unwrap();
    assert!(
        score.description.contains("Compares the score."),
        "{}",
        score.description
    );
    assert!(
        score.description.contains("thing_score > 4"),
        "{}",
        score.description
    );
    assert!(data.value("Example").is_none());
    assert!(data.value("tick").unwrap().scopes.is_empty());
    assert_eq!(
        data.value("shared_value").unwrap().scopes,
        vec!["Country".to_string(), "ThingOne".to_string()]
    );
    // Scopes known from the effects docs are not duplicated.
    assert_eq!(
        data.scopes.iter().filter(|s| s.name == "ThingOne").count(),
        1
    );
}

#[test]
fn parses_entries() {
    let data = parse_docs(EFFECTS, TRIGGERS);
    let names: Vec<&str> = data.effects.iter().map(|e| e.game_name.as_str()).collect();
    assert_eq!(
        names,
        vec!["do_thing", "any_scope_effect", "loose_text", "empty_scopes"]
    );
    let e = data.effect("do_thing").unwrap();
    assert_eq!(e.march_name, "doThing");
    assert_eq!(e.description, "Does a thing.\nExample: do_thing = 5");
    assert_eq!(e.params.len(), 1);
    assert_eq!(e.params[0].name, "value");
    assert_eq!(e.params[0].ty, ParamType::Raw);
    let t = data.trigger("has_thing").unwrap();
    assert_eq!(t.scopes, vec!["Country".to_string()]);
    assert_eq!(t.description, "Checks a thing.");
}

#[test]
fn skips_toc_headings() {
    let data = parse_docs(EFFECTS, TRIGGERS);
    assert!(data.effect("Table of Content").is_none());
    assert!(data.effects.iter().all(|e| !e.game_name.contains(' ')));
}

#[test]
fn scopes_mapping() {
    let data = parse_docs(EFFECTS, TRIGGERS);
    assert_eq!(
        data.effect("do_thing").unwrap().scopes,
        vec!["ThingOne".to_string(), "Country".to_string()]
    );
    assert!(data.effect("any_scope_effect").unwrap().scopes.is_empty());
    assert!(data.effect("empty_scopes").unwrap().scopes.is_empty());
    let scope_names: Vec<(&str, &str)> = data
        .scopes
        .iter()
        .map(|s| (s.name.as_str(), s.game_name.as_str()))
        .collect();
    assert_eq!(
        scope_names,
        vec![
            ("ThingOne", "THING_ONE"),
            ("Country", "COUNTRY"),
            ("State", "STATE")
        ]
    );
}

#[test]
fn description_without_fence() {
    let data = parse_docs(EFFECTS, TRIGGERS);
    assert_eq!(
        data.effect("loose_text").unwrap().description,
        "Plain description without a fence.\n\nExample:\nloose_text = yes"
    );
    assert_eq!(data.effect("empty_scopes").unwrap().description, "");
}

#[test]
fn generated_toml_roundtrips() {
    let data = parse_docs(EFFECTS, TRIGGERS);
    let text = toml::to_string(&data).unwrap();
    assert_eq!(PackData::from_toml(&text).unwrap(), data);
}

/// Hand-written in the shape of `modifiers_documentation.md`.
const MODIFIERS: &str = "# Modifiers

## Table of Content

* [country](#modifiers-for-scope-country)

## Modifiers for scope country

* [calm_factor](#calm_factor)

## calm_factor

* Number with 2 decimal places
* **Categories**: country

## calm

* **Description**: Flat calm.
* Number with 0 decimal places
* **Categories**: country, politics

## speed_factor

* Number with 1 decimal places
* **Categories**: army

## no_retreat

* Boolean
* **Categories**: army, defensive

##  <span id=\"build__factor\"></span>build_<Building>_factor

* **Description**: Build speed.
* Number with 2 decimal places
* **Categories**: country

* **Modified types**: big_hall, tiny_hut

## build_big_hall_factor

* Number with 2 decimal places
* **Categories**: state
";

#[test]
fn parses_modifiers() {
    let mut data = PackData::default();
    parse_modifiers(MODIFIERS, &mut data);
    let m = |g: &str| {
        data.modifier(g)
            .unwrap_or_else(|| panic!("{g} missing: {:?}", data.modifiers))
    };
    // `_factor` is dropped unless a modifier without it exists.
    assert_eq!(m("calm_factor").march_name, "calmFactor");
    assert_eq!(m("calm").march_name, "calm");
    assert_eq!(m("speed_factor").march_name, "speed");
    assert_eq!(m("speed_factor").unit, Some(ParamUnit::Percent));
    assert_eq!(m("calm").unit, None);
    assert_eq!(m("calm").ty, None);
    assert_eq!(m("calm").categories, vec!["country", "politics"]);
    assert_eq!(m("calm").description, "Flat calm.");
    assert_eq!(m("no_retreat").ty, Some(ParamType::Bool));
    // Templates expand over their modified types; plain entries win.
    assert_eq!(m("build_tiny_hut_factor").march_name, "buildTinyHut");
    assert_eq!(m("build_tiny_hut_factor").description, "Build speed.");
    assert_eq!(m("build_big_hall_factor").categories, vec!["state"]);
    assert_eq!(data.modifiers.len(), 6);
    assert!(data.modifiers.iter().all(|m| !m.game_name.contains('<')));
}

fn fake_install(name: &str, version: &str) -> std::path::PathBuf {
    let dir = common::temp_dir(name);
    common::write_tree(
        &dir,
        &[
            (
                "launcher-settings.json",
                &format!(r#"{{ "rawVersion": "{version}" }}"#),
            ),
            ("documentation/effects_documentation.md", EFFECTS),
            ("documentation/triggers_documentation.md", TRIGGERS),
            (
                "documentation/dynamic_variables_documentation.md",
                VARIABLES,
            ),
            ("documentation/modifiers_documentation.md", MODIFIERS),
        ],
    );
    dir
}

#[test]
fn sync_writes_versioned_cache() {
    let install = fake_install("sync-install", "1.20.0.0");
    let cache = common::temp_dir("sync-cache");
    let path = sync_generated(&install, &cache).unwrap();
    assert_eq!(path, cache.join("1.20.0.0").join("generated.toml"));
    let text = std::fs::read_to_string(&path).unwrap();
    let data = PackData::from_toml(&text).unwrap();
    assert!(data.effect("do_thing").is_some());
    assert!(data.value("thing_count").is_some());

    // Same version and layer format: kept as is (not regenerated).
    let header = text.lines().find(|l| l.contains("layer format")).unwrap();
    let kept = format!("{header}\n# marker\n");
    std::fs::write(&path, &kept).unwrap();
    assert_eq!(sync_generated(&install, &cache).unwrap(), path);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), kept);

    // New version: new folder.
    std::fs::write(
        install.join("launcher-settings.json"),
        r#"{ "rawVersion": "1.21/beta" }"#,
    )
    .unwrap();
    let newer = sync_generated(&install, &cache).unwrap();
    assert_eq!(newer, cache.join("1.21_beta").join("generated.toml"));
}

/// A file written before the layer had game values is regenerated.
#[test]
fn sync_regenerates_an_older_layer_format() {
    let install = fake_install("sync-old-format", "1.20.0.0");
    let cache = common::temp_dir("sync-old-format-cache");
    let path = cache.join("1.20.0.0").join("generated.toml");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, "# Generated by march (old)\n").unwrap();
    assert_eq!(sync_generated(&install, &cache).unwrap(), path);
    let data = PackData::from_toml(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert!(data.value("thing_count").is_some());
}

/// Games without the dynamic variables documentation still sync.
#[test]
fn sync_without_variables_doc() {
    let install = fake_install("sync-novars", "1.0");
    std::fs::remove_file(install.join("documentation/dynamic_variables_documentation.md")).unwrap();
    let path = sync_generated(&install, &common::temp_dir("sync-novars-cache")).unwrap();
    let data = PackData::from_toml(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert!(data.effect("do_thing").is_some());
    assert!(data.values.is_empty());
}

#[test]
fn sync_without_docs_is_an_error() {
    let install = common::temp_dir("sync-nodocs");
    common::write_tree(
        &install,
        &[("launcher-settings.json", r#"{ "rawVersion": "1.0" }"#)],
    );
    assert!(sync_generated(&install, &common::temp_dir("sync-nodocs-cache")).is_err());
}

#[test]
fn generated_merges_under_overlay() {
    let install = fake_install("merge-install", "9.9");
    let cache = common::temp_dir("merge-cache");
    let generated = sync_generated(&install, &cache).unwrap();
    let pack = Hoi4Pack::load(&Hoi4Pack::bundled_root(), Some(&generated)).unwrap();
    // From the generated layer only:
    assert_eq!(
        pack.data().effect("do_thing").unwrap().params[0].ty,
        ParamType::Raw
    );
    // Overlay entries win:
    let pp = pack.data().effect("add_political_power").unwrap();
    assert_ne!(pp.params[0].ty, ParamType::Raw);
}

#[test]
#[ignore = "needs an installed game"]
fn real_install_docs() {
    let Some(install) = common::real_install() else {
        return;
    };
    let cache = common::temp_dir("real-cache");
    let path = sync_generated(&install, &cache).unwrap();
    let pack = Hoi4Pack::load(&Hoi4Pack::bundled_root(), Some(&path)).unwrap();
    let data = pack.data();
    assert!(data.effects.len() > 400, "{}", data.effects.len());
    assert!(data.triggers.len() > 400, "{}", data.triggers.len());
    assert!(data.effect("add_ideas").is_some());
    assert!(data.trigger("has_stability").is_some());
    assert!(data.effects.iter().all(|e| !e.game_name.contains(' ')));
    assert!(data.values.len() > 300, "{}", data.values.len());
    let stability = data.value("stability").unwrap();
    assert_eq!(stability.scopes, vec!["Country".to_string()]);
    assert!(data.value("industrial_complex_level").is_some());
    assert!(data.values.iter().all(|v| !v.game_name.contains(' ')));
    assert!(data.modifiers.len() > 1000, "{}", data.modifiers.len());
    let pp = data
        .modifier("production_speed_industrial_complex_factor")
        .unwrap();
    assert_eq!(pp.march_name, "productionSpeedIndustrialComplex");
    assert!(data.modifier("communism_drift").is_some());
}

/// Overlay modifiers use the generated layer's names (so a project builds
/// the same with and without `march pack sync`) and exist in the game.
#[test]
#[ignore = "needs an installed game"]
fn overlay_modifiers_match_the_game() {
    let Some(install) = common::real_install() else {
        return;
    };
    let text =
        std::fs::read_to_string(install.join("documentation/modifiers_documentation.md")).unwrap();
    let mut generated = PackData::default();
    parse_modifiers(&text, &mut generated);
    let overlay = Hoi4Pack::bundled().unwrap();
    for m in &overlay.data().modifiers {
        let g = generated
            .modifier(&m.game_name)
            .unwrap_or_else(|| panic!("modifier {} not in the game", m.game_name));
        assert_eq!(g.march_name, m.march_name, "{}", m.game_name);
        if g.unit.is_some() {
            assert_eq!(g.unit, m.unit, "{}", m.game_name);
        }
    }
}

/// Modifiers from the documentation get the game's colour convention from
/// their name: costs, times, attrition, consumption, upkeep, penalties,
/// losses and tension are bad when higher, unless they apply to the enemy
/// or reduce the bad thing.
#[test]
fn documented_modifiers_guess_good_when() {
    use march_gamepack::data::GoodWhen::{Higher, Lower};
    use march_hoi4::modifier_good_when;
    for (name, want) in [
        ("air_doctrine_cost_factor", Lower),
        ("justify_war_goal_time", Lower),
        ("army_fuel_consumption_factor", Lower),
        ("winter_attrition_factor", Lower),
        ("subversive_activites_upkeep", Lower),
        ("naval_invasion_penalty", Lower),
        ("experience_loss_factor", Lower),
        ("lend_lease_tension", Lower),
        ("consumer_goods_expected_value", Lower),
        ("enemy_attrition", Higher),
        ("enemy_justify_war_goal_time", Higher),
        ("terrain_penalty_reduction", Higher),
        ("carrier_capacity_penalty_reduction", Higher),
        ("casualty_trickleback", Higher),
        ("army_attack_factor", Higher),
        ("research_speed_factor", Higher),
    ] {
        assert_eq!(modifier_good_when(name), want, "{name}");
    }
}
