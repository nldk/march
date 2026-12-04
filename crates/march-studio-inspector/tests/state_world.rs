//! Studio part 5: the setup world reads `provinces += / -=` in
//! `setup State(n)`, `state X { … }` declarations and `province
//! Province(n) { terrain }`, numbers new states like the build, and gives
//! the map an override where provinces moved.

use march_map::{Layered, Map, MapInput, ProvinceDef, ProvinceKind, RgbImage, State};
use march_studio_inspector::model::state_setup::SetupWorld;
use std::collections::BTreeMap;
use std::path::Path;

/// ```text
/// 1 2 3 | 4 5 | 6     land; 7 sea below
/// state 10 "Flanders" = {1, 2, 3} BEL (3: VP 5, naval base 3)
/// state 11 "Wallonia" = {4, 5} BEL
/// state 12 "Holland" = {6} HOL
/// ```
fn map() -> Map {
    Map::build(map_input())
}

fn map_input() -> MapInput {
    let ids = [1u32, 2, 3, 4, 5, 6];
    let color = |id: u32| [id as u8 * 20, 7, 9];
    let mut pixels = Vec::new();
    for _ in 0..2 {
        for id in ids {
            pixels.extend([color(id); 2]);
        }
    }
    pixels.extend([color(7); 12]);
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
    let mut flanders = state(10, "Flanders", &[1, 2, 3], "BEL");
    flanders.victory_points = vec![(3, 5.0)];
    flanders.province_buildings = [(3, [("naval_base".to_string(), 3)].into_iter().collect())]
        .into_iter()
        .collect::<BTreeMap<_, _>>();
    let mut provinces: Vec<ProvinceDef> =
        ids.iter().map(|&id| def(id, ProvinceKind::Land)).collect();
    provinces.push(def(7, ProvinceKind::Sea));
    MapInput {
        image: RgbImage {
            width: 12,
            height: 3,
            pixels,
        },
        provinces,
        states: vec![
            flanders,
            state(11, "Wallonia", &[4, 5], "BEL"),
            state(12, "Holland", &[6], "HOL"),
        ],
        ..MapInput::default()
    }
}

fn world(files: &[(&str, &str)], map: &Map) -> SetupWorld {
    let docs: Vec<(&Path, &str)> = files.iter().map(|(p, t)| (Path::new(*p), *t)).collect();
    SetupWorld::build(docs, Some(map), None)
}

#[test]
fn reads_moves_new_states_and_terrain() {
    let map = map();
    let text = "setup State(11) {\n    provinces += [Province(2)]\n}\n\n\
        state Kempen {\n    name = \"De Kempen\"\n    provinces = [Province(3)]\n    owner = HOL\n    cores += [HOL]\n    category = rural\n}\n\n\
        province Province(4) { terrain = forest }\n";
    let w = world(&[("src/map.march", text)], &map);
    let ch = w.changes(11);
    assert_eq!(ch.provinces_add, vec![2]);
    let k = w.setups.new_state("Kempen").expect("read");
    assert_eq!(k.name.as_deref(), Some("De Kempen"));
    assert_eq!(k.provinces, vec![3]);
    assert_eq!(k.changes.owner.as_deref(), Some("HOL"));
    assert_eq!(w.setups.terrain(4), Some("forest"));
    // Numbered after the game's highest state.
    assert_eq!(w.new_state_id("Kempen"), Some(13));
    let l = Layered::new(&map, Some(&w.effective));
    assert_eq!(l.state_of(1), Some(10));
    assert_eq!(l.state_of(2), Some(11));
    assert_eq!(l.state_of(3), Some(13));
    assert_eq!(l.state(10).unwrap().provinces, vec![1]);
    assert_eq!(l.state(11).unwrap().provinces, vec![2, 4, 5]);
    let kempen = l.state(13).unwrap();
    assert_eq!(kempen.name, "De Kempen");
    assert_eq!(kempen.key, "STATE_13");
    assert_eq!(kempen.owner.as_deref(), Some("HOL"));
    assert_eq!(kempen.cores, vec!["HOL"]);
    assert_eq!(kempen.category.as_deref(), Some("rural"));
    // The victory points and province buildings of a moved province go
    // with it.
    assert_eq!(kempen.victory_points, vec![(3, 5.0)]);
    assert_eq!(kempen.province_buildings[&3]["naval_base"], 3);
    assert!(l.state(10).unwrap().victory_points.is_empty());
    assert!(l.state(10).unwrap().province_buildings.is_empty());
    assert!(l.is_new(13));
    assert_eq!(l.terrain(4), Some("forest"));
    assert_eq!(w.new_state_at(13).map(|s| s.ident.as_str()), Some("Kempen"));
    // Changed game states are known (the hierarchy marks them).
    assert!(w.is_changed(10) && w.is_changed(11) && !w.is_changed(12));
}

/// Province lists read as the language reads them, spaces included.
#[test]
fn province_lists_with_spaces() {
    let map = map();
    let text = "setup State(11) {\n    provinces += [Province( 2 ), Province (3) /* Ghent */]\n}\n\n\
        state Kempen {\n    provinces = [\n        Province(6),\n    ]\n}\n";
    let w = world(&[("src/map.march", text)], &map);
    assert_eq!(w.changes(11).provinces_add, vec![2, 3]);
    assert_eq!(w.setups.new_state("Kempen").unwrap().provinces, vec![6]);
}

/// The state cards show victory points where the provinces are now.
#[test]
fn cards_show_victory_points_with_their_province() {
    use march_studio_inspector::model::state_card::CardState;
    let map = map();
    let text = "state Kempen {\n    name = \"Kempen\"\n    provinces = [Province(3)]\n}\n";
    let w = world(&[("src/map.march", text)], &map);
    let flanders = CardState::of(&w, &map, 10).unwrap();
    assert!(flanders.start.victory_points.is_empty());
    let kempen = CardState::of(&w, &map, 13).unwrap();
    assert_eq!(kempen.start.victory_points.get(&3), Some(&5.0));
    // Not a change written in the new state: it came with the province.
    assert!(kempen.changes.victory_points.is_empty());
}

#[test]
fn provinces_minus_takes_a_province_out() {
    let map = map();
    let text = "setup State(10) {\n    provinces -= [Province(3)]\n}\n";
    let w = world(&[("src/map.march", text)], &map);
    assert_eq!(w.changes(10).provinces_remove, vec![3]);
    let l = Layered::new(&map, Some(&w.effective));
    assert_eq!(l.state_of(3), None, "in no state (the build says E1391)");
}

#[test]
fn world_numbers_new_states_like_the_build() {
    let map = map();
    // Declared order: files by path, then in the file.
    let a = "state Alpha {\n    provinces = [Province(1)]\n}\n\nstate Beta {\n    provinces = [Province(4)]\n}\n";
    let b = "state Gamma {\n    provinces = [Province(6)]\n}\n";
    let w = world(&[("src/b.march", b), ("src/a.march", a)], &map);
    assert_eq!(w.new_state_id("Alpha"), Some(13));
    assert_eq!(w.new_state_id("Beta"), Some(14));
    assert_eq!(w.new_state_id("Gamma"), Some(15));
    // The keys the build stores them under.
    assert_eq!(
        w.new_state_keys(),
        vec!["a::Alpha".to_owned(), "a::Beta".into(), "b::Gamma".into()]
    );
    // The order the last build stored comes first; a key no longer
    // declared drops out and the later ones move down (no gap).
    let ids = march_project::ids::IdRegistry::load(
        "[numbered]\nState = [\"b::Gamma\", \"a::Gone\", \"a::Beta\"]\n",
    )
    .unwrap();
    let docs = [(Path::new("src/b.march"), b), (Path::new("src/a.march"), a)];
    let w = SetupWorld::build(docs, Some(&map), Some(&ids));
    assert_eq!(w.new_state_id("Gamma"), Some(13));
    assert_eq!(w.new_state_id("Beta"), Some(14));
    assert_eq!(w.new_state_id("Alpha"), Some(15));
    // The registry itself is not changed (the build writes it).
    assert_eq!(ids.numbered_keys("State").len(), 3);
}

/// A new state's name key follows the game's keys (its states' keys with
/// their number), else it is the state's identifier: the Studio knows no
/// game's key format.
#[test]
fn new_state_key_follows_the_games_keys() {
    let text = "state Kempen {\n    name = \"Kempen\"\n    provinces = [Province(2)]\n}\n";
    let key = |map: &Map| {
        let w = world(&[("src/map.march", text)], map);
        let l = Layered::new(map, Some(&w.effective));
        l.state(13).unwrap().key.clone()
    };
    assert_eq!(key(&map()), "STATE_13");
    let rekey = |f: &dyn Fn(u32) -> String| {
        let mut input = map_input();
        for s in &mut input.states {
            s.key = f(s.id);
        }
        Map::build(input)
    };
    assert_eq!(
        key(&rekey(&|id| format!("region-{id}-name"))),
        "region-13-name"
    );
    assert_eq!(key(&rekey(&|_| "same".into())), "Kempen");
}

/// The province card's terrain list is made once per map, not every frame.
#[test]
fn land_terrains_are_cached_per_map() {
    use march_studio_inspector::ui::world::land_terrains;
    use std::sync::Arc;
    let ctx = egui::Context::default();
    let map = Arc::new(map());
    let a = land_terrains(&ctx, &map);
    assert_eq!(*a, vec!["plains".to_string()], "land only, once each");
    let b = land_terrains(&ctx, &map);
    assert!(Arc::ptr_eq(&a, &b), "the same list the second time");
    // Another map: its own list.
    let other = Arc::new(self::map());
    let c = land_terrains(&ctx, &other);
    assert!(!Arc::ptr_eq(&a, &c));
}
