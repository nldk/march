//! Map actions on code boxes: the gutter icon of a line with a literal
//! asks the picker for that literal, preselected, and the pick replaces
//! exactly that literal (headless, no GPU).

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use march_edit::EditOp;
use march_studio_ui::maplit::{Names, TagOracle};
use march_studio_ui::widgets::{CodeBox, MapPickTarget};
use march_studio_ui::{PickKind, PickNames, Picked, Picker, Theme, ThemeKind, install_fonts, pick};
use std::sync::Arc;

struct State {
    text: String,
    picker: Picker,
}

fn harness(text: &str) -> Harness<'static, State> {
    Harness::builder()
        .with_size([700.0, 300.0])
        // The code box itself has no label (part 1).
        .with_accessibility_check(false)
        .with_context_setup(|ctx| {
            install_fonts(ctx);
            Theme::get(ThemeKind::Wartime).apply(ctx);
        })
        .build_ui_state(
            |ui, s: &mut State| {
                CodeBox::new(&mut s.text)
                    .id_salt("box")
                    .rows(4)
                    .map_picks(
                        &mut s.picker,
                        MapPickTarget {
                            file: "src/a.march".into(),
                            base: 100,
                            names: Arc::new(Names::default()),
                            tags: TagOracle::heuristic(),
                        },
                    )
                    .show(ui);
            },
            State {
                text: text.to_owned(),
                picker: Picker::default(),
            },
        )
}

#[test]
fn gutter_icon_asks_for_the_literal_and_replaces_it_exactly() {
    let text = "let a = 1\nfortify(State(34), level: 2)\nx = BEL\n";
    let mut h = harness(text);
    h.run_steps(2);
    // Line 1 has no literal: no icon for it.
    assert_eq!(h.query_all_by_label_contains("on the map").count(), 2);
    h.get_by_label("Pick State 34 on the map").click();
    h.run_steps(2);
    let req = h.state_mut().picker.take().expect("a picker request");
    assert_eq!(req.kind, PickKind::State);
    assert_eq!(req.current, Some(Picked::State(34)));
    let mut names = PickNames::default();
    names.states.insert(6, "Flanders".into());
    let ops = pick::with_names(&names, || (req.on_pick)(&Picked::State(6)));
    // Offsets are file offsets (the box starts at byte 100).
    assert_eq!(
        ops,
        vec![EditOp::ReplaceText {
            file: "src/a.march".into(),
            start: 100 + 18,
            end: 100 + 27,
            text: "State(6) /* Flanders */".into(),
        }]
    );

    h.get_by_label("Pick BEL on the map").click();
    h.run_steps(2);
    let req = h.state_mut().picker.take().expect("a picker request");
    assert_eq!(req.kind, PickKind::Country);
    assert_eq!(req.current, Some(Picked::Country("BEL".into())));
}

#[test]
fn several_literals_on_a_line_share_one_icon_with_a_menu() {
    let mut h = harness("transfer(State(6), BEL)\n");
    h.run_steps(2);
    h.get_by_label("Pick on the map: State 6, BEL").click();
    h.run_steps(2);
    assert!(!h.state().picker.has_pending(), "the menu opens first");
    h.get_by_label(&format!("{}  BEL", march_studio_ui::icons::MAP_TRIFOLD))
        .click();
    h.run_steps(2);
    let req = h.state_mut().picker.take().expect("a picker request");
    assert_eq!(req.kind, PickKind::Country);
}

#[test]
fn insert_from_map_in_the_context_menu() {
    let mut h = harness("a = \n");
    h.run_steps(2);
    let text_input = h.get_by_role(egui::accesskit::Role::MultilineTextInput);
    text_input.click_secondary();
    h.run_steps(2);
    h.get_by_label_contains("Insert from map").hover();
    h.run_steps(3);
    h.get_by_label("Province").click();
    h.run_steps(2);
    let req = h.state_mut().picker.take().expect("a picker request");
    assert_eq!((req.kind, req.current.clone()), (PickKind::Province, None));
    let ops = (req.on_pick)(&Picked::Province(7));
    let EditOp::ReplaceText {
        start, end, text, ..
    } = &ops[0]
    else {
        panic!("{ops:?}")
    };
    assert_eq!(start, end);
    assert_eq!(text, "Province(7)");
}
