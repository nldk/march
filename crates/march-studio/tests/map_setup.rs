//! The Map tab's Setup mode in the shell (Studio part 4, track F): the
//! owner brush writes `setup State(n)` declarations (one drag, one undo
//! step), Alt+click picks a brush, Esc puts it away, Shift+click selects
//! several states, the map follows the mod's owners.

use egui::{Event, Key, Modifiers, PointerButton, Pos2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use march_studio::Studio;
use march_studio::actions::Action;
use march_studio::settings::{RecentProjects, Settings};
use march_studio::testing::{MAP_GAME, loaded_map, project, toolchain};
use march_studio_map::MapMode;
use march_studio_ui::Selection;
use std::path::Path;

const SETUP_FILE: &str = "src/map.march";
const SETUP_START: &str = "// The 1936 map.\n";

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
        (SETUP_FILE, SETUP_START),
    ])
}

fn open(dir: &Path) -> Harness<'static, Studio> {
    let mut s = Studio::new(
        Settings::default(),
        RecentProjects::default(),
        toolchain().0,
    );
    s.open_project(dir).unwrap();
    s.project_mut()
        .unwrap()
        .map_panel_mut()
        .set_loaded(loaded_map());
    let mut h = Harness::builder()
        // Tall enough that the brush card leaves part of each state free.
        .with_size([1600.0, 1200.0])
        .with_accessibility_check(false)
        .build_ui_state(|ui, s: &mut Studio| s.ui(ui), s);
    h.run_steps(4);
    h.state_mut().queue(Action::OpenMap);
    h.run_steps(6);
    h
}

/// Opens the map in Setup mode.
fn open_setup(dir: &Path) -> Harness<'static, Studio> {
    let mut h = open(dir);
    h.state_mut()
        .project_mut()
        .unwrap()
        .map_panel_mut()
        .set_setup_mode(true);
    h.run_steps(4);
    h
}

fn set_brush(h: &mut Harness<'_, Studio>, tag: Option<&str>) {
    h.state_mut()
        .project_mut()
        .unwrap()
        .map_panel_mut()
        .setup_mut()
        .brush = tag.map(str::to_owned);
    h.run_steps(2);
}

fn brush(h: &Harness<'_, Studio>) -> Option<String> {
    h.state()
        .project()
        .unwrap()
        .map_panel()
        .setup()
        .brush
        .clone()
}

fn text(h: &Harness<'_, Studio>) -> String {
    let p = h.state().project().unwrap();
    p.ws.document(Path::new(SETUP_FILE)).unwrap().text.clone()
}

fn selection(h: &Harness<'_, Studio>) -> Selection {
    h.state().project().unwrap().selection.clone()
}

/// A point of the province on screen that the brush card does not cover.
fn province_pos(h: &Harness<'_, Studio>, province: u32) -> Pos2 {
    let panel = h.state().project().unwrap().map_panel();
    let view = panel.view();
    let rect = view.view_rect().shrink(4.0);
    let card = panel.setup().card_rect().map(|r| r.expand(4.0));
    let map = view.map().unwrap();
    let b = map.province(province).unwrap().bbox;
    let (x0, y0) = (b.x0 as f32, b.y0 as f32);
    let (w, h) = ((b.x1 - b.x0) as f32, (b.y1 - b.y0) as f32);
    let label = view.province_on_screen(province).unwrap();
    std::iter::once(label)
        .chain(
            (1..8)
                .flat_map(|i| {
                    (1..8).map(move |j| (x0 + w * i as f32 / 8.0, y0 + h * j as f32 / 8.0))
                })
                .map(|(x, y)| view.camera().to_screen(view.view_rect(), egui::pos2(x, y))),
        )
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
fn owner_brush_writes_state_setups() {
    let p = map_project();
    let mut h = open_setup(p.path());
    set_brush(&mut h, Some("HOL"));
    let (a, d) = (province_pos(&h, 1), province_pos(&h, 3));
    drag(&mut h, &[a, d], Modifiers::NONE);
    assert_eq!(
        text(&h),
        "// The 1936 map.\n\n\
         setup State(10) { // Flanders\n    owner = HOL\n    cores += [HOL]\n}\n\n\
         setup State(11) { // Wallonia\n    owner = HOL\n    cores += [HOL]\n}\n"
    );
    // Painting the same states again changes nothing; without "also add a
    // core" only the owner is written.
    h.state_mut()
        .project_mut()
        .unwrap()
        .map_panel_mut()
        .setup_mut()
        .add_core = false;
    set_brush(&mut h, Some("BEL"));
    let a = province_pos(&h, 1);
    drag(&mut h, &[a], Modifiers::NONE);
    assert!(
        text(&h).contains("setup State(10) { // Flanders\n    cores += [HOL]\n}"),
        "back to the game's owner: only the core stays\n{}",
        text(&h)
    );
}

/// After a setup changes a state's owner, the map picker (a field's "Pick
/// on map") shows and allows the map as the mod starts it: Wallonia given
/// to HOL is HOL's for `owner == HOL`.
#[test]
fn map_picker_uses_the_setups() {
    use march_studio_ui::{PickKind, PickRequest, PickedItem};
    let p = map_project();
    std::fs::write(
        p.path().join(SETUP_FILE),
        format!("{SETUP_START}\nsetup State(11) {{ // Wallonia\n    owner = HOL\n}}\n"),
    )
    .unwrap();
    let mut h = open(p.path());
    h.state_mut()
        .project_mut()
        .unwrap()
        .picker
        .request(PickRequest {
            kind: PickKind::State,
            current: None,
            constraint: Some("owner == HOL".into()),
            on_pick: Box::new(|_| Vec::new()),
        });
    h.run_steps(6);
    let proj = h.state_mut().project_mut().unwrap();
    let map = proj.map_panel().map().unwrap().clone();
    let picker = proj.map_picker.picker_mut().expect("picker open");
    assert_eq!(picker.only(), Some("HOL"));
    // Flanders (province 1) is still Belgian: refused.
    picker.click_province(&map, 1);
    assert!(picker.chosen().is_empty());
    // Wallonia (province 3) is HOL's in the mod's setup.
    picker.click_province(&map, 3);
    assert_eq!(picker.chosen(), &[PickedItem::State(11)]);
}

#[test]
fn brush_drag_is_one_undo_step() {
    let p = map_project();
    let mut h = open_setup(p.path());
    set_brush(&mut h, Some("HOL"));
    let (a, b, d) = (
        province_pos(&h, 1),
        province_pos(&h, 2),
        province_pos(&h, 3),
    );
    drag(&mut h, &[a, b, d], Modifiers::NONE);
    assert!(text(&h).contains("setup State(11)"), "{}", text(&h));
    let ws = &mut h.state_mut().project_mut().unwrap().ws;
    assert!(ws.undo(Path::new(SETUP_FILE)));
    assert_eq!(
        ws.document(Path::new(SETUP_FILE)).unwrap().text,
        SETUP_START
    );
    assert!(!ws.undo(Path::new(SETUP_FILE)), "nothing more to undo");
}

#[test]
fn map_colours_follow_mod_owner() {
    let p = map_project();
    let mut h = open(p.path());
    let owner_of = |h: &Harness<'_, Studio>, province: u32| {
        let view = h.state().project().unwrap().map_panel().view();
        view.scene()
            .unwrap()
            .layered()
            .owner_of(province)
            .map(str::to_owned)
    };
    assert_eq!(owner_of(&h, 1).as_deref(), Some("BEL"));
    // The mod's setup, typed in the code: the map follows, Setup mode or not.
    {
        let ws = &mut h.state_mut().project_mut().unwrap().ws;
        let doc = ws.document(Path::new(SETUP_FILE)).unwrap().text.clone();
        ws.apply(march_edit::EditOp::ReplaceText {
            file: SETUP_FILE.into(),
            start: doc.len() as u32,
            end: doc.len() as u32,
            text: "\nsetup State(10) {\n    owner = HOL\n}\n".into(),
        })
        .unwrap();
    }
    h.run_steps(3);
    assert_eq!(owner_of(&h, 1).as_deref(), Some("HOL"));
    assert_eq!(owner_of(&h, 3).as_deref(), Some("BEL"));
    let scene = h
        .state()
        .project()
        .unwrap()
        .map_panel()
        .view()
        .scene()
        .unwrap();
    let t = scene.tables(MapMode::Political, None);
    assert_eq!(t.colors[1], [230, 120, 30, 255], "Holland's colour");
    // The Inspector's cards too.
    h.state_mut().project_mut().unwrap().selection = Selection::Country("HOL".into());
    h.run_steps(3);
    assert!(h.get_all_by_label("2 states").count() > 0);
}

#[test]
fn alt_click_picks_brush_country() {
    let p = map_project();
    let mut h = open_setup(p.path());
    assert_eq!(brush(&h), None);
    let c = province_pos(&h, 4);
    drag(&mut h, &[c], Modifiers::ALT);
    assert_eq!(brush(&h).as_deref(), Some("HOL"));
    h.get_by_label("Brush: Netherlands");
    // Nothing was written.
    assert_eq!(text(&h), SETUP_START);
}

#[test]
fn esc_stops_the_brush() {
    let p = map_project();
    let mut h = open_setup(p.path());
    set_brush(&mut h, Some("HOL"));
    h.key_press(Key::Escape);
    h.run_steps(3);
    assert_eq!(brush(&h), None);
    h.get_by_label("Brush: Pick a country");
    // Clicks select again.
    let a = province_pos(&h, 1);
    drag(&mut h, &[a], Modifiers::NONE);
    assert_eq!(text(&h), SETUP_START);
}

#[test]
fn shift_click_multi_selects_states() {
    let p = map_project();
    let mut h = open_setup(p.path());
    let (a, d, c) = (
        province_pos(&h, 1),
        province_pos(&h, 3),
        province_pos(&h, 4),
    );
    drag(&mut h, &[a], Modifiers::SHIFT);
    assert_eq!(selection(&h), Selection::State(10));
    drag(&mut h, &[d], Modifiers::SHIFT);
    assert_eq!(selection(&h), Selection::States(vec![10, 11]));
    drag(&mut h, &[c], Modifiers::SHIFT);
    assert_eq!(selection(&h), Selection::States(vec![10, 11, 12]));
    // The Inspector edits them together.
    h.get_by_label("3 states");
    // Shift+click again takes one out.
    drag(&mut h, &[c], Modifiers::SHIFT);
    assert_eq!(selection(&h), Selection::States(vec![10, 11]));
}

#[test]
fn toolbar_layers_toggle() {
    let p = map_project();
    let mut h = open(p.path());
    let setup = |h: &Harness<'_, Studio>| h.state().project().unwrap().map_panel().setup_mode();
    assert!(!setup(&h));
    h.get_by_label("Setup").click();
    h.run_steps(3);
    assert!(setup(&h));
    h.get_by_label_contains("OWNER BRUSH");
    h.get_by_label("Setup").click();
    h.run_steps(3);
    assert!(!setup(&h));
    assert!(h.query_by_label_contains("OWNER BRUSH").is_none());
}

#[test]
fn shift_drag_box_selects_states() {
    let p = map_project();
    let mut h = open_setup(p.path());
    let rect = h.state().project().unwrap().map_panel().view().view_rect();
    let from = rect.right_bottom() - egui::vec2(10.0, 10.0);
    let mid = rect.center();
    let to = rect.left_top() + egui::vec2(10.0, 60.0);
    drag(&mut h, &[from, mid, to], Modifiers::SHIFT);
    assert_eq!(selection(&h), Selection::States(vec![10, 11, 12]));
    // Nothing was written.
    assert_eq!(text(&h), SETUP_START);
}

/// A mod's new state is edited in its `state X { … }` declaration, never
/// with a `setup State(n)` (the build rejects that, E1398): the owner brush
/// and the state card.
#[test]
fn setup_brush_on_new_state_edits_its_declaration() {
    let p = map_project();
    let kempen = "\nstate Kempen {\n    name = \"Kempen\"\n    provinces = [Province(2)]\n";
    std::fs::write(
        p.path().join(SETUP_FILE),
        format!("{SETUP_START}{kempen}}}\n"),
    )
    .unwrap();
    let mut h = open_setup(p.path());
    set_brush(&mut h, Some("HOL"));
    let b = province_pos(&h, 2);
    drag(&mut h, &[b], Modifiers::NONE);
    assert_eq!(
        text(&h),
        format!("{SETUP_START}{kempen}    owner = HOL\n    cores += [HOL]\n}}\n")
    );
    // The state card (number 13): a core taken away by its ×.
    set_brush(&mut h, None);
    h.state_mut().project_mut().unwrap().selection = Selection::State(13);
    h.run_steps(4);
    h.get_by_label_contains("new, added by the mod");
    h.get_by_label("Remove Netherlands").click();
    h.run_steps(4);
    let t = text(&h);
    assert!(!t.contains("setup State(13)"), "{t}");
    assert_eq!(t, format!("{SETUP_START}{kempen}    owner = HOL\n}}\n"));
}
