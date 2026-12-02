//! Each gesture is one minimal text edit; the result reads back as meant.

use march_edit::{DeclPath, EditOp};
use march_gamepack::start::{AirWingStart, ProductionStart};
use march_studio_army::model::{ArmyBlock, ArmyModel};
use march_studio_army::ops::{self, Slot, SlotError, apply_text};
use std::path::{Path, PathBuf};

const SETUP: &str = r#"setup BEL {
    stability = 65%
    army {
        template Infanterie {
            regiments = [[infantry, infantry, infantry], [infantry, infantry, infantry], [artillery_brigade]]
            support = [engineer, recon]
        }
        division "1e Infanterie" { template = Infanterie; at = Province(6446); experience = 10%; equipment = 80% }
        division { template = Infanterie; at = Province(3220) }
        division "3e Infanterie" { template = Infanterie; at = Province(3220) }
        airWing { at = State(6); equipment = fighter_equipment_1; amount = 24 }
        production { equipment = infantry_equipment_1; factories = 3 }
    }
}

setup HOL {
    stability = 50%
}
"#;

fn file() -> &'static Path {
    Path::new("src/setup.march")
}

fn path(tag: &str) -> DeclPath {
    DeclPath {
        file: PathBuf::from("src/setup.march"),
        segments: vec![("setup".into(), tag.into())],
    }
}

fn army(text: &str) -> ArmyBlock {
    ArmyModel::read(text, &path("BEL")).unwrap().army.unwrap()
}

/// Applies `op` and checks the bytes outside the replaced range are kept.
fn apply(text: &str, op: &EditOp) -> String {
    let EditOp::ReplaceText { start, end, .. } = op else {
        panic!("a text edit")
    };
    let out = apply_text(text, op);
    assert!(out.starts_with(&text[..*start as usize]));
    assert!(out.ends_with(&text[*end as usize..]));
    out
}

#[test]
fn edit_the_army_inserts_one_block() {
    let m = ArmyModel::read(SETUP, &path("HOL")).unwrap();
    let imported = "army {\n    template Inf {\n        regiments = [[infantry]]\n    }\n    division { template = Inf; at = Province(9) }\n}";
    let op = ops::own_army(SETUP, file(), &m, imported).unwrap();
    let out = apply(SETUP, &op);
    assert!(
        out.contains("setup HOL {\n    stability = 50%\n    army {\n        template Inf {\n            regiments = [[infantry]]\n        }\n        division { template = Inf; at = Province(9) }\n    }\n}\n"),
        "{out}"
    );
    let a = ArmyModel::read(&out, &path("HOL")).unwrap().army.unwrap();
    assert_eq!(a.data.divisions[0].province, 9);
    // A setup with an army is not overwritten.
    let m = ArmyModel::read(SETUP, &path("BEL")).unwrap();
    assert!(ops::own_army(SETUP, file(), &m, imported).is_none());
    // A one-line setup.
    let text = "setup LUX { stability = 50% }\n";
    let m = ArmyModel::read(text, &path("LUX")).unwrap();
    let out = apply(text, &ops::own_army(text, file(), &m, "army {\n}").unwrap());
    assert!(
        ArmyModel::read(&out, &path("LUX")).unwrap().army.is_some(),
        "{out}"
    );
}

#[test]
fn slots_set_and_clear() {
    let a = army(SETUP);
    let t = &a.data.templates[0];
    // Replace a battalion.
    let n = ops::with_slot(t, Slot::Regiment { col: 0, row: 1 }, Some("cavalry")).unwrap();
    assert_eq!(n.regiments[0], ["infantry", "cavalry", "infantry"]);
    // Below the last of a column: appended to it.
    let n = ops::with_slot(
        t,
        Slot::Regiment { col: 2, row: 4 },
        Some("artillery_brigade"),
    )
    .unwrap();
    assert_eq!(n.regiments[2].len(), 2);
    // An empty column: a new column after the last.
    let n = ops::with_slot(t, Slot::Regiment { col: 4, row: 0 }, Some("anti_tank")).unwrap();
    assert_eq!(n.regiments.len(), 4);
    assert_eq!(n.regiments[3], ["anti_tank"]);
    // Clearing the only battalion of a column removes the column.
    let n = ops::with_slot(t, Slot::Regiment { col: 2, row: 0 }, None).unwrap();
    assert_eq!(n.regiments.len(), 2);
    // Support.
    let n = ops::with_slot(t, Slot::Support(2), Some("signal_company")).unwrap();
    assert_eq!(n.support.len(), 3);
    let n = ops::with_slot(t, Slot::Support(0), None).unwrap();
    assert_eq!(n.support, ["recon"]);
    // Past 5 × 5 / 5 support.
    assert_eq!(
        ops::with_slot(t, Slot::Regiment { col: 5, row: 0 }, Some("x")),
        Err(SlotError::OutOfBounds)
    );
    assert_eq!(
        ops::with_slot(t, Slot::Regiment { col: 0, row: 5 }, Some("x")),
        Err(SlotError::OutOfBounds)
    );
    assert_eq!(
        ops::with_slot(t, Slot::Support(5), Some("x")),
        Err(SlotError::OutOfBounds)
    );
}

#[test]
fn over_full_template_refuses_slots() {
    let text = "setup BEL {\n    army {\n        template Big {\n            regiments = [[a], [a], [a], [a], [a], [a]]\n        }\n    }\n}\n";
    let a = army(text);
    assert_eq!(
        ops::set_slot(
            text,
            file(),
            &a,
            0,
            Slot::Regiment { col: 0, row: 0 },
            Some("b")
        ),
        Err(SlotError::OverFull)
    );
}

#[test]
fn set_slot_rewrites_only_the_list() {
    let a = army(SETUP);
    let op = ops::set_slot(
        SETUP,
        file(),
        &a,
        0,
        Slot::Regiment { col: 3, row: 0 },
        Some("anti_tank_brigade"),
    )
    .unwrap()
    .unwrap();
    let EditOp::ReplaceText { text, .. } = &op else {
        panic!()
    };
    assert_eq!(
        text,
        "[[infantry, infantry, infantry], [infantry, infantry, infantry], [artillery_brigade], [anti_tank_brigade]]"
    );
    let out = apply(SETUP, &op);
    assert_eq!(army(&out).data.templates[0].regiments.len(), 4);
    // Clearing every support company removes the field.
    let a = army(SETUP);
    let op = ops::set_slot(SETUP, file(), &a, 0, Slot::Support(1), None)
        .unwrap()
        .unwrap();
    let out = apply(SETUP, &op);
    let a2 = army(&out);
    let op = ops::set_slot(&out, file(), &a2, 0, Slot::Support(0), None)
        .unwrap()
        .unwrap();
    let out = apply(&out, &op);
    assert!(!out.contains("support ="), "{out}");
    assert!(army(&out).data.templates[0].support.is_empty());
    // And setting one again adds it back.
    let a3 = army(&out);
    let op = ops::set_slot(&out, file(), &a3, 0, Slot::Support(0), Some("recon"))
        .unwrap()
        .unwrap();
    let out = apply(&out, &op);
    assert_eq!(army(&out).data.templates[0].support, ["recon"]);
}

#[test]
fn templates_add_rename_remove() {
    let a = army(SETUP);
    let name = ops::free_template_name(&a, "Infanterie");
    assert_eq!(name, "Infanterie2", "keys are one word");
    let out = apply(SETUP, &ops::add_template(SETUP, file(), &a, &name));
    let a2 = army(&out);
    assert_eq!(a2.data.templates[1].name, "Infanterie2");
    assert!(a2.data.templates[1].regiments.is_empty());
    // Rename: the template and its three divisions, one edit.
    let op = ops::rename_template(SETUP, file(), &a, 0, "Ligne").unwrap();
    let out = apply(SETUP, &op);
    let a3 = army(&out);
    assert_eq!(a3.data.templates[0].name, "Ligne");
    assert!(a3.data.divisions.iter().all(|d| d.template == "Ligne"));
    assert!(ops::rename_template(SETUP, file(), &a, 0, "Infanterie").is_none());
    assert!(
        ops::rename_template(SETUP, file(), &a, 0, "Ligne 1").is_none(),
        "not a key"
    );
    // The name in the game: any text, written as `name`; the key removes it.
    let op = ops::set_template_game_name(SETUP, file(), &a, 0, "Division d'Infanterie").unwrap();
    let named = apply(SETUP, &op);
    assert!(
        named.contains("name = \"Division d'Infanterie\""),
        "{named}"
    );
    assert_eq!(army(&named).game_name(0), "Division d'Infanterie");
    let b = army(&named);
    let op = ops::set_template_game_name(&named, file(), &b, 0, "Infanterie").unwrap();
    assert_eq!(apply(&named, &op), SETUP);
    // Remove a template: its lines go.
    let out = apply(&out, &ops::remove_template(&out, file(), &a3, 0).unwrap());
    assert!(!out.contains("template Ligne"));
    assert!(army(&out).data.templates.is_empty());
    assert!(out.contains("    army {\n        division \"1e"), "{out}");
}

#[test]
fn division_fields() {
    let a = army(SETUP);
    // Replace a value.
    let out = apply(
        SETUP,
        &ops::set_division_field(SETUP, file(), &a, 0, "experience", Some("25%")).unwrap(),
    );
    assert!(out.contains("experience = 25%; equipment"));
    // Remove a value in the middle of a one-line body.
    let out = apply(
        SETUP,
        &ops::set_division_field(SETUP, file(), &a, 0, "experience", None).unwrap(),
    );
    assert!(
        out.contains("at = Province(6446); equipment = 80% }"),
        "{out}"
    );
    // Remove the last value.
    let out = apply(
        SETUP,
        &ops::set_division_field(SETUP, file(), &a, 0, "equipment", None).unwrap(),
    );
    assert!(out.contains("experience = 10% }"), "{out}");
    // Add a value.
    let out = apply(
        SETUP,
        &ops::set_division_field(SETUP, file(), &a, 1, "experience", Some("5%")).unwrap(),
    );
    assert!(
        out.contains("division { template = Infanterie; at = Province(3220); experience = 5% }"),
        "{out}"
    );
    assert_eq!(army(&out).data.divisions[1].experience, Some(0.05));
    // Same value: nothing.
    assert!(ops::set_division_field(SETUP, file(), &a, 0, "experience", Some("10%")).is_none());
}

#[test]
fn division_names() {
    let a = army(SETUP);
    let out = apply(
        SETUP,
        &ops::set_division_name(SETUP, file(), &a, 1, Some("2e Infanterie")).unwrap(),
    );
    assert!(out.contains("division \"2e Infanterie\" { template"));
    let out = apply(
        SETUP,
        &ops::set_division_name(SETUP, file(), &a, 0, None).unwrap(),
    );
    assert!(out.contains("        division { template = Infanterie; at = Province(6446)"));
    let out = apply(
        SETUP,
        &ops::set_division_name(SETUP, file(), &a, 0, Some("Garde")).unwrap(),
    );
    assert_eq!(army(&out).data.divisions[0].name.as_deref(), Some("Garde"));
}

#[test]
fn moving_divisions_is_one_edit() {
    let a = army(SETUP);
    let op = ops::move_divisions(SETUP, file(), &a, &[1, 2], 777).unwrap();
    let out = apply(SETUP, &op);
    let b = army(&out);
    assert_eq!(b.data.divisions[0].province, 6446);
    assert_eq!(b.data.divisions[1].province, 777);
    assert_eq!(b.data.divisions[2].province, 777);
    // Only the two values changed.
    assert_eq!(out.len(), SETUP.len() - 2 * "3220".len() + 2 * "777".len());
    assert!(
        ops::move_divisions(SETUP, file(), &a, &[0], 6446).is_none(),
        "no change"
    );
}

#[test]
fn divisions_add_and_remove() {
    let a = army(SETUP);
    let out = apply(
        SETUP,
        &ops::add_division(SETUP, file(), &a, "Infanterie", 42),
    );
    let b = army(&out);
    assert_eq!(b.data.divisions.len(), 4);
    assert_eq!(b.data.divisions[3].province, 42);
    assert_eq!(b.data.divisions[3].name, None);
    assert!(out.contains(
        "        division { template = Infanterie; at = Province(42) }\n        airWing"
    ));
    let out = apply(&out, &ops::remove_division(&out, file(), &b, 0).unwrap());
    assert_eq!(army(&out).data.divisions.len(), 3);
    assert!(!out.contains("1e Infanterie"));
}

#[test]
fn first_entry_in_an_empty_army() {
    let text = "setup BEL {\n    army {\n    }\n}\n";
    let a = army(text);
    let out = apply(text, &ops::add_division(text, file(), &a, "Inf", 5));
    assert_eq!(
        out,
        "setup BEL {\n    army {\n        division { template = Inf; at = Province(5) }\n    }\n}\n"
    );
    let text = "setup BEL {\n    army { }\n}\n";
    let a = army(text);
    let out = apply(text, &ops::add_template(text, file(), &a, "Inf"));
    assert!(out.contains("    army {\n        template Inf {"), "{out}");
    assert!(out.ends_with("        }\n    }\n}\n"), "{out}");
}

#[test]
fn air_wings_and_production() {
    let a = army(SETUP);
    let out = apply(
        SETUP,
        &ops::set_air_wing_state(SETUP, file(), &a, 0, 7).unwrap(),
    );
    assert!(out.contains("airWing { at = State(7);"));
    let out = apply(
        SETUP,
        &ops::set_air_wing_field(SETUP, file(), &a, 0, "amount", Some("50")).unwrap(),
    );
    assert_eq!(army(&out).data.air_wings[0].amount, 50);
    let wing = AirWingStart {
        state: 9,
        equipment: "cas_equipment_1".into(),
        amount: 12,
        ..Default::default()
    };
    let out = apply(SETUP, &ops::add_air_wing(SETUP, file(), &a, &wing));
    assert_eq!(army(&out).data.air_wings[1], wing);
    let out = apply(SETUP, &ops::remove_air_wing(SETUP, file(), &a, 0).unwrap());
    assert!(army(&out).data.air_wings.is_empty());
    let line = ProductionStart {
        equipment: "artillery_equipment_1".into(),
        factories: 2,
        ..Default::default()
    };
    let out = apply(SETUP, &ops::add_production(SETUP, file(), &a, &line));
    assert_eq!(army(&out).data.production[1], line);
    let out = apply(
        SETUP,
        &ops::set_production_field(SETUP, file(), &a, 0, "factories", Some("5")).unwrap(),
    );
    assert_eq!(army(&out).data.production[0].factories, 5);
    let out = apply(
        SETUP,
        &ops::remove_production(SETUP, file(), &a, 0).unwrap(),
    );
    assert!(army(&out).data.production.is_empty());
}
