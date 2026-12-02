//! The code tab's filter preview: with the cursor in a `for … where` over
//! game objects, the map highlight follows what the build keeps, a bar
//! shows the count and "Show on map" asks the shell for the Map tab.

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use march_edit::Workspace;
use march_studio::actions::Action;
use march_studio::panels::scene::CodeTabs;
use march_studio_ui::{MapHighlight, Picked};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

const MOD_TOML: &str = "[mod]\nname = \"W\"\nid = \"w\"\nversion = \"1.0.0\"\ngame = \"hoi4\"\ngame_version = \"1.20.*\"\n";
const SRC: &str = "event E for Country BEL {\n    title = \"T\"\n    option \"O\" {\n        for (c in countries where (c.id == \"BEL\")) { c.politicalPower += 1 }\n    }\n}\n";

struct State {
    code: CodeTabs,
    ws: Workspace,
    highlight: MapHighlight,
    picker: march_studio_ui::Picker,
    actions: Vec<Action>,
}

#[test]
fn cursor_in_where_filter_highlights_and_shows_on_map() {
    let tmp = tempfile::tempdir().unwrap();
    std::fs::write(tmp.path().join("mod.toml"), MOD_TOML).unwrap();
    std::fs::create_dir_all(tmp.path().join("src")).unwrap();
    std::fs::write(tmp.path().join("src/main.march"), SRC).unwrap();
    let pack: Arc<dyn march_gamepack::GamePack> =
        Arc::new(march_hoi4::Hoi4Pack::bundled().unwrap());
    let mut ws = Workspace::open(tmp.path(), pack).unwrap();
    ws.set_game_source(march_driver::GameSource::Install(None));
    ws.request_check();
    let end = Instant::now() + Duration::from_secs(120);
    while !(ws.check_is_current() && ws.latest_check().is_some()) {
        assert!(Instant::now() < end, "check did not finish");
        std::thread::sleep(Duration::from_millis(5));
    }
    let file = PathBuf::from("src/main.march");
    let mut code = CodeTabs::default();
    code.goto = Some((file.clone(), SRC.find("c.id").unwrap() as u32));
    let state = State {
        code,
        ws,
        highlight: MapHighlight::default(),
        picker: march_studio_ui::Picker::default(),
        actions: Vec::new(),
    };
    let mut h = Harness::builder()
        .with_size(egui::vec2(900.0, 500.0))
        // The code editor itself is not under test here.
        .with_accessibility_check(false)
        .with_context_setup(|ctx| {
            march_studio_ui::install_fonts(ctx);
            march_studio_ui::Theme::get(march_studio_ui::ThemeKind::Wartime).apply(ctx);
        })
        .build_ui_state(
            |ui, s: &mut State| {
                let file = Path::new("src/main.march");
                s.code.ui(
                    ui,
                    file,
                    &s.ws,
                    &mut s.picker,
                    &mut s.highlight,
                    &mut s.actions,
                );
            },
            state,
        );
    h.run_steps(4);
    let hl = h.state().highlight.get().cloned().expect("highlighted");
    assert_eq!(hl.objects, Picked::Countries(Vec::new()));
    h.get_by_label("No countries match");
    assert!(!h.state_mut().highlight.take_show());
    h.get_by_label_contains("Show on map").click();
    h.run_steps(2);
    assert!(
        h.state_mut().highlight.take_show(),
        "the shell opens the map"
    );
    assert!(
        h.state_mut().highlight.take_fit(),
        "the map fits the matches"
    );
    // Leaving the loop clears what the tab highlighted.
    h.state_mut().code.goto = Some((file.clone(), 2));
    h.run_steps(4);
    assert!(h.state().highlight.get().is_none());
    assert!(h.query_by_label_contains("Show on map").is_none());
}
