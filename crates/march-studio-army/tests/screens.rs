//! Screenshots of the Army tab in both themes, rendered offscreen with
//! wgpu, written to `target/studio-screens/army-*.png` for review. With a
//! game install the battalion icons, sub-units and place names come from
//! the game (read at run time, never stored); one set shows the tab
//! without a game. Skipped when no GPU adapter is available.

mod common;

use common::{FakeHost, KEEPS, OWNED, game_install, setup_path};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use march_studio_army::ArmyView;
use march_studio_ui::{Theme, ThemeKind};
use std::path::PathBuf;

struct State {
    view: ArmyView,
    host: FakeHost,
}

fn out_dir() -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/studio-screens");
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

const TOO_BIG: &str = "setup BEL {\n    army {\n        template Big {\n            regiments = [[infantry], [infantry], [infantry], [infantry], [infantry], [infantry]]\n            support = [engineer]\n        }\n    }\n}\n";

/// `click`: accessible labels (or label prefixes) to click before the shot.
fn shoot(theme: ThemeKind, text: &str, with_game: bool, name: &str, click: &[&str]) {
    let mut host = FakeHost::new(text);
    if with_game {
        // The banner shots show Belgium's real army.
        host = host.with_game(text == KEEPS);
    } else {
        host.catalog = None;
    }
    let state = State {
        view: ArmyView::new(setup_path("BEL")),
        host,
    };
    let build = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        Harness::builder()
            .with_size(egui::vec2(1280.0, 860.0))
            .with_pixels_per_point(1.0)
            .with_context_setup(move |ctx| {
                march_studio_ui::install_fonts(ctx);
                Theme::get(theme).apply(ctx);
            })
            .with_accessibility_check(false)
            .wgpu()
            .build_ui_state(
                |ui, s: &mut State| {
                    let rect = ui.max_rect();
                    ui.painter().rect_filled(rect, 0.0, ui.visuals().panel_fill);
                    egui::Frame::new()
                        .inner_margin(egui::Margin::same(16))
                        .show(ui, |ui| s.view.ui_with(ui, &mut s.host));
                },
                state,
            )
    }));
    let Ok(mut h) = build else {
        eprintln!("no GPU adapter: screenshot {name} skipped");
        return;
    };
    h.run_steps(6);
    for label in click {
        match h.query_by_label(label) {
            Some(n) => n.click(),
            None => h.query_by_label_contains(label).expect(label).click(),
        }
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
fn screenshots_both_themes() {
    if game_install().is_none() {
        eprintln!("no game install: shots use the generic look");
    }
    for (theme, tag) in [(ThemeKind::Wartime, "wartime"), (ThemeKind::Slate, "slate")] {
        shoot(theme, KEEPS, true, &format!("army-game-{tag}"), &[]);
        shoot(
            theme,
            KEEPS,
            true,
            &format!("army-imported-{tag}"),
            &["Edit the army"],
        );
        shoot(theme, OWNED, true, &format!("army-owned-{tag}"), &[]);
        shoot(
            theme,
            OWNED,
            true,
            &format!("army-picker-{tag}"),
            &["Add a regiment"],
        );
        shoot(
            theme,
            OWNED,
            true,
            &format!("army-division-{tag}"),
            &["2e Infanterie"],
        );
        shoot(theme, OWNED, false, &format!("army-nogame-{tag}"), &[]);
        shoot(theme, TOO_BIG, true, &format!("army-toobig-{tag}"), &[]);
    }
}
