//! "Fired by": where an event is used, from a project checked by the real
//! driver (same path as `march build`), with the HOI4 pack in degraded mode.

use march_build::project::{LoadOptions, Project};
use march_build::variant::{VariantSpec, resolve_variant};
use march_driver::check_project;
use march_edit::DeclPath;
use march_gamepack::GameData;
use march_hoi4::Hoi4Pack;
use march_studio_event::fired_by::{FiredBy, fired_by};
use std::fs;
use std::path::{Path, PathBuf};

const MOD_TOML: &str = "[mod]\nname = \"Widgets\"\nid = \"widgets\"\nversion = \"1.0.0\"\ngame = \"hoi4\"\ngame_version = \"1.20.*\"\n";

const EVENTS: &str = r#"pub event Target for Country {
    title = "Target"
    option "Ok" {
        politicalPower += 1
    }
}

event Caller for Country {
    title = "Caller"
    option "Go" {
        fire(Target, delay: 3 days)
    }
}

event Lonely for Country {
    title = "Nobody fires me"
}
"#;

const TREE: &str = r#"import events

focusTree Main for BEL {
    focus Start {
        name = "Start"
        reward {
            fire(events.Target)
        }
    }
}
"#;

fn checked(root: &Path) -> march_sema::CheckOutput {
    for (rel, text) in [
        ("mod.toml", MOD_TOML),
        ("src/events.march", EVENTS),
        ("src/tree/main.march", TREE),
    ] {
        let p = root.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, text).unwrap();
    }
    let pack = Hoi4Pack::bundled().unwrap();
    let (mut project, _) = Project::load(
        root,
        &LoadOptions {
            offline: true,
            ..Default::default()
        },
    )
    .unwrap();
    project.register_pack_lib(&pack);
    let variant = resolve_variant(&project.manifest, &VariantSpec::Default, false).unwrap();
    let checked = check_project(
        &project,
        &variant,
        &pack,
        GameData::default(),
        &Default::default(),
    );
    assert!(!checked.has_errors(), "{:?}", checked.all_diagnostics());
    checked.output
}

fn event(name: &str) -> DeclPath {
    DeclPath {
        file: PathBuf::from("src/events.march"),
        segments: vec![("event".into(), name.into())],
    }
}

fn seg(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    pairs
        .iter()
        .map(|(k, n)| (k.to_string(), n.to_string()))
        .collect()
}

#[test]
fn fired_by_lists_options_and_focuses_that_fire_the_event() {
    let tmp = tempfile::tempdir().unwrap();
    let out = checked(tmp.path());
    let root = tmp.path().to_owned();
    let source = move |p: &Path| fs::read_to_string(root.join(p)).ok();
    let list: Vec<FiredBy> = fired_by(&out, &event("Target"), &source);
    assert_eq!(list.len(), 2, "{list:?}");

    assert_eq!(list[0].file, PathBuf::from("src/events.march"));
    assert_eq!(list[0].line, 11);
    let caller = list[0].decl.as_ref().expect("enclosing declaration");
    assert_eq!(caller.file, PathBuf::from("src/events.march"));
    assert_eq!(
        caller.segments,
        seg(&[("event", "Caller"), ("option", "Go")])
    );
    assert!(list[0].label.contains("Caller"), "{}", list[0].label);

    assert_eq!(list[1].file, PathBuf::from("src/tree/main.march"));
    assert_eq!(list[1].line, 7);
    let focus = list[1].decl.as_ref().unwrap();
    assert_eq!(
        focus.segments,
        seg(&[("focusTree", "Main"), ("focus", "Start")])
    );
    assert!(list[1].label.contains("Start"), "{}", list[1].label);
}

#[test]
fn unused_event_is_fired_by_nothing() {
    let tmp = tempfile::tempdir().unwrap();
    let out = checked(tmp.path());
    let source = |_: &Path| None;
    assert!(fired_by(&out, &event("Lonely"), &source).is_empty());
    assert!(fired_by(&out, &event("Missing"), &source).is_empty());
}
