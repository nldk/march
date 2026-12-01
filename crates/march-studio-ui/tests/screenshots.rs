//! Renders the widget gallery in both themes.
//!
//! - `widgets_render_in_both_themes` runs headless (no GPU) in every
//!   `cargo test`.
//! - `gallery_screenshots` needs a GPU (wgpu); run it with
//!   `cargo test -p march-studio-ui --test screenshots -- --ignored` and look
//!   at `target/studio-screens/gallery-{wartime,slate}.png`.

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use march_studio_ui::gallery::{GalleryState, show};
use march_studio_ui::{Theme, ThemeKind, install_fonts};
use std::path::PathBuf;

const SIZE: [f32; 2] = [1440.0, 940.0];

/// The game folder for real sprites: `MARCH_GAME_DIR`, else the usual Steam
/// location on Linux and macOS (Windows: set the variable).
fn default_game_dir() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("MARCH_GAME_DIR") {
        return Some(PathBuf::from(dir));
    }
    let home = PathBuf::from(std::env::var_os("HOME")?);
    [
        ".local/share/Steam/steamapps/common/Hearts of Iron IV",
        "Library/Application Support/Steam/steamapps/common/Hearts of Iron IV",
    ]
    .iter()
    .map(|c| home.join(c))
    .find(|p| p.is_dir())
}

fn screens_dir() -> PathBuf {
    let target = std::env::var_os("CARGO_TARGET_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target"));
    target.join("studio-screens")
}

#[test]
fn widgets_render_in_both_themes() {
    for kind in ThemeKind::ALL {
        let mut harness = Harness::builder()
            .with_size(SIZE)
            .with_context_setup(install_fonts)
            .build_ui_state(show, GalleryState::new(kind, None));
        harness.run_steps(4);
        assert_eq!(Theme::current(&harness.ctx).kind, kind);
        // Live switch.
        let other = if kind == ThemeKind::Wartime {
            ThemeKind::Slate
        } else {
            ThemeKind::Wartime
        };
        harness.state_mut().theme = other;
        harness.run_steps(2);
        assert_eq!(Theme::current(&harness.ctx).kind, other);
        assert_eq!(
            harness.ctx.global_style().visuals.panel_fill,
            Theme::get(other).palette.bg_panel
        );
    }
}

#[test]
fn dropdown_search_and_enter_picks_an_item() {
    let mut harness = Harness::builder()
        .with_size(SIZE)
        .with_context_setup(install_fonts)
        .build_ui_state(show, GalleryState::new(ThemeKind::Wartime, None));
    harness.run_steps(2);
    harness.get_by_label("Production").click();
    harness.run_steps(3);
    harness.event(egui::Event::Text("navy".into()));
    harness.run_steps(2);
    harness.key_press(egui::Key::Enter);
    harness.run_steps(3);
    let state = harness.state();
    let picked = state.icon.expect("an icon is selected");
    assert!(state.icon_items[picked].label.starts_with("Navy"));
    // Toggle switches and list rows are reachable by label too.
    harness.get_by_label("Belgium").click();
    harness.run_steps(2);
    assert_eq!(harness.state().selected_row, 1);
}

#[test]
#[ignore = "needs a GPU; writes target/studio-screens/*.png"]
fn gallery_screenshots() {
    let dir = screens_dir();
    std::fs::create_dir_all(&dir).unwrap();
    for (kind, ppp) in ThemeKind::ALL
        .into_iter()
        .flat_map(|k| [(k, 1.0f32), (k, 2.0f32)])
    {
        let mut harness = Harness::builder()
            .with_size(SIZE)
            .with_pixels_per_point(ppp)
            // 12 steps ≈ 0.4 s: animations settle, the sample toasts are fully faded in.
            .with_step_dt(1.0 / 30.0)
            .with_context_setup(install_fonts)
            .wgpu()
            .build_ui_state(show, GalleryState::new(kind, default_game_dir()));
        harness.run_steps(12);
        let image = harness.render().expect("render");
        let suffix = if ppp > 1.0 { "@2x" } else { "" };
        let path = dir.join(format!(
            "gallery-{}{suffix}.png",
            kind.name().to_lowercase()
        ));
        image.save(&path).unwrap();
        eprintln!("wrote {}", path.display());
        if ppp > 1.0 {
            continue;
        }
        // The dropdown open, with a search typed in.
        harness.get_by_label("Production").click();
        harness.run_steps(3);
        harness.event(egui::Event::Text("o".into()));
        harness.run_steps(6);
        let path = dir.join(format!(
            "gallery-{}-dropdown.png",
            kind.name().to_lowercase()
        ));
        harness.render().expect("render").save(&path).unwrap();
        eprintln!("wrote {}", path.display());
    }
}
