//! Lookup tables, picking and labels on a hand-made map (no GPU).

mod common;

use egui::{Rect, pos2, vec2};
use march_map::{ColorMode, Map, MapInput, ProvinceKind};
use march_studio_map::labels::{self, LabelKind};
use march_studio_map::pick::{pick, pick_drawn};
use march_studio_map::scene::{FLAG_SELECTED, FLAG_WATER, table_dims};
use march_studio_map::{MapCamera, MapMode, Scene, modes, smooth};
use std::sync::Arc;

#[test]
fn tables_cover_id_bound() {
    assert_eq!(table_dims(0), (256, 1));
    assert_eq!(table_dims(256), (256, 1));
    assert_eq!(table_dims(257), (256, 2));
    assert_eq!(table_dims(13_383), (256, 53));
    let mut input: MapInput = common::input();
    // A sparse id far beyond the province count.
    input.image.pixels[0] = common::color('Z');
    input
        .provinces
        .push(common::def('Z', 300, ProvinceKind::Land));
    let scene = Scene::new(Arc::new(Map::build(input)));
    let t = scene.tables(MapMode::Political, None);
    assert_eq!((t.width, t.rows), (256, 2));
    assert_eq!(t.colors.len(), 512);
    assert_eq!(t.info.len(), 512);
    assert_eq!(t.info[300][3] & FLAG_WATER, 0);
    assert_ne!(t.colors[300][3], 0, "province 300 has a colour");
}

#[test]
fn palette_matches_march_map() {
    let scene = Scene::new(common::map());
    let t = scene.tables(MapMode::States, None);
    let pal = scene.map.palette(ColorMode::States);
    assert_eq!(&t.colors[..pal.len()], &pal[..]);
    let t = scene.tables(MapMode::Political, None);
    assert_eq!(t.colors[1], [90, 90, 90, 255]);
    assert_eq!(t.colors[4], [40, 60, 200, 255]);
    assert_eq!(t.info[6][3] & FLAG_WATER, FLAG_WATER);
    // State, owner index: provinces of one state share both.
    assert_eq!(t.info[1][0], 10);
    assert_eq!(t.info[1][0], t.info[2][0]);
    assert_eq!(t.info[1][1], t.info[3][1]);
    assert_ne!(t.info[1][1], t.info[4][1]);
}

#[test]
fn selection_sets_flag() {
    let scene = Scene::new(common::map());
    let sel = scene.select(1);
    assert_eq!(sel.state, Some(10));
    assert_eq!(sel.owner.as_deref(), Some("GER"));
    let mut t = scene.tables(MapMode::Political, Some(&sel));
    assert_ne!(t.info[1][3] & FLAG_SELECTED, 0);
    assert_ne!(t.info[2][3] & FLAG_SELECTED, 0);
    assert_eq!(t.info[3][3] & FLAG_SELECTED, 0);
    scene.mark_selected(&mut t, &scene.select(3));
    assert_eq!(t.info[1][3] & FLAG_SELECTED, 0);
    assert_ne!(t.info[3][3] & FLAG_SELECTED, 0);
}

#[test]
fn pick_exact() {
    let map = common::map();
    assert_eq!(pick(&map, [1.5, 1.5], 4.0), Some(1));
    assert_eq!(pick(&map, [7.5, 2.5], 4.0), Some(4));
    assert_eq!(pick(&map, [6.5, 0.5], 4.0), Some(6), "open sea");
    assert_eq!(pick(&map, [6.5, 9.5], 4.0), None, "below the map");
}

#[test]
fn tiny_island_is_pickable() {
    let map = common::map();
    // 0.8 map pixels left of the one-pixel island (10, 2), on the
    // sea.
    let near = [9.2, 2.5];
    assert_eq!(map.province_at(9, 2), Some(6));
    // Zoomed out (4 points per pixel: the island is a 4-point speck about
    // 3.2 points away on screen): picked.
    assert_eq!(pick(&map, near, 4.0), Some(5));
    // Zoomed in (12 points per pixel) the island is big on screen and the
    // cursor is clearly on the sea.
    assert_eq!(pick(&map, near, 12.0), Some(6));
    // Land that is not tiny on screen is never "snapped" to from the sea
    // (province B is 2 points from the cursor here).
    assert_eq!(pick(&map, [5.5, 2.5], 4.0), Some(6));
}

#[test]
fn pick_drawn_follows_smoothed_shapes() {
    let map = common::map();
    let id_at = |x: i32, y: i32| {
        map.province_at(x.rem_euclid(12) as u32, y.clamp(0, 5) as u32)
            .unwrap_or(0)
    };
    let mut differs = 0;
    for j in 0..48 {
        for i in 0..96 {
            let at = [i as f32 / 8.0 + 0.0625, j as f32 / 8.0 + 0.0625];
            let drawn = smooth::province_at(&id_at, at);
            // Zoomed in (10 points × 1.5 pixels): the smoothed province.
            assert_eq!(pick_drawn(&map, at, 10.0, 1.5), Some(drawn), "{at:?}");
            // Zoomed out (1 point per map pixel): the raster as it is.
            assert_eq!(
                pick_drawn(&map, at, 1.0, 1.0),
                pick(&map, at, 1.0),
                "{at:?}"
            );
            if Some(drawn) != map.province_at(at[0] as u32, at[1] as u32) {
                differs += 1;
            }
        }
    }
    assert!(differs > 0, "smoothing rounds some corners");
}

#[test]
fn pick_across_seam() {
    let map = common::map();
    let view = Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 300.0));
    let mut cam = MapCamera::new(vec2(12.0, 6.0), true);
    cam.zoom = 20.0;
    cam.center = vec2(0.0, 5.5);
    let left = view.center() + vec2(-10.0, 0.0);
    let right = view.center() + vec2(10.0, 0.0);
    let at = |p| cam.to_map(view, p).map(|w| [w.x, w.y]).unwrap();
    assert_eq!(
        pick(&map, at(left), cam.zoom),
        Some(8),
        "east edge, left of the seam"
    );
    assert_eq!(
        pick(&map, at(right), cam.zoom),
        Some(7),
        "west edge, right of the seam"
    );
    // Raw (unwrapped) coordinates beyond either edge wrap too.
    assert_eq!(pick(&map, [-0.5, 5.5], cam.zoom), Some(8));
    assert_eq!(pick(&map, [12.5, 5.5], cam.zoom), Some(7));
}

#[test]
fn country_label_on_largest_blob() {
    let scene = Scene::new(common::map());
    let map = &scene.map;
    let ger = scene.labels.country("GER").unwrap();
    assert_eq!(ger.text, "COUNTRY GER");
    let p = map
        .province_at(ger.anchor.x as u32, ger.anchor.y as u32)
        .unwrap();
    assert!([1, 2, 3].contains(&p), "{p}");
    let fra = scene.labels.country("FRA").unwrap();
    let p = map
        .province_at(fra.anchor.x as u32, fra.anchor.y as u32)
        .unwrap();
    assert_eq!(p, 4, "France's mainland, not its island");
    assert_eq!(scene.labels.state(10).unwrap().text, "State 10");
}

/// A sea map from `rows` where each letter but `S` is a land province of
/// its own state; `owners` gives each letter's owner.
fn painted(rows: &[&str], owners: &[(char, &str)]) -> Arc<Map> {
    use ProvinceKind::*;
    let mut provinces = vec![common::def('S', 100, Sea)];
    let mut states = Vec::new();
    let mut tags: Vec<&str> = Vec::new();
    for (i, &(c, tag)) in owners.iter().enumerate() {
        let id = i as u32 + 1;
        provinces.push(common::def(c, id, Land));
        states.push(common::state(id, &[id], tag));
        if !tags.contains(&tag) {
            tags.push(tag);
        }
    }
    Arc::new(Map::build(MapInput {
        image: common::image(rows),
        provinces,
        states,
        countries: tags
            .iter()
            .map(|t| common::country(t, [100, 100, 100]))
            .collect(),
        wrap_x: false,
        ..MapInput::default()
    }))
}

#[test]
fn one_label_per_country_unless_a_second_piece_is_large() {
    // GER: a big piece (A) and an island a third its size (B); FRA: two
    // equal pieces (C, D).
    let map = painted(
        &[
            "SSSSSSSSSSSSSSSS",
            "SAAAAASSSBBSSSSS",
            "SAAAAASSSSSSSSSS",
            "SAAAAASSSSSSSSSS",
            "SSSSSSSSSSSSSSSS",
            "SCCCCSSSSSDDDDSS",
            "SCCCCSSSSSDDDDSS",
            "SSSSSSSSSSSSSSSS",
        ],
        &[('A', "GER"), ('B', "GER"), ('C', "FRA"), ('D', "FRA")],
    );
    let scene = Scene::new(map.clone());
    let spots = |tag: &str| -> Vec<u32> {
        scene
            .labels
            .countries
            .iter()
            .filter(|s| s.key == tag)
            .map(|s| {
                map.province_at(s.anchor.x as u32, s.anchor.y as u32)
                    .unwrap()
            })
            .collect()
    };
    assert_eq!(spots("GER"), vec![1], "only the largest piece");
    let mut fra = spots("FRA");
    fra.sort();
    assert_eq!(fra, vec![3, 4], "both halves of an evenly split country");
}

#[test]
fn country_label_follows_its_main_axis() {
    let map = painted(
        &[
            "SSSSSSSSSSSSSSSSSSSS",
            "SAASSSSSSSSSSSSSSSSS",
            "SAAAASSSSSSSSSSSSSSS",
            "SSAAAAASSSSSSSSBBBBS",
            "SSSSAAAAASSSSSSBBBBS",
            "SSSSSSAAAAASSSSBBBBS",
            "SSSSSSSSAAAAASSSSSSS",
            "SSSSSSSSSSAAAAASSSSS",
            "SSSSSSSSSSSSAAASSSSS",
            "SSSSSSSSSSSSSSSSSSSS",
        ],
        &[('A', "GER"), ('B', "FRA")],
    );
    let scene = Scene::new(map);
    let ger = scene.labels.country("GER").unwrap();
    // Running down to the right: turned clockwise, at most MAX_ANGLE.
    assert!(ger.angle > 0.3, "{}", ger.angle);
    assert!(ger.angle <= labels::MAX_ANGLE + 1e-6);
    assert!(ger.length > ger.thickness * 2.0, "{ger:?}");
    // A square piece stays level and straight.
    let fra = scene.labels.country("FRA").unwrap();
    assert!(fra.angle.abs() < 1e-3, "{}", fra.angle);
}

#[test]
fn turned_label_boxes() {
    use labels::LabelBox;
    let a = LabelBox::around(pos2(0.0, 0.0), vec2(100.0, 20.0), 0.5, 0.0);
    // A turned box's bounds are taller than the text, narrower than it.
    let r = a.bounds();
    assert!(r.height() > 20.0 && r.width() < 100.0, "{r:?}");
    let level = LabelBox::around(pos2(0.0, 0.0), vec2(100.0, 20.0), 0.0, 0.0);
    assert_eq!(
        level.bounds(),
        Rect::from_center_size(pos2(0.0, 0.0), vec2(100.0, 20.0))
    );
    let bent = LabelBox::around(pos2(0.0, 0.0), vec2(100.0, 20.0), 0.0, 0.002);
    assert!((bent.bounds().height() - (20.0 + 2.0 * 0.002 * 2500.0)).abs() < 1e-3);
    // Inside the turned box's bounds but clear of the box itself: no
    // overlap (a level label in the corner of a diagonal one's bounds).
    let corner = LabelBox::around(pos2(-40.0, 20.0), vec2(20.0, 8.0), 0.0, 0.0);
    assert!(r.intersects(corner.bounds()));
    assert!(!a.overlaps(&corner));
    assert!(a.overlaps(&LabelBox::around(
        pos2(10.0, 5.0),
        vec2(20.0, 8.0),
        0.0,
        0.0
    )));
}

#[test]
fn labels_do_not_overlap() {
    let scene = Scene::new(common::map());
    let view = Rect::from_min_size(pos2(0.0, 0.0), vec2(300.0, 200.0));
    for zoom in [8.0, 20.0, 40.0] {
        let mut cam = MapCamera::new(vec2(12.0, 6.0), true);
        cam.zoom = zoom;
        cam.center = vec2(5.0, 2.5);
        let placed = labels::place(&scene.labels, &cam, view, &mut |t, _| {
            vec2(t.len() as f32 * 0.55, 1.2)
        });
        for (i, a) in placed.iter().enumerate() {
            for b in &placed[i + 1..] {
                assert!(!a.shape.overlaps(&b.shape), "{a:?} overlaps {b:?}");
            }
        }
        if zoom >= 40.0 {
            assert!(placed.iter().any(|p| p.kind == LabelKind::State));
        }
    }
}

#[test]
fn legend_lists_owners() {
    let scene = Scene::new(common::map());
    let legend = modes::legend(&scene, MapMode::Political);
    let labels: Vec<_> = legend.entries.iter().map(|e| e.label.as_str()).collect();
    assert!(labels.contains(&"Country GER"), "{labels:?}");
    assert!(legend.note.is_some());
}
