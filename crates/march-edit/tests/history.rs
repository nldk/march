//! Per-file undo/redo.

mod common;

use common::*;
use march_edit::EditOp;

const SRC: &str = "focusTree T for BEL {\n    focus A {\n        name = \"A\"\n    }\n}\n";
const A: &[(&str, &str)] = &[("focusTree", "T"), ("focus", "A")];

fn time(v: &str) -> EditOp {
    EditOp::SetField {
        decl: decl(A),
        field: "time".into(),
        value: Some(v.into()),
    }
}

#[test]
fn undo_redo_round_trip() {
    let (_tmp, mut ws) = single(SRC);
    assert!(!ws.can_undo(&main_file()));
    ws.apply(time("1 days")).unwrap();
    let one = main_text(&ws);
    ws.apply(time("2 days")).unwrap();
    let two = main_text(&ws);
    assert!(ws.undo(&main_file()));
    assert_eq!(main_text(&ws), one);
    assert!(ws.undo(&main_file()));
    assert_eq!(main_text(&ws), SRC);
    assert!(!ws.undo(&main_file()));
    assert!(ws.can_redo(&main_file()));
    assert!(ws.redo(&main_file()));
    assert_eq!(main_text(&ws), one);
    assert!(ws.redo(&main_file()));
    assert_eq!(main_text(&ws), two);
    assert!(!ws.redo(&main_file()));
    // Versions only grow.
    let v = ws.document(&main_file()).unwrap().version;
    ws.undo(&main_file());
    assert!(ws.document(&main_file()).unwrap().version > v);
}

#[test]
fn new_edit_clears_redo() {
    let (_tmp, mut ws) = single(SRC);
    ws.apply(time("1 days")).unwrap();
    ws.undo(&main_file());
    ws.apply(time("3 days")).unwrap();
    assert!(!ws.can_redo(&main_file()));
    assert!(!ws.redo(&main_file()));
}

#[test]
fn undo_to_saved_state_is_clean() {
    let (_tmp, mut ws) = single(SRC);
    ws.apply(time("1 days")).unwrap();
    assert!(ws.document(&main_file()).unwrap().dirty);
    ws.undo(&main_file());
    assert!(!ws.document(&main_file()).unwrap().dirty);
}

#[test]
fn undo_survives_save() {
    let (tmp, mut ws) = single(SRC);
    ws.apply(time("1 days")).unwrap();
    ws.save(&main_file()).unwrap();
    assert!(!ws.document(&main_file()).unwrap().dirty);
    assert!(ws.undo(&main_file()));
    assert_eq!(main_text(&ws), SRC);
    // Now the text differs from the saved file.
    assert!(ws.document(&main_file()).unwrap().dirty);
    assert!(
        std::fs::read_to_string(tmp.path().join("src/main.march"))
            .unwrap()
            .contains("time = 1 days")
    );
}

#[test]
fn typing_coalesces() {
    let (_tmp, mut ws) = single("const X = 1\n");
    for (i, c) in "234".chars().enumerate() {
        let at = 11 + i as u32;
        ws.apply(EditOp::ReplaceText {
            file: main_file(),
            start: at,
            end: at,
            text: c.to_string(),
        })
        .unwrap();
    }
    assert_eq!(main_text(&ws), "const X = 1234\n");
    assert!(ws.undo(&main_file()));
    assert_eq!(main_text(&ws), "const X = 1\n");
    assert!(!ws.can_undo(&main_file()));
    assert!(ws.redo(&main_file()));
    assert_eq!(main_text(&ws), "const X = 1234\n");
}

#[test]
fn undo_is_per_file() {
    let (_tmp, mut ws) = project(&[("src/main.march", SRC), ("src/b.march", "const B = 1\n")]);
    ws.apply(time("1 days")).unwrap();
    assert!(!ws.undo(std::path::Path::new("src/b.march")));
    assert!(ws.can_undo(&main_file()));
}
