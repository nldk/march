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

/// The option's loose statements are `march-edit`'s `body` block.
#[test]
fn option_body_edit_emits_set_block_body() {
    let mut env = FakeEnv::new("e.march", EVENT);
    let o = ev(&[("event", "Crisis"), ("option", "Elections")]);
    let (_, v) = actions::load(&env, &o).unwrap();
    // The comment above the first statement stays outside (march-edit's
    // `body` runs from the first statement to the last).
    assert_eq!(v.body, "stability += 5%\nfire(Crisis, delay: 30 days)");
    let new = "stability += 10%\nfire(Crisis, delay: 30 days)";
    assert!(actions::set_statements(&mut env, &o, BODY, new));
    assert_eq!(
        env.ops,
        vec![EditOp::SetBlock {
            decl: o,
            block: "body".into(),
            body: Some(new.into())
        }]
    );
}

/// With the real workspace: the option body is replaced, the field and
/// the hand-written comments stay, the rest of the file is untouched.
#[test]
fn option_body_edit_in_real_workspace() {
    let mut env = WsEnv::new("e.march", EVENT);
    let o = path(
        "src/e.march",
        &[("event", "Crisis"), ("option", "Elections")],
    );
    let new = "stability += 10%\n// then\nfire(Crisis, delay: 30 days)\nif (atWar) {\n    warSupport += 1%\n}";
    assert!(
        actions::set_statements(&mut env, &o, BODY, new),
        "{:?}",
        env.errors
    );
    let text = env.text("src/e.march");
    assert!(
        text.starts_with("// Hand-written comment stays.\n"),
        "{text}"
    );
    assert!(
        text.contains(
            "        aiChance = 5\n        // why\n        stability += 10%\n        // then\n"
        ),
        "{text}"
    );
    assert!(text.contains("        stability += 10%\n"), "{text}");
    assert!(
        text.contains("        if (atWar) {\n            warSupport += 1%\n        }\n"),
        "{text}"
    );
    assert!(
        text.contains("    option \"Ignore\" { warSupport -= 2% }\n"),
        "{text}"
    );
    // Rows read back what was written.
    let (_, v) = actions::load(&env, &o).unwrap();
    assert_eq!(v.body, new);
}

#[test]
fn empty_body_and_unnamed_children() {
    let mut env = WsEnv::new("e.march", EVENT);
    let empty = path("src/e.march", &[("event", "Crisis"), ("option", "Empty")]);
    assert!(
        actions::set_statements(&mut env, &empty, BODY, "politicalPower += 1"),
        "{:?}",
        env.errors
    );
    let (_, v) = actions::load(&env, &empty).unwrap();
    assert_eq!(v.body, "politicalPower += 1");
    // `expect { … }` children are rewritten as text.
    let mut env = FakeEnv::new(
        "t.march",
        "test T for BEL {\n    expect { politicalPower >= 50 }\n    expect {\n        stability > 10%\n    }\n}\n",
    );
    let second = path("t.march", &[("test", "T"), ("expect", "#2")]);
    assert!(actions::set_statements(
        &mut env,
        &second,
        BODY,
        "stability > 20%\natWar"
    ));
    assert!(matches!(env.ops[0], EditOp::ReplaceText { .. }));
    assert_eq!(
        env.files[std::path::Path::new("t.march")],
        "test T for BEL {\n    expect { politicalPower >= 50 }\n    expect {\n        stability > 20%\n        atWar\n    }\n}\n"
    );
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

/// Inspector actions applied by the real workspace: each changes only its
/// node; rows and chips read back what was written.
#[test]
fn inspector_actions_in_real_workspace() {
    let mut env = WsEnv::new("t.march", TREE);
    let b = path("src/t.march", &[("focusTree", "B"), ("focus", "B")]);
    let a = path("src/t.march", &[("focusTree", "B"), ("focus", "A")]);
    assert!(actions::set_field(
        &mut env,
        &b,
        "time",
        Some("35 days".into())
    ));
    assert!(actions::set_clause(&mut env, &b, "requires", "A || C"));
    assert!(actions::set_clause(
        &mut env,
        &b,
        "available",
        "!atWar && stability > 20%"
    ));
    assert!(actions::set_statements(
        &mut env,
        &a,
        "reward",
        "politicalPower += 150\ncapital.civilianFactories += 1"
    ));
    assert!(env.errors.is_empty(), "{:?}", env.errors);
    let text = env.text("src/t.march");
    assert!(text.contains("    // B comes second\n"), "{text}");
    let (_, v) = actions::load(&env, &b).unwrap();
    assert_eq!(v.field("time"), Some("35 days"));
    assert_eq!(v.clause("requires"), Some("A || C"));
    assert_eq!(v.clause("available"), Some("!atWar && stability > 20%"));
    let (_, v) = actions::load(&env, &a).unwrap();
    assert_eq!(
        v.block("reward"),
        Some("politicalPower += 150\ncapital.civilianFactories += 1")
    );
    // An edit march-edit refuses is reported, not applied.
    assert!(!actions::set_field(
        &mut env,
        &b,
        "time",
        Some("35 days +".into())
    ));
    assert_eq!(env.errors.len(), 1);
}
