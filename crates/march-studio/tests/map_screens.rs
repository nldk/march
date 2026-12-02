//! Screenshots of the Map tab with a selected state and its Inspector card
//! (and a country), in both themes, for a person to look at.
//!
//! `cargo test -p march-studio --test map_screens -- --ignored` writes PNGs
//! to `target/studio-screens/map-tab/`. Needs a GPU adapter and the
//! installed game.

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
    let dir = target.join("studio-screens/map-tab");
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

const SRC: &str = r#"event FlandersUnrest for BEL {
    title = "Unrest in Flanders"
    desc = "The ports of Antwerp are idle."

    option "Invest in the ports" {
        State(6).civilianFactories += 1
    }
    option "Wait" {
        BEL.stability += 2%
    }
}

focusTree Belgium for BEL {
    focus Ports {
        name = "Expand the ports"
        time = 70 days
        reward { Flanders.infrastructure += 1 }
    }
}
"#;

fn project(dir: &Path) -> PathBuf {
    let root = dir.join("belgium");
    std::fs::create_dir_all(root.join("src")).unwrap();
    std::fs::write(
        root.join("mod.toml"),
        "[mod]\nname = \"Belgium Rework\"\nid = \"belgium_rework\"\nversion = \"0.1.0\"\ngame = \"hoi4\"\ngame_version = \"1.20.*\"\n",
    )
    .unwrap();
    std::fs::write(root.join("src/main.march"), SRC).unwrap();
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
fn map_tab_screenshots() {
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
        // The map (background thread) and the live check.
        step_until(&mut h, 120, |s| {
            let p = s.project().unwrap();
            p.map_panel().map().is_some()
                && p.ws
                    .latest_check()
                    .is_some_and(|c| c.output.is_some() && p.ws.check_is_current())
        });
        h.state_mut().queue(Action::ShowOnMap(Selection::State(6)));
        h.run_steps(10);
        shot(&mut h, &format!("map-state-{t}"));
        h.state_mut()
            .queue(Action::ShowOnMap(Selection::Country("BEL".into())));
        h.run_steps(10);
        shot(&mut h, &format!("map-country-{t}"));
        let province = {
            let map = h
                .state()
                .project()
                .unwrap()
                .map_panel()
                .map()
                .unwrap()
                .clone();
            map.state(6).unwrap().provinces[0]
        };
        h.state_mut()
            .queue(Action::ShowOnMap(Selection::Province(province)));
        h.run_steps(10);
        shot(&mut h, &format!("map-province-{t}"));
    }
}

/// Studio part 4, track E: the Map tab's Army mode — Belgium's divisions
/// as counters, one selected with its divisions in the side card.
const ARMY: &str = r#"setup BEL {
    army {
        template Infanterie {
            regiments = [[infantry, infantry, infantry], [infantry, infantry, infantry], [artillery_brigade]]
            support = [engineer, recon]
        }
        division "1e Infanterie" { template = Infanterie; at = Province(6446) }
        division "2e Infanterie" { template = Infanterie; at = Province(6446) }
        division "3e Infanterie" { template = Infanterie; at = Province(516) }
        division { template = Infanterie; at = Province(3516) }
    }
}
"#;

#[test]
#[ignore = "writes screenshots; needs a GPU adapter and the installed game"]
fn map_army_screenshots() {
    for theme in [ThemeChoice::Wartime, ThemeChoice::Slate] {
        let t = theme.label().to_lowercase();
        let tmp = tempfile::tempdir().unwrap();
        let root = project(tmp.path());
        std::fs::write(root.join("src/setup.march"), ARMY).unwrap();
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
            panel.set_edit(march_studio::panels::map::MapEdit::Army);
            panel.army().overlay.set_selected(Some(6446));
        }
        shot(&mut h, &format!("map-army-{t}"));
    }
}

/// Studio part 4, tracks D + E: Belgium's starting position in the real
/// Studio with the installed game, Army tab: the game's own army read by
/// the pack's start reader (no `setup BEL` in the project yet), then after
/// "Edit the army".
#[test]
#[ignore = "writes screenshots; needs a GPU adapter and the installed game"]
fn setup_army_tab_screenshots() {
    use egui_kittest::kittest::Queryable;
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
            p.ws.latest_check()
                .is_some_and(|c| c.output.is_some() && p.ws.check_is_current())
        });
        h.state_mut().queue(Action::EditSetup("BEL".into()));
        h.run_steps(10);
        h.get_all_by_label("Army")
            .min_by(|a, b| a.rect().top().total_cmp(&b.rect().top()))
            .expect("the Army tab")
            .click();
        h.run_steps(10);
        shot(&mut h, &format!("setup-army-game-{t}"));
        let edit = h.query_by_label_contains("Edit the army");
        assert!(
            edit.is_some(),
            "the game's army, read-only, with Edit the army"
        );
        edit.unwrap().click();
        h.run_steps(10);
        let checked = |s: &Studio| {
            let p = s.project().unwrap();
            p.ws.latest_check()
                .is_some_and(|c| c.output.is_some() && p.ws.check_is_current())
        };
        step_until(&mut h, 120, checked);
        shot(&mut h, &format!("setup-army-owned-{t}"));
        let p = h.state().project().unwrap();
        let text: String = p.ws.documents().map(|d| d.text.clone()).collect();
        assert!(text.contains("army {"), "the army was written");
        // The all-DLC army needs DLC the project doesn't require: one
        // notice, then "Also keep an army for players without them".
        assert!(
            h.query_by_label_contains("This army uses units from")
                .is_some()
        );
        h.get_by_label_contains("Also keep an army for players without them")
            .click();
        h.run_steps(10);
        step_until(&mut h, 120, checked);
        shot(&mut h, &format!("setup-army-kept-{t}"));
        let errors: Vec<String> = h
            .state()
            .project()
            .unwrap()
            .ws
            .latest_check()
            .unwrap()
            .diagnostics
            .iter()
            .filter(|(_, d)| d.severity == march_diagnostics::Severity::Error)
            .map(|(_, d)| format!("{} {}", d.code, d.message))
            .collect();
        assert_eq!(errors, Vec::<String>::new());
    }
}
