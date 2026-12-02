//! The editor's edit operations applied by the real document model
//! (march-edit): each gesture's `EditOp` is accepted and the text comes out
//! as expected, re-read by the editor's own model.

mod common;

use common::{EXAMPLE, FILE, MOD_TOML, spirit_path};
use march_edit::Workspace;
use march_hoi4::Hoi4Pack;
use march_studio_spirit::model::{SpiritModel, TextValue};
use march_studio_spirit::ops;
use std::fs;
use std::path::Path;
use std::sync::Arc;

fn workspace(root: &Path) -> Workspace {
    fs::write(root.join("mod.toml"), MOD_TOML).unwrap();
    fs::create_dir_all(root.join("src")).unwrap();
    fs::write(root.join(FILE), EXAMPLE).unwrap();
    Workspace::open(root, Arc::new(Hoi4Pack::bundled().unwrap())).unwrap()
}

fn read(ws: &Workspace, name: &str) -> (String, SpiritModel) {
    let text = ws.document(Path::new(FILE)).unwrap().text.clone();
    let m = SpiritModel::read(&text, &spirit_path(name)).unwrap();
    (text, m)
}

fn modifiers(m: &SpiritModel) -> Vec<(String, String)> {
    m.modifiers("modifiers")
        .iter()
        .map(|e| (e.name.clone(), e.value.clone()))
        .collect()
}

#[test]
fn editor_ops_apply_to_the_real_workspace() {
    let tmp = tempfile::tempdir().unwrap();
    let mut ws = workspace(tmp.path());

    let (_, m) = read(&ws, "WarEconomy");
    ws.apply(ops::set_text(&m, "name", "Total \"War\"", true).unwrap())
        .unwrap();
    ws.apply(ops::set_text(&m, "desc", "", false).unwrap())
        .unwrap();
    ws.apply(ops::set_value(
        &m,
        "picture",
        "generic_morale_bonus",
        Some("generic_production_bonus"),
    ))
    .unwrap();
    let (text, m) = read(&ws, "WarEconomy");
    assert_eq!(
        m.field_text("name"),
        TextValue::Literal("Total \"War\"".into())
    );
    assert_eq!(m.field_text("desc"), TextValue::Missing);
    assert_eq!(m.field_source("picture"), Some("generic_morale_bonus"));

    ws.apply(ops::set_modifier_value(&m, "modifiers", 0, "-10%").unwrap())
        .unwrap();
    let (text2, m) = read(&ws, "WarEconomy");
    assert_ne!(text, text2);
    ws.apply(ops::remove_modifier(&m, &text2, "modifiers", 1).unwrap())
        .unwrap();
    let (text, m) = read(&ws, "WarEconomy");
    ws.apply(ops::add_modifier(&m, &text, "modifiers", "warSupport = 5%").unwrap())
        .unwrap();
    let (text, m) = read(&ws, "WarEconomy");
    assert_eq!(
        modifiers(&m),
        [
            ("stability".to_owned(), "-10%".to_owned()),
            ("politicalPowerGain".to_owned(), "0.1".to_owned()),
            ("warSupport".to_owned(), "5%".to_owned()),
        ]
    );
    assert!(
        text.contains(
            "    modifiers {\n        stability = -10%\n        politicalPowerGain = 0.1\n        warSupport = 5%\n    }"
        ),
        "{text}"
    );
    ws.apply(ops::set_for(&m, "FRA").unwrap()).unwrap();
    let (_, m) = read(&ws, "WarEconomy");
    assert_eq!(m.for_target(), "FRA");

    // Removing every modifier removes the block; adding one back writes it.
    for _ in 0..3 {
        let (text, m) = read(&ws, "WarEconomy");
        ws.apply(ops::remove_modifier(&m, &text, "modifiers", 0).unwrap())
            .unwrap();
    }
    let (text, m) = read(&ws, "WarEconomy");
    assert!(!m.blocks.contains_key("modifiers"), "{text}");
    ws.apply(ops::add_modifier(&m, &text, "modifiers", "stability = 1%").unwrap())
        .unwrap();
    let (_, m) = read(&ws, "WarEconomy");
    assert_eq!(
        modifiers(&m),
        [("stability".to_owned(), "1%".to_owned())]
    );
    // Undo walks back through every edit.
    while ws.undo(Path::new(FILE)) {}
    let (text, _) = read(&ws, "WarEconomy");
    assert_eq!(text, EXAMPLE);
}
