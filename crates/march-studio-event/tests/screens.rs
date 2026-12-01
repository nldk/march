//! Screenshots of the event editor on `examples/valid/event_conditions.march`
//! in both themes, rendered offscreen with wgpu, written to
//! `target/studio-screens/` for review. With a game install the window uses
//! the game's art (read at run time, never stored); without one, and in a
//! second pair of shots, the drawn fallback. Skipped when no GPU adapter is
//! available.

mod common;

use common::{
    EXAMPLE, FakeHost, Look, Sprites, apply_look, event_path, game_install, install_fonts,
};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use march_studio_event::EventView;
use std::path::PathBuf;

struct State {
    view: EventView,
    host: FakeHost,
}

fn out_dir() -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/studio-screens");
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn shoot(look: Look, with_art: bool, name: &str) {
    shoot_with(look, with_art, name, egui::vec2(1440.0, 900.0), None);
}

/// `click`: accessible label of something to click before the shot.
fn shoot_with(look: Look, with_art: bool, name: &str, size: egui::Vec2, click: Option<&str>) {
    let mut host = FakeHost::checked(EXAMPLE);
    if with_art && let Some(install) = game_install() {
        host.sprites = Some(Sprites::new(&install));
        host.install = Some(install);
    }
    let state = State {
        view: EventView::new(event_path("CrisisInBrussels")),
        host,
    };
    let build = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        Harness::builder()
            .with_size(size)
            .with_pixels_per_point(1.0)
            .with_context_setup(move |ctx| {
                apply_look(ctx, look);
                install_fonts(ctx);
            })
            .allow_missing_glyphs()
            .wgpu()
            .build_ui_state(
                |ui, s: &mut State| {
                    let rect = ui.max_rect();
                    ui.painter().rect_filled(rect, 0.0, ui.visuals().panel_fill);
                    s.view.ui_with(ui, &mut s.host);
                },
                state,
            )
    }));
    let Ok(mut h) = build else {
        eprintln!("no GPU adapter: screenshot {name} skipped");
        return;
    };
    h.run_steps(6);
    if let Some(label) = click {
        h.get_by_label(label).click();
        h.run_steps(6);
    }
    match h.render() {
        Ok(img) => {
            let path = out_dir().join(format!("{name}.png"));
            img.save(&path).unwrap();
            eprintln!("wrote {}", path.display());
        }
        Err(e) => eprintln!("render failed, {name} skipped: {e}"),
    }
}

#[test]
fn event_editor_screens() {
    shoot(Look::Wartime, true, "event_editor_wartime");
    shoot(Look::Slate, true, "event_editor_slate");
    shoot(Look::Wartime, false, "event_editor_wartime_no_game");
    shoot(Look::Slate, false, "event_editor_slate_no_game");
    // A scene tab squeezed between docked panels.
    shoot_with(
        Look::Wartime,
        true,
        "event_editor_wartime_narrow",
        egui::vec2(960.0, 640.0),
        None,
    );
    for (look, name) in [
        (Look::Wartime, "event_picker_wartime"),
        (Look::Slate, "event_picker_slate"),
    ] {
        shoot_with(
            look,
            true,
            name,
            egui::vec2(1440.0, 900.0),
            Some("Change picture"),
        );
    }
    shoot_with(
        Look::Wartime,
        true,
        "event_editing_title_wartime",
        egui::vec2(1440.0, 900.0),
        Some("Crisis in Brussels"),
    );
}
