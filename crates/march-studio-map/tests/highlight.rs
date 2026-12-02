//! The filter-preview highlight on the map (no GPU): which provinces it
//! marks in the lookup tables, the count badge, fitting the camera and the
//! request from `StudioCtx`.

mod common;

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use march_studio_map::scene::{FLAG_HIGHLIGHT, FLAG_SELECTED};
use march_studio_map::{MapMode, MapView, Scene};
use march_studio_ui::{Highlight, MapHighlight, Picked, Theme, ThemeKind};

fn flagged(t: &march_studio_map::Tables) -> Vec<usize> {
    (0..t.info.len())
        .filter(|&i| t.info[i][3] & FLAG_HIGHLIGHT != 0)
        .collect()
}

#[test]
fn highlight_marks_provinces_of_states_provinces_and_countries() {
    let scene = Scene::new(common::map());
    assert_eq!(
        scene.highlight_provinces(&Picked::States(vec![10, 12, 999])),
        [1, 2, 4]
    );
    assert_eq!(
        scene.highlight_provinces(&Picked::Provinces(vec![5, 3])),
        [3, 5]
    );
    assert_eq!(
        scene.highlight_provinces(&Picked::Countries(vec!["GER".into()])),
        [1, 2, 3]
    );
    assert_eq!(scene.highlight_provinces(&Picked::State(13)), [5]);
    let mut t = scene.tables(MapMode::Political, Some(&scene.select(4)));
    scene.mark_highlight(&mut t, &[1, 2]);
    assert_eq!(flagged(&t), [1, 2]);
    // Selection and highlight are independent flags.
    assert_ne!(t.info[4][3] & FLAG_SELECTED, 0);
    scene.mark_highlight(&mut t, &[]);
    assert!(flagged(&t).is_empty());
    assert_ne!(t.info[4][3] & FLAG_SELECTED, 0);
}

fn harness(view: MapView, kind: ThemeKind) -> Harness<'static, MapView> {
    let mut h = Harness::builder()
        .with_size(egui::vec2(900.0, 600.0))
        .with_context_setup(move |ctx| {
            march_studio_ui::install_fonts(ctx);
            Theme::get(kind).apply(ctx);
        })
        .build_ui_state(|ui, v: &mut MapView| v.show(ui), view);
    h.run_steps(3);
    h
}

#[test]
fn view_draws_highlight_with_badge_and_keeps_it_across_modes() {
    let mut h = harness(MapView::with_map(common::map()), ThemeKind::Wartime);
    h.state_mut()
        .set_highlight(Some(Highlight::new(Picked::States(vec![10, 12]))));
    h.run_steps(2);
    assert_eq!(flagged(h.state().tables().unwrap()), [1, 2, 4]);
    h.get_by_label("2 states match");
    // A mode switch rebuilds the tables: the highlight stays.
    h.state_mut().set_mode(MapMode::States);
    h.run_steps(2);
    assert_eq!(flagged(h.state().tables().unwrap()), [1, 2, 4]);
    // Clearing removes flags and badge.
    h.state_mut().set_highlight(None);
    h.run_steps(2);
    assert!(flagged(h.state().tables().unwrap()).is_empty());
    assert!(h.query_by_label("2 states match").is_none());
}

#[test]
fn fit_highlight_frames_the_matches() {
    let mut h = harness(MapView::with_map(common::map()), ThemeKind::Slate);
    let whole = h.state().camera().zoom;
    h.state_mut()
        .set_highlight(Some(Highlight::new(Picked::Provinces(vec![5]))));
    h.state_mut().fit_highlight();
    h.run_steps(60);
    let cam = h.state().camera();
    // The test map is tiny: the whole map is already at the zoom limit.
    assert!(cam.zoom >= whole, "not zoomed out: {} >= {whole}", cam.zoom);
    let island = h.state().province_on_screen(5).unwrap();
    let view = h.state().view_rect();
    assert!(
        (island - view.center()).length() < view.width() * 0.2,
        "{island:?} near {:?}",
        view.center()
    );
}

#[test]
fn request_from_the_studio_is_followed() {
    let mut req = MapHighlight::default();
    let mut view = MapView::with_map(common::map());
    req.set(Some(Highlight::new(Picked::Countries(vec!["FRA".into()]))));
    req.show_on_map();
    assert!(req.take_show(), "the shell opens the map tab");
    view.sync_highlight(&mut req);
    assert_eq!(view.highlight().map(|h| h.len()), Some(1));
    assert!(view.fit_pending(), "the view fits on its next frame");
    let mut h = harness(view, ThemeKind::Wartime);
    h.run_steps(2);
    assert!(!h.state().fit_pending());
    assert_eq!(flagged(h.state().tables().unwrap()), [4, 5]);
    h.get_by_label("1 country matches");
    // Dismissing on the map clears the request.
    h.state_mut().dismiss_highlight();
    h.state_mut().sync_highlight(&mut req);
    assert!(req.get().is_none());
    assert!(h.state().highlight().is_none());
}
