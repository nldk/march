//! The Map tab's States mode in the shell (Studio part 5): painting
//! provinces into a state writes `provinces += [...]` (one drag, one undo
//! step), Alt+click picks the state painted into, Esc stops, Shift+click
//! selects provinces for "New state from N provinces", sea provinces are
//! not paintable, the Hierarchy marks new and changed states.

use egui::{Event, Key, Modifiers, PointerButton, Pos2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use march_studio::Studio;
use march_studio::actions::Action;
use march_studio::panels::hierarchy::{StateMark, state_rows};
use march_studio::panels::map::MapEdit;
use march_studio::settings::{RecentProjects, Settings};
use march_studio::testing::{MAP_GAME, loaded_map, project, toolchain};
use march_studio_map::MapMode;
use march_studio_setup::states::Target;
use march_studio_ui::Selection;
use std::path::Path;

const STATES_FILE: &str = "src/map.march";
const START: &str = "// The states.\n";

fn map_project(text: &str) -> tempfile::TempDir {
    map_project_with(text, &[])
}

/// A project with the states file and `more` files.
fn map_project_with(text: &str, more: &[(&str, &str)]) -> tempfile::TempDir {
    let toml = format!(
        "[mod]\nname = \"Map Mod\"\nid = \"mapmod\"\nversion = \"1.0.0\"\ngame = \"{MAP_GAME}\"\ngame_version = \"1.*\"\n"
    );
    let mut files = vec![
        ("mod.toml", toml.as_str()),
        (
            "src/main.march",
            "event Hello for Country {\n    title = \"Hi\"\n}\n",
        ),
        (STATES_FILE, text),
    ];
    files.extend_from_slice(more);
    project(&files)
}

/// Opens the map in States mode.
fn open_states(dir: &Path) -> Harness<'static, Studio> {
    open_states_on(dir, loaded_map())
}

/// Opens `map` in States mode.
fn open_states_on(dir: &Path, map: march_studio_map::Loaded) -> Harness<'static, Studio> {
    let mut s = Studio::new(
        Settings::default(),
        RecentProjects::default(),
        toolchain().0,
    );
    s.open_project(dir).unwrap();
    s.project_mut().unwrap().map_panel_mut().set_loaded(map);
    let mut h = Harness::builder()
        .with_size([1600.0, 1200.0])
        .with_accessibility_check(false)
        .build_ui_state(|ui, s: &mut Studio| s.ui(ui), s);
    h.run_steps(4);
    h.state_mut().queue(Action::OpenMap);
    h.run_steps(6);
    h.state_mut()
        .project_mut()
        .unwrap()
        .map_panel_mut()
        .set_edit(MapEdit::States);
    h.run_steps(4);
    h
}

fn paint_into(h: &mut Harness<'_, Studio>, t: Option<Target>) {
    h.state_mut()
        .project_mut()
        .unwrap()
        .map_panel_mut()
        .states_mut()
        .painting = t;
    h.run_steps(2);
}

fn painting(h: &Harness<'_, Studio>) -> Option<Target> {
    h.state()
        .project()
        .unwrap()
        .map_panel()
        .states()
        .painting
        .clone()
}

fn text(h: &Harness<'_, Studio>) -> String {
    let p = h.state().project().unwrap();
    p.ws.document(Path::new(STATES_FILE)).unwrap().text.clone()
}

/// The state a province is in, as the map shows it.
fn state_of(h: &Harness<'_, Studio>, province: u32) -> Option<u32> {
    let view = h.state().project().unwrap().map_panel().view();
    view.scene().unwrap().layered().state_of(province)
}

/// A point of the province on screen that the States card does not cover.
fn province_pos(h: &Harness<'_, Studio>, province: u32) -> Pos2 {
    let panel = h.state().project().unwrap().map_panel();
    let view = panel.view();
    let rect = view.view_rect().shrink(4.0);
    let card = panel.states().card_rect().map(|r| r.expand(4.0));
    let map = view.map().unwrap();
    let b = map.province(province).unwrap().bbox;
    let (x0, y0) = (b.x0 as f32, b.y0 as f32);
    let (w, h) = ((b.x1 - b.x0) as f32, (b.y1 - b.y0) as f32);
    (1..8)
        .flat_map(|i| (1..8).map(move |j| (x0 + w * i as f32 / 8.0, y0 + h * j as f32 / 8.0)))
        .map(|(x, y)| view.camera().to_screen(view.view_rect(), egui::pos2(x, y)))
        .find(|p| {
            rect.contains(*p)
                && card.is_none_or(|c| !c.contains(*p))
                && view
                    .camera()
                    .to_map(view.view_rect(), *p)
                    .is_some_and(|w| map.province_at(w.x as u32, w.y as u32) == Some(province))
        })
        .expect("a point of the province in view")
}

fn press(h: &mut Harness<'_, Studio>, pos: Pos2, pressed: bool, modifiers: Modifiers) {
    h.event(Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers,
    });
}

/// A primary drag through `points` (a click with one point).
fn drag(h: &mut Harness<'_, Studio>, points: &[Pos2], modifiers: Modifiers) {
    h.event(Event::ModifiersChanged(modifiers));
    h.hover_at(points[0]);
    h.step();
    press(h, points[0], true, modifiers);
    h.step();
    for p in &points[1..] {
        h.hover_at(*p);
        h.step();
    }
    press(h, *points.last().unwrap(), false, modifiers);
    h.step();
    h.event(Event::ModifiersChanged(Modifiers::NONE));
    h.run_steps(3);
}

#[test]
fn states_layer_shows_states_and_province_borders() {
    let p = map_project(START);
    let mut h = open_states(p.path());
    {
        let view = h.state().project().unwrap().map_panel().view();
        assert_eq!(view.mode(), MapMode::States);
        assert!(view.province_borders());
    }
    h.get_by_label("Painting into: Pick a state");
    // Off again: the map's own province borders.
    h.state_mut()
        .project_mut()
        .unwrap()
        .map_panel_mut()
        .set_edit(MapEdit::View);
    h.run_steps(3);
    let view = h.state().project().unwrap().map_panel().view();
    assert!(!view.province_borders());
    assert!(h.query_by_label_contains("Painting into").is_none());
}

#[test]
fn drag_moves_provinces_one_undo_step() {
    let p = map_project(START);
    let mut h = open_states(p.path());
    paint_into(&mut h, Some(Target::Game(12)));
    h.get_by_label("Painting into: Holland (12)");
    let a = province_pos(&h, 1);
    drag(&mut h, &[a], Modifiers::NONE);
    assert_eq!(
        text(&h),
        "// The states.\n\nsetup State(12) { // Holland\n    provinces += [Province(1)]\n}\n"
    );
    // The map follows at once.
    assert_eq!(state_of(&h, 1), Some(12));
    // Undo: the text and the map as before, in one step.
    {
        let ws = &mut h.state_mut().project_mut().unwrap().ws;
        assert!(ws.undo(Path::new(STATES_FILE)));
        assert_eq!(ws.document(Path::new(STATES_FILE)).unwrap().text, START);
        assert!(!ws.undo(Path::new(STATES_FILE)), "nothing more to undo");
    }
    h.run_steps(3);
    assert_eq!(state_of(&h, 1), Some(10));
}

/// The painted state stays drawn as selected when the selection changes
/// (a Hierarchy row, a click, the Inspector).
#[test]
fn painted_state_stays_marked_when_the_selection_changes() {
    let p = map_project(START);
    let mut h = open_states(p.path());
    paint_into(&mut h, Some(Target::Game(11)));
    let marked = |h: &Harness<'_, Studio>| {
        let view = h.state().project().unwrap().map_panel().view();
        view.marked().map(<[u32]>::to_vec)
    };
    assert_eq!(marked(&h), Some(vec![3]));
    h.state_mut().project_mut().unwrap().selection = Selection::State(12);
    h.run_steps(4);
    assert_eq!(marked(&h), Some(vec![3]));
    let a = province_pos(&h, 1);
    drag(&mut h, &[a], Modifiers::SHIFT);
    assert_eq!(marked(&h), Some(vec![3]));
}

#[test]
fn drag_over_several_provinces_is_one_edit_and_keeps_game_states() {
    let p = map_project(START);
    let mut h = open_states(p.path());
    paint_into(&mut h, Some(Target::Game(12)));
    let (a, b, d) = (
        province_pos(&h, 1),
        province_pos(&h, 2),
        province_pos(&h, 3),
    );
    drag(&mut h, &[a, b, d], Modifiers::NONE);
    // Flanders (1, 2) keeps one province; Wallonia's only one stays.
    assert_eq!(
        text(&h),
        "// The states.\n\nsetup State(12) { // Holland\n    provinces += [Province(1)]\n}\n"
    );
    assert_eq!(state_of(&h, 2), Some(10));
    assert_eq!(state_of(&h, 3), Some(11));
    let ws = &mut h.state_mut().project_mut().unwrap().ws;
    assert!(ws.undo(Path::new(STATES_FILE)));
    assert!(!ws.undo(Path::new(STATES_FILE)), "one drag, one undo step");
}

#[test]
fn sea_not_paintable() {
    let p = map_project(START);
    let mut h = open_states(p.path());
    paint_into(&mut h, Some(Target::Game(12)));
    let s = province_pos(&h, 5);
    drag(&mut h, &[s], Modifiers::NONE);
    assert_eq!(text(&h), START);
    // Hovering the sea says why.
    h.hover_at(s);
    h.run_steps(3);
    h.get_by_label_contains("Sea provinces are not part of any state");
}

#[test]
fn alt_click_picks_state_and_esc_stops() {
    let p = map_project(START);
    let mut h = open_states(p.path());
    assert_eq!(painting(&h), None);
    let c = province_pos(&h, 4);
    drag(&mut h, &[c], Modifiers::ALT);
    assert_eq!(painting(&h), Some(Target::Game(12)));
    h.get_by_label("Painting into: Holland (12)");
    assert_eq!(text(&h), START, "picking writes nothing");
    h.key_press(Key::Escape);
    h.run_steps(3);
    assert_eq!(painting(&h), None);
    // Clicks select states again.
    let a = province_pos(&h, 1);
    drag(&mut h, &[a], Modifiers::NONE);
    assert_eq!(text(&h), START);
    assert_eq!(h.state().project().unwrap().selection, Selection::State(10));
}

#[test]
fn shift_select_then_new_state_asks_name_and_writes_code() {
    let p = map_project(START);
    let mut h = open_states(p.path());
    let a = province_pos(&h, 1);
    drag(&mut h, &[a], Modifiers::SHIFT);
    assert_eq!(
        h.state().project().unwrap().map_panel().states().selected,
        vec![1]
    );
    h.get_by_label_contains("New state from 1 province").click();
    h.run_steps(3);
    // The name field has the focus.
    h.event(Event::Text("Kempen".into()));
    h.run_steps(2);
    h.get_by_label("Create").click();
    h.run_steps(4);
    let t = text(&h);
    assert!(t.contains("state Kempen {"), "{t}");
    assert!(t.contains("    name = \"Kempen\"\n"), "{t}");
    assert!(t.contains("    provinces = [Province(1)]\n"), "{t}");
    // Copied from Flanders, the state that gave the province.
    assert!(t.contains("owner = BEL"), "{t}");
    // Numbered after the game's highest state (12); painted into; shown.
    assert_eq!(state_of(&h, 1), Some(13));
    assert_eq!(painting(&h), Some(Target::New("Kempen".into())));
    assert_eq!(h.state().project().unwrap().selection, Selection::State(13));
    h.get_by_label_contains("New state");
}

#[test]
fn painting_into_a_new_state_and_back_home() {
    let p = map_project(
        "// The states.\n\nstate Kempen {\n    name = \"Kempen\"\n    provinces = [Province(1)]\n}\n",
    );
    let mut h = open_states(p.path());
    assert_eq!(state_of(&h, 1), Some(13));
    paint_into(&mut h, Some(Target::New("Kempen".into())));
    h.get_by_label("Painting into: Kempen (13)");
    // Holland's only province stays: a game state keeps one.
    let c = province_pos(&h, 4);
    drag(&mut h, &[c], Modifiers::NONE);
    assert_eq!(state_of(&h, 4), Some(12));
    h.get_by_label_contains("keeps at least one province");
    // Back home into Flanders: the new state's list loses it.
    paint_into(&mut h, Some(Target::Game(10)));
    let a = province_pos(&h, 1);
    drag(&mut h, &[a], Modifiers::NONE);
    assert_eq!(state_of(&h, 1), Some(10));
    assert_eq!(
        text(&h),
        "// The states.\n\nstate Kempen {\n    name = \"Kempen\"\n}\n"
    );
}

#[test]
fn empty_new_state_from_the_card() {
    let p = map_project(START);
    let mut h = open_states(p.path());
    h.get_by_label("New state").click();
    h.run_steps(3);
    // The name field has the focus.
    h.event(Event::Text("Kempen".into()));
    h.run_steps(2);
    h.key_press(Key::Enter);
    h.run_steps(4);
    let t = text(&h);
    assert!(
        t.contains("state Kempen {\n    name = \"Kempen\"\n}"),
        "{t}"
    );
    assert_eq!(painting(&h), Some(Target::New("Kempen".into())));
}

#[test]
fn hierarchy_marks_new_and_changed_states() {
    let p = map_project(
        "// The states.\n\nsetup State(11) {\n    owner = HOL\n}\n\n\
         state Kempen {\n    name = \"Kempen\"\n    provinces = [Province(2)]\n}\n",
    );
    let h = open_states(p.path());
    let proj = h.state().project().unwrap();
    let world = proj.map_panel().setup().world();
    let game: Vec<(u32, String)> = vec![
        (10, "Flanders".into()),
        (12, "Holland".into()),
        (11, "Wallonia".into()),
    ];
    let rows = state_rows(&game, Some(world));
    let marks: Vec<(u32, &str, StateMark)> = rows
        .iter()
        .map(|r| (r.id, r.name.as_str(), r.mark))
        .collect();
    assert_eq!(
        marks,
        vec![
            // Flanders lost province 2.
            (10, "Flanders", StateMark::Changed),
            (12, "Holland", StateMark::Game),
            (11, "Wallonia", StateMark::Changed),
            (13, "Kempen", StateMark::New),
        ]
    );
}

#[test]
fn game_state_card_explains_it_cant_be_emptied() {
    // Flanders gave a province away: its card shows its provinces.
    let p = map_project("// The states.\n\nsetup State(12) {\n    provinces += [Province(1)]\n}\n");
    let mut h = open_states(p.path());
    h.state_mut().project_mut().unwrap().selection = Selection::State(10);
    h.run_steps(4);
    h.get_by_label_contains("can't be emptied or merged away");
    assert!(h.query_by_label_contains("Merge into").is_none());
}

#[test]
fn new_state_card_merges_into_another_state() {
    let p = map_project(
        "// The states.\n\nstate Kempen {\n    name = \"Kempen\"\n    provinces = [Province(2)]\n}\n",
    );
    let mut h = open_states(p.path());
    h.state_mut().project_mut().unwrap().selection = Selection::State(13);
    h.run_steps(4);
    h.get_by_label_contains("Merge into").click();
    h.run_steps(3);
    h.get_by_label("Flanders  (10)").click();
    h.run_steps(4);
    assert_eq!(text(&h), START);
    assert_eq!(state_of(&h, 2), Some(10));
}

#[test]
fn province_card_terrain_dropdown_writes_and_resets() {
    let p = map_project("// The states.\n\nprovince Province(1) {\n    terrain = forest\n}\n");
    let mut h = open_states(p.path());
    h.state_mut().project_mut().unwrap().selection = Selection::Province(1);
    h.run_steps(4);
    // The terrain as the mod has it; the game's is one pick away.
    h.get_by(|n| {
        n.role() == egui::accesskit::Role::ComboBox && n.value().as_deref() == Some("Forest")
    })
    .click();
    h.run_steps(3);
    h.get_by_label("Plains").click();
    h.run_steps(4);
    assert_eq!(text(&h), START);
    // The undo restores the declaration.
    let ws = &mut h.state_mut().project_mut().unwrap().ws;
    assert!(ws.undo(Path::new(STATES_FILE)));
    let t = ws.document(Path::new(STATES_FILE)).unwrap().text.clone();
    assert!(t.contains("terrain = forest"), "{t}");
}

/// A drag that edits two files (out of a new state in one, into a game
/// state's setup in another) is one undo step: one undo restores both
/// files and the map.
#[test]
fn gesture_over_two_files_is_one_undo_step() {
    const KEMPEN: &str = "// The states.\n\nstate Kempen {\n    name = \"Kempen\"\n    provinces = [Province(1), Province(2)]\n}\n";
    const OTHER: &str = "src/other.march";
    const HOLLAND: &str = "setup State(12) {\n    manpower = 5\n}\n";
    let p = map_project_with(KEMPEN, &[(OTHER, HOLLAND)]);
    let mut h = open_states(p.path());
    paint_into(&mut h, Some(Target::Game(12)));
    let a = province_pos(&h, 2);
    drag(&mut h, &[a], Modifiers::NONE);
    assert!(
        text(&h).contains("provinces = [Province(1)]"),
        "{}",
        text(&h)
    );
    let other = |h: &Harness<'_, Studio>| {
        let ws = &h.state().project().unwrap().ws;
        ws.document(Path::new(OTHER)).unwrap().text.clone()
    };
    assert!(
        other(&h).contains("provinces += [Province(2)]"),
        "{}",
        other(&h)
    );
    assert_eq!(state_of(&h, 2), Some(12));
    {
        let ws = &mut h.state_mut().project_mut().unwrap().ws;
        assert!(ws.undo(Path::new(STATES_FILE)));
        assert!(
            !ws.can_undo(Path::new(OTHER)),
            "undone in the other file too"
        );
    }
    assert_eq!(text(&h), KEMPEN);
    assert_eq!(other(&h), HOLLAND);
    h.run_steps(3);
    assert_eq!(state_of(&h, 2), Some(13));
}

fn naming(h: &Harness<'_, Studio>) -> bool {
    let panel = h.state().project().unwrap().map_panel();
    panel.states().naming.is_some()
}

/// Esc while typing a new state's name cancels the name prompt and keeps
/// painting; the next Esc stops painting.
#[test]
fn esc_while_naming_cancels_the_name_only() {
    let p = map_project(START);
    let mut h = open_states(p.path());
    paint_into(&mut h, Some(Target::Game(12)));
    h.get_by_label("New state").click();
    h.run_steps(3);
    h.event(Event::Text("Kem".into()));
    h.run_steps(2);
    assert!(naming(&h));
    h.key_press(Key::Escape);
    h.run_steps(3);
    assert!(!naming(&h), "the prompt is gone");
    assert_eq!(painting(&h), Some(Target::Game(12)), "still painting");
    assert_eq!(text(&h), START);
    h.key_press(Key::Escape);
    h.run_steps(3);
    assert_eq!(painting(&h), None);
    // Without painting, Esc cancels the prompt too.
    h.get_by_label("New state").click();
    h.run_steps(3);
    assert!(naming(&h));
    h.key_press(Key::Escape);
    h.run_steps(3);
    assert!(!naming(&h));
}

/// "New state from N provinces" says how many provinces it left out, and
/// why.
#[test]
fn new_state_says_which_provinces_were_left_out() {
    let p = map_project(START);
    let mut h = open_states(p.path());
    // Flanders' 1, Wallonia's only province 3, the sea 5.
    h.state_mut()
        .project_mut()
        .unwrap()
        .map_panel_mut()
        .states_mut()
        .selected = vec![1, 3, 5];
    h.run_steps(2);
    h.get_by_label_contains("New state from 3 provinces")
        .click();
    h.run_steps(3);
    h.event(Event::Text("Kempen".into()));
    h.run_steps(2);
    h.get_by_label("Create").click();
    h.run_steps(4);
    let t = text(&h);
    assert!(t.contains("    provinces = [Province(1)]\n"), "{t}");
    h.get_by_label_contains("2 of the 3 provinces were left out");
    h.get_by_label_contains("1 is sea");
    h.get_by_label_contains("1 would leave a state of the game empty");
}

/// A new state of only lakes is an error (E1393): it is not written, and
/// the message says why.
#[test]
fn new_state_of_only_lakes_is_refused_with_a_message() {
    let p = map_project(START);
    // Holland's province 4 is a lake here.
    let mut input = march_studio::testing::map_input();
    for d in &mut input.provinces {
        if d.id == 4 {
            d.kind = march_map::ProvinceKind::Lake;
        }
    }
    let mut loaded = loaded_map();
    loaded.map = std::sync::Arc::new(march_map::Map::build(input));
    let mut h = open_states_on(p.path(), loaded);
    h.state_mut()
        .project_mut()
        .unwrap()
        .map_panel_mut()
        .states_mut()
        .selected = vec![4];
    h.run_steps(2);
    h.get_by_label_contains("New state from 1 province").click();
    h.run_steps(3);
    h.event(Event::Text("Meer".into()));
    h.run_steps(2);
    h.get_by_label("Create").click();
    h.run_steps(4);
    assert_eq!(text(&h), START, "nothing written");
    h.get_by_label_contains("No new state");
    h.get_by_label_contains("1 is a lake (a new state needs a land province)");
}
