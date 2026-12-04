//! Studio part 5: the map files that follow the state layout
//! (`map/buildings.txt`, `map/definition.csv`, `map/supplyareas`), on the
//! fake install of states_common, and the real game (ignored).

mod states_common;

use states_common::*;
use std::collections::BTreeMap;

fn kempen(provinces: &str) -> String {
    format!(
        "state Kempen {{\n    name = \"Kempen\"\n    provinces = [{provinces}]\n    category = rural\n    owner = BEL\n}}\n"
    )
}

/// (state, type) → number of lines.
fn counts(buildings: &str) -> BTreeMap<(u32, String), usize> {
    let mut out = BTreeMap::new();
    for l in buildings.lines().filter(|l| !l.starts_with('#')) {
        let f: Vec<&str> = l.split(';').collect();
        *out.entry((f[0].parse().unwrap(), f[1].to_string()))
            .or_default() += 1;
    }
    out
}

#[test]
fn buildings_follow_moved_province() {
    let install = fake_install("bld-follow");
    let built = build(
        "setup State(7) { provinces += [Province(6560)] }\n",
        fake_game(),
        Some(&install),
    );
    clean(&built.diagnostics);
    let b = &built.files["map/buildings.txt"];
    assert!(!b.contains('#'), "no comment lines: {b}");
    assert!(b.contains("7;bunker;6.40;10.00;1.50;0.00;0"), "{b}");
    // The floating harbour at sea follows the province next to it.
    assert!(b.contains("7;floating_harbor;7.50"), "{b}");
    assert!(b.contains("6;bunker;4.40"), "{b}");
    let c = counts(b);
    for s in [6, 7] {
        assert_eq!(c[&(s, "air_base".into())], 1, "{b}");
        assert_eq!(c[&(s, "arms_factory".into())], 2, "{b}");
    }
}

#[test]
fn state_losing_its_air_base_gets_one() {
    let install = fake_install("bld-airbase");
    // 516 holds state 6's air base.
    let built = build(&kempen("Province(516)"), fake_game(), Some(&install));
    clean(&built.diagnostics);
    let b = &built.files["map/buildings.txt"];
    let c = counts(b);
    for s in [6, 7, 8] {
        assert_eq!(c.get(&(s, "air_base".into())), Some(&1), "{s}: {b}");
        assert_eq!(c.get(&(s, "arms_factory".into())), Some(&2), "{s}: {b}");
    }
    // Kempen has the air base that stood on 516; state 6 a new one on its
    // largest province (3576, at its centre).
    assert!(b.contains("8;air_base;0.50;10.00;2.50"), "{b}");
    assert!(b.contains("6;air_base;2.50;10.00;2.50"), "{b}");
}

#[test]
fn new_state_gets_per_state_lines() {
    let install = fake_install("bld-new");
    let built = build(&kempen("Province(6446)"), fake_game(), Some(&install));
    clean(&built.diagnostics);
    let b = &built.files["map/buildings.txt"];
    assert!(b.contains("8;air_base;4.50;10.00;2.50;0.00;0"), "{b}");
    assert_eq!(counts(b)[&(8, "arms_factory".into())], 2, "{b}");
    assert!(b.contains("8;bunker;4.40"), "{b}");
    // And joins state 6's supply area.
    let area = &built.files["map/supplyareas/1-SupplyArea.txt"];
    assert!(flat(area).contains("states = { 6 7 8 }"), "{area}");
}

/// Missing lines of one type go to the centres of the state's largest
/// provinces in turn, not all on one pixel.
#[test]
fn missing_lines_spread_over_the_largest_provinces() {
    let install = fake_install("bld-spread");
    let built = build(
        &kempen("Province(6560), Province(6446)"),
        fake_game(),
        Some(&install),
    );
    clean(&built.diagnostics);
    let b = &built.files["map/buildings.txt"];
    assert_eq!(counts(b)[&(8, "arms_factory".into())], 2, "{b}");
    // 6446 (4 pixels) first, then 6560 (2 pixels).
    assert!(b.contains("8;arms_factory;4.50;10.00;2.50"), "{b}");
    assert!(b.contains("8;arms_factory;6.50;10.00;2.50"), "{b}");
    assert!(b.contains("8;air_base;4.50;10.00;2.50"), "{b}");
}

/// A lake of the state gets no building lines.
#[test]
fn missing_lines_stay_off_lakes() {
    let install = fake_install("bld-lake");
    let built = build(
        &kempen("Province(12000), Province(6560)"),
        fake_game(),
        Some(&install),
    );
    clean(&built.diagnostics);
    let b = &built.files["map/buildings.txt"];
    assert_eq!(counts(b)[&(8, "arms_factory".into())], 2, "{b}");
    assert_eq!(
        b.matches("8;arms_factory;6.50;10.00;2.50").count(),
        2,
        "{b}"
    );
}

#[test]
fn definition_terrain_replaced_only_there() {
    let install = fake_install("definition");
    let built = build(
        "province Province(6446) { terrain = hills }\n",
        fake_game(),
        Some(&install),
    );
    clean(&built.diagnostics);
    let d = &built.files["map/definition.csv"];
    let game = std::fs::read_to_string(install.join("map/definition.csv")).unwrap();
    let changed: Vec<(&str, &str)> = game
        .lines()
        .zip(d.lines())
        .filter(|(a, b)| a != b)
        .collect();
    assert_eq!(changed.len(), 1, "{d}");
    assert!(changed[0].1.starts_with("6446;") && changed[0].1.contains(";hills;"));
    assert_eq!(game.lines().count(), d.lines().count());
    assert!(!built.files.contains_key("map/buildings.txt"));
}

#[test]
fn same_terrain_writes_nothing() {
    let install = fake_install("same-terrain");
    let built = build(
        "province Province(6446) { terrain = forest }\n",
        fake_game(),
        Some(&install),
    );
    clean(&built.diagnostics);
    assert!(!built.files.keys().any(|p| p.starts_with("map/")));
}

#[test]
fn untouched_project_writes_no_map_files() {
    let install = fake_install("untouched");
    let built = build(
        "setup State(6) { owner = NED\n cores += [NED] }\n",
        fake_game(),
        Some(&install),
    );
    clean(&built.diagnostics);
    assert!(
        !built.files.keys().any(|p| p.starts_with("map/")),
        "{:?}",
        built.files.keys()
    );
}

/// Review focus 4 on the real game: after moving province 6446 out of
/// state 6 into a new state, every state has exactly the game's number of
/// each per-state building line.
#[test]
#[ignore = "needs the game installed"]
fn real_game_buildings_one_per_state() {
    let install = std::path::PathBuf::from(std::env::var("HOME").unwrap())
        .join(".local/share/Steam/steamapps/common/Hearts of Iron IV");
    let pack = march_hoi4::Hoi4Pack::bundled().unwrap();
    let game = march_gamepack::GamePack::load_game(&pack, Some(&install)).unwrap();
    let states: Vec<u32> = game.objects["State"]
        .iter()
        .filter_map(|s| s.id.parse().ok())
        .collect();
    let new = states.iter().max().unwrap() + 1;
    let built = build(&kempen("Province(6446)"), game, Some(&install));
    clean(&built.diagnostics);
    let b = &built.files["map/buildings.txt"];
    let c = counts(b);
    for kind in [
        "air_base",
        "radar_station",
        "fuel_silo",
        "rocket_site_spawn",
        "nuclear_reactor_spawn",
        "synthetic_refinery",
        "stronghold_network",
    ] {
        for s in states.iter().chain([&new]) {
            assert_eq!(
                c.get(&(*s, kind.to_string())),
                Some(&1),
                "{kind} in state {s}"
            );
        }
    }
    for s in states.iter().chain([&new]) {
        assert_eq!(c.get(&(*s, "arms_factory".into())), Some(&6), "state {s}");
        assert_eq!(
            c.get(&(*s, "anti_air_building".into())),
            Some(&3),
            "state {s}"
        );
    }
}
