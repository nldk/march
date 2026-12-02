//! The Map tab in the shell (Studio part 2): without a game install it
//! explains; with a map, selections go both ways between the map, the
//! Hierarchy and the Inspector, and the mode and camera are remembered.

use egui::{Event, Modifiers, PointerButton, Pos2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use march_studio::Studio;
use march_studio::actions::Action;
use march_studio::layout::{STATE_DIR, Tab};
use march_studio::panels::map::{MAP_FILE, load_saved};
use march_studio::settings::{RecentProjects, Settings};
use march_studio::testing::{MAP_GAME, loaded_map, project, toolchain};
use march_studio_map::MapMode;
use march_studio_ui::Selection;

fn map_project() -> tempfile::TempDir {
    let toml = format!(
        "[mod]\nname = \"Map Mod\"\nid = \"mapmod\"\nversion = \"1.0.0\"\ngame = \"{MAP_GAME}\"\ngame_version = \"1.*\"\n"
    );
    project(&[
        ("mod.toml", toml.as_str()),
        (
            "src/main.march",
            "event Hello for Country {\n    title = \"Hi\"\n}\n",
        ),
    ])
}

fn harness(studio: Studio) -> Harness<'static, Studio> {
    Harness::builder()
        .with_size([1280.0, 800.0])
        .with_accessibility_check(false)
        .build_ui_state(|ui, s: &mut Studio| s.ui(ui), studio)
}

fn open(dir: &std::path::Path, with_map: bool) -> Harness<'static, Studio> {
    let mut s = Studio::new(
        Settings::default(),
        RecentProjects::default(),
        toolchain().0,
    );
    s.open_project(dir).unwrap();
    if with_map {
        s.project_mut()
            .unwrap()
            .map_panel_mut()
            .set_loaded(loaded_map());
    }
    let mut h = harness(s);
    h.run_steps(4);
    h
}

fn open_map(h: &mut Harness<'_, Studio>) {
    h.state_mut().queue(Action::OpenMap);
    h.run_steps(6);
}

fn selection(h: &Harness<'_, Studio>) -> Selection {
    h.state().project().unwrap().selection.clone()
}

fn press(h: &mut Harness<'_, Studio>, pos: Pos2, pressed: bool, modifiers: Modifiers) {
    h.event(Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers,
    });
}

fn click_at(h: &mut Harness<'_, Studio>, pos: Pos2, modifiers: Modifiers) {
    h.event(Event::ModifiersChanged(modifiers));
    h.hover_at(pos);
    h.step();
    press(h, pos, true, modifiers);
    h.step();
    press(h, pos, false, modifiers);
    h.step();
    h.event(Event::ModifiersChanged(Modifiers::NONE));
    h.run_steps(3);
}

/// The Hierarchy's row with this label (the leftmost; the map's own
/// toolbar has a "States" mode too).
fn hierarchy_row<'h>(h: &'h Harness<'_, Studio>, label: &'h str) -> egui_kittest::Node<'h> {
    h.get_all_by_label(label)
        .min_by(|a, b| a.rect().left().total_cmp(&b.rect().left()))
        .unwrap()
}

fn province_pos(h: &Harness<'_, Studio>, province: u32) -> Pos2 {
    h.state()
        .project()
        .unwrap()
        .map_panel()
        .view()
        .province_on_screen(province)
        .unwrap()
}

#[test]
fn map_tab_without_install_explains() {
    let p = map_project();
    let mut h = open(p.path(), false);
    // The Hierarchy offers the map; the tab says why there is none.
    h.get_by_label_contains("Map & setup");
    open_map(&mut h);
    h.get_by_label("Game not found");
    h.get_by_label_contains("Everything else in the Studio works without it");
    assert!(
        h.state()
            .project()
            .unwrap()
            .map_panel()
            .view()
            .unavailable_reason()
            .is_some()
    );
}

#[test]
fn show_on_map_opens_the_map_tab() {
    let p = map_project();
    let mut h = open(p.path(), true);
    let has_map = |h: &mut Harness<'_, Studio>| {
        h.state_mut()
            .project_mut()
            .unwrap()
            .dock_mut()
            .find_tab(&Tab::Map)
            .is_some()
    };
    assert!(!has_map(&mut h));
    let highlight = &mut h.state_mut().project_mut().unwrap().highlight;
    highlight.set(Some(march_studio_ui::Highlight::new(
        march_studio_ui::Picked::States(vec![10, 11]),
    )));
    highlight.show_on_map();
    h.run_steps(4);
    assert!(has_map(&mut h));
}

#[test]
fn games_without_a_map_have_no_map_group() {
    let p = project(&[("src/main.march", "event Hello for Country {\n}\n")]);
    let mut h = open(p.path(), false);
    assert!(h.query_by_label_contains("Map & setup").is_none());
    open_map(&mut h);
    h.get_by_label("No map for this game");
}

#[test]
fn selection_round_trips_between_map_and_inspector() {
    let p = map_project();
    let mut h = open(p.path(), true);
    open_map(&mut h);

    // A click on the map selects the state; the Inspector shows its card.
    let at = province_pos(&h, 2);
    click_at(&mut h, at, Modifiers::NONE);
    assert_eq!(selection(&h), Selection::State(10));
    h.run_steps(3);
    h.get_by_label("Owned by Belgium");

    // Alt+click: the province alone.
    let at = province_pos(&h, 4);
    click_at(&mut h, at, Modifiers::ALT);
    assert_eq!(selection(&h), Selection::Province(4));
    let view = h.state().project().unwrap().map_panel().view();
    assert_eq!(view.selection().unwrap().province, 4);
    assert_eq!(view.selection().unwrap().state, None);

    // A chip in the Inspector selects the province's state, on the map too.
    h.get_by_label("Select state 12 (Holland)").click();
    h.run_steps(4);
    assert_eq!(selection(&h), Selection::State(12));
    let view = h.state().project().unwrap().map_panel().view();
    assert_eq!(view.selection().unwrap().state, Some(12));

    // Selecting a declaration clears the map's selection.
    h.state_mut().queue(Action::Select(Selection::None));
    h.run_steps(4);
    assert!(
        h.state()
            .project()
            .unwrap()
            .map_panel()
            .view()
            .selection()
            .is_none()
    );
}

#[test]
fn hierarchy_lists_select_and_fly_to_states() {
    let p = map_project();
    let mut h = open(p.path(), true);
    open_map(&mut h);
    let start = h
        .state()
        .project()
        .unwrap()
        .map_panel()
        .view()
        .camera()
        .zoom;

    // Open the States list; a click selects (Inspector card), a
    // double-click shows it on the map.
    hierarchy_row(&h, "States").click();
    h.run_steps(3);
    h.get_by_label("Wallonia").click();
    h.run_steps(4);
    assert_eq!(selection(&h), Selection::State(11));
    h.get_by_label("Owned by Belgium");
    let view = h.state().project().unwrap().map_panel().view();
    assert_eq!(view.selection().unwrap().state, Some(11));
    h.run_steps(30);
    let cam = h
        .state()
        .project()
        .unwrap()
        .map_panel()
        .view()
        .camera()
        .clone();
    // The test map is tiny: flying there shows as zooming in on it.
    assert!(
        cam.zoom > start * 1.5,
        "the camera flew to Wallonia: zoom {start} → {}",
        cam.zoom
    );

    // Countries: double-click shows the country (and opens the tab).
    hierarchy_row(&h, "Countries").click();
    h.run_steps(3);
    hierarchy_row(&h, "Netherlands").click();
    h.step();
    hierarchy_row(&h, "Netherlands").click();
    h.run_steps(4);
    let dock = h.state_mut().project_mut().unwrap().dock_mut();
    assert!(dock.find_tab(&Tab::Map).is_some());
    assert_eq!(selection(&h), Selection::Country("HOL".into()));
    h.get_by_label("1 state");
}

#[test]
fn map_mode_and_camera_are_remembered_per_project() {
    let p = map_project();
    {
        let mut h = open(p.path(), true);
        open_map(&mut h);
        {
            let view = h
                .state_mut()
                .project_mut()
                .unwrap()
                .map_panel_mut()
                .view_mut();
            view.set_mode(MapMode::States);
            let rect = view.view_rect();
            view.camera_mut().zoom_at(rect, rect.center(), 2.0);
        }
        h.run_steps(40);
        h.state_mut().close_project();
    }
    let saved = load_saved(p.path()).expect("saved on close");
    assert!(p.path().join(STATE_DIR).join(MAP_FILE).is_file());
    assert_eq!(saved.mode, "States");

    let mut h = open(p.path(), true);
    assert!(
        h.state_mut()
            .project_mut()
            .unwrap()
            .dock_mut()
            .find_tab(&Tab::Map)
            .is_some(),
        "the Map tab is in the saved layout"
    );
    h.run_steps(6);
    let view = h.state().project().unwrap().map_panel().view();
    assert_eq!(view.mode(), MapMode::States);
    assert!(
        (view.camera().target_zoom() - saved.zoom).abs() < 1e-3,
        "{} vs {}",
        view.camera().target_zoom(),
        saved.zoom
    );
    let _ = Tab::Map;
}

/// Studio part 4, track E: the Army mode over the map — a counter per
/// province holding divisions; dragging one moves them in the setup's text.
#[test]
fn army_mode_drag_moves_divisions() {
    let toml = format!(
        "[mod]\nname = \"Map Mod\"\nid = \"mapmod\"\nversion = \"1.0.0\"\ngame = \"{MAP_GAME}\"\ngame_version = \"1.*\"\n"
    );
    let setup = "setup BEL {\n    army {\n        template Infanterie {\n            regiments = [[infantry, infantry]]\n        }\n        division \"1e Infanterie\" { template = Infanterie; at = Province(1) }\n    }\n}\n";
    let p = project(&[("mod.toml", toml.as_str()), ("src/setup.march", setup)]);
    let mut h = open(p.path(), true);
    open_map(&mut h);
    h.get_by_label("Army").click();
    h.run_steps(4);
    let panel = h.state().project().unwrap().map_panel();
    assert_eq!(panel.edit(), march_studio::panels::map::MapEdit::Army);
    let counters = panel.army().overlay.counters();
    assert_eq!(counters.len(), 1, "one counter: {counters:?}");
    assert_eq!(counters[0].province, 1);
    let map = panel.view().map().unwrap().clone();
    let from = panel
        .army()
        .overlay
        .counter_rect(&map, panel.view().camera(), panel.view().view_rect(), 1)
        .unwrap()
        .center();
    let to = province_pos(&h, 4);
    h.hover_at(from);
    h.step();
    press(&mut h, from, true, Modifiers::NONE);
    h.step();
    for i in 1..=8 {
        h.hover_at(from + (to - from) * (i as f32 / 8.0));
        h.step();
    }
    press(&mut h, to, false, Modifiers::NONE);
    h.run_steps(4);
    let doc = h
        .state()
        .project()
        .unwrap()
        .ws
        .document(std::path::Path::new("src/setup.march"))
        .unwrap()
        .text
        .clone();
    assert!(doc.contains("at = Province(4)"), "{doc}");
    // Setup and Army are one toolbar choice: Setup takes the overlay over.
    use march_studio::panels::map::MapEdit;
    h.get_by_label("Setup").click();
    h.run_steps(4);
    let panel = h.state().project().unwrap().map_panel();
    assert_eq!(panel.edit(), MapEdit::Setup);
    assert!(panel.setup_mode());
    assert!(h.query_by_label("Place division").is_none(), "no army card");
    // Back to Army (from Setup): its counters are drawn again.
    h.state_mut()
        .project_mut()
        .unwrap()
        .map_panel_mut()
        .set_edit(MapEdit::Army);
    h.run_steps(4);
    let panel = h.state().project().unwrap().map_panel();
    assert_eq!(panel.edit(), MapEdit::Army);
    assert!(!panel.setup_mode());
    assert!(h.query_by_label_contains("Place division").is_some());
    let from = province_pos(&h, 4);
    let counter = {
        let panel = h.state().project().unwrap().map_panel();
        let map = panel.view().map().unwrap().clone();
        panel
            .army()
            .overlay
            .counter_rect(&map, panel.view().camera(), panel.view().view_rect(), 4)
            .unwrap()
            .center()
    };
    // The counter takes the drag (the army overlay is in the slot).
    let to = province_pos(&h, 1);
    h.hover_at(counter);
    h.step();
    press(&mut h, counter, true, Modifiers::NONE);
    h.step();
    for i in 1..=8 {
        h.hover_at(counter + (to - counter) * (i as f32 / 8.0));
        h.step();
    }
    press(&mut h, to, false, Modifiers::NONE);
    h.run_steps(4);
    let _ = from;
    let doc = &h
        .state()
        .project()
        .unwrap()
        .ws
        .document(std::path::Path::new("src/setup.march"))
        .unwrap()
        .text;
    assert!(doc.contains("at = Province(1)"), "{doc}");
    // Off: the map modes only.
    h.state_mut()
        .project_mut()
        .unwrap()
        .map_panel_mut()
        .set_edit(MapEdit::View);
    h.run_steps(3);
    assert_eq!(
        h.state().project().unwrap().map_panel().edit(),
        MapEdit::View
    );
    assert!(h.query_by_label_contains("Place division").is_none());
}
