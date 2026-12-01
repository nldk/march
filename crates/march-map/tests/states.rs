mod common;

use common::*;
use march_map::*;

#[test]
fn pixel_to_province_to_state_to_owner() {
    let map = map();
    let province = map.province_at(0, 0).unwrap();
    assert_eq!(province, 1);
    assert_eq!(map.state_of(province), Some(10));
    assert_eq!(map.owner_of(province), Some("GER"));
    assert_eq!(map.state_at(3, 3), Some(12));
    assert_eq!(map.owner_at(3, 3), Some("FRA"));
    assert_eq!(map.state_at(4, 0), None, "sea");
    assert_eq!(map.owner_at(4, 0), None);
    assert_eq!(map.owner_at(40, 0), None, "outside the map");
}

#[test]
fn state_and_country_lists() {
    let map = map();
    assert_eq!(map.state(10).unwrap().provinces, vec![1, 2]);
    assert_eq!(map.states().count(), 3);
    assert_eq!(map.country_states("FRA"), vec![11, 12]);
    assert_eq!(map.country("GER").unwrap().color, [10, 10, 10]);
    assert_eq!(map.countries().count(), 2);
}

#[test]
fn province_in_two_states_first_wins() {
    let mut input = input();
    input.states.push(state(13, &[2, 99], "GER"));
    let map = Map::build(input);
    assert_eq!(map.state_of(2), Some(10));
    assert!(map.state(13).unwrap().provinces.is_empty());
    assert!(map.warnings().contains(&MapWarning::ProvinceInTwoStates {
        province: 2,
        first: 10,
        second: 13
    }));
    assert!(map.warnings().contains(&MapWarning::UnknownProvince {
        state: 13,
        province: 99
    }));
}

#[test]
fn duplicate_state_and_unknown_owner_warn() {
    let mut input = input();
    input.states.push(state(10, &[5], "GER"));
    input.states.push(state(14, &[], "XXX"));
    let map = Map::build(input);
    assert_eq!(map.state(10).unwrap().provinces, vec![1, 2]);
    assert_eq!(map.state_of(5), None);
    assert!(
        map.warnings()
            .contains(&MapWarning::DuplicateState { state: 10 })
    );
    assert!(map.warnings().contains(&MapWarning::UnknownCountry {
        state: 14,
        tag: "XXX".into()
    }));
}

#[test]
fn state_labels_are_inside_the_state() {
    let map = map();
    for id in [10, 11, 12] {
        let [x, y] = map.state_label(id).unwrap();
        assert_eq!(map.state_at(x, y), Some(id), "state {id}");
    }
    assert_eq!(map.state_label(99), None);
}

#[test]
fn palettes_are_indexed_by_province_id() {
    let map = map();
    let political = map.palette(ColorMode::Political);
    assert_eq!(political.len(), 7);
    assert_eq!(political[1], [10, 10, 10, 255]);
    assert_eq!(political[3], [0, 0, 200, 255]);
    assert_eq!(political[5], WATER_COLOR);
    assert_eq!(political[6], WATER_COLOR);
    assert_eq!(political[0], [0, 0, 0, 0], "no province: transparent");

    let provinces = map.palette(ColorMode::Provinces);
    let [r, g, b] = color('B');
    assert_eq!(provinces[2], [r, g, b, 255]);

    let states = map.palette(ColorMode::States);
    assert_eq!(states[1], states[2], "one state, one colour");
    assert_ne!(states[3], states[4]);
}
