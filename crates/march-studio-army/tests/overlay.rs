//! The Army layer through the map view's overlay seam (egui_kittest, no
//! GPU): counters per province, drag to move, click to select, place.

mod common;

use common::{FakeHost, setup_path};
use egui::{Event, PointerButton, Pos2, pos2};
use egui_kittest::Harness;
use march_map::*;
use march_studio_army::model::ArmyModel;
use march_studio_army::overlay::Counter;
use march_studio_army::{ArmyHost, ArmyLayer};
use march_studio_map::MapView;
use march_studio_ui::{Theme, ThemeKind};
use std::sync::Arc;

fn color(c: char) -> [u8; 3] {
    let n = c as u8;
    [n, n.wrapping_mul(3), 255 - n]
}

/// `A`=1, `B`=2 (state 10), `C`=4 (state 12), `S`=6 sea.
fn map() -> Arc<Map> {
    let rows = [
        "SSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSS",
        "SAABBSSCCSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSS",
        "SAABBSSCCSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSS",
        "SAABBSSCCSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSS",
        "SSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSS",
    ];
    let def = |c: char, id: ProvinceId, kind: ProvinceKind| ProvinceDef {
        id,
        color: color(c),
        kind,
        coastal: None,
        terrain: "plains".into(),
        continent: 1,
    };
    let state = |id: StateId, provinces: &[ProvinceId], owner: &str| State {
        id,
        key: format!("STATE_{id}"),
        name: format!("State {id}"),
        provinces: provinces.to_vec(),
        owner: Some(owner.into()),
        ..State::default()
    };
    Arc::new(Map::build(MapInput {
        image: RgbImage {
            width: 60,
            height: 5,
            pixels: rows.iter().flat_map(|r| r.chars().map(color)).collect(),
        },
        provinces: vec![
            def('A', 1, ProvinceKind::Land),
            def('B', 2, ProvinceKind::Land),
            def('C', 4, ProvinceKind::Land),
            def('S', 6, ProvinceKind::Sea),
        ],
        states: vec![state(10, &[1, 2], "BEL"), state(12, &[4], "FRA")],
        countries: vec![Country {
            tag: "BEL".into(),
            name: "Belgium".into(),
            color: [200, 160, 40],
            capital: Some(10),
        }],
        ..MapInput::default()
    }))
}

const TEXT: &str = r#"setup BEL {
    army {
        template Infanterie {
            regiments = [[infantry, infantry]]
        }
        division "1e Infanterie" { template = Infanterie; at = Province(1) }
        division "2e Infanterie" { template = Infanterie; at = Province(1) }
        division "3e Infanterie" { template = Infanterie; at = Province(2) }
    }
}
"#;

struct Tab {
    view: MapView,
    layer: ArmyLayer,
    host: FakeHost,
}

fn harness() -> Harness<'static, Tab> {
    let mut view = MapView::with_map(map());
    let mut layer = ArmyLayer::new();
    layer.decl = Some(setup_path("BEL"));
    view.set_overlay(Some(Box::new(layer.overlay.clone())));
    let mut h = Harness::builder()
        .with_size(egui::vec2(900.0, 500.0))
        .with_context_setup(|ctx| {
            march_studio_ui::install_fonts(ctx);
            Theme::get(ThemeKind::Wartime).apply(ctx);
        })
        .with_accessibility_check(false)
        .build_ui_state(
            |ui, s: &mut Tab| {
                s.layer.sync(&s.host);
                s.view.show(ui);
                s.layer.handle(&mut s.host);
            },
            Tab {
                view,
                layer,
                host: FakeHost::new(TEXT),
            },
        );
    h.run_steps(3);
    // Zoomed in: the map is larger than the view, so it can pan.
    let view = h.state().view.view_rect();
    h.state_mut()
        .view
        .camera_mut()
        .zoom_at(view, view.left_center() + egui::vec2(120.0, 0.0), 2.5);
    h.run_steps(90);
    h
}

fn counter_at(h: &Harness<'_, Tab>, province: ProvinceId) -> Pos2 {
    let s = h.state();
    let map = s.view.map().unwrap().clone();
    s.layer
        .overlay
        .counter_rect(&map, s.view.camera(), s.view.view_rect(), province)
        .expect("a counter")
        .center()
}

fn press(h: &mut Harness<'_, Tab>, at: Pos2, pressed: bool) {
    h.event(Event::PointerButton {
        pos: at,
        button: PointerButton::Primary,
        pressed,
        modifiers: Default::default(),
    });
    h.run_steps(1);
}

fn drag(h: &mut Harness<'_, Tab>, from: Pos2, to: Pos2) {
    h.event(Event::PointerMoved(from));
    h.run_steps(1);
    press(h, from, true);
    for i in 1..=8 {
        let t = i as f32 / 8.0;
        h.event(Event::PointerMoved(from + (to - from) * t));
        h.run_steps(1);
    }
    press(h, to, false);
    h.run_steps(2);
}

fn click(h: &mut Harness<'_, Tab>, at: Pos2) {
    h.event(Event::PointerMoved(at));
    h.run_steps(1);
    press(h, at, true);
    press(h, at, false);
    h.run_steps(2);
}

fn divisions(h: &Harness<'_, Tab>) -> Vec<u32> {
    ArmyModel::read(h.state().host.text(), &setup_path("BEL"))
        .unwrap()
        .army
        .unwrap()
        .data
        .divisions
        .iter()
        .map(|d| d.province)
        .collect()
}

#[test]
fn counters_per_province() {
    let h = harness();
    assert_eq!(
        h.state().layer.overlay.counters(),
        vec![
            Counter {
                province: 1,
                divisions: vec![0, 1]
            },
            Counter {
                province: 2,
                divisions: vec![2]
            },
        ]
    );
    let r = h.state().view.view_rect();
    assert!(r.contains(counter_at(&h, 1)), "drawn on the map");
}

#[test]
fn drag_counter_moves_division() {
    let mut h = harness();
    let camera = h.state().view.camera().center;
    let from = counter_at(&h, 1);
    let to = h.state().view.province_on_screen(4).unwrap();
    drag(&mut h, from, to);
    assert_eq!(
        divisions(&h),
        vec![4, 4, 2],
        "both divisions of the counter moved"
    );
    assert_eq!(h.state().host.ops.len(), 1, "one undo step");
    assert_eq!(
        h.state().view.camera().center,
        camera,
        "the map did not pan"
    );
    assert!(h.state().view.selection().is_none(), "nor select");
    assert_eq!(h.state().layer.overlay.selected(), Some(4));
    // Dropping on the sea changes nothing.
    let from = counter_at(&h, 2);
    let sea = pos2(from.x, h.state().view.view_rect().top() + 5.0);
    drag(&mut h, from, sea);
    assert_eq!(divisions(&h), vec![4, 4, 2]);
}

#[test]
fn dragging_elsewhere_pans_the_map() {
    let mut h = harness();
    let camera = h.state().view.camera().center;
    let at = h.state().view.province_on_screen(4).unwrap();
    drag(&mut h, at, at + egui::vec2(60.0, 0.0));
    assert_ne!(h.state().view.camera().center, camera);
    assert!(h.state().host.ops.is_empty());
}

#[test]
fn click_counter_selects() {
    let mut h = harness();
    let at = counter_at(&h, 2);
    click(&mut h, at);
    assert_eq!(h.state().layer.overlay.selected(), Some(2));
    assert!(
        h.state().view.selection().is_none(),
        "the map keeps its selection"
    );
    assert!(h.state().host.ops.is_empty());
}

#[test]
fn place_division_on_a_province() {
    let mut h = harness();
    h.state().layer.overlay.set_placing(true);
    // The sea: nothing, still placing.
    let r = h.state().view.view_rect();
    click(&mut h, pos2(r.center().x, r.top() + 5.0));
    assert!(h.state().layer.overlay.placing());
    let at = h.state().view.province_on_screen(4).unwrap();
    click(&mut h, at);
    assert_eq!(divisions(&h), vec![1, 1, 2, 4]);
    assert!(
        !h.state().layer.overlay.placing(),
        "one click, one division"
    );
    assert!(
        h.state()
            .host
            .text()
            .contains("division { template = Infanterie; at = Province(4) }")
    );
    // Esc stops placing.
    h.state().layer.overlay.set_placing(true);
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    assert!(!h.state().layer.overlay.placing());
}

#[test]
fn layer_without_army_has_no_counters() {
    let mut h = harness();
    h.state_mut().host.texts.insert(
        common::FILE.into(),
        "setup BEL {\n    stability = 50%\n}\n".into(),
    );
    h.run_steps(2);
    assert!(h.state().layer.overlay.counters().is_empty());
    let _ = h
        .state_mut()
        .host
        .source(std::path::Path::new(common::FILE));
}
