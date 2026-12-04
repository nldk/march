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

#[test]
fn apply_all_is_one_undo_step() {
    let (_tmp, mut ws) = single(SRC);
    // Pure insertions: as typing they would merge with a later edit;
    // grouped they are one step of their own.
    ws.apply_all(vec![
        time("5 days"),
        EditOp::ReplaceText {
            file: main_file(),
            start: 0,
            end: 0,
            text: "// one\n".into(),
        },
    ])
    .unwrap();
    let after = main_text(&ws);
    assert!(after.starts_with("// one\n"));
    assert!(after.contains("time = 5 days"));
    let end = after.len() as u32;
    ws.apply_all(vec![EditOp::ReplaceText {
        file: main_file(),
        start: end,
        end,
        text: "// more\n".into(),
    }])
    .unwrap();
    assert!(ws.undo(&main_file()));
    assert_eq!(main_text(&ws), after, "the second group alone");
    assert!(ws.undo(&main_file()));
    assert_eq!(main_text(&ws), SRC, "the first group in one step");
    assert!(!ws.can_undo(&main_file()));
}

#[test]
fn apply_all_is_all_or_nothing() {
    let (_tmp, mut ws) = single(SRC);
    let err = ws.apply_all(vec![
        time("5 days"),
        EditOp::ReplaceText {
            file: main_file(),
            start: 0,
            end: 100_000,
            text: String::new(),
        },
    ]);
    assert!(err.is_err());
    assert_eq!(main_text(&ws), SRC);
    assert!(!ws.can_undo(&main_file()));
    // A new file from a grouped edit.
    ws.apply_all(vec![EditOp::AddDecl {
        file: "src/more.march".into(),
        parent: None,
        text: "event E for BEL {\n    title = \"E\"\n}".into(),
    }])
    .unwrap();
    assert!(
        ws.document(std::path::Path::new("src/more.march"))
            .is_some()
    );
}

/// One gesture over several files is one undo step: undoing it in any of
/// its files undoes it in all of them, and redo brings all back.
#[test]
fn apply_all_over_two_files_undoes_together() {
    let b = std::path::Path::new("src/b.march");
    let (_tmp, mut ws) = project(&[("src/main.march", SRC), ("src/b.march", "const B = 1\n")]);
    // An earlier edit of b alone stays when the group is undone.
    ws.apply(EditOp::ReplaceText {
        file: b.into(),
        start: 0,
        end: 0,
        text: "// b\n".into(),
    })
    .unwrap();
    let b_before = text(&ws, "src/b.march");
    ws.apply_all(vec![
        time("5 days"),
        EditOp::ReplaceText {
            file: b.into(),
            start: 0,
            end: 0,
            text: "// group\n".into(),
        },
    ])
    .unwrap();
    let (main_after, b_after) = (main_text(&ws), text(&ws, "src/b.march"));
    assert!(ws.undo(b));
    assert_eq!(main_text(&ws), SRC, "the other file too");
    assert_eq!(text(&ws, "src/b.march"), b_before);
    assert!(!ws.can_undo(&main_file()));
    assert!(ws.redo(&main_file()));
    assert_eq!(main_text(&ws), main_after);
    assert_eq!(text(&ws, "src/b.march"), b_after, "redo brings both back");
    // Undone from the other file: the same.
    assert!(ws.undo(&main_file()));
    assert_eq!(text(&ws, "src/b.march"), b_before);
    assert_eq!(main_text(&ws), SRC);
    // The earlier edit of b is its own step.
    assert!(ws.undo(b));
    assert_eq!(text(&ws, "src/b.march"), "const B = 1\n");
}

/// A file edited after the gesture keeps that edit: undoing the gesture
/// from another file leaves it alone.
#[test]
fn group_undo_skips_a_file_edited_since() {
    let b = std::path::Path::new("src/b.march");
    let (_tmp, mut ws) = project(&[("src/main.march", SRC), ("src/b.march", "const B = 1\n")]);
    ws.apply_all(vec![
        time("5 days"),
        EditOp::ReplaceText {
            file: b.into(),
            start: 0,
            end: 0,
            text: "// group\n".into(),
        },
    ])
    .unwrap();
    ws.apply(EditOp::ReplaceText {
        file: b.into(),
        start: 0,
        end: 0,
        text: "// later\n".into(),
    })
    .unwrap();
    let b_now = text(&ws, "src/b.march");
    assert!(ws.undo(&main_file()));
    assert_eq!(main_text(&ws), SRC);
    assert_eq!(text(&ws, "src/b.march"), b_now, "b's later edit stays");
}
