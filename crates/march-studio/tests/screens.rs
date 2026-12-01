//! Screenshots of the shell in both themes, for review (not a pixel test):
//! `cargo test -p march-studio --test screens -- --ignored` writes PNGs to
//! `target/studio-screens/`. Needs a GPU adapter (wgpu).

use egui_kittest::Harness;
use march_edit::DeclPath;
use march_studio::Studio;
use march_studio::actions::Action;
use march_studio::jobs::{JobKind, Toolchain, driver_compiler};
use march_studio::layout::{SceneKind, SceneTab, Tab};
use march_studio::settings::{RecentProjects, Settings, ThemeChoice};
use march_studio::testing::{project, toolchain};
use march_studio_ui::Selection;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const MAIN: &str = r#"// Belgium's path between the great powers.
focusTree Belgium for BEL {
    focus Industry {
        name = "Industrial Effort"
        icon = goal_generic_production
        time = 70 days
        reward { politicalPower += 100 }
    }

    focus Neutrality requires (Industry) excludes (Alliance) {
        name = "Armed Neutrality"
        reward { warSupport += 5% }
    }

    focus Alliance requires (Industry) excludes (Neutrality) {
        name = "Seek Allies"
        available (!atWar)
        reward { stability += 5% }
    }
}
"#;

const EVENTS: &str = r#"event CrisisInBrussels for Country BEL {
    title = "Crisis in Brussels"
    desc = "The cabinet cannot agree on the budget."
    picture = news_event_generic_factory

    option "Call new elections" {
        politicalPower -= 25
        stability += 5%
    }
}

event PeacefulDay for Country BEL {
    title = "A Peaceful Day"
    desc = "Nothing is happening in Brussels."

    option "Good" { politicalPower += 50 }
}
"#;

const MOD_TOML: &str = "[mod]\nname = \"Belgium Rework\"\nid = \"belgium_rework\"\nversion = \"0.1.0\"\ngame = \"hoi4\"\ngame_version = \"1.20.*\"\n\n[variants.kaiserreich]\nwith = []\n";

const HELPERS: &str = r#"effect boostIndustry(amount: Int) {
    capital.civilianFactories += amount
}
"#;

fn out_dir() -> PathBuf {
    let target = std::env::var_os("CARGO_TARGET_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target"));
    let dir = target.join("studio-screens");
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn png(rgb: [u8; 3]) -> Vec<u8> {
    let img = image::RgbaImage::from_fn(64, 64, |x, y| {
        let edge = x < 4 || y < 4 || x > 59 || y > 59;
        let k = if edge {
            0.6
        } else {
            1.0 - (x + y) as f32 / 300.0
        };
        image::Rgba([
            (rgb[0] as f32 * k) as u8,
            (rgb[1] as f32 * k) as u8,
            (rgb[2] as f32 * k) as u8,
            255,
        ])
    });
    let mut bytes = Vec::new();
    img.write_to(
        &mut std::io::Cursor::new(&mut bytes),
        image::ImageFormat::Png,
    )
    .unwrap();
    bytes
}

fn save(h: &mut Harness<'_, Studio>, name: &str) {
    h.run_steps(8);
    let img = h.render().expect("render (needs a GPU adapter)");
    // egui_kittest puts an 8 px margin around the UI that eframe does not.
    let img = image::imageops::crop_imm(&img, 8, 8, img.width() - 16, img.height() - 16).to_image();
    let path = out_dir().join(format!("{name}.png"));
    img.save(&path).unwrap();
    eprintln!("wrote {}", path.display());
}

fn harness(studio: Studio) -> Harness<'static, Studio> {
    Harness::builder()
        .with_size([1440.0, 900.0])
        .with_accessibility_check(false)
        .wgpu()
        .build_ui_state(|ui, s: &mut Studio| s.ui(ui), studio)
}

fn settings(theme: ThemeChoice) -> Settings {
    Settings {
        theme,
        ..Settings::default()
    }
}

#[test]
#[ignore = "writes screenshots; needs a GPU adapter"]
fn screenshots() {
    for theme in [ThemeChoice::Wartime, ThemeChoice::Slate] {
        let t = theme.label().to_lowercase();

        // Welcome with recent projects.
        let mut recent = RecentProjects::default();
        let now = march_studio::settings::now_secs();
        let a = project(&[("src/main.march", "")]);
        let b = project(&[("src/main.march", "")]);
        recent.touch(
            Path::new("/home/me/mods/old_project"),
            "Old Project",
            now - 40 * 86400,
        );
        recent.touch(b.path(), "Kaiserreich Addon", now - 3 * 86400);
        recent.touch(a.path(), "Belgium Rework", now - 1800);
        let mut h = harness(Studio::new(settings(theme), recent, toolchain().0));
        save(&mut h, &format!("welcome-{t}"));

        // Main layout with a demo project for the real game pack, checked
        // and built by the real compiler (no game install needed).
        let p = project(&[
            ("mod.toml", MOD_TOML),
            ("src/main.march", MAIN),
            ("src/events.march", EVENTS),
            ("src/helpers.march", HELPERS),
        ]);
        for (name, rgb) in [
            ("icons/industry.png", [0xb0, 0x8d, 0x3c]),
            ("icons/army/tank.png", [0x6b, 0x7a, 0x4a]),
            ("icons/neutrality.png", [0x4a, 0x6a, 0x8a]),
            ("flags/BEL.png", [0xc8, 0x30, 0x30]),
        ] {
            let path = p.path().join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, png(rgb)).unwrap();
        }
        let real = Toolchain {
            packs: march_studio::packs::registrations(),
            compiler: driver_compiler,
            launcher: toolchain().1,
        };
        let mut s = Studio::new(settings(theme), RecentProjects::default(), real);
        s.open_project(p.path()).unwrap();
        let mut h = harness(s);
        h.run_steps(4);
        {
            let proj = h.state_mut().project_mut().unwrap();
            let event = DeclPath {
                file: "src/events.march".into(),
                segments: vec![("event".into(), "CrisisInBrussels".into())],
            };
            proj.selection = Selection::Decl(event.clone());
            proj.ws
                .apply(march_edit::EditOp::ReplaceText {
                    file: "src/events.march".into(),
                    start: 0,
                    end: 0,
                    text: "// unsaved edit\n".into(),
                })
                .unwrap();
        }
        // A build for the Console (the fake compiler reports nothing).
        h.state_mut().project_mut().unwrap().ws.save_all().unwrap();
        run_job(&mut h, JobKind::Build);
        {
            let proj = h.state_mut().project_mut().unwrap();
            proj.ws
                .apply(march_edit::EditOp::ReplaceText {
                    file: "src/events.march".into(),
                    start: 0,
                    end: 0,
                    text: "// unsaved edit\n".into(),
                })
                .unwrap();
        }
        save(&mut h, &format!("main-{t}"));

        // An editor tab: the event (stand-in view until track 6) and code.
        open(
            &mut h,
            Tab::Scene(SceneTab::code(Path::new("src/main.march"))),
        );
        save(&mut h, &format!("code-{t}"));
        let event = DeclPath {
            file: "src/events.march".into(),
            segments: vec![("event".into(), "CrisisInBrussels".into())],
        };
        open(
            &mut h,
            Tab::Scene(SceneTab::decl_view(SceneKind::Event, &event)),
        );
        save(&mut h, &format!("event-tab-{t}"));
        let tree = DeclPath {
            file: "src/main.march".into(),
            segments: vec![("focusTree".into(), "Belgium".into())],
        };
        open(
            &mut h,
            Tab::Scene(SceneTab::decl_view(SceneKind::FocusTree, &tree)),
        );
        save(&mut h, &format!("focus-tab-{t}"));
        h.state_mut().queue(Action::ShowSettings);
        save(&mut h, &format!("settings-{t}"));
    }
}

fn open(h: &mut Harness<'_, Studio>, tab: Tab) {
    let proj = h.state_mut().project_mut().unwrap();
    march_studio::layout::open_tab(proj_dock(proj), tab);
}

fn proj_dock(p: &mut march_studio::app::ProjectState) -> &mut egui_dock::DockState<Tab> {
    p.dock_mut()
}

fn run_job(h: &mut Harness<'_, Studio>, kind: JobKind) {
    h.state_mut().queue(Action::Run(kind));
    h.step();
    let start = Instant::now();
    while h.state().project().unwrap().job_running() {
        assert!(start.elapsed() < Duration::from_secs(20));
        std::thread::sleep(Duration::from_millis(20));
        h.step();
    }
    h.run_steps(2);
}
