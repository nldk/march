use march_diagnostics::{FileId, Span};
use march_syntax::ast::*;

fn sp(start: u32, end: u32) -> Span {
    Span::new(FileId(0), start, end)
}

fn ident(text: &str, start: u32) -> Ident {
    Ident {
        text: text.into(),
        span: sp(start, start + text.len() as u32),
    }
}

/// `event E for Country BEL { title = "T" option "O" { politicalPower += 50 } }`
fn sample() -> SourceFile {
    let assign = Stmt {
        attrs: vec![],
        kind: StmtKind::Assign {
            target: Expr {
                kind: ExprKind::Path(vec![ident("politicalPower", 50)]),
                span: sp(50, 64),
            },
            op: AssignOp::AddAssign,
            value: Expr {
                kind: ExprKind::Int(50),
                span: sp(68, 70),
            },
        },
        span: sp(50, 70),
    };
    let option = GenericDecl {
        public: false,
        extend: false,
        keyword: ident("option", 37),
        name: Some(DeclName::Str(StrLit {
            parts: vec![StrPart::Text("O".into())],
            span: sp(44, 47),
        })),
        for_clause: None,
        clauses: vec![],
        body: Some(vec![BodyEntry {
            attrs: vec![],
            kind: BodyEntryKind::Stmt(assign),
            span: sp(50, 70),
        }]),
        span: sp(37, 72),
    };
    let event = GenericDecl {
        public: false,
        extend: false,
        keyword: ident("event", 0),
        name: Some(DeclName::Ident(ident("E", 6))),
        for_clause: Some(ForClause {
            path: vec![ident("Country", 12)],
            target: Some(Expr {
                kind: ExprKind::Path(vec![ident("BEL", 20)]),
                span: sp(20, 23),
            }),
            span: sp(8, 23),
        }),
        clauses: vec![],
        body: Some(vec![
            BodyEntry {
                attrs: vec![],
                kind: BodyEntryKind::Field {
                    key: ident("title", 26),
                    value: Expr {
                        kind: ExprKind::Str(StrLit {
                            parts: vec![StrPart::Text("T".into())],
                            span: sp(34, 37),
                        }),
                        span: sp(34, 37),
                    },
                },
                span: sp(26, 37),
            },
            BodyEntry {
                attrs: vec![],
                kind: BodyEntryKind::Nested(option),
                span: sp(37, 72),
            },
        ]),
        span: sp(0, 74),
    };
    SourceFile {
        items: vec![Item {
            attrs: vec![],
            public: false,
            kind: ItemKind::Declaration(event),
            span: sp(0, 74),
        }],
        span: sp(0, 74),
    }
}

#[test]
fn ast_roundtrip() {
    let file = sample();
    let json = serde_json::to_string(&file).unwrap();
    let back: SourceFile = serde_json::from_str(&json).unwrap();
    assert_eq!(file, back);
    insta::assert_json_snapshot!(file);
}
