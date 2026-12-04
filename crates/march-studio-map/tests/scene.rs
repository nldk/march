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
/// its own state (a core of its owner); `owners` gives each letter's owner.
fn painted(rows: &[&str], owners: &[(char, &str)]) -> Arc<Map> {
    painted_with(rows, owners, |_| {})
}

/// [`painted`], with `edit` changing the input first (capitals, cores).
/// Letter `n` of `owners` is province and state `n + 1`.
fn painted_with(
    rows: &[&str],
    owners: &[(char, &str)],
    edit: impl FnOnce(&mut MapInput),
) -> Arc<Map> {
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
    let mut input = MapInput {
        image: common::image(rows),
        provinces,
        states,
        countries: tags
            .iter()
            .map(|t| common::country(t, [100, 100, 100]))
            .collect(),
        wrap_x: false,
        ..MapInput::default()
    };
    edit(&mut input);
    Arc::new(Map::build(input))
}

/// Where `tag`'s full and its lighter (colony) labels are: the province
/// under each anchor.
fn label_spots(scene: &Scene, tag: &str) -> (Vec<u32>, Vec<u32>) {
    let at = |s: &labels::LabelSpot| {
        scene
            .map
            .province_at(s.anchor.x as u32, s.anchor.y as u32)
            .unwrap()
    };
    let mut full = Vec::new();
    let mut light = Vec::new();
    for s in scene.labels.countries.iter().filter(|s| s.key == tag) {
        if s.secondary {
            light.push(at(s));
        } else {
            full.push(at(s));
        }
    }
    full.sort();
    light.sort();
    (full, light)
}

/// A homeland (A, the capital) and a colony four times its size (B, no
/// cores), split by sea.
const EMPIRE: &[&str] = &[
    "SSSSSSSSSSSSSSSSSS",
    "SAAASSBBBBBBBBBBSS",
    "SAAASSBBBBBBBBBBSS",
    "SSSSSSBBBBBBBBBBSS",
    "SSSSSSBBBBBBBBBBSS",
    "SSSSSSSSSSSSSSSSSS",
];

#[test]
fn country_label_sits_on_the_capital_landmass() {
    let map = painted_with(EMPIRE, &[('A', "FRA"), ('B', "FRA")], |input| {
        input.states[1].cores.clear();
        input.countries[0].capital = Some(1);
    });
    let scene = Scene::new(map);
    let (full, light) = label_spots(&scene, "FRA");
    assert_eq!(full, vec![1], "the homeland, not the larger colony");
    assert_eq!(light, vec![2], "the colony gets a lighter label");
}

#[test]
fn without_a_capital_the_core_landmass_is_home() {
    let map = painted_with(EMPIRE, &[('A', "FRA"), ('B', "FRA")], |input| {
        input.states[1].cores.clear();
    });
    let scene = Scene::new(map);
    assert_eq!(label_spots(&scene, "FRA").0, vec![1]);
    // Without cores either: the largest piece.
    let map = painted_with(EMPIRE, &[('A', "FRA"), ('B', "FRA")], |input| {
        input.states[0].cores.clear();
        input.states[1].cores.clear();
    });
    let scene = Scene::new(map);
    assert_eq!(label_spots(&scene, "FRA").0, vec![2]);
}

#[test]
fn a_second_full_label_needs_cores_and_size() {
    // GER: home (A, capital) and an island a third its size (B, cores):
    // no label (smaller than the homeland). FRA: two equal pieces with
    // cores (C, D): both full.
    let map = painted_with(
        &[
            "SSSSSSSSSSSSSSSS",
            "SAAAAASSSBBBBBSS",
            "SAAAAASSSSSSSSSS",
            "SAAAAASSSSSSSSSS",
            "SSSSSSSSSSSSSSSS",
            "SCCCCSSSSSDDDDSS",
            "SCCCCSSSSSDDDDSS",
            "SSSSSSSSSSSSSSSS",
        ],
        &[('A', "GER"), ('B', "GER"), ('C', "FRA"), ('D', "FRA")],
        |input| input.countries[0].capital = Some(1),
    );
    let scene = Scene::new(map);
    assert_eq!(label_spots(&scene, "GER"), (vec![1], vec![]));
    assert_eq!(label_spots(&scene, "FRA"), (vec![3, 4], vec![]));
}

#[test]
fn thin_country_gets_a_smaller_label() {
    let labels = labels::Labels {
        countries: vec![labels::LabelSpot {
            kind: LabelKind::Country,
            text: "NORWAY".into(),
            anchor: pos2(50.0, 50.0),
            extent: vec2(80.0, 12.0),
            weight: 900,
            key: "NOR".into(),
            angle: 0.0,
            length: 80.0,
            thickness: 12.0,
            bend: 0.0,
            secondary: false,
        }],
        states: Vec::new(),
    };
    let view = Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 300.0));
    let mut cam = MapCamera::new(vec2(100.0, 100.0), false);
    cam.zoom = 1.0;
    cam.center = vec2(50.0, 50.0);
    let placed = labels::place(&labels, &cam, view, &mut |t, _| {
        vec2(t.len() as f32 * 0.7, 1.2)
    });
    // 80 points long asks for size ~14, but the land is 12 points thick:
    // the label shrinks to fit instead of disappearing.
    assert_eq!(placed.len(), 1, "{placed:?}");
    assert!(placed[0].size * 1.2 <= 12.0 * 1.25, "{}", placed[0].size);
}

#[test]
fn crowded_label_shrinks_before_it_is_dropped() {
    let spot = |text: &str, key: &str, y: f32, length: f32, thickness: f32| labels::LabelSpot {
        kind: LabelKind::Country,
        text: text.into(),
        anchor: pos2(50.0, y),
        extent: vec2(length, thickness),
        weight: (length * thickness) as u32,
        key: key.into(),
        angle: 0.0,
        length,
        thickness,
        bend: 0.0,
        secondary: false,
    };
    let labels = labels::Labels {
        countries: vec![
            spot("AAAA", "AAA", 50.0, 80.0, 30.0),
            spot("NORWAY", "NOR", 70.0, 100.0, 40.0),
        ],
        states: Vec::new(),
    };
    let view = Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 300.0));
    let mut cam = MapCamera::new(vec2(100.0, 100.0), false);
    cam.zoom = 1.0;
    cam.center = vec2(50.0, 50.0);
    let placed = labels::place(&labels, &cam, view, &mut |t, _| {
        vec2(t.len() as f32 * 0.7, 1.2)
    });
    assert_eq!(placed.len(), 2, "{placed:?}");
    let nor = &placed[1];
    // Its natural size (~17) would overlap AAAA; a smaller one does not.
    assert!(
        nor.size < 15.0 && nor.size >= labels::MIN_COUNTRY_SIZE,
        "{}",
        nor.size
    );
    assert!(!placed[0].shape.overlaps(&nor.shape));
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

#[test]
fn map_colours_follow_mod_owner() {
    // A mod's setup gives state 10 (provinces 1 and 2) to France: its colour,
    // the owner borders, France's label, the hover card and the legend
    // follow; without the override everything is the game's again.
    let mut scene = Scene::new(common::map());
    let ger = [90, 90, 90, 255];
    let fra = [40, 60, 200, 255];
    let t = scene.tables(MapMode::Political, None);
    assert_eq!(t.colors[1], ger);
    let fra_index = scene.owner_index("FRA");
    assert_ne!(t.info[1][1], fra_index);
    let fra_label = |s: &Scene| {
        s.labels
            .countries
            .iter()
            .filter(|l| l.key == "FRA")
            .map(|l| l.weight)
            .sum::<u32>()
    };
    let before = fra_label(&scene);

    let mut over = march_map::StateOverride::new();
    let mut s = scene.map.state(10).unwrap().clone();
    s.owner = Some("FRA".into());
    over.insert(10, s);
    scene.set_state_override(Some(Arc::new(over)));
    let t = scene.tables(MapMode::Political, None);
    assert_eq!(t.colors[1], fra, "province 1 in France's colour");
    assert_eq!(t.colors[3], ger, "the rest of Germany stays");
    assert_eq!(t.info[1][1], fra_index, "owner border moves");
    assert!(
        fra_label(&scene) > before,
        "France's label covers more land"
    );
    let card = march_studio_map::card::hover_card(&scene, MapMode::Political, 2).unwrap();
    assert_eq!(card.owner.unwrap().0, "Country FRA (FRA)");
    assert_eq!(scene.select(2).owner.as_deref(), Some("FRA"));
    let legend = modes::legend(&scene, MapMode::Political);
    let fra_entry = legend
        .entries
        .iter()
        .find(|e| e.label == "Country FRA")
        .unwrap();
    assert_eq!(fra_entry.value.as_deref(), Some("3 states"));

    // A tag the map does not know still gets its own borders.
    let mut over = march_map::StateOverride::new();
    let mut s = scene.map.state(10).unwrap().clone();
    s.owner = Some("NEW".into());
    over.insert(10, s);
    scene.set_state_override(Some(Arc::new(over)));
    let t = scene.tables(MapMode::Political, None);
    assert_ne!(scene.owner_index("NEW"), 0);
    assert_eq!(t.info[1][1], scene.owner_index("NEW"));

    scene.set_state_override(None);
    let t = scene.tables(MapMode::Political, None);
    assert_eq!(t.colors[1], ger);
    assert_eq!(fra_label(&scene), before);
}

#[test]
fn moved_province_and_new_state_in_the_tables() {
    // Province 2 leaves state 10 for a new state 99: the state id the
    // shader draws state borders from, the selection, the state colours
    // and the state labels follow.
    let mut scene = Scene::new(common::map());
    assert_eq!(scene.tables(MapMode::States, None).info[2][0], 10);
    let mut over = march_map::StateOverride::new();
    let mut s10 = scene.map.state(10).unwrap().clone();
    s10.provinces.retain(|p| *p != 2);
    let mut new = s10.clone();
    new.id = 99;
    new.name = "Kempen".into();
    new.provinces = vec![2];
    over.insert(10, s10);
    over.insert(99, new);
    scene.set_state_override(Some(Arc::new(over)));
    let t = scene.tables(MapMode::States, None);
    assert_eq!(t.info[2][0], 99);
    assert_eq!(t.info[1][0], 10);
    assert_ne!(t.colors[1], t.colors[2]);
    assert_eq!(scene.select(2).state, Some(99));
    assert_eq!(scene.highlighted(&scene.select(2)), vec![2]);
    assert!(
        scene.labels.state(99).is_some(),
        "the new state has a label"
    );
}
