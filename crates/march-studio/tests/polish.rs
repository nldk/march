//! The polish review: every panel, editor and dialog of the Studio in both
//! themes, for a person to look at (not a pixel test).
//!
//! `cargo test -p march-studio --test polish -- --ignored` writes PNGs to
//! `target/studio-screens/polish/`. Needs a GPU adapter (wgpu). Uses the
//! real HOI4 pack and compiler on a project of example files; with a game
//! install the real icons and pictures show.

use egui::{Event, Key};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use march_edit::{DeclPath, EditOp};
use march_studio::Studio;
use march_studio::actions::Action;
use march_studio::jobs::{Toolchain, driver_compiler};
use march_studio::layout::{SceneTab, Tab};
use march_studio::settings::{RecentProjects, Settings, ThemeChoice};
use march_studio::testing::RecordingLauncher;
use march_studio_ui::Selection;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn out_dir() -> PathBuf {
    let target = std::env::var_os("CARGO_TARGET_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| repo().join("target"));
    let dir = target.join("studio-screens/polish");
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn toolchain() -> Toolchain {
    Toolchain {
        packs: march_studio::packs::registrations(),
        compiler: driver_compiler,
        launcher: Arc::new(RecordingLauncher::default()),
    }
}

/// Example files as one project.
fn demo_project(dir: &Path) -> PathBuf {
    let root = dir.join("belgium");
    std::fs::create_dir_all(root.join("src")).unwrap();
    std::fs::write(
        root.join("mod.toml"),
        "[mod]\nname = \"Belgium Rework\"\nid = \"belgium_rework\"\nversion = \"0.1.0\"\ngame = \"hoi4\"\ngame_version = \"1.20.*\"\n\n[variants.kaiserreich]\nwith = []\n",
    )
    .unwrap();
    for (from, to) in [
        ("focus_tree_basic.march", "tree.march"),
        ("event_conditions.march", "events.march"),
        ("spirit_basic.march", "spirits.march"),
        ("decisions_basic.march", "decisions.march"),
        ("character_basic.march", "characters.march"),
        ("functions.march", "helpers.march"),
    ] {
        std::fs::copy(
            repo().join("examples/valid").join(from),
            root.join("src").join(to),
        )
        .unwrap();
    }
    root
}

fn harness(studio: Studio) -> Harness<'static, Studio> {
    Harness::builder()
        .with_size([1440.0, 900.0])
        .with_accessibility_check(false)
        .with_step_dt(1.0 / 60.0)
        .wgpu()
        .build_ui_state(|ui, s: &mut Studio| s.ui(ui), studio)
}

fn shot(h: &mut Harness<'_, Studio>, name: &str) {
    h.run_steps(30);
    let img = h.render().expect("render (needs a GPU adapter)");
    // egui_kittest puts an 8 px margin around the UI that eframe does not.
    let img = image::imageops::crop_imm(&img, 8, 8, img.width() - 16, img.height() - 16).to_image();
    let path = out_dir().join(format!("{name}.png"));
    img.save(&path).unwrap();
    eprintln!("wrote {}", path.display());
}

fn step_until(h: &mut Harness<'_, Studio>, secs: u64, done: impl Fn(&Studio) -> bool) {
    let start = Instant::now();
    while !done(h.state()) {
        assert!(start.elapsed() < Duration::from_secs(secs), "timed out");
        std::thread::sleep(Duration::from_millis(20));
        h.step();
    }
}

fn decl(file: &str, segs: &[(&str, &str)]) -> DeclPath {
    DeclPath {
        file: file.into(),
        segments: segs
            .iter()
            .map(|(k, n)| (k.to_string(), n.to_string()))
            .collect(),
    }
}

fn select(h: &mut Harness<'_, Studio>, d: DeclPath) {
    h.state_mut().queue(Action::Select(Selection::Decl(d)));
    h.run_steps(3);
}

/// Waits for the live check of the current text.
fn checked(h: &mut Harness<'_, Studio>) {
    h.run_steps(20);
    step_until(h, 60, |s| {
        let p = s.project().unwrap();
        p.ws.latest_check()
            .is_some_and(|c| p.ws.documents().map(|d| d.version).max() <= Some(c.version))
    });
}

#[test]
#[ignore = "writes screenshots; needs a GPU adapter"]
fn polish_screenshots() {
    let only = std::env::var("THEME").ok();
    for theme in [ThemeChoice::Wartime, ThemeChoice::Slate] {
        let t = theme.label().to_lowercase();
        if only.as_ref().is_some_and(|o| *o != t) {
            continue;
        }
        let settings = Settings {
            theme,
            ..Settings::default()
        };
        let tmp = tempfile::tempdir().unwrap();

        // Welcome with recent projects.
        let mut recent = RecentProjects::default();
        let now = march_studio::settings::now_secs();
        recent.touch(
            Path::new("/home/me/mods/old_project"),
            "Old Project",
            now - 40 * 86400,
        );
        recent.touch(
            Path::new("/home/me/mods/kr_addon"),
            "Kaiserreich Addon",
            now - 3 * 86400,
        );
        recent.touch(&tmp.path().join("belgium"), "Belgium Rework", now - 1800);
        let mut h = harness(Studio::new(settings.clone(), recent, toolchain()));
        shot(&mut h, &format!("01-welcome-{t}"));
        drop(h);

        // Main layout after opening (Start tab, nothing selected).
        let root = demo_project(tmp.path());
        let mut s = Studio::new(settings.clone(), RecentProjects::default(), toolchain());
        s.open_project(&root).unwrap();
        let mut h = harness(s);
        checked(&mut h);
        shot(&mut h, &format!("02-main-{t}"));

        // Focus tree editor with a focus selected (Inspector: focus).
        let tree = decl("src/tree.march", &[("focusTree", "Belgium")]);
        let industry = decl(
            "src/tree.march",
            &[("focusTree", "Belgium"), ("focus", "Industry")],
        );
        h.state_mut().queue(Action::OpenDecl(tree.clone()));
        h.run_steps(4);
        select(&mut h, industry);
        shot(&mut h, &format!("03-focus-tab-{t}"));

        // The "+ add" menu of the reward list.
        h.get_all_by_label("Add effect").next().unwrap().click();
        shot(&mut h, &format!("04-add-menu-{t}"));
        h.key_press(Key::Escape);
        h.run_steps(2);

        // Event editor (Inspector: event).
        let event = decl("src/events.march", &[("event", "CrisisInBrussels")]);
        h.state_mut().queue(Action::OpenDecl(event));
        shot(&mut h, &format!("05-event-tab-{t}"));

        // Spirit editor (Inspector: spirit).
        let spirit = decl("src/spirits.march", &[("spirit", "WarEconomy")]);
        h.state_mut().queue(Action::OpenDecl(spirit));
        shot(&mut h, &format!("05b-spirit-tab-{t}"));

        // Inspector for a spirit, a decision, a character and a role.
        h.state_mut().queue(Action::OpenDecl(tree.clone()));
        h.run_steps(2);
        select(
            &mut h,
            decl("src/spirits.march", &[("spirit", "WarEconomy")]),
        );
        shot(&mut h, &format!("06-inspector-spirit-{t}"));
        select(
            &mut h,
            decl(
                "src/decisions.march",
                &[
                    ("decisionCategory", "BelgianPolitics"),
                    ("decision", "ReformCabinet"),
                ],
            ),
        );
        shot(&mut h, &format!("07-inspector-decision-{t}"));
        select(
            &mut h,
            decl("src/characters.march", &[("character", "LeopoldIII")]),
        );
        shot(&mut h, &format!("08-inspector-character-{t}"));
        select(
            &mut h,
            decl(
                "src/characters.march",
                &[("character", "PaulVanZeeland"), ("advisor", "")],
            ),
        );
        shot(&mut h, &format!("09-inspector-advisor-{t}"));

        // Code tab.
        let proj = h.state_mut().project_mut().unwrap();
        march_studio::layout::open_tab(
            proj.dock_mut(),
            Tab::Scene(SceneTab::code(Path::new("src/tree.march"))),
        );
        shot(&mut h, &format!("10-code-tab-{t}"));

        // Console with errors: a broken edit, checked live.
        h.state_mut()
            .project_mut()
            .unwrap()
            .ws
            .apply(EditOp::ReplaceText {
                file: "src/helpers.march".into(),
                start: 0,
                end: 0,
                text: "effect broken() {\n    stability += 5 days\n}\n\n".into(),
            })
            .unwrap();
        checked(&mut h);
        shot(&mut h, &format!("11-console-errors-{t}"));

        // Conflict: unsaved edit + the file changes on disk.
        let disk = std::fs::read_to_string(root.join("src/helpers.march")).unwrap();
        std::fs::write(
            root.join("src/helpers.march"),
            format!("// edited in another editor\n{disk}"),
        )
        .unwrap();
        h.event(Event::WindowFocused(true));
        shot(&mut h, &format!("12-conflict-{t}"));
        h.get_by_label("Show diff").click();
        shot(&mut h, &format!("13-conflict-diff-{t}"));
        h.get_by_label("Keep my changes").click();
        h.run_steps(2);

        // Closing with unsaved changes.
        h.state_mut().queue(Action::CloseProject);
        shot(&mut h, &format!("14-save-prompt-{t}"));
        h.get_by_label("Cancel").click();
        h.run_steps(2);

        // Settings.
        h.state_mut().queue(Action::ShowSettings);
        shot(&mut h, &format!("15-settings-{t}"));
    }
}
