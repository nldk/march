mod common;

use common::*;
use march_check::{SavedIds, UNLOCATED, ids_file_name, save_compat, stale_ids};
use march_ir::ir::{IrEffect, IrTrigger};
use march_pdx::PdxOp;
use march_project::ids::IdRegistry;
use std::collections::BTreeSet;

fn saved(p: &march_check::Program) -> SavedIds {
    SavedIds::collect(p, &rules(), &pack())
}

fn sample() -> march_check::Program {
    let mut tree = decl("focusTree", "m__T", sp(0, 100));
    tree.children = vec![
        decl("focus", "m__A", sp(10, 20)),
        decl("focus", "m__B", sp(30, 40)),
    ];
    let e = with_trigger(
        with_effects(
            decl("event", "m.1", sp(200, 300)),
            "immediate",
            vec![
                call("set_flag", "m_flag", sp(210, 220)),
                call("set_flag", "ext_flag", sp(220, 230)),
                IrEffect::SetVar {
                    name: "m__var".into(),
                    value: ident("1"),
                    span: sp(230, 240),
                },
            ],
        ),
        "when",
        IrTrigger::CompareVar {
            name: "m__other".into(),
            op: PdxOp::Gt,
            value: ident("1"),
            span: sp(240, 250),
        },
    );
    let mut p = program(vec![tree, e]);
    p.externals.insert("ext_flag".into());
    p
}

#[test]
fn collect_ids_by_kind() {
    let ids = saved(&sample());
    let kinds: Vec<&str> = ids.ids.keys().map(String::as_str).collect();
    assert_eq!(
        kinds,
        ["event", "flag", "focus", "variable"],
        "focusTree is not saved in these rules"
    );
    assert_eq!(
        ids.ids["focus"],
        BTreeSet::from(["m__A".into(), "m__B".into()])
    );
    assert_eq!(
        ids.ids["flag"],
        BTreeSet::from(["m_flag".into()]),
        "externals are not ours"
    );
    assert_eq!(
        ids.ids["variable"],
        BTreeSet::from(["m__other".into(), "m__var".into()])
    );
}

#[test]
fn ids_json_round_trip() {
    let ids = saved(&sample());
    assert_eq!(SavedIds::from_json(&ids.to_json()).unwrap(), ids);
    assert_eq!(ids_file_name("m"), "m.ids.json");
}

#[test]
fn unchanged_ids_are_quiet() {
    let p = sample();
    assert!(save_compat(&saved(&p), &saved(&p), &p).is_empty());
    assert!(
        save_compat(&SavedIds::default(), &saved(&p), &p).is_empty(),
        "first build"
    );
}

#[test]
fn removed_id_warns() {
    let before = saved(&sample());
    let mut p = sample();
    p.code.items.remove(0); // the focus tree with both focuses
    let diags = save_compat(&before, &saved(&p), &p);
    assert_eq!(diags.len(), 2, "{diags:?}");
    assert!(
        diags
            .iter()
            .all(|d| d.code == "W1130" && d.primary.span == UNLOCATED)
    );
    assert!(
        diags[0].message.contains("focus `m__A`"),
        "{}",
        diags[0].message
    );
    assert!(diags[0].help.as_deref().unwrap().contains("@renamedFrom"));
}

#[test]
fn single_rename_points_at_new_decl() {
    let before = saved(&sample());
    let mut p = sample();
    let march_codegen::Item::Decl { decl, .. } = &mut p.code.items[0] else {
        unreachable!()
    };
    decl.children[1].generated_id = "m__Renamed".into();
    let diags = save_compat(&before, &saved(&p), &p);
    assert_eq!(diags.len(), 1, "{diags:?}");
    assert_eq!(diags[0].code, "W1130");
    assert!(diags[0].message.contains("`m__B`") && diags[0].message.contains("`m__Renamed`"));
    assert_eq!(diags[0].primary.span, sp(30, 40));
}

#[test]
fn stale_registry_entries_warn() {
    let reg = IdRegistry::load("[ids]\n\"ev::A\" = 1\n\"ev::B\" = 2\n").unwrap();
    let used = BTreeSet::from(["ev::A".to_owned()]);
    let diags = stale_ids(&reg, &used, &BTreeSet::new());
    assert!(stale_ids(&reg, &used, &BTreeSet::from(["ev::B".to_owned()])).is_empty());
    assert_eq!(diags.len(), 1);
    assert_eq!(diags[0].code, "W0702");
    assert!(diags[0].message.contains("ev::B") && diags[0].message.contains('2'));
    // Deleting the entry would let another declaration take its number.
    let help = diags[0].help.as_deref().unwrap();
    assert!(!help.contains("delete"), "{help}");
    assert!(help.contains("keep"), "{help}");
}

#[test]
fn compiler_temporaries_are_not_saved() {
    let mut p = sample();
    p.temporaries.insert("m__var".into());
    let ids = saved(&p);
    assert!(!ids.ids["variable"].contains("m__var"), "{ids:?}");
    assert!(ids.ids["variable"].contains("m__other"));
}

#[test]
fn records_the_id_keys_the_build_used() {
    let mut p = sample();
    p.used_id_keys.insert("ev::A".into());
    let ids = saved(&p);
    assert_eq!(ids.used_keys, BTreeSet::from(["ev::A".to_owned()]));
    let back = SavedIds::from_json(&ids.to_json()).unwrap();
    assert_eq!(back, ids);
    // Records written before `used_keys` existed still read.
    let old = SavedIds::from_json(r#"{"ids": {}}"#).unwrap();
    assert!(old.used_keys.is_empty());
}
