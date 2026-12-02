//! `traits` of the character editor, against the HOI4 pack.

mod common;

use common::schemas;
use march_gamepack::GameData;
use march_gamepack::{GameObject, GamePack};
use march_studio_character::traits::*;
use std::collections::BTreeMap;

fn obj(id: &str, name: &str, roles: Option<&str>) -> GameObject {
    GameObject {
        id: id.into(),
        name: name.into(),
        props: roles
            .map(|r| BTreeMap::from([("roles".to_owned(), r.to_owned())]))
            .unwrap_or_default(),
    }
}

fn game() -> GameData {
    let mut g = GameData::default();
    g.objects.insert(
        "LeaderTrait".into(),
        vec![
            obj("dictator", "Dictator", Some("countryLeader")),
            obj(
                "captain_of_industry",
                "Captain of Industry",
                Some("advisor"),
            ),
            obj("popular", "popular", None),
        ],
    );
    g.objects.insert(
        "UnitLeaderTrait".into(),
        vec![
            obj(
                "career_officer",
                "Career Officer",
                Some("corpsCommander fieldMarshal"),
            ),
            obj("seawolf", "Sea Wolf", Some("navyLeader")),
            obj(
                "offensive_doctrine",
                "Offensive Doctrine",
                Some("fieldMarshal"),
            ),
            obj("spy", "Spy", Some("operative")),
            obj("lucky", "Lucky", None),
        ],
    );
    g
}

/// Ids offered to role `role` through its real schema (packs/hoi4/lib/
/// character.march).
fn offered(role: &str, mods: &[ModTrait]) -> Vec<String> {
    let pack = march_hoi4::Hoi4Pack::bundled().unwrap();
    let schemas = schemas();
    let kind = trait_kind(&schemas[role], "traits").unwrap();
    trait_options(role, &kind, pack.data(), Some(&game()), mods)
        .into_iter()
        .map(|o| o.id)
        .collect()
}

#[test]
fn trait_picker_filters_by_role() {
    assert_eq!(offered("countryLeader", &[]), ["dictator", "popular"]);
    assert_eq!(offered("advisor", &[]), ["captain_of_industry", "popular"]);
    assert_eq!(offered("corpsCommander", &[]), ["career_officer", "lucky"]);
    assert_eq!(
        offered("fieldMarshal", &[]),
        ["career_officer", "lucky", "offensive_doctrine"]
    );
    assert_eq!(offered("navyLeader", &[]), ["lucky", "seawolf"]);
    // A country leader trait is never offered to a general and the
    // other way round.
    for role in ["corpsCommander", "fieldMarshal", "navyLeader"] {
        assert!(!offered(role, &[]).contains(&"dictator".to_owned()));
    }
    assert!(!offered("countryLeader", &[]).contains(&"career_officer".to_owned()));
}

#[test]
fn mod_traits_come_first_for_their_kind_and_roles() {
    let mods = [
        ModTrait {
            name: "iron_will".into(),
            kind: "LeaderTrait".into(),
            roles: vec!["countryLeader".into()],
        },
        ModTrait {
            name: "brave_heart".into(),
            kind: "NavyLeaderTrait".into(),
            roles: vec![],
        },
    ];
    assert_eq!(
        offered("countryLeader", &mods),
        ["iron_will", "dictator", "popular"]
    );
    assert_eq!(
        offered("advisor", &mods),
        ["captain_of_industry", "popular"]
    );
    assert_eq!(
        offered("navyLeader", &mods),
        ["brave_heart", "lucky", "seawolf"]
    );
}

#[test]
fn names_and_kinds() {
    let schemas = schemas();
    assert_eq!(
        trait_kind(&schemas["countryLeader"], "traits").as_deref(),
        Some("LeaderTrait")
    );
    assert_eq!(
        trait_kind(&schemas["navyLeader"], "traits").as_deref(),
        Some("NavyLeaderTrait")
    );
    assert_eq!(trait_kind(&schemas["navyLeader"], "skill"), None);
    assert_eq!(humanize_id("captain_of_industry"), "Captain of industry");
    let pack = march_hoi4::Hoi4Pack::bundled().unwrap();
    let opts = trait_options(
        "navyLeader",
        "UnitLeaderTrait",
        pack.data(),
        Some(&game()),
        &[],
    );
    assert_eq!(trait_name(&opts, "seawolf"), "Sea Wolf");
    assert_eq!(trait_name(&opts, "unknown_one"), "Unknown one");
    // Without the game: nothing to offer (the picker takes typed names).
    assert!(trait_options("navyLeader", "UnitLeaderTrait", pack.data(), None, &[]).is_empty());
}

/// The mod's `trait` declarations become options of the role enums their
/// `kind` fits (packs/hoi4/data/overlay/characters.toml `declared`).
#[test]
fn mod_traits_follow_their_kind() {
    let pack = march_hoi4::Hoi4Pack::bundled().unwrap();
    let schemas = schemas();
    let decl = |name: &str| march_edit::DeclInfo {
        path: march_edit::DeclPath {
            file: "src/traits.march".into(),
            segments: vec![("trait".into(), name.into())],
        },
        keyword: "trait".into(),
        name: name.into(),
        span: march_diagnostics::Span {
            file: march_diagnostics::FileId(0),
            start: 0,
            end: 0,
        },
        generated_id: None,
        read_only: false,
    };
    let decls = [decl("IronWill"), decl("Steady"), decl("Salt")];
    let kinds = |name: &str| match name {
        "IronWill" => "countryLeader",
        "Steady" => "land",
        _ => "navy",
    };
    let mods = march_studio_character::view::mod_traits(&decls, &schemas, pack.data(), |d, f| {
        (f == "kind").then(|| kinds(&d.name).to_owned())
    });
    let of = |name: &str| -> Vec<String> {
        mods.iter()
            .filter(|m| m.name == name)
            .map(|m| m.kind.clone())
            .collect()
    };
    assert_eq!(of("IronWill"), ["LeaderTrait"]);
    assert_eq!(
        of("Steady"),
        [
            "UnitLeaderTrait",
            "CorpsCommanderTrait",
            "FieldMarshalTrait"
        ]
    );
    assert_eq!(of("Salt"), ["UnitLeaderTrait", "NavyLeaderTrait"]);
    // Offered to the roles they fit only.
    assert!(offered("corpsCommander", &mods).contains(&"Steady".to_owned()));
    assert!(!offered("navyLeader", &mods).contains(&"Steady".to_owned()));
    assert!(offered("navyLeader", &mods).contains(&"Salt".to_owned()));
    assert!(!offered("corpsCommander", &mods).contains(&"IronWill".to_owned()));
}
