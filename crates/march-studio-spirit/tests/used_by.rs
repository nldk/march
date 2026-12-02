//! "Used by": where a spirit is added, removed or checked, from a project
//! checked by the real driver (same path as `march build`), with the HOI4
//! pack in degraded mode.

use march_build::project::{LoadOptions, Project};
use march_build::variant::{VariantSpec, resolve_variant};
use march_driver::check_project;
use march_edit::DeclPath;
use march_gamepack::{GameData, GamePack};
use march_hoi4::Hoi4Pack;
use march_studio_spirit::used_by::{UseKind, used_by};
use std::fs;
use std::path::{Path, PathBuf};

const MOD_TOML: &str = "[mod]\nname = \"Widgets\"\nid = \"widgets\"\nversion = \"1.0.0\"\ngame = \"hoi4\"\ngame_version = \"1.20.*\"\n";

const SPIRITS: &str = r#"pub spirit WarEconomy for BEL {
    name = "War Economy"
    modifiers { stability = -5% }
}

pub spirit Peace {
    name = "Peace"
}

spirit Lonely {
    name = "Nobody uses me"
}
"#;

const TREE: &str = r#"import spirits

focusTree Main for BEL {
    focus Mobilise {
        name = "Mobilise"
        reward {
            addIdeas(spirits.WarEconomy)
        }
    }
}
"#;

const DECISIONS: &str = r#"import spirits

decisionCategory Politics for BEL {
    name = "Politics"
    decision Demobilise {
        name = "Demobilise"
        complete {
            swapIdeas(remove: spirits.WarEconomy, add: spirits.Peace)
        }
    }
}

event Review for Country BEL {
    title = "Review"
    option "Check" {
        if (hasIdea(spirits.WarEconomy)) {
            politicalPower += 1
        }
    }
}
"#;

fn checked(root: &Path) -> march_sema::CheckOutput {
    for (rel, text) in [
        ("mod.toml", MOD_TOML),
        ("src/spirits.march", SPIRITS),
        ("src/tree.march", TREE),
        ("src/decisions.march", DECISIONS),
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

fn spirit(name: &str) -> DeclPath {
    DeclPath {
        file: PathBuf::from("src/spirits.march"),
        segments: vec![("spirit".into(), name.into())],
    }
}

fn seg(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    pairs
        .iter()
        .map(|(k, n)| (k.to_string(), n.to_string()))
        .collect()
}

#[test]
fn used_by_lists_focuses_decisions_and_events_with_what_they_do() {
    let tmp = tempfile::tempdir().unwrap();
    let out = checked(tmp.path());
    let pack = Hoi4Pack::bundled().unwrap();
    let root = tmp.path().to_owned();
    let source = move |p: &Path| fs::read_to_string(root.join(p)).ok();
    let list = used_by(&out, pack.data(), &spirit("WarEconomy"), &source);
    type Row<'a> = (&'a str, Vec<(String, String)>, UseKind, Option<&'a str>);
    let got: Vec<Row> = list
        .iter()
        .map(|u| {
            (
                u.file.to_str().unwrap(),
                u.decl.clone().unwrap().segments,
                u.kind,
                u.call.as_deref(),
            )
        })
        .collect();
    assert_eq!(
        got,
        vec![
            (
                "src/decisions.march",
                seg(&[("decisionCategory", "Politics"), ("decision", "Demobilise")]),
                UseKind::Removes,
                Some("swapIdeas"),
            ),
            (
                "src/decisions.march",
                seg(&[("event", "Review"), ("option", "Check")]),
                UseKind::Checks,
                Some("hasIdea"),
            ),
            (
                "src/tree.march",
                seg(&[("focusTree", "Main"), ("focus", "Mobilise")]),
                UseKind::Adds,
                Some("addIdeas"),
            ),
        ]
    );
    assert_eq!(list[2].line, 7);
    assert_eq!(list[2].label, "focus Mobilise in focusTree Main");
    assert_eq!(list[1].label, "option Check in event Review");

    // The other side of the swap adds `Peace`.
    let peace = used_by(&out, pack.data(), &spirit("Peace"), &source);
    assert_eq!(peace.len(), 1, "{peace:?}");
    assert_eq!(peace[0].kind, UseKind::Adds);
}

#[test]
fn unused_spirit_is_used_by_nothing() {
    let tmp = tempfile::tempdir().unwrap();
    let out = checked(tmp.path());
    let pack = Hoi4Pack::bundled().unwrap();
    let source = |_: &Path| None;
    assert!(used_by(&out, pack.data(), &spirit("Lonely"), &source).is_empty());
    assert!(used_by(&out, pack.data(), &spirit("Missing"), &source).is_empty());
}
