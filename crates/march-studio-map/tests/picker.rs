//! The map picker driven like a user would (egui_kittest, no GPU).

mod common;

use egui::{Pos2, pos2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use march_edit::{DeclPath, EditOp};
use march_map::{Map, MapInput, ProvinceKind, RgbImage};
use march_studio_map::picker::Catalog;
use march_studio_map::{MapPicker, PickOutcome, PickerMap, Unavailable};
use march_studio_ui::{PickKind, PickRequest, Picked, Theme, ThemeKind};
use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

struct App {
    picker: MapPicker,
    map: Option<Arc<Map>>,
    missing: Unavailable,
    outcome: Option<PickOutcome>,
}

fn decl() -> DeclPath {
    DeclPath {
        file: PathBuf::from("src/a.march"),
        segments: vec![("event".into(), "e".into())],
    }
}

/// A request whose `on_pick` writes the value into field `target` and
/// records that it ran.
fn request(kind: PickKind, current: Option<Picked>, ran: Rc<Cell<bool>>) -> PickRequest {
    PickRequest {
        kind,
        current,
        constraint: None,
        on_pick: Box::new(move |p| {
            ran.set(true);
            vec![EditOp::SetField {
                decl: decl(),
                field: "target".into(),
                value: Some(p.to_march(true)),
            }]
        }),
    }
}

fn harness(picker: MapPicker, map: Option<Arc<Map>>) -> Harness<'static, App> {
    let app = App {
        picker,
        map,
        missing: Unavailable::no_install(),
        outcome: None,
    };
    let mut h = Harness::builder()
        .with_size(egui::vec2(1200.0, 800.0))
        .with_context_setup(|ctx| {
            march_studio_ui::install_fonts(ctx);
            Theme::get(ThemeKind::Wartime).apply(ctx);
        })
        .build_ui_state(
            |ui, app: &mut App| {
                if app.outcome.is_some() {
                    return;
                }
                let map = match &app.map {
                    Some(m) => PickerMap::Ready(m),
                    None => PickerMap::Missing(&app.missing),
                };
                app.outcome = app.picker.ui(&ui.ctx().clone(), map);
            },
            app,
        );
    h.run_steps(4);
    h
}

fn click(h: &mut Harness<'static, App>, at: Pos2) {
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
    // Let a double-click window pass so clicks stay single clicks.
    h.run_steps(1);
}

fn click_province(h: &mut Harness<'static, App>, province: u32) {
    let at = h
        .state()
        .picker
        .view()
        .and_then(|v| v.province_on_screen(province))
        .expect("on screen");
    click(h, at);
}

fn field_value(outcome: &Option<PickOutcome>) -> String {
    match outcome {
        Some(PickOutcome::Chosen(ops)) => match ops.as_slice() {
            [EditOp::SetField { value: Some(v), .. }] => v.clone(),
            other => panic!("unexpected edits {other:?}"),
        },
        other => panic!("not chosen: {other:?}"),
    }
}

#[test]
fn single_pick_writes_value_with_name() {
    let ran = Rc::new(Cell::new(false));
    let mut h = harness(
        MapPicker::open(request(PickKind::State, None, ran.clone())),
        Some(common::map()),
    );
    click_province(&mut h, 4);
    assert_eq!(
        h.state().picker.chosen(),
        &[march_studio_ui::PickedItem::State(12)]
    );
    // A second click on another state replaces it.
    click_province(&mut h, 3);
    h.get_by_label("Use State 11").click();
    h.run_steps(2);
    assert_eq!(field_value(&h.state().outcome), "State(11) // State 11");
    assert!(ran.get());
}

#[test]
fn multi_pick_writes_list() {
    let ran = Rc::new(Cell::new(false));
    let mut h = harness(
        MapPicker::open(request(PickKind::States, None, ran)),
        Some(common::map()),
    );
    // Province 1 and 2 are both state 10: one entry.
    for p in [4, 1, 3, 2, 4] {
        click_province(&mut h, p);
    }
    // 4 → +12, 1 → +10, 3 → +11, 2 → −10 (toggle), 4 → −12 (toggle).
    use march_studio_ui::PickedItem::State;
    assert_eq!(h.state().picker.chosen(), &[State(11)]);
    click_province(&mut h, 1);
    click_province(&mut h, 4);
    assert_eq!(
        h.state().picker.chosen(),
        &[State(11), State(10), State(12)]
    );
    h.get_by_label("Use 3 states").click();
    h.run_steps(2);
    assert_eq!(
        field_value(&h.state().outcome),
        "[State(11) /* State 11 */, State(10) /* State 10 */, State(12) /* State 12 */]"
    );
}

#[test]
fn current_is_preselected() {
    let ran = Rc::new(Cell::new(false));
    let h = harness(
        MapPicker::open(request(
            PickKind::States,
            Some(Picked::States(vec![12, 10, 12])),
            ran.clone(),
        )),
        Some(common::map()),
    );
    use march_studio_ui::PickedItem::State;
    assert_eq!(h.state().picker.chosen(), &[State(12), State(10)]);
    let t = h.state().picker.view().unwrap().tables().unwrap();
    let sel = march_studio_map::scene::FLAG_SELECTED;
    assert_ne!(t.info[4][3] & sel, 0, "state 12 is highlighted");
    assert_ne!(t.info[1][3] & sel, 0, "state 10 is highlighted");
    assert_eq!(t.info[3][3] & sel, 0, "state 11 is not");

    // A single field keeps its value too.
    let h = harness(
        MapPicker::open(request(
            PickKind::Country,
            Some(Picked::Country("FRA".into())),
            ran,
        )),
        Some(common::map()),
    );
    assert_eq!(
        h.state().picker.chosen(),
        &[march_studio_ui::PickedItem::Country("FRA".into())]
    );
    h.get_by_label("Use Country FRA");
}

#[test]
fn cancel_produces_no_edits() {
    let ran = Rc::new(Cell::new(false));
    let mut h = harness(
        MapPicker::open(request(
            PickKind::State,
            Some(Picked::State(10)),
            ran.clone(),
        )),
        Some(common::map()),
    );
    click_province(&mut h, 4);
    h.get_by_label("Cancel").click();
    h.run_steps(2);
    assert_eq!(h.state().outcome, Some(PickOutcome::Cancelled));
    assert!(!ran.get(), "on_pick never runs on cancel");

    // Escape cancels too.
    let mut h = harness(
        MapPicker::open(request(PickKind::State, None, ran.clone())),
        Some(common::map()),
    );
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    assert_eq!(h.state().outcome, Some(PickOutcome::Cancelled));
    assert!(!ran.get());
}

#[test]
fn picker_picks_across_seam() {
    let ran = Rc::new(Cell::new(false));
    let mut h = harness(
        MapPicker::open(request(PickKind::Province, None, ran)),
        Some(common::map()),
    );
    // Centre the view on the date line, row 5 (E=7 at x 0, W=8 at x 11).
    {
        let v = h.state_mut().picker.view_mut().unwrap();
        let r = v.view_rect();
        v.camera_mut().fit(
            r,
            egui::Rect::from_center_size(pos2(0.0, 5.5), egui::vec2(4.0, 1.0)),
            true,
        );
    }
    h.run_steps(2);
    let v = h.state().picker.view().unwrap();
    // Just west of x = 0 is the far east of the map: province 8.
    let at = v.camera().to_screen(v.view_rect(), pos2(-0.5, 5.5));
    assert!(v.view_rect().contains(at));
    click(&mut h, at);
    assert_eq!(
        h.state().picker.chosen(),
        &[march_studio_ui::PickedItem::Province(8)]
    );
}

/// A 300×150 sea with a land block (state 1, GER) and a one-pixel island
/// (province 3, state 2, FRA) at (200, 75).
fn island_map() -> Arc<Map> {
    let (w, h) = (300u32, 150u32);
    let mut pixels = Vec::with_capacity((w * h) as usize);
    for y in 0..h {
        for x in 0..w {
            let c = if x == 200 && y == 75 {
                'I'
            } else if (20..80).contains(&x) && (40..100).contains(&y) {
                'A'
            } else {
                'S'
            };
            pixels.push(common::color(c));
        }
    }
    let input = MapInput {
        image: RgbImage {
            width: w,
            height: h,
            pixels,
        },
        provinces: vec![
            common::def('A', 1, ProvinceKind::Land),
            common::def('S', 2, ProvinceKind::Sea),
            common::def('I', 3, ProvinceKind::Land),
        ],
        states: vec![common::state(1, &[1], "GER"), common::state(2, &[3], "FRA")],
        countries: vec![
            common::country("GER", [90, 90, 90]),
            common::country("FRA", [40, 60, 200]),
        ],
        wrap_x: true,
        ..MapInput::default()
    };
    Arc::new(Map::build(input))
}

#[test]
fn picker_picks_tiny_island() {
    let ran = Rc::new(Cell::new(false));
    let mut h = harness(
        MapPicker::open(request(PickKind::State, None, ran)),
        Some(island_map()),
    );
    let v = h.state().picker.view().unwrap();
    assert!(v.camera().zoom < 8.0, "zoomed out: {}", v.camera().zoom);
    // A few points east of the island, on open sea.
    let island = v.camera().to_screen(v.view_rect(), pos2(200.5, 75.5));
    click(&mut h, island + egui::vec2(4.0, 0.0));
    assert_eq!(
        h.state().picker.chosen(),
        &[march_studio_ui::PickedItem::State(2)]
    );
}

#[test]
fn picker_without_install_is_a_list() {
    let ran = Rc::new(Cell::new(false));
    let sources =
        ["event e { effect { annex(State(6) // Flanders\n) transfer(State(34) /* Wallonia */) } }"];
    let picker = MapPicker::open(request(
        PickKind::States,
        Some(Picked::States(vec![34])),
        ran,
    ))
    .with_fallback(Catalog::from_sources(sources));
    let mut h = harness(picker, None);
    // It says why there is no map, and lists what the project uses.
    h.get_by_label_contains("Game not found");
    h.get_by_label("Flanders");
    assert!(h.state().picker.view().is_none());
    h.get_by_label("Flanders").click();
    h.run_steps(2);
    // A typed id is a value of its own.
    h.state_mut().picker.set_query("State(77)");
    h.run_steps(2);
    h.get_by_label("State(77)").click();
    h.run_steps(2);
    use march_studio_ui::PickedItem::State;
    assert_eq!(h.state().picker.chosen(), &[State(34), State(6), State(77)]);
    h.get_by_label("Use 3 states").click();
    h.run_steps(2);
    assert_eq!(
        field_value(&h.state().outcome),
        "[State(34) /* Wallonia */, State(6) /* Flanders */, State(77)]"
    );
}

#[test]
fn search_flies_and_picks() {
    let ran = Rc::new(Cell::new(false));
    let mut h = harness(
        MapPicker::open(request(PickKind::Country, None, ran)),
        Some(common::map()),
    );
    h.state_mut().picker.set_query("fra");
    h.run_steps(2);
    h.get_by_role_and_label(egui::accesskit::Role::ListItem, "Country FRA")
        .click();
    h.run_steps(2);
    assert_eq!(
        h.state().picker.chosen(),
        &[march_studio_ui::PickedItem::Country("FRA".into())]
    );
}

#[test]
fn constraint_rejects_with_reason() {
    let ran = Rc::new(Cell::new(false));
    let mut req = request(PickKind::State, None, ran);
    req.constraint = Some("owner == FRA".into());
    let mut h = harness(MapPicker::open(req), Some(common::map()));
    // Opens filtered to FRA: GER land is dimmed.
    assert_eq!(h.state().picker.only(), Some("FRA"));
    let t = h.state().picker.view().unwrap().tables().unwrap();
    assert!(t.colors[1][0].abs_diff(t.colors[1][1]) < 8, "GER is dimmed");
    click_province(&mut h, 1);
    assert!(h.state().picker.chosen().is_empty());
    let msg = h.state().picker.message().unwrap().to_owned();
    assert!(msg.contains("owner == FRA"), "{msg}");
    h.get_by_label_contains("can't be used here");
    click_province(&mut h, 4);
    assert_eq!(
        h.state().picker.chosen(),
        &[march_studio_ui::PickedItem::State(12)]
    );
}

/// The mod's setups over the game's map (a state given to another
/// country): the picker's constraint, "show only", dimming and search use
/// the owners as the mod starts them, like the Map tab.
#[test]
fn picker_uses_the_mods_owners() {
    let ran = Rc::new(Cell::new(false));
    let mut req = request(PickKind::State, None, ran);
    req.constraint = Some("owner == FRA".into());
    let map = common::map();
    let mut state11 = map.state(11).unwrap().clone();
    state11.owner = Some("FRA".into());
    state11.controller = Some("FRA".into());
    let over: march_map::StateOverride = [(11, state11)].into_iter().collect();
    let mut picker = MapPicker::open(req);
    picker.set_state_override(Some(Arc::new(over)));
    let mut h = harness(picker, Some(map));
    // State 11 (province 3) is French now: allowed and not dimmed.
    let t = h.state().picker.view().unwrap().tables().unwrap();
    assert!(
        t.colors[3][0].abs_diff(t.colors[3][1]) >= 8,
        "state 11 is not dimmed"
    );
    click_province(&mut h, 3);
    assert_eq!(
        h.state().picker.chosen(),
        &[march_studio_ui::PickedItem::State(11)]
    );
    // State 10 is still German: refused.
    click_province(&mut h, 1);
    assert_eq!(
        h.state().picker.chosen(),
        &[march_studio_ui::PickedItem::State(11)]
    );
}

/// The checker answers from the game's data; with the mod's setups the
/// picker's own evaluation (which sees them) decides where it can.
#[test]
fn setups_decide_over_the_checkers_game_owners() {
    use march_studio_ui::PickedItem::State;
    let ran = Rc::new(Cell::new(false));
    let mut req = request(PickKind::State, None, ran);
    req.constraint = Some("owner == FRA".into());
    let map = common::map();
    let mut state11 = map.state(11).unwrap().clone();
    state11.owner = Some("FRA".into());
    let over: march_map::StateOverride = [(11, state11)].into_iter().collect();
    // The game's owners: only 12 and 13 are French.
    let mut p = MapPicker::open(req).with_matching(Ok(vec![State(12), State(13)]));
    p.set_state_override(Some(Arc::new(over)));
    let mut h = harness(p, Some(map));
    click_province(&mut h, 3);
    assert_eq!(h.state().picker.chosen(), &[State(11)]);
}

#[test]
fn unsupported_constraint_is_shown_not_enforced() {
    let ran = Rc::new(Cell::new(false));
    let mut req = request(PickKind::State, None, ran);
    req.constraint = Some("isFriendOf(BEL)".into());
    let mut h = harness(MapPicker::open(req), Some(common::map()));
    assert_eq!(
        h.state().picker.constraint(),
        Some(("isFriendOf(BEL)", false))
    );
    click_province(&mut h, 1);
    assert_eq!(
        h.state().picker.chosen(),
        &[march_studio_ui::PickedItem::State(10)]
    );
}

#[test]
fn checker_matching_decides_over_builtin() {
    use march_studio_ui::PickedItem::State;
    let ran = Rc::new(Cell::new(false));
    let mut req = request(PickKind::State, None, ran.clone());
    req.constraint = Some("owner == FRA".into());
    // The checker says only state 11 matches (it knows more than the map).
    let p = MapPicker::open(req).with_matching(Ok(vec![State(11)]));
    let mut h = harness(p, Some(common::map()));
    click_province(&mut h, 4);
    assert!(h.state().picker.chosen().is_empty());
    click_province(&mut h, 3);
    assert_eq!(h.state().picker.chosen(), &[State(11)]);

    // A constraint the checker can't evaluate at compile time is a hint.
    let mut req = request(PickKind::State, None, ran);
    req.constraint = Some("has_war_with(GER)".into());
    let p = MapPicker::open(req).with_matching(Err("only known at run time".into()));
    let mut h = harness(p, Some(common::map()));
    assert_eq!(
        h.state().picker.constraint(),
        Some(("has_war_with(GER)", false))
    );
    assert_eq!(
        h.state().picker.constraint_note(),
        Some("only known at run time")
    );
    click_province(&mut h, 1);
    assert_eq!(h.state().picker.chosen(), &[State(10)]);
}

mod host {
    use super::*;
    use march_studio_map::PickerHost;
    use march_studio_ui::{Picker, Toasts};
    use std::path::Path;

    const MOD_TOML: &str = "[mod]\nname = \"Widgets\"\nid = \"widgets\"\nversion = \"1.0.0\"\ngame = \"hoi4\"\ngame_version = \"1.20.*\"\n";
    const FILE: &str = "src/a.march";
    const TEXT: &str = "// target: X\n";

    fn workspace(root: &Path) -> march_edit::Workspace {
        std::fs::write(root.join("mod.toml"), MOD_TOML).unwrap();
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::write(root.join(FILE), TEXT).unwrap();
        march_edit::Workspace::open(root, Arc::new(march_hoi4::Hoi4Pack::bundled().unwrap()))
            .unwrap()
    }

    struct Shell {
        host: PickerHost,
        picker: Picker,
        ws: march_edit::Workspace,
        toasts: Toasts,
    }

    /// Writes the pick over one character of `TEXT` (`at` 11 is the `X`).
    fn request(kind: PickKind, at: u32) -> PickRequest {
        PickRequest {
            kind,
            current: None,
            constraint: None,
            on_pick: Box::new(move |p| {
                vec![EditOp::ReplaceText {
                    file: PathBuf::from(FILE),
                    start: at,
                    end: at + 1,
                    text: p.to_march(true),
                }]
            }),
        }
    }

    fn shell(tmp: &Path) -> Harness<'static, Shell> {
        let shell = Shell {
            host: PickerHost::with_map(common::map()),
            picker: Picker::default(),
            ws: workspace(tmp),
            toasts: Toasts::default(),
        };
        Harness::builder()
            .with_size(egui::vec2(1200.0, 800.0))
            .with_context_setup(|ctx| {
                march_studio_ui::install_fonts(ctx);
                Theme::get(ThemeKind::Slate).apply(ctx);
            })
            .build_ui_state(
                |ui, s: &mut Shell| {
                    let ctx = ui.ctx().clone();
                    s.host.frame(&ctx, &mut s.picker, &mut s.ws, &mut s.toasts);
                },
                shell,
            )
    }

    fn text(h: &Harness<'static, Shell>) -> String {
        h.state().ws.document(Path::new(FILE)).unwrap().text.clone()
    }

    fn choose_country(h: &mut Harness<'static, Shell>, tag: &str) {
        h.state_mut().host.picker_mut().unwrap().set_query(tag);
        h.run_steps(2);
        let label = format!("Country {tag}");
        h.get_by_role_and_label(egui::accesskit::Role::ListItem, &label)
            .click();
        h.run_steps(2);
        h.get_by_label(&format!("Use {label}")).click();
        h.run_steps(2);
    }

    #[test]
    fn chosen_edits_are_applied_and_errors_toast() {
        let tmp = tempfile::tempdir().unwrap();
        let mut h = shell(tmp.path());
        h.state_mut().picker.request(request(PickKind::Country, 11));
        h.run_steps(3);
        assert!(h.state().host.is_open());
        assert!(!h.state().picker.has_pending());
        choose_country(&mut h, "GER");
        assert!(!h.state().host.is_open());
        assert_eq!(text(&h), "// target: GER // Country GER\n");
        assert!(h.state().toasts.is_empty());

        // An edit the workspace rejects leaves the text alone and says so.
        h.state_mut()
            .picker
            .request(request(PickKind::Country, 999));
        h.run_steps(3);
        choose_country(&mut h, "FRA");
        assert!(!h.state().host.is_open());
        assert_eq!(text(&h), "// target: GER // Country GER\n");
        assert_eq!(h.state().toasts.len(), 1, "a toast explains the failure");
    }

    #[test]
    fn cancel_in_shell_changes_nothing() {
        let tmp = tempfile::tempdir().unwrap();
        let mut h = shell(tmp.path());
        h.state_mut().picker.request(request(PickKind::State, 11));
        h.run_steps(3);
        let at = h
            .state_mut()
            .host
            .picker_mut()
            .and_then(|p| p.view().and_then(|v| v.province_on_screen(4)))
            .expect("on screen");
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
        h.key_press(egui::Key::Escape);
        h.run_steps(2);
        assert!(!h.state().host.is_open());
        assert_eq!(text(&h), TEXT);
    }
}
