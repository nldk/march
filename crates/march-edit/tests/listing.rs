//! Opening a project and listing its declarations.

mod common;

use common::*;
use march_edit::{EditError, Workspace};
use std::path::Path;

const TREE: &str = include_str!("../../../examples/valid/focus_tree_basic.march");
const ATTRS: &str = include_str!("../../../examples/valid/attributes.march");

#[test]
fn open_lists_documents_by_relative_path() {
    let (_tmp, ws) = project(&[
        ("src/main.march", TREE),
        ("src/events/b.march", "const X = 1\n"),
        ("src/notes.txt", "not march"),
    ]);
    let paths: Vec<_> = ws.documents().map(|d| d.path.clone()).collect();
    assert_eq!(
        paths,
        vec![Path::new("src/events/b.march"), Path::new("src/main.march")]
    );
    let doc = ws.document(Path::new("src/main.march")).unwrap();
    assert_eq!(doc.text, TREE);
    assert!(!doc.dirty);
}

#[test]
fn open_without_manifest_is_an_error() {
    let tmp = tempfile::tempdir().unwrap();
    assert!(matches!(
        Workspace::open(tmp.path(), pack()),
        Err(EditError::Invalid(_))
    ));
}

#[test]
fn lists_nested_focuses_and_options() {
    let (_tmp, ws) = project(&[
        ("src/main.march", TREE),
        (
            "src/ev.march",
            include_str!("../../../examples/valid/event_basic.march"),
        ),
    ]);
    let decls = ws.decls();
    let names: Vec<(String, String, usize)> = decls
        .iter()
        .map(|d| (d.keyword.clone(), d.name.clone(), d.path.segments.len()))
        .collect();
    assert!(names.contains(&("event".into(), "BelgiumPeace".into(), 1)));
    assert!(names.contains(&("option".into(), "Good".into(), 2)));
    assert!(names.contains(&("focusTree".into(), "Belgium".into(), 1)));
    assert!(names.contains(&("focus".into(), "Fortify".into(), 2)));
    let fortify = decls.iter().find(|d| d.name == "Fortify").unwrap();
    assert_eq!(
        fortify.path,
        path(
            "src/main.march",
            &[("focusTree", "Belgium"), ("focus", "Fortify")]
        )
    );
    assert!(!fortify.read_only);
    let span = fortify.span;
    let shown = &TREE[span.start as usize..span.end as usize];
    assert!(shown.starts_with("focus Fortify"), "{shown}");
    assert!(shown.ends_with('}'));
    // Resolution by path gives the declaration's AST.
    let d = ws.decl(&fortify.path).unwrap();
    assert_eq!(d.keyword.text, "focus");
}

#[test]
fn string_names_and_duplicates() {
    let src = "event E for Country BEL {\n    title = \"T\"\n    option \"OK\" { politicalPower += 1 }\n    option \"OK\" { politicalPower += 2 }\n    option \"Say \\\"hi\\\"\" { politicalPower += 3 }\n}\n";
    let (_tmp, ws) = single(src);
    let opts: Vec<String> = ws
        .decls()
        .into_iter()
        .filter(|d| d.keyword == "option")
        .map(|d| d.path.segments[1].1.clone())
        .collect();
    assert_eq!(opts, vec!["OK", "OK#2", "Say \"hi\""]);
    let d = ws
        .decl(&decl(&[("event", "E"), ("option", "OK#2")]))
        .unwrap();
    assert!(src[d.span.start as usize..d.span.end as usize].contains("+= 2"));
    assert!(
        ws.decl(&decl(&[("event", "E"), ("option", "Nope")]))
            .is_none()
    );
}

#[test]
fn functions_and_other_items_are_listed() {
    let (_tmp, ws) = single(ATTRS);
    let decls = ws.decls();
    let f = decls.iter().find(|d| d.name == "oldHelper").unwrap();
    assert_eq!(f.keyword, "effect");
    assert!(!f.read_only);
    // The span includes the attributes.
    assert!(ATTRS[f.span.start as usize..].starts_with("@renamedFrom(OldName)"));
}

#[test]
fn comptime_class_and_library_decls_are_read_only() {
    let (_tmp, ws) = project(&[
        (
            "src/a.march",
            include_str!("../../../examples/valid/comptime_loop.march"),
        ),
        (
            "src/b.march",
            include_str!("../../../examples/valid/class_branch.march"),
        ),
    ]);
    let decls = ws.decls();
    let generated = decls
        .iter()
        .find(|d| d.name == "Develop_${state.name}")
        .unwrap();
    assert!(generated.read_only);
    assert_eq!(generated.keyword, "focus");
    let infra = decls.iter().find(|d| d.name == "Infra").unwrap();
    assert!(infra.read_only);
    assert_eq!(
        infra.path.segments[0],
        ("class".to_string(), "IndustryBranch".to_string())
    );
    let tree = decls.iter().find(|d| d.name == "Development").unwrap();
    assert!(!tree.read_only);
    let industry = decls.iter().find(|d| d.name == "Industry").unwrap();
    assert!(!industry.read_only);
}

#[test]
fn library_declarations_are_read_only() {
    let tmp = tempfile::tempdir().unwrap();
    let lib = tmp.path().join("lib");
    write(&lib, "march-lib.toml", "[library]\nversion = \"1.0.0\"\n");
    write(
        &lib,
        "src/helpers.march",
        "pub effect help() {\n    politicalPower += 1\n}\n",
    );
    let proj = tmp.path().join("proj");
    write(
        &proj,
        "mod.toml",
        &format!("{MOD_TOML}\n[libraries]\nhelpers = {{ path = \"../lib\" }}\n"),
    );
    write(&proj, "src/main.march", "const X = 1\n");
    let ws = Workspace::open(&proj, pack()).unwrap();
    let decls = ws.decls();
    let help = decls
        .iter()
        .find(|d| d.name == "help")
        .expect("library decl");
    assert!(help.read_only);
    assert!(ws.document(&help.path.file).is_none());
}

const CHARACTERS: &str = include_str!("../../../examples/valid/character_basic.march");

/// `role { … }` children of `name none` constructs (character roles) are
/// declarations: listed under their parent as `""`, repeats `#2`; plain
/// blocks (`reward { }`, `modifiers { }`) are not.
#[test]
fn lists_unnamed_children_but_not_blocks() {
    let text = format!(
        "{CHARACTERS}\ncharacter Twice {{\n    name = \"T\"\n    advisor {{\n        slot = politicalAdvisor\n    }}\n    advisor {{\n        slot = highCommand\n    }}\n}}\n"
    );
    let (_tmp, ws) = project(&[("src/main.march", &text), ("src/tree.march", TREE)]);
    let segs = |file: &str| -> Vec<Vec<(String, String)>> {
        ws.decls()
            .into_iter()
            .filter(|d| d.path.file == Path::new(file))
            .map(|d| d.path.segments)
            .collect()
    };
    let main = segs("src/main.march");
    let s = |k: &str, n: &str| (k.to_owned(), n.to_owned());
    assert!(main.contains(&vec![s("character", "LeopoldIII"), s("countryLeader", "")]));
    assert!(main.contains(&vec![s("character", "LeopoldIII"), s("corpsCommander", "")]));
    assert!(main.contains(&vec![s("character", "Twice"), s("advisor", "")]));
    assert!(main.contains(&vec![s("character", "Twice"), s("advisor", "#2")]));
    let info = ws
        .decls()
        .into_iter()
        .find(|d| d.path.segments == vec![s("character", "Twice"), s("advisor", "#2")])
        .unwrap();
    assert_eq!(info.keyword, "advisor");
    assert_eq!(info.name, "");
    assert!(!info.read_only);
    let doc = ws.document(Path::new("src/main.march")).unwrap();
    let span = &doc.text[info.span.start as usize..info.span.end as usize];
    assert!(
        span.starts_with("advisor {") && span.contains("highCommand"),
        "{span}"
    );
    // Blocks of a focus (`reward { }`) are not declarations.
    for p in segs("src/tree.march") {
        assert!(p.iter().all(|(k, _)| k != "reward"), "{p:?}");
    }
}

#[test]
fn unnamed_child_can_be_removed_but_not_field_edited() {
    let (_tmp, mut ws) = project(&[("src/main.march", CHARACTERS)]);
    let role = path(
        "src/main.march",
        &[("character", "LeopoldIII"), ("corpsCommander", "")],
    );
    let err = ws.apply(march_edit::EditOp::SetField {
        decl: role.clone(),
        field: "skill".into(),
        value: Some("4".into()),
    });
    assert!(matches!(err, Err(EditError::Invalid(_))), "{err:?}");
    ws.apply(march_edit::EditOp::RemoveDecl { decl: role })
        .unwrap();
    let text = &ws.document(Path::new("src/main.march")).unwrap().text;
    assert!(!text.contains("corpsCommander"), "{text}");
    assert!(text.contains("countryLeader {"), "{text}");
}
