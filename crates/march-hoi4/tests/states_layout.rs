//! Studio part 5: one state layout per build and its checks (E1390–E1396,
//! W1390, W1391), on a small hand-made map:
//!
//! ```text
//! state 1: 1 2 3      state 2: 4 5 6 (6 a lake)      7 sea
//! 8 a lake in no state
//! touching: 1-2 2-3 3-4 4-5 5-6, 3-7, 6-8
//! ```

mod states_common;

use march_hoi4::states_layout::{MapFacts, StateLayout, resolve};
use march_map::ProvinceKind;
use states_common::*;
use std::collections::{BTreeMap, BTreeSet};

fn map() -> MapFacts {
    let kinds = (1..=8)
        .map(|p| {
            let k = match p {
                6 | 8 => ProvinceKind::Lake,
                7 => ProvinceKind::Sea,
                _ => ProvinceKind::Land,
            };
            (p, k)
        })
        .collect();
    let mut neighbours: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    for (a, b) in [(1, 2), (2, 3), (3, 4), (4, 5), (5, 6), (3, 7), (6, 8)] {
        neighbours.entry(a).or_default().push(b);
        neighbours.entry(b).or_default().push(a);
    }
    MapFacts {
        kinds,
        states: [(1, vec![1, 2, 3]), (2, vec![4, 5, 6])].into(),
        neighbours,
        ..MapFacts::default()
    }
}

fn game() -> march_gamepack::GameData {
    game_with(
        &[(1, &[1, 2, 3]), (2, &[4, 5, 6])],
        &[
            (1, false),
            (2, false),
            (3, false),
            (4, false),
            (5, false),
            (6, true),
            (8, true),
        ],
    )
}

/// Checks `src` (clean) and resolves the layout of its declarations.
fn layout_with(src: &str, game: march_gamepack::GameData) -> (StateLayout, Vec<String>) {
    let checked = check(&[("map", src)], game);
    clean(&checked.diagnostics);
    let decls: Vec<&march_ir::ir::IrDecl> = checked.decls.iter().map(|(d, _)| d).collect();
    let (layout, diags) = resolve(&map(), &decls);
    let codes = diags.iter().map(|d| d.code.to_string()).collect();
    (layout, codes)
}

fn layout(src: &str) -> (StateLayout, Vec<String>) {
    layout_with(src, game())
}

fn new_state(name: &str, provinces: &[u32], extra: &str) -> String {
    let list: Vec<String> = provinces.iter().map(|p| format!("Province({p})")).collect();
    format!(
        "state {name} {{\n    name = \"{name}\"\n    provinces = [{}]\n{extra}}}\n",
        list.join(", ")
    )
}

fn full(name: &str, provinces: &[u32]) -> String {
    new_state(
        name,
        provinces,
        "    category = rural\n    owner = BEL\n    cores += [BEL]\n",
    )
}

#[test]
fn resolve_moves_and_records_from() {
    let (l, codes) = layout(&full("Kempen", &[3, 4]));
    assert!(codes.is_empty(), "{codes:?}");
    assert_eq!(l.new_states.len(), 1);
    assert_eq!(l.new_states[0].id, 3);
    assert_eq!(l.new_states[0].provinces, [3, 4]);
    assert_eq!(l.moved, [(3, 1, 3), (4, 2, 3)]);
    assert_eq!(l.changed, BTreeSet::from([1, 2]));
    assert_eq!(l.state_of[&3], 3);
    assert_eq!(l.provinces_of(&map(), 1), [1, 2]);
    assert_eq!(l.provinces_of(&map(), 2), [5, 6]);
    assert_eq!(l.main_donor(3), Some(1));
}

#[test]
fn minus_here_plus_there_moves() {
    let (l, codes) = layout(
        "setup State(1) { provinces -= [Province(3)] }\nsetup State(2) { provinces += [Province(3)] }\n",
    );
    assert!(codes.is_empty(), "{codes:?}");
    assert_eq!(l.moved, [(3, 1, 2)]);
    assert_eq!(l.provinces_of(&map(), 2), [4, 5, 6, 3]);
    assert_eq!(l.provinces_of(&map(), 1), [1, 2]);
}

#[test]
fn back_home_changes_nothing() {
    let (l, codes) = layout("setup State(1) { provinces += [Province(1)] }\n");
    assert!(codes.is_empty(), "{codes:?}");
    assert!(l.is_empty(), "{l:#?}");
    assert!(l.moved.is_empty());
}

#[test]
fn lake_in_state_is_fine() {
    let (l, codes) = layout("setup State(1) { provinces += [Province(6)] }\n");
    // No error; the lake does not touch state 1 (W1390 only).
    assert_eq!(codes, ["W1390"]);
    assert_eq!(l.state_of[&6], 1);
    assert_eq!(l.changed, BTreeSet::from([1, 2]));
}

#[test]
fn province_in_two_states_is_e1390() {
    let src = full("Kempen", &[1]) + &full("Limburg", &[1, 2]);
    let (_, codes) = layout(&src);
    assert!(codes.contains(&"E1390".to_string()), "{codes:?}");
}

#[test]
fn province_in_new_state_and_plus_is_e1390() {
    let src = full("Kempen", &[3]) + "setup State(2) { provinces += [Province(3)] }\n";
    let (_, codes) = layout(&src);
    assert!(codes.contains(&"E1390".to_string()), "{codes:?}");
}

#[test]
fn province_left_in_no_state_is_e1391() {
    let (_, codes) = layout("setup State(1) { provinces -= [Province(3)] }\n");
    assert_eq!(codes, ["E1391"]);
}

#[test]
fn lake_left_in_no_state_is_fine() {
    let (l, codes) = layout("setup State(2) { provinces -= [Province(6)] }\n");
    assert!(codes.is_empty(), "{codes:?}");
    assert!(!l.state_of.contains_key(&6));
}

#[test]
fn game_state_emptied_is_e1392() {
    let (_, codes) = layout(&full("Kempen", &[4, 5, 6]));
    assert!(codes.contains(&"E1392".to_string()), "{codes:?}");
}

/// A state of only lakes has nothing the game can use (no land to build
/// on or to move into); the game has none.
#[test]
fn game_state_left_with_only_lakes_is_e1392() {
    let (_, codes) = layout(&full("Kempen", &[4, 5]));
    assert_eq!(codes, ["E1392"]);
}

#[test]
fn new_state_of_only_lakes_is_e1393() {
    let (_, codes) = layout(&full("Kempen", &[6, 8]));
    assert_eq!(codes, ["E1393"]);
}

#[test]
fn new_state_without_provinces_is_e1393() {
    let src = "state Kempen {\n    name = \"Kempen\"\n    category = rural\n    owner = BEL\n}\n";
    let (_, codes) = layout(src);
    assert_eq!(codes, ["E1393"]);
}

#[test]
fn sea_province_in_state_is_e1394() {
    // Without province objects the checker takes any number; the map knows
    // 7 is sea.
    let game = game_with(&[(1, &[1, 2, 3]), (2, &[4, 5, 6])], &[]);
    let (_, codes) = layout_with(&full("Kempen", &[7]), game);
    assert!(codes.contains(&"E1394".to_string()), "{codes:?}");
}

#[test]
fn new_state_without_category_is_e1395() {
    let (_, codes) = layout(&new_state("Kempen", &[3], "    owner = BEL\n"));
    assert_eq!(codes, ["E1395"]);
}

#[test]
fn terrain_twice_is_e1396() {
    let src =
        "province Province(1) { terrain = forest }\nprovince Province(1) { terrain = hills }\n";
    let checked = check(&[("map", src)], game());
    let decls: Vec<&march_ir::ir::IrDecl> = checked.decls.iter().map(|(d, _)| d).collect();
    let (l, diags) = resolve(&map(), &decls);
    // The checker may already call the second a duplicate; either way the
    // layout keeps the first and flags the second.
    let all: Vec<&str> = codes(&checked.diagnostics)
        .into_iter()
        .chain(codes(&diags))
        .collect();
    assert!(all.contains(&"E1396") || all.contains(&"E0701"), "{all:?}");
    assert_eq!(l.terrain.get(&1).map(String::as_str), Some("forest"));
}

#[test]
fn provinces_not_touching_is_w1390() {
    let (_, codes) = layout(&full("Kempen", &[1, 5]));
    assert!(codes.contains(&"W1390".to_string()), "{codes:?}");
    assert!(!codes.iter().any(|c| c.starts_with('E')), "{codes:?}");
}

#[test]
fn new_state_without_owner_is_w1391() {
    let (_, codes) = layout(&new_state("Kempen", &[3], "    category = rural\n"));
    assert_eq!(codes, ["W1391"]);
}

#[test]
fn terrain_is_recorded() {
    let (l, codes) = layout("province Province(2) { terrain = forest }\n");
    assert!(codes.is_empty(), "{codes:?}");
    assert_eq!(l.terrain.get(&2).map(String::as_str), Some("forest"));
    assert!(l.moved.is_empty() && l.changed.is_empty());
}

#[test]
fn the_build_checks_the_layout_on_its_game_files() {
    let install = fake_install("check-all");
    let src = "state Kempen {\n    name = \"Kempen\"\n    provinces = [Province(516), Province(3576), Province(6446), Province(6560)]\n    category = rural\n    owner = BEL\n}\n";
    let built = build(src, fake_game(), Some(&install));
    assert!(
        codes(&built.diagnostics).contains(&"E1392"),
        "{:#?}",
        built.diagnostics
    );
}

#[test]
fn stateless_lake_joins_a_state() {
    let (l, codes) = layout("setup State(2) { provinces += [Province(8)] }\n");
    assert!(codes.is_empty(), "{codes:?}");
    assert_eq!(l.provinces_of(&map(), 2), [4, 5, 6, 8]);
    assert!(l.changed.contains(&2));
}

/// Resolves `src` (checked clean against `game`) on `map`; the
/// diagnostics' codes and messages.
fn resolve_on(
    map: &MapFacts,
    src: &str,
    game: march_gamepack::GameData,
) -> (StateLayout, Vec<(String, String)>) {
    let checked = check(&[("map", src)], game);
    clean(&checked.diagnostics);
    let decls: Vec<&march_ir::ir::IrDecl> = checked.decls.iter().map(|(d, _)| d).collect();
    let (layout, diags) = resolve(map, &decls);
    let out = diags
        .iter()
        .map(|d| (d.code.to_string(), d.message.clone()))
        .collect();
    (layout, out)
}

#[test]
fn minus_of_a_province_the_state_does_not_hold_is_w1392() {
    let (l, diags) = resolve_on(
        &map(),
        "setup State(1) { provinces -= [Province(4)] }\n",
        game(),
    );
    assert_eq!(diags.len(), 1, "{diags:?}");
    assert_eq!(diags[0].0, "W1392");
    assert!(diags[0].1.contains("state 2"), "{diags:?}");
    assert_eq!(l.state_of[&4], 2);
    assert!(l.is_empty(), "{l:#?}");
}

#[test]
fn minus_of_a_lake_in_no_state_is_w1392() {
    let (_, diags) = resolve_on(
        &map(),
        "setup State(2) { provinces -= [Province(8)] }\n",
        game(),
    );
    assert_eq!(diags.len(), 1, "{diags:?}");
    assert_eq!(diags[0].0, "W1392");
    assert!(diags[0].1.contains("no state"), "{diags:?}");
}

#[test]
fn minus_in_a_new_state_is_e1399() {
    let src = new_state(
        "Kempen",
        &[3],
        "    provinces -= [Province(2)]\n    category = rural\n    owner = BEL\n",
    );
    let (_, codes) = layout(&src);
    assert_eq!(codes, ["E1399"]);
}

#[test]
fn new_state_without_name_is_w1393() {
    let src =
        "state Kempen {\n    provinces = [Province(3)]\n    category = rural\n    owner = BEL\n}\n";
    let (_, codes) = layout(src);
    assert_eq!(codes, ["W1393"]);
}

/// [`map`] with province 9, an island of state 1 touching nothing.
fn island_map() -> MapFacts {
    let mut m = map();
    m.kinds.insert(9, ProvinceKind::Land);
    m.states.get_mut(&1).unwrap().push(9);
    m
}

fn island_game() -> march_gamepack::GameData {
    game_with(
        &[(1, &[1, 2, 3, 9]), (2, &[4, 5, 6])],
        &[
            (1, false),
            (2, false),
            (3, false),
            (4, false),
            (5, false),
            (6, true),
            (8, true),
            (9, false),
        ],
    )
}

#[test]
fn a_state_the_game_already_splits_is_not_w1390() {
    let (_, diags) = resolve_on(
        &island_map(),
        "setup State(1) { provinces -= [Province(3)] }\nsetup State(2) { provinces += [Province(3)] }\n",
        island_game(),
    );
    assert!(diags.is_empty(), "{diags:?}");
}

#[test]
fn splitting_a_split_state_further_is_w1390() {
    let (_, diags) = resolve_on(&island_map(), &full("Kempen", &[2]), island_game());
    let codes: Vec<&str> = diags.iter().map(|d| d.0.as_str()).collect();
    assert_eq!(codes, ["W1390"], "{diags:?}");
    assert!(diags[0].1.contains("state 1"), "{diags:?}");
}

/// [`map`] knowing which terrain is water.
fn terrain_map() -> MapFacts {
    let mut m = map();
    m.water_terrain = ["ocean".to_string(), "lakes".to_string()].into();
    m
}

#[test]
fn water_terrain_on_land_is_e1340() {
    let (_, diags) = resolve_on(
        &terrain_map(),
        "province Province(1) { terrain = lakes }\n",
        game(),
    );
    let codes: Vec<&str> = diags.iter().map(|d| d.0.as_str()).collect();
    assert_eq!(codes, ["E1323"], "{diags:?}");
}

#[test]
fn land_terrain_on_a_lake_is_e1340() {
    let (_, diags) = resolve_on(
        &terrain_map(),
        "province Province(6) { terrain = forest }\n",
        game(),
    );
    let codes: Vec<&str> = diags.iter().map(|d| d.0.as_str()).collect();
    assert_eq!(codes, ["E1323"], "{diags:?}");
}

#[test]
fn land_terrain_at_sea_is_e1340() {
    let game = game_with(&[(1, &[1, 2, 3]), (2, &[4, 5, 6])], &[]);
    let (_, diags) = resolve_on(
        &terrain_map(),
        "province Province(7) { terrain = hills }\n",
        game,
    );
    let codes: Vec<&str> = diags.iter().map(|d| d.0.as_str()).collect();
    assert_eq!(codes, ["E1323"], "{diags:?}");
}

#[test]
fn matching_terrain_is_fine() {
    let (l, diags) = resolve_on(
        &terrain_map(),
        "province Province(1) { terrain = hills }\nprovince Province(6) { terrain = lakes }\n",
        game(),
    );
    assert!(diags.is_empty(), "{diags:?}");
    assert_eq!(l.terrain.len(), 2);
}

#[test]
fn victory_points_of_a_province_that_left_are_e1341() {
    let src = full("Kempen", &[3]) + "setup State(1) { victoryPoints { Province(3) = 5 } }\n";
    let (_, diags) = resolve_on(&map(), &src, game());
    let codes: Vec<&str> = diags.iter().map(|d| d.0.as_str()).collect();
    assert_eq!(codes, ["E1324"], "{diags:?}");
    assert!(diags[0].1.contains("state 3"), "{diags:?}");
}

#[test]
fn victory_points_of_a_province_that_left_in_a_section_are_e1341() {
    let src = full("Kempen", &[3])
        + "setup State(1) { at 1939.1.1 { victoryPoints { Province(3) = 5 } } }\n";
    let (_, diags) = resolve_on(&map(), &src, game());
    let codes: Vec<&str> = diags.iter().map(|d| d.0.as_str()).collect();
    assert_eq!(codes, ["E1324"], "{diags:?}");
}

#[test]
fn victory_points_of_own_and_new_provinces_are_fine() {
    let src = full("Kempen", &[1])
        + "setup State(1) { victoryPoints { Province(2) = 5 } }\nsetup State(2) { provinces += [Province(3)]\n victoryPoints { Province(3) = 3 } }\n";
    let (_, diags) = resolve_on(&map(), &src, game());
    assert!(diags.is_empty(), "{diags:?}");
}

#[test]
fn the_build_knows_water_terrain_from_the_game_files() {
    let install = fake_install("water-terrain");
    write_tree(
        &install,
        &[(
            "common/terrain/00_terrain.txt",
            b"categories = {\n\tplains = { }\n\twater_fjords = { is_water = yes }\n}\n",
        )],
    );
    let mut game = fake_game();
    game.objects
        .get_mut("Terrain")
        .unwrap()
        .push(obj("water_fjords", &[]));
    // `lakes` from the definitions (a lake province has it), `water_fjords`
    // from common/terrain.
    for t in ["lakes", "water_fjords"] {
        let src = format!("province Province(6446) {{ terrain = {t} }}\n");
        let built = build(&src, game.clone(), Some(&install));
        assert!(
            codes(&built.diagnostics).contains(&"E1323"),
            "{t}: {:#?}",
            built.diagnostics
        );
    }
}
