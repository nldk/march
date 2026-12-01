//! Saving, autosave and external changes.

mod common;

use common::*;
use march_edit::{EditError, EditOp, ExternalChange, Workspace};
use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};

const SRC: &str = "const X = 1\n";

fn edit(ws: &mut Workspace, text: &str) {
    let len = ws.document(&main_file()).unwrap().text.len() as u32;
    ws.apply(EditOp::ReplaceText {
        file: main_file(),
        start: 0,
        end: len,
        text: text.into(),
    })
    .unwrap();
}

/// Waits for the watcher to report something.
fn poll(ws: &mut Workspace) -> Vec<ExternalChange> {
    wait(10, || {
        let c = ws.poll_external();
        (!c.is_empty()).then_some(c)
    })
    .unwrap_or_default()
}

#[test]
fn save_and_reload() {
    let (tmp, mut ws) = single(SRC);
    edit(&mut ws, "const X = 2\n");
    ws.save(&main_file()).unwrap();
    let disk = tmp.path().join("src/main.march");
    assert_eq!(fs::read_to_string(&disk).unwrap(), "const X = 2\n");
    assert!(!ws.document(&main_file()).unwrap().dirty);
    // No temp file left behind.
    let names: Vec<_> = fs::read_dir(tmp.path().join("src"))
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(names.len(), 1, "{names:?}");
    // A fresh workspace sees the saved text.
    let ws2 = Workspace::open(tmp.path(), pack()).unwrap();
    assert_eq!(main_text(&ws2), "const X = 2\n");
}

#[test]
fn save_all_saves_every_dirty_file() {
    let (tmp, mut ws) = project(&[("src/main.march", SRC), ("src/b.march", "const B = 1\n")]);
    edit(&mut ws, "const X = 3\n");
    ws.apply(EditOp::ReplaceText {
        file: "src/b.march".into(),
        start: 10,
        end: 11,
        text: "4".into(),
    })
    .unwrap();
    ws.save_all().unwrap();
    assert!(ws.documents().all(|d| !d.dirty));
    assert_eq!(
        fs::read_to_string(tmp.path().join("src/b.march")).unwrap(),
        "const B = 4\n"
    );
}

#[test]
fn own_write_is_ignored() {
    let (_tmp, mut ws) = single(SRC);
    edit(&mut ws, "const X = 2\n");
    ws.save(&main_file()).unwrap();
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(ws.poll_external(), vec![]);
    assert_eq!(ws.rescan(), vec![]);
    assert!(ws.can_undo(&main_file()));
}

#[test]
fn external_change_on_clean_file_reloads() {
    let (tmp, mut ws) = single(SRC);
    edit(&mut ws, "const X = 2\n");
    ws.save(&main_file()).unwrap();
    fs::write(tmp.path().join("src/main.march"), "const X = 9\n").unwrap();
    assert_eq!(poll(&mut ws), vec![ExternalChange::Reloaded(main_file())]);
    assert_eq!(main_text(&ws), "const X = 9\n");
    assert!(!ws.document(&main_file()).unwrap().dirty);
    // The undo history is cleared for a reloaded file.
    assert!(!ws.can_undo(&main_file()));
}

#[test]
fn external_change_while_dirty_is_a_conflict() {
    let (tmp, mut ws) = single(SRC);
    edit(&mut ws, "const X = 2\n");
    let disk = tmp.path().join("src/main.march");
    fs::write(&disk, "const X = 9\n").unwrap();
    assert_eq!(poll(&mut ws), vec![ExternalChange::Conflict(main_file())]);
    // Nothing silently lost: my text stays, the disk text is available.
    assert_eq!(main_text(&ws), "const X = 2\n");
    assert!(ws.document(&main_file()).unwrap().dirty);
    assert_eq!(ws.conflict_text(&main_file()), Some(Some("const X = 9\n")));
    // Saving is refused until resolved; autosave skips the file.
    assert!(matches!(ws.save(&main_file()), Err(EditError::Invalid(_))));
    ws.save_all().unwrap();
    assert_eq!(fs::read_to_string(&disk).unwrap(), "const X = 9\n");
    assert!(!ws.autosave_due(Instant::now() + Duration::from_secs(600)));
    // The same disk content is reported once.
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(ws.poll_external(), vec![]);
}

#[test]
fn resolve_keep_mine_then_save_overwrites() {
    let (tmp, mut ws) = single(SRC);
    edit(&mut ws, "const X = 2\n");
    let disk = tmp.path().join("src/main.march");
    fs::write(&disk, "const X = 9\n").unwrap();
    assert_eq!(ws.rescan(), vec![ExternalChange::Conflict(main_file())]);
    ws.resolve_conflict(&main_file(), true).unwrap();
    assert!(ws.document(&main_file()).unwrap().dirty);
    ws.save(&main_file()).unwrap();
    assert_eq!(fs::read_to_string(&disk).unwrap(), "const X = 2\n");
    assert!(matches!(
        ws.resolve_conflict(&main_file(), true),
        Err(EditError::Invalid(_))
    ));
}

#[test]
fn resolve_load_file() {
    let (tmp, mut ws) = single(SRC);
    edit(&mut ws, "const X = 2\n");
    fs::write(tmp.path().join("src/main.march"), "const X = 9\n").unwrap();
    assert_eq!(ws.rescan(), vec![ExternalChange::Conflict(main_file())]);
    ws.resolve_conflict(&main_file(), false).unwrap();
    assert_eq!(main_text(&ws), "const X = 9\n");
    assert!(!ws.document(&main_file()).unwrap().dirty);
    assert!(!ws.can_undo(&main_file()));
}

#[test]
fn save_detects_unpolled_external_change() {
    let (tmp, mut ws) = single(SRC);
    edit(&mut ws, "const X = 2\n");
    let disk = tmp.path().join("src/main.march");
    fs::write(&disk, "const X = 9\n").unwrap();
    // Save before the watcher event was polled.
    assert!(matches!(ws.save(&main_file()), Err(EditError::Invalid(_))));
    assert_eq!(fs::read_to_string(&disk).unwrap(), "const X = 9\n");
    let changes = ws.poll_external();
    assert_eq!(
        changes.first(),
        Some(&ExternalChange::Conflict(main_file()))
    );
    assert_eq!(
        changes
            .iter()
            .filter(|c| **c == ExternalChange::Conflict(main_file()))
            .count(),
        1
    );
}

#[test]
fn new_and_deleted_files() {
    let (tmp, mut ws) = single(SRC);
    fs::write(tmp.path().join("src/new.march"), "const N = 1\n").unwrap();
    let changes = poll(&mut ws);
    assert!(changes.contains(&ExternalChange::Reloaded("src/new.march".into())));
    assert_eq!(text(&ws, "src/new.march"), "const N = 1\n");
    fs::remove_file(tmp.path().join("src/new.march")).unwrap();
    let changes = poll(&mut ws);
    assert!(changes.contains(&ExternalChange::Reloaded("src/new.march".into())));
    assert!(ws.document(Path::new("src/new.march")).is_none());
    // Deleted while dirty: a conflict; loading the file closes it.
    edit(&mut ws, "const X = 5\n");
    fs::remove_file(tmp.path().join("src/main.march")).unwrap();
    assert_eq!(ws.rescan(), vec![ExternalChange::Conflict(main_file())]);
    assert_eq!(ws.conflict_text(&main_file()), Some(None));
    ws.resolve_conflict(&main_file(), true).unwrap();
    ws.save(&main_file()).unwrap();
    assert_eq!(
        fs::read_to_string(tmp.path().join("src/main.march")).unwrap(),
        "const X = 5\n"
    );
}

#[test]
fn autosave_due_after_two_minutes() {
    let (_tmp, mut ws) = single(SRC);
    let now = Instant::now();
    assert!(!ws.autosave_due(now + Duration::from_secs(600)));
    edit(&mut ws, "const X = 2\n");
    assert!(!ws.autosave_due(Instant::now()));
    assert!(!ws.autosave_due(Instant::now() + Duration::from_secs(60)));
    assert!(ws.autosave_due(Instant::now() + Duration::from_secs(121)));
    // The first unsaved edit counts, not the last.
    let first = Instant::now();
    edit(&mut ws, "const X = 3\n");
    assert!(ws.autosave_due(first + Duration::from_secs(121)));
    ws.save_all().unwrap();
    assert!(!ws.autosave_due(Instant::now() + Duration::from_secs(600)));
}
