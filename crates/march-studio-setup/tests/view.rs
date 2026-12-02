//! The country setup editor driven like a user: switches, rows, resets,
//! chips and pickers, against a fake Studio (fixture start reader).

mod common;

use common::{FILE, FakeHost, MOD, setup_path};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use march_studio_setup::{CountrySetupView, Tab};
use march_studio_ui::Picked;
use std::path::Path;

struct State {
    view: CountrySetupView,
    host: FakeHost,
}

fn harness(host: FakeHost, tab: Tab) -> Harness<'static, State> {
    let mut view = CountrySetupView::new(setup_path("BEL"));
    view.tab = tab;
    let mut h = Harness::builder()
        .with_size(egui::vec2(1280.0, 900.0))
        .with_context_setup(|ctx| {
            march_studio_ui::install_fonts(ctx);
            march_studio_ui::Theme::get(march_studio_ui::ThemeKind::Wartime).apply(ctx);
        })
        .allow_missing_glyphs()
        .build_ui_state(
            |ui, s: &mut State| s.view.ui_with(ui, &mut s.host),
            State { view, host },
        );
    h.run_steps(3);
    h
}

fn text(h: &Harness<'_, State>) -> String {
    h.state().host.texts[Path::new(FILE)].clone()
}

fn has_label(h: &Harness<'_, State>, label: &str) -> bool {
    h.query_by_label(label).is_some()
}

#[test]
fn dlc_preview_switch_recomputes() {
    let mut h = harness(FakeHost::new(MOD), Tab::Spirits);
    // A player with every DLC gets the DLC branch's spirit.
    assert!(has_label(&h, "Divided Nation"));
    assert!(has_label(&h, "Neutrality"));
    h.get_by_label("Preview as").click();
    h.run_steps(3);
    h.get_by_label("No DLC").click();
    h.run_steps(4);
    assert!(
        !has_label(&h, "Divided Nation"),
        "without the DLC the branch's spirit is gone"
    );
    assert!(has_label(&h, "Neutrality"));
    // The mod's own spirit is there for every player.
    assert!(has_label(&h, "War Economy"));
    // Research recomputes too: the DLC-B technology is not researched.
    h.state_mut().view.tab = Tab::Research;
    h.run_steps(3);
    h.get_by_label("Artillery").click();
    h.run_steps(3);
    let checked = |h: &Harness<'_, State>| {
        h.get_by_role_and_label(egui::accesskit::Role::CheckBox, "Artillery I")
            .accesskit_node()
            .toggled()
            == Some(egui::accesskit::Toggled::True)
    };
    assert!(!checked(&h), "no DLC: not researched");
    h.state_mut().view.dlc = None;
    h.run_steps(3);
    assert!(checked(&h), "all DLC: researched");
    // Nothing was written by previewing.
    assert!(h.state().host.ops.is_empty());
}

#[test]
fn setup_editor_without_game() {
    let mut h = harness(FakeHost::without_game(MOD), Tab::Overview);
    h.run_steps(3);
    assert!(has_label(&h, "This needs the game"));
    assert!(h.query_by_label("Stability").is_none(), "no empty values");
    for tab in Tab::ALL {
        h.state_mut().view.tab = tab;
        h.run_steps(2);
        assert!(has_label(&h, "This needs the game"), "{tab:?}");
    }
    assert!(h.state().host.ops.is_empty());
}

#[test]
fn unknown_country_says_so() {
    let mut view_host = FakeHost::new("setup XYZ {\n}\n");
    view_host
        .texts
        .insert(FILE.into(), "setup XYZ {\n}\n".into());
    let mut view = CountrySetupView::new(setup_path("XYZ"));
    view.tab = Tab::Overview;
    let mut h = Harness::builder()
        .with_size(egui::vec2(1000.0, 700.0))
        .allow_missing_glyphs()
        .build_ui_state(
            |ui, s: &mut State| s.view.ui_with(ui, &mut s.host),
            State {
                view,
                host: view_host,
            },
        );
    h.run_steps(3);
    assert!(has_label(&h, "The game has no country XYZ"));
}

#[test]
fn reset_button_resets_only_that_field() {
    let mut h = harness(FakeHost::new(MOD), Tab::Overview);
    assert!(has_label(&h, "game: 45%"));
    h.get_by_label("Reset stability to game").click();
    h.run_steps(3);
    let after = text(&h);
    assert_eq!(after, MOD.replacen("    stability = 65%\n", "", 1));
    assert_eq!(h.state().host.ops.len(), 1);
    // The row now shows the game's value, unchanged.
    assert!(h.query_by_label("Reset stability to game").is_none());
}

#[test]
fn editing_stability_writes_the_setup() {
    let mut h = harness(FakeHost::new(MOD), Tab::Overview);
    h.get_by_role_and_label(egui::accesskit::Role::SpinButton, "War support")
        .click();
    h.run_steps(2);
    h.event(egui::Event::Key {
        key: egui::Key::A,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::COMMAND,
    });
    h.event(egui::Event::Text("25".into()));
    h.run_steps(1);
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
    let after = text(&h);
    assert!(
        after.contains("setup BEL {\n    stability = 65%\n"),
        "{after}"
    );
    assert!(after.contains("    warSupport = 25%\n}"), "{after}");
}

#[test]
fn first_edit_creates_the_setup() {
    let mut h = harness(FakeHost::new("spirit X {\n}\n"), Tab::Flags);
    let input = h.get_by_label("New flag");
    input.click();
    h.run_steps(2);
    h.event(egui::Event::Text("rework_active".into()));
    h.run_steps(1);
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
    let after = text(&h);
    assert!(
        after.ends_with("setup BEL {\n    flags += [rework_active]\n}\n"),
        "{after}"
    );
}

#[test]
fn bookmark_switch_shows_later_value() {
    let mut h = harness(FakeHost::new(MOD), Tab::Overview);
    h.get_by_label("Bookmark").click();
    h.run_steps(3);
    h.get_by_label("1939.8.14  \u{b7}  Blitzkrieg").click();
    h.run_steps(4);
    assert_eq!(h.state().view.bookmark, 1);
    // The 1936 change carries forward; the game's own 1939 value is shown.
    assert!(has_label(&h, "game: 30%"));
    assert!(has_label(&h, "set on 1936.1.1"));
}

#[test]
fn carry_forward_note_adds_at_block() {
    let mut h = harness(FakeHost::new(MOD), Tab::Overview);
    let note = "The game changes the stability again on 1939.8.14 — your 1936.1.1 value is kept.";
    assert!(has_label(&h, note));
    h.get_by_label("Change it in 1939 too…").click();
    h.run_steps(4);
    let after = text(&h);
    assert!(
        after.contains("    at \"1939.8.14\" {\n        stability = 30%\n    }\n}"),
        "{after}"
    );
    assert_eq!(h.state().view.bookmark, 1, "shows the 1939 bookmark");
    // At 1939 the value now comes from the `at` block: no note, and
    // edits there go into it.
    assert!(h.query_by_label(note).is_none());
}

#[test]
fn research_marks_game_and_added() {
    let mut h = harness(FakeHost::new(MOD), Tab::Research);
    h.get_by_label("Infantry").click();
    h.run_steps(3);
    assert!(has_label(&h, "added by you"));
    assert!(has_label(&h, "removed by you"));
    assert!(has_label(&h, "game"));
    // Ticking the removed technology takes it out of `research -=`.
    h.get_by_role_and_label(egui::accesskit::Role::CheckBox, "Support Equipment")
        .click();
    h.run_steps(3);
    let after = text(&h);
    assert!(!after.contains("research -="), "{after}");
    assert!(after.contains("research += [game.infantry_weapons1]"));
}

#[test]
fn spirit_chip_removes_and_restores() {
    let mut h = harness(FakeHost::new(MOD), Tab::Spirits);
    h.get_by_label("Remove Neutrality").click();
    h.run_steps(3);
    assert!(text(&h).contains("spirits -= [game.BEL_neutrality_idea]"));
    h.get_by_label("Restore Neutrality").click();
    h.run_steps(3);
    assert_eq!(text(&h), MOD);
}

#[test]
fn popularity_drag_writes_shares_summing_to_100() {
    let mut h = harness(FakeHost::new(MOD), Tab::Politics);
    let handle = h.get_by_label("Split between Democratic and Fascism");
    let r = handle.rect();
    let from = r.center();
    let to = egui::pos2(from.x - 60.0, from.y);
    h.event(egui::Event::PointerMoved(from));
    h.run_steps(1);
    h.event(egui::Event::PointerButton {
        pos: from,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: Default::default(),
    });
    h.run_steps(1);
    for i in 1..=6 {
        h.event(egui::Event::PointerMoved(egui::pos2(
            from.x - 10.0 * i as f32,
            from.y,
        )));
        h.run_steps(1);
    }
    h.event(egui::Event::PointerButton {
        pos: to,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: Default::default(),
    });
    h.run_steps(3);
    let after = text(&h);
    let line = after
        .lines()
        .find(|l| l.contains("popularity {"))
        .expect("popularity block")
        .to_owned();
    let sum: u32 = line
        .split(';')
        .filter_map(|p| p.split('=').nth(1))
        .map(|v| {
            v.trim()
                .trim_end_matches('}')
                .trim()
                .trim_end_matches('%')
                .parse::<u32>()
                .unwrap()
        })
        .sum();
    assert_eq!(sum, 100, "{line}");
    assert!(
        !line.contains("democratic = 58%"),
        "the split moved: {line}"
    );
    assert!(line.contains("communism = 5%; neutrality = 20%"), "{line}");
}

#[test]
fn guarantee_pick_adds_and_removes_in_one_edit() {
    let mut h = harness(FakeHost::new(MOD), Tab::Diplomacy);
    h.get_by_label("Pick guarantees on the map").click();
    h.run_steps(3);
    let req = h.state_mut().host.picks.pop().expect("a map pick request");
    assert_eq!(req.kind, march_studio_ui::PickKind::Countries);
    // The user keeps Luxembourg (the game's), drops the Netherlands (the
    // mod's) and adds France.
    let ops = (req.on_pick)(&Picked::Countries(vec!["LUX".into(), "FRA".into()]));
    assert_eq!(ops.len(), 1, "one undo step");
    let after = common::apply_text(MOD, &ops[0]);
    assert!(after.contains("guarantee += [FRA]"), "{after}");
    assert!(!after.contains("HOL]"), "{after}");
}

#[test]
fn capital_pick_writes_state() {
    let mut h = harness(FakeHost::new(MOD), Tab::Overview);
    h.get_by_label("Pick the capital on the map").click();
    h.run_steps(3);
    let req = h.state_mut().host.picks.pop().expect("a map pick request");
    assert_eq!(req.current, Some(Picked::State(6)));
    let ops = (req.on_pick)(&Picked::State(7));
    let after = common::apply_text(MOD, &ops[0]);
    assert!(
        after.contains("setup BEL {\n    stability = 65%\n"),
        "{after}"
    );
    assert!(after.contains("    capital = State(7)\n}"), "{after}");
}

#[test]
fn broken_code_is_not_edited() {
    let broken = "setup BEL {\n    stability = \n";
    let mut h = harness(FakeHost::new(broken), Tab::Overview);
    h.run_steps(2);
    assert!(has_label(&h, "The code has an error"));
    assert!(h.state().host.ops.is_empty());
}
