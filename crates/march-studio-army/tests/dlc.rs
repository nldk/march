//! "Edit the army" when the game's army needs DLC the project doesn't
//! require (spec §2, one setup for every player): the Army tab's notice
//! and its two actions, in the Studio's own host (`StudioCtx`) over a real
//! workspace, live check and build. The install is a small hand-written
//! fixture shaped like the game's; `real_install_bel_army_has_no_errors`
//! uses the installed game (ignored).

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use march_build::build::{BuildMode, CheckEnv, build_checked};
use march_build::project::{LoadOptions, Project};
use march_build::variant::{VariantSpec, resolve_variant};
use march_diagnostics::Severity;
use march_driver::{Driver, GameSource};
use march_edit::{DeclPath, Workspace};
use march_gamepack::GamePack;
use march_gamepack::start::{Date, DlcSet};
use march_hoi4::Hoi4Pack;
use march_studio_army::ArmyView;
use march_studio_ui::{
    MapHighlight, Picker, Selection, SpriteCache, StudioCtx, Theme, ThemeKind, Toasts,
};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

const FILE: &str = "src/setup.march";
const MOD_TOML: &str = "[mod]\nname = \"Belgium Rework\"\nid = \"belgium_rework\"\nversion = \"0.1.0\"\ngame = \"hoi4\"\ngame_version = \"1.20.*\"\n";

/// Belgium's history: the land OOB by DLC (`_lar` with an armoured car
/// only La Resistance unlocks), the air OOB by By Blood Alone (airframes).
const BEL: &str = "capital = 6\n\
IF = {\n\tlimit = { has_dlc = \"Gotterdammerung\" has_dlc = \"La Resistance\" }\n\tset_oob = \"BEL_WW_1936_lar\"\n\
\tELSE_IF = {\n\t\tlimit = { has_dlc = \"Gotterdammerung\" NOT = { has_dlc = \"La Resistance\" } }\n\t\tset_oob = \"BEL_WW_1936\"\n\t}\n\
\tELSE_IF = {\n\t\tlimit = { NOT = { has_dlc = \"Gotterdammerung\" } }\n\t\tset_oob = \"BEL_1936\"\n\t}\n}\n\
if = {\n\tlimit = { has_dlc = \"By Blood Alone\" }\n\tset_air_oob = \"BEL_1936_air_bba\"\n\
\telse = {\n\t\tset_air_oob = \"BEL_1936_air_legacy\"\n\t}\n}\n\
set_research_slots = 3\n";

const INFANTRY: &str = "division_template = {\n\tname = \"Division d'Infanterie\"\n\
\tregiments = {\n\t\tinfantry = { x = 0 y = 0 }\n\t\tinfantry = { x = 0 y = 1 }\n\t}\n}\n";

fn write(root: &Path, rel: &str, text: &str) {
    let p = root.join(rel);
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, text).unwrap();
}

fn install(root: &Path) -> PathBuf {
    let dir = root.join("game");
    let lar = format!(
        "{INFANTRY}division_template = {{\n\tname = \"Cavalerie\"\n\tregiments = {{\n\t\tarmored_car = {{ x = 0 y = 0 }}\n\t}}\n}}\n\
         units = {{\n\tdivision = {{ name = \"1e Infanterie\" location = 6446 division_template = \"Division d'Infanterie\" }}\n\
         \tdivision = {{ name = \"1e Cavalerie\" location = 516 division_template = \"Cavalerie\" }}\n}}\n"
    );
    let plain = format!(
        "{INFANTRY}units = {{\n\tdivision = {{ name = \"1e Infanterie\" location = 6446 division_template = \"Division d'Infanterie\" }}\n}}\n"
    );
    for (rel, text) in [
        ("launcher-settings.json", r#"{ "rawVersion": "1.20.0.0" }"#),
        (
            "common/country_tags/00_countries.txt",
            "BEL = \"countries/Belgium.txt\"\n",
        ),
        (
            "history/states/6-Brabant.txt",
            "state = { id = 6 name = \"STATE_6\" history = { owner = BEL } provinces = { 516 6446 } }\n",
        ),
        (
            "map/definition.csv",
            "0;0;0;0;land;false;unknown;0\n516;1;2;3;land;true;urban;1\n6446;4;5;6;land;false;plains;1\n",
        ),
        ("map/continent.txt", "continents = {\n\teurope\n}\n"),
        (
            "common/units/infantry.txt",
            "sub_units = {\n\tinfantry = { group = infantry combat_width = 2 }\n\tarmored_car = { group = mobile }\n}\n",
        ),
        (
            "common/units/equipment/planes.txt",
            "equipments = {\n\tfighter_equipment_0 = { }\n\tsmall_plane_airframe_0 = { }\n}\n",
        ),
        (
            "common/technologies/infantry.txt",
            "technologies = {\n\tarmored_car1 = {\n\t\tenable_subunits = { armored_car }\n\
             \t\tallow_branch = { has_dlc = \"La Resistance\" }\n\t}\n}\n",
        ),
        ("history/countries/BEL - Belgium.txt", BEL),
        ("history/units/BEL_WW_1936_lar.txt", &lar),
        ("history/units/BEL_WW_1936.txt", &plain),
        ("history/units/BEL_1936.txt", &plain),
        (
            "history/units/BEL_1936_air_bba.txt",
            "air_wings = {\n\t6 = {\n\t\tsmall_plane_airframe_0 = { owner = \"BEL\" amount = 43 version_name = \"Hawker Fury\" }\n\t}\n}\n",
        ),
        (
            "history/units/BEL_1936_air_legacy.txt",
            "air_wings = {\n\t6 = {\n\t\tfighter_equipment_0 = { owner = \"BEL\" amount = 24 }\n\t}\n}\n",
        ),
        (
            "dlc_metadata/dlc_info/00_dlc_info.txt",
            "dlcs = {\n\tdlc022 = { name = \"Gotterdammerung\" }\n\tdlc023 = { name = \"La Resistance\" }\n\
             \tdlc024 = { name = \"By Blood Alone\" }\n}\n",
        ),
    ] {
        write(&dir, rel, text);
    }
    dir
}

fn project(root: &Path) -> PathBuf {
    let dir = root.join("project");
    write(&dir, "mod.toml", MOD_TOML);
    write(&dir, FILE, "setup BEL {\n    stability = 65%\n}\n");
    dir
}

/// The Studio's pieces the Army tab's host (`StudioCtx`) borrows.
struct Studio {
    view: ArmyView,
    ws: Workspace,
    selection: Selection,
    theme: Theme,
    sprites: SpriteCache,
    toasts: Toasts,
    picker: Picker,
    highlight: MapHighlight,
    /// The texts last sent to the checker.
    checked: String,
}

impl Studio {
    fn ui(&mut self, ui: &mut egui::Ui) {
        let mut cx = StudioCtx {
            ws: &mut self.ws,
            selection: &mut self.selection,
            theme: &self.theme,
            sprites: &mut self.sprites,
            toasts: &mut self.toasts,
            picker: &mut self.picker,
            highlight: &mut self.highlight,
        };
        egui::ScrollArea::vertical().show(ui, |ui| self.view.ui(ui, &mut cx));
        // The live check, as the Studio runs it after each change.
        let texts = self.text();
        if texts != self.checked {
            self.checked = texts;
            self.ws.request_check();
        }
    }

    fn text(&self) -> String {
        self.ws.document(Path::new(FILE)).unwrap().text.clone()
    }

    fn errors(&self) -> Vec<String> {
        self.ws
            .latest_check()
            .map(|c| {
                c.diagnostics
                    .iter()
                    .filter(|(_, d)| d.severity == Severity::Error)
                    .map(|(f, d)| format!("{} {}: {}", f.display(), d.code, d.message))
                    .collect()
            })
            .unwrap_or_default()
    }
}

fn harness(root: &Path, install: &Path) -> Harness<'static, Studio> {
    let mut ws = Workspace::open(root, Arc::new(Hoi4Pack::bundled().unwrap())).unwrap();
    ws.set_game_source(GameSource::Install(Some(install.to_owned())));
    ws.set_pack_cache(Some(root.join("cache")));
    let studio = Studio {
        view: ArmyView::new(DeclPath {
            file: PathBuf::from(FILE),
            segments: vec![("setup".into(), "BEL".into())],
        }),
        ws,
        selection: Selection::None,
        theme: Theme::get(ThemeKind::Wartime),
        sprites: SpriteCache::new(Some(install.to_owned()), root.to_owned()),
        toasts: Toasts::default(),
        picker: Picker::default(),
        highlight: MapHighlight::default(),
        checked: String::new(),
    };
    let mut h = Harness::builder()
        .with_size(egui::vec2(1400.0, 1000.0))
        .with_context_setup(|ctx| {
            march_studio_ui::install_fonts(ctx);
            Theme::get(ThemeKind::Wartime).apply(ctx);
        })
        .build_ui_state(|ui, s: &mut Studio| s.ui(ui), studio);
    h.run_steps(3);
    h
}

/// Steps until the live check has caught up with the texts and mod.toml.
fn settle(h: &mut Harness<'_, Studio>, secs: u64) {
    let start = Instant::now();
    loop {
        h.run_steps(2);
        if h.state().ws.check_is_current() && h.state().checked == h.state().text() {
            break;
        }
        assert!(
            start.elapsed() < Duration::from_secs(secs),
            "check timed out"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    h.run_steps(3);
}

fn has(h: &Harness<'_, Studio>, text: &str) -> bool {
    h.query_by_label_contains(text).is_some()
}

/// "Edit the army" on the game's all-DLC army: E1342 for both DLC, shown
/// as one notice.
fn edit_the_army(h: &mut Harness<'_, Studio>, secs: u64) -> Vec<String> {
    settle(h, secs);
    h.query_by_label_contains("Edit the army").unwrap().click();
    h.run_steps(3);
    assert!(h.state().text().contains("army {"));
    settle(h, secs);
    h.state().errors()
}

#[test]
fn require_dlc_action_clears_e1342() {
    let tmp = tempfile::tempdir().unwrap();
    let game = install(tmp.path());
    let root = project(tmp.path());
    let mut h = harness(&root, &game);
    let errors = edit_the_army(&mut h, 60);
    assert!(
        errors
            .iter()
            .any(|e| e.contains("E1342") && e.contains("La Resistance"))
            && errors
                .iter()
                .any(|e| e.contains("E1342") && e.contains("By Blood Alone")),
        "{errors:#?}"
    );
    assert!(has(
        &h,
        "This army uses units from La Resistance and By Blood Alone."
    ));
    h.get_by_label_contains("Require these DLC").click();
    h.run_steps(2);
    let toml = fs::read_to_string(root.join("mod.toml")).unwrap();
    assert!(
        toml.ends_with("requires_dlc = [\"La Resistance\", \"By Blood Alone\"]\n"),
        "{toml}"
    );
    assert!(toml.starts_with(MOD_TOML), "the rest is kept: {toml}");
    settle(&mut h, 60);
    assert_eq!(h.state().errors(), Vec::<String>::new());
    assert!(!has(&h, "This army uses units from"));
    assert!(
        h.state()
            .toasts
            .messages()
            .any(|t| t.contains("requires_dlc")),
        "the user is told mod.toml changed"
    );
}

#[test]
fn keep_army_without_dlc_builds_both() {
    let tmp = tempfile::tempdir().unwrap();
    let game = install(tmp.path());
    let root = project(tmp.path());
    let mut h = harness(&root, &game);
    edit_the_army(&mut h, 60);
    assert!(has(&h, "This army uses units from"));
    h.get_by_label_contains("Also keep an army for players without them")
        .click();
    h.run_steps(2);
    let text = h.state().text();
    assert!(
        text.contains(
            "    withDlc \"La Resistance\" {\n        withDlc \"By Blood Alone\" {\n            army {\n"
        ),
        "{text}"
    );
    let (base, dlc) = text.split_once("withDlc").unwrap();
    assert!(
        !base.contains("armored_car") && !base.contains("airframe"),
        "{text}"
    );
    assert!(
        base.contains("fighter_equipment_0"),
        "the legacy air wing: {text}"
    );
    assert!(dlc.contains("armored_car") && dlc.contains("small_plane_airframe_0"));
    assert_eq!(h.state().ws.required_dlc(), Vec::<String>::new());
    settle(&mut h, 60);
    assert_eq!(h.state().errors(), Vec::<String>::new());
    assert!(!has(&h, "This army uses units from"));
    // One undo step puts the all-DLC army back.
    assert!(h.state_mut().ws.undo(Path::new(FILE)));
    assert!(!h.state().text().contains("withDlc"));
    assert!(h.state_mut().ws.redo(Path::new(FILE)));

    // The build writes both armies and loads each for its players.
    h.state_mut().ws.save_all().unwrap();
    let pack = Hoi4Pack::bundled().unwrap();
    let (mut p, _) = Project::load(&root, &LoadOptions::default()).unwrap();
    p.register_pack_lib(&pack);
    let variant = resolve_variant(&p.manifest, &VariantSpec::Default, false).unwrap();
    let driver = Driver {
        game: GameSource::Install(Some(game.clone())),
    };
    let env = CheckEnv {
        game_install: Some(game.clone()),
        ..CheckEnv::default()
    };
    let r = build_checked(&p, &variant, &pack, &driver, BuildMode::Write, &env).unwrap();
    let errors: Vec<String> = r
        .diagnostics
        .iter()
        .filter(|d| d.severity == Severity::Error)
        .map(|d| format!("{} {}", d.code, d.message))
        .collect();
    assert_eq!(errors, Vec::<String>::new());
    let units = r.mod_dir.join("history/units");
    for f in [
        "belgium_rework_BEL.txt",
        "belgium_rework_BEL_air.txt",
        "belgium_rework_BEL_la_resistance_by_blood_alone.txt",
        "belgium_rework_BEL_la_resistance_by_blood_alone_air.txt",
    ] {
        assert!(
            units.join(f).is_file(),
            "{f}: {:?}",
            fs::read_dir(&units).map(|d| d.count())
        );
    }
    let country =
        fs::read_to_string(r.mod_dir.join("history/countries/BEL - Belgium.txt")).unwrap();
    let nodes = march_pdx::reader::read_script(&country, march_diagnostics::FileId(0)).0;
    let oobs = |dlc: &[&str]| {
        let set = DlcSet::all(&dlc.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        march_hoi4::army::registered_oobs(&nodes, Date(1936, 1, 1), &set)
    };
    let all = ["Gotterdammerung", "La Resistance", "By Blood Alone"];
    assert_eq!(
        oobs(&all),
        (
            Some("belgium_rework_BEL_la_resistance_by_blood_alone".into()),
            Some("belgium_rework_BEL_la_resistance_by_blood_alone_air".into())
        )
    );
    for some in [&all[..2], &[all[0], all[2]][..], &[]] {
        assert_eq!(
            oobs(some),
            (
                Some("belgium_rework_BEL".into()),
                Some("belgium_rework_BEL_air".into())
            ),
            "{some:?}"
        );
    }
}

/// With the installed game: Belgium's army imported, then each action —
/// no errors left after either.
#[test]
#[ignore = "needs the installed game"]
fn real_install_bel_army_has_no_errors() {
    let Some(game) = Hoi4Pack::bundled().unwrap().detect_install() else {
        return;
    };
    for action in [
        "Require these DLC",
        "Also keep an army for players without them",
    ] {
        let tmp = tempfile::tempdir().unwrap();
        let root = project(tmp.path());
        let mut h = harness(&root, &game);
        let errors = edit_the_army(&mut h, 600);
        assert!(
            errors.iter().all(|e| e.contains("E1342")),
            "only the DLC findings: {errors:#?}"
        );
        assert!(!errors.is_empty(), "the all-DLC army needs DLC");
        assert!(has(&h, "This army uses units from"));
        h.get_by_label_contains(action).click();
        h.run_steps(2);
        settle(&mut h, 600);
        assert_eq!(h.state().errors(), Vec::<String>::new(), "after {action}");
        assert!(!has(&h, "This army uses units from"), "after {action}");
    }
}

fn copy_dir(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for e in fs::read_dir(from).unwrap() {
        let e = e.unwrap();
        let name = e.file_name();
        if name == "target" {
            continue;
        }
        if e.path().is_dir() {
            copy_dir(&e.path(), &to.join(&name));
        } else {
            fs::copy(e.path(), to.join(&name)).unwrap();
        }
    }
}

/// The game's file as the writer prints it (the build's formatting).
fn normalised(text: &str) -> String {
    let (nodes, _) = march_pdx::reader::read_script_verbatim(
        text.trim_start_matches('\u{feff}'),
        march_diagnostics::FileId(0),
    );
    march_pdx::write_script(&nodes)
}

/// The lines the build changed in `rel` against the game's own file:
/// (`-` removed, `+` added), header comments left out.
fn changes(install: &Path, out: &Path, rel: &str) -> Vec<String> {
    let game = normalised(&fs::read_to_string(install.join(rel)).unwrap());
    let ours: String = fs::read_to_string(out.join(rel))
        .unwrap_or_else(|_| panic!("no {rel} in the output"))
        .trim_start_matches('\u{feff}')
        .lines()
        .filter(|l| !l.starts_with("# Patched by MARCH") && !l.starts_with("# Rebuild after"))
        .map(|l| format!("{l}\n"))
        .collect();
    similar::TextDiff::from_lines(&game, &ours)
        .iter_all_changes()
        .filter_map(|c| {
            let sign = match c.tag() {
                similar::ChangeTag::Delete => '-',
                similar::ChangeTag::Insert => '+',
                similar::ChangeTag::Equal => return None,
            };
            let line = c.value().trim();
            (!line.is_empty()).then(|| format!("{sign} {line}"))
        })
        .collect()
}

/// The setup the end-to-end check adds to the showcase (the army comes
/// from "Edit the army" in the Studio).
const SHOWCASE_SETUP: &str = r#"import spirits.{RecoveryPlanSpirit}

setup BEL {
    stability = 65%
    politics {
        popularity { democratic = 70%; fascism = 10%; communism = 5%; neutrality = 15% }
    }
    spirits += [RecoveryPlanSpirit]
    diplomacy { guarantee += [LUX] }
    at 1939.1.1 { warSupport = 40% }
}

setup State(6) {
    owner = HOL
    cores += [HOL]
}
"#;

/// Part 4's integration check (plan "Integration"): the showcase with a
/// Belgium setup, Flanders given to the Netherlands and Belgium's army
/// edited in the Studio ("Edit the army", then "Also keep an army for
/// players without them"), built against the installed game. The built
/// history files are the game's files except exactly those changes.
#[test]
#[ignore = "needs the installed game; builds the showcase"]
fn showcase_setup_output_matches_game_except_changes() {
    let Some(game) = Hoi4Pack::bundled().unwrap().detect_install() else {
        return;
    };
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("showcase");
    copy_dir(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../showcase"),
        &root,
    );
    write(&root, FILE, SHOWCASE_SETUP);
    let mut h = harness(&root, &game);
    let errors = edit_the_army(&mut h, 600);
    assert!(errors.iter().all(|e| e.contains("E1342")), "{errors:#?}");
    h.get_by_label_contains("Also keep an army for players without them")
        .click();
    h.run_steps(2);
    settle(&mut h, 600);
    assert_eq!(h.state().errors(), Vec::<String>::new());
    h.state_mut().ws.save_all().unwrap();
    let setup = h.state().text();
    if let Some(keep) = std::env::var_os("MARCH_SHOWCASE_SETUP_OUT") {
        fs::write(keep, &setup).unwrap();
    }
    drop(h);

    let pack = Hoi4Pack::bundled().unwrap();
    let (mut p, _) = Project::load(&root, &LoadOptions::default()).unwrap();
    p.register_pack_lib(&pack);
    let variant = resolve_variant(&p.manifest, &VariantSpec::Default, false).unwrap();
    let driver = Driver {
        game: GameSource::Install(Some(game.clone())),
    };
    let env = CheckEnv {
        game_install: Some(game.clone()),
        ..CheckEnv::default()
    };
    let r = build_checked(&p, &variant, &pack, &driver, BuildMode::Write, &env).unwrap();
    let findings: Vec<String> = r
        .diagnostics
        .iter()
        .map(|d| format!("{:?} {} {}", d.severity, d.code, d.message))
        .collect();
    eprintln!("findings:\n{}", findings.join("\n"));
    assert!(
        !r.diagnostics.iter().any(|d| d.severity == Severity::Error),
        "{findings:#?}"
    );

    // Belgium: every changed line is one of the setup's.
    let country = changes(&game, &r.mod_dir, "history/countries/BEL - Belgium.txt");
    eprintln!("BEL changes:\n{}", country.join("\n"));
    let expected = [
        // stability, 1936 and every DLC branch
        "- set_stability = ",
        "+ set_stability = 0.65",
        // popularity
        "- set_popularities = {",
        "+ set_popularities = {",
        "- democratic = ",
        "- fascism = ",
        "- communism = ",
        "- neutrality = ",
        "+ democratic = 70",
        "+ fascism = 10",
        "+ communism = 5",
        "+ neutrality = 15",
        "+ add_ideas = showcase_belgium_",
        "+ give_guarantee = LUX",
        // the army: the game's OOB registrations go, the mod's come
        "- set_oob = ",
        "- oob = ",
        "- set_air_oob = ",
        "+ set_oob = \"showcase_belgium_BEL",
        "+ set_air_oob = \"showcase_belgium_BEL",
        "+ if = {",
        "+ limit = {",
        "+ has_dlc = ",
        // the 1939 bookmark
        "+ 1939.1.1 = {",
        "+ set_war_support = 0.4",
        "+ }",
        "- }",
    ];
    let unexpected: Vec<&String> = country
        .iter()
        .filter(|l| !expected.iter().any(|e| l.starts_with(e)))
        .collect();
    assert!(unexpected.is_empty(), "unexpected changes: {unexpected:#?}");
    for must in [
        "+ set_stability = 0.65",
        "+ give_guarantee = LUX",
        "+ set_war_support = 0.4",
        "+ democratic = 70",
    ] {
        assert!(country.iter().any(|l| l.starts_with(must)), "{must}");
    }

    // The spirit added at start is one the mod's ideas define.
    let idea = country
        .iter()
        .find_map(|l| l.strip_prefix("+ add_ideas = "))
        .expect("the spirit is added")
        .to_owned();
    let ideas: String = fs::read_dir(r.mod_dir.join("common/ideas"))
        .unwrap()
        .map(|e| fs::read_to_string(e.unwrap().path()).unwrap())
        .collect();
    assert!(
        ideas.contains(&format!("\t{idea} = {{")),
        "`{idea}` is not an idea of the mod"
    );

    // Flanders: the owner and the core, nothing else.
    let state = fs::read_dir(game.join("history/states"))
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .find(|n| n.starts_with("6-"))
        .unwrap();
    let state = changes(&game, &r.mod_dir, &format!("history/states/{state}"));
    eprintln!("State 6 changes:\n{}", state.join("\n"));
    // The controller follows a new owner (spec §3).
    let expected = [
        "- owner = BEL",
        "+ owner = HOL",
        "+ add_core_of = HOL",
        "+ controller = HOL",
    ];
    let unexpected: Vec<&String> = state
        .iter()
        .filter(|l| !expected.iter().any(|e| l.starts_with(e)))
        .collect();
    assert!(unexpected.is_empty(), "unexpected changes: {unexpected:#?}");
    assert!(state.iter().any(|l| l == "+ owner = HOL"));
    assert!(state.iter().any(|l| l == "+ add_core_of = HOL"));

    // Both armies' OOB files.
    assert!(setup.contains("withDlc"), "{setup}");
    let units = r.mod_dir.join("history/units");
    let mut oobs: Vec<String> = fs::read_dir(&units)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    oobs.sort();
    eprintln!("OOB files: {oobs:?}");
    assert!(
        oobs.contains(&"showcase_belgium_BEL.txt".to_string()),
        "{oobs:?}"
    );
    assert!(
        oobs.contains(&"showcase_belgium_BEL_air.txt".to_string()),
        "{oobs:?}"
    );
    assert!(
        oobs.iter()
            .filter(|o| o.len() > "showcase_belgium_BEL_air.txt".len())
            .count()
            >= 1,
        "the DLC army's files: {oobs:?}"
    );
}
