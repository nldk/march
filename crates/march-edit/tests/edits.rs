//! Field, clause, block and attribute edits rewrite only their node.

mod common;

use common::*;
use march_edit::{EditError, EditOp};

/// Hand-written code with comments and unusual spacing.
const HAND: &str = "// Belgium's tree -- hand written, keep my style!
focusTree Belgium for BEL {
    /* industry first */
    focus Industry {
        name   =   \"Industrial Effort\"   // the big one
        time = 70 days
        reward {
            politicalPower    += 100   // generous
        }
    }


    focus Army requires (Industry) {   // second
      name = \"Army\"
      reward { warSupport += 5% }
    }
}
";

fn set_field(seg: &[(&str, &str)], field: &str, value: Option<&str>) -> EditOp {
    EditOp::SetField {
        decl: decl(seg),
        field: field.into(),
        value: value.map(Into::into),
    }
}

const ARMY: &[(&str, &str)] = &[("focusTree", "Belgium"), ("focus", "Army")];
const INDUSTRY: &[(&str, &str)] = &[("focusTree", "Belgium"), ("focus", "Industry")];

#[test]
fn untouched_text_is_byte_identical() {
    let (_tmp, mut ws) = single(HAND);
    ws.apply(set_field(INDUSTRY, "time", Some("35   days")))
        .unwrap();
    let after = main_text(&ws);
    let node = "time = 70 days";
    let at = HAND.find(node).unwrap();
    assert_eq!(&after[..at], &HAND[..at]);
    assert_eq!(
        &after[at + "time = 35 days".len()..],
        &HAND[at + node.len()..]
    );
    assert!(after.contains("        time = 35 days\n"));
    // Comments and odd spacing elsewhere are untouched.
    assert!(after.contains("name   =   \"Industrial Effort\"   // the big one"));
    assert!(after.contains("politicalPower    += 100   // generous"));
    assert!(after.contains("      name = \"Army\""));
    assert!(ws.document(&main_file()).unwrap().dirty);
}

#[test]
fn set_existing_field_reprints_only_that_entry() {
    let (_tmp, mut ws) = single(HAND);
    ws.apply(set_field(INDUSTRY, "name", Some("\"Industry!\"")))
        .unwrap();
    let after = main_text(&ws);
    assert_eq!(
        after,
        HAND.replace(
            "name   =   \"Industrial Effort\"   //",
            "name = \"Industry!\"   //"
        )
    );
    assert!(after.contains("name = \"Industry!\"   // the big one"));
}

#[test]
fn add_field_after_last_field() {
    let (_tmp, mut ws) = single(HAND);
    ws.apply(set_field(ARMY, "time", Some("35 days"))).unwrap();
    let after = main_text(&ws);
    assert_eq!(
        after,
        HAND.replace(
            "      name = \"Army\"\n",
            "      name = \"Army\"\n      time = 35 days\n"
        )
    );
    assert!(after.contains("      name = \"Army\"\n      time = 35 days\n      reward"));
}

#[test]
fn add_field_to_empty_and_bodyless_decls() {
    let (_tmp, mut ws) = single("focusTree T for BEL {\n    focus A {\n    }\n    focus B\n}\n");
    ws.apply(set_field(
        &[("focusTree", "T"), ("focus", "A")],
        "time",
        Some("7 days"),
    ))
    .unwrap();
    ws.apply(set_field(
        &[("focusTree", "T"), ("focus", "B")],
        "name",
        Some("\"B\""),
    ))
    .unwrap();
    assert_eq!(
        main_text(&ws),
        "focusTree T for BEL {\n    focus A {\n        time = 7 days\n    }\n    focus B {\n        name = \"B\"\n    }\n}\n"
    );
}

#[test]
fn add_field_to_one_line_decl() {
    let src = "event E for Country BEL {\n    title = \"T\"\n    option \"OK\" { politicalPower += 1 }\n}\n";
    let (_tmp, mut ws) = single(src);
    ws.apply(set_field(
        &[("event", "E"), ("option", "OK")],
        "aiChance",
        Some("10"),
    ))
    .unwrap();
    assert_eq!(
        main_text(&ws),
        "event E for Country BEL {\n    title = \"T\"\n    option \"OK\" {\n        aiChance = 10\n        politicalPower += 1\n    }\n}\n"
    );
}

#[test]
fn remove_field_removes_its_line_and_comment() {
    let (_tmp, mut ws) = single(HAND);
    ws.apply(set_field(INDUSTRY, "name", None)).unwrap();
    let after = main_text(&ws);
    assert_eq!(
        after,
        HAND.replace(
            "        name   =   \"Industrial Effort\"   // the big one\n",
            ""
        )
    );
    // Removing what is not there changes nothing.
    ws.apply(set_field(INDUSTRY, "name", None)).unwrap();
    assert_eq!(main_text(&ws), after);
}

#[test]
fn invalid_value_is_refused() {
    let (_tmp, mut ws) = single(HAND);
    for bad in ["70 days {", "", "1\nfoo = 2", "= 3"] {
        let r = ws.apply(set_field(INDUSTRY, "time", Some(bad)));
        assert!(matches!(r, Err(EditError::Invalid(_))), "{bad:?}: {r:?}");
    }
    let r = ws.apply(set_field(INDUSTRY, "not a name", Some("1")));
    assert!(matches!(r, Err(EditError::Invalid(_))), "{r:?}");
    assert_eq!(main_text(&ws), HAND);
    assert!(!ws.document(&main_file()).unwrap().dirty);
}

#[test]
fn unknown_declaration_is_not_found() {
    let (_tmp, mut ws) = single(HAND);
    let p = decl(&[("focusTree", "Belgium"), ("focus", "Navy")]);
    let r = ws.apply(EditOp::SetField {
        decl: p.clone(),
        field: "time".into(),
        value: Some("1 days".into()),
    });
    assert_eq!(r, Err(EditError::NotFound(p)));
}

#[test]
fn set_header_clause_and_remove() {
    let (_tmp, mut ws) = single(HAND);
    let op = |expr: Option<&str>| EditOp::SetClause {
        decl: decl(ARMY),
        clause: "requires".into(),
        expr: expr.map(Into::into),
    };
    ws.apply(op(Some("Industry ||   Navy"))).unwrap();
    assert!(
        main_text(&ws).contains("    focus Army requires (Industry ||   Navy) {   // second\n")
    );
    ws.apply(op(None)).unwrap();
    assert!(main_text(&ws).contains("    focus Army {   // second\n"));
    // A new `refs` clause goes into the header.
    ws.apply(EditOp::SetClause {
        decl: decl(ARMY),
        clause: "excludes".into(),
        expr: Some("Industry".into()),
    })
    .unwrap();
    assert!(main_text(&ws).contains("    focus Army excludes (Industry) {   // second\n"));
}

#[test]
fn set_body_clause() {
    let src = include_str!("../../../examples/valid/focus_tree_basic.march");
    let (_tmp, mut ws) = single(src);
    let alliance = &[("focusTree", "Belgium"), ("focus", "Alliance")];
    let op = |seg: &[(&str, &str)], expr: Option<&str>| EditOp::SetClause {
        decl: decl(seg),
        clause: "available".into(),
        expr: expr.map(Into::into),
    };
    ws.apply(op(alliance, Some("!atWar && stability > 50%")))
        .unwrap();
    assert!(main_text(&ws).contains("        available (!atWar && stability > 50%)\n"));
    // Trigger clauses are added in the body, after the fields.
    let fortify = &[("focusTree", "Belgium"), ("focus", "Fortify")];
    ws.apply(op(fortify, Some("!atWar"))).unwrap();
    assert!(
        main_text(&ws)
            .contains("        time = 35 days\n        available (!atWar)\n        reward")
    );
    ws.apply(op(alliance, None)).unwrap();
    assert!(!main_text(&ws).contains("stability > 50%"));
}

#[test]
fn set_block_replaces_and_keeps_one_line_style() {
    let (_tmp, mut ws) = single(HAND);
    let op = |seg: &[(&str, &str)], body: Option<&str>| EditOp::SetBlock {
        decl: decl(seg),
        block: "reward".into(),
        body: body.map(Into::into),
    };
    ws.apply(op(ARMY, Some("warSupport += 10%"))).unwrap();
    assert!(main_text(&ws).contains("      reward { warSupport += 10% }\n"));
    ws.apply(op(
        INDUSTRY,
        Some("politicalPower += 50\n  stability   += 5%"),
    ))
    .unwrap();
    assert!(main_text(&ws).contains(
        "        reward {\n            politicalPower += 50\n            stability += 5%\n        }\n"
    ));
    // Untouched: the Army focus and comments.
    assert!(main_text(&ws).contains("    focus Army requires (Industry) {   // second\n"));
    ws.apply(op(ARMY, None)).unwrap();
    assert!(!main_text(&ws).contains("warSupport"));
    let r = ws.apply(op(ARMY, Some("} focus Evil {")));
    assert!(matches!(r, Err(EditError::Invalid(_))), "{r:?}");
}

#[test]
fn add_block_after_fields() {
    let (_tmp, mut ws) =
        single("focusTree T for BEL {\n    focus A {\n        name = \"A\"\n    }\n}\n");
    ws.apply(EditOp::SetBlock {
        decl: decl(&[("focusTree", "T"), ("focus", "A")]),
        block: "reward".into(),
        body: Some("politicalPower += 1\nif (atWar) { stability += 1% }".into()),
    })
    .unwrap();
    assert_eq!(
        main_text(&ws),
        "focusTree T for BEL {\n    focus A {\n        name = \"A\"\n        reward {\n            politicalPower += 1\n            if (atWar) { stability += 1% }\n        }\n    }\n}\n"
    );
}

#[test]
fn set_option_body() {
    let src = include_str!("../../../examples/valid/event_basic.march");
    let (_tmp, mut ws) = single(src);
    let good = &[("event", "BelgiumPeace"), ("option", "Good")];
    ws.apply(EditOp::SetBlock {
        decl: decl(good),
        block: "body".into(),
        body: Some("politicalPower += 75\nstability += 1%".into()),
    })
    .unwrap();
    assert!(main_text(&ws).contains(
        "    option \"Good\" {\n        politicalPower += 75\n        stability += 1%\n    }\n"
    ));
    let (_tmp, mut ws) = single(
        "event E for Country BEL {\n    title = \"T\"\n    option \"OK\" { politicalPower += 1 }\n}\n",
    );
    let ok = &[("event", "E"), ("option", "OK")];
    ws.apply(EditOp::SetBlock {
        decl: decl(ok),
        block: "body".into(),
        body: Some("politicalPower += 2".into()),
    })
    .unwrap();
    assert!(main_text(&ws).contains("    option \"OK\" { politicalPower += 2 }\n"));
    ws.apply(EditOp::SetBlock {
        decl: decl(ok),
        block: "body".into(),
        body: Some("politicalPower += 2\nstability += 1%".into()),
    })
    .unwrap();
    assert!(main_text(&ws).contains(
        "    option \"OK\" {\n        politicalPower += 2\n        stability += 1%\n    }\n"
    ));
}

#[test]
fn attribute_add_replace_remove() {
    let (_tmp, mut ws) = single(HAND);
    let op = |args: Option<&str>| EditOp::SetAttribute {
        decl: decl(ARMY),
        name: "layout".into(),
        args: args.map(Into::into),
    };
    ws.apply(op(Some("dx: 1, dy: 0"))).unwrap();
    assert!(
        main_text(&ws)
            .contains("\n    @layout(dx: 1, dy: 0)\n    focus Army requires (Industry) {")
    );
    ws.apply(op(Some("x: 3, y: 2"))).unwrap();
    assert!(main_text(&ws).contains("\n    @layout(x: 3, y: 2)\n    focus Army"));
    ws.apply(EditOp::SetAttribute {
        decl: decl(ARMY),
        name: "id".into(),
        args: Some("\"army\"".into()),
    })
    .unwrap();
    assert!(main_text(&ws).contains("    @layout(x: 3, y: 2)\n    @id(\"army\")\n    focus Army"));
    ws.apply(op(None)).unwrap();
    assert!(main_text(&ws).contains("\n\n\n    @id(\"army\")\n    focus Army"));
    ws.apply(EditOp::SetAttribute {
        decl: decl(ARMY),
        name: "debugOnly".into(),
        args: Some(String::new()),
    })
    .unwrap();
    assert!(main_text(&ws).contains("    @id(\"army\")\n    @debugOnly\n    focus Army"));
    let r = ws.apply(op(Some("x: 1) @id(2")));
    assert!(matches!(r, Err(EditError::Invalid(_))), "{r:?}");
}

#[test]
fn crlf_file_keeps_crlf() {
    let src = include_str!("../../../examples/valid/crlf_bom.march");
    assert!(src.contains("\r\n"));
    let (_tmp, mut ws) = single(src);
    let tree = ws
        .decls()
        .into_iter()
        .find(|d| d.keyword == "event" || d.keyword == "focus")
        .expect("a declaration");
    ws.apply(EditOp::SetField {
        decl: tree.path.clone(),
        field: "march_edit_test".into(),
        value: Some("1".into()),
    })
    .unwrap();
    let after = main_text(&ws);
    assert!(after.starts_with('\u{feff}'));
    assert!(after.contains("march_edit_test = 1\r\n"), "{after:?}");
    assert_eq!(after.matches('\n').count(), after.matches("\r\n").count());
}

#[test]
fn tab_indented_file_keeps_tabs() {
    let (_tmp, mut ws) = single("focusTree T for BEL {\n\tfocus A {\n\t\tname = \"A\"\n\t}\n}\n");
    ws.apply(EditOp::SetBlock {
        decl: decl(&[("focusTree", "T"), ("focus", "A")]),
        block: "reward".into(),
        body: Some("politicalPower += 1\nstability += 1%".into()),
    })
    .unwrap();
    assert_eq!(
        main_text(&ws),
        "focusTree T for BEL {\n\tfocus A {\n\t\tname = \"A\"\n\t\treward {\n\t\t\tpoliticalPower += 1\n\t\t\tstability += 1%\n\t\t}\n\t}\n}\n"
    );
}
