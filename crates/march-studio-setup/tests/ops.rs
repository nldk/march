//! Model and ops: every gesture is one minimal text edit that re-parses,
//! and "Reset to game" removes exactly that change.

use march_edit::{DeclPath, EditOp};
use march_gamepack::start::Date;
use march_studio_setup::fields::Field;
use march_studio_setup::model::{Op, SetupModel};
use march_studio_setup::ops::{self, Where};
use std::path::PathBuf;

const FILE: &str = "src/setup.march";

fn path(tag: &str) -> DeclPath {
    DeclPath {
        file: PathBuf::from(FILE),
        segments: vec![("setup".into(), tag.into())],
    }
}

fn read(text: &str) -> SetupModel {
    SetupModel::read(text, &path("BEL")).unwrap()
}

/// Applies a text op the way the workspace does (AddDecl appends).
fn apply(text: &str, op: &EditOp) -> String {
    let out = match op {
        EditOp::ReplaceText {
            start,
            end,
            text: t,
            ..
        } => {
            let mut s = text.to_owned();
            s.replace_range(*start as usize..*end as usize, t);
            s
        }
        EditOp::AddDecl { text: t, .. } => {
            if text.trim().is_empty() {
                format!("{t}\n")
            } else {
                format!("{}\n\n{t}\n", text.trim_end())
            }
        }
        other => panic!("unexpected op {other:?}"),
    };
    let (_, diags) = march_syntax::parse(march_diagnostics::FileId(0), &out);
    assert!(
        diags
            .iter()
            .all(|d| d.severity != march_diagnostics::Severity::Error),
        "does not parse:\n{out}\n{diags:?}"
    );
    out
}

const SETUP: &str = "// Belgium\nsetup BEL {\n    capital = State(6)\n    stability = 65%\n    warSupport = 15%\n    politics {\n        ruling = democratic\n        popularity { democratic = 60%; fascism = 15%; communism = 5%; neutrality = 20% }\n    }\n    spirits += [WarEconomy]\n    spirits -= [game.BEL_neutrality_idea]\n    research += [game.infantry_weapons1, game.tech_support]\n    diplomacy {\n        guarantee += [NED, LUX]\n        opinion { NED = 20 }\n    }\n    at \"1939.1.1\" {\n        stability = 55%\n    }\n}\n\nspirit WarEconomy {\n    name = \"War Economy\"\n}\n";

#[test]
fn reads_scalars_and_groups() {
    let m = read(SETUP);
    assert!(m.exists);
    assert_eq!(m.tag, "BEL");
    assert_eq!(m.body.scalar(Field::Stability).unwrap().value, "65%");
    assert_eq!(m.body.scalar(Field::Capital).unwrap().value, "State(6)");
    assert_eq!(m.body.scalar(Field::Ruling).unwrap().value, "democratic");
    let pop: Vec<(String, String)> = m
        .body
        .map(Field::Popularity)
        .into_iter()
        .map(|e| (e.key.clone(), e.value.clone()))
        .collect();
    assert_eq!(pop.len(), 4);
    assert_eq!(pop[0], ("democratic".into(), "60%".into()));
    let ops: Vec<Op> = m.body.map(Field::Opinions).iter().map(|e| e.op).collect();
    assert_eq!(ops, [Op::Set]);
}

#[test]
fn reads_list_ops() {
    let m = read(SETUP);
    let spirits = m.body.entries_at(Field::Spirits.path());
    assert_eq!(spirits.len(), 2);
    assert_eq!(spirits[0].op, Op::Add);
    assert_eq!(spirits[1].op, Op::Sub);
    let removed = spirits[1].items.as_ref().unwrap();
    assert_eq!(removed[0].id(), "BEL_neutrality_idea");
    let g = m.body.entries_at(Field::Guarantees.path());
    assert_eq!(g[0].items.as_ref().unwrap().len(), 2);
}

#[test]
fn reads_at_blocks() {
    let m = read(SETUP);
    let at = m.at_group(Date(1939, 1, 1)).expect("at block");
    assert_eq!(at.body.scalar(Field::Stability).unwrap().value, "55%");
    let layers = m.layers();
    assert_eq!(layers.len(), 2);
    assert_eq!(layers[1].date, Some(Date(1939, 1, 1)));
}

#[test]
fn missing_decl_reads_as_new() {
    let m = SetupModel::read("spirit X {\n}\n", &path("FRA")).unwrap();
    assert!(!m.exists);
    assert_eq!(m.tag, "FRA");
    assert!(m.body.is_empty());
}

#[test]
fn broken_file_is_an_error() {
    assert!(SetupModel::read("setup BEL {\n  stability = \n", &path("BEL")).is_err());
}

#[test]
fn set_replaces_value_in_place() {
    let m = read(SETUP);
    let op = ops::set_scalar(SETUP, &m, Where::Base, Field::Stability, "70%").unwrap();
    let out = apply(SETUP, &op);
    assert_eq!(out, SETUP.replacen("stability = 65%", "stability = 70%", 1));
    assert!(ops::set_scalar(SETUP, &m, Where::Base, Field::Stability, "65%").is_none());
}

#[test]
fn set_inserts_into_existing_group() {
    let m = read(SETUP);
    let op = ops::set_scalar(SETUP, &m, Where::Base, Field::ElectionFrequency, "48").unwrap();
    let out = apply(SETUP, &op);
    assert!(
        out.contains("        ruling = democratic\n        popularity { democratic = 60%; fascism = 15%; communism = 5%; neutrality = 20% }\n        electionFrequency = 48\n    }"),
        "{out}"
    );
    let m2 = read(&out);
    assert_eq!(
        m2.body.scalar(Field::ElectionFrequency).unwrap().value,
        "48"
    );
}

#[test]
fn set_creates_group() {
    let text = "setup BEL {\n    stability = 65%\n}\n";
    let m = read(text);
    let op = ops::set_scalar(text, &m, Where::Base, Field::Ruling, "fascism").unwrap();
    let out = apply(text, &op);
    assert_eq!(
        out,
        "setup BEL {\n    stability = 65%\n    politics {\n        ruling = fascism\n    }\n}\n"
    );
    // A later bookmark gets its own `at` block.
    let m = read(&out);
    let op = ops::set_scalar(
        &out,
        &m,
        Where::At(Date(1939, 1, 1)),
        Field::Stability,
        "40%",
    )
    .unwrap();
    let out2 = apply(&out, &op);
    assert!(
        out2.contains("    at \"1939.1.1\" {\n        stability = 40%\n    }\n}"),
        "{out2}"
    );
}

#[test]
fn set_into_empty_setup() {
    let text = "setup BEL {}\n";
    let m = read(text);
    let op = ops::set_scalar(text, &m, Where::Base, Field::Convoys, "40").unwrap();
    assert_eq!(apply(text, &op), "setup BEL {\n    convoys = 40\n}\n");
}

#[test]
fn first_edit_creates_the_setup() {
    let text = "spirit X {\n}\n";
    let m = SetupModel::read(text, &path("BEL")).unwrap();
    let op = ops::set_scalar(text, &m, Where::Base, Field::Ruling, "fascism").unwrap();
    assert!(matches!(op, EditOp::AddDecl { parent: None, .. }));
    let out = apply(text, &op);
    assert!(
        out.ends_with("setup BEL {\n    politics {\n        ruling = fascism\n    }\n}\n"),
        "{out}"
    );
}

#[test]
fn reset_to_game_removes_only_that_change() {
    let m = read(SETUP);
    let e = m.body.scalar(Field::Stability).unwrap();
    let out = apply(SETUP, &ops::reset(SETUP, &m, e));
    assert_eq!(out, SETUP.replacen("    stability = 65%\n", "", 1));
    // The 1939 change stays.
    let m2 = read(&out);
    assert!(m2.at_group(Date(1939, 1, 1)).is_some());
    // An entry on a shared line takes its `;`; the rest stays.
    let op = ops::set_map_key(SETUP, &m, Where::Base, Field::Opinions, "NED", None).unwrap();
    let out = apply(SETUP, &op);
    assert!(!out.contains("opinion"), "an emptied block goes: {out}");
    assert!(out.contains("guarantee += [NED, LUX]"));
    // The only entry of an `at` block: the block goes too.
    let at = m.at_group(Date(1939, 1, 1)).unwrap();
    let e = at.body.scalar(Field::Stability).unwrap();
    let out = apply(SETUP, &ops::reset(SETUP, &m, e));
    assert_eq!(
        out,
        SETUP.replacen(
            "    at \"1939.1.1\" {\n        stability = 55%\n    }\n",
            "",
            1
        )
    );
}

#[test]
fn reset_field_takes_both_list_lines() {
    let m = read(SETUP);
    let op = ops::reset_field(SETUP, &m, Where::Base, Field::Spirits).unwrap();
    let out = apply(SETUP, &op);
    assert_eq!(
        out,
        SETUP.replacen(
            "    spirits += [WarEconomy]\n    spirits -= [game.BEL_neutrality_idea]\n",
            "",
            1
        )
    );
    let op = ops::reset_field(SETUP, &m, Where::Base, Field::Popularity).unwrap();
    let out = apply(SETUP, &op);
    assert!(!out.contains("popularity"), "{out}");
    assert!(out.contains("ruling = democratic"));
}

#[test]
fn shared_line_entry_removal() {
    let text = "setup BEL {\n    politics { ruling = x; electionFrequency = 48 }\n}\n";
    let m = read(text);
    let e = m.body.scalar(Field::Ruling).unwrap();
    assert_eq!(
        apply(text, &ops::reset(text, &m, e)),
        "setup BEL {\n    politics { electionFrequency = 48 }\n}\n"
    );
    let e = m.body.scalar(Field::ElectionFrequency).unwrap();
    assert_eq!(
        apply(text, &ops::reset(text, &m, e)),
        "setup BEL {\n    politics { ruling = x }\n}\n"
    );
}

#[test]
fn list_add_and_remove() {
    let m = read(SETUP);
    // Removing a mod-added item takes it out of the `+=` list.
    let op = ops::remove_item(
        SETUP,
        &m,
        Where::Base,
        Field::Research,
        "game.tech_support",
        true,
    )
    .unwrap();
    let out = apply(SETUP, &op);
    assert!(
        out.contains("research += [game.infantry_weapons1]\n"),
        "{out}"
    );
    // Removing a game item adds it to the `-=` list.
    let op = ops::remove_item(
        SETUP,
        &m,
        Where::Base,
        Field::Spirits,
        "game.BEL_divided",
        true,
    )
    .unwrap();
    let out = apply(SETUP, &op);
    assert!(
        out.contains("spirits -= [game.BEL_neutrality_idea, game.BEL_divided]"),
        "{out}"
    );
    // Adding back a removed item takes it out of the `-=` list.
    let op = ops::add_item(
        SETUP,
        &m,
        Where::Base,
        Field::Spirits,
        "game.BEL_neutrality_idea",
    )
    .unwrap();
    let out = apply(SETUP, &op);
    assert!(!out.contains("spirits -="), "{out}");
    assert!(out.contains("spirits += [WarEconomy]"));
    // A new list line when there is none.
    let op = ops::add_item(SETUP, &m, Where::Base, Field::Flags, "rework_active").unwrap();
    let out = apply(SETUP, &op);
    assert!(out.contains("    flags += [rework_active]\n"), "{out}");
    // Into a nested block.
    let op = ops::add_item(SETUP, &m, Where::Base, Field::Guarantees, "FRA").unwrap();
    assert!(apply(SETUP, &op).contains("guarantee += [NED, LUX, FRA]"));
    let op = ops::add_item(SETUP, &m, Where::Base, Field::Puppets, "LUX").unwrap();
    assert!(apply(SETUP, &op).contains("        puppet += [LUX]\n"));
    // Nothing to do.
    assert!(ops::add_item(SETUP, &m, Where::Base, Field::Spirits, "WarEconomy").is_none());
    assert!(ops::remove_item(SETUP, &m, Where::Base, Field::Spirits, "Absent", false).is_none());
}

#[test]
fn map_blocks() {
    let m = read(SETUP);
    let entries = vec![
        ("democratic".to_owned(), "58%".to_owned()),
        ("fascism".to_owned(), "17%".to_owned()),
        ("communism".to_owned(), "5%".to_owned()),
        ("neutrality".to_owned(), "20%".to_owned()),
    ];
    let op = ops::set_map(SETUP, &m, Where::Base, Field::Popularity, &entries).unwrap();
    let out = apply(SETUP, &op);
    assert!(out.contains(
        "popularity { democratic = 58%; fascism = 17%; communism = 5%; neutrality = 20% }"
    ));
    let op = ops::set_map_key(SETUP, &m, Where::Base, Field::Opinions, "GER", Some("-10")).unwrap();
    let out = apply(SETUP, &op);
    assert!(out.contains("opinion { NED = 20; GER = -10 }"), "{out}");
    let op = ops::set_map_key(
        SETUP,
        &m,
        Where::Base,
        Field::Variables,
        "neutrality_points",
        Some("10"),
    )
    .unwrap();
    let out = apply(SETUP, &op);
    assert!(
        out.contains("    variables {\n        neutrality_points = 10\n    }\n"),
        "{out}"
    );
}

#[test]
fn new_setups_go_next_to_the_others() {
    let f = |s: &str| PathBuf::from(s);
    assert_eq!(
        ops::setup_file(&[f("src/setup.march")], &[f("src/main.march")]),
        f("src/setup.march")
    );
    assert_eq!(
        ops::setup_file(&[], &[f("src/a.march"), f("src/main.march")]),
        f("src/main.march")
    );
    assert_eq!(ops::setup_file(&[], &[f("src/a.march")]), f("src/a.march"));
    assert_eq!(ops::setup_file(&[], &[]), f("src/main.march"));
}

#[test]
fn combined_steps_are_one_edit() {
    let m = read(SETUP);
    let steps: Vec<ops::Step<'_>> = vec![
        Box::new(|t, m| ops::add_item(t, m, Where::Base, Field::Guarantees, "FRA")),
        Box::new(|t, m| ops::remove_item(t, m, Where::Base, Field::Guarantees, "LUX", false)),
        Box::new(|t, m| ops::set_scalar(t, m, Where::Base, Field::Convoys, "40")),
    ];
    let op = ops::combine(SETUP, &m, &steps).unwrap();
    let out = apply(SETUP, &op);
    assert!(out.contains("guarantee += [NED, FRA]"), "{out}");
    assert!(out.contains("    convoys = 40\n"), "{out}");
    // A new setup: one declaration with every change.
    let text = "spirit X {\n}\n";
    let m = SetupModel::read(text, &path("BEL")).unwrap();
    let op = ops::combine(text, &m, &steps).unwrap();
    let out = apply(text, &op);
    assert!(
        out.ends_with(
            "setup BEL {\n    diplomacy {\n        guarantee += [FRA]\n    }\n    convoys = 40\n}\n"
        ),
        "{out}"
    );
}
