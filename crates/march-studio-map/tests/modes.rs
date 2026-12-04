//! Information modes (stage B) on a hand-made map.

mod common;

use march_studio_map::Scene;
use march_studio_map::modes::{self, MapMode, MarkerKind, ramp};

fn scene() -> Scene {
    let mut scene = Scene::new(common::rich_map());
    // The game's pack info names it (the Studio knows no game's buildings).
    scene.infrastructure = Some("infrastructure".into());
    scene
}

#[test]
fn legend_for_every_mode() {
    let scene = scene();
    for mode in MapMode::ALL {
        let legend = modes::legend(&scene, mode);
        assert_eq!(legend.title, mode.name());
        assert!(
            !legend.entries.is_empty() || legend.gradient.is_some() || legend.note.is_some(),
            "{mode:?} has an empty legend"
        );
        // Every mode fills complete tables.
        let t = scene.tables(mode, None);
        assert_eq!(t.colors.len() as u32, t.width * t.rows);
    }
    let terrain = modes::legend(&scene, MapMode::Terrain);
    assert_eq!(terrain.entries[0].label, "Plains");
    let continents = modes::legend(&scene, MapMode::Continents);
    let names: Vec<_> = continents
        .entries
        .iter()
        .map(|e| e.label.as_str())
        .collect();
    assert_eq!(names, ["Europe", "Asia"]);
    let res = modes::legend(&scene, MapMode::Resources);
    assert_eq!(res.entries[0].label, "Oil");
    assert_eq!(res.entries[0].value.as_deref(), Some("10"));
}

#[test]
fn buildings_mode_ramps_by_level() {
    let scene = scene();
    let i = scene
        .buildings
        .iter()
        .position(|b| b == "industrial_complex")
        .unwrap();
    let t = scene.tables(MapMode::Buildings(i), None);
    // State 11 (province 3) has the most: top of the ramp; state 10 less.
    assert_eq!(t.colors[3], ramp(1.0));
    assert_eq!(t.colors[1], ramp(2.0 / 5.0));
    assert_ne!(t.colors[4], t.colors[1], "no factories: not on the ramp");
    let d = modes::detail(&scene, MapMode::Buildings(i), 3).unwrap();
    assert_eq!(d, "Industrial complex 5");
}

#[test]
fn regions_get_group_borders() {
    let scene = scene();
    let t = scene.tables(MapMode::StrategicRegions, None);
    assert_eq!(t.info[1][2], t.info[2][2]);
    assert_ne!(t.info[1][2], t.info[4][2]);
    assert_ne!(t.info[6][2], 0, "sea provinces belong to regions too");
    // Political mode has no group borders.
    let t = scene.tables(MapMode::Political, None);
    assert_eq!(t.info[1][2], t.info[4][2]);
    assert_eq!(
        modes::detail(&scene, MapMode::StrategicRegions, 4).unwrap(),
        "Strategic region 2 · East"
    );
}

#[test]
fn supply_and_victory_point_overlays() {
    let scene = scene();
    let o = modes::overlay(&scene, MapMode::Supply);
    let hubs = o
        .markers
        .iter()
        .filter(|m| m.kind == MarkerKind::SupplyHub)
        .count();
    assert_eq!(hubs, 2);
    assert_eq!(o.lines.len(), 1);
    assert_eq!(o.lines[0].points.len(), 3);
    assert_eq!(o.lines[0].level, 2);
    let d = modes::detail(&scene, MapMode::Supply, 1).unwrap();
    assert_eq!(d, "Infrastructure 3 · supply hub · railway level 2");
    let o = modes::overlay(&scene, MapMode::VictoryPoints);
    assert_eq!(o.markers.len(), 2);
    assert_eq!(o.markers[0].text.as_deref(), Some("15"), "biggest first");
    assert!(
        modes::overlay(&scene, MapMode::Political)
            .markers
            .is_empty()
    );
}

/// Without an infrastructure building named, the Supply mode shows hubs
/// and railways only: the Studio does not guess a game's building names.
#[test]
fn supply_without_an_infrastructure_building() {
    let scene = Scene::new(common::rich_map());
    let d = modes::detail(&scene, MapMode::Supply, 1).unwrap();
    assert_eq!(d, "supply hub · railway level 2");
}
