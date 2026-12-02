//! Screenshots of the country setup editor in both themes, every tab,
//! rendered offscreen with wgpu, written to
//! `target/studio-screens/setup-*.png` for review. Flags come from the
//! installed game when there is one (read at run time, never stored).
//! Skipped when no GPU adapter is available.

mod common;

use common::{FakeHost, MOD, setup_path};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use march_studio_setup::{CountrySetupView, Tab};
use march_studio_ui::{Theme, ThemeKind};
use std::path::PathBuf;

struct State {
    view: CountrySetupView,
    host: FakeHost,
}

fn out_dir() -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/studio-screens");
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// `click`: accessible labels to click before the shot.
fn shoot(theme: ThemeKind, host: FakeHost, tab: Tab, bookmark: usize, name: &str, click: &[&str]) {
    let mut view = CountrySetupView::new(setup_path("BEL"));
    view.tab = tab;
    let state = State { view, host };
    let build = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        Harness::builder()
            .with_size(egui::vec2(1280.0, 820.0))
            .with_pixels_per_point(1.0)
            .with_context_setup(move |ctx| {
                march_studio_ui::install_fonts(ctx);
                Theme::get(theme).apply(ctx);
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
    h.run_steps(4);
    if bookmark > 0 {
        h.state_mut().view.bookmark = bookmark;
        h.run_steps(4);
    }
    for label in click {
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
fn screenshots_both_themes() {
    for (theme, t) in [(ThemeKind::Wartime, "wartime"), (ThemeKind::Slate, "slate")] {
        let host = || FakeHost::new(MOD).with_install();
        shoot(
            theme,
            host(),
            Tab::Overview,
            0,
            &format!("setup-overview-{t}"),
            &[],
        );
        shoot(
            theme,
            host(),
            Tab::Politics,
            0,
            &format!("setup-politics-{t}"),
            &[],
        );
        shoot(
            theme,
            host(),
            Tab::Spirits,
            0,
            &format!("setup-spirits-{t}"),
            &[],
        );
        shoot(
            theme,
            host(),
            Tab::Research,
            0,
            &format!("setup-research-{t}"),
            &["Infantry"],
        );
        shoot(
            theme,
            host(),
            Tab::Diplomacy,
            0,
            &format!("setup-diplomacy-{t}"),
            &[],
        );
        shoot(
            theme,
            host(),
            Tab::Flags,
            0,
            &format!("setup-flags-{t}"),
            &[],
        );
        shoot(theme, host(), Tab::Army, 0, &format!("setup-army-{t}"), &[]);
        shoot(
            theme,
            host(),
            Tab::Overview,
            1,
            &format!("setup-1939-{t}"),
            &[],
        );
        shoot(
            theme,
            host(),
            Tab::Overview,
            0,
            &format!("setup-dlc-menu-{t}"),
            &["Preview as"],
        );
        shoot(
            theme,
            FakeHost::without_game(MOD),
            Tab::Overview,
            0,
            &format!("setup-nogame-{t}"),
            &[],
        );
    }
}
