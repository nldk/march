//! The canvas driven with simulated pointer input (egui_kittest, no GPU).

mod support;

use egui::{Event, Modifiers, PointerButton, Pos2, Vec2, pos2, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use march_edit::EditOp;
use march_studio_focus::FocusTreeView;
use march_studio_focus::canvas::{BOX_H, UNIT_X, UNIT_Y, cell_rect};
use march_studio_ui::Selection;
use support::fake::FakeHost;
use support::*;

type State = (FocusTreeView, FakeHost);

fn harness() -> Harness<'static, State> {
    let host = FakeHost::new(&example("focus_tree_basic.march"));
    let view = FocusTreeView::new(tree_path("Belgium"));
    let mut h = Harness::builder()
        .with_size(vec2(1100.0, 700.0))
        .build_ui_state(
            |ui, (view, host): &mut State| view.show(ui, host),
            (view, host),
        );
    h.step();
    h.step();
    h
}

/// Screen rect of a focus.
fn rect_of(h: &Harness<State>, name: &str) -> egui::Rect {
    let view = &h.state().0;
    let m = view.model().unwrap();
    let n = m.nodes.iter().find(|n| n.name == name).unwrap();
    view.canvas()
        .camera
        .rect_to_screen(view.canvas().view, cell_rect(n.x, n.y))
}

fn world_to_screen(h: &Harness<State>, p: Pos2) -> Pos2 {
    let c = h.state().0.canvas();
    c.camera.to_screen(c.view, p)
}

fn press(h: &mut Harness<State>, pos: Pos2, pressed: bool, modifiers: Modifiers) {
    h.event_modifiers(
        Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers,
        },
        modifiers,
    );
}

fn click(h: &mut Harness<State>, pos: Pos2) {
    h.hover_at(pos);
    h.step();
    press(h, pos, true, Modifiers::NONE);
    h.step();
    press(h, pos, false, Modifiers::NONE);
    h.step();
    h.step();
}

fn drag(h: &mut Harness<State>, from: Pos2, to: Pos2, modifiers: Modifiers) {
    h.hover_at(from);
    h.step();
    press(h, from, true, modifiers);
    h.step();
    for k in 1..=6 {
        h.event_modifiers(
            Event::PointerMoved(from + (to - from) * (k as f32 / 6.0)),
            modifiers,
        );
        h.step();
    }
    press(h, to, false, modifiers);
    h.step();
    h.step();
}

fn focus_path(name: &str) -> Selection {
    let mut p = tree_path("Belgium");
    p.segments.push(("focus".into(), name.into()));
    Selection::Decl(p)
}

#[test]
fn click_selects_decl() {
    let mut h = harness();
    let r = rect_of(&h, "Industry");
    click(&mut h, r.center());
    assert_eq!(h.state().1.selection, focus_path("Industry"));
    assert_eq!(h.state().0.canvas().selected, ["m__Industry"]);
    // Empty space selects the tree itself (its settings in the Inspector).
    let empty = world_to_screen(&h, pos2(7.0 * UNIT_X, 2.6 * UNIT_Y));
    click(&mut h, empty);
    assert_eq!(h.state().1.selection, Selection::Decl(tree_path("Belgium")));
    assert!(h.state().0.canvas().selected.is_empty());
}

#[test]
fn hierarchy_selection_is_followed() {
    let mut h = harness();
    h.state_mut().1.selection = focus_path("Fortify");
    h.step();
    assert_eq!(h.state().0.canvas().selected, ["m__Fortify"]);
}

#[test]
fn drag_emits_offset_op() {
    let mut h = harness();
    let r = rect_of(&h, "Alliance");
    let z = h.state().0.canvas().camera.zoom;
    let to = r.center() + vec2(2.0 * UNIT_X * z, UNIT_Y * z);
    drag(&mut h, r.center(), to, Modifiers::NONE);
    let applied = &h.state().1.applied;
    assert_eq!(applied.len(), 1, "{applied:?}");
    let (name, args) = hint_of(&applied[0]);
    assert_eq!(
        (name.as_str(), args.as_deref()),
        ("Alliance", Some("dx: 2, dy: 1"))
    );
    // Shown at the new place at once; nothing else moved.
    let m = h.state().0.model().unwrap();
    let pos: Vec<(&str, i32, i32)> = m
        .nodes
        .iter()
        .map(|n| (n.name.as_str(), n.x, n.y))
        .collect();
    assert_eq!(
        pos,
        [
            ("Industry", 2, 0),
            ("Factories", 0, 1),
            ("Neutrality", 2, 1),
            ("Alliance", 6, 2),
            ("Fortify", 0, 2)
        ]
    );
}

#[test]
fn small_drag_moves_nothing() {
    let mut h = harness();
    let r = rect_of(&h, "Alliance");
    drag(
        &mut h,
        r.center(),
        r.center() + Vec2::splat(12.0),
        Modifiers::NONE,
    );
    assert!(h.state().1.applied.is_empty());
}

#[test]
fn box_select_selects_inside() {
    let mut h = harness();
    let from = world_to_screen(&h, pos2(-30.0, UNIT_Y - 6.0));
    let to = world_to_screen(&h, pos2(2.0 * UNIT_X + 60.0, UNIT_Y + BOX_H + 8.0));
    drag(&mut h, from, to, Modifiers::NONE);
    let mut sel = h.state().0.canvas().selected.clone();
    sel.sort();
    assert_eq!(sel, ["m__Factories", "m__Neutrality"]);
    assert!(h.state().1.applied.is_empty());
}

#[test]
fn link_drag_adds_prerequisite() {
    let mut h = harness();
    let n = rect_of(&h, "Neutrality");
    let a = rect_of(&h, "Alliance");
    let handle = pos2(n.center().x, n.bottom() - 2.0);
    drag(&mut h, handle, a.center(), Modifiers::NONE);
    let applied = &h.state().1.applied;
    assert_eq!(
        applied.as_slice(),
        [EditOp::SetClause {
            decl: match focus_path("Alliance") {
                Selection::Decl(d) => d,
                _ => unreachable!(),
            },
            clause: "requires".into(),
            expr: Some("Industry && Neutrality".into()),
        }]
    );
}

#[test]
fn link_drag_with_ctrl_makes_an_or_group() {
    let mut h = harness();
    let n = rect_of(&h, "Neutrality");
    let a = rect_of(&h, "Alliance");
    let handle = pos2(n.center().x, n.bottom() - 2.0);
    drag(&mut h, handle, a.center(), Modifiers::COMMAND);
    match &h.state().1.applied[..] {
        [EditOp::SetClause { expr, .. }] => {
            assert_eq!(expr.as_deref(), Some("Industry || Neutrality"))
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn delete_key_asks_first() {
    let mut h = harness();
    let r = rect_of(&h, "Fortify");
    click(&mut h, r.center());
    h.key_press(egui::Key::Delete);
    h.step();
    h.step();
    assert!(
        h.state().1.applied.is_empty(),
        "nothing deleted before confirming"
    );
    h.get_by_label("Delete").click();
    h.step();
    h.step();
    let applied = &h.state().1.applied;
    assert!(
        matches!(applied.last(), Some(EditOp::RemoveDecl { decl }) if decl.segments[1].1 == "Fortify"),
        "{applied:?}"
    );
}

#[test]
fn refused_edit_shows_the_checked_layout_again() {
    let mut h = harness();
    h.state_mut().1.refuse = true;
    let r = rect_of(&h, "Alliance");
    let before = (r.center(), h.state().0.model().unwrap().nodes.clone());
    let z = h.state().0.canvas().camera.zoom;
    drag(
        &mut h,
        r.center(),
        r.center() + vec2(2.0 * UNIT_X * z, 0.0),
        Modifiers::NONE,
    );
    h.step();
    assert!(h.state().1.applied.is_empty());
    let errors = &h.state().1.errors;
    assert!(
        errors.iter().any(|e| e.contains("syntax errors")),
        "{errors:?}"
    );
    assert_eq!(h.state().0.model().unwrap().nodes, before.1);
}

/// While dragging, the hint line says which `@layout` the drop writes,
/// with the numbers (offset from the automatic position).
#[test]
fn drag_hint_shows_the_offset() {
    let mut h = harness();
    let r = rect_of(&h, "Alliance");
    let z = h.state().0.canvas().camera.zoom;
    let to = r.center() + vec2(2.0 * UNIT_X * z, UNIT_Y * z);
    h.hover_at(r.center());
    h.step();
    press(&mut h, r.center(), true, Modifiers::NONE);
    h.step();
    for k in 1..=6 {
        h.event(Event::PointerMoved(
            r.center() + (to - r.center()) * (k as f32 / 6.0),
        ));
        h.step();
    }
    let (view, _) = h.state();
    let hint = view.canvas().move_hint(view.model().unwrap());
    assert_eq!(
        hint,
        "Release to move Alliance: @layout(dx: 2, dy: 1) · Esc cancels"
    );
    // Back where it started: the hint says the offset goes away.
    h.event(Event::PointerMoved(r.center()));
    h.step();
    let (view, _) = h.state();
    assert!(
        view.canvas()
            .move_hint(view.model().unwrap())
            .contains("back at its automatic place"),
    );
    press(&mut h, r.center(), false, Modifiers::NONE);
    h.step();
}
