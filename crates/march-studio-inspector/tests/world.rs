//! Map selections in the Inspector: "Used in" from a checked sample
//! project (every use of a state or a country, labelled by the declaration
//! around it) and the read-only cards for a state, province and country.

mod common;

use common::FakeEnv;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use march_diagnostics::FileId;
use march_gamepack::{GameData, GameObject};
use march_map::{Country, Map, MapInput, ProvinceDef, ProvinceKind, Region, RgbImage, State};
use march_project::ids::IdRegistry;
use march_project::naming::NameOrigin;
use march_sema::{CheckInput, CheckOutput, SourceInput, Variant};
use march_studio_inspector::model::used_in::used_in;
use march_studio_inspector::{Inspector, InspectorEnv};
use march_studio_ui::{Selection, ThemeKind};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

const FILE: &str = "src/main.march";

const SRC: &str = r#"event Hello for Country {
    title = "Hello"
    option "Take Flanders" {
        State(6).civilianFactories += 1
        BEL.stability += 5%
    }
}

focusTree Belgium for BEL {
    focus Start {
        name = "Start"
        time = 70 days
        reward {
            Flanders.infrastructure += 1
        }
    }
}
"#;

fn game() -> GameData {
    let obj = |id: &str, name: &str, props: &[(&str, &str)]| GameObject {
        id: id.into(),
        name: name.into(),
        props: props
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect::<BTreeMap<_, _>>(),
    };
    let mut objects = BTreeMap::new();
    objects.insert(
        "Country".to_string(),
        vec![obj("BEL", "Belgium", &[]), obj("HOL", "Netherlands", &[])],
    );
    objects.insert(
        "State".to_string(),
        vec![
            obj(
                "6",
                "Flanders",
                &[
                    ("owner", "BEL"),
                    ("coastal", "yes"),
                    ("march_name", "Flanders"),
                ],
            ),
            obj("34", "Wallonia", &[("owner", "BEL"), ("coastal", "no")]),
        ],
    );
    GameData {
        version: Some("1.20".into()),
        objects,
    }
}

fn check(text: &str) -> CheckOutput {
    let pack = march_hoi4::Hoi4Pack::bundled().unwrap();
    let (ast, _) = march_syntax::parse(FileId(0), text);
    let (pack_lib, _) = march_sema::load_pack_lib(&pack, FileId(1));
    let input = CheckInput {
        mod_id: "m".into(),
        files: vec![SourceInput {
            path: FILE.into(),
            module: "main".into(),
            file: FileId(0),
            source: text.into(),
            ast,
            origin: NameOrigin::Own,
        }],
        pack_lib,
        libraries: Vec::new(),
        variant: Variant::default(),
        game: game(),
        ids: IdRegistry::default(),
        icons: Vec::new(),
    };
    march_sema::check(&input, &pack)
}

#[test]
fn used_in_lists_every_use_with_its_declaration() {
    let out = check(SRC);
    let errors: Vec<_> = out
        .diagnostics
        .iter()
        .filter(|d| d.severity == march_diagnostics::Severity::Error)
        .collect();
    assert!(errors.is_empty(), "{errors:#?}");
    let own = |p: &Path| p == Path::new(FILE);
    let source = |p: &Path| (p == Path::new(FILE)).then(|| SRC.to_owned());

    let flanders = used_in(&out, "State", "6", &own, &source);
    let labels: Vec<(&str, u32)> = flanders
        .iter()
        .map(|u| (u.label.as_str(), u.line))
        .collect();
    assert_eq!(
        labels,
        [("option in event Hello", 4), ("focus Start", 14)],
        "{flanders:#?}"
    );
    assert_eq!(flanders[1].snippet, "Flanders.infrastructure += 1");
    assert_eq!(&SRC[flanders[1].offset as usize..][..8], "Flanders");

    let bel = used_in(&out, "Country", "BEL", &own, &source);
    let lines: Vec<u32> = bel.iter().map(|u| u.line).collect();
    assert_eq!(lines, [5, 9], "{bel:#?}");
    assert_eq!(bel[1].label, "focusTree Belgium");

    assert!(used_in(&out, "State", "34", &own, &source).is_empty());
    // Uses outside the project's own files are left out.
    assert!(used_in(&out, "State", "6", &|_| false, &source).is_empty());
}

// ---- cards ------------------------------------------------------------------

/// Flanders (state 6: provinces 1 and 2), Wallonia (34: province 3) and
/// the sea (4), on a 4×2 map.
fn map() -> Arc<Map> {
    let colors = [[10, 0, 0], [20, 0, 0], [30, 0, 0], [0, 0, 90]];
    let def = |id: u32, kind: ProvinceKind, terrain: &str| ProvinceDef {
        id,
        color: colors[id as usize - 1],
        kind,
        coastal: None,
        terrain: terrain.into(),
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
    flanders.buildings.insert("industrial_complex".into(), 4);
    flanders.buildings.insert("infrastructure".into(), 5);
    flanders.resources.insert("steel".into(), 2.0);
    let wallonia = State {
        id: 34,
        key: "STATE_34".into(),
        name: "Wallonia".into(),
        provinces: vec![3],
        owner: Some("BEL".into()),
        controller: Some("GER".into()),
        cores: vec!["BEL".into()],
        claims: vec!["GER".into()],
        ..State::default()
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
            def(1, ProvinceKind::Land, "urban"),
            def(2, ProvinceKind::Land, "plains"),
            def(3, ProvinceKind::Land, "hills"),
            def(4, ProvinceKind::Sea, "ocean"),
        ],
        states: vec![flanders, wallonia],
        countries: vec![
            Country {
                tag: "BEL".into(),
                name: "Belgium".into(),
                color: [190, 160, 40],
                capital: Some(6),
            },
            Country {
                tag: "GER".into(),
                name: "German Reich".into(),
                color: [80, 80, 80],
                capital: None,
            },
        ],
        regions: vec![Region {
            id: 1,
            key: "R".into(),
            name: "Low Countries".into(),
            provinces: vec![1, 2, 3, 4],
        }],
        continents: vec!["europe".into()],
        ..MapInput::default()
    }))
}

/// [`FakeEnv`] with the whole selection and a check output.
struct WorldEnv {
    inner: FakeEnv,
    selected: Selection,
    check: Option<Arc<CheckOutput>>,
}

impl InspectorEnv for WorldEnv {
    fn text(&self, file: &Path) -> Option<String> {
        self.inner.text(file)
    }
    fn data(&self) -> &march_gamepack::data::PackData {
        self.inner.data()
    }
    fn schemas(&self) -> Arc<march_studio_inspector::model::source::Schemas> {
        self.inner.schemas()
    }
    fn read_only(&self, decl: &march_edit::DeclPath) -> Option<String> {
        self.inner.read_only(decl)
    }
    fn refs_of_kind(&self, kind: &str) -> Vec<String> {
        self.inner.refs_of_kind(kind)
    }
    fn apply(&mut self, op: march_edit::EditOp) -> Result<(), march_edit::EditError> {
        self.inner.apply(op)
    }
    fn selection(&self) -> Option<march_edit::DeclPath> {
        match &self.selected {
            Selection::Decl(d) => Some(d.clone()),
            _ => None,
        }
    }
    fn select(&mut self, decl: march_edit::DeclPath) {
        self.selected = Selection::Decl(decl);
    }
    fn sprite(&mut self, ctx: &egui::Context, name: &str) -> Option<egui::TextureHandle> {
        self.inner.sprite(ctx, name)
    }
    fn error(&mut self, msg: String) {
        self.inner.error(msg);
    }
    fn diagnostics(&self, file: &Path) -> Vec<march_diagnostics::Diagnostic> {
        self.inner.diagnostics(file)
    }
    fn selected(&self) -> Selection {
        self.selected.clone()
    }
    fn select_any(&mut self, selection: Selection) {
        self.selected = selection;
    }
    fn check_output(&self) -> Option<Arc<CheckOutput>> {
        self.check.clone()
    }
}

fn world_env(selected: Selection) -> WorldEnv {
    WorldEnv {
        inner: FakeEnv::new(FILE, SRC),
        selected,
        check: Some(Arc::new(check(SRC))),
    }
}

fn harness<'a>(
    env: &'a mut WorldEnv,
    insp: &'a mut Inspector,
    map: Option<Arc<Map>>,
    theme: ThemeKind,
) -> Harness<'a> {
    let mut h = Harness::builder()
        .with_accessibility_check(false)
        .with_size(egui::vec2(420.0, 760.0))
        .with_context_setup(march_studio_ui::install_fonts)
        .build_ui(move |ui| {
            march_studio_ui::Theme::get(theme).apply(ui.ctx());
            march_studio_ui::shared::set_map(ui.ctx(), map.clone());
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
fn state_card_shows_the_state_and_navigates() {
    let mut env = world_env(Selection::State(6));
    let mut insp = Inspector::new();
    let ctx;
    {
        let mut h = harness(&mut env, &mut insp, Some(map()), ThemeKind::Wartime);
        h.get_by_label("Flanders");
        h.get_by_label("Owned by Belgium");
        h.get_by_label("1,653,480");
        h.get_by_label("Large city");
        h.get_by_label("Low Countries");
        h.get_by_label("Industrial complex");
        h.get_by_label("Steel");
        // Used in: the option and the focus.
        h.get_by_label("option in event Hello");
        h.get_by_label("Show focus Start at line 14").click();
        h.run();
        ctx = h.ctx.clone();
    }
    assert_eq!(
        march_studio_ui::shared::take_go_to(&ctx),
        Some((
            PathBuf::from(FILE),
            SRC.find("Flanders.infra").unwrap() as u32
        ))
    );
    {
        let mut h = harness(&mut env, &mut insp, Some(map()), ThemeKind::Wartime);
        // Owner and core.
        assert_eq!(h.get_all_by_label("Select Belgium (BEL)").count(), 2);
        h.get_all_by_label("Select Belgium (BEL)")
            .next()
            .unwrap()
            .click();
        h.run();
    }
    assert_eq!(env.selected, Selection::Country("BEL".into()));
}

#[test]
fn province_and_country_cards() {
    let mut env = world_env(Selection::Province(3));
    let mut insp = Inspector::new();
    {
        let mut h = harness(&mut env, &mut insp, Some(map()), ThemeKind::Slate);
        h.get_by_label("Wallonia · 3");
        h.get_by_label("Hills");
        h.get_by_label("Select state 34 (Wallonia)").click();
        h.run();
    }
    assert_eq!(env.selected, Selection::State(34));
    {
        let h = harness(&mut env, &mut insp, Some(map()), ThemeKind::Slate);
        // Controlled by Germany, claimed by Germany.
        assert_eq!(h.get_all_by_label("Select German Reich (GER)").count(), 2);
    }
    env.selected = Selection::Country("BEL".into());
    {
        let mut h = harness(&mut env, &mut insp, Some(map()), ThemeKind::Slate);
        h.get_by_label("2 states");
        h.get_by_label("#bea028");
        h.get_by_label("Show focusTree Belgium at line 9");
        h.get_by_label("Show option in event Hello at line 5");
        // The capital is a state link (and so is each state of the list).
        assert_eq!(h.get_all_by_label("Select state 6 (Flanders)").count(), 2);
        h.get_all_by_label("Select state 6 (Flanders)")
            .next()
            .unwrap()
            .click();
        h.run();
    }
    assert_eq!(env.selected, Selection::State(6));
}

#[test]
fn card_without_map_explains_and_still_lists_uses() {
    let mut env = world_env(Selection::State(6));
    let mut insp = Inspector::new();
    {
        let h = harness(&mut env, &mut insp, None, ThemeKind::Wartime);
        h.get_by_label_contains("The map is not loaded");
        h.get_by_label("option in event Hello");
    }
    env.check = None;
    let h = harness(&mut env, &mut insp, None, ThemeKind::Wartime);
    h.get_by_label("Waiting for the check…");
}
