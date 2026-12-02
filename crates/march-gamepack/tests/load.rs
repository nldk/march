use march_gamepack::data::*;
use std::path::Path;

fn overlay_dir() -> &'static Path {
    // The HOI4 overlay doubles as the format's reference sample.
    Box::leak(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../packs/hoi4/data/overlay")
            .into_boxed_path(),
    )
}

#[test]
fn load_overlay() {
    let data = PackData::load_dir(overlay_dir()).unwrap();

    let pp = data.effect("add_political_power").unwrap();
    assert_eq!(pp.march_name, "addPoliticalPower");
    assert_eq!(pp.scopes, vec!["Country".to_string()]);
    assert!(pp.params[0].accepts_variable);

    let prop = data.property("Country", "politicalPower").unwrap();
    assert_eq!(prop.effect.as_deref(), Some("add_political_power"));
    assert_eq!(prop.kinds, vec![Sugar::AddAssign, Sugar::Compare]);

    let stab = data.property("Country", "stability").unwrap();
    assert_eq!(stab.unit, Some(ParamUnit::Percent));
    assert_eq!(stab.trigger.as_deref(), Some("has_stability"));

    let civ = data.property("State", "civilianFactories").unwrap();
    assert_eq!(civ.effect.as_deref(), Some("add_building_construction"));
    assert_eq!(civ.value_param.as_deref(), Some("level"));
    assert_eq!(
        civ.fixed.get("type").map(String::as_str),
        Some("industrial_complex")
    );

    let state = data.scopes.iter().find(|s| s.name == "State").unwrap();
    assert_eq!(state.game_name, "STATE");

    let war = data.property("Country", "atWar").unwrap();
    assert_eq!(war.trigger.as_deref(), Some("has_war"));
    assert_eq!(war.kinds, vec![Sugar::BoolProperty]);

    let gov = data.trigger("has_government").unwrap();
    assert_eq!(gov.params[0].ty, ParamType::Enum("Ideology".into()));
    assert_eq!(
        data.property("Country", "government").unwrap().kinds,
        vec![Sugar::Equals]
    );

    let it = data
        .iterators
        .iter()
        .find(|i| i.march_name == "ownedStates")
        .unwrap();
    assert_eq!(it.effect_form, "every_owned_state");
    assert_eq!(it.trigger_form.as_deref(), Some("any_owned_state"));
    assert_eq!(
        (it.from_scope.as_str(), it.to_scope.as_str()),
        ("Country", "State")
    );

    let cap = data
        .links
        .iter()
        .find(|l| l.march_name == "capital")
        .unwrap();
    assert_eq!(
        (
            cap.from_scope.as_str(),
            cap.to_scope.as_str(),
            cap.game_name.as_str()
        ),
        ("Country", "State", "capital_scope")
    );

    let ideology = data.enums.iter().find(|e| e.name == "Ideology").unwrap();
    assert!(
        ideology
            .values
            .contains(&("Democratic".to_string(), "democratic".to_string()))
    );
}

#[test]
fn scope_literal_and_list_keys() {
    let data = PackData::from_toml(
        "[[scope]]\nname = \"Nation\"\ngame_name = \"NATION\"\nbare_literal = true\nlist = \"nations\"\n\
         [[scope]]\nname = \"Region\"\ngame_name = \"REGION\"\n",
    )
    .unwrap();
    assert!(data.scopes[0].bare_literal);
    assert_eq!(data.scopes[0].list.as_deref(), Some("nations"));
    assert!(!data.scopes[1].bare_literal);
    assert_eq!(data.scopes[1].list, None);
}

#[test]
fn property_overlay_keyed_by_scope_and_name() {
    let base = PackData::from_toml(
        "[[property]]\nname = \"x\"\nscope = \"A\"\nkinds = [\"compare\"]\ntrigger = \"t1\"\n\
         [[property]]\nname = \"x\"\nscope = \"B\"\nkinds = [\"compare\"]\ntrigger = \"t2\"\n",
    )
    .unwrap();
    let over = PackData::from_toml(
        "[[property]]\nname = \"x\"\nscope = \"A\"\nkinds = [\"compare\"]\ntrigger = \"t3\"\n",
    )
    .unwrap();
    let merged = base.overlay(over);
    assert_eq!(
        merged.property("A", "x").unwrap().trigger.as_deref(),
        Some("t3")
    );
    assert_eq!(
        merged.property("B", "x").unwrap().trigger.as_deref(),
        Some("t2")
    );
}

#[test]
fn overlay_wins() {
    let base = PackData::from_toml(
        "[[effect]]\ngame_name = \"add_stability\"\nscopes = [\"Country\"]\ndescription = \"a\"\n\
         [[effect]]\ngame_name = \"only_in_base\"\nscopes = [\"Country\"]\n",
    )
    .unwrap();
    let over = PackData::from_toml(
        "[[effect]]\ngame_name = \"add_stability\"\nscopes = [\"Country\"]\ndescription = \"b\"\n",
    )
    .unwrap();
    let merged = base.overlay(over);
    assert_eq!(merged.effect("add_stability").unwrap().description, "b");
    assert!(merged.effect("only_in_base").is_some());
    assert_eq!(merged.effects.len(), 2);
}

#[test]
fn march_name_defaults_to_camel_case() {
    let d = PackData::from_toml(
        "[[trigger]]\ngame_name = \"has_war_support\"\nscopes = [\"Country\"]\n",
    )
    .unwrap();
    assert_eq!(
        d.trigger("has_war_support").unwrap().march_name,
        "hasWarSupport"
    );
}

#[test]
fn camel_case_names() {
    assert_eq!(camel_case("add_political_power"), "addPoliticalPower");
    assert_eq!(camel_case("has_war"), "hasWar");
    assert_eq!(camel_case("x"), "x");
}

#[test]
fn unknown_keys_are_errors() {
    assert!(PackData::from_toml("[[effect]]\ngame_name = \"a\"\nscopes = []\ntypo = 1\n").is_err());
}

#[test]
fn ref_param_and_march_name() {
    let d = PackData::from_toml(
        "[[effect]]\ngame_name = \"country_event\"\nmarch_name = \"fire\"\nscopes = [\"Country\"]\n\
         params = [\n  { name = \"id\", ty = { ref = \"Event\" } },\n  \
         { name = \"days\", march_name = \"delay\", ty = \"int\", unit = \"days\", optional = true },\n]\n",
    )
    .unwrap();
    let fire = d.effect("country_event").unwrap();
    assert_eq!(fire.params[0].ty, ParamType::Ref("Event".into()));
    assert_eq!(fire.params[0].march_name(), "id");
    assert_eq!(fire.params[1].march_name(), "delay");
    assert_eq!(fire.params[1].name, "days");
}

#[test]
fn add_only_property() {
    let d = PackData::from_toml(
        "[[property]]\nname = \"dockyards\"\nscope = \"State\"\neffect = \"e\"\nkinds = [\"add_assign\"]\nadd_only = true\n\
         [[property]]\nname = \"pp\"\nscope = \"Country\"\neffect = \"e\"\nkinds = [\"add_assign\"]\n",
    )
    .unwrap();
    assert!(d.property("State", "dockyards").unwrap().add_only);
    assert!(!d.property("Country", "pp").unwrap().add_only);
}

#[test]
fn value_table_defaults_and_overlay() {
    let base = PackData::from_toml(
        "[[value]]\ngame_name = \"army_experience\"\nscopes = [\"Country\"]\ndescription = \"a\"\n\
         [[value]]\ngame_name = \"year\"\n",
    )
    .unwrap();
    let v = base.value("army_experience").unwrap();
    assert_eq!(v.march_name, "armyExperience");
    assert_eq!(v.ty, None);
    assert_eq!(v.unit, None);
    assert!(base.value("year").unwrap().scopes.is_empty());
    let over = PackData::from_toml(
        "[[value]]\ngame_name = \"army_experience\"\nmarch_name = \"armyXp\"\nscopes = [\"Country\"]\nty = \"int\"\n\
         [[value]]\ngame_name = \"stability\"\nscopes = [\"Country\"]\nty = \"fixed\"\nunit = \"percent\"\n",
    )
    .unwrap();
    let merged = base.overlay(over);
    assert_eq!(merged.values.len(), 3);
    let v = merged.value("army_experience").unwrap();
    assert_eq!(v.march_name, "armyXp");
    assert_eq!(v.ty, Some(ParamType::Int));
    assert_eq!(
        merged.value("stability").unwrap().unit,
        Some(ParamUnit::Percent)
    );
}

#[test]
fn property_value_link() {
    let d = PackData::from_toml(
        "[[property]]\nname = \"dockyards\"\nscope = \"State\"\neffect = \"e\"\nkinds = [\"add_assign\"]\nvalue = \"building_level@dockyard\"\n\
         [[property]]\nname = \"pp\"\nscope = \"Country\"\neffect = \"e\"\nkinds = [\"add_assign\"]\n",
    )
    .unwrap();
    assert_eq!(
        d.property("State", "dockyards").unwrap().value.as_deref(),
        Some("building_level@dockyard")
    );
    assert_eq!(d.property("Country", "pp").unwrap().value, None);
}

/// Editor labels (contract 2 §4.9): on the entry itself, or from a
/// `[[label]]` entry in another file, merged in any order; the entry's own
/// label wins.
#[test]
fn labels_fill_entries_from_any_file() {
    let entries = PackData::from_toml(
        r#"
[[effect]]
game_name = "add_stability"
scopes = ["Country"]
params = [{ name = "value", ty = "fixed", unit = "percent" }]

[[effect]]
game_name = "add_war_support"
scopes = ["Country"]
label = "Own label"
params = [{ name = "value", ty = "fixed", label = "Own param" }]

[[property]]
name = "stability"
scope = "Country"
trigger = "has_stability"
kinds = ["compare"]

[[link]]
march_name = "capital"
game_name = "capital_scope"
from_scope = "Country"
to_scope = "State"
"#,
    )
    .unwrap();
    let labels = PackData::from_toml(
        r#"
[[label]]
effect = "add_stability"
label = "Add stability"
group = "Stability & war support"
params = { value = "Amount" }

[[label]]
effect = "add_war_support"
label = "Ignored"
group = "Stability & war support"
params = { value = "Ignored" }

[[label]]
property = "stability"
label = "Stability"

[[label]]
link = "capital"
label = "Capital state"
"#,
    )
    .unwrap();
    for data in [
        entries.clone().overlay(labels.clone()),
        labels.overlay(entries),
    ] {
        let s = data.effect("add_stability").unwrap();
        assert_eq!(s.label.as_deref(), Some("Add stability"));
        assert_eq!(s.group.as_deref(), Some("Stability & war support"));
        assert_eq!(s.params[0].label.as_deref(), Some("Amount"));
        let w = data.effect("add_war_support").unwrap();
        assert_eq!(w.label.as_deref(), Some("Own label"));
        assert_eq!(w.group.as_deref(), Some("Stability & war support"));
        assert_eq!(w.params[0].label.as_deref(), Some("Own param"));
        let p = data.property("Country", "stability").unwrap();
        assert_eq!(p.label.as_deref(), Some("Stability"));
        assert_eq!(data.links[0].label.as_deref(), Some("Capital state"));
    }
}

/// `good_when` (Studio part 3): which sign the game colours green. Absent
/// reads as `higher`, the game's usual convention.
#[test]
fn modifier_good_when_reads_and_defaults() {
    let data = PackData::from_toml(
        r#"
[[modifier]]
game_name = "consumer_goods_factor"
good_when = "lower"

[[modifier]]
game_name = "communism_drift"
good_when = "neutral"

[[modifier]]
game_name = "stability_factor"
"#,
    )
    .unwrap();
    let get = |n: &str| data.modifier(n).unwrap();
    assert_eq!(
        get("consumer_goods_factor").good_when,
        Some(GoodWhen::Lower)
    );
    assert_eq!(get("communism_drift").good_when, Some(GoodWhen::Neutral));
    assert_eq!(get("stability_factor").good_when, None);
    assert_eq!(get("stability_factor").good_when(), GoodWhen::Higher);
    assert!(PackData::from_toml("[[modifier]]\ngame_name = \"x\"\ngood_when = \"up\"\n").is_err());
}

/// `[[object]]` (§4.10): values of an enum that carry the scopes a
/// `scopes by object` declaration's body is typed with. Each is also a
/// value of its enum (made when missing); the overlay replaces an object
/// with the same (enum, game name).
#[test]
fn objects_with_scopes() {
    let base = PackData::from_toml(
        r#"
[[object]]
enum = "Hook"
game_name = "on_thing"
name = "thing"
this = "Country"
from = "State"
aliases = { owner = "this", place = "from" }
description = "A thing happened."

[[object]]
enum = "Hook"
game_name = "on_start"
name = "start"
"#,
    )
    .unwrap();
    let hook = base.enums.iter().find(|e| e.name == "Hook").unwrap();
    assert_eq!(
        hook.values,
        vec![
            ("thing".to_string(), "on_thing".to_string()),
            ("start".to_string(), "on_start".to_string())
        ]
    );
    let s = base.object_scopes("Hook", "on_thing").unwrap();
    assert_eq!(s.this.as_deref(), Some("Country"));
    assert_eq!(s.root, None);
    assert_eq!(s.from.as_deref(), Some("State"));
    assert_eq!(s.aliases.get("place").map(String::as_str), Some("from"));
    // No `this`: the body runs in no scope.
    assert_eq!(base.object_scopes("Hook", "on_start").unwrap().this, None);
    assert!(base.object_scopes("Hook", "on_other").is_none());

    let over = PackData::from_toml(
        "[[object]]\nenum = \"Hook\"\ngame_name = \"on_thing\"\nname = \"thing\"\nthis = \"State\"\n",
    )
    .unwrap();
    let merged = base.overlay(over);
    let s = merged.object_scopes("Hook", "on_thing").unwrap();
    assert_eq!(s.this.as_deref(), Some("State"));
    assert_eq!(s.from, None);
    let hook = merged.enums.iter().find(|e| e.name == "Hook").unwrap();
    assert_eq!(hook.values.len(), 2);
    assert!(PackData::from_toml("[[object]]\nenum = \"H\"\ngame_name = \"a\"\nwho = 1\n").is_err());
}

/// The HOI4 overlay's on_actions are such objects.
#[test]
fn overlay_on_actions_have_scopes() {
    let data = PackData::load_dir(overlay_dir()).unwrap();
    let war = data.object_scopes("OnAction", "on_declare_war").unwrap();
    assert_eq!(war.this.as_deref(), Some("Country"));
    assert_eq!(war.from.as_deref(), Some("Country"));
    assert_eq!(
        war.aliases.get("defender").map(String::as_str),
        Some("from")
    );
    assert_eq!(
        data.object_scopes("OnAction", "on_startup").unwrap().this,
        None
    );
}
