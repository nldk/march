//! The event view driven like a user would (egui_kittest), against a fake
//! Studio: every gesture must produce the expected `EditOp`.

mod common;

use common::{EXAMPLE, FILE, FakeHost, event_path};
use egui::Key;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use march_edit::{DeclPath, EditOp};
use march_studio_event::EventView;
use std::fs;
use std::path::PathBuf;

struct State {
    view: EventView,
    host: FakeHost,
}

fn harness(host: FakeHost) -> Harness<'static, State> {
    let state = State {
        view: EventView::new(event_path("CrisisInBrussels")),
        host,
    };
    let mut h = Harness::builder()
        .with_size(egui::vec2(1400.0, 1000.0))
        .with_context_setup(|ctx| {
            common::install_fonts(ctx);
        })
        .allow_missing_glyphs()
        .build_ui_state(|ui, s: &mut State| s.view.ui_with(ui, &mut s.host), state);
    h.run_steps(3);
    h
}

fn option_path(name: &str) -> DeclPath {
    let mut p = event_path("CrisisInBrussels");
    p.segments.push(("option".into(), name.into()));
    p
}

#[test]
fn clicking_title_and_typing_applies_set_field() {
    let mut h = harness(FakeHost::new(EXAMPLE));
    h.get_by_label("Crisis in Brussels").click();
    h.run_steps(3);
    // The text starts selected: typing replaces it.
    h.event(egui::Event::Text("Riots in Brussels".into()));
    h.run_steps(2);
    h.key_press(Key::Enter);
    h.run_steps(3);
    assert_eq!(
        h.state().host.ops,
        vec![EditOp::SetField {
            decl: event_path("CrisisInBrussels"),
            field: "title".into(),
            value: Some("\"Riots in Brussels\"".into()),
        }]
    );
}

#[test]
fn escape_cancels_an_edit() {
    let mut h = harness(FakeHost::new(EXAMPLE));
    h.get_by_label("Crisis in Brussels").click();
    h.run_steps(3);
    h.event(egui::Event::Text("x".into()));
    h.run_steps(2);
    h.key_press(Key::Escape);
    h.run_steps(3);
    assert!(h.state().host.ops.is_empty(), "{:?}", h.state().host.ops);
}

#[test]
fn option_text_edit_replaces_the_name() {
    let mut h = harness(FakeHost::new(EXAMPLE));
    // First click selects the option, the second edits it.
    h.get_by_role_and_label(egui::Role::Button, "Ignore it")
        .click();
    h.run_steps(2);
    h.get_by_role_and_label(egui::Role::Button, "Ignore it")
        .click();
    h.run_steps(3);
    h.event(egui::Event::Text("Wait it out".into()));
    h.run_steps(2);
    h.key_press(Key::Enter);
    h.run_steps(3);
    let ops = &h.state().host.ops;
    assert_eq!(ops.len(), 1, "{ops:?}");
    let EditOp::ReplaceText {
        file,
        start,
        end,
        text,
    } = &ops[0]
    else {
        panic!("{ops:?}")
    };
    assert_eq!(file, &PathBuf::from(FILE));
    assert_eq!(&EXAMPLE[*start as usize..*end as usize], "\"Ignore it\"");
    assert_eq!(text, "\"Wait it out\"");
}

#[test]
fn option_buttons_emit_ops() {
    let mut h = harness(FakeHost::new(EXAMPLE));
    h.get_by_label("Remove “Call new elections”").click();
    h.run_steps(2);
    h.get_by_label("Move “Ignore it” up").click();
    h.run_steps(2);
    h.get_by_label("Add option").click();
    h.run_steps(2);
    let ops = &h.state().host.ops;
    assert_eq!(ops.len(), 3, "{ops:?}");
    assert_eq!(
        ops[0],
        EditOp::RemoveDecl {
            decl: option_path("Call new elections")
        }
    );
    let EditOp::ReplaceText { text, .. } = &ops[1] else {
        panic!("{ops:?}")
    };
    assert!(text.starts_with("option \"Ignore it\""), "{text}");
    assert_eq!(
        ops[2],
        EditOp::AddDecl {
            file: PathBuf::from(FILE),
            parent: Some(event_path("CrisisInBrussels")),
            text: "option \"New option\" {\n}".into(),
        }
    );
}

#[test]
fn picking_picture_applies_set_field() {
    let tmp = tempfile::tempdir().unwrap();
    fs::create_dir_all(tmp.path().join("interface")).unwrap();
    fs::write(
        tmp.path().join("interface/pics.gfx"),
        "spriteTypes = {\n spriteType = { name = \"GFX_report_event_riots\" texturefile = \"gfx/event_pictures/report_event_riots.dds\" }\n spriteType = { name = \"GFX_news_event_parliament\" texturefile = \"gfx/event_pictures/news_event_parliament.dds\" }\n}\n",
    )
    .unwrap();
    let mut host = FakeHost::new(EXAMPLE);
    host.install = Some(tmp.path().to_owned());
    let mut h = harness(host);
    h.get_by_label("Change picture").click();
    h.run_steps(3);
    h.get_by_label("report_event_riots").click();
    h.run_steps(3);
    assert_eq!(
        h.state().host.ops,
        vec![EditOp::SetField {
            decl: event_path("CrisisInBrussels"),
            field: "picture".into(),
            value: Some("report_event_riots".into()),
        }]
    );
    // The picker closed.
    assert!(h.query_by_label("news_event_parliament").is_none());
}

#[test]
fn renders_without_game_or_check() {
    let mut host = FakeHost::new(EXAMPLE);
    host.pack = None;
    let mut h = harness(host);
    h.run_steps(2);
    h.get_by_label("Crisis in Brussels");
    h.get_by_label("Change picture");
    assert!(h.query_all_by_label_contains("Checking").count() >= 1);
}

#[test]
fn missing_event_shows_an_empty_state() {
    let mut h = harness(FakeHost::new("event Other for Country {\n}\n"));
    h.run_steps(2);
    assert!(h.query_by_label("Event not found").is_some());
    assert!(h.state().host.ops.is_empty());
}

#[test]
fn fired_by_click_selects() {
    // The example's option "Ignore it" fires the event itself.
    let mut h = harness(FakeHost::checked(EXAMPLE));
    h.run_steps(2);
    let label = "option “Ignore it” in event CrisisInBrussels";
    h.get_by_label_contains(label).scroll_to_me();
    h.run_steps(3);
    h.get_by_label_contains(label).click();
    h.run_steps(2);
    assert_eq!(h.state().host.selected, Some(option_path("Ignore it")));
}

#[test]
fn flags_from_the_schema_write_fields() {
    let mut h = harness(FakeHost::checked(EXAMPLE));
    h.run_steps(2);
    h.get_by_role_and_label(egui::Role::CheckBox, "Fire only once")
        .click();
    h.run_steps(2);
    h.get_by_label("On its own").click();
    h.run_steps(2);
    let ops = &h.state().host.ops;
    let field = |f: &str, v: &str| EditOp::SetField {
        decl: event_path("CrisisInBrussels"),
        field: f.into(),
        value: Some(v.into()),
    };
    assert_eq!(
        ops,
        &vec![
            field("fireOnlyOnce", "true"),
            field("meanTimeToHappen", "30 days")
        ]
    );
}

#[test]
fn view_is_send() {
    fn send<T: Send + 'static>() {}
    send::<EventView>();
}

#[test]
fn fires_for_map_button_requests_the_target() {
    let mut h = harness(FakeHost::checked(EXAMPLE));
    h.run_steps(2);
    h.get_by_label("Pick the target country on the map").click();
    h.run_steps(2);
    let picks = &mut h.state_mut().host.picks;
    assert_eq!(picks.len(), 1);
    let req = picks.remove(0);
    assert_eq!(req.kind, march_studio_ui::PickKind::Country);
    assert_eq!(
        req.current,
        Some(march_studio_ui::Picked::Country("BEL".into()))
    );
    let ops = (req.on_pick)(&march_studio_ui::Picked::Country("HOL".into()));
    let EditOp::ReplaceText {
        file,
        start,
        end,
        text,
    } = &ops[0]
    else {
        panic!("{ops:?}")
    };
    assert_eq!(file, &PathBuf::from(FILE));
    assert_eq!(&EXAMPLE[*start as usize..*end as usize], "BEL");
    assert_eq!(text, "HOL");
    // Nothing was written by the click itself.
    assert!(h.state().host.ops.is_empty());
}
