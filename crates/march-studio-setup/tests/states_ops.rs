//! Studio part 5: what the States mode writes. A move puts a province in
//! the target's list (`provinces += […]` of a game state's setup,
//! `provinces = […]` of a new state) and takes it out of every other; a
//! province moved back to its game state leaves no mention. New states copy
//! owner, cores, category and infrastructure from the state that gave most
//! of their provinces.

use march_edit::EditOp;
use march_map::{Map, MapInput, ProvinceDef, ProvinceKind, RgbImage, State};
use march_studio_inspector::model::state_setup::{SetupWorld, Write};
use march_studio_setup::states::{self, Target};
use std::path::Path;

const F: &str = "src/map.march";
/// The building that is a state's infrastructure in this map's data (the
/// Studio is told by the game's pack info).
const INFRA: Option<&str> = Some("infrastructure");

/// ```text
/// 1 2 3 | 4 5 | 6     land; 8 lake under 1, 7 sea below the rest
/// state 10 "Flanders" = {1, 2, 3, 8} BEL, 11 "Wallonia" = {4, 5} BEL,
/// state 12 "Holland" = {6} HOL
/// ```
fn map() -> Map {
    let ids = [1u32, 2, 3, 4, 5, 6];
    let color = |id: u32| [id as u8 * 20, 7, 9];
    let mut pixels = Vec::new();
    for _ in 0..2 {
        for id in ids {
            pixels.extend([color(id); 2]);
        }
    }
    pixels.extend([color(8); 2]);
    pixels.extend([color(7); 10]);
    let def = |id: u32, kind| ProvinceDef {
        id,
        color: color(id),
        kind,
        coastal: None,
        terrain: "plains".into(),
        continent: 1,
    };
    let state = |id, name: &str, provinces: &[u32], owner: &str| State {
        id,
        key: format!("STATE_{id}"),
        name: name.into(),
        provinces: provinces.to_vec(),
        owner: Some(owner.into()),
        cores: vec![owner.into()],
        manpower: 1000,
        category: Some("city".into()),
        buildings: [
            ("infrastructure".to_string(), 3),
            ("arms_factory".into(), 2),
        ]
        .into_iter()
        .collect(),
        ..State::default()
    };
    let mut provinces: Vec<ProvinceDef> =
        ids.iter().map(|&id| def(id, ProvinceKind::Land)).collect();
    provinces.push(def(7, ProvinceKind::Sea));
    provinces.push(def(8, ProvinceKind::Lake));
    Map::build(MapInput {
        image: RgbImage {
            width: 12,
            height: 3,
            pixels,
        },
        provinces,
        states: vec![
            state(10, "Flanders", &[1, 2, 3, 8], "BEL"),
            state(11, "Wallonia", &[4, 5], "BEL"),
            state(12, "Holland", &[6], "HOL"),
        ],
        ..MapInput::default()
    })
}

fn world(text: &str, map: &Map) -> SetupWorld {
    SetupWorld::build([(Path::new(F), text)], Some(map), None)
}

/// The text after writing `w` into `text` (the only file).
fn written(text: &str, w: &Write, world: &SetupWorld, map: &Map) -> String {
    let ops = w.ops(
        &world.setups,
        &|p| (p == Path::new(F)).then(|| text.to_owned()),
        &|s| map.state(s).map(|s| s.name.clone()),
    );
    let mut out = text.to_owned();
    for op in ops {
        match op {
            EditOp::ReplaceText {
                start, end, text, ..
            } => out.replace_range(start as usize..end as usize, &text),
            other => panic!("unexpected {other:?}"),
        }
    }
    let (_, diags) = march_syntax::parse(march_diagnostics::FileId(0), &out);
    assert!(diags.is_empty(), "{out}\n{diags:?}");
    out
}

#[test]
fn move_to_game_state_writes_plus_eq() {
    let map = map();
    let text = "// The map.\n";
    let w = world(text, &map);
    let moved = states::move_provinces(&w, &map, &[3, 2], &Target::Game(11));
    assert!(moved.refused.is_empty());
    let out = written(text, &moved.write, &w, &map);
    assert_eq!(
        out,
        "// The map.\n\nsetup State(11) { // Wallonia\n    provinces += [Province(3), Province(2)]\n}\n"
    );
    // A second move adds to the same list.
    let w2 = world(&out, &map);
    let moved = states::move_provinces(&w2, &map, &[1], &Target::Game(11));
    assert!(moved.refused.contains(&1), "the last province of Flanders");
    let moved = states::move_provinces(&w2, &map, &[6], &Target::Game(11));
    assert!(moved.refused.contains(&6), "the only province of Holland");
    let w3 = world(&out, &map);
    let back = states::move_provinces(&w3, &map, &[5], &Target::Game(10));
    let out = written(&out, &back.write, &w3, &map);
    assert!(
        out.contains("setup State(10) { // Flanders\n    provinces += [Province(5)]\n}"),
        "{out}"
    );
}

#[test]
fn move_back_home_removes_every_mention() {
    let map = map();
    let text = "setup State(11) {\n    provinces += [Province(3)]\n    owner = HOL\n}\n\n\
        setup State(10) {\n    provinces -= [Province(3)]\n}\n\n\
        state Kempen {\n    name = \"Kempen\"\n    provinces = [Province(3), Province(2)]\n}\n";
    let w = world(text, &map);
    let moved = states::move_provinces(&w, &map, &[3], &Target::Game(10));
    let out = written(text, &moved.write, &w, &map);
    assert_eq!(
        out,
        "setup State(11) {\n    owner = HOL\n}\n\n\
         state Kempen {\n    name = \"Kempen\"\n    provinces = [Province(2)]\n}\n"
    );
    // Moving the last one home too: the new state keeps its declaration
    // (an error to fix, or "Merge into…").
    let w = world(&out, &map);
    let moved = states::move_provinces(&w, &map, &[2], &Target::Game(10));
    let out = written(&out, &moved.write, &w, &map);
    assert_eq!(
        out,
        "setup State(11) {\n    owner = HOL\n}\n\nstate Kempen {\n    name = \"Kempen\"\n}\n"
    );
}

/// A victory point written for a province goes with it: the state it
/// leaves no longer mentions it.
#[test]
fn written_victory_points_follow_the_province() {
    let map = map();
    let text = "state Kempen {\n    name = \"Kempen\"\n    provinces = [Province(3), Province(2)]\n    \
        victoryPoints {\n        Province(3) = 20\n    }\n}\n";
    let w = world(text, &map);
    let moved = states::move_provinces(&w, &map, &[3], &Target::Game(11));
    let out = written(text, &moved.write, &w, &map);
    assert_eq!(
        out,
        "state Kempen {\n    name = \"Kempen\"\n    provinces = [Province(2)]\n}\n\n\
         setup State(11) { // Wallonia\n    provinces += [Province(3)]\n    \
         victoryPoints {\n        Province(3) = 20\n    }\n}\n"
    );
    // Home again: the value goes with it into Flanders' setup (the game has
    // no victory point there), Wallonia's setup is gone.
    let w = world(&out, &map);
    let moved = states::move_provinces(&w, &map, &[3], &Target::Game(10));
    let out = written(&out, &moved.write, &w, &map);
    assert_eq!(
        out,
        "state Kempen {\n    name = \"Kempen\"\n    provinces = [Province(2)]\n}\n\n\
         setup State(10) { // Flanders\n    victoryPoints {\n        Province(3) = 20\n    }\n}\n"
    );
}

#[test]
fn move_between_new_states() {
    let map = map();
    let text = "state Kempen {\n    provinces = [Province(2), Province(3)]\n}\n\n\
        state Limburg {\n    provinces = [Province(1)]\n}\n";
    let w = world(text, &map);
    let moved = states::move_provinces(&w, &map, &[3], &Target::New("Limburg".into()));
    let out = written(text, &moved.write, &w, &map);
    assert_eq!(
        out,
        "state Kempen {\n    provinces = [Province(2)]\n}\n\n\
         state Limburg {\n    provinces = [Province(1), Province(3)]\n}\n"
    );
    // Sea provinces are not moved.
    let moved = states::move_provinces(&w, &map, &[7], &Target::New("Limburg".into()));
    assert_eq!(moved.refused, vec![7]);
    assert!(moved.write.is_empty());
}

#[test]
fn new_state_copies_from_main_donor() {
    let map = map();
    let text = "setup State(10) {\n    owner = HOL\n    cores += [HOL]\n}\n";
    let w = world(text, &map);
    // Two provinces from Flanders (as the mod starts it: HOL's), one from
    // Wallonia: Flanders is the donor.
    let (ident, moved) = states::new_state(&w, &map, "de kempen", &[2, 3, 4], INFRA);
    assert_eq!(ident, "DeKempen");
    assert!(moved.refused.is_empty());
    let out = written(text, &moved.write, &w, &map);
    assert_eq!(
        out,
        "setup State(10) {\n    owner = HOL\n    cores += [HOL]\n}\n\n\
         state DeKempen {\n    name = \"de kempen\"\n    provinces = [Province(2), Province(3), Province(4)]\n    owner = HOL\n    cores += [BEL, HOL]\n    category = city\n    buildings {\n        infrastructure = 3\n    }\n}\n"
    );
    // No manpower, factories or resources are copied.
    assert!(!out.contains("manpower") && !out.contains("arms_factory"));
    // The name is made unique.
    let w = world(&out, &map);
    let (ident, _) = states::new_state(&w, &map, "De Kempen", &[1], INFRA);
    assert_eq!(ident, "DeKempen2");
}

/// Without an infrastructure building named (a game without one), a new
/// state copies no building.
#[test]
fn new_state_copies_no_building_without_an_infrastructure() {
    let map = map();
    let w = world("", &map);
    let (_, moved) = states::new_state(&w, &map, "Kempen", &[2], None);
    let out = written("", &moved.write, &w, &map);
    assert!(out.contains("owner = BEL"), "{out}");
    assert!(!out.contains("buildings"), "{out}");
}

#[test]
fn merge_new_state_removes_declaration() {
    let map = map();
    let text = "// head\n\nstate Kempen {\n    name = \"Kempen\"\n    provinces = [Province(3), Province(4)]\n    owner = BEL\n}\n";
    let w = world(text, &map);
    let write = states::merge_into(&w, &map, "Kempen", &Target::Game(10));
    let out = written(text, &write, &w, &map);
    assert_eq!(
        out,
        "// head\n\nsetup State(10) { // Flanders\n    provinces += [Province(4)]\n}\n"
    );
}

#[test]
fn terrain_set_and_reset() {
    let map = map();
    let text = "";
    let w = world(text, &map);
    let write = states::set_terrain(&w, &map, 4, Some("forest"));
    let out = written(text, &write, &w, &map);
    assert_eq!(out, "province Province(4) {\n    terrain = forest\n}\n");
    let w = world(&out, &map);
    assert_eq!(w.setups.terrain(4), Some("forest"));
    let write = states::set_terrain(&w, &map, 4, Some("hills"));
    let out2 = written(&out, &write, &w, &map);
    assert_eq!(out2, "province Province(4) {\n    terrain = hills\n}\n");
    // The game's terrain: nothing written.
    let write = states::set_terrain(&w, &map, 4, Some("plains"));
    assert_eq!(written(&out, &write, &w, &map), "");
    let write = states::set_terrain(&w, &map, 4, None);
    assert_eq!(written(&out, &write, &w, &map), "");
}

/// A new state named by its number is still written in its declaration,
/// never as `setup State(n)` (E1398).
#[test]
fn moves_into_a_new_state_by_number_use_its_list() {
    let map = map();
    let text = "state Kempen {\n    provinces = [Province(2)]\n}\n";
    let w = world(text, &map);
    let id = w.new_state_id("Kempen").unwrap();
    let moved = states::move_provinces(&w, &map, &[1], &Target::Game(id));
    let out = written(text, &moved.write, &w, &map);
    assert_eq!(
        out,
        "state Kempen {\n    provinces = [Province(2), Province(1)]\n}\n"
    );
}

/// Merging into a new state named by its number: the same.
#[test]
fn merge_into_a_new_state_by_number_uses_its_list() {
    let map = map();
    let text = "state Kempen {\n    provinces = [Province(2)]\n}\n\n\
        state Limburg {\n    provinces = [Province(1)]\n}\n";
    let w = world(text, &map);
    let id = w.new_state_id("Kempen").unwrap();
    let write = states::merge_into(&w, &map, "Limburg", &Target::Game(id));
    let out = written(text, &write, &w, &map);
    assert!(!out.contains("setup State("), "{out}");
    assert!(
        out.contains("provinces = [Province(2), Province(1)]"),
        "{out}"
    );
}

/// A name with quotes and backslashes is written as a MARCH string once,
/// read back as typed, and left as it is by later writes.
#[test]
fn names_with_quotes_and_backslashes_round_trip() {
    let map = map();
    let name = r#"Gent "Oost" \ Zuid"#;
    let (ident, moved) = states::new_state(&world("", &map), &map, name, &[2], INFRA);
    let out = written("", &moved.write, &world("", &map), &map);
    assert!(
        out.contains(r#"    name = "Gent \"Oost\" \\ Zuid""#),
        "{out}"
    );
    let w = world(&out, &map);
    let s = w.setups.new_state(&ident).unwrap();
    assert_eq!(s.name.as_deref(), Some(name), "read back as typed");
    // A later write of the declaration (a move) leaves the name alone.
    let moved = states::move_provinces(&w, &map, &[1], &Target::New(ident.clone()));
    let out2 = written(&out, &moved.write, &w, &map);
    assert!(
        out2.contains(r#"    name = "Gent \"Oost\" \\ Zuid""#),
        "{out2}"
    );
    // The card writing the same name again: nothing changes.
    let w2 = world(&out2, &map);
    let mut d = w2.setups.new_state(&ident).unwrap().decl();
    d.name = Some(name.to_owned());
    let mut write = Write::default();
    write.new_states.insert(ident.clone(), Some(d));
    assert_eq!(written(&out2, &write, &w2, &map), out2);
}

/// A list written one item per line keeps that layout and its comments:
/// only the items moved are added or taken out.
#[test]
fn multi_line_lists_keep_their_layout_and_comments() {
    let map = map();
    let text = "state Kempen {\n    name = \"Kempen\"\n    provinces = [\n        Province(2), // Turnhout\n        // the east\n        Province(3),\n    ]\n}\n\n\
        setup State(11) {\n    provinces += [\n        Province(1) // Mol\n    ]\n}\n";
    let w = world(text, &map);
    // 3 leaves Kempen (its line goes, the comment above stays); 6 can't
    // move (Holland's last); 4 into Kempen gets a line of its own.
    let moved = states::move_provinces(&w, &map, &[4], &Target::New("Kempen".into()));
    let out = written(text, &moved.write, &w, &map);
    assert_eq!(
        out,
        "state Kempen {\n    name = \"Kempen\"\n    provinces = [\n        Province(2), // Turnhout\n        // the east\n        Province(3),\n        Province(4),\n    ]\n}\n\n\
         setup State(11) {\n    provinces += [\n        Province(1) // Mol\n    ]\n}\n"
    );
    let w = world(&out, &map);
    let moved = states::move_provinces(&w, &map, &[3], &Target::Game(11));
    let out = written(&out, &moved.write, &w, &map);
    assert_eq!(
        out,
        "state Kempen {\n    name = \"Kempen\"\n    provinces = [\n        Province(2), // Turnhout\n        // the east\n        Province(4),\n    ]\n}\n\n\
         setup State(11) {\n    provinces += [\n        Province(1), // Mol\n        Province(3)\n    ]\n}\n"
    );
    // The last item of a list without a trailing comma goes: the one
    // before loses its comma.
    let w = world(&out, &map);
    let moved = states::move_provinces(&w, &map, &[3], &Target::New("Kempen".into()));
    let out = written(&out, &moved.write, &w, &map);
    assert!(
        out.contains("    provinces += [\n        Province(1) // Mol\n    ]\n"),
        "{out}"
    );
    assert!(
        out.contains("        Province(4),\n        Province(3),\n    ]"),
        "{out}"
    );
}

/// One-line lists stay on one line, comments inside them kept.
#[test]
fn one_line_lists_keep_their_comments() {
    let map = map();
    let text = "state Kempen {\n    provinces = [Province(2) /* Turnhout */, Province(3)]\n}\n";
    let w = world(text, &map);
    let moved = states::move_provinces(&w, &map, &[3], &Target::Game(10));
    let out = written(text, &moved.write, &w, &map);
    assert_eq!(
        out,
        "state Kempen {\n    provinces = [Province(2) /* Turnhout */]\n}\n"
    );
    let w = world(&out, &map);
    let moved = states::move_provinces(&w, &map, &[4], &Target::New("Kempen".into()));
    let out = written(&out, &moved.write, &w, &map);
    assert_eq!(
        out,
        "state Kempen {\n    provinces = [Province(2) /* Turnhout */, Province(4)]\n}\n"
    );
}

/// Two declarations of one state in a file: only the first (the one read
/// as the state's) is written.
#[test]
fn duplicate_declarations_only_the_first_is_written() {
    let map = map();
    let text = "setup State(11) {\n    owner = HOL\n}\n\nsetup State(11) {\n    owner = GER\n}\n\n\
        state Kempen {\n    provinces = [Province(2)]\n}\n\nstate Kempen {\n    provinces = [Province(1)]\n}\n\n\
        province Province(4) {\n    terrain = forest\n}\n\nprovince Province(4) {\n    terrain = hills\n}\n";
    let w = world(text, &map);
    assert_eq!(w.setups.states[&11].changes.owner.as_deref(), Some("HOL"));
    let moved = states::move_provinces(&w, &map, &[3], &Target::Game(11));
    let out = written(text, &moved.write, &w, &map);
    assert!(
        out.contains("setup State(11) {\n    owner = HOL\n    provinces += [Province(3)]\n}\n\nsetup State(11) {\n    owner = GER\n}\n"),
        "{out}"
    );
    let moved = states::move_provinces(&w, &map, &[3], &Target::New("Kempen".into()));
    let out = written(text, &moved.write, &w, &map);
    assert!(
        out.contains("state Kempen {\n    provinces = [Province(2), Province(3)]\n}\n\nstate Kempen {\n    provinces = [Province(1)]\n}\n"),
        "{out}"
    );
    let write = states::set_terrain(&w, &map, 4, Some("jungle"));
    let out = written(text, &write, &w, &map);
    assert!(
        out.contains("terrain = jungle\n}\n\nprovince Province(4) {\n    terrain = hills\n}\n"),
        "{out}"
    );
}

/// Merging a new state away takes its attributes with it.
#[test]
fn merge_removes_the_declarations_attributes() {
    let map = map();
    let text = "// head\n\n@deprecated(\"old\")\n@debugOnly\nstate Kempen {\n    provinces = [Province(3)]\n}\n\n// tail\n";
    let w = world(text, &map);
    let write = states::merge_into(&w, &map, "Kempen", &Target::Game(10));
    let out = written(text, &write, &w, &map);
    assert_eq!(out, "// head\n\n// tail\n");
}

/// A new state of only lakes is an error (E1393): it is refused, nothing
/// written. With a land province the lake goes along. A lake is never the
/// province a game state keeps.
#[test]
fn new_state_of_only_lakes_is_refused() {
    let map = map();
    let w = world("", &map);
    let (_, moved) = states::new_state(&w, &map, "Meer", &[8], INFRA);
    assert!(moved.write.is_empty());
    assert_eq!(moved.refused, vec![8]);
    let (_, moved) = states::new_state(&w, &map, "Meer", &[8, 2], INFRA);
    assert!(moved.refused.is_empty());
    let out = written("", &moved.write, &w, &map);
    assert!(
        out.contains("provinces = [Province(8), Province(2)]"),
        "{out}"
    );
    // Flanders' land goes but for one; its lake doesn't count.
    let moved = states::move_provinces(&w, &map, &[1, 2, 3, 8], &Target::Game(11));
    assert_eq!(moved.refused, vec![3]);
}

/// Province buildings, and victory points and province buildings in `at`
/// / `withDlc` sections, go with their province (E1324: no state keeps
/// entries for a province it lost), and come back with it.
#[test]
fn moved_province_takes_its_buildings_and_section_entries() {
    let map = map();
    let text = "setup State(10) {\n    owner = HOL\n    provinceBuildings Province(2) { naval_base = 3 }\n    \
        at 1939.1.1 {\n        victoryPoints {\n            Province(2) = 5\n            Province(1) = 2\n        }\n    }\n    \
        withDlc \"Arms Against Tyranny\" {\n        provinceBuildings Province(2) {\n            bunker = 1\n        }\n    }\n}\n";
    let w = world(text, &map);
    let moved = states::move_provinces(&w, &map, &[2], &Target::Game(11));
    let out = written(text, &moved.write, &w, &map);
    assert_eq!(
        out,
        "setup State(10) {\n    owner = HOL\n    at 1939.1.1 {\n        victoryPoints {\n            Province(1) = 2\n        }\n    }\n}\n\n\
         setup State(11) { // Wallonia\n    provinces += [Province(2)]\n    provinceBuildings Province(2) { naval_base = 3 }\n    \
         at 1939.1.1 {\n        victoryPoints {\n            Province(2) = 5\n        }\n    }\n    \
         withDlc \"Arms Against Tyranny\" {\n        provinceBuildings Province(2) {\n            bunker = 1\n        }\n    }\n}\n"
    );
    // Home again: back into Flanders' setup (into its `at` section), and
    // Wallonia's setup, now empty, goes.
    let w = world(&out, &map);
    let moved = states::move_provinces(&w, &map, &[2], &Target::Game(10));
    let back = written(&out, &moved.write, &w, &map);
    assert_eq!(
        back,
        "setup State(10) {\n    owner = HOL\n    at 1939.1.1 {\n        victoryPoints {\n            Province(1) = 2\n            Province(2) = 5\n        }\n    }\n    \
         provinceBuildings Province(2) { naval_base = 3 }\n    \
         withDlc \"Arms Against Tyranny\" {\n        provinceBuildings Province(2) {\n            bunker = 1\n        }\n    }\n}\n"
    );
}

/// The same out of a new state, into a new state; a section left empty
/// goes.
#[test]
fn new_states_pass_their_section_entries_on() {
    let map = map();
    let text = "state Kempen {\n    name = \"Kempen\"\n    provinces = [Province(2), Province(3)]\n    \
        at 1939.1.1 { victoryPoints { Province(2) = 5 } }\n}\n\n\
        state Limburg {\n    name = \"Limburg\"\n    provinces = [Province(1)]\n}\n";
    let w = world(text, &map);
    let moved = states::move_provinces(&w, &map, &[2], &Target::New("Limburg".into()));
    let out = written(text, &moved.write, &w, &map);
    assert_eq!(
        out,
        "state Kempen {\n    name = \"Kempen\"\n    provinces = [Province(3)]\n}\n\n\
         state Limburg {\n    name = \"Limburg\"\n    provinces = [Province(1), Province(2)]\n    \
         at 1939.1.1 {\n        victoryPoints {\n            Province(2) = 5\n        }\n    }\n}\n"
    );
    // Merging Limburg into Kempen carries them back.
    let w = world(&out, &map);
    let write = states::merge_into(&w, &map, "Limburg", &Target::New("Kempen".into()));
    let out = written(&out, &write, &w, &map);
    assert_eq!(
        out,
        "state Kempen {\n    name = \"Kempen\"\n    provinces = [Province(3), Province(1), Province(2)]\n    \
         at 1939.1.1 {\n        victoryPoints {\n            Province(2) = 5\n        }\n    }\n}\n"
    );
}
