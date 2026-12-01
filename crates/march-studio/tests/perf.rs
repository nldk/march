//! Frame times of the whole Studio on the showcase mod (examples without a
//! game install): panning the focus tree, typing in the Inspector and in a
//! code tab. CPU time of `Studio::ui` plus tessellation per frame, as
//! eframe does it (the GPU part is not measured).
//!
//! `cargo test --release -p march-studio --test perf -- --ignored --nocapture`

use egui::{Event, Modifiers, PointerButton, Pos2, RawInput, Rect, pos2, vec2};
use march_edit::DeclPath;
use march_studio::Studio;
use march_studio::actions::Action;
use march_studio::jobs::{Toolchain, driver_compiler};
use march_studio::layout::{SceneTab, Tab};
use march_studio::settings::{RecentProjects, Settings};
use march_studio::testing::RecordingLauncher;
use march_studio_ui::Selection;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

const SIZE: [f32; 2] = [1600.0, 1000.0];

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let name = entry.file_name();
        if name == "target" || name == ".march-studio" {
            continue;
        }
        let path = entry.path();
        if path.is_dir() {
            copy_dir(&path, &to.join(&name));
        } else {
            std::fs::copy(&path, to.join(&name)).unwrap();
        }
    }
}

struct Driver {
    ctx: egui::Context,
    studio: Studio,
    time: f64,
}

impl Driver {
    /// One frame with `events`; returns its CPU time.
    fn frame(&mut self, events: Vec<Event>) -> Duration {
        self.time += 1.0 / 60.0;
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, SIZE.into())),
            time: Some(self.time),
            events,
            ..Default::default()
        };
        let start = Instant::now();
        let studio = &mut self.studio;
        let mut out = self.ctx.run_ui(input, |ui| studio.ui(ui));
        let _prims = self
            .ctx
            .tessellate(std::mem::take(&mut out.shapes), out.pixels_per_point);
        let took = start.elapsed();
        out.textures_delta.clear();
        took
    }

    fn idle(&mut self, n: usize) {
        for _ in 0..n {
            self.frame(Vec::new());
        }
    }

    fn until(&mut self, secs: u64, done: impl Fn(&Studio) -> bool) {
        let start = Instant::now();
        while !done(&self.studio) {
            assert!(start.elapsed() < Duration::from_secs(secs), "timed out");
            std::thread::sleep(Duration::from_millis(10));
            self.frame(Vec::new());
        }
    }
}

fn report(what: &str, mut times: Vec<Duration>) -> Duration {
    times.sort();
    let ms = |d: Duration| d.as_secs_f64() * 1000.0;
    let p = |q: f64| times[((times.len() - 1) as f64 * q) as usize];
    eprintln!(
        "{what:<34} frames {:>4}  p50 {:>6.2} ms  p95 {:>6.2} ms  max {:>6.2} ms",
        times.len(),
        ms(p(0.5)),
        ms(p(0.95)),
        ms(*times.last().unwrap())
    );
    p(0.95)
}

#[test]
#[ignore = "timing; run in release"]
fn frame_times() {
    let tmp = tempfile::tempdir().unwrap();
    let pack = (march_studio::packs::registrations()[0].load)().unwrap();
    let showcase = pack.detect_install().is_some();
    let (root, tree, tree_file, focus) = if showcase {
        let root = tmp.path().join("showcase");
        copy_dir(&repo().join("showcase"), &root);
        let file = "src/tree/belgium.march";
        (root, "BelgiumRework", file, "AlbertCanal")
    } else {
        let root = tmp.path().join("examples");
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::write(
            root.join("mod.toml"),
            "[mod]\nname = \"E\"\nid = \"e\"\nversion = \"1.0.0\"\ngame = \"hoi4\"\ngame_version = \"1.20.*\"\n",
        )
        .unwrap();
        std::fs::copy(
            repo().join("examples/valid/focus_tree_basic.march"),
            root.join("src/tree.march"),
        )
        .unwrap();
        (root, "Belgium", "src/tree.march", "Industry")
    };
    eprintln!(
        "project: {}",
        if showcase {
            "showcase"
        } else {
            "examples (no game install)"
        }
    );
    let toolchain = Toolchain {
        packs: march_studio::packs::registrations(),
        compiler: driver_compiler,
        launcher: Arc::new(RecordingLauncher::default()),
    };
    let mut studio = Studio::new(Settings::default(), RecentProjects::default(), toolchain);
    studio.open_project(&root).unwrap();
    let mut d = Driver {
        ctx: egui::Context::default(),
        studio,
        time: 0.0,
    };
    d.idle(3);
    d.until(120, |s| s.project().unwrap().ws.latest_check().is_some());

    let tree = DeclPath {
        file: tree_file.into(),
        segments: vec![("focusTree".into(), tree.into())],
    };
    let mut focus_path = tree.clone();
    focus_path.segments.push(("focus".into(), focus.into()));
    d.studio.queue(Action::OpenDecl(tree.clone()));
    d.idle(2);
    d.until(60, |s| {
        s.project()
            .unwrap()
            .views()
            .tree_view(&tree)
            .is_some_and(|v| v.model().is_some())
    });
    d.studio
        .queue(Action::Select(Selection::Decl(focus_path.clone())));
    d.idle(30);
    let idle: Vec<Duration> = (0..120).map(|_| d.frame(Vec::new())).collect();
    let p_idle = report("idle (tree + focus Inspector)", idle);

    // Pan the canvas: middle-button drag back and forth.
    let view = d
        .studio
        .project()
        .unwrap()
        .views()
        .tree_view(&tree)
        .unwrap()
        .canvas()
        .view;
    let c = view.center();
    let mut pan = Vec::new();
    pan.push(d.frame(vec![Event::PointerMoved(c)]));
    pan.push(d.frame(vec![Event::PointerButton {
        pos: c,
        button: PointerButton::Middle,
        pressed: true,
        modifiers: Modifiers::NONE,
    }]));
    for k in 0..240 {
        let t = k as f32 / 240.0 * std::f32::consts::TAU * 2.0;
        let p = c + vec2(t.sin() * 300.0, (t * 0.5).cos() * 150.0);
        pan.push(d.frame(vec![Event::PointerMoved(p)]));
    }
    pan.push(d.frame(vec![Event::PointerButton {
        pos: c,
        button: PointerButton::Middle,
        pressed: false,
        modifiers: Modifiers::NONE,
    }]));
    // Zoom in and out at the cursor.
    for k in 0..120 {
        let dy = if k < 60 { 40.0 } else { -40.0 };
        pan.push(d.frame(vec![Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: vec2(0.0, dy),
            phase: egui::TouchPhase::Move,
            modifiers: Modifiers::NONE,
            source: egui::MouseWheelSource::Unknown,
        }]));
    }
    let p_pan = report("pan + zoom the focus tree", pan);

    // Typing in the Inspector's name field.
    let field = egui::Id::unique(("field", &focus_path, &"name".to_owned()));
    d.ctx.memory_mut(|m| m.request_focus(field));
    d.idle(2);
    let mut typing = Vec::new();
    for ch in "A longer focus name typed key by key".chars() {
        typing.push(d.frame(vec![Event::Text(ch.to_string())]));
        typing.push(d.frame(Vec::new()));
    }
    let p_insp = report("typing in the Inspector", typing);
    d.ctx.memory_mut(|m| m.surrender_focus(field));
    d.idle(3);

    // Typing in a code tab: every key is an edit (re-parse, live check).
    let proj = d.studio.project_mut().unwrap();
    march_studio::layout::open_tab(
        proj.dock_mut(),
        Tab::Scene(SceneTab::code(Path::new(tree_file))),
    );
    d.idle(5);
    let code = egui::Id::unique(("code-tab", Path::new(tree_file)));
    d.ctx.memory_mut(|m| m.request_focus(code));
    d.idle(2);
    let mut typing = Vec::new();
    for ch in "// a comment typed key by key in the code tab".chars() {
        typing.push(d.frame(vec![Event::Text(ch.to_string())]));
        typing.push(d.frame(Vec::new()));
    }
    let p_code = report("typing in a code tab", typing);
    d.ctx.memory_mut(|m| m.surrender_focus(code));

    // The event editor next to the Inspector (both show the event).
    let p_event = if showcase {
        let event = DeclPath {
            file: "src/events/politics.march".into(),
            segments: vec![("event".into(), "LanguageQuestion".into())],
        };
        d.studio.queue(Action::OpenDecl(event));
        d.idle(30);
        let frames: Vec<Duration> = (0..120).map(|_| d.frame(Vec::new())).collect();
        report("idle (event editor + Inspector)", frames)
    } else {
        Duration::ZERO
    };
    let _ = pos2(0.0, 0.0);
    eprintln!("dirty after typing: {}", d.studio.is_dirty());
    for (what, p) in [
        ("idle", p_idle),
        ("pan", p_pan),
        ("inspector typing", p_insp),
        ("code typing", p_code),
        ("event editor", p_event),
    ] {
        assert!(
            p < Duration::from_millis(16),
            "{what}: p95 {p:?} over a 60 fps frame"
        );
    }
}
