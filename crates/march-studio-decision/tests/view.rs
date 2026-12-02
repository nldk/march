//! The decision view driven like a user would (egui_kittest), against a
//! fake Studio: every gesture must produce the expected `EditOp`.

mod common;

use common::{EXAMPLE, FILE, FakeHost, category_path, decision_path, fake_install, setup};
use egui::Key;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use march_edit::EditOp;
use march_studio_decision::DecisionView;
use march_studio_decision::model::CategoryModel;
use march_studio_ui::ThemeKind;
use std::path::PathBuf;

struct State {
    view: DecisionView,
    host: FakeHost,
}

fn harness(host: FakeHost) -> Harness<'static, State> {
    let state = State {
        view: DecisionView::new(category_path("BelgianPolitics")),
        host,
    };
    let mut h = Harness::builder()
        .with_size(egui::vec2(1400.0, 1000.0))
        .with_context_setup(|ctx| setup(ctx, ThemeKind::Wartime))
        .allow_missing_glyphs()
        .build_ui_state(|ui, s: &mut State| s.view.ui_with(ui, &mut s.host), state);
    h.run_steps(3);
    h
}

fn names_after(h: &Harness<'_, State>) -> Vec<String> {
    let text = h.state().host.text_after();
    let m = CategoryModel::read(&text, &category_path("BelgianPolitics"), "decision").unwrap();
    m.decisions.iter().map(|d| d.name().to_owned()).collect()
}

#[test]
fn clicking_a_decision_selects_it() {
    let mut h = harness(FakeHost::checked(EXAMPLE));
    h.get_by_role_and_label(egui::Role::Button, "Reform the Cabinet")
        .click();
    h.run_steps(3);
    let reform = decision_path("BelgianPolitics", "ReformCabinet");
    assert_eq!(h.state().host.selected, Some(reform.clone()));
    assert_eq!(h.state().view.selected_decision(), Some(&reform));
    // The side panel shows the decision.
    assert!(h.query_by_label("Cost").is_some());
    assert!(h.state().host.ops.is_empty());
}

#[test]
fn the_view_follows_the_studio_selection() {
    let mut host = FakeHost::checked(EXAMPLE);
    host.selected = Some(decision_path("BelgianPolitics", "GovernmentCrisis"));
    let h = harness(host);
    assert_eq!(
        h.state().view.selected_decision(),
        Some(&decision_path("BelgianPolitics", "GovernmentCrisis"))
    );
}

#[test]
fn renaming_in_place_sets_the_name() {
    let mut h = harness(FakeHost::checked(EXAMPLE));
    // First click selects, the second (on the name) edits.
    h.get_by_role_and_label(egui::Role::Button, "Reform the Cabinet")
        .click();
    h.run_steps(2);
    h.get_by_role_and_label(egui::Role::Button, "Reform the Cabinet")
        .click();
    h.run_steps(3);
    h.event(egui::Event::Text("Reshuffle".into()));
    h.run_steps(2);
    h.key_press(Key::Enter);
    h.run_steps(3);
    assert_eq!(
        h.state().host.ops,
        vec![EditOp::SetField {
            decl: decision_path("BelgianPolitics", "ReformCabinet"),
            field: "name".into(),
            value: Some("\"Reshuffle\"".into()),
        }]
    );
}

#[test]
fn escape_cancels_a_rename() {
    let mut h = harness(FakeHost::checked(EXAMPLE));
    h.get_by_role_and_label(egui::Role::Button, "Reform the Cabinet")
        .click();
    h.run_steps(2);
    h.get_by_role_and_label(egui::Role::Button, "Reform the Cabinet")
        .click();
    h.run_steps(3);
    h.event(egui::Event::Text("x".into()));
    h.run_steps(2);
    h.key_press(Key::Escape);
    h.run_steps(3);
    assert!(h.state().host.ops.is_empty(), "{:?}", h.state().host.ops);
}

#[test]
fn move_buttons_reorder_in_source() {
    let mut h = harness(FakeHost::checked(EXAMPLE));
    // The category tab lists the decisions with move buttons.
    h.get_all_by_label("Move “Reform the Cabinet” down")
        .next()
        .unwrap()
        .click();
    h.run_steps(3);
    assert_eq!(h.state().host.ops.len(), 1, "{:?}", h.state().host.ops);
    assert_eq!(names_after(&h), ["GovernmentCrisis", "ReformCabinet"]);
}

#[test]
fn dragging_a_decision_reorders_it() {
    let mut h = harness(FakeHost::checked(EXAMPLE));
    let from = h
        .get_by_role_and_label(egui::Role::Button, "Reform the Cabinet")
        .rect();
    let to = h
        .get_by_role_and_label(egui::Role::Button, "Government Crisis")
        .rect();
    let start = from.center();
    h.drag_at(start);
    h.run_steps(2);
    // Past the middle of the next entry.
    let end = egui::pos2(start.x, to.center().y + to.height() * 0.4);
    for k in 1..=6 {
        h.hover_at(start + (end - start) * (k as f32 / 6.0));
        h.run_steps(1);
    }
    h.drop_at(end);
    h.run_steps(4);
    let ops = &h.state().host.ops;
    assert_eq!(ops.len(), 1, "{ops:?}");
    assert!(matches!(ops[0], EditOp::ReplaceText { .. }), "{ops:?}");
    assert_eq!(names_after(&h), ["GovernmentCrisis", "ReformCabinet"]);
}

#[test]
fn a_short_drag_changes_nothing() {
    let mut h = harness(FakeHost::checked(EXAMPLE));
    let start = h
        .get_by_role_and_label(egui::Role::Button, "Reform the Cabinet")
        .rect()
        .center();
    h.drag_at(start);
    h.run_steps(1);
    h.hover_at(start + egui::vec2(0.0, 6.0));
    h.run_steps(1);
    h.drop_at(start + egui::vec2(0.0, 6.0));
    h.run_steps(3);
    assert!(h.state().host.ops.is_empty(), "{:?}", h.state().host.ops);
}

#[test]
fn new_decision_adds_and_selects_it() {
    let mut h = harness(FakeHost::checked(EXAMPLE));
    h.get_all_by_label("New decision").next().unwrap().click();
    h.run_steps(3);
    assert_eq!(
        h.state().host.ops,
        vec![EditOp::AddDecl {
            file: PathBuf::from(FILE),
            parent: Some(category_path("BelgianPolitics")),
            text: "decision NewDecision {\n    name = \"New decision\"\n    cost = 25\n}".into(),
        }]
    );
    assert_eq!(
        h.state().host.selected,
        Some(decision_path("BelgianPolitics", "NewDecision"))
    );
}

#[test]
fn side_panel_edits_write_fields() {
    let mut h = harness(FakeHost::checked(EXAMPLE));
    h.get_by_role_and_label(egui::Role::Button, "Reform the Cabinet")
        .click();
    h.run_steps(3);
    h.get_by_role_and_label(egui::Role::Switch, "A mission (runs on a timer)")
        .click();
    h.run_steps(2);
    h.get_by_role_and_label(egui::Role::Switch, "Fire only once")
        .click();
    h.run_steps(2);
    let field = |f: &str, v: Option<&str>| EditOp::SetField {
        decl: decision_path("BelgianPolitics", "ReformCabinet"),
        field: f.into(),
        value: v.map(str::to_owned),
    };
    // ReformCabinet is once only already: the toggle removes the field.
    assert_eq!(
        h.state().host.ops,
        vec![
            field("missionDays", Some("30 days")),
            field("fireOnlyOnce", None)
        ]
    );
}

#[test]
fn side_panel_shows_mission_settings_of_a_mission() {
    let mut h = harness(FakeHost::checked(EXAMPLE));
    h.get_by_role_and_label(egui::Role::Button, "Government Crisis")
        .click();
    h.run_steps(3);
    // Mission-only parts are shown with the mission.
    assert!(h.query_by_label_contains("Activation when").is_some());
    assert!(h.query_by_label_contains("On timeout").is_some());
    h.get_by_role_and_label(egui::Role::Switch, "Is good")
        .click();
    h.run_steps(2);
    assert_eq!(
        h.state().host.ops,
        vec![EditOp::SetField {
            decl: decision_path("BelgianPolitics", "GovernmentCrisis"),
            field: "isGood".into(),
            value: None,
        }]
    );
}

#[test]
fn picking_an_icon_sets_it() {
    let tmp = fake_install("nothing");
    let mut host = FakeHost::checked(EXAMPLE);
    host.install = Some(tmp.path().to_owned());
    let mut h = harness(host);
    h.get_by_label("Change the icon of “Reform the Cabinet”")
        .click();
    h.run_steps(3);
    h.get_by_label("generic_army_support").click();
    h.run_steps(3);
    assert_eq!(
        h.state().host.ops,
        vec![EditOp::SetField {
            decl: decision_path("BelgianPolitics", "ReformCabinet"),
            field: "icon".into(),
            value: Some("generic_army_support".into()),
        }]
    );
    assert!(
        h.query_by_label("generic_decision").is_none(),
        "picker closed"
    );
}

#[test]
fn category_settings_write_fields_and_the_target() {
    let mut h = harness(FakeHost::checked(EXAMPLE));
    h.get_by_role_and_label(egui::Role::Switch, "Visible when empty")
        .click();
    h.run_steps(2);
    h.get_by_label("Pick the country on the map").click();
    h.run_steps(2);
    let ops = h.state().host.ops.clone();
    assert_eq!(
        ops,
        vec![EditOp::SetField {
            decl: category_path("BelgianPolitics"),
            field: "visibleWhenEmpty".into(),
            value: Some("true".into()),
        }]
    );
    let req = h.state_mut().host.picks.remove(0);
    assert_eq!(req.kind, march_studio_ui::PickKind::Country);
    assert_eq!(
        req.current,
        Some(march_studio_ui::Picked::Country("BEL".into()))
    );
    let ops = (req.on_pick)(&march_studio_ui::Picked::Country("HOL".into()));
    let EditOp::ReplaceText {
        start, end, text, ..
    } = &ops[0]
    else {
        panic!("{ops:?}")
    };
    assert_eq!(&EXAMPLE[*start as usize..*end as usize], "BEL");
    assert!(text.starts_with("HOL"), "{text}");
}

/// Decisions a mod adds to the game's Political Actions (track 4, gap 2).
const GAME_SRC: &str = "extendCategory political_actions for BEL {
    decision ReformCabinet {
        name = \"Reform the Cabinet\"
        cost = 50
    }

    decision GovernmentCrisis {
        name = \"Government Crisis\"
        cost = 25
    }
}
";

fn game_path(decision: Option<&str>) -> march_edit::DeclPath {
    let mut p = march_edit::DeclPath {
        file: PathBuf::from(FILE),
        segments: vec![("extendCategory".into(), "political_actions".into())],
    };
    if let Some(d) = decision {
        p.segments.push(("decision".into(), d.into()));
    }
    p
}

fn harness_at(host: FakeHost, decl: march_edit::DeclPath) -> Harness<'static, State> {
    let state = State {
        view: DecisionView::new(decl),
        host,
    };
    let mut h = Harness::builder()
        .with_size(egui::vec2(1400.0, 1000.0))
        .with_context_setup(|ctx| setup(ctx, ThemeKind::Wartime))
        .allow_missing_glyphs()
        .build_ui_state(|ui, s: &mut State| s.view.ui_with(ui, &mut s.host), state);
    h.run_steps(3);
    h
}

/// Review focus 2: a mod's decisions in a category the game also fills —
/// the game's decisions are listed, but cannot be edited, moved or removed,
/// and moving the mod's own never touches them.
#[test]
fn vanilla_decisions_are_read_only() {
    let tmp = fake_install("political_actions");
    let mut host = FakeHost::checked(GAME_SRC);
    host.install = Some(tmp.path().to_owned());
    let mut h = harness_at(host, game_path(None));
    h.run_steps(2);
    // The game's category: its name in the header, the badge, its decisions.
    h.get_by_role_and_label(egui::Role::Button, "Political Actions");
    assert!(h.query_by_label("EXTENDS A GAME CATEGORY").is_some());
    let game = h.get_by_role_and_label(egui::Role::Button, "Boost Popularity");
    // No move/remove/rename/icon controls, even when hovered.
    game.hover();
    h.run_steps(2);
    for label in [
        "Move “Boost Popularity” up",
        "Move “Boost Popularity” down",
        "Remove “Boost Popularity”",
        "Change the icon of “Boost Popularity”",
    ] {
        assert!(h.query_by_label(label).is_none(), "{label}");
    }
    // The category itself cannot be renamed or re-iconed.
    h.get_by_role_and_label(egui::Role::Button, "Political Actions")
        .click();
    h.run_steps(2);
    h.get_by_role_and_label(egui::Role::Button, "Political Actions")
        .click();
    h.run_steps(2);
    assert!(h.query_by_label("New name").is_none());
    assert!(h.query_by_label("Change category icon").is_none());
    assert!(h.query_by_label("GAME CATEGORY").is_some());
    // Selecting the game's decision shows it read-only; clicking it again
    // edits nothing.
    h.get_by_role_and_label(egui::Role::Button, "Boost Popularity")
        .click();
    h.run_steps(2);
    h.get_by_role_and_label(egui::Role::Button, "Boost Popularity")
        .click();
    h.run_steps(2);
    h.event(egui::Event::Text("x".into()));
    h.key_press(Key::Enter);
    h.run_steps(2);
    assert!(h.query_by_label("READ-ONLY").is_some());
    // Dragging it does nothing.
    let from = h
        .get_by_role_and_label(egui::Role::Button, "Boost Popularity")
        .rect()
        .center();
    let below = h
        .get_by_role_and_label(egui::Role::Button, "Government Crisis")
        .rect()
        .center();
    h.drag_at(from);
    h.run_steps(1);
    h.hover_at(below);
    h.run_steps(2);
    h.drop_at(below);
    h.run_steps(3);
    assert!(h.state().host.ops.is_empty(), "{:?}", h.state().host.ops);
    // The mod's first decision cannot go above the game's.
    h.get_by_role_and_label(egui::Role::Button, "Reform the Cabinet")
        .hover();
    h.run_steps(2);
    h.get_by_label("Move “Reform the Cabinet” up").click();
    h.run_steps(2);
    assert!(h.state().host.ops.is_empty(), "{:?}", h.state().host.ops);
    // Moving the mod's own rewrites only the mod's text.
    h.get_all_by_label("Move “Reform the Cabinet” down")
        .next()
        .unwrap()
        .click();
    h.run_steps(3);
    let text = h.state().host.text_after();
    let m = CategoryModel::read(&text, &game_path(None), "decision").unwrap();
    let names: Vec<&str> = m.decisions.iter().map(|d| d.name()).collect();
    assert_eq!(names, ["GovernmentCrisis", "ReformCabinet"]);
    assert!(!text.contains("boost_popularity"));
    assert!(text.starts_with("extendCategory political_actions for BEL {"));
}

/// Targeted decisions (track 4, gap 1): the target settings, and states
/// picked on the map.
#[test]
fn targeted_decision_fields_use_the_map_picker() {
    let src = include_str!("../../../examples/valid/decisions_targeted.march");
    let host = FakeHost::checked(src);
    let mut h = harness_at(host, category_path("PublicWorks"));
    h.get_by_role_and_label(egui::Role::Button, "Flood Defences")
        .click();
    h.run_steps(3);
    assert!(h.query_by_label("Target").is_some());
    assert!(h.query_by_label("Target countries").is_none(), "state only");
    h.get_by_label("Pick target states on the map")
        .scroll_to_me();
    h.run_steps(3);
    h.get_by_label("Pick target states on the map").click();
    h.run_steps(2);
    let req = h.state_mut().host.picks.remove(0);
    assert_eq!(req.kind, march_studio_ui::PickKind::States);
    assert_eq!(
        req.current,
        Some(march_studio_ui::Picked::States(vec![6, 7]))
    );
    let ops = (req.on_pick)(&march_studio_ui::Picked::States(vec![6, 9]));
    let EditOp::ReplaceText {
        start, end, text, ..
    } = &ops[0]
    else {
        panic!("{ops:?}")
    };
    assert_eq!(&src[*start as usize..*end as usize], "[State(6), State(7)]");
    assert!(text.contains("State(9)"), "{text}");
    // The country-targeted one offers the country settings instead.
    h.get_by_role_and_label(egui::Role::Button, "Support an Ally")
        .click();
    h.run_steps(3);
    assert!(h.query_by_label("Target countries").is_some());
    assert!(h.query_by_label("Target states").is_none());
    assert!(h.state().host.ops.is_empty(), "{:?}", h.state().host.ops);
}

#[test]
fn renders_without_pack_or_check() {
    let mut host = FakeHost::new(EXAMPLE);
    host.pack = None;
    let mut h = harness(host);
    h.run_steps(2);
    h.get_by_role_and_label(egui::Role::Button, "Reform the Cabinet");
    h.get_all_by_label("New decision").next().unwrap();
}

#[test]
fn missing_category_shows_an_empty_state() {
    let mut h = harness(FakeHost::new("decisionCategory Other {\n}\n"));
    h.run_steps(2);
    assert!(h.query_by_label("Decision category not found").is_some());
    assert!(h.state().host.ops.is_empty());
}

#[test]
fn view_is_send() {
    fn send<T: Send + 'static>() {}
    send::<DecisionView>();
}
