//! The map view driven like a user would (egui_kittest, no GPU): the CPU
//! side (hover, selection, cards, messages) works without the renderer.

mod common;

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use march_studio_map::{MapView, Unavailable};
use march_studio_ui::{Theme, ThemeKind};

fn harness(view: MapView) -> Harness<'static, MapView> {
    let mut h = Harness::builder()
        .with_size(egui::vec2(900.0, 600.0))
        .with_context_setup(|ctx| {
            march_studio_ui::install_fonts(ctx);
            Theme::get(ThemeKind::Wartime).apply(ctx);
        })
        .build_ui_state(|ui, v: &mut MapView| v.show(ui), view);
    h.run_steps(3);
    h
}

#[test]
fn map_without_install_explains() {
    let h = harness(MapView::unavailable(Unavailable::no_install()));
    h.get_by_label("Game not found");
    assert!(
        h.query_by_label_contains("MARCH_GAME_DIR").is_some(),
        "the message says how to point the Studio at the game"
    );
}

#[test]
fn uninitialised_renderer_explains() {
    let h = harness(MapView::with_map(common::map()));
    assert!(h.query_by_label_contains("not set up").is_some());
    // The CPU side works: the map is framed and the toolbar is there.
    assert!(h.state().camera().zoom > 1.0);
    assert!(h.query_all_by_label("Political").count() > 0);
}

#[test]
fn click_selects_state() {
    let mut h = harness(MapView::with_map(common::map()));
    let at = h.state().province_on_screen(4).unwrap();
    h.hover_at(at);
    h.run_steps(2);
    assert_eq!(h.state().hovered(), Some(4));
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        });
        h.run_steps(1);
    }
    h.run_steps(2);
    let sel = h.state().selection().cloned().expect("selected");
    assert_eq!(sel.state, Some(12));
    assert_eq!(sel.owner.as_deref(), Some("FRA"));
    let t = h.state().tables().unwrap();
    assert_ne!(t.info[4][3] & march_studio_map::scene::FLAG_SELECTED, 0);
    // Escape clears.
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    assert!(h.state().selection().is_none());
}

#[test]
fn hover_card_names_state() {
    let mut h = harness(MapView::with_map(common::map()));
    let at = h.state().province_on_screen(1).unwrap();
    h.hover_at(at);
    h.run_steps(3);
    h.get_by_label("State 10 · State 10");
    h.get_by_label("Country GER (GER)");
    assert!(h.query_by_label_contains("plains").is_some());
}

#[test]
fn mode_buttons_switch_mode() {
    let mut h = harness(MapView::with_map(common::map()));
    h.get_by_label("States").click();
    h.run_steps(2);
    assert_eq!(h.state().mode(), march_studio_map::MapMode::States);
}

fn click(h: &mut Harness<'static, MapView>, at: egui::Pos2) {
    h.hover_at(at);
    h.run_steps(1);
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        });
        h.run_steps(1);
    }
}

#[test]
fn pick_mode_reports_clicks_without_selecting() {
    let mut view = MapView::with_map(common::map());
    view.set_pick_mode(true);
    let mut h = harness(view);
    let at = h.state().province_on_screen(4).unwrap();
    click(&mut h, at);
    assert!(h.state().selection().is_none());
    assert_eq!(h.state_mut().take_clicked(), Some(4));
    assert_eq!(h.state_mut().take_clicked(), None);
}

#[test]
fn marked_and_dimmed_reach_tables() {
    use march_studio_map::scene::FLAG_SELECTED;
    let mut view = MapView::with_map(common::map());
    view.set_marked(Some(vec![1, 2, 5]));
    let mut dimmed = vec![false; 9];
    dimmed[4] = true;
    view.set_dimmed(Some(std::sync::Arc::new(dimmed)));
    let mut h = harness(view);
    let t = h.state().tables().unwrap().clone();
    for p in [1, 2, 5] {
        assert_ne!(t.info[p][3] & FLAG_SELECTED, 0, "province {p} marked");
    }
    assert_eq!(t.info[4][3] & FLAG_SELECTED, 0);
    let c = t.colors[4];
    assert!(c[0].abs_diff(c[1]) < 8, "dimmed province is grey: {c:?}");
    assert_ne!(t.colors[1], c);
    // Changing the marks rebuilds the tables.
    h.state_mut().set_marked(Some(vec![4]));
    h.run_steps(1);
    let t = h.state().tables().unwrap();
    assert_ne!(t.info[4][3] & FLAG_SELECTED, 0);
    assert_eq!(t.info[1][3] & FLAG_SELECTED, 0);
}
