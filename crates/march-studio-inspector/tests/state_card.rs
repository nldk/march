//! The editable state card (Studio part 4, the Map tab's Setup mode):
//! edits on the card write `setup State(n) { … }` declarations.

mod common;

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use march_diagnostics::Diagnostic;
use march_edit::{DeclPath, EditError, EditOp, Workspace};
use march_gamepack::GamePack;
use march_gamepack::data::PackData;
use march_map::{Country, Map, MapInput, ProvinceDef, ProvinceKind, RgbImage, State};
use march_studio_inspector::model::source::Schemas;
use march_studio_inspector::model::state_setup::{self, SetupWorld};
use march_studio_inspector::{Inspector, InspectorEnv};
use march_studio_ui::{PickRequest, Picked, Selection, ThemeKind};
use std::path::Path;
use std::sync::Arc;

const MAP_FILE: &str = "src/map.march";

fn map() -> Arc<Map> {
    let colors = [[10, 0, 0], [20, 0, 0], [30, 0, 0], [0, 0, 90]];
    let def = |id: u32, kind: ProvinceKind| ProvinceDef {
        id,
        color: colors[id as usize - 1],
        kind,
        coastal: None,
        terrain: "plains".into(),
        continent: 1,
    };
    let rows = [[1, 1, 2, 4], [3, 3, 2, 4]];
    let mut flanders = State {
        id: 6,
        key: "STATE_6".into(),
        name: "Flanders".into(),
        provinces: vec![1, 2],
        owner: Some("BEL".into()),
        cores: vec!["BEL".into()],
        manpower: 1_653_480,
        category: Some("large_city".into()),
        victory_points: vec![(1, 20.0)],
        ..State::default()
    };
    flanders.buildings.insert("infrastructure".into(), 5);
    flanders.buildings.insert("industrial_complex".into(), 4);
    let mut wallonia = State {
        id: 34,
        key: "STATE_34".into(),
        name: "Wallonia".into(),
        provinces: vec![3],
        owner: Some("BEL".into()),
        cores: vec!["BEL".into()],
        category: Some("city".into()),
        manpower: 1_000_000,
        ..State::default()
    };
    wallonia.buildings.insert("infrastructure".into(), 3);
    let country = |tag: &str, name: &str, color: [u8; 3]| Country {
        tag: tag.into(),
        name: name.into(),
        color,
        capital: None,
    };
    Arc::new(Map::build(MapInput {
        image: RgbImage {
            width: 4,
            height: 2,
            pixels: rows
                .iter()
                .flatten()
                .map(|p: &u32| colors[*p as usize - 1])
                .collect(),
        },
        provinces: vec![
            def(1, ProvinceKind::Land),
            def(2, ProvinceKind::Land),
            def(3, ProvinceKind::Land),
            def(4, ProvinceKind::Sea),
        ],
        states: vec![flanders, wallonia],
        countries: vec![
            country("BEL", "Belgium", [190, 160, 40]),
            country("HOL", "Netherlands", [230, 120, 30]),
            country("GER", "German Reich", [80, 80, 80]),
        ],
        continents: vec!["europe".into()],
        ..MapInput::default()
    }))
}

/// A real workspace over a temp project.
struct SetupEnv {
    _dir: tempfile::TempDir,
    ws: Workspace,
    selected: Selection,
    picks: Vec<PickRequest>,
    errors: Vec<String>,
}

impl SetupEnv {
    fn new(selected: Selection, files: &[(&str, &str)]) -> SetupEnv {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("mod.toml"), common::MOD_TOML).unwrap();
        std::fs::create_dir_all(dir.path().join("src")).unwrap();
        std::fs::write(dir.path().join("src/main.march"), "").unwrap();
        for (f, t) in files {
            std::fs::write(dir.path().join(f), t).unwrap();
        }
        let pack: Arc<dyn GamePack> = Arc::new(march_hoi4::Hoi4Pack::bundled().unwrap());
        let ws = Workspace::open(dir.path(), pack).unwrap();
        SetupEnv {
            _dir: dir,
            ws,
            selected,
            picks: Vec::new(),
            errors: Vec::new(),
        }
    }

    fn text(&self, file: &str) -> Option<String> {
        self.ws.document(Path::new(file)).map(|d| d.text.clone())
    }

    fn world(&self, map: &Map) -> SetupWorld {
        let docs: Vec<(&Path, &str)> = self
            .ws
            .documents()
            .map(|d| (d.path.as_path(), d.text.as_str()))
            .collect();
        let mut w = SetupWorld::build(docs, Some(map), None);
        w.editing = true;
        w
    }
}

impl InspectorEnv for SetupEnv {
    fn text(&self, file: &Path) -> Option<String> {
        self.ws.document(file).map(|d| d.text.clone())
    }
    fn data(&self) -> &PackData {
        self.ws.pack().data()
    }
    fn schemas(&self) -> Arc<Schemas> {
        common::schemas()
    }
    fn read_only(&self, _decl: &DeclPath) -> Option<String> {
        None
    }
    fn refs_of_kind(&self, _kind: &str) -> Vec<String> {
        Vec::new()
    }
    fn apply(&mut self, op: EditOp) -> Result<(), EditError> {
        self.ws.apply(op)
    }
    fn apply_all(&mut self, ops: Vec<EditOp>) -> Result<(), EditError> {
        self.ws.apply_all(ops)
    }
    fn selection(&self) -> Option<DeclPath> {
        None
    }
    fn select(&mut self, _decl: DeclPath) {}
    fn sprite(&mut self, _ctx: &egui::Context, _name: &str) -> Option<egui::TextureHandle> {
        None
    }
    fn error(&mut self, msg: String) {
        self.errors.push(msg);
    }
    fn diagnostics(&self, _file: &Path) -> Vec<Diagnostic> {
        Vec::new()
    }
    fn selected(&self) -> Selection {
        self.selected.clone()
    }
    fn select_any(&mut self, selection: Selection) {
        self.selected = selection;
    }
    fn pick(&mut self, req: PickRequest) {
        self.picks.push(req);
    }
    fn province_name(&self, id: u32) -> Option<String> {
        (id == 1).then(|| "Ghent".to_owned())
    }
}

fn harness<'a>(env: &'a mut SetupEnv, insp: &'a mut Inspector, theme: ThemeKind) -> Harness<'a> {
    let map = map();
    let mut h = Harness::builder()
        .with_accessibility_check(false)
        .with_size(egui::vec2(440.0, 900.0))
        .with_context_setup(march_studio_ui::install_fonts)
        .build_ui(move |ui| {
            march_studio_ui::Theme::get(theme).apply(ui.ctx());
            march_studio_ui::shared::set_map(ui.ctx(), Some(map.clone()));
            // The Map tab rebuilds the world when a document changes.
            state_setup::publish(ui.ctx(), Some(Arc::new(env.world(&map))));
            let fill = ui.visuals().panel_fill;
            egui::Frame::new()
                .fill(fill)
                .inner_margin(egui::Margin::same(10))
                .show(ui, |ui| {
                    ui.set_min_size(ui.available_size());
                    insp.ui_env(ui, env);
                });
        });
    h.run();
    h
}

#[test]
fn card_edits_write_state_setup() {
    let mut env = SetupEnv::new(Selection::State(6), &[]);
    let mut insp = Inspector::new();
    {
        let mut h = harness(&mut env, &mut insp, ThemeKind::Wartime);
        h.get_by_label("Flanders");
        // The owner from the country menu.
        h.get_by_label("Choose: owner").click();
        h.run();
        h.get_by_label("Netherlands").click();
        h.run();
        h.run();
    }
    assert_eq!(
        env.text(MAP_FILE).as_deref(),
        Some("setup State(6) { // Flanders\n    owner = HOL\n}\n")
    );
    {
        let mut h = harness(&mut env, &mut insp, ThemeKind::Wartime);
        // A building one up, the game's core removed.
        h.get_by_label("More: Infrastructure").click();
        h.run();
        h.get_by_label("Remove Belgium").click();
        h.run();
    }
    let text = env.text(MAP_FILE).unwrap();
    assert!(text.contains("    owner = HOL\n"), "{text}");
    assert!(text.contains("    cores -= [BEL]\n"), "{text}");
    assert!(text.contains("infrastructure = 6"), "{text}");
    // Each edit is one undo step.
    assert!(env.ws.undo(Path::new(MAP_FILE)));
    assert!(!env.text(MAP_FILE).unwrap().contains("cores -= [BEL]"));
    assert!(env.errors.is_empty(), "{:?}", env.errors);
}

#[test]
fn card_adds_a_core_with_the_map_picker() {
    let mut env = SetupEnv::new(Selection::State(6), &[]);
    let mut insp = Inspector::new();
    {
        let mut h = harness(&mut env, &mut insp, ThemeKind::Wartime);
        h.get_by_label("Add core").click();
        h.run();
    }
    let req = env.picks.pop().expect("a map pick");
    let ops = (req.on_pick)(&Picked::Country("HOL".into()));
    env.ws.apply_all(ops).unwrap();
    assert_eq!(
        env.text(MAP_FILE).as_deref(),
        Some("setup State(6) { // Flanders\n    cores += [HOL]\n}\n")
    );
}

#[test]
fn changed_fields_show_game_value() {
    let src = "setup State(6) {\n    owner = HOL\n    manpower = 2_000_000\n}\n";
    let mut env = SetupEnv::new(Selection::State(6), &[(MAP_FILE, src)]);
    let mut insp = Inspector::new();
    let mut h = harness(&mut env, &mut insp, ThemeKind::Wartime);
    h.get_by_label("Owner (changed; game: Belgium (BEL))");
    h.get_by_label("Manpower (changed; game: 1,653,480)");
    // Unchanged fields have no mark and no reset.
    h.get_by_label("Controller");
    h.get_by_label("Category");
    assert!(h.query_by_label("Reset category to the game").is_none());
    h.get_by_label("Reset owner to the game").click();
    h.run();
    drop(h);
    assert_eq!(
        env.text(MAP_FILE).as_deref(),
        Some("setup State(6) {\n    manpower = 2_000_000\n}\n")
    );
}

#[test]
fn reset_state_removes_setup() {
    let src = "// states\n\nsetup State(6) {\n    owner = HOL\n}\n\nsetup State(34) {\n    owner = GER\n}\n";
    let mut env = SetupEnv::new(Selection::State(6), &[(MAP_FILE, src)]);
    let mut insp = Inspector::new();
    {
        let mut h = harness(&mut env, &mut insp, ThemeKind::Wartime);
        h.get_by_label("Owned by Netherlands · changed from the game");
        h.get_by_label_contains("Reset Flanders to game").click();
        h.run();
    }
    assert_eq!(
        env.text(MAP_FILE).as_deref(),
        Some("// states\n\nsetup State(34) {\n    owner = GER\n}\n")
    );
    // The game's values again: no reset button.
    let h = harness(&mut env, &mut insp, ThemeKind::Wartime);
    h.get_by_label("Owned by Belgium");
    assert!(h.query_by_label_contains("Reset Flanders").is_none());
}

#[test]
fn multi_select_edits_shared_fields() {
    let src = "setup State(34) {\n    owner = GER\n}\n";
    let mut env = SetupEnv::new(Selection::States(vec![6, 34]), &[(MAP_FILE, src)]);
    let mut insp = Inspector::new();
    {
        let mut h = harness(&mut env, &mut insp, ThemeKind::Wartime);
        h.get_by_label("2 states");
        // Owners differ, the core is shared.
        h.get_by_label("Owner (changed; game: changed in 1 of 2 states)");
        h.get_by_label("Remove Belgium");
        h.get_by_label("Choose: owner").click();
        h.run();
        h.get_by_label("Netherlands").click();
        h.run();
        h.run();
    }
    let text = env.text(MAP_FILE).unwrap();
    assert_eq!(
        text,
        "setup State(34) {\n    owner = HOL\n}\n\nsetup State(6) { // Flanders\n    owner = HOL\n}\n"
    );
    // One gesture, one undo step for the file.
    assert!(env.ws.undo(Path::new(MAP_FILE)));
    assert_eq!(env.text(MAP_FILE).unwrap(), src);
    {
        // Buildings step from each state's own level.
        let mut h = harness(&mut env, &mut insp, ThemeKind::Wartime);
        h.get_by_label("More: Infrastructure").click();
        h.run();
    }
    let text = env.text(MAP_FILE).unwrap();
    assert!(text.contains("infrastructure = 6"), "{text}");
    assert!(text.contains("infrastructure = 4"), "{text}");
    {
        let mut h = harness(&mut env, &mut insp, ThemeKind::Wartime);
        h.get_by_label_contains("Reset 2 states to game").click();
        h.run();
    }
    assert_eq!(env.text(MAP_FILE).unwrap().trim(), "");
}

#[test]
fn victory_points_by_name_and_added_from_the_map() {
    let mut env = SetupEnv::new(Selection::State(6), &[]);
    let mut insp = Inspector::new();
    {
        let mut h = harness(&mut env, &mut insp, ThemeKind::Wartime);
        // The victory point's name, not `Province 1`.
        h.get_by_label("Ghent");
        assert!(h.query_by_label("Province 1").is_none());
        h.get_by_label("Add victory point").click();
        h.run();
    }
    let req = env.picks.pop().expect("a map pick");
    assert_eq!(req.kind, march_studio_ui::PickKind::Province);
    assert_eq!(req.constraint.as_deref(), Some("state == 6"));
    let ops = (req.on_pick)(&Picked::Province(2));
    env.ws.apply_all(ops).unwrap();
    let text = env.text(MAP_FILE).unwrap();
    assert!(text.contains("Province(2) = 1"), "{text}");
    // The new one is listed with its value to set (no name: its id).
    let h = harness(&mut env, &mut insp, ThemeKind::Wartime);
    h.get_by_label_contains("Province 2 (changed");
}

#[test]
#[ignore = "writes screenshots: cargo test -p march-studio-inspector --test state_card -- --ignored"]
fn state_card_screens() {
    let src = "setup State(6) {\n    owner = HOL\n    cores += [HOL]\n    buildings { infrastructure = 6 }\n}\n";
    let out = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/studio-screens/map-setup");
    std::fs::create_dir_all(&out).unwrap();
    for (theme, name) in [(ThemeKind::Wartime, "wartime"), (ThemeKind::Slate, "slate")] {
        for (sel, what) in [
            (Selection::State(6), "card"),
            (Selection::States(vec![6, 34]), "card-several"),
        ] {
            let mut env = SetupEnv::new(sel, &[(MAP_FILE, src)]);
            let mut insp = Inspector::new();
            let mut h = harness(&mut env, &mut insp, theme);
            h.run();
            let img = h.render().expect("render");
            img.save(out.join(format!("{what}-{name}.png"))).unwrap();
        }
    }
}
