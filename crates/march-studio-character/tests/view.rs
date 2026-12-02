//! The character view driven like a user would (egui_kittest), against a
//! fake Studio: every gesture must produce the expected `EditOp`.

mod common;

use common::{EXAMPLE, FILE, FakeHost, character_path, png, role_path};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use march_edit::EditOp;
use march_studio_character::CharacterView;
use march_studio_ui::icons as icon;
use std::path::{Path, PathBuf};
use std::sync::Arc;

struct State {
    view: CharacterView,
    host: FakeHost,
}

fn harness(name: &str, host: FakeHost) -> Harness<'static, State> {
    let state = State {
        view: CharacterView::new(character_path(name)),
        host,
    };
    let mut h = Harness::builder()
        .with_size(egui::vec2(1400.0, 1100.0))
        .with_context_setup(|ctx| {
            march_studio_ui::install_fonts(ctx);
            march_studio_ui::Theme::get(march_studio_ui::ThemeKind::Wartime).apply(ctx);
        })
        .allow_missing_glyphs()
        .build_ui_state(|ui, s: &mut State| s.view.ui_with(ui, &mut s.host), state);
    h.run_steps(3);
    h
}

/// Applies `ReplaceText` ops to `text` like the document model does.
fn replaced(text: &str, ops: &[EditOp]) -> String {
    let mut out = text.to_owned();
    for op in ops {
        let EditOp::ReplaceText {
            start, end, text, ..
        } = op
        else {
            panic!("not ReplaceText: {op:?}")
        };
        out.replace_range(*start as usize..*end as usize, text);
    }
    out
}

#[test]
fn missing_portrait_uses_placeholder() {
    // No sprite can be found (no game folder): the card still draws, with
    // the placeholder, for the default portrait and for an unknown one.
    for text in [
        EXAMPLE.to_owned(),
        EXAMPLE.replace(
            "portrait = portrait_unknown",
            "portrait = GFX_no_such_sprite",
        ),
        EXAMPLE.replace("    portrait = portrait_unknown\n", ""),
    ] {
        let mut h = harness("LeopoldIII", FakeHost::new(&text));
        h.get_by_label("Change portrait");
        h.get_by_label("Not found");
        let asked = &h.state().host.asked;
        assert!(
            asked.iter().any(|s| s.starts_with("GFX_")),
            "the portrait sprite was asked for: {asked:?}"
        );
        h.run_steps(2);
        assert!(h.state().host.ops.is_empty());
    }
    // A pack without visuals: the generic card, no crash.
    let mut host = FakeHost::new(EXAMPLE);
    host.pack = None;
    let mut h = harness("PaulVanZeeland", host);
    h.run_steps(2);
    h.get_by_label("Change portrait");
}

#[test]
fn card_shows_name_roles_and_traits() {
    let h = harness("LeopoldIII", FakeHost::new(EXAMPLE));
    h.get_by_label("Leopold III");
    // Role lines with their key data, trait chips by name.
    let label = |h: &Harness<State>, text: &str| {
        assert!(
            h.query_all_by_role_and_label(egui::accesskit::Role::Label, text)
                .next()
                .is_some(),
            "{text}"
        );
    };
    label(&h, "Country leader");
    label(&h, "Conservatism");
    label(&h, "Corps commander");
    for part in [
        "Skill 3",
        "Attack 2",
        "Defense 3",
        "Planning 2",
        "Logistics 2",
    ] {
        label(&h, part);
    }
    assert!(h.query_all_by_label("Career Officer").count() >= 1);
    h.get_by_label("Belgium (BEL)");
}

#[test]
fn toggling_a_role_on_adds_it_with_required_fields() {
    let mut h = harness("PaulVanZeeland", FakeHost::new(EXAMPLE));
    h.get_by_role_and_label(egui::accesskit::Role::Switch, "Country leader")
        .click();
    h.run_steps(3);
    assert_eq!(
        h.state().host.ops,
        vec![EditOp::AddDecl {
            file: PathBuf::from(FILE),
            parent: Some(character_path("PaulVanZeeland")),
            // The first sub-ideology the game offers.
            text: "countryLeader {\n    ideology = despotism\n}".into(),
        }]
    );
}

#[test]
fn toggling_a_role_off_removes_it() {
    let mut h = harness("LeopoldIII", FakeHost::new(EXAMPLE));
    h.get_by_role_and_label(egui::accesskit::Role::Switch, "Corps commander")
        .click();
    h.run_steps(3);
    let ops = h.state().host.ops.clone();
    assert_eq!(ops.len(), 1, "{ops:?}");
    let after = replaced(EXAMPLE, &ops);
    assert!(!after.contains("corpsCommander"), "{after}");
    assert!(after.contains("countryLeader"), "{after}");
}

#[test]
fn trait_picker_offers_only_the_roles_traits() {
    let mut h = harness("EmileMuselier", FakeHost::new(EXAMPLE));
    h.get_by_label(&format!("{}  Add trait", icon::PLUS))
        .click();
    h.run_steps(3);
    // Navy leader: navy and any-leader traits only.
    h.get_by_role_and_label(egui::Role::Button, "Lucky");
    assert!(h.query_by_label("Career Officer").is_none());
    assert!(h.query_by_label("Cautious").is_none());
    h.get_by_role_and_label(egui::Role::Button, "Lucky").click();
    h.run_steps(3);
    let ops = h.state().host.ops.clone();
    assert_eq!(ops.len(), 1, "{ops:?}");
    let after = replaced(EXAMPLE, &ops);
    assert!(after.contains("traits = [seawolf, lucky]"), "{after}");
}

#[test]
fn removing_a_trait_chip() {
    let mut h = harness("LeopoldIII", FakeHost::new(EXAMPLE));
    h.get_by_label("Remove trait Organizer").click();
    h.run_steps(3);
    let after = replaced(EXAMPLE, &h.state().host.ops);
    assert!(after.contains("traits = [career_officer]"), "{after}");
}

#[test]
fn skill_input_sets_the_role_field() {
    let mut h = harness("EmileMuselier", FakeHost::new(EXAMPLE));
    // The first number of the navy leader is its skill (3).
    let skill = h
        .query_all_by_role(egui::accesskit::Role::SpinButton)
        .next()
        .expect("skill input");
    assert_eq!(skill.value().as_deref(), Some("3"));
    skill.click();
    h.run_steps(2);
    h.event(egui::Event::Key {
        key: egui::Key::A,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::COMMAND,
    });
    h.event(egui::Event::Text("4".into()));
    h.run_steps(1);
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
    let ops = h.state().host.ops.clone();
    assert_eq!(ops.len(), 1, "{ops:?}");
    let after = replaced(EXAMPLE, &ops);
    assert!(after.contains("skill = 4"), "{after}");
}

#[test]
fn picking_a_mod_portrait_writes_its_key() {
    let host = FakeHost::new(EXAMPLE);
    let dir = host.root.join("icons/portraits");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("leo.png"), png(4, 6)).unwrap();
    let mut h = harness("LeopoldIII", host);
    h.get_by_label("Change portrait").click();
    h.run_steps(3);
    h.get_by_role_and_label(egui::Role::Button, "leo").click();
    h.run_steps(3);
    assert_eq!(
        h.state().host.ops,
        vec![EditOp::SetField {
            decl: character_path("LeopoldIII"),
            field: "portrait".into(),
            value: Some("leo".into()),
        }]
    );
}

#[derive(Debug)]
struct Dropped {
    path: PathBuf,
}

impl egui::DroppedFile for Dropped {
    fn path(&self) -> &Path {
        &self.path
    }
    fn bytes(&self) -> Result<Vec<u8>, String> {
        std::fs::read(&self.path).map_err(|e| e.to_string())
    }
}

#[test]
fn dropping_a_png_copies_it_and_sets_the_portrait() {
    let elsewhere = tempfile::tempdir().unwrap();
    let src = elsewhere.path().join("King Leopold.png");
    std::fs::write(&src, png(8, 10)).unwrap();
    let mut h = harness("LeopoldIII", FakeHost::new(EXAMPLE));
    h.input_mut()
        .dropped_files
        .push(Arc::new(Dropped { path: src.clone() }));
    h.run_steps(3);
    let root = h.state().host.root.clone();
    assert_eq!(
        std::fs::read(root.join("icons/portraits/King_Leopold.png")).unwrap(),
        png(8, 10)
    );
    assert_eq!(
        h.state().host.ops,
        vec![EditOp::SetField {
            decl: character_path("LeopoldIII"),
            field: "portrait".into(),
            value: Some("King_Leopold".into()),
        }]
    );
    // Not a PNG: refused with a message, nothing written.
    let bad = elsewhere.path().join("notes.png");
    std::fs::write(&bad, b"text").unwrap();
    let mut h = harness("LeopoldIII", FakeHost::new(EXAMPLE));
    h.input_mut()
        .dropped_files
        .push(Arc::new(Dropped { path: bad }));
    h.run_steps(3);
    assert!(h.state().host.ops.is_empty());
    assert_eq!(h.state().host.errors.len(), 1);
}

#[test]
fn clicking_a_role_selects_it() {
    let mut h = harness("PaulVanZeeland", FakeHost::new(EXAMPLE));
    h.get_by_label("Select the advisor role").click();
    h.run_steps(2);
    assert_eq!(
        h.state().host.selected,
        Some(role_path("PaulVanZeeland", "advisor"))
    );
}

#[test]
fn used_in_lists_the_recruiting_event() {
    let mut h = harness("EmileMuselier", FakeHost::checked(EXAMPLE));
    let label = format!(
        "{}  option \u{201c}Welcome him\u{201d} in event AdmiralArrives",
        icon::ARROW_SQUARE_OUT
    );
    h.get_by_label(&label).click();
    h.run_steps(2);
    let mut want = march_edit::DeclPath {
        file: PathBuf::from(FILE),
        segments: vec![("event".into(), "AdmiralArrives".into())],
    };
    want.segments.push(("option".into(), "Welcome him".into()));
    assert_eq!(h.state().host.selected, Some(want));
}

#[test]
fn renaming_on_the_card() {
    let mut h = harness("LeopoldIII", FakeHost::new(EXAMPLE));
    h.get_by_label("Leopold III").click();
    h.run_steps(3);
    h.event(egui::Event::Key {
        key: egui::Key::A,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::COMMAND,
    });
    h.event(egui::Event::Text("King Leopold".into()));
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
    assert_eq!(
        h.state().host.ops,
        vec![EditOp::SetField {
            decl: character_path("LeopoldIII"),
            field: "name".into(),
            value: Some("\"King Leopold\"".into()),
        }]
    );
}
