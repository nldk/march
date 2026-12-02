use march_diagnostics::{FileId, Span};
use march_ir::construct::*;
use march_ir::types::*;

#[test]
fn unit_assignability() {
    use UnitKind::*;
    assert!(Type::Int(None).is_assignable_to(&Type::Fixed(None)));
    assert!(
        !Type::Int(None).is_assignable_to(&Type::Fixed(Percent)),
        "stability += 5"
    );
    assert!(Type::Fixed(Percent).is_assignable_to(&Type::Fixed(Percent)));
    assert!(Type::Int(Days).is_assignable_to(&Type::Int(Days)));
    assert!(
        !Type::Int(None).is_assignable_to(&Type::Int(Days)),
        "time = 70"
    );
    assert!(!Type::Fixed(None).is_assignable_to(&Type::Int(None)));
    assert!(Type::Scope("Country".into()).is_assignable_to(&Type::Scope("Country".into())));
    assert!(!Type::Scope("State".into()).is_assignable_to(&Type::Scope("Country".into())));
    assert!(
        Type::List(Box::new(Type::Int(None)))
            .is_assignable_to(&Type::List(Box::new(Type::Fixed(None))))
    );
}

#[test]
fn type_display() {
    assert_eq!(Type::Fixed(UnitKind::Percent).to_string(), "Percent");
    assert_eq!(Type::Int(UnitKind::Days).to_string(), "Days");
    assert_eq!(
        Type::List(Box::new(Type::Ref("Focus".into()))).to_string(),
        "List<Focus>"
    );
}

fn schema(namespace: &str, keyword: &str) -> ConstructSchema {
    ConstructSchema {
        namespace: namespace.into(),
        keyword: keyword.into(),
        for_kind: ForKind::None,
        name: NameKind::IdPrefixed,
        defines: None,
        fields: vec![],
        clauses: vec![],
        blocks: vec![],
        body: BodyCtx::None,
        children: vec![],
        layout: false,
        from_field: None,
        lowering: Lowering::Hook("widget".into()),
        span: Span::new(FileId(0), 0, 1),
        body_map: None,
        sections: Vec::new(),
    }
}

#[test]
fn registry_duplicate() {
    let mut reg = ConstructRegistry::default();
    reg.register(schema("game", "widget")).unwrap();
    let err = reg.register(schema("game", "widget")).unwrap_err();
    assert_eq!(err.code, "E0801");
}

#[test]
fn registry_resolve() {
    let mut reg = ConstructRegistry::default();
    reg.register(schema("game", "widget")).unwrap();
    assert!(reg.resolve(&["game"], "widget").is_some());
    assert!(reg.resolve(&["game"], "gadget").is_none());
    assert!(reg.resolve(&["other"], "widget").is_none());
    // first namespace in the search path that has the keyword wins
    reg.register(schema("other", "widget")).unwrap();
    assert_eq!(
        reg.resolve(&["other", "game"], "widget").unwrap().namespace,
        "other"
    );
}

#[test]
fn variable_comparison_and_lowering_output() {
    use march_ir::ir::*;
    use march_pdx::{PdxNode, PdxOp, PdxValue};
    let span = Span::new(FileId(0), 0, 1);
    let cmp = IrTrigger::CompareVar {
        name: "m__warReadiness".into(),
        op: PdxOp::Ge,
        value: IrArg::Const(PdxValue::Int(1)),
        span,
    };
    assert!(matches!(cmp, IrTrigger::CompareVar { .. }));
    let out = LoweringOutput {
        files: vec![OutputFile {
            path: "events/m.txt".into(),
            nodes: vec![PdxNode::raw("x = y")],
        }],
        loc: vec![IrLoc {
            key: "m.1.title".into(),
            text: "T".into(),
            span,
        }],
        ..Default::default()
    };
    assert_eq!(out.files[0].path, "events/m.txt");
}

#[test]
fn registry_iterates_in_keyword_order() {
    let mut reg = ConstructRegistry::default();
    reg.register(schema("game", "widget")).unwrap();
    reg.register(schema("game", "gadget")).unwrap();
    let kws: Vec<_> = reg.iter().map(|s| s.keyword.as_str()).collect();
    assert_eq!(kws, vec!["gadget", "widget"]);
}

#[test]
fn extend_var() {
    use march_ir::ir::*;
    use march_pdx::PdxValue;
    let span = Span::new(FileId(0), 0, 1);
    let v = IrVar {
        name: "m__warReadiness".into(),
        scope: "Country".into(),
        ty: Type::Fixed(UnitKind::Percent),
        default: IrArg::Const(PdxValue::Int(0)),
        span,
    };
    assert_eq!(v.scope, "Country");
}
