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
