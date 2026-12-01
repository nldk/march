//! The compile stage over real projects with the HOI4 pack (degraded mode:
//! no game install).

use march_build::compiler::Compiler;
use march_build::project::{LoadOptions, Project};
use march_build::source::Origin;
use march_build::variant::{Variant, VariantSpec, resolve_variant};
use march_diagnostics::Severity;
use march_driver::{Driver, GameSource, module_path};
use march_gamepack::GamePack;
use march_hoi4::Hoi4Pack;
use std::fs;
use std::path::Path;

const MOD_TOML: &str = "[mod]\nname = \"Widgets\"\nid = \"widgets\"\nversion = \"1.0.0\"\ngame = \"hoi4\"\ngame_version = \"1.20.*\"\n";

fn write(root: &Path, rel: &str, text: &str) {
    let p = root.join(rel);
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, text).unwrap();
}

fn load(root: &Path, files: &[(&str, &str)], pack: &dyn GamePack) -> (Project, Variant) {
    write(root, "mod.toml", MOD_TOML);
    for (rel, text) in files {
        write(root, rel, text);
    }
    let (mut project, _) = Project::load(root, &LoadOptions::default()).unwrap();
    project.register_pack_lib(pack);
    let variant = resolve_variant(&project.manifest, &VariantSpec::Default, false).unwrap();
    (project, variant)
}

fn driver() -> Driver {
    Driver {
        game: GameSource::Install(None),
    }
}

const EVENT: &str = r#"event Hello for Country {
    title = "Hello"
    desc = "World"
    option "Fine" {
        politicalPower += 10
    }
}
"#;

fn errors(diags: &[march_diagnostics::Diagnostic]) -> Vec<String> {
    diags
        .iter()
        .filter(|d| d.severity == Severity::Error)
        .map(|d| format!("{} {}", d.code, d.message))
        .collect()
}

#[test]
fn module_path_from_relative_path() {
    assert_eq!(module_path("main.march"), "main");
    assert_eq!(module_path("events/belgium.march"), "events.belgium");
}

/// Code just inside the parser's nesting limit (`march_syntax::MAX_NESTING`)
/// gets through every stage on a test thread's small stack; deeper code is
/// E0109.
#[test]
fn nesting_at_the_limit_compiles_and_beyond_is_e0109() {
    let deep = |n: usize| {
        format!(
            "effect f() {{\n{}politicalPower += {}1{}\n{}}}\n{}",
            "if (true) {\n".repeat(n / 2),
            "(".repeat(n / 2),
            ")".repeat(n / 2),
            "}\n".repeat(n / 2),
            "event E for Country BEL {\n    title = \"T\"\n    option \"o\" { f() }\n}\n"
        )
    };
    let pack = Hoi4Pack::bundled().unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let (project, variant) = load(tmp.path(), &[("src/main.march", &deep(96))], &pack);
    let result = driver().compile(&project, &variant, &pack);
    assert!(
        errors(&result.diagnostics).is_empty(),
        "{:?}",
        result.diagnostics
    );
    let parens = format!(
        "const X = {}1{}\nconst Y = {}true\n{EVENT}",
        "(".repeat(98),
        ")".repeat(98),
        "!".repeat(98)
    );
    let tmp = tempfile::tempdir().unwrap();
    let (project, variant) = load(tmp.path(), &[("src/main.march", &parens)], &pack);
    let result = driver().compile(&project, &variant, &pack);
    assert!(
        errors(&result.diagnostics).is_empty(),
        "{:?}",
        result.diagnostics
    );
    let tmp = tempfile::tempdir().unwrap();
    let (project, variant) = load(tmp.path(), &[("src/main.march", &deep(400))], &pack);
    let result = driver().compile(&project, &variant, &pack);
    let errs = errors(&result.diagnostics);
    assert!(errs[0].starts_with("E0109"), "{errs:?}");
}

#[test]
fn builds_event_files_and_loc() {
    let tmp = tempfile::tempdir().unwrap();
    let pack = Hoi4Pack::bundled().unwrap();
    let (project, variant) = load(tmp.path(), &[("src/main.march", EVENT)], &pack);
    let result = driver().compile(&project, &variant, &pack);
    assert!(
        errors(&result.diagnostics).is_empty(),
        "{:?}",
        result.diagnostics
    );
    let paths: Vec<&str> = result.files.iter().map(|f| f.path.as_str()).collect();
    assert!(paths.contains(&"events/widgets_events.txt"), "{paths:?}");
    assert!(
        paths.contains(&"localisation/english/widgets_l_english.yml"),
        "{paths:?}"
    );
    let loc = result.loc.expect("default-language loc");
    assert_eq!(loc.language, "english");
    assert!(
        loc.entries
            .iter()
            .any(|(k, v)| k == "widgets.1.t" || v == "Hello"),
        "{loc:?}"
    );
    assert!(result.program.is_some());
    let ids = result.ids.expect("ids");
    assert!(ids.entries().count() >= 1);
    assert!(!result.source_map.entries.is_empty());
}

#[test]
fn module_paths_follow_folders() {
    let tmp = tempfile::tempdir().unwrap();
    let pack = Hoi4Pack::bundled().unwrap();
    let (project, variant) = load(
        tmp.path(),
        &[
            ("src/a/x.march", "pub const X = 1\n"),
            ("src/b/x.march", "pub const X = 2\n"),
            (
                "src/main.march",
                "import a.x\nimport b.x.{X}\nstatic assert(X == 2, \"b wins\")\n",
            ),
        ],
        &pack,
    );
    let result = driver().compile(&project, &variant, &pack);
    assert!(
        errors(&result.diagnostics).is_empty(),
        "{:?}",
        result.diagnostics
    );
}

#[test]
fn parse_and_check_errors_are_returned() {
    let tmp = tempfile::tempdir().unwrap();
    let pack = Hoi4Pack::bundled().unwrap();
    let (project, variant) = load(
        tmp.path(),
        &[
            (
                "src/a.march",
                "effect two() {\n    politicalPower += 1 stability += 1%\n}\n",
            ),
            (
                "src/b.march",
                "event U for Country {\n    title = \"U\"\n    option \"x\" { stability += 5 }\n}\n",
            ),
        ],
        &pack,
    );
    let result = driver().compile(&project, &variant, &pack);
    let codes: Vec<&str> = result.diagnostics.iter().map(|d| d.code).collect();
    assert!(codes.contains(&"E0103"), "{codes:?}");
    assert!(codes.contains(&"E0303"), "{codes:?}");
    assert!(result.files.is_empty());
    assert!(result.program.is_none());
}

#[test]
fn pack_lib_diagnostics_point_into_registered_files() {
    // A copy of the pack with a broken construct declaration.
    let tmp = tempfile::tempdir().unwrap();
    let pack_dir = tmp.path().join("pack");
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packs/hoi4");
    copy_dir(&src, &pack_dir);
    let lib = pack_dir.join("lib/event.march");
    let text = fs::read_to_string(&lib).unwrap();
    fs::write(&lib, format!("{text}\nconstruct broken {{\n")).unwrap();
    let pack = Hoi4Pack::from_dir(&pack_dir).unwrap();
    let proj = tmp.path().join("proj");
    let (project, variant) = load(&proj, &[("src/main.march", EVENT)], &pack);
    let result = driver().compile(&project, &variant, &pack);
    let d = result
        .diagnostics
        .iter()
        .find(|d| d.severity == Severity::Error)
        .expect("an error in the pack lib");
    let file = project
        .sources
        .get(d.primary.span.file)
        .expect("registered");
    assert!(matches!(file.origin, Origin::PackLib { .. }), "{d:?}");
    assert_eq!(file.display, "hoi4/lib/event.march");
}

#[test]
fn unreadable_game_install_is_degraded_mode_with_a_warning() {
    let tmp = tempfile::tempdir().unwrap();
    let pack = Hoi4Pack::bundled().unwrap();
    let (project, variant) = load(
        tmp.path(),
        &[(
            "src/main.march",
            "event B for Country BEL {\n    title = \"B\"\n    option \"x\" { politicalPower += 1 }\n}\n",
        )],
        &pack,
    );
    let not_an_install = tmp.path().join("nothing");
    fs::create_dir_all(&not_an_install).unwrap();
    let d = Driver {
        game: GameSource::Install(Some(not_an_install)),
    };
    let result = d.compile(&project, &variant, &pack);
    assert!(
        errors(&result.diagnostics).is_empty(),
        "{:?}",
        result.diagnostics
    );
    let codes: Vec<&str> = result.diagnostics.iter().map(|d| d.code).collect();
    assert!(codes.contains(&"W0903"), "{codes:?}");
    assert!(codes.contains(&"W0301"), "{codes:?}");
}

#[test]
fn runtime_arguments_are_read_in_the_callee_scope() {
    // The argument is set in the country and read in its capital state: it
    // must be a global variable, or the state would read 0.
    let tmp = tempfile::tempdir().unwrap();
    let pack = Hoi4Pack::bundled().unwrap();
    let src = "extend Country {\n    var r: Int = 0\n}\n\n@scriptedEffect\neffect grow(state: State, amount: Int) {\n    state.civilianFactories += amount\n}\n\nextend State {\n    effect boost(n: Int) {\n        this.civilianFactories += n\n    }\n}\n\nevent E for Country {\n    title = \"E\"\n    option \"o\" {\n        r += 2\n        grow(capital, r)\n        capital.boost(r)\n    }\n}\n";
    let (project, variant) = load(tmp.path(), &[("src/main.march", src)], &pack);
    let result = driver().compile(&project, &variant, &pack);
    assert!(
        errors(&result.diagnostics).is_empty(),
        "{:?}",
        result.diagnostics
    );
    let text = |path: &str| {
        let f = result.files.iter().find(|f| f.path == path).unwrap();
        String::from_utf8(f.bytes.clone()).unwrap()
    };
    let events = text("events/widgets_events.txt");
    assert!(
        events.contains("set_temp_variable = {\n\t\t\twidgets__grow_amount = var:widgets__r"),
        "{events}"
    );
    assert!(
        events.contains("capital_scope = {\n\t\t\tadd_building_construction = {\n\t\t\t\tlevel = var:widgets__State_boost_n"),
        "{events}"
    );
    let effects = text("common/scripted_effects/widgets_effects.txt");
    assert!(
        effects.contains("level = var:widgets__grow_amount"),
        "{effects}"
    );
}

fn copy_dir(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for e in fs::read_dir(from).unwrap() {
        let p = e.unwrap().path();
        let dest = to.join(p.file_name().unwrap());
        if p.is_dir() {
            copy_dir(&p, &dest);
        } else {
            fs::copy(&p, &dest).unwrap();
        }
    }
}

/// The editor's check reports what `march check` reports about the
/// program (lints), on top of what `check_project` finds.
#[test]
fn check_project_full_adds_lints() {
    let tmp = tempfile::tempdir().unwrap();
    let pack = Hoi4Pack::bundled().unwrap();
    let (project, variant) = load(tmp.path(), &[("src/main.march", EVENT)], &pack);
    let game = march_gamepack::GameData::default();
    let assets = march_build::compiler::BuiltAssets::default();
    let plain = march_driver::check_project(&project, &variant, &pack, game.clone(), &assets);
    let full = march_driver::check_project_full(&project, &variant, &pack, game, &assets);
    let codes = |c: &march_driver::Checked| -> Vec<&str> {
        c.all_diagnostics().iter().map(|d| d.code).collect()
    };
    assert!(!codes(&plain).contains(&"W1101"), "{:?}", codes(&plain));
    assert!(codes(&full).contains(&"W1101"), "{:?}", codes(&full));
    assert!(!full.has_errors());
}
