//! The spirit view driven like a user would (egui_kittest), against a fake
//! Studio: every gesture must produce the expected `EditOp`.

mod common;

use common::{EXAMPLE, FILE, FakeHost, spirit_path};
use egui::Key;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use march_edit::EditOp;
use march_studio_spirit::SpiritView;
use std::path::PathBuf;

struct State {
    view: SpiritView,
    host: FakeHost,
}

fn harness_for(host: FakeHost, spirit: &str) -> Harness<'static, State> {
    let state = State {
        view: SpiritView::new(spirit_path(spirit)),
        host,
    };
    let mut h = Harness::builder()
        .with_size(egui::vec2(1400.0, 1000.0))
        .with_context_setup(|ctx| {
            march_studio_ui::install_fonts(ctx);
        })
        .allow_missing_glyphs()
        .build_ui_state(|ui, s: &mut State| s.view.ui_with(ui, &mut s.host), state);
    h.run_steps(3);
    h
}

fn harness(host: FakeHost) -> Harness<'static, State> {
    harness_for(host, "WarEconomy")
}

/// Applies a `ReplaceText` to the example.
fn replaced(op: &EditOp) -> String {
    let EditOp::ReplaceText {
        file,
        start,
        end,
        text,
    } = op
    else {
        panic!("not ReplaceText: {op:?}")
    };
    assert_eq!(file, &PathBuf::from(FILE));
    format!(
        "{}{}{}",
        &EXAMPLE[..*start as usize],
        text,
        &EXAMPLE[*end as usize..]
    )
}

#[test]
fn clicking_the_name_and_typing_sets_the_name() {
    let mut h = harness(FakeHost::new(EXAMPLE));
    h.get_by_label("War Economy").click();
    h.run_steps(3);
    // The text starts selected: typing replaces it.
    h.event(egui::Event::Text("Total War".into()));
    h.run_steps(2);
    h.key_press(Key::Enter);
    h.run_steps(3);
    assert_eq!(
        h.state().host.ops,
        vec![EditOp::SetField {
            decl: spirit_path("WarEconomy"),
            field: "name".into(),
            value: Some("\"Total War\"".into()),
        }]
    );
}

#[test]
fn description_edit_commits_with_ctrl_enter() {
    let mut h = harness(FakeHost::new(EXAMPLE));
    h.get_by_label("The nation prepares for the worst.").click();
    h.run_steps(3);
    // The cursor starts at the end of a multi-line text.
    h.event(egui::Event::Text(" Again.".into()));
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, Key::Enter);
    h.run_steps(3);
    assert_eq!(
        h.state().host.ops,
        vec![EditOp::SetField {
            decl: spirit_path("WarEconomy"),
            field: "desc".into(),
            value: Some("\"The nation prepares for the worst. Again.\"".into()),
        }]
    );
}

#[test]
fn escape_cancels_an_edit() {
    let mut h = harness(FakeHost::new(EXAMPLE));
    h.get_by_label("War Economy").click();
    h.run_steps(3);
    h.event(egui::Event::Text("x".into()));
    h.run_steps(2);
    h.key_press(Key::Escape);
    h.run_steps(3);
    assert!(h.state().host.ops.is_empty(), "{:?}", h.state().host.ops);
}

#[test]
fn editing_a_modifier_value_replaces_it() {
    let mut h = harness(FakeHost::new(EXAMPLE));
    // The value as the game shows it; editing shows the source.
    h.get_by_label("+10%").click();
    h.run_steps(3);
    h.event(egui::Event::Text("15%".into()));
    h.run_steps(2);
    h.key_press(Key::Enter);
    h.run_steps(3);
    let ops = &h.state().host.ops;
    assert_eq!(ops.len(), 1, "{ops:?}");
    let after = replaced(&ops[0]);
    assert!(
        after.contains("productionSpeedIndustrialComplex = 15%\n"),
        "{after}"
    );
}

#[test]
fn removing_a_modifier_removes_its_line() {
    let mut h = harness(FakeHost::new(EXAMPLE));
    h.get_by_label("Remove Stability").click();
    h.run_steps(3);
    let ops = &h.state().host.ops;
    assert_eq!(ops.len(), 1, "{ops:?}");
    let after = replaced(&ops[0]);
    assert!(!after.contains("stability = -5%"), "{after}");
    assert!(
        after.contains("productionSpeedIndustrialComplex = 10%"),
        "{after}"
    );
}

/// The side panel lists the modifiers as rows: the value as written in a
/// field, a remove button.
#[test]
fn side_panel_rows_edit_and_remove_modifiers() {
    let mut h = harness(FakeHost::new(EXAMPLE));
    h.get_by(|n| {
        n.role() == egui::accesskit::Role::TextInput && n.value().as_deref() == Some("10%")
    })
    .click();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, Key::A);
    h.event(egui::Event::Text("15%".into()));
    h.run_steps(2);
    h.key_press(Key::Enter);
    h.run_steps(3);
    let ops = h.state().host.ops.clone();
    assert_eq!(ops.len(), 1, "{ops:?}");
    let after = replaced(&ops[0]);
    assert!(
        after.contains("productionSpeedIndustrialComplex = 15%\n"),
        "{after}"
    );
    h.get_by_label("Remove modifier Daily political power")
        .click();
    h.run_steps(3);
    let ops = &h.state().host.ops;
    assert_eq!(ops.len(), 2, "{ops:?}");
    let after = replaced(&ops[1]);
    assert!(!after.contains("politicalPowerGain"), "{after}");
    assert!(after.contains("stability = -5%"), "{after}");
}

/// A line that is not a plain modifier stays code; the others are rows.
#[test]
fn side_panel_shows_code_lines_as_code() {
    let text = "spirit Mixed {\n    name = \"Mixed\"\n    modifiers {\n        stability = 1%\n        if (atWar) { warSupport = 1% }\n    }\n}\n";
    let mut h = harness_for(FakeHost::new(text), "Mixed");
    h.get_by_label("Remove modifier Stability");
    // In the preview and in the side panel.
    assert_eq!(
        h.query_all_by_label("if (atWar) { warSupport = 1% }")
            .count(),
        2
    );
    assert!(h.query_by_label("Remove modifier War support").is_none());
    h.get_by_label("Remove modifier Stability").click();
    h.run_steps(3);
    let ops = &h.state().host.ops;
    assert_eq!(ops.len(), 1, "{ops:?}");
}

#[test]
fn adding_a_modifier_from_the_picker_appends_it() {
    let mut host = FakeHost::new(EXAMPLE);
    host.next_modifier = Some("warSupport = 0%".into());
    let mut h = harness(host);
    h.get_by_label("+ Add modifier").click();
    h.run_steps(3);
    let ops = &h.state().host.ops;
    assert_eq!(ops.len(), 1, "{ops:?}");
    let after = replaced(&ops[0]);
    assert!(
        after.contains("        politicalPowerGain = 0.1\n        warSupport = 0%\n    }"),
        "{after}"
    );
}

#[test]
fn picking_an_icon_by_name_sets_the_picture() {
    let mut h = harness(FakeHost::new(EXAMPLE));
    h.get_by_label("Change icon").click();
    h.run_steps(3);
    // No game install: no icons listed; a name can be typed.
    h.get_by_label("Use").click();
    h.run_steps(2);
    assert!(h.state().host.ops.is_empty());
    h.query_all_by_role(egui::accesskit::Role::TextInput)
        .last()
        .unwrap()
        .click();
    h.run_steps(2);
    h.event(egui::Event::Text("generic_morale_bonus".into()));
    h.run_steps(2);
    h.get_by_label("Use").click();
    h.run_steps(3);
    assert_eq!(
        h.state().host.ops,
        vec![EditOp::SetField {
            decl: spirit_path("WarEconomy"),
            field: "picture".into(),
            value: Some("generic_morale_bonus".into()),
        }]
    );
}

#[test]
fn mod_icons_are_offered_and_picked() {
    let project = tempfile::tempdir().unwrap();
    let ideas = project.path().join("icons/ideas");
    std::fs::create_dir_all(&ideas).unwrap();
    image::RgbaImage::from_pixel(60, 68, image::Rgba([200, 40, 40, 255]))
        .save(ideas.join("war.png"))
        .unwrap();
    let host = FakeHost::new(EXAMPLE).with_art(None, project.path());
    let mut h = harness(host);
    h.get_by_label("Change icon").click();
    h.run_steps(3);
    h.get_by_label("This mod  1").click();
    h.run_steps(3);
    h.get_by_label("war").click();
    h.run_steps(3);
    assert_eq!(
        h.state().host.ops,
        vec![EditOp::SetField {
            decl: spirit_path("WarEconomy"),
            field: "picture".into(),
            value: Some("war".into()),
        }]
    );
}

#[test]
fn used_by_jumps_to_the_declaration() {
    let mut h = harness(FakeHost::checked(EXAMPLE));
    h.get_by_label_contains("option Prepare in event SpiritsArrive")
        .click();
    h.run_steps(3);
    let mut want = march_edit::DeclPath {
        file: PathBuf::from(FILE),
        segments: vec![("event".into(), "SpiritsArrive".into())],
    };
    want.segments.push(("option".into(), "Prepare".into()));
    assert_eq!(h.state().host.selected, Some(want));
}

#[test]
fn hidden_toggle_sets_the_field() {
    let mut h = harness(FakeHost::new(EXAMPLE));
    h.get_by_role_and_label(egui::accesskit::Role::CheckBox, "Hidden")
        .click();
    h.run_steps(3);
    assert_eq!(
        h.state().host.ops,
        vec![EditOp::SetField {
            decl: spirit_path("WarEconomy"),
            field: "hidden".into(),
            value: Some("true".into()),
        }]
    );
}

#[test]
fn a_missing_spirit_shows_a_message() {
    let h = harness_for(FakeHost::new(EXAMPLE), "Gone");
    h.get_by_label("Spirit not found");
    assert!(h.state().host.ops.is_empty());
}
