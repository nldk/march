//! Screenshots of the Map tab's Setup mode (Studio part 4, track F) over
//! the installed game, in both themes, for a person to look at: the owner
//! brush card, the gold dots of changed states, the editable state card,
//! several states edited together.
//!
//! `cargo test -p march-studio --test map_setup_screens -- --ignored`
//! writes PNGs to `target/studio-screens/map-setup/`. Needs a GPU adapter
//! and the installed game.

use egui_kittest::Harness;
use march_studio::Studio;
use march_studio::actions::Action;
use march_studio::jobs::{Toolchain, driver_compiler};
use march_studio::settings::{RecentProjects, Settings, ThemeChoice};
use march_studio::testing::RecordingLauncher;
use march_studio_ui::Selection;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

fn out_dir() -> PathBuf {
    let target = std::env::var_os("CARGO_TARGET_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target"));
    let dir = target.join("studio-screens/map-setup");
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// The Netherlands takes Flanders; Belgium's capital region gets more
/// infrastructure.
const SETUP: &str = r#"// The 1936 map.

setup State(6) { // Flanders
    owner = HOL
    cores += [HOL]
}
"#;

fn project(dir: &Path) -> PathBuf {
    let root = dir.join("lowlands");
    std::fs::create_dir_all(root.join("src")).unwrap();
    std::fs::write(
        root.join("mod.toml"),
        "[mod]\nname = \"Lowlands\"\nid = \"lowlands\"\nversion = \"0.1.0\"\ngame = \"hoi4\"\ngame_version = \"1.20.*\"\n",
    )
    .unwrap();
    std::fs::write(root.join("src/main.march"), "").unwrap();
    std::fs::write(root.join("src/map.march"), SETUP).unwrap();
    root
}

fn harness(studio: Studio) -> Harness<'static, Studio> {
    let rs = egui_kittest::wgpu::create_render_state(
        egui_kittest::wgpu::default_wgpu_setup(),
        egui_wgpu::RendererOptions::PREDICTABLE,
    );
    march_studio_map::init(&rs);
    Harness::builder()
        .with_size([1600.0, 940.0])
        .with_accessibility_check(false)
        .with_step_dt(1.0 / 60.0)
        .renderer(egui_kittest::wgpu::WgpuTestRenderer::from_render_state(rs))
        .build_ui_state(|ui, s: &mut Studio| s.ui(ui), studio)
}

fn step_until(h: &mut Harness<'_, Studio>, secs: u64, done: impl Fn(&Studio) -> bool) {
    let start = Instant::now();
    while !done(h.state()) {
        assert!(start.elapsed() < Duration::from_secs(secs), "timed out");
        std::thread::sleep(Duration::from_millis(20));
        h.step();
    }
}

fn shot(h: &mut Harness<'_, Studio>, name: &str) {
    h.run_steps(40);
    let img = h.render().expect("render (needs a GPU adapter)");
    let img = image::imageops::crop_imm(&img, 8, 8, img.width() - 16, img.height() - 16).to_image();
    let path = out_dir().join(format!("{name}.png"));
    img.save(&path).unwrap();
    eprintln!("wrote {}", path.display());
}

#[test]
#[ignore = "writes screenshots; needs a GPU adapter and the installed game"]
fn map_setup_screenshots() {
    for theme in [ThemeChoice::Wartime, ThemeChoice::Slate] {
        let t = theme.label().to_lowercase();
        let tmp = tempfile::tempdir().unwrap();
        let root = project(tmp.path());
        let settings = Settings {
            theme,
            ..Settings::default()
        };
        let toolchain = Toolchain {
            packs: march_studio::packs::registrations(),
            compiler: driver_compiler,
            launcher: Arc::new(RecordingLauncher::default()),
        };
        let mut s = Studio::new(settings, RecentProjects::default(), toolchain);
        s.open_project(&root).unwrap();
        let mut h = harness(s);
        h.run_steps(4);
        step_until(&mut h, 120, |s| {
            let p = s.project().unwrap();
            p.map_panel().map().is_some()
                && p.ws
                    .latest_check()
                    .is_some_and(|c| c.output.is_some() && p.ws.check_is_current())
        });
        h.state_mut()
            .queue(Action::ShowOnMap(Selection::Country("BEL".into())));
        h.run_steps(10);
        {
            let panel = h.state_mut().project_mut().unwrap().map_panel_mut();
            panel.set_setup_mode(true);
            panel.setup_mut().brush = Some("HOL".into());
        }
        h.state_mut().project_mut().unwrap().selection = Selection::State(6);
        h.run_steps(10);
        shot(&mut h, &format!("setup-brush-{t}"));

        // Several states: Belgium's, edited together.
        let states = {
            let p = h.state().project().unwrap();
            let map = p.map_panel().map().unwrap().clone();
            let mut v = map.country_states("BEL");
            v.sort_unstable();
            v
        };
        h.state_mut()
            .project_mut()
            .unwrap()
            .map_panel_mut()
            .setup_mut()
            .brush = None;
        h.state_mut().project_mut().unwrap().selection = Selection::States(states);
        h.run_steps(10);
        shot(&mut h, &format!("setup-several-{t}"));
    }
}
