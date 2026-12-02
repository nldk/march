//! Screenshots of the spirit editor on `examples/valid/spirit_basic.march`
//! in both themes, rendered offscreen with wgpu, written to
//! `target/studio-screens/` for review. With a game install the icon and
//! the picker use the game's art (read at run time, never stored); without
//! one, the drawn fallback. Skipped when no GPU adapter is available.

mod common;

use common::{EXAMPLE, FakeHost, game_install, setup, spirit_path};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use march_studio_spirit::SpiritView;
use march_studio_ui::ThemeKind;
use std::path::PathBuf;

struct State {
    view: SpiritView,
    host: FakeHost,
}

fn out_dir() -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/studio-screens");
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

struct Shot<'a> {
    theme: ThemeKind,
    with_art: bool,
    name: &'a str,
    size: egui::Vec2,
    spirit: &'a str,
    /// Accessible label of something to click before the shot.
    click: Option<&'a str>,
}

fn shoot(s: Shot) {
    let project = tempfile::tempdir().unwrap();
    let mut host = FakeHost::checked(EXAMPLE);
    if s.with_art {
        host = host.with_art(game_install(), project.path());
    }
    let state = State {
        view: SpiritView::new(spirit_path(s.spirit)),
        host,
    };
    let theme = s.theme;
    let build = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        Harness::builder()
            .with_size(s.size)
            .with_pixels_per_point(1.0)
            .with_context_setup(move |ctx| setup(ctx, theme))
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
        eprintln!("no GPU adapter: screenshot {} skipped", s.name);
        return;
    };
    h.run_steps(6);
    if let Some(label) = s.click {
        h.get_by_label(label).click();
        h.run_steps(8);
    }
    match h.render() {
        Ok(img) => {
            let path = out_dir().join(format!("{}.png", s.name));
            img.save(&path).unwrap();
            eprintln!("wrote {}", path.display());
        }
        Err(e) => eprintln!("render failed, {} skipped: {e}", s.name),
    }
}

#[test]
fn spirit_editor_screens() {
    let big = egui::vec2(1440.0, 900.0);
    for (theme, t) in [(ThemeKind::Wartime, "wartime"), (ThemeKind::Slate, "slate")] {
        for (with_art, suffix) in [(true, ""), (false, "_no_game")] {
            shoot(Shot {
                theme,
                with_art,
                name: &format!("spirit_editor_{t}{suffix}"),
                size: big,
                spirit: "WarEconomy",
                click: None,
            });
        }
        shoot(Shot {
            theme,
            with_art: true,
            name: &format!("spirit_picker_{t}"),
            size: big,
            spirit: "WarEconomy",
            click: Some("Change icon"),
        });
    }
    // A scene tab squeezed between docked panels; a spirit without `for`
    // and with an inverted modifier (consumer goods).
    shoot(Shot {
        theme: ThemeKind::Wartime,
        with_art: true,
        name: "spirit_editor_wartime_narrow",
        size: egui::vec2(980.0, 680.0),
        spirit: "ArmedNeutrality",
        click: None,
    });
    // Tall: the whole side panel, down to "Used by".
    shoot(Shot {
        theme: ThemeKind::Slate,
        with_art: true,
        name: "spirit_editor_slate_tall",
        size: egui::vec2(1440.0, 1500.0),
        spirit: "WarEconomy",
        click: None,
    });
    shoot(Shot {
        theme: ThemeKind::Wartime,
        with_art: true,
        name: "spirit_editing_name_wartime",
        size: big,
        spirit: "WarEconomy",
        click: Some("War Economy"),
    });
}
