mod common;
use common::*;
use march_syntax::ast::*;

fn item0(src: &str) -> Item {
    parse_ok(src).items.into_iter().next().expect("one item")
}

fn decl0(src: &str) -> String {
    match item0(src).kind {
        ItemKind::Declaration(d) => decl(&d),
        k => panic!("not a declaration: {k:?}"),
    }
}

#[test]
fn construct_schema_name_ident_and_adds_object() {
    let it = item0("construct state {\n name ident\n adds object State numbered\n body: patch\n}");
    let ItemKind::Construct(c) = it.kind else {
        panic!()
    };
    assert!(matches!(
        c.entries[0].kind,
        SchemaEntryKind::Name(SchemaName::Ident)
    ));
    assert!(matches!(
        &c.entries[1].kind,
        SchemaEntryKind::AddsObject { kind, numbered: true } if kind.text == "State"
    ));
}

#[test]
fn a_state_declaration_and_a_state_variable() {
    // `state` is a construct keyword only where a declaration starts.
    assert!(matches!(
        item0("state Kempen { name = \"Kempen\" }").kind,
        ItemKind::Declaration(_)
    ));
    let it = item0("effect f() { let state = BEL.capital\n state.addCoreOf(NED) }");
    assert!(matches!(it.kind, ItemKind::Function(_)));
}

// --- §8.2a parser decisions --------------------------------------------------

#[test]
fn field_entry() {
    assert_eq!(entries("title = \"Hi\""), vec!["field title = \"Hi\""]);
}

#[test]
fn equality_is_not_a_field() {
    assert_eq!(entries("a == b"), vec!["stmt (== a b)"]);
}

#[test]
fn named_block_entry() {
    assert_eq!(
        entries("reward { politicalPower += 1 }"),
        vec!["block reward {politicalPower AddAssign 1}"]
    );
}

#[test]
fn nested_declaration_entries() {
    assert_eq!(
        entries(
            "option \"Good\" { politicalPower += 50 }\nfocus Infra requires (start) { name = \"x\" }"
        ),
        vec![
            "decl option \"Good\" {stmt politicalPower AddAssign 50}",
            "decl focus Infra requires(start) {field name = \"x\"}"
        ]
    );
}

#[test]
fn clause_or_call_entries() {
    assert_eq!(
        entries("available (!atWar)\nIndustryBranch(State(6), Industry)\nfire(X, delay: 3 days)"),
        vec![
            "coc available((! atWar))",
            "coc IndustryBranch((call State 6), Industry)",
            "coc fire(X, delay:(Days 3))"
        ]
    );
}

#[test]
fn call_followed_by_more_is_statement() {
    assert_eq!(entries("f(x).g()"), vec!["stmt (call (. (call f x) g))"]);
}

#[test]
fn other_statements_are_stmt_entries() {
    assert_eq!(
        entries("a.b += 1\nlet x = 1\nif (a) { b() }"),
        vec![
            "stmt a.b AddAssign 1",
            "stmt let x = 1",
            "stmt if a {(call b)}"
        ]
    );
}

#[test]
fn header_clause_without_name() {
    assert_eq!(
        entries("focus requires (X) { }"),
        vec!["decl focus requires(X) {}"]
    );
}

#[test]
fn header_clauses_with_bool_refs() {
    assert_eq!(
        entries("focus F requires (A && (B || C)) excludes (D) {}"),
        vec!["decl focus F requires((&& A (|| B C))) excludes(D) {}"]
    );
}

#[test]
fn bodyless_declaration() {
    assert_eq!(entries("child focus"), vec!["decl child focus"]);
}

#[test]
fn body_level_comptime_and_cond_group() {
    assert_eq!(
        entries("comptime { a() }\n@if(debug) { x = 1 }"),
        vec!["comptime {(call a)}", "@if debug {field x = 1}"]
    );
}

#[test]
fn entry_attributes_on_own_lines() {
    assert_eq!(
        entries("@id(\"x\")\n@layout(below: Root)\nfocus F {}"),
        vec!["@id(\"x\") @layout(below:Root) decl focus F {}"]
    );
}

// --- `for` clause ----------------------------------------------------------

#[test]
fn for_type_and_target() {
    assert_eq!(
        decl0("event E for Country BEL {}"),
        "decl event E for [Country] BEL {}"
    );
}

#[test]
fn for_single_path() {
    assert_eq!(
        decl0("focusTree T for BEL {}"),
        "decl focusTree T for [BEL] {}"
    );
}

#[test]
fn for_call_target() {
    assert_eq!(
        decl0("event E for State(6) {}"),
        "decl event E for [] (call State 6) {}"
    );
}

#[test]
fn for_type_then_call_target() {
    assert_eq!(
        decl0("event E for State State(6) {}"),
        "decl event E for [State] (call State 6) {}"
    );
}

#[test]
fn for_type_then_clause() {
    assert_eq!(
        decl0("event E for Country when (!atWar) {}"),
        "decl event E for [Country] when((! atWar)) {}"
    );
}

#[test]
fn for_type_target_then_clause() {
    assert_eq!(
        decl0("event E for Country BEL when (x) {}"),
        "decl event E for [Country] BEL when(x) {}"
    );
}

// --- items -------------------------------------------------------------------

#[test]
fn imports() {
    let f = parse_ok("import events.belgium\nimport focus_utils.layout.{IndustryBranch, place}");
    let ItemKind::Import(a) = &f.items[0].kind else {
        panic!()
    };
    assert_eq!(path(&a.path), "events.belgium");
    assert!(a.names.is_none());
    let ItemKind::Import(b) = &f.items[1].kind else {
        panic!()
    };
    assert_eq!(path(&b.path), "focus_utils.layout");
    assert_eq!(
        b.names
            .as_ref()
            .unwrap()
            .iter()
            .map(|i| i.text.as_str())
            .collect::<Vec<_>>(),
        vec!["IndustryBranch", "place"]
    );
}

#[test]
fn pub_const() {
    let it = item0("pub const Max: Int = 3");
    assert!(it.public);
    let ItemKind::Const(c) = it.kind else {
        panic!()
    };
    assert_eq!(c.name.text, "Max");
    assert_eq!(ty(c.ty.as_ref().unwrap()), "Int");
    assert_eq!(expr(&c.value), "3");
}

#[test]
fn functions() {
    let f = parse_ok(
        "effect g(state: State, amount: Int = 1) { }\ntrigger t() -> Bool { return true }\ncomptime fn c(x: Int) -> Days { return x days }",
    );
    let kinds: Vec<_> = f
        .items
        .iter()
        .map(|i| match &i.kind {
            ItemKind::Function(fd) => (
                fd.kind,
                fd.name.text.clone(),
                fd.params.len(),
                fd.ret.as_ref().map(ty),
            ),
            k => panic!("{k:?}"),
        })
        .collect();
    assert_eq!(
        kinds,
        vec![
            (FnKind::Effect, "g".into(), 2, None),
            (FnKind::Trigger, "t".into(), 0, Some("Bool".into())),
            (FnKind::Comptime, "c".into(), 1, Some("Days".into())),
        ]
    );
    let ItemKind::Function(g) = &f.items[0].kind else {
        panic!()
    };
    assert_eq!(expr(g.params[1].default.as_ref().unwrap()), "1");
}

#[test]
fn class_with_base_and_entries() {
    let it = item0(
        "class C(s: State, f: Focus) : B(s, f) {\n comptime fn m() -> Int { return 1 }\n const K = 2\n focus X { }\n Other(s)\n}",
    );
    let ItemKind::Class(c) = it.kind else {
        panic!()
    };
    assert_eq!(c.name.text, "C");
    assert_eq!(c.params.len(), 2);
    let base = c.base.unwrap();
    assert_eq!(base.name.text, "B");
    assert_eq!(base.args.len(), 2);
    assert!(matches!(c.entries[0], ClassEntry::Function { .. }));
    assert!(matches!(c.entries[1], ClassEntry::Const { .. }));
    let ClassEntry::Body(e) = &c.entries[2] else {
        panic!()
    };
    assert_eq!(entry(e), "decl focus X {}");
    let ClassEntry::Body(e) = &c.entries[3] else {
        panic!()
    };
    assert_eq!(entry(e), "coc Other(s)");
}

#[test]
fn extend_block() {
    let it = item0("extend Country {\n var r: Percent = 0%\n var q: Int\n effect m(l: Int) { }\n}");
    let ItemKind::Extend(e) = it.kind else {
        panic!()
    };
    assert_eq!(ty(&e.ty), "Country");
    assert_eq!(e.entries.len(), 3);
    let ExtendEntry::Var {
        name,
        ty: t,
        default,
        ..
    } = &e.entries[0]
    else {
        panic!()
    };
    assert_eq!((name.text.as_str(), ty(t).as_str()), ("r", "Percent"));
    assert_eq!(expr(default.as_ref().unwrap()), "pct:0");
    let ExtendEntry::Var { default, .. } = &e.entries[1] else {
        panic!()
    };
    assert!(default.is_none());
    assert!(matches!(e.entries[2], ExtendEntry::Function { .. }));
}

#[test]
fn construct_schema() {
    let it = item0(
        "construct focus for Country {\n name id prefixed\n defines Focus\n layout\n field name: String\n field time: Days = 70 days\n clause requires: refs Focus\n clause available: trigger\n block reward: effect in Country\n block cond: trigger\n body: decls\n child option many\n child x\n lower with hook \"focus\"\n}\nconstruct e for scope { name id numeric\n name text\n name none\n lower with comptime fn a.b }",
    );
    let ItemKind::Construct(c) = it.kind else {
        panic!()
    };
    assert_eq!(c.keyword.text, "focus");
    let Some(ConstructFor::Type(t)) = &c.for_kind else {
        panic!()
    };
    assert_eq!(ty(t), "Country");
    let k: Vec<String> = c
        .entries
        .iter()
        .map(|e| format!("{:?}", strip(&e.kind)))
        .collect();
    assert_eq!(k.len(), 13);
    assert!(matches!(
        c.entries[0].kind,
        SchemaEntryKind::Name(SchemaName::IdPrefixed)
    ));
    assert!(matches!(&c.entries[1].kind, SchemaEntryKind::Defines(i) if i.text == "Focus"));
    assert!(matches!(c.entries[2].kind, SchemaEntryKind::Layout));
    assert!(matches!(
        &c.entries[3].kind,
        SchemaEntryKind::Field { default: None, .. }
    ));
    assert!(matches!(
        &c.entries[4].kind,
        SchemaEntryKind::Field {
            default: Some(_),
            ..
        }
    ));
    assert!(matches!(
        &c.entries[5].kind,
        SchemaEntryKind::Clause {
            kind: ClauseSchemaKind::Refs(_),
            ..
        }
    ));
    assert!(matches!(
        &c.entries[6].kind,
        SchemaEntryKind::Clause {
            kind: ClauseSchemaKind::Trigger,
            ..
        }
    ));
    assert!(matches!(
        &c.entries[7].kind,
        SchemaEntryKind::Block {
            ctx: Context::Effect,
            scope: Some(_),
            ..
        }
    ));
    assert!(matches!(
        &c.entries[8].kind,
        SchemaEntryKind::Block {
            ctx: Context::Trigger,
            scope: None,
            ..
        }
    ));
    assert!(matches!(
        c.entries[9].kind,
        SchemaEntryKind::Body(BodyContext::Decls)
    ));
    assert!(matches!(
        &c.entries[10].kind,
        SchemaEntryKind::Child {
            count: Some(ChildCount::Many),
            ..
        }
    ));
    assert!(matches!(
        &c.entries[11].kind,
        SchemaEntryKind::Child { count: None, .. }
    ));
    assert!(matches!(
        &c.entries[12].kind,
        SchemaEntryKind::Lower(LowerWith::Hook(_))
    ));

    let f = parse_ok(
        "construct e for scope { name id numeric\n name text\n name none\n lower with comptime fn a.b }",
    );
    let ItemKind::Construct(c) = &f.items[0].kind else {
        panic!()
    };
    assert!(matches!(c.for_kind, Some(ConstructFor::AnyScope)));
    assert!(matches!(
        c.entries[0].kind,
        SchemaEntryKind::Name(SchemaName::IdNumeric)
    ));
    assert!(matches!(
        c.entries[1].kind,
        SchemaEntryKind::Name(SchemaName::Text)
    ));
    assert!(matches!(
        c.entries[2].kind,
        SchemaEntryKind::Name(SchemaName::None)
    ));
    assert!(
        matches!(&c.entries[3].kind, SchemaEntryKind::Lower(LowerWith::Comptime(p)) if path(p) == "a.b")
    );
}

/// `name text optional`: display text that may be left out (army `division`).
#[test]
fn schema_name_text_optional() {
    let f = parse_ok("construct d { name text optional\n name text\n field optional: Int = 1 }");
    let ItemKind::Construct(c) = &f.items[0].kind else {
        panic!()
    };
    assert!(matches!(
        c.entries[0].kind,
        SchemaEntryKind::Name(SchemaName::TextOptional)
    ));
    assert!(matches!(
        c.entries[1].kind,
        SchemaEntryKind::Name(SchemaName::Text)
    ));
    assert_eq!(c.entries.len(), 3);
    let text = "construct d {\n    name text optional\n}\n";
    assert_eq!(march_syntax::format(text).unwrap(), text);
}

/// `from target`: the field typing `from`.
#[test]
fn schema_from_entry() {
    let f = parse_ok("construct d { field target: T = None\n from target }");
    let ItemKind::Construct(c) = &f.items[0].kind else {
        panic!()
    };
    assert!(matches!(&c.entries[1].kind, SchemaEntryKind::From(i) if i.text == "target"));
}

/// `scopes by object`: the body's scopes come from the named object's data.
#[test]
fn schema_scopes_by_object() {
    let f = parse_ok("construct on { name object OnAction\n scopes by object\n body: effect }");
    let ItemKind::Construct(c) = &f.items[0].kind else {
        panic!()
    };
    assert!(matches!(
        &c.entries[1].kind,
        SchemaEntryKind::ScopesByObject
    ));
    let text = "construct on {\n    name object OnAction\n    scopes by object\n}\n";
    assert_eq!(march_syntax::format(text).unwrap(), text);
}

/// `name object T`: the name is a game object of enum `T`.
#[test]
fn schema_name_object() {
    let f = parse_ok("construct x { name object GameDecisionCategory\n child d many }");
    let ItemKind::Construct(c) = &f.items[0].kind else {
        panic!()
    };
    assert!(matches!(
        &c.entries[0].kind,
        SchemaEntryKind::Name(SchemaName::Object(t)) if t.text == "GameDecisionCategory"
    ));
}

fn strip(k: &SchemaEntryKind) -> &'static str {
    match k {
        SchemaEntryKind::Name(_) => "name",
        _ => "other",
    }
}

#[test]
fn construct_without_for() {
    let ItemKind::Construct(c) = item0("construct x { body: none }").kind else {
        panic!()
    };
    assert!(c.for_kind.is_none());
    assert!(matches!(
        c.entries[0].kind,
        SchemaEntryKind::Body(BodyContext::None)
    ));
}

#[test]
fn externs() {
    let f = parse_ok(
        "extern event KrCrisis = \"kaiserreich.123\"\nextern flag f: Country\nextern idea I",
    );
    let ItemKind::Extern(a) = &f.items[0].kind else {
        panic!()
    };
    assert_eq!(
        (a.kind.text.as_str(), a.name.text.as_str()),
        ("event", "KrCrisis")
    );
    assert_eq!(strlit(a.game_name.as_ref().unwrap()), "\"kaiserreich.123\"");
    let ItemKind::Extern(b) = &f.items[1].kind else {
        panic!()
    };
    assert_eq!(ty(b.ty.as_ref().unwrap()), "Country");
    let ItemKind::Extern(c) = &f.items[2].kind else {
        panic!()
    };
    assert!(c.game_name.is_none() && c.ty.is_none());
}

#[test]
fn static_assert_and_comptime() {
    let f = parse_ok("static assert(X <= 3, \"too\")\nstatic assert(Y)\ncomptime { let a = 1 }");
    let ItemKind::StaticAssert(a) = &f.items[0].kind else {
        panic!()
    };
    assert_eq!(expr(&a.cond), "(<= X 3)");
    assert!(a.message.is_some());
    let ItemKind::StaticAssert(b) = &f.items[1].kind else {
        panic!()
    };
    assert!(b.message.is_none());
    let ItemKind::Comptime(b) = &f.items[2].kind else {
        panic!()
    };
    assert_eq!(block(b), "{let a = 1}");
}

#[test]
fn top_level_raw_with_file() {
    let it = item0("@file(\"common/x.txt\")\nparadox {\n a = b\n}");
    assert_eq!(it.attrs[0].name.text, "file");
    assert!(matches!(it.kind, ItemKind::Raw(_)));
    assert_eq!(it.span.start, 0);
}

#[test]
fn top_level_raw_without_file_is_e0107() {
    assert_eq!(codes("paradox { a = b }"), vec!["E0107"]);
}

#[test]
fn unknown_attribute_is_e0106() {
    assert_eq!(codes("@frobnicate\neffect f() {}"), vec!["E0106"]);
}

#[test]
fn item_cond_group() {
    let it = item0("@if(mod(\"kr\")) {   // comment\n effect a() {}\n const B = 1\n}");
    let ItemKind::CondGroup(g) = it.kind else {
        panic!()
    };
    assert_eq!(expr(&g.cond), "(call mod \"kr\")");
    assert_eq!(g.contents.len(), 2);
}

#[test]
fn attribute_on_same_line_as_item() {
    let it = item0("@inline effect f() {}");
    assert_eq!(it.attrs.len(), 1);
}

#[test]
fn doc_comments_are_items_at_top_level() {
    let f = parse_ok("/// Docs here\neffect f() {\n /// inner\n a()\n}");
    assert_eq!(f.items.len(), 2);
    let ItemKind::DocComment(d) = &f.items[0].kind else {
        panic!()
    };
    assert_eq!(d.text, "Docs here");
}

#[test]
fn source_file_span_covers_text() {
    let f = parse_ok("const A = 1\n");
    assert_eq!((f.span.start, f.span.end), (0, 12));
}

// --- recovery ------------------------------------------------------------------

#[test]
fn recovery_bad_statement_keeps_rest() {
    let (f, d) = parse("effect f() {\n a += )\n b += 1\n}\neffect g() {}");
    assert_eq!(d.iter().map(|d| d.code).collect::<Vec<_>>(), vec!["E0102"]);
    assert_eq!(f.items.len(), 2);
    let ItemKind::Function(func) = &f.items[0].kind else {
        panic!()
    };
    assert_eq!(
        func.body.stmts.iter().map(stmt).collect::<Vec<_>>(),
        vec!["b AddAssign 1"]
    );
}

#[test]
fn recovery_bad_item_keeps_rest() {
    let (f, d) = parse("+ + +\nconst A = 1\n) } ]\nconst B = 2");
    assert!(d.iter().all(|d| d.code == "E0102"));
    assert!(!d.is_empty());
    assert_eq!(f.items.len(), 2);
}

#[test]
fn recovery_unclosed_block_terminates() {
    let (f, d) = parse("effect f() {\n if (a {\n");
    assert!(!d.is_empty());
    assert_eq!(f.items.len(), 1);
}

#[test]
fn recovery_garbage_terminates() {
    for src in [
        "{{{{",
        "}}}}",
        "((((",
        "@",
        "@if(",
        "event",
        "event E for",
        "focus F requires (",
        "class",
        "construct x {",
        "extend",
        "import",
        "import a.{",
        "static",
        "\"",
        "paradox {",
        "effect f( {",
        "let",
        "fn",
        "@if(x) {",
        "a.b.",
        "const X = [1, 2",
        "pub",
    ] {
        let _ = parse(src);
        let _ = parse(&format!("event E {{\n{src}\n}}"));
        let _ = parse(&format!("effect f() {{\n{src}\n}}"));
    }
}

#[test]
fn unterminated_raw_block_reports_e0101() {
    let c = codes("effect broken() {\n paradox {\n set_country_flag = \"oops}\"\n");
    assert!(c.contains(&"E0101"), "{c:?}");
}

#[test]
fn construct_modifier_block() {
    let it = item0("construct spirit {\n block modifiers: modifier\n}");
    let ItemKind::Construct(c) = it.kind else {
        panic!()
    };
    assert!(matches!(
        &c.entries[0].kind,
        SchemaEntryKind::Block {
            ctx: Context::Modifier,
            scope: None,
            ..
        }
    ));
}

#[test]
fn pub_nested_declaration_and_extend_members_parse() {
    let (file, diags) = march_syntax::parse(
        march_diagnostics::FileId(0),
        "focusTree T for BEL {\n    pub focus A { }\n    focus B { }\n}\nextend Country {\n    pub var x: Int = 0\n    effect f() { }\n}\n",
    );
    assert!(diags.is_empty(), "{diags:#?}");
    let march_syntax::ast::ItemKind::Declaration(tree) = &file.items[0].kind else {
        panic!()
    };
    let publics: Vec<bool> = tree
        .body
        .as_ref()
        .unwrap()
        .iter()
        .map(|e| match &e.kind {
            march_syntax::ast::BodyEntryKind::Nested(g) => g.public,
            _ => panic!(),
        })
        .collect();
    assert_eq!(publics, [true, false]);
    let march_syntax::ast::ItemKind::Extend(e) = &file.items[1].kind else {
        panic!()
    };
    assert!(matches!(
        e.entries[0],
        march_syntax::ast::ExtendEntry::Var { public: true, .. }
    ));
    assert!(matches!(
        e.entries[1],
        march_syntax::ast::ExtendEntry::Function { public: false, .. }
    ));
}

#[test]
fn pub_without_declaration_is_an_error() {
    let (_, diags) = march_syntax::parse(
        march_diagnostics::FileId(0),
        "focusTree T for BEL {\n    pub x = 1\n}\n",
    );
    assert!(diags.iter().any(|d| d.code == "E0102"), "{diags:#?}");
}
