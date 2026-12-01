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
