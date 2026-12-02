//! End-to-end scenarios: the whole Studio (real HOI4 pack, real compiler)
//! driven headless with egui_kittest on copies of `showcase/` and
//! `examples/valid/`. Each scenario edits through the UI (Inspector, focus
//! canvas, event view), saves with Ctrl+S, builds with the same session
//! code as `march build` and compares the output with a build from before
//! the edit: exactly the expected files change, all others are
//! byte-identical, and the source changes only where the edit was.

use egui::{Event, Key, Modifiers, PointerButton, Pos2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use march_build::build::BuildMode;
use march_build::session::{Options, Session};
use march_build::variant::VariantSpec;
use march_edit::DeclPath;
use march_studio::actions::Action;
use march_studio::app::ProjectState;
use march_studio::jobs::{Toolchain, driver_compiler};
use march_studio::settings::{RecentProjects, Settings};
use march_studio::testing::RecordingLauncher;
use march_studio::{Screen, Studio};
use march_studio_focus::canvas::{UNIT_X, UNIT_Y, cell_rect};
use march_studio_ui::Selection;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Copies a project folder (without `target/`).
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

fn toolchain() -> Toolchain {
    Toolchain {
        packs: march_studio::packs::registrations(),
        compiler: driver_compiler,
        launcher: Arc::new(RecordingLauncher::default()),
    }
}

/// `march build` of the project: every file of the mod folder.
fn build(root: &Path) -> BTreeMap<String, Vec<u8>> {
    let opts = Options {
        project_dir: root.to_owned(),
        variant: VariantSpec::Default,
        debug: false,
        cache_dir: None,
        game_dir: None,
    };
    let session = Session::open(&opts, march_studio::packs::registrations())
        .unwrap_or_else(|e| panic!("open: {e}"));
    let compiler = driver_compiler(&session);
    let report = session
        .build(&*compiler, BuildMode::Write)
        .unwrap_or_else(|e| panic!("build: {e}"));
    let errors: Vec<String> = report
        .diagnostics
        .iter()
        .filter(|d| d.severity == march_diagnostics::Severity::Error)
        .map(|d| format!("{} {}", d.code, d.message))
        .collect();
    assert!(errors.is_empty(), "build errors: {errors:#?}");
    let mut out = BTreeMap::new();
    collect(&report.mod_dir, &report.mod_dir, &mut out);
    out
}

fn collect(base: &Path, dir: &Path, out: &mut BTreeMap<String, Vec<u8>>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            collect(base, &path, out);
        } else {
            let rel = path.strip_prefix(base).unwrap().to_string_lossy();
            out.insert(rel.replace('\\', "/"), std::fs::read(&path).unwrap());
        }
    }
}

fn harness(studio: Studio) -> Harness<'static, Studio> {
    Harness::builder()
        .with_size([1600.0, 1000.0])
        // Frames 1/60 s apart, so two clicks can make a double click.
        .with_step_dt(1.0 / 60.0)
        .with_accessibility_check(false)
        .build_ui_state(|ui, s: &mut Studio| s.ui(ui), studio)
}

/// Steps until `done` holds, at most `secs` seconds.
fn step_until(h: &mut Harness<'_, Studio>, secs: u64, done: impl Fn(&Studio) -> bool) {
    let start = Instant::now();
    while !done(h.state()) {
        assert!(start.elapsed() < Duration::from_secs(secs), "timed out");
        std::thread::sleep(Duration::from_millis(20));
        h.step();
    }
}

fn open(root: &Path) -> Harness<'static, Studio> {
    let mut s = Studio::new(Settings::default(), RecentProjects::default(), toolchain());
    s.open_project(root).unwrap();
    let mut h = harness(s);
    h.run_steps(3);
    assert_eq!(h.state().screen(), Screen::Project);
    // The game map loads in the background and then lists its countries
    // and states in the Hierarchy, moving the rows below: wait for it so
    // clicks land where the last frame put their targets.
    step_until(&mut h, 60, |s| {
        s.project()
            .is_none_or(|p| !p.map_panel().view().is_loading())
    });
    h.run_steps(2);
    h
}

/// A project of example files (no game install needed).
fn examples_project(dir: &Path) -> PathBuf {
    let root = dir.join("examples");
    std::fs::create_dir_all(root.join("src")).unwrap();
    std::fs::write(
        root.join("mod.toml"),
        "[mod]\nname = \"Examples\"\nid = \"examples\"\nversion = \"1.0.0\"\ngame = \"hoi4\"\ngame_version = \"1.20.*\"\n",
    )
    .unwrap();
    for (from, to) in [
        ("focus_tree_basic.march", "tree.march"),
        ("event_conditions.march", "events.march"),
        ("spirit_basic.march", "spirits.march"),
        ("decisions_basic.march", "decisions.march"),
    ] {
        std::fs::copy(
            repo().join("examples/valid").join(from),
            root.join("src").join(to),
        )
        .unwrap();
    }
    // Characters without an advisor: `slot = politicalAdvisor` does not
    // check with the installed game's synced data (a pack data issue,
    // reported separately).
    let chars =
        std::fs::read_to_string(repo().join("examples/valid/character_basic.march")).unwrap();
    let start = chars.find("character PaulVanZeeland").unwrap();
    let end = chars.find("character EmileMuselier").unwrap();
    std::fs::write(
        root.join("src/characters.march"),
        format!("{}{}", &chars[..start], &chars[end..]),
    )
    .unwrap();
    root
}

// ---------------------------------------------------------------------
// Driving the UI
// ---------------------------------------------------------------------

fn decl(file: &str, segs: &[(&str, &str)]) -> DeclPath {
    DeclPath {
        file: file.into(),
        segments: segs
            .iter()
            .map(|(k, n)| (k.to_string(), n.to_string()))
            .collect(),
    }
}

fn project<'a>(h: &'a Harness<'_, Studio>) -> &'a ProjectState {
    h.state().project().unwrap()
}

fn text_of(h: &Harness<'_, Studio>, file: &str) -> String {
    project(h)
        .ws
        .document(Path::new(file))
        .unwrap()
        .text
        .clone()
}

/// Screen rect of focus `name` on the open canvas of `tree`.
fn focus_rect(h: &Harness<'_, Studio>, tree: &DeclPath, name: &str) -> egui::Rect {
    let view = project(h).views().tree_view(tree).expect("tree tab open");
    let m = view.model().expect("tree model");
    let n = m.nodes.iter().find(|n| n.name == name).unwrap();
    let c = view.canvas();
    c.camera.rect_to_screen(c.view, cell_rect(n.x, n.y))
}

/// Opens the tree's editor and waits for its model (built from a check).
fn open_tree(h: &mut Harness<'_, Studio>, tree: &DeclPath) {
    h.state_mut().queue(Action::OpenDecl(tree.clone()));
    h.run_steps(2);
    step_until(h, 60, |s| {
        s.project()
            .unwrap()
            .views()
            .tree_view(tree)
            .is_some_and(|v| v.model().is_some())
    });
    h.run_steps(4);
}

fn focus_cell(h: &Harness<'_, Studio>, tree: &DeclPath, name: &str) -> (i32, i32) {
    let view = project(h).views().tree_view(tree).unwrap();
    let n = view
        .model()
        .unwrap()
        .nodes
        .iter()
        .find(|n| n.name == name)
        .unwrap();
    (n.x, n.y)
}

fn press(h: &mut Harness<'_, Studio>, pos: Pos2, pressed: bool) {
    h.event(Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    });
}

fn click_at(h: &mut Harness<'_, Studio>, pos: Pos2) {
    h.hover_at(pos);
    h.step();
    press(h, pos, true);
    h.step();
    press(h, pos, false);
    h.run_steps(3);
}

fn drag(h: &mut Harness<'_, Studio>, from: Pos2, to: Pos2) {
    h.hover_at(from);
    h.step();
    press(h, from, true);
    h.step();
    for k in 1..=6 {
        h.event(Event::PointerMoved(from + (to - from) * (k as f32 / 6.0)));
        h.step();
    }
    press(h, to, false);
    h.run_steps(3);
}

/// Types `text` into the text input whose value is `current` (select all,
/// type, Enter).
fn retype(h: &mut Harness<'_, Studio>, current: &str, text: &str) {
    h.get_by(|n| {
        n.role() == egui::accesskit::Role::TextInput && n.value().as_deref() == Some(current)
    })
    .click();
    h.run_steps(2);
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.event(Event::Text(text.into()));
    h.step();
    h.key_press(Key::Enter);
    h.run_steps(3);
}

/// The first node labelled `label` after (in tree order) the node whose
/// label or value is `marker`.
fn after_text(h: &Harness<'_, Studio>, marker: &str, label: &str) -> String {
    fn walk(n: egui_kittest::Node<'_>, out: &mut Vec<(String, String)>) {
        let a = n.accesskit_node();
        let text = a.label().or_else(|| a.value()).unwrap_or_default();
        out.push((format!("{:?}", a.id()), text));
        for c in n.children() {
            walk(c, out);
        }
    }
    let mut all = Vec::new();
    walk(h.root(), &mut all);
    let at = all
        .iter()
        .position(|(_, t)| t == marker)
        .unwrap_or_else(|| panic!("no `{marker}`"));
    all[at..]
        .iter()
        .find(|(_, t)| t == label)
        .unwrap_or_else(|| panic!("no `{label}` after `{marker}`"))
        .0
        .clone()
}

fn save(h: &mut Harness<'_, Studio>) {
    h.key_press_modifiers(Modifiers::COMMAND, Key::S);
    h.run_steps(2);
    assert!(!h.state().is_dirty(), "saved");
}

/// Changed output files: (path, lines removed, lines added).
fn output_diff(
    before: &BTreeMap<String, Vec<u8>>,
    after: &BTreeMap<String, Vec<u8>>,
) -> BTreeMap<String, (Vec<String>, Vec<String>)> {
    let mut out = BTreeMap::new();
    let keys: std::collections::BTreeSet<&String> = before.keys().chain(after.keys()).collect();
    for k in keys {
        let (a, b) = (before.get(k), after.get(k));
        if a == b {
            continue;
        }
        let text = |v: Option<&Vec<u8>>| {
            v.map_or_else(String::new, |v| String::from_utf8_lossy(v).into_owned())
        };
        let (ta, tb) = (text(a), text(b));
        let (mut removed, mut added) = (Vec::new(), Vec::new());
        for change in similar::TextDiff::from_lines(&ta, &tb).iter_all_changes() {
            let line = change.value().trim_end_matches(['\n', '\r']).to_owned();
            match change.tag() {
                similar::ChangeTag::Delete => removed.push(line),
                similar::ChangeTag::Insert => added.push(line),
                similar::ChangeTag::Equal => {}
            }
        }
        out.insert(k.clone(), (removed, added));
    }
    out
}

fn trimmed(v: &[String]) -> Vec<&str> {
    v.iter().map(|s| s.trim()).collect()
}

// ---------------------------------------------------------------------
// Scenarios
// ---------------------------------------------------------------------

/// Focus: select it on the canvas, change its time and a reward row in the
/// Inspector, drag it, save, build. Then undo/redo across all three edits.
#[test]
fn focus_inspector_canvas_save_build() {
    let tmp = tempfile::tempdir().unwrap();
    let root = examples_project(tmp.path());
    let before = build(&root);
    let original = std::fs::read_to_string(root.join("src/tree.march")).unwrap();
    let tree = decl("src/tree.march", &[("focusTree", "Belgium")]);
    let industry = decl(
        "src/tree.march",
        &[("focusTree", "Belgium"), ("focus", "Industry")],
    );

    let mut h = open(&root);
    open_tree(&mut h, &tree);
    // Select on the canvas.
    let r = focus_rect(&h, &tree, "Industry");
    click_at(&mut h, r.center());
    assert_eq!(project(&h).selection, Selection::Decl(industry.clone()));
    // Inspector: time and the reward row.
    retype(&mut h, "70", "35");
    retype(&mut h, "100", "150");
    // Canvas: drag two columns to the right.
    let start = focus_cell(&h, &tree, "Industry");
    let r = focus_rect(&h, &tree, "Industry");
    let zoom = project(&h)
        .views()
        .tree_view(&tree)
        .unwrap()
        .canvas()
        .camera
        .zoom;
    drag(
        &mut h,
        r.center(),
        r.center() + egui::vec2(2.0 * UNIT_X * zoom, 0.0),
    );
    h.run_steps(3);
    assert_eq!(focus_cell(&h, &tree, "Industry"), (start.0 + 2, start.1));
    let edited = text_of(&h, "src/tree.march");
    let expected = original
        .replacen(
            "    focus Industry {",
            "    @layout(dx: 2)\n    focus Industry {",
            1,
        )
        .replacen(
            "time = 70 days\n        reward {\n            politicalPower += 100",
            "time = 35 days\n        reward {\n            politicalPower += 150",
            1,
        );
    assert_eq!(edited, expected, "only the edited parts change");
    save(&mut h);
    assert_eq!(
        std::fs::read_to_string(root.join("src/tree.march")).unwrap(),
        expected
    );

    // Output: only the focus file changes, in exactly these lines.
    let after = build(&root);
    let diff = output_diff(&before, &after);
    assert_eq!(diff.len(), 1, "{:#?}", diff.keys().collect::<Vec<_>>());
    let (file, (removed, added)) = diff.iter().next().unwrap();
    assert!(file.starts_with("common/national_focus/"), "{file}");
    let mut removed = trimmed(removed);
    let mut added = trimmed(added);
    removed.sort();
    added.sort();
    assert_eq!(
        removed,
        [
            "add_political_power = 100",
            "cost = 10",
            &format!("x = {}", start.0)
        ][..]
    );
    assert_eq!(
        added,
        [
            "add_political_power = 150",
            "cost = 5",
            &format!("x = {}", start.0 + 2)
        ][..]
    );

    // Undo/redo across the Inspector and canvas edits (Ctrl+Z / Ctrl+Y).
    for _ in 0..3 {
        h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
        h.run_steps(2);
    }
    assert_eq!(text_of(&h, "src/tree.march"), original);
    assert!(h.state().is_dirty());
    for _ in 0..3 {
        h.key_press_modifiers(Modifiers::COMMAND, Key::Y);
        h.run_steps(2);
    }
    assert_eq!(text_of(&h, "src/tree.march"), expected);
    assert!(!h.state().is_dirty(), "back at the saved text");
    // The canvas follows the text (its model is rebuilt after the check).
    let moved = (start.0 + 2, start.1);
    step_until(&mut h, 30, |s| {
        let view = s.project().unwrap().views().tree_view(&tree).unwrap();
        view.model()
            .and_then(|m| m.nodes.iter().find(|n| n.name == "Industry"))
            .is_some_and(|n| (n.x, n.y) == moved)
    });
}

/// Event: edit the title in the preview, add an option with an effect,
/// move it up, save, build.
#[test]
fn event_title_new_option_reorder_save_build() {
    let tmp = tempfile::tempdir().unwrap();
    let root = examples_project(tmp.path());
    let before = build(&root);
    let original = std::fs::read_to_string(root.join("src/events.march")).unwrap();
    let event = decl("src/events.march", &[("event", "CrisisInBrussels")]);

    let mut h = open(&root);
    h.state_mut().queue(Action::OpenDecl(event.clone()));
    h.run_steps(6);
    h.get_by_label("Crisis in Brussels").click();
    h.run_steps(3);
    h.event(Event::Text("Riots in Brussels".into()));
    h.step();
    h.key_press(Key::Enter);
    h.run_steps(3);
    // The event view's side panel (the Inspector has an "Add option" too).
    h.get_by_label(&format!("{}  Add option", march_studio_ui::icons::PLUS))
        .click_accesskit();
    h.run_steps(4);
    // The new option is selected in the event view: the first "Add effect"
    // after its section heading is its effect list.
    let add = after_text(&h, "OPTION “NEW OPTION”", "Add effect");
    h.get_by(|n| format!("{:?}", n.id()) == add)
        .click_accesskit();
    h.run_steps(2);
    // The menu entry (rows show "Stability" as text values, not labels).
    h.get_by(|n| n.label().as_deref() == Some("Stability"))
        .click_accesskit();
    h.run_steps(3);
    h.get_by_label("Move “New option” up").click_accesskit();
    h.run_steps(3);
    let edited = text_of(&h, "src/events.march");
    let expected = original
        .replacen(
            "title = \"Crisis in Brussels\"",
            "title = \"Riots in Brussels\"",
            1,
        )
        .replacen(
            "    option \"Ignore it\" {",
            "    option \"New option\" {\n        stability += 5%\n    }\n\n    option \"Ignore it\" {",
            1,
        );
    assert_eq!(edited, expected, "only the edited parts change");
    save(&mut h);

    let after = build(&root);
    let diff = output_diff(&before, &after);
    let files: Vec<&String> = diff.keys().collect();
    assert_eq!(files.len(), 2, "{files:#?}");
    let events = diff
        .iter()
        .find(|(f, _)| f.starts_with("events/"))
        .unwrap()
        .1;
    let loc = diff
        .iter()
        .find(|(f, _)| f.starts_with("localisation/"))
        .unwrap()
        .1;
    // The title's text changes in the localisation only.
    assert!(
        trimmed(&loc.0)
            .iter()
            .any(|l| l.contains("Crisis in Brussels")),
        "{loc:#?}"
    );
    assert!(
        trimmed(&loc.1)
            .iter()
            .any(|l| l.contains("Riots in Brussels")),
        "{loc:#?}"
    );
    assert!(
        trimmed(&loc.1).iter().any(|l| l.contains("New option")),
        "{loc:#?}"
    );
    // The event file gains one option (its name and the effect).
    assert!(events.0.is_empty(), "nothing removed: {events:#?}");
    let added = trimmed(&events.1);
    assert!(added.contains(&"add_stability = 0.05"), "{added:#?}");
}

/// A spirit: the Inspector adds a modifier row; the ideas file gains it.
#[test]
fn spirit_add_modifier_save_build() {
    let tmp = tempfile::tempdir().unwrap();
    let root = examples_project(tmp.path());
    let before = build(&root);
    let original = std::fs::read_to_string(root.join("src/spirits.march")).unwrap();
    let spirit = decl("src/spirits.march", &[("spirit", "ArmedNeutrality")]);
    let mut h = open(&root);
    // Selecting it in the Hierarchy shows it in the Inspector.
    h.get_by_label("ArmedNeutrality").click();
    h.run_steps(3);
    assert_eq!(project(&h).selection, Selection::Decl(spirit));
    // A check finishing in between can close the picker: retry opening it
    // until the frame shows the entry.
    for _ in 0..5 {
        h.get_by_label("Add modifier").click_accesskit();
        h.run_steps(2);
        if h.query_by(|n| n.label().as_deref() == Some("Stability"))
            .is_some()
        {
            break;
        }
    }
    h.get_by(|n| n.label().as_deref() == Some("Stability"))
        .click_accesskit();
    h.run_steps(3);
    let edited = text_of(&h, "src/spirits.march");
    let expected = original.replacen(
        "        consumerGoods = 5%\n",
        "        consumerGoods = 5%\n        stability = 5%\n",
        1,
    );
    assert_eq!(edited, expected, "only the modifier block changes");
    save(&mut h);
    let after = build(&root);
    let diff = output_diff(&before, &after);
    assert_eq!(diff.len(), 1, "{diff:#?}");
    let (file, (removed, added)) = diff.iter().next().unwrap();
    assert!(file.starts_with("common/ideas/"), "{file}");
    assert!(removed.is_empty(), "{removed:#?}");
    assert_eq!(trimmed(added), ["stability_factor = 0.05"]);
}

/// The spirit editor (opened like from the Hierarchy): rename in the
/// preview, change a modifier's value in place, remove another; save,
/// build: the ideas file and the localisation change, nothing else.
#[test]
fn spirit_editor_name_value_save_build() {
    let tmp = tempfile::tempdir().unwrap();
    let root = examples_project(tmp.path());
    let before = build(&root);
    let original = std::fs::read_to_string(root.join("src/spirits.march")).unwrap();
    let spirit = decl("src/spirits.march", &[("spirit", "WarEconomy")]);
    let mut h = open(&root);
    h.state_mut().queue(Action::OpenDecl(spirit.clone()));
    h.run_steps(6);
    assert_eq!(project(&h).selection, Selection::Decl(spirit));
    h.get_by_label("War Economy").click();
    h.run_steps(3);
    h.event(Event::Text("Total War".into()));
    h.step();
    h.key_press(Key::Enter);
    h.run_steps(3);
    // The value as the game shows it; the editor shows the source.
    h.get_by_label("+10%").click();
    h.run_steps(3);
    h.event(Event::Text("15%".into()));
    h.step();
    h.key_press(Key::Enter);
    h.run_steps(3);
    h.get_by_label("Remove Daily political power").click();
    h.run_steps(3);
    let edited = text_of(&h, "src/spirits.march");
    let expected = original
        .replacen("name = \"War Economy\"", "name = \"Total War\"", 1)
        .replacen(
            "        productionSpeedIndustrialComplex = 10%\n        politicalPowerGain = 0.1\n",
            "        productionSpeedIndustrialComplex = 15%\n",
            1,
        );
    assert_eq!(edited, expected, "only the edited parts change");
    save(&mut h);
    let after = build(&root);
    let diff = output_diff(&before, &after);
    let files: Vec<&String> = diff.keys().collect();
    assert_eq!(files.len(), 2, "{files:#?}");
    let ideas = diff
        .iter()
        .find(|(f, _)| f.starts_with("common/ideas/"))
        .unwrap()
        .1;
    assert_eq!(
        trimmed(&ideas.0),
        [
            "production_speed_industrial_complex_factor = 0.1",
            "political_power_gain = 0.1"
        ]
    );
    assert_eq!(
        trimmed(&ideas.1),
        ["production_speed_industrial_complex_factor = 0.15"]
    );
    let loc = diff
        .iter()
        .find(|(f, _)| f.starts_with("localisation/"))
        .unwrap()
        .1;
    assert!(
        trimmed(&loc.1).iter().any(|l| l.contains("Total War")),
        "{loc:#?}"
    );
}

/// Changes `time` of Industry to 35 days through the Inspector.
fn edit_industry_time(h: &mut Harness<'_, Studio>) {
    let industry = decl(
        "src/tree.march",
        &[("focusTree", "Belgium"), ("focus", "Industry")],
    );
    h.state_mut()
        .queue(Action::Select(Selection::Decl(industry)));
    h.run_steps(3);
    retype(h, "70", "35");
    assert!(h.state().is_dirty());
}

/// The file changes on disk (another editor, git) while the Studio has
/// unsaved changes: the dialog asks. "Keep my changes" keeps them and the
/// next save writes them over the other version.
#[test]
fn conflict_keep_mine() {
    let tmp = tempfile::tempdir().unwrap();
    let root = examples_project(tmp.path());
    let mut h = open(&root);
    edit_industry_time(&mut h);
    let mine = text_of(&h, "src/tree.march");
    let theirs = format!(
        "// edited elsewhere\n{}",
        std::fs::read_to_string(root.join("src/tree.march")).unwrap()
    );
    std::fs::write(root.join("src/tree.march"), &theirs).unwrap();
    h.event(Event::WindowFocused(true));
    h.run_steps(3);
    h.get_by_label_contains("Changed on disk");
    h.get_by_label("Keep my changes").click();
    h.run_steps(3);
    assert!(h.query_by_label_contains("Changed on disk").is_none());
    assert_eq!(text_of(&h, "src/tree.march"), mine);
    save(&mut h);
    assert_eq!(
        std::fs::read_to_string(root.join("src/tree.march")).unwrap(),
        mine
    );
}

/// "Load the file" drops the Studio's changes: the text, the Inspector and
/// the canvas show the file's version, and its undo history is cleared.
#[test]
fn conflict_load_file() {
    let tmp = tempfile::tempdir().unwrap();
    let root = examples_project(tmp.path());
    let mut h = open(&root);
    edit_industry_time(&mut h);
    let theirs = std::fs::read_to_string(root.join("src/tree.march"))
        .unwrap()
        .replace("time = 70 days", "time = 14 days");
    std::fs::write(root.join("src/tree.march"), &theirs).unwrap();
    h.event(Event::WindowFocused(true));
    h.run_steps(3);
    h.get_by_label("Load the file").click();
    h.run_steps(3);
    assert_eq!(text_of(&h, "src/tree.march"), theirs);
    assert!(!h.state().is_dirty());
    // The Inspector shows the file's value; nothing left to undo.
    h.get_by(|n| {
        n.role() == egui::accesskit::Role::TextInput && n.value().as_deref() == Some("14")
    });
    let file = Path::new("src/tree.march");
    assert!(!project(&h).ws.can_undo(file));
    h.get_by_label_contains("undo history was cleared");
}

/// Nested declarations are in the Hierarchy under their parent: focuses,
/// options and character roles (unnamed: shown by construct).
#[test]
fn hierarchy_lists_nested_declarations_and_roles() {
    let tmp = tempfile::tempdir().unwrap();
    let root = examples_project(tmp.path());
    let mut h = open(&root);
    assert!(h.query_by_label("Country leader").is_none(), "collapsed");
    // Selecting a role (e.g. from the Inspector) reveals it.
    let role = decl(
        "src/characters.march",
        &[("character", "LeopoldIII"), ("countryLeader", "")],
    );
    h.state_mut()
        .queue(Action::Select(Selection::Decl(role.clone())));
    h.run_steps(3);
    h.get_by_role_and_label(egui::accesskit::Role::TreeItem, "Country leader");
    h.get_by_role_and_label(egui::accesskit::Role::TreeItem, "Corps commander");
    // The Inspector edits the role.
    h.get_by_label_contains("COUNTRY LEADER");
    // A filter finds nested declarations by name and shows their parent.
    h.state_mut().queue(Action::Select(Selection::None));
    h.run_steps(2);
    h.get_by(|n| n.role() == egui::accesskit::Role::TextInput)
        .click();
    h.run_steps(1);
    h.event(Event::Text("Fortify".into()));
    h.run_steps(3);
    h.get_by_label("Belgium");
    h.get_by_label("Fortify");
    assert!(h.query_by_label("Factories").is_none());
    // "Open" on a focus opens its tree with the focus selected.
    // A check finishing in between can close the menu: retry the click.
    let open = format!("{}  Open", march_studio_ui::icons::ARROW_SQUARE_OUT);
    for _ in 0..5 {
        h.get_by_label("Fortify").click_secondary();
        h.run_steps(2);
        if h.query_by_label(&open).is_some() {
            break;
        }
    }
    h.get_by_label(&open).click();
    h.run_steps(4);
    let fortify = decl(
        "src/tree.march",
        &[("focusTree", "Belgium"), ("focus", "Fortify")],
    );
    assert_eq!(project(&h).selection, Selection::Decl(fortify));
    let tree = decl("src/tree.march", &[("focusTree", "Belgium")]);
    assert!(
        project(&h).views().tree_view(&tree).is_some(),
        "tree tab open"
    );
}

/// The showcase mod (needs an installed game: its tree is generated from
/// the game's states). The Studio's live check agrees with `march build`
/// (no errors), and dragging a focus changes only that focus's position
/// in the output.
#[test]
fn showcase_drag_focus_save_build() {
    let pack = (march_studio::packs::registrations()[0].load)().unwrap();
    if pack.detect_install().is_none() {
        eprintln!("skipping: no installed game");
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("showcase");
    copy_dir(&repo().join("showcase"), &root);
    let before = build(&root);
    let file = "src/tree/belgium.march";
    let original = std::fs::read_to_string(root.join(file)).unwrap();
    let tree = decl(file, &[("focusTree", "BelgiumRework")]);

    let mut h = open(&root);
    step_until(&mut h, 120, |s| {
        s.project().unwrap().ws.latest_check().is_some()
    });
    let snap = project(&h).ws.latest_check().unwrap();
    let errors: Vec<String> = snap
        .diagnostics
        .iter()
        .filter(|(_, d)| d.severity == march_diagnostics::Severity::Error)
        .map(|(f, d)| format!("{}: {} {}", f.display(), d.code, d.message))
        .collect();
    assert!(errors.is_empty(), "{errors:#?}");

    open_tree(&mut h, &tree);
    let start = focus_cell(&h, &tree, "AlbertCanal");
    let r = focus_rect(&h, &tree, "AlbertCanal");
    let zoom = project(&h)
        .views()
        .tree_view(&tree)
        .unwrap()
        .canvas()
        .camera
        .zoom;
    // The whole tree is in view, so boxes are small: grab the upper part
    // (the bottom edge holds the prerequisite handle).
    let grab = egui::pos2(r.center().x, r.top() + r.height() * 0.3);
    drag(&mut h, grab, grab + egui::vec2(0.0, 2.0 * UNIT_Y * zoom));
    h.run_steps(3);
    assert_eq!(focus_cell(&h, &tree, "AlbertCanal"), (start.0, start.1 + 2));
    let expected = original.replacen(
        "    focus AlbertCanal requires",
        "    @layout(dy: 2)\n    focus AlbertCanal requires",
        1,
    );
    assert_eq!(text_of(&h, file), expected);
    save(&mut h);

    let after = build(&root);
    let diff = output_diff(&before, &after);
    assert_eq!(diff.len(), 1, "{:#?}", diff.keys().collect::<Vec<_>>());
    let (out, (removed, added)) = diff.iter().next().unwrap();
    assert!(out.starts_with("common/national_focus/"), "{out}");
    assert_eq!(trimmed(removed), [format!("y = {}", start.1).as_str()]);
    assert_eq!(trimmed(added), [format!("y = {}", start.1 + 2).as_str()]);
}

/// Decision category: opening a decision opens its category's editor with
/// it selected; "+ New decision" (the Hierarchy's action) adds one inside
/// the category; the editor's move button reorders in the source.
#[test]
fn decision_category_open_new_decision_reorder() {
    let tmp = tempfile::tempdir().unwrap();
    let root = examples_project(tmp.path());
    let file = "src/decisions.march";
    let category = decl(file, &[("decisionCategory", "BelgianPolitics")]);
    let in_category = |name: &str| {
        decl(
            file,
            &[("decisionCategory", "BelgianPolitics"), ("decision", name)],
        )
    };
    let mut h = open(&root);
    h.state_mut()
        .queue(Action::OpenDecl(in_category("GovernmentCrisis")));
    h.run_steps(6);
    let view = project(&h)
        .views()
        .decision_view(&category)
        .expect("decision category tab open");
    assert_eq!(
        view.selected_decision(),
        Some(&in_category("GovernmentCrisis"))
    );

    h.state_mut().queue(Action::NewChild {
        parent: category.clone(),
        keyword: "decision".into(),
        noun: "decision".into(),
        template: "decision {name} {\n    name = \"{name}\"\n    cost = 25\n}".into(),
    });
    h.run_steps(3);
    h.event(Event::Text("Rearm".into()));
    h.step();
    h.key_press(Key::Enter);
    h.run_steps(4);
    let text = text_of(&h, file);
    let rearm = text.find("decision Rearm {").expect("added");
    let end = text.find("\nevent CrisisLooms").unwrap();
    assert!(
        text.find("decision GovernmentCrisis").unwrap() < rearm && rearm < end,
        "{text}"
    );
    assert_eq!(project(&h).selection, Selection::Decl(in_category("Rearm")));

    // Opening the category itself shows its decision list with move buttons.
    h.state_mut().queue(Action::OpenDecl(category.clone()));
    h.run_steps(4);
    h.get_all_by_label("Move “Reform the Cabinet” down")
        .next()
        .unwrap()
        .click_accesskit();
    h.run_steps(3);
    let text = text_of(&h, file);
    assert!(
        text.find("decision GovernmentCrisis").unwrap()
            < text.find("decision ReformCabinet").unwrap(),
        "{text}"
    );
}

/// Character: open the character editor, give the character a navy leader
/// role with its switch, save, build.
#[test]
fn character_role_toggle_save_build() {
    let tmp = tempfile::tempdir().unwrap();
    let root = examples_project(tmp.path());
    let before = build(&root);
    let file = "src/characters.march";
    let leopold = decl(file, &[("character", "LeopoldIII")]);

    let mut h = open(&root);
    h.state_mut().queue(Action::OpenDecl(leopold.clone()));
    h.run_steps(6);
    assert!(project(&h).views().character_view(&leopold).is_some());
    h.get_by_role_and_label(egui::accesskit::Role::Switch, "Navy leader")
        .click_accesskit();
    h.run_steps(4);
    let edited = text_of(&h, file);
    assert!(edited.contains("    navyLeader {"), "{edited}");
    save(&mut h);

    let after = build(&root);
    let diff = output_diff(&before, &after);
    let files: Vec<&String> = diff.keys().collect();
    assert_eq!(files.len(), 1, "{files:#?}");
    let (out, (_, added)) = diff.iter().next().unwrap();
    assert!(out.starts_with("common/characters/"), "{out}");
    assert!(
        trimmed(added).iter().any(|l| l.starts_with("navy_leader")),
        "{added:#?}"
    );
}

// ---------------------------------------------------------------------
// Country setup (part 4 track D)
// ---------------------------------------------------------------------

/// The leftmost node labelled `label` (the Hierarchy row, not the
/// Inspector's copy).
fn hierarchy_row<'h>(h: &'h Harness<'_, Studio>, label: &'h str) -> egui_kittest::Node<'h> {
    h.get_all_by_label(label)
        .min_by(|a, b| a.rect().left().total_cmp(&b.rect().left()))
        .unwrap()
}

/// The open country setup editor's declaration (`setup TAG`), if a tab of
/// it is open.
fn setup_tab(h: &mut Harness<'_, Studio>, tag: &str) -> Option<DeclPath> {
    use march_studio::layout::{SceneKind, Tab};
    let dock = h.state_mut().project_mut().unwrap().dock_mut();
    dock.iter_all_tabs().find_map(|(_, t)| match t {
        Tab::Scene(s)
            if s.kind == SceneKind::CountrySetup
                && s.segments == [("setup".to_owned(), tag.to_owned())] =>
        {
            s.decl()
        }
        _ => None,
    })
}

const EDIT_SETUP: &str = "\u{E622}  Edit starting position";

/// "Edit starting position" from the Inspector's country card and from a
/// Hierarchy country's menu opens the country setup editor. Needs the
/// game install for the map (skipped without one).
#[test]
fn country_card_opens_starting_position() {
    let tmp = tempfile::tempdir().unwrap();
    let root = examples_project(tmp.path());
    let mut h = open(&root);
    h.state_mut()
        .queue(Action::Select(Selection::Country("BEL".into())));
    h.run_steps(4);
    if h.query_by_label(EDIT_SETUP).is_none() {
        eprintln!("no game map: country card not shown, scenario skipped");
        return;
    }
    assert!(setup_tab(&mut h, "BEL").is_none());
    h.get_by_label(EDIT_SETUP).click();
    h.run_steps(4);
    let decl = setup_tab(&mut h, "BEL").expect("the setup editor opened");
    // No setup yet: it is written on the first edit; opening writes
    // nothing.
    assert!(!h.state().is_dirty());
    assert!(project(&h).views().setup_view(&decl).is_some());

    // The Hierarchy's country menu does the same for another country.
    hierarchy_row(&h, "Countries").click();
    h.run_steps(3);
    hierarchy_row(&h, "Albania").click_secondary();
    h.run_steps(3);
    hierarchy_row(&h, EDIT_SETUP).click();
    h.run_steps(4);
    assert!(setup_tab(&mut h, "ALB").is_some());
}

/// A `setup BEL` declaration opens in the setup editor (OpenDecl), and
/// "Edit starting position" finds it.
#[test]
fn setup_declaration_opens_the_setup_editor() {
    let tmp = tempfile::tempdir().unwrap();
    let root = examples_project(tmp.path());
    std::fs::write(
        root.join("src/setup.march"),
        "setup BEL {\n    stability = 60%\n}\n",
    )
    .unwrap();
    let mut h = open(&root);
    let bel = decl("src/setup.march", &[("setup", "BEL")]);
    h.state_mut().queue(Action::OpenDecl(bel.clone()));
    h.run_steps(4);
    assert_eq!(setup_tab(&mut h, "BEL"), Some(bel.clone()));
    assert!(project(&h).views().setup_view(&bel).is_some());
    h.state_mut().queue(Action::EditSetup("BEL".into()));
    h.run_steps(3);
    assert_eq!(setup_tab(&mut h, "BEL"), Some(bel));
}

/// Belgium's starting position from the country card: change stability,
/// save, build: the game's country history file is patched, nothing
/// else changes.
#[test]
#[ignore = "needs part 4 track B (the pack's start reader and the lowering of `setup`) on main"]
fn setup_stability_save_build() {
    let tmp = tempfile::tempdir().unwrap();
    let root = examples_project(tmp.path());
    let before = build(&root);
    let mut h = open(&root);
    h.state_mut()
        .queue(Action::Select(Selection::Country("BEL".into())));
    h.run_steps(4);
    h.get_by_label(EDIT_SETUP).click();
    h.run_steps(6);
    h.get_by_role_and_label(egui::accesskit::Role::SpinButton, "Stability")
        .click();
    h.run_steps(2);
    h.event(Event::Key {
        key: Key::A,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::COMMAND,
    });
    h.event(Event::Text("70".into()));
    h.run_steps(1);
    h.key_press(Key::Enter);
    h.run_steps(4);
    let decl = setup_tab(&mut h, "BEL").expect("setup editor");
    let edited = text_of(&h, decl.file.to_str().unwrap());
    assert!(
        edited.contains("setup BEL {\n    stability = 70%\n}\n"),
        "{edited}"
    );
    save(&mut h);
    let after = build(&root);
    let diff = output_diff(&before, &after);
    let files: Vec<&String> = diff.keys().collect();
    assert_eq!(files.len(), 1, "{files:#?}");
    let (out, (_, added)) = diff.iter().next().unwrap();
    assert!(out.starts_with("history/countries/BEL"), "{out}");
    assert!(
        trimmed(added)
            .iter()
            .any(|l| l.starts_with("set_stability = 0.7")),
        "{added:#?}"
    );
}
