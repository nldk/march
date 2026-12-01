//! Inspector actions produce the expected `EditOp`s (fake workspace).

mod common;

use common::*;
use march_edit::EditOp;
use march_gamepack::GamePack;
use march_studio_inspector::BODY;
use march_studio_inspector::actions;
use march_studio_inspector::model::lexicon::Lexicon;
use march_studio_inspector::model::rows::{Mode, Row, parse_block};

const EVENT: &str = "// Hand-written comment stays.\nevent Crisis for Country BEL {\n    title = \"Crisis\"\n    when (stability < 30%)\n\n    option \"Elections\" {\n        aiChance = 5\n        // why\n        stability += 5%\n        fire(Crisis, delay: 30 days)\n    }\n    option \"Ignore\" { warSupport -= 2% }\n    option \"Empty\" {\n    }\n}\n";

const TREE: &str = "focusTree B for BEL {\n    focus A {\n        name = \"A\"\n        reward { politicalPower += 100 }\n    }\n\n    // B comes second\n    focus B requires (A) {\n        name = \"B\"\n    }\n}\n";

fn ev(segs: &[(&str, &str)]) -> march_edit::DeclPath {
    path("e.march", segs)
}

#[test]
fn field_edit_emits_set_field() {
    let mut env = FakeEnv::new("e.march", EVENT);
    let d = ev(&[("event", "Crisis")]);
    assert!(actions::set_field(
        &mut env,
        &d,
        "title",
        Some("\"Big crisis\"".into())
    ));
    assert!(actions::set_field(&mut env, &d, "hidden", None));
    assert_eq!(
        env.ops,
        vec![
            EditOp::SetField {
                decl: d.clone(),
                field: "title".into(),
                value: Some("\"Big crisis\"".into())
            },
            EditOp::SetField {
                decl: d,
                field: "hidden".into(),
                value: None
            },
        ]
    );
}

#[test]
fn clause_and_attribute_edits() {
    let mut env = FakeEnv::new("e.march", EVENT);
    let d = ev(&[("event", "Crisis")]);
    actions::set_clause(&mut env, &d, "when", "stability < 30% && !atWar");
    actions::set_clause(&mut env, &d, "when", "");
    actions::set_attribute(&mut env, &d, "id", Some("12".into()));
    actions::set_attribute(&mut env, &d, "debugOnly", Some(String::new()));
    assert_eq!(
        env.ops[0],
        EditOp::SetClause {
            decl: d.clone(),
            clause: "when".into(),
            expr: Some("stability < 30% && !atWar".into())
        }
    );
    assert_eq!(
        env.ops[1],
        EditOp::SetClause {
            decl: d.clone(),
            clause: "when".into(),
            expr: None
        }
    );
    assert_eq!(
        env.ops[3],
        EditOp::SetAttribute {
            decl: d,
            name: "debugOnly".into(),
            args: Some(String::new())
        }
    );
}

#[test]
fn reward_row_edit_emits_set_block() {
    let mut env = FakeEnv::new("t.march", TREE);
    let a = path("t.march", &[("focusTree", "B"), ("focus", "A")]);
    let (_, v) = actions::load(&env, &a).unwrap();
    let lex = Lexicon::new(pack().data());
    let mut items = parse_block(v.block("reward").unwrap(), Mode::Effect, &lex);
    if let Row::Property { value, .. } = &mut items[0].row {
        *value = "150".into();
    }
    assert!(actions::set_rows(&mut env, &a, "reward", &items));
    assert_eq!(
        env.ops,
        vec![EditOp::SetBlock {
            decl: a,
            block: "reward".into(),
            body: Some("politicalPower += 150".into())
        }]
    );
}

/// The option body is replaced in place; the field and the comment before
/// the statements stay where they are, the rest of the file is untouched.
#[test]
fn option_body_edit_emits_replace_text() {
    let mut env = FakeEnv::new("e.march", EVENT);
    let o = ev(&[("event", "Crisis"), ("option", "Elections")]);
    let (_, v) = actions::load(&env, &o).unwrap();
    assert_eq!(
        v.body,
        "// why\nstability += 5%\nfire(Crisis, delay: 30 days)"
    );
    let new = "// why\nstability += 10%\nfire(Crisis, delay: 30 days)\nif (atWar) {\n    warSupport += 1%\n}";
    assert!(actions::set_statements(&mut env, &o, BODY, new));
    assert!(matches!(env.ops[0], EditOp::ReplaceText { .. }));
    let text = &env.files[std::path::Path::new("e.march")];
    assert_eq!(
        text,
        &EVENT.replace(
            "        // why\n        stability += 5%\n        fire(Crisis, delay: 30 days)\n",
            "        // why\n        stability += 10%\n        fire(Crisis, delay: 30 days)\n        if (atWar) {\n            warSupport += 1%\n        }\n"
        )
    );
}

#[test]
fn one_line_and_empty_bodies() {
    let mut env = FakeEnv::new("e.march", EVENT);
    let ignore = ev(&[("event", "Crisis"), ("option", "Ignore")]);
    assert!(actions::set_statements(
        &mut env,
        &ignore,
        BODY,
        "warSupport -= 3%"
    ));
    assert!(
        env.files[std::path::Path::new("e.march")]
            .contains("option \"Ignore\" { warSupport -= 3% }")
    );
    assert!(actions::set_statements(
        &mut env,
        &ignore,
        BODY,
        "warSupport -= 3%\nstability -= 1%"
    ));
    assert!(env.files[std::path::Path::new("e.march")].contains(
        "    option \"Ignore\" {\n        warSupport -= 3%\n        stability -= 1%\n    }\n"
    ));
    let empty = ev(&[("event", "Crisis"), ("option", "Empty")]);
    assert!(actions::set_statements(
        &mut env,
        &empty,
        BODY,
        "politicalPower += 1"
    ));
    assert!(
        env.files[std::path::Path::new("e.march")]
            .contains("    option \"Empty\" {\n        politicalPower += 1\n    }\n")
    );
    // Removing every statement removes their lines.
    assert!(actions::set_statements(&mut env, &empty, BODY, ""));
    assert!(env.files[std::path::Path::new("e.march")].contains("    option \"Empty\" {\n    }\n"));
    // Every version still parses.
    march_studio_inspector::model::source::Doc::parse(&env.files[std::path::Path::new("e.march")])
        .unwrap();
}

#[test]
fn child_reorder_swaps_text() {
    let mut env = FakeEnv::new("t.march", TREE);
    let tree = path("t.march", &[("focusTree", "B")]);
    assert!(actions::move_child(&mut env, &tree, "focus", 1, true));
    let text = &env.files[std::path::Path::new("t.march")];
    // Comments between the two stay between them.
    assert_eq!(
        text,
        "focusTree B for BEL {\n    focus B requires (A) {\n        name = \"B\"\n    }\n\n    // B comes second\n    focus A {\n        name = \"A\"\n        reward { politicalPower += 100 }\n    }\n}\n"
    );
    // Moving the first child up does nothing.
    assert!(!actions::move_child(&mut env, &tree, "focus", 0, true));
}

#[test]
fn add_and_remove_children() {
    let mut env = FakeEnv::new("t.march", TREE);
    let tree = path("t.march", &[("focusTree", "B")]);
    let new = actions::add_child(&mut env, &tree, "focus").unwrap();
    assert_eq!(
        new.segments.last().unwrap(),
        &("focus".into(), "NewFocus".into())
    );
    assert_eq!(
        env.ops[0],
        EditOp::AddDecl {
            file: "t.march".into(),
            parent: Some(tree.clone()),
            text: "focus NewFocus {\n    name = \"NewFocus\"\n}".into()
        }
    );
    let mut env = FakeEnv::new("e.march", EVENT);
    let e = ev(&[("event", "Crisis")]);
    let opt = actions::add_child(&mut env, &e, "option").unwrap();
    assert_eq!(opt.segments[1].1, "New option");
    assert!(
        matches!(&env.ops[0], EditOp::AddDecl { text, .. } if text == "option \"New option\" {}")
    );
    actions::remove(&mut env, &opt);
    assert_eq!(env.ops[1], EditOp::RemoveDecl { decl: opt });
}

#[test]
fn for_target_and_code_box() {
    let mut env = FakeEnv::new("e.march", EVENT);
    let e = ev(&[("event", "Crisis")]);
    assert!(actions::set_for_target(&mut env, &e, "GER"));
    assert!(env.files[std::path::Path::new("e.march")].contains("event Crisis for Country GER {"));
    let o = ev(&[("event", "Crisis"), ("option", "Ignore")]);
    assert!(actions::replace_decl(
        &mut env,
        &o,
        "option \"Ignore\" {\n    warSupport -= 9%\n}"
    ));
    assert!(
        env.files[std::path::Path::new("e.march")]
            .contains("    option \"Ignore\" {\n        warSupport -= 9%\n    }\n")
    );
    assert!(
        env.files[std::path::Path::new("e.march")].starts_with("// Hand-written comment stays.\n")
    );
}

#[test]
fn broken_file_emits_no_edits() {
    let broken = EVENT.replace("title = \"Crisis\"", "title = )");
    let mut env = FakeEnv::new("e.march", &broken);
    let d = ev(&[("event", "Crisis")]);
    assert!(!actions::set_field(
        &mut env,
        &d,
        "title",
        Some("\"x\"".into())
    ));
    assert!(!actions::set_statements(
        &mut env,
        &ev(&[("event", "Crisis"), ("option", "Ignore")]),
        BODY,
        "x += 1"
    ));
    assert!(env.ops.is_empty());
    assert!(env.errors[0].starts_with("Fix the syntax error first"));
}

#[test]
fn read_only_emits_no_edits() {
    let mut env = FakeEnv::new("e.march", EVENT);
    let d = ev(&[("event", "Crisis")]);
    env.read_only.insert(d.clone());
    assert!(!actions::set_field(
        &mut env,
        &d,
        "title",
        Some("\"x\"".into())
    ));
    assert!(env.ops.is_empty());
    assert_eq!(env.errors.len(), 1);
}
