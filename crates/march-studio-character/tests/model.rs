//! `model` of the character editor, against the HOI4 pack.

mod common;

use common::{EXAMPLE, path, read, schemas};
use march_studio_character::model::CharacterModel;
use march_studio_inspector::model::source::SourceError;

#[test]
fn reads_the_example_characters() {
    let m = read(EXAMPLE, "LeopoldIII");
    assert_eq!(m.keyword, "character");
    assert_eq!(m.id, "LeopoldIII");
    assert_eq!(m.text("name").as_deref(), Some("Leopold III"));
    assert_eq!(m.field("portrait"), Some("portrait_unknown"));
    assert_eq!(m.flag("recruitAtStart"), Some(true));
    assert_eq!(m.flag("promoteAtStart"), None);
    assert_eq!(m.for_target.as_deref(), Some("BEL"));
    let kinds: Vec<&str> = m.roles.iter().map(|r| r.keyword.as_str()).collect();
    assert_eq!(kinds, ["countryLeader", "corpsCommander"]);
    let leader = &m.roles[0];
    assert_eq!(leader.field("ideology"), Some("conservatism"));
    assert_eq!(leader.path.segments.last().unwrap().1, "");
    let general = &m.roles[1];
    assert_eq!(general.field("skill"), Some("3"));
    assert_eq!(general.list("traits"), ["career_officer", "organizer"]);

    let adv = read(EXAMPLE, "PaulVanZeeland");
    let a = adv.roles_of("advisor").next().unwrap();
    assert_eq!(a.field("slot"), Some("politicalAdvisor"));
    assert_eq!(
        a.clauses.get("available").map(String::as_str),
        Some("stability > 30%")
    );
    assert_eq!(read(EXAMPLE, "EmileMuselier").for_target, None);
}

#[test]
fn second_role_of_a_kind_gets_a_numbered_path() {
    let text = "character A for BEL {\n    name = \"A\"\n    advisor {\n        slot = theorist\n    }\n    advisor {\n        slot = armyChief\n    }\n}\n";
    let m = read(text, "A");
    let segs: Vec<&str> = m
        .roles
        .iter()
        .map(|r| r.path.segments[1].1.as_str())
        .collect();
    assert_eq!(segs, ["", "#2"]);
    assert_eq!(m.roles[1].field("slot"), Some("armyChief"));
}

#[test]
fn missing_and_broken() {
    assert_eq!(
        CharacterModel::read(EXAMPLE, &path("Nobody"), &schemas()),
        Err(SourceError::NotFound)
    );
    assert!(matches!(
        CharacterModel::read("character A {\n name = \n}", &path("A"), &schemas()),
        Err(SourceError::Broken(_))
    ));
}
