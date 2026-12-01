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
                assert!(!a.rect.intersects(b.rect), "{a:?} overlaps {b:?}");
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
