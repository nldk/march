//! Screenshots of the focus editor for review (spec §8a), written to
//! `target/studio-screens/`. Needs a GPU adapter (wgpu), so ignored by
//! default: `cargo test -p march-studio-focus --test screens -- --ignored`.
//! Focus icons come from the installed game when it is found.

mod support;

use egui::{Event, PointerButton, Pos2, vec2};
use egui_kittest::Harness;
use march_studio_focus::FocusTreeView;
use march_studio_focus::canvas::cell_rect;
use march_studio_ui::ThemeKind;
use std::path::PathBuf;
use support::fake::{FakeHost, GameIcons};
use support::*;

type State = (FocusTreeView, FakeHost);

fn out_dir() -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/studio-screens");
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn shoot(
    file: &str,
    tree: &str,
    theme: ThemeKind,
    out: &str,
    interact: impl Fn(&mut Harness<State>),
) {
    let mut host = FakeHost::new(&example(file));
    host.theme = theme;
    host.icons = GameIcons::from_install();
    let view = FocusTreeView::new(tree_path(tree));
    let mut h = Harness::builder()
        .with_size(vec2(1280.0, 760.0))
        .with_pixels_per_point(1.5)
        .with_theme(egui::Theme::Dark)
        .wgpu()
        .build_ui_state(
            |ui, (view, host): &mut State| view.show(ui, host),
            (view, host),
        );
    for _ in 0..4 {
        h.step();
    }
    interact(&mut h);
    for _ in 0..4 {
        h.step();
    }
    let img = h.render().expect("render (needs a GPU adapter)");
    let path = out_dir().join(out);
    img.save(&path).unwrap();
    println!("wrote {}", path.display());
}

fn center_of(h: &Harness<State>, name: &str) -> Pos2 {
    let view = &h.state().0;
    let n = view
        .model()
        .unwrap()
        .nodes
        .iter()
        .find(|n| n.name == name)
        .unwrap()
        .clone();
    view.canvas()
        .camera
        .rect_to_screen(view.canvas().view, cell_rect(n.x, n.y))
        .center()
}

fn select_and_hover(h: &mut Harness<State>) {
    let p = center_of(h, "Neutrality");
    for pressed in [true, false] {
        h.event(Event::PointerButton {
            pos: p,
            button: PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        });
        h.step();
    }
    let q = center_of(h, "Factories");
    h.hover_at(q);
    h.step();
}

#[test]
#[ignore = "needs a GPU adapter; writes target/studio-screens"]
fn studio_screens() {
    for (theme, tag) in [(ThemeKind::Wartime, "wartime"), (ThemeKind::Slate, "slate")] {
        shoot(
            "focus_tree_basic.march",
            "Belgium",
            theme,
            &format!("focus_tree_basic_{tag}.png"),
            select_and_hover,
        );
        shoot(
            "class_branch.march",
            "BelgiumIndustry",
            theme,
            &format!("class_branch_{tag}.png"),
            |_| {},
        );
    }
    // Mid-drag: ghost, target slot and anchor chip.
    shoot(
        "focus_tree_basic.march",
        "Belgium",
        ThemeKind::Wartime,
        "focus_tree_basic_dragging.png",
        |h| {
            let from = center_of(h, "Fortify");
            let z = h.state().0.canvas().camera.zoom;
            let to = center_of(h, "Neutrality") + vec2(0.0, 130.0 * z);
            h.hover_at(from);
            h.step();
            h.event(Event::PointerButton {
                pos: from,
                button: PointerButton::Primary,
                pressed: true,
                modifiers: Default::default(),
            });
            h.step();
            for k in 1..=5 {
                h.hover_at(from + (to - from) * (k as f32 / 5.0));
                h.step();
            }
        },
    );
}
