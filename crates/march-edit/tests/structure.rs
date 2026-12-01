//! Adding, removing and renaming declarations; raw text edits; broken files.

mod common;

use common::*;
use march_edit::{EditError, EditOp};
use std::path::{Path, PathBuf};

const TREE: &str = "// my tree
focusTree T for BEL {
    focus A {
        name = \"A\"
    }

    focus B requires (A) {
        name = \"B\"
    }

    @layout(below: A)
    focus C requires (A || B) excludes (B) {
        name = \"C\"
    }
}

/// Fires once.
@id(7)
event E for Country BEL {
    title = \"T\"
    option \"OK\" { fire(E) }
}
";

const B: &[(&str, &str)] = &[("focusTree", "T"), ("focus", "B")];
const A: &[(&str, &str)] = &[("focusTree", "T"), ("focus", "A")];

#[test]
fn add_decl_top_level_and_nested() {
    let (_tmp, mut ws) = single(TREE);
    ws.apply(EditOp::AddDecl {
        file: main_file(),
        parent: None,
        text: "event  F for Country BEL {\ntitle = \"F\"\n}".into(),
    })
    .unwrap();
    assert_eq!(
        main_text(&ws),
        format!("{TREE}\nevent F for Country BEL {{\n    title = \"F\"\n}}\n")
    );
    ws.apply(EditOp::AddDecl {
        file: main_file(),
        parent: Some(decl(&[("focusTree", "T")])),
        text: "focus D requires (C) {\n name = \"D\"\n}".into(),
    })
    .unwrap();
    assert!(main_text(&ws).contains(
        "        name = \"C\"\n    }\n\n    focus D requires (C) {\n        name = \"D\"\n    }\n}\n"
    ));
    // After a one-line option: no blank line.
    ws.apply(EditOp::AddDecl {
        file: main_file(),
        parent: Some(decl(&[("event", "E")])),
        text: "option \"Later\" {\n}".into(),
    })
    .unwrap();
    assert!(
        main_text(&ws).contains("    option \"OK\" { fire(E) }\n    option \"Later\" {}\n}"),
        "{}",
        main_text(&ws)
    );
    let r = ws.apply(EditOp::AddDecl {
        file: main_file(),
        parent: None,
        text: "event {".into(),
    });
    assert!(matches!(r, Err(EditError::Invalid(_))), "{r:?}");
}

#[test]
fn add_decl_creates_new_file() {
    let (tmp, mut ws) = single(TREE);
    let file = PathBuf::from("src/events/new.march");
    ws.apply(EditOp::AddDecl {
        file: file.clone(),
        parent: None,
        text: "event N for Country BEL { title = \"N\" }".into(),
    })
    .unwrap();
    let doc = ws.document(&file).unwrap();
    assert_eq!(doc.text, "event N for Country BEL { title = \"N\" }\n");
    assert!(doc.dirty);
    assert!(!tmp.path().join(&file).exists());
    ws.save(&file).unwrap();
    assert_eq!(
        std::fs::read_to_string(tmp.path().join(&file)).unwrap(),
        doc_text(&ws, &file)
    );
    for bad in [
        "notes.march",
        "src/x.txt",
        "../x.march",
        "src/../../x.march",
    ] {
        let r = ws.apply(EditOp::AddDecl {
            file: bad.into(),
            parent: None,
            text: "const X = 1".into(),
        });
        assert!(matches!(r, Err(EditError::Invalid(_))), "{bad}: {r:?}");
        assert!(ws.document(Path::new(bad)).is_none());
    }
}

fn doc_text(ws: &march_edit::Workspace, file: &Path) -> String {
    ws.document(file).unwrap().text.clone()
}

#[test]
fn remove_decl_with_attributes_and_docs() {
    let (_tmp, mut ws) = single(TREE);
    ws.apply(EditOp::RemoveDecl {
        decl: decl(&[("focusTree", "T"), ("focus", "C")]),
    })
    .unwrap();
    assert!(main_text(&ws).contains("        name = \"B\"\n    }\n}\n"));
    assert!(!main_text(&ws).contains("@layout"));
    ws.apply(EditOp::RemoveDecl {
        decl: decl(&[("event", "E")]),
    })
    .unwrap();
    assert!(
        main_text(&ws).ends_with("    }\n}\n"),
        "{:?}",
        main_text(&ws)
    );
    assert!(!main_text(&ws).contains("Fires once"));
}

#[test]
fn rename_adds_renamed_from() {
    let (_tmp, mut ws) = single(TREE);
    ws.apply(EditOp::RenameDecl {
        decl: decl(B),
        new_name: "Bravo".into(),
    })
    .unwrap();
    let t = main_text(&ws);
    assert!(
        t.contains("    @renamedFrom(B)\n    focus Bravo requires (A) {\n"),
        "{t}"
    );
    // References in sibling headers and attributes follow the rename.
    assert!(
        t.contains("focus C requires (A || Bravo) excludes (Bravo) {"),
        "{t}"
    );
    assert!(
        ws.decl(&decl(&[("focusTree", "T"), ("focus", "Bravo")]))
            .is_some()
    );
    // An existing @renamedFrom keeps the oldest name.
    ws.apply(EditOp::RenameDecl {
        decl: decl(&[("focusTree", "T"), ("focus", "Bravo")]),
        new_name: "Charlie".into(),
    })
    .unwrap();
    let t = main_text(&ws);
    assert!(
        t.contains("    @renamedFrom(B)\n    focus Charlie requires (A) {\n"),
        "{t}"
    );
    assert_eq!(t.matches("@renamedFrom").count(), 1);
    // @id pins the ID: no @renamedFrom.
    ws.apply(EditOp::RenameDecl {
        decl: decl(&[("event", "E")]),
        new_name: "E2".into(),
    })
    .unwrap();
    let t = main_text(&ws);
    assert!(t.contains("@id(7)\nevent E2 for Country BEL {"), "{t}");
    assert_eq!(t.matches("@renamedFrom").count(), 1);
    let r = ws.apply(EditOp::RenameDecl {
        decl: decl(A),
        new_name: "not valid".into(),
    });
    assert!(matches!(r, Err(EditError::Invalid(_))), "{r:?}");
}

#[test]
fn rename_option_text_has_no_renamed_from() {
    let (_tmp, mut ws) = single(TREE);
    ws.apply(EditOp::RenameDecl {
        decl: decl(&[("event", "E"), ("option", "OK")]),
        new_name: "Fine, \"really\"".into(),
    })
    .unwrap();
    let t = main_text(&ws);
    assert!(
        t.contains("    option \"Fine, \\\"really\\\"\" { fire(E) }\n"),
        "{t}"
    );
    assert!(!t.contains("@renamedFrom"));
    assert!(
        ws.decl(&decl(&[("event", "E"), ("option", "Fine, \"really\"")]))
            .is_some()
    );
}

#[test]
fn rename_uses_checker_references_when_current() {
    let (_tmp, mut ws) = single(TREE);
    ws.request_check();
    wait(60, || ws.check_is_current().then_some(())).expect("check finished");
    ws.apply(EditOp::RenameDecl {
        decl: decl(&[("event", "E")]),
        new_name: "Fired".into(),
    })
    .unwrap();
    // `fire(E)` inside the option body is a reference only the checker knows.
    assert!(
        main_text(&ws).contains("option \"OK\" { fire(Fired) }"),
        "{}",
        main_text(&ws)
    );
}

#[test]
fn replace_text_bounds() {
    let (_tmp, mut ws) = single("const X = \"é\"\n");
    let at = |s: u32, e: u32, t: &str| EditOp::ReplaceText {
        file: main_file(),
        start: s,
        end: e,
        text: t.into(),
    };
    for (s, e) in [(5, 4), (0, 99), (11, 12)] {
        let r = ws.apply(at(s, e, "x"));
        assert!(matches!(r, Err(EditError::Invalid(_))), "{s}..{e}: {r:?}");
    }
    ws.apply(at(6, 7, "Y")).unwrap();
    assert_eq!(main_text(&ws), "const Y = \"é\"\n");
    // Raw text edits may break the file (code boxes while typing).
    ws.apply(at(0, 5, "cons")).unwrap();
    assert_eq!(main_text(&ws), "cons Y = \"é\"\n");
    let r = ws.apply(EditOp::ReplaceText {
        file: "src/none.march".into(),
        start: 0,
        end: 0,
        text: String::new(),
    });
    assert!(matches!(r, Err(EditError::Invalid(_))), "{r:?}");
}

#[test]
fn edit_on_broken_file_is_refused_cleanly() {
    // B is half typed: `name =` without a value.
    let broken = TREE.replace("name = \"B\"", "name =");
    let (_tmp, mut ws) = single(&broken);
    // The listing still has every declaration (last good parse = none yet:
    // the recovered parse), B read-only.
    let decls = ws.decls();
    let b = decls.iter().find(|d| d.name == "B").expect("B listed");
    assert!(b.read_only);
    assert!(!decls.iter().find(|d| d.name == "A").unwrap().read_only);
    let r = ws.apply(EditOp::SetField {
        decl: decl(B),
        field: "time".into(),
        value: Some("7 days".into()),
    });
    match r {
        Err(EditError::Broken { file, message }) => {
            assert_eq!(file, main_file());
            assert!(message.starts_with("line 9:"), "{message}");
        }
        other => panic!("{other:?}"),
    }
    // Other declarations stay editable.
    ws.apply(EditOp::SetField {
        decl: decl(A),
        field: "time".into(),
        value: Some("7 days".into()),
    })
    .unwrap();
    assert!(main_text(&ws).contains("        name = \"A\"\n        time = 7 days\n"));

    // A good file broken by typing keeps its last good listing.
    let (_tmp, mut ws) = single(TREE);
    let start = TREE.find("focus B").unwrap() as u32;
    ws.apply(EditOp::ReplaceText {
        file: main_file(),
        start,
        end: start + 7,
        text: "focus {{".into(),
    })
    .unwrap();
    let decls = ws.decls();
    let b = decls
        .iter()
        .find(|d| d.name == "B")
        .expect("B still listed");
    assert!(b.read_only);
    let r = ws.apply(EditOp::SetField {
        decl: decl(B),
        field: "time".into(),
        value: Some("7 days".into()),
    });
    assert!(matches!(r, Err(EditError::Broken { .. })), "{r:?}");
    for op in [
        EditOp::RemoveDecl { decl: decl(B) },
        EditOp::RenameDecl {
            decl: decl(B),
            new_name: "X".into(),
        },
    ] {
        assert!(matches!(ws.apply(op), Err(EditError::Broken { .. })));
    }
}

#[test]
fn generated_declarations_are_not_edited() {
    let (_tmp, mut ws) = single(include_str!("../../../examples/valid/class_branch.march"));
    let r = ws.apply(EditOp::SetField {
        decl: decl(&[("class", "IndustryBranch"), ("focus", "Infra")]),
        field: "time".into(),
        value: Some("7 days".into()),
    });
    assert!(matches!(r, Err(EditError::Invalid(_))), "{r:?}");
}
