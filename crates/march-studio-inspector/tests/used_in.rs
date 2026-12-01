//! "Used in" from a checked sample project: every use of a state or a
//! country, labelled by the declaration around it.

use march_diagnostics::FileId;
use march_gamepack::{GameData, GameObject};
use march_project::ids::IdRegistry;
use march_project::naming::NameOrigin;
use march_sema::{CheckInput, CheckOutput, SourceInput, Variant};
use march_studio_inspector::model::used_in::used_in;
use std::collections::BTreeMap;
use std::path::Path;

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
