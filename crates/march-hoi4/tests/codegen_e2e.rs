//! The hooks plugged into track C's code generation with the real pack.

use common::ir::*;
use march_codegen::{CodegenInput, Item, generate};
use march_ir::construct::{
    BodyCtx, ConstructRegistry, ConstructSchema, ForKind, Lowering, NameKind,
};
use march_ir::ir::{IrBlock, IrClause, IrScopeRef, RefExpr};

mod common;

fn schema(keyword: &str, hook: &str) -> ConstructSchema {
    ConstructSchema {
        form: Default::default(),
        namespace: "hoi4".into(),
        keyword: keyword.into(),
        for_kind: ForKind::AnyScope,
        name: NameKind::IdNumeric,
        defines: None,
        fields: vec![],
        clauses: vec![],
        blocks: vec![],
        body: BodyCtx::Decls,
        children: vec![],
        layout: false,
        from_field: None,
        lowering: Lowering::Hook(hook.into()),
        span: sp(0),
        body_map: None,
        sections: Vec::new(),
    }
}

#[test]
fn events_and_tree_through_codegen() {
    let pack = march_hoi4::Hoi4Pack::bundled().unwrap();
    let mut registry = ConstructRegistry::default();
    registry.register(schema("event", "event")).unwrap();
    registry.register(schema("focusTree", "focusTree")).unwrap();

    let event = |id: &str, title: &str| {
        let mut e = decl("event", id);
        e.for_scope = Some("Country".into());
        e.for_target = Some(IrScopeRef::Literal("BEL".into()));
        e.fields.insert("title".into(), text(title));
        let mut o = decl("option", "");
        o.blocks.insert("body".into(), IrBlock::Effect(vec![pp(1)]));
        e.children.push(o);
        e
    };
    let mut tree = decl("focusTree", "m__Belgium");
    tree.for_target = Some(IrScopeRef::Literal("BEL".into()));
    let mut a = decl("focus", "m__A");
    a.fields.insert("name".into(), text("A"));
    let mut b = decl("focus", "m__B");
    b.fields.insert("name".into(), text("B"));
    b.clauses.insert(
        "requires".into(),
        IrClause::Refs(RefExpr::Id("m__A".into())),
    );
    tree.children = vec![a, b];

    let input = CodegenInput {
        mod_id: "m".into(),
        items: vec![
            Item::Decl {
                decl: event("m.1", "One"),
                loc: vec![loc("m.1.title", "One"), loc("m.1.option1", "OK")],
            },
            Item::Decl {
                decl: tree,
                loc: vec![loc("m__A.name", "A"), loc("m__B.name", "B")],
            },
            Item::Decl {
                decl: event("m.2", "Two"),
                loc: vec![loc("m.2.title", "Two"), loc("m.2.option1", "OK")],
            },
        ],
        ..CodegenInput::default()
    };
    let out = generate(&input, &registry, &pack);
    assert!(out.diagnostics.is_empty(), "{:?}", out.diagnostics);
    let file = |path: &str| {
        let f = out
            .files
            .iter()
            .find(|f| f.path == path)
            .unwrap_or_else(|| {
                panic!(
                    "{path} missing: {:?}",
                    out.files.iter().map(|f| &f.path).collect::<Vec<_>>()
                )
            });
        String::from_utf8_lossy(&f.bytes).into_owned()
    };
    let events = file("events/m_events.txt");
    assert!(events.contains("country_event = {\n\tid = m.1\n"));
    assert!(events.contains("country_event = {\n\tid = m.2\n"));
    assert!(events.starts_with("add_namespace = m\n"), "{events}");
    assert_eq!(events.matches("add_namespace").count(), 1, "{events}");
    let tree = file("common/national_focus/m_Belgium.txt");
    assert!(tree.contains("\t\tid = m__B\n"));
    let loc = file("localisation/english/m_l_english.yml");
    for key in [" m.1.title:", " m.1.option1:", " m__A:", " m__B:"] {
        assert!(loc.contains(key), "{key} missing in\n{loc}");
    }
    // The focusTree hook re-keys its focuses' texts (`replaces_loc`).
    assert!(!loc.contains(" m__A.name:"), "{loc}");
}

#[test]
fn hook_lint_warnings_reach_codegen_diagnostics() {
    let pack = march_hoi4::Hoi4Pack::bundled().unwrap();
    let mut registry = ConstructRegistry::default();
    registry.register(schema("focusTree", "focusTree")).unwrap();
    let input = CodegenInput {
        mod_id: "m".into(),
        items: vec![Item::Decl {
            decl: decl("focusTree", "m__Nobody"),
            loc: vec![],
        }],
        ..CodegenInput::default()
    };
    let out = generate(&input, &registry, &pack);
    let codes: Vec<&str> = out.diagnostics.iter().map(|d| d.code).collect();
    assert_eq!(codes, ["W1316"]);
    assert!(
        out.files
            .iter()
            .any(|f| f.path == "common/national_focus/m_Nobody.txt")
    );
}
