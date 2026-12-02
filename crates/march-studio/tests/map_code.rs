//! Map actions in the code tab (Studio part 2): gutter icons next to
//! `State(…)`, `Province(…)` and tags, the name on hover, and a picker
//! request on click.
//!
//! - `code_tab_gutter_icon_requests_a_pick` runs headless in every
//!   `cargo test`.
//! - `map_code_screenshots` needs a GPU (wgpu); run it with
//!   `cargo test -p march-studio --test map_code -- --ignored` and look at
//!   `target/studio-screens/map-code/`. With a game install the hover card
//!   shows the game's names.

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use march_edit::EditOp;
use march_studio::Studio;
use march_studio::jobs::{Toolchain, driver_compiler};
use march_studio::layout::{SceneTab, Tab};
use march_studio::settings::{RecentProjects, Settings, ThemeChoice};
use march_studio::testing::RecordingLauncher;
use march_studio_map::picker::PickOutcome;
use march_studio_ui::PickKind;
use march_studio_ui::pick::PickedItem;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

const MAIN: &str = r#"// Floods along the Scheldt: states, provinces and tags in code.

@allow(neverFired)
event Floods for Country BEL {
    title = "Floods along the Scheldt"
    desc = "The river has burst its banks between Antwerp and Ghent."
    picture = report_event_generic_factory

    option "Rebuild the dykes" {
        aiChance = 60
        State(6).militaryFactories += 1 // Flanders
        State(34).militaryFactories += 1
        State(977).fire(AntwerpRebuilds)
        stability -= 1%
    }

    option "Ask the Dutch for help" when (HOL.politicalPower > 50) {
        aiChance = 40
        politicalPower -= 25
    }
}

/// The port rebuilds after the flood.
event AntwerpRebuilds for State State(977) {
    title = "Antwerp Rebuilds"
    desc = "New quays rise along the river."

    option "Expand the docks" {
        dockyards += 1
    }
}
"#;

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn out_dir() -> PathBuf {
    let target = std::env::var_os("CARGO_TARGET_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| repo().join("target"));
    let dir = target.join("studio-screens/map-code");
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

fn project(dir: &Path) -> PathBuf {
    let root = dir.join("floods");
    std::fs::create_dir_all(root.join("src")).unwrap();
    std::fs::write(
        root.join("mod.toml"),
        "[mod]\nname = \"Floods\"\nid = \"floods\"\nversion = \"0.1.0\"\ngame = \"hoi4\"\ngame_version = \"1.20.*\"\n",
    )
    .unwrap();
    std::fs::write(root.join("src/main.march"), MAIN).unwrap();
    std::fs::copy(
        repo().join("examples/valid/focus_tree_basic.march"),
        root.join("src/tree.march"),
    )
    .unwrap();
    root
}

fn studio(theme: ThemeChoice, root: &Path) -> Studio {
    let settings = Settings {
        theme,
        ..Settings::default()
    };
    let mut s = Studio::new(settings, RecentProjects::default(), toolchain());
    s.open_project(root).unwrap();
    march_studio::layout::open_tab(
        s.project_mut().unwrap().dock_mut(),
        Tab::Scene(SceneTab::code(Path::new("src/main.march"))),
    );
    s
}

fn step_until(h: &mut Harness<'_, Studio>, secs: u64, done: impl Fn(&Studio) -> bool) {
    let start = Instant::now();
    while !done(h.state()) {
        assert!(start.elapsed() < Duration::from_secs(secs), "timed out");
        std::thread::sleep(Duration::from_millis(20));
        h.step();
    }
}

/// Waits for the live check of the current text.
fn checked(h: &mut Harness<'_, Studio>) {
    h.run_steps(5);
    step_until(h, 60, |s| {
        let p = s.project().unwrap();
        p.ws.latest_check()
            .is_some_and(|c| p.ws.documents().map(|d| d.version).max() <= Some(c.version))
    });
    h.run_steps(5);
}

#[test]
fn code_tab_gutter_icon_requests_a_pick() {
    let tmp = tempfile::tempdir().unwrap();
    let root = project(tmp.path());
    let mut h = Harness::builder()
        .with_size([1440.0, 900.0])
        .with_accessibility_check(false)
        .build_ui_state(
            |ui, s: &mut Studio| s.ui(ui),
            studio(ThemeChoice::Wartime, &root),
        );
    checked(&mut h);
    // `BEL` (a tag, known from the check), `State(977)` and `HOL` all
    // get an icon; `aiChance` and friends do not.
    for label in [
        "Pick BEL on the map",
        "Pick State 34 on the map",
        "Pick HOL on the map",
        "Pick State 977 on the map",
    ] {
        assert!(
            h.query_all_by_label(label).next().is_some(),
            "{label}: {:?}",
            h.query_all_by_label_contains("on the map")
                .map(|n| format!("{n:?}"))
                .collect::<Vec<_>>()
        );
    }
    h.get_by_label("Pick State 34 on the map").click();
    h.run_steps(1);
    // The shell takes the request in the same frame and opens the picker.
    let p = h.state_mut().project_mut().unwrap();
    assert!(
        p.map_picker.is_open(),
        "the shell opens the picker for the request"
    );
    let picker = p.map_picker.picker_mut().expect("an open picker");
    assert_eq!(picker.kind(), PickKind::State);
    assert_eq!(picker.chosen(), &[PickedItem::State(34)]);
    assert!(picker.toggle(None, PickedItem::State(6)));
    let Some(PickOutcome::Chosen(ops)) = picker.finish() else {
        panic!("Use gives edits");
    };
    let at = MAIN.find("State(34)").unwrap() as u32;
    let [
        EditOp::ReplaceText {
            file,
            start,
            end,
            text,
        },
    ] = ops.as_slice()
    else {
        panic!("one ReplaceText, got {ops:?}");
    };
    assert_eq!(file, &std::path::PathBuf::from("src/main.march"));
    assert_eq!((*start, *end), (at, at + 9), "only the literal is replaced");
    assert!(text.starts_with("State(6)"), "{text}");
}

#[test]
#[ignore = "writes screenshots; needs a GPU adapter"]
fn map_code_screenshots() {
    for theme in [ThemeChoice::Wartime, ThemeChoice::Slate] {
        let t = theme.label().to_lowercase();
        let tmp = tempfile::tempdir().unwrap();
        let root = project(tmp.path());
        let mut h = Harness::builder()
            .with_size([1440.0, 900.0])
            .with_accessibility_check(false)
            .with_step_dt(1.0 / 60.0)
            .wgpu()
            .build_ui_state(|ui, s: &mut Studio| s.ui(ui), studio(theme, &root));
        checked(&mut h);
        let shot = |h: &mut Harness<'_, Studio>, name: &str| {
            h.run_steps(60);
            let img = h.render().expect("render (needs a GPU adapter)");
            let img = image::imageops::crop_imm(&img, 8, 8, img.width() - 16, img.height() - 16)
                .to_image();
            let path = out_dir().join(format!("{name}-{t}.png"));
            img.save(&path).unwrap();
            eprintln!("wrote {}", path.display());
        };
        // Hover on a gutter icon: the literal is marked, the card names it.
        let icon = h.get_by_label("Pick State 6 on the map").rect();
        h.hover_at(icon.center());
        shot(&mut h, "01-gutter-hover");
        // Hover on a literal in the text: `HOL` in the option's condition.
        let row = h.get_by_label("Pick HOL on the map").rect();
        let line = MAIN.lines().find(|l| l.contains("HOL.")).unwrap();
        let col = line.find("HOL").unwrap() as f32 + 1.5;
        let size = march_studio_ui::Theme::current(&h.ctx).metrics.code_size;
        let char_w = h
            .ctx
            .fonts_mut(|f| f.glyph_width(&egui::FontId::monospace(size), 'M'));
        h.hover_at(egui::pos2(row.right() + 8.0 + col * char_w, row.center().y));
        shot(&mut h, "02-literal-hover");
        // The editors' map buttons: the event's "Fires for" target and the
        // focus tree's country chip.
        let decl = |file: &str, kw: &str, name: &str| march_edit::DeclPath {
            file: file.into(),
            segments: vec![(kw.into(), name.into())],
        };
        h.hover_at(egui::pos2(5.0, 890.0));
        h.state_mut()
            .queue(march_studio::actions::Action::OpenDecl(decl(
                "src/main.march",
                "event",
                "Floods",
            )));
        h.run_steps(5);
        let button = h.get_by_label("Pick the target country on the map").rect();
        h.hover_at(button.center());
        shot(&mut h, "03-event-fires-for");
        h.state_mut()
            .queue(march_studio::actions::Action::OpenDecl(decl(
                "src/tree.march",
                "focusTree",
                "Belgium",
            )));
        h.run_steps(5);
        let chip = h.get_by_label_contains("for BEL").rect();
        h.hover_at(chip.center());
        shot(&mut h, "04-focus-country-chip");
    }
}
