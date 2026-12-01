mod common;

use common::*;
use march_map::*;
use std::collections::BTreeSet;

/// Applies `edit`, then its inverse, and checks the map is as before.
fn round_trip(edit: MapEdit) -> Map {
    let mut map = map();
    let inverse = map.apply(edit).unwrap();
    let edited = map.clone();
    map.apply(inverse).unwrap();
    map.clear_edited();
    assert_eq!(map, common::map(), "the inverse restores the map");
    edited
}

#[test]
fn set_owner_changes_lookups_and_borders() {
    let map = round_trip(MapEdit::SetOwner {
        state: 11,
        owner: Some("GER".into()),
    });
    assert_eq!(map.owner_of(3), Some("GER"));
    assert_eq!(map.border_kind(1, 3), BorderKind::State);
    assert_eq!(map.border_kind(3, 4), BorderKind::Country);
    assert_eq!(map.edited().states, BTreeSet::from([11]));
    assert_eq!(map.palette(ColorMode::Political)[3], [10, 10, 10, 255]);
}

#[test]
fn set_controller_and_cores() {
    let map = round_trip(MapEdit::Batch(vec![
        MapEdit::SetController {
            state: 10,
            controller: Some("FRA".into()),
        },
        MapEdit::SetCores {
            state: 10,
            cores: vec!["FRA".into(), "GER".into()],
        },
    ]));
    assert_eq!(map.controller_of(1), Some("FRA"));
    assert_eq!(map.state(10).unwrap().cores, vec!["FRA", "GER"]);
}

#[test]
fn move_province_between_states() {
    let map = round_trip(MapEdit::MoveProvince {
        province: 2,
        to: Some(11),
    });
    assert_eq!(map.state_of(2), Some(11));
    assert_eq!(map.state(10).unwrap().provinces, vec![1]);
    assert_eq!(map.state(11).unwrap().provinces, vec![2, 3]);
    assert_eq!(map.owner_of(2), Some("FRA"));
    assert_eq!(map.border_kind(1, 2), BorderKind::Country);
    assert_eq!(length(&map.state_outline(10)), 4);
    assert_eq!(map.edited().states, BTreeSet::from([10, 11]));

    let map = round_trip(MapEdit::MoveProvince {
        province: 2,
        to: None,
    });
    assert_eq!(map.state_of(2), None);
}

#[test]
fn add_and_remove_states() {
    let mut map = map();
    let mut new = state(20, &[], "FRA");
    new.name = "New".into();
    let undo_add = map.apply(MapEdit::AddState(Box::new(new))).unwrap();
    assert_eq!(undo_add, MapEdit::RemoveState(20));
    map.apply(MapEdit::MoveProvince {
        province: 4,
        to: Some(20),
    })
    .unwrap();
    assert_eq!(map.state_at(3, 3), Some(20));
    let undo_remove = map.apply(MapEdit::RemoveState(12)).unwrap();
    assert!(map.state(12).is_none());
    assert!(matches!(undo_remove, MapEdit::AddState(_)));
    assert_eq!(map.edited().states, BTreeSet::from([12, 20]));

    // Not allowed: removing a state with provinces, adding an id in use,
    // adding a state with provinces of another state.
    assert!(map.apply(MapEdit::RemoveState(20)).is_err());
    assert!(
        map.apply(MapEdit::AddState(Box::new(state(10, &[], "GER"))))
            .is_err()
    );
    assert!(
        map.apply(MapEdit::AddState(Box::new(state(21, &[1], "GER"))))
            .is_err()
    );
    // A state may be added with provinces that have no state.
    map.apply(MapEdit::MoveProvince {
        province: 1,
        to: None,
    })
    .unwrap();
    map.apply(MapEdit::AddState(Box::new(state(21, &[1], "GER"))))
        .unwrap();
    assert_eq!(map.state_of(1), Some(21));
}

#[test]
fn replace_state_keeps_province_membership() {
    let map0 = map();
    let mut changed = map0.state(10).unwrap().clone();
    changed.manpower = 5;
    changed.buildings.insert("infrastructure".into(), 4);
    let edited = round_trip(MapEdit::ReplaceState(Box::new(changed.clone())));
    assert_eq!(edited.state(10).unwrap(), &changed);

    let mut map = map0;
    changed.provinces = vec![1];
    assert!(map.apply(MapEdit::ReplaceState(Box::new(changed))).is_err());
}

#[test]
fn batch_is_all_or_nothing() {
    let mut map = map();
    let result = map.apply(MapEdit::Batch(vec![
        MapEdit::SetOwner {
            state: 10,
            owner: Some("FRA".into()),
        },
        MapEdit::RemoveState(11), // has a province: fails
    ]));
    assert!(matches!(result, Err(MapError::Edit(_))));
    assert_eq!(map.owner_of(1), Some("GER"), "first edit rolled back");
}

#[test]
fn countries_can_be_added_and_changed() {
    let map = round_trip(MapEdit::SetCountry(country("ITA", [0, 150, 0])));
    assert_eq!(map.country("ITA").unwrap().color, [0, 150, 0]);
    assert_eq!(map.edited().countries, BTreeSet::from(["ITA".to_string()]));
    let map = round_trip(MapEdit::SetCountry(country("GER", [1, 2, 3])));
    assert_eq!(map.country("GER").unwrap().color, [1, 2, 3]);
}

#[test]
fn province_definitions_change_coastal_and_borders() {
    let mut sea = def('S', 5, ProvinceKind::Land);
    sea.terrain = "plains".into();
    let map = round_trip(MapEdit::SetProvinceDef(sea));
    assert!(!map.province(2).unwrap().coastal, "no sea left next to it");
    assert_eq!(map.border_kind(2, 5), BorderKind::Country);
    assert_eq!(map.edited().provinces, BTreeSet::from([5]));

    let mut map = map;
    assert!(
        map.apply(MapEdit::SetProvinceDef(def('Q', 42, ProvinceKind::Land)))
            .is_err(),
        "unknown province"
    );
}

#[test]
fn painting_pixels_updates_derived_data() {
    let map = round_trip(MapEdit::SetPixels(vec![(0, 0, 2), (1, 0, 2)]));
    assert_eq!(map.province_at(0, 0), Some(2));
    assert_eq!(map.province(1).unwrap().pixels, 2);
    assert_eq!(map.province(2).unwrap().pixels, 6);
    assert!(map.edited().raster);
    assert_eq!(map.edited().provinces, BTreeSet::from([1, 2]));
    // Only the boundary along the bottom of row 0 is left between 1 and 2.
    let between: Vec<_> = map
        .borders()
        .into_iter()
        .filter(|b| (b.a, b.b) == (1, 2))
        .map(|b| b.segment)
        .collect();
    assert_eq!(length(&between), 3);

    let mut map = map;
    assert!(map.apply(MapEdit::SetPixels(vec![(6, 0, 1)])).is_err());
    assert!(map.apply(MapEdit::SetPixels(vec![(0, 0, 99)])).is_err());
}

#[test]
fn new_provinces_are_added_then_painted() {
    let mut map = map();
    let undo = map
        .apply(MapEdit::AddProvince(def('Z', 7, ProvinceKind::Land)))
        .unwrap();
    assert_eq!(undo, MapEdit::RemoveProvince(7));
    assert_eq!(map.province(7).unwrap().pixels, 0);
    assert_eq!(map.id_bound(), 8);
    map.apply(MapEdit::SetPixels(vec![(5, 3, 7)])).unwrap();
    assert_eq!(map.province(7).unwrap().neighbours, vec![5, 6]);
    assert!(map.apply(MapEdit::RemoveProvince(7)).is_err(), "has pixels");
    assert!(
        map.apply(MapEdit::AddProvince(def('A', 8, ProvinceKind::Land)))
            .is_err(),
        "colour in use"
    );
    assert!(
        map.apply(MapEdit::AddProvince(def('Y', 1, ProvinceKind::Land)))
            .is_err(),
        "id in use"
    );
}

#[test]
fn edits_of_unknown_things_fail() {
    let mut map = map();
    assert!(
        map.apply(MapEdit::SetOwner {
            state: 99,
            owner: None
        })
        .is_err()
    );
    assert!(
        map.apply(MapEdit::MoveProvince {
            province: 99,
            to: Some(10)
        })
        .is_err()
    );
    assert!(
        map.apply(MapEdit::MoveProvince {
            province: 1,
            to: Some(99)
        })
        .is_err()
    );
    assert!(map.apply(MapEdit::RemoveCountry("XXX".into())).is_err());
    assert_eq!(map, common::map());
}
