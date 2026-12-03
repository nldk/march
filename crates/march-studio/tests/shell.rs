//! The Studio driven headless with egui_kittest: opening projects (also
//! broken ones and without a game install), the welcome screen, shortcuts,
//! ▶ Play through the UI, layout persistence.

use egui::{Key, Modifiers};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use march_edit::EditOp;
use march_studio::jobs::DiagSource;
use march_studio::layout::{LAYOUT_FILE, STATE_DIR};
use march_studio::settings::{RecentProjects, Settings};
use march_studio::testing::{project, toolchain};
use march_studio::{Screen, Studio};
use march_studio_ui::Selection;
use std::path::Path;
use std::time::{Duration, Instant};

fn studio(settings: Settings, recent: RecentProjects) -> Studio {
    Studio::new(settings, recent, toolchain().0)
}

fn harness(studio: Studio) -> Harness<'static, Studio> {
    // egui_dock 0.22's splitters have no accessible name; everything of
    // the Studio's own is labelled (the welcome test keeps the check on).
    let check = studio.screen() == Screen::Welcome;
    Harness::builder()
        .with_size([1280.0, 800.0])
        .with_accessibility_check(check)
        .build_ui_state(|ui, s: &mut Studio| s.ui(ui), studio)
}

/// Steps until `done` holds (jobs run on a thread), at most 10 s.
fn step_until(h: &mut Harness<'_, Studio>, done: impl Fn(&Studio) -> bool) {
    let start = Instant::now();
    while !done(h.state()) {
        assert!(start.elapsed() < Duration::from_secs(10), "timed out");
        std::thread::sleep(Duration::from_millis(20));
        h.step();
    }
}

#[test]
fn opens_without_game_install() {
    let p = project(&[(
        "src/main.march",
        "event Hello for Country {\n    title = \"Hi\"\n}\n",
    )]);
    let mut s = studio(Settings::default(), RecentProjects::default());
    s.open_project(p.path()).unwrap();
    let mut h = harness(s);
    h.run_steps(4);
    assert_eq!(h.state().screen(), Screen::Project);
    let console = h.state().project().unwrap().console.text();
    assert!(
        console.contains("No install of the game found"),
        "{console}"
    );
    assert!(console.contains("Settings"), "{console}");
    h.get_by_label_contains("No game install");
    h.get_by_label_contains("Hello");
}

#[test]
fn shell_survives_broken_file() {
    let p = project(&[
        (
            "src/main.march",
            "event Fine for Country {\n}\n\nevent Broken for {{{ ]] \"\n",
        ),
        ("src/other.march", "event Other for Country {\n}\n"),
    ]);
    let mut s = studio(Settings::default(), RecentProjects::default());
    s.open_project(p.path()).unwrap();
    let mut h = harness(s);
    h.run_steps(6);
    // The parser's recovery still lists what it could; other files are fine.
    h.get_by_label_contains("Other");
    h.get_by_label_contains("Fine");
    // The live check (on a worker thread) puts the parse error in the Console.
    step_until(&mut h, |s| {
        !s.project()
            .unwrap()
            .console
            .diags(DiagSource::Live)
            .is_empty()
    });
    let live = h
        .state()
        .project()
        .unwrap()
        .console
        .diags(DiagSource::Live)
        .to_vec();
    assert!(
        live.iter()
            .any(|d| d.file.as_deref() == Some(Path::new("src/main.march"))),
        "{live:#?}"
    );
    // Editing the broken declaration is refused with a message, not a panic.
    let broken = h
        .state()
        .project()
        .unwrap()
        .ws
        .decls()
        .into_iter()
        .find(|d| d.name == "Broken");
    if let Some(d) = broken {
        let res = h
            .state_mut()
            .project_mut()
            .unwrap()
            .ws
            .apply(EditOp::RemoveDecl { decl: d.path });
        assert!(d.read_only || res.is_err(), "{res:?}");
    }
    // Opening the broken file's code tab and selecting things keeps working.
    let file = std::path::PathBuf::from("src/main.march");
    h.state_mut().project_mut().unwrap().selection = Selection::File(file);
    h.run_steps(3);
    // Fixing the file on disk reloads it.
    std::fs::write(
        p.path().join("src/main.march"),
        "event Fixed for Country {\n}\n",
    )
    .unwrap();
    std::thread::sleep(Duration::from_millis(1100));
    h.run_steps(4);
    h.get_by_label_contains("Fixed");
}

#[test]
fn welcome_lists_recent_projects() {
    let p = project(&[("src/main.march", "")]);
    let mut recent = RecentProjects::default();
    recent.touch(p.path(), "Widget Mod", 0);
    let mut h = harness(studio(Settings::default(), recent));
    h.run_steps(2);
    assert_eq!(h.state().screen(), Screen::Welcome);
    h.get_by_label("New project");
    h.get_by_label("Open project");
    h.get_by_label("Widget Mod").click();
    h.run_steps(3);
    assert_eq!(h.state().screen(), Screen::Project);
}

#[test]
fn ctrl_s_saves_current_file() {
    let p = project(&[("src/main.march", "event A for Country {\n}\n")]);
    let mut s = studio(Settings::default(), RecentProjects::default());
    s.open_project(p.path()).unwrap();
    let mut h = harness(s);
    h.run_steps(2);
    let file = Path::new("src/main.march");
    {
        let proj = h.state_mut().project_mut().unwrap();
        proj.ws
            .apply(EditOp::ReplaceText {
                file: file.into(),
                start: 0,
                end: 0,
                text: "// edited\n".into(),
            })
            .unwrap();
        proj.selection = Selection::File(file.into());
    }
    assert!(h.state().is_dirty());
    h.key_press_modifiers(Modifiers::COMMAND, Key::S);
    h.run_steps(2);
    assert!(!h.state().is_dirty());
    assert!(
        std::fs::read_to_string(p.path().join(file))
            .unwrap()
            .starts_with("// edited\n")
    );
    // Ctrl+Z undoes in the current file (history survives the save).
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    h.run_steps(2);
    let text = &h.state().project().unwrap().ws.document(file).unwrap().text;
    assert!(!text.starts_with("// edited"), "{text}");
}

#[test]
fn f5_plays_through_the_ui() {
    let p = project(&[("src/main.march", "event A for Country {\n}\n")]);
    let mods = tempfile::tempdir().unwrap();
    let settings = Settings {
        mod_dir: Some(mods.path().to_owned()),
        ..Settings::default()
    };
    let (tc, launcher) = toolchain();
    let mut s = Studio::new(settings, RecentProjects::default(), tc);
    s.open_project(p.path()).unwrap();
    // An unsaved edit: Play saves all first.
    s.project_mut()
        .unwrap()
        .ws
        .apply(EditOp::ReplaceText {
            file: "src/main.march".into(),
            start: 0,
            end: 0,
            text: "// played\n".into(),
        })
        .unwrap();
    let mut h = harness(s);
    h.run_steps(2);
    h.key_press(Key::F5);
    h.step();
    let l = launcher.clone();
    step_until(&mut h, move |_| !l.launched.lock().unwrap().is_empty());
    assert!(!h.state().is_dirty());
    let installed = std::fs::read_to_string(mods.path().join("widgets/out/main.txt")).unwrap();
    assert!(installed.starts_with("// played"), "{installed}");
}

/// A file changed on disk while it has unsaved changes: the dialog asks;
/// "Keep my changes" keeps them and the next save writes them.
#[test]
fn external_change_while_dirty_asks_and_keeps_mine() {
    let p = project(&[("src/main.march", "event A for Country {\n}\n")]);
    let mut s = studio(Settings::default(), RecentProjects::default());
    s.open_project(p.path()).unwrap();
    let mut h = harness(s);
    h.run_steps(2);
    let file = Path::new("src/main.march");
    {
        let proj = h.state_mut().project_mut().unwrap();
        proj.ws
            .apply(EditOp::ReplaceText {
                file: file.into(),
                start: 0,
                end: 0,
                text: "// mine\n".into(),
            })
            .unwrap();
        proj.selection = Selection::File(file.into());
    }
    std::fs::write(p.path().join(file), "// theirs\nevent A for Country {\n}\n").unwrap();
    // Getting the window focus back rescans the files.
    h.event(egui::Event::WindowFocused(true));
    h.run_steps(3);
    h.get_by_label_contains("Changed on disk");
    h.get_by_label("Show diff").click();
    // The dialog widens for the diff; let it settle before clicking.
    h.run_steps(6);
    h.get_by_label_contains("// theirs");
    h.get_by_label("Keep my changes").click();
    h.run_steps(2);
    assert!(h.query_by_label_contains("Changed on disk").is_none());
    assert!(h.state().is_dirty());
    h.key_press_modifiers(Modifiers::COMMAND, Key::S);
    h.run_steps(2);
    let on_disk = std::fs::read_to_string(p.path().join(file)).unwrap();
    assert!(on_disk.starts_with("// mine"), "{on_disk}");
}

/// The toolbar's Reload button reads the project again from disk: changed
/// sources and mod.toml (which the window-focus rescan doesn't cover).
#[test]
fn reload_reads_the_project_again_from_disk() {
    let p = project(&[("src/main.march", "event A for Country {\n}\n")]);
    let mut s = studio(Settings::default(), RecentProjects::default());
    s.open_project(p.path()).unwrap();
    let mut h = harness(s);
    h.run_steps(2);
    std::fs::write(
        p.path().join("src/main.march"),
        "event A for Country {\n}\nevent Reloaded for Country {\n}\n",
    )
    .unwrap();
    let toml = march_studio::testing::MOD_TOML.replace("Widget Mod", "Renamed Mod");
    std::fs::write(p.path().join("mod.toml"), toml).unwrap();

    h.get_by_label("Reload the project from disk (Ctrl+R)")
        .click();
    h.run_steps(3);
    let proj = h.state().project().unwrap();
    assert_eq!(proj.name, "Renamed Mod");
    assert!(
        proj.console.text().contains("Reloaded"),
        "{}",
        proj.console.text()
    );
    h.get_by_label_contains("Reloaded Renamed Mod");
    assert!(!h.state().is_dirty());
}

/// Ctrl+R with unsaved changes asks first; "Don't save" reloads the disk's
/// text, "Cancel" keeps everything.
#[test]
fn reload_with_unsaved_changes_asks_first() {
    let p = project(&[("src/main.march", "event A for Country {\n}\n")]);
    let mut s = studio(Settings::default(), RecentProjects::default());
    s.open_project(p.path()).unwrap();
    let mut h = harness(s);
    h.run_steps(2);
    let file = Path::new("src/main.march");
    let edit = |h: &mut Harness<'_, Studio>| {
        h.state_mut()
            .project_mut()
            .unwrap()
            .ws
            .apply(EditOp::ReplaceText {
                file: file.into(),
                start: 0,
                end: 0,
                text: "// unsaved\n".into(),
            })
            .unwrap();
    };
    edit(&mut h);

    h.key_press_modifiers(Modifiers::COMMAND, Key::R);
    h.run_steps(2);
    h.get_by_label_contains("before reloading");
    h.get_by_label("Cancel").click();
    h.run_steps(2);
    assert!(h.state().is_dirty());

    h.key_press_modifiers(Modifiers::COMMAND, Key::R);
    h.run_steps(2);
    h.get_by_label("Don't save").click();
    h.run_steps(3);
    assert!(!h.state().is_dirty());
    let text = &h.state().project().unwrap().ws.document(file).unwrap().text;
    assert!(!text.contains("// unsaved"), "{text}");
    let on_disk = std::fs::read_to_string(p.path().join(file)).unwrap();
    assert!(!on_disk.contains("// unsaved"), "{on_disk}");
}

#[test]
fn layout_is_saved_with_the_project() {
    let p = project(&[("src/main.march", "event A for Country {\n}\n")]);
    let mut s = studio(Settings::default(), RecentProjects::default());
    s.open_project(p.path()).unwrap();
    let mut h = harness(s);
    h.run_steps(2);
    h.state_mut().close_project();
    assert!(p.path().join(STATE_DIR).join(LAYOUT_FILE).is_file());
    assert_eq!(h.state().screen(), Screen::Welcome);
}

#[test]
fn not_a_project_stays_on_welcome() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = studio(Settings::default(), RecentProjects::default());
    let err = s.open_project(dir.path()).unwrap_err();
    assert!(err.contains("mod.toml"), "{err}");
    assert_eq!(s.screen(), Screen::Welcome);
}

#[test]
fn map_picker_request_opens_and_writes_the_pick() {
    use march_studio_ui::{PickKind, PickRequest, Picked};
    // The fake game has no map: the picker is a list of what the project uses.
    let src = "// home: X\nconst HOME = State(6) // Flanders\n";
    let p = project(&[("src/main.march", src)]);
    let mut s = studio(Settings::default(), RecentProjects::default());
    s.open_project(p.path()).unwrap();
    let mut h = harness(s);
    h.run_steps(3);
    let file = std::path::PathBuf::from("src/main.march");
    let target = file.clone();
    h.state_mut()
        .project_mut()
        .unwrap()
        .picker
        .request(PickRequest {
            kind: PickKind::State,
            current: None,
            constraint: None,
            on_pick: Box::new(move |picked: &Picked| {
                vec![EditOp::ReplaceText {
                    file: target.clone(),
                    start: 9,
                    end: 10,
                    text: picked.to_march(true),
                }]
            }),
        });
    h.run_steps(3);
    assert!(h.state().project().unwrap().map_picker.is_open());
    h.get_by_label_contains("No map for this game");
    h.get_by_role_and_label(egui::accesskit::Role::ListItem, "Flanders")
        .click();
    h.run_steps(2);
    h.get_by_label("Use Flanders").click();
    h.run_steps(2);
    let p = h.state().project().unwrap();
    assert!(!p.map_picker.is_open());
    let text = &p.ws.document(&file).unwrap().text;
    assert!(
        text.starts_with("// home: State(6) // Flanders\n"),
        "{text}"
    );
}
