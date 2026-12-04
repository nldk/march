mod common;

use common::*;
use march_map::*;

fn seg(x0: u32, y0: u32, x1: u32, y1: u32) -> Segment {
    Segment { x0, y0, x1, y1 }
}

fn kind_between(map: &Map, a: ProvinceId, b: ProvinceId) -> Vec<(Segment, BorderKind)> {
    map.borders()
        .into_iter()
        .filter(|b2| (b2.a, b2.b) == (a.min(b), a.max(b)))
        .map(|b| (b.segment, b.kind))
        .collect()
}

#[test]
fn borders_are_classified_and_merged() {
    let map = map();
    assert_eq!(
        kind_between(&map, 1, 2),
        vec![(seg(2, 0, 2, 2), BorderKind::Province)]
    );
    assert_eq!(
        kind_between(&map, 1, 3),
        vec![(seg(0, 2, 2, 2), BorderKind::Country)]
    );
    assert_eq!(
        kind_between(&map, 3, 4),
        vec![(seg(2, 2, 2, 4), BorderKind::State)]
    );
    assert_eq!(
        kind_between(&map, 2, 5),
        vec![(seg(4, 0, 4, 2), BorderKind::Coast)]
    );
    assert_eq!(
        kind_between(&map, 4, 6),
        vec![(seg(4, 3, 4, 4), BorderKind::Coast)]
    );
    assert_eq!(
        kind_between(&map, 5, 6),
        vec![(seg(4, 3, 6, 3), BorderKind::Province)]
    );
    assert!(BorderKind::Coast > BorderKind::Country);
    assert!(BorderKind::Country > BorderKind::State);
    assert!(BorderKind::State > BorderKind::Province);
}

#[test]
fn state_and_country_outlines() {
    let map = map();
    assert_eq!(length(&map.state_outline(10)), 6);
    assert_eq!(length(&map.state_outline(11)), 4);
    assert_eq!(length(&map.country_outline("FRA")), 6);
    assert_eq!(length(&map.country_outline("GER")), 6);
    assert!(map.state_outline(99).is_empty());
}

#[test]
fn provinces_outline_is_the_set_boundary() {
    let map = map();
    // A set of provinces as a state: the same outline.
    assert_eq!(
        length(&map.provinces_outline(&[1, 2])),
        length(&map.state_outline(10))
    );
    // Province 1 alone: its boundaries with 2 and 3 (not the map's edge).
    assert_eq!(length(&map.provinces_outline(&[1])), 4);
    assert!(map.provinces_outline(&[]).is_empty());
}

#[test]
fn wrapped_maps_have_the_seam_border_on_both_edges() {
    use ProvinceKind::*;
    let map = Map::build(MapInput {
        image: image(&["ABC"]),
        provinces: vec![def('A', 1, Land), def('B', 2, Land), def('C', 3, Land)],
        wrap_x: true,
        ..MapInput::default()
    });
    let seam: Vec<Segment> = kind_between(&map, 1, 3).into_iter().map(|b| b.0).collect();
    assert_eq!(seam, vec![seg(0, 0, 0, 1), seg(3, 0, 3, 1)]);
}
