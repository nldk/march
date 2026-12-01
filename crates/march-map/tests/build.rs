mod common;

use common::*;
use march_map::*;

#[test]
fn raster_holds_province_ids_top_down() {
    let map = map();
    let raster = map.raster();
    assert_eq!((raster.width, raster.height), (6, 4));
    assert_eq!(&raster.ids[..6], &[1, 1, 2, 2, 5, 5]);
    assert_eq!(&raster.ids[18..], &[3, 3, 4, 4, 6, 6]);
    assert_eq!(map.province_at(5, 3), Some(6));
    assert_eq!(map.province_at(6, 0), None);
}

#[test]
fn province_statistics() {
    let map = map();
    let a = map.province(1).unwrap();
    assert_eq!(a.pixels, 4);
    assert_eq!(
        a.bbox,
        Rect {
            x0: 0,
            y0: 0,
            x1: 2,
            y1: 2
        }
    );
    assert_eq!(a.centroid, [1.0, 1.0]);
    let s = map.province(5).unwrap();
    assert_eq!(s.pixels, 6);
    assert_eq!(s.centroid, [5.0, 1.5]);
    assert_eq!(map.provinces().len(), 6);
    assert!(map.province(7).is_none());
}

#[test]
fn label_is_inside_the_province() {
    // An L-shaped province whose centroid falls outside it.
    use ProvinceKind::*;
    let map = Map::build(MapInput {
        image: image(&["AAAA", "ABBB", "ABBB", "ABBB"]),
        provinces: vec![def('A', 1, Land), def('B', 2, Land)],
        ..MapInput::default()
    });
    let [x, y] = map.province(1).unwrap().label;
    assert_eq!(map.province_at(x, y), Some(1));
}

#[test]
fn neighbours_from_raster_and_adjacencies() {
    let mut input = input();
    input.adjacencies.push(Adjacency {
        from: 1,
        to: 6,
        kind: AdjacencyKind::Crossing,
        through: Some(5),
    });
    input.adjacencies.push(Adjacency {
        from: 1,
        to: 2,
        kind: AdjacencyKind::Impassable,
        through: None,
    });
    let map = Map::build(input);
    assert_eq!(map.province(1).unwrap().neighbours, vec![2, 3, 6]);
    assert_eq!(map.province(6).unwrap().neighbours, vec![1, 4, 5]);
    assert_eq!(map.province(4).unwrap().neighbours, vec![2, 3, 5, 6]);
    assert_eq!(
        map.adjacency(2, 1).map(|a| a.kind),
        Some(AdjacencyKind::Impassable)
    );
}

#[test]
fn coastal_is_computed_unless_given() {
    let mut input = input();
    input.provinces[0].coastal = Some(true);
    let map = Map::build(input);
    assert!(map.province(1).unwrap().coastal, "given");
    assert!(map.province(2).unwrap().coastal, "touches the sea");
    assert!(!map.province(3).unwrap().coastal);
    assert!(!map.province(5).unwrap().coastal, "water is never coastal");

    use ProvinceKind::*;
    let lake_only = Map::build(MapInput {
        image: image(&["AL"]),
        provinces: vec![def('A', 1, Land), def('L', 2, Lake)],
        ..MapInput::default()
    });
    assert!(
        !lake_only.province(1).unwrap().coastal,
        "a lake is not the sea"
    );
}

#[test]
fn unknown_colour_is_province_zero_with_one_warning() {
    let mut input = input();
    input.image = image(&["AAXX", "AAXX"]);
    let map = Map::build(input);
    assert_eq!(map.province_at(2, 0), Some(0));
    assert_eq!(map.province_at(0, 0), Some(1));
    let unknown: Vec<_> = map
        .warnings()
        .iter()
        .filter(|w| matches!(w, MapWarning::UnknownColor { .. }))
        .collect();
    assert_eq!(
        unknown,
        vec![&MapWarning::UnknownColor {
            color: color('X'),
            x: 2,
            y: 0,
            pixels: 4
        }]
    );
    assert!(!map.province(1).unwrap().neighbours.contains(&0));
}

#[test]
fn defined_province_without_pixels_warns() {
    let map = map();
    assert!(map.warnings().is_empty(), "{:?}", map.warnings());
    let mut input = input();
    input.provinces.push(def('Q', 9, ProvinceKind::Land));
    let map = Map::build(input);
    assert!(
        map.warnings()
            .contains(&MapWarning::ProvinceWithoutPixels { province: 9 })
    );
    assert_eq!(map.province(9).unwrap().pixels, 0);
}

#[test]
fn two_provinces_with_one_colour_warn() {
    let mut input = input();
    let mut dup = def('A', 7, ProvinceKind::Land);
    dup.color = color('A');
    input.provinces.push(dup);
    let map = Map::build(input);
    assert_eq!(map.province_at(0, 0), Some(1), "first definition wins");
    assert!(map.warnings().contains(&MapWarning::DuplicateColor {
        color: color('A'),
        first: 1,
        second: 7
    }));
}

#[test]
fn wrap_x_makes_edge_provinces_neighbours() {
    use ProvinceKind::*;
    let make = |wrap_x| {
        Map::build(MapInput {
            image: image(&["ABC"]),
            provinces: vec![def('A', 1, Land), def('B', 2, Land), def('C', 3, Land)],
            wrap_x,
            ..MapInput::default()
        })
    };
    assert_eq!(make(true).province(1).unwrap().neighbours, vec![2, 3]);
    assert_eq!(make(false).province(1).unwrap().neighbours, vec![2]);
}
