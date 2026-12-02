//! Rows and declarations over the example corpus, with the HOI4 pack data.

mod common;

use common::*;
use march_edit::DeclPath;
use march_gamepack::GamePack;
use march_ir::construct::{BlockCtx, BodyCtx, ClauseKind};
use march_studio_inspector::model::catalog::{Catalog, Template};
use march_studio_inspector::model::conds::{Cond, RefsModel, parse_cond_list, print_cond_list};
use march_studio_inspector::model::lexicon::Lexicon;
use march_studio_inspector::model::rows::{Mode, Row, parse_block, print_block};
use march_studio_inspector::model::source::{Doc, SourceError, block_inner};
use march_syntax::ast::ItemKind;
use std::path::PathBuf;

fn lex() -> Lexicon {
    Lexicon::new(pack().data())
}

/// Every declaration path of a document, depth first.
fn all_paths(doc: &Doc, file: &str) -> Vec<DeclPath> {
    let schemas = schemas();
    let mut out = Vec::new();
    let mut stack: Vec<DeclPath> = doc
        .top_level()
        .into_iter()
        .map(|seg| DeclPath {
            file: PathBuf::from(file),
            segments: vec![seg],
        })
        .collect();
    while let Some(p) = stack.pop() {
        let v = doc.view(&p, &schemas).unwrap();
        for c in &v.children {
            let mut q = p.clone();
            q.segments.push((c.keyword.clone(), c.segment.clone()));
            stack.push(q);
        }
        out.push(p);
    }
    out
}

/// (description, statements text, mode) of every block, body and function
/// body in the corpus.
fn corpus_blocks() -> Vec<(String, String, Mode)> {
    let schemas = schemas();
    let mut out = Vec::new();
    for (name, text) in examples() {
        let doc = Doc::parse_with(&text, &schemas).unwrap();
        for p in all_paths(&doc, &name) {
            let v = doc.view(&p, &schemas).unwrap();
            let Some(schema) = schemas.get(&v.keyword) else {
                continue;
            };
            for (b, stmts) in &v.blocks {
                let mode = match schema.blocks.iter().find(|x| &x.name == b).unwrap().ctx {
                    BlockCtx::Effect => Mode::Effect,
                    BlockCtx::Trigger => Mode::Trigger,
                    BlockCtx::Modifier | BlockCtx::Map => Mode::Modifier,
                };
                out.push((format!("{name} {p:?} block {b}"), stmts.clone(), mode));
            }
            let body_mode = match schema.body {
                BodyCtx::Effect => Some(Mode::Effect),
                BodyCtx::Trigger => Some(Mode::Trigger),
                _ => None,
            };
            if let Some(mode) = body_mode
                && !v.body.is_empty()
            {
                out.push((format!("{name} {p:?} body"), v.body.clone(), mode));
            }
        }
        // Function bodies.
        let (file, _) = march_syntax::parse(march_diagnostics::FileId(0), &doc.canon);
        for it in &file.items {
            if let ItemKind::Function(f) = &it.kind {
                let mode = match f.kind {
                    march_syntax::ast::FnKind::Trigger => continue,
                    _ => Mode::Effect,
                };
                out.push((
                    format!("{name} fn {}", f.name.text),
                    block_inner(&doc.canon, f.body.span),
                    mode,
                ));
            }
        }
    }
    out
}

#[test]
fn effect_rows_round_trip_examples() {
    let lex = lex();
    let blocks = corpus_blocks();
    assert!(blocks.len() >= 25, "{}", blocks.len());
    let mut structured = 0;
    for (what, text, mode) in &blocks {
        let items = parse_block(text, *mode, &lex);
        assert_eq!(&print_block(&items), text, "{what}: {items:#?}");
        structured += items
            .iter()
            .filter(|i| !matches!(i.row, Row::Code(_) | Row::Comment(_)))
            .count();
    }
    // Most corpus statements are rows, not code.
    assert!(structured >= 25, "{structured}");
}

#[test]
fn corpus_rows_are_recognised() {
    let lex = lex();
    let text = &examples()
        .into_iter()
        .find(|(n, _)| n == "event_conditions.march")
        .unwrap()
        .1;
    let doc = Doc::parse(text).unwrap();
    let opt = path(
        "event_conditions.march",
        &[
            ("event", "CrisisInBrussels"),
            ("option", "Call new elections"),
        ],
    );
    let v = doc.view(&opt, &schemas()).unwrap();
    let items = parse_block(&v.body, Mode::Effect, &lex);
    assert!(matches!(&items[0].row, Row::If { branches, els: Some(_) } if branches.len() == 2));
    let ignore = path(
        "event_conditions.march",
        &[("event", "CrisisInBrussels"), ("option", "Ignore it")],
    );
    let v = doc.view(&ignore, &schemas()).unwrap();
    let items = parse_block(&v.body, Mode::Effect, &lex);
    assert!(matches!(&items[0].row, Row::Property { name, .. } if name == "warSupport"));
    assert!(
        matches!(&items[1].row, Row::Call { name, args, .. } if name == "fire" && args.len() == 2)
    );
}

#[test]
fn condition_rows_round_trip_examples() {
    let schemas = schemas();
    let lex = lex();
    let mut checked = 0;
    for (name, text) in examples() {
        let doc = Doc::parse_with(&text, &schemas).unwrap();
        for p in all_paths(&doc, &name) {
            let v = doc.view(&p, &schemas).unwrap();
            let Some(schema) = schemas.get(&v.keyword) else {
                continue;
            };
            for (c, expr) in &v.clauses {
                let Some(cs) = schema.clauses.iter().find(|x| &x.name == c) else {
                    continue;
                };
                checked += 1;
                match &cs.kind {
                    ClauseKind::Trigger => {
                        let conds = parse_cond_list(expr, &lex);
                        assert_eq!(&print_cond_list(&conds), expr, "{name} {p:?} {c}");
                        // Only calls of the project's own trigger functions are code.
                        for c in &conds {
                            if let Cond::Code(t) = c {
                                assert!(t.starts_with("isStrong("), "{name} {c:?}");
                            }
                        }
                    }
                    ClauseKind::Refs(_) | ClauseKind::RefsAny(_) => {
                        let m = RefsModel::parse(expr).unwrap_or_else(|| panic!("{expr}"));
                        assert_eq!(&m.print(), expr);
                    }
                }
            }
        }
    }
    assert!(checked >= 10, "{checked}");
}

/// Targeted decisions compare scopes (`from.controller == root`): a row
/// with the two scopes, the right side an object literal with the map
/// button when it is one. Printing gives the text back exactly.
#[test]
fn scope_comparisons_are_rows() {
    use march_studio_inspector::model::conds::CmpOp;
    let lex = lex();
    let same = |left: &[&str], op, right: &str| Cond::SameScope {
        left: left.iter().map(|s| s.to_string()).collect(),
        op,
        right: right.into(),
    };
    for (text, want) in [
        (
            "from.controller == root",
            vec![same(&["from", "controller"], CmpOp::Eq, "root")],
        ),
        (
            "from.owner != BEL",
            vec![same(&["from", "owner"], CmpOp::Ne, "BEL")],
        ),
        (
            "root.capital == State(6) /* Flanders */",
            vec![same(
                &["root", "capital"],
                CmpOp::Eq,
                "State(6) /* Flanders */",
            )],
        ),
        (
            "from == prev && stability > 30%",
            vec![
                same(&["from"], CmpOp::Eq, "prev"),
                parse_cond_list("stability > 30%", &lex).remove(0),
            ],
        ),
    ] {
        let conds = parse_cond_list(text, &lex);
        assert_eq!(conds, want, "{text}");
        assert_eq!(print_cond_list(&conds), text);
    }
    // Negated: `!(…)` round-trips.
    let conds = parse_cond_list("!(from.controller == root)", &lex);
    assert_eq!(print_cond_list(&conds), "!(from.controller == root)");
    let not = [Cond::Not(Box::new(same(&["from"], CmpOp::Eq, "root")))];
    assert_eq!(print_cond_list(&not), "!(from == root)");
    // Not scopes on both sides: still code (or a comparison).
    for text in [
        "from.controller == 3",
        "foo == root",
        "from.controller < root",
    ] {
        assert!(
            !matches!(parse_cond_list(text, &lex)[0], Cond::SameScope { .. }),
            "{text}"
        );
    }
}

#[test]
fn finds_nested_option_by_text_name() {
    let text = "event E for Country BEL {\n    title = \"T\"\n    option \"Good\" { politicalPower += 50 }\n    option \"Bad\" {\n        stability -= 1%\n    }\n}\n";
    let doc = Doc::parse(text).unwrap();
    let v = doc
        .view(
            &path("e.march", &[("event", "E"), ("option", "Bad")]),
            &schemas(),
        )
        .unwrap();
    assert_eq!(v.keyword, "option");
    assert!(v.name_is_str);
    assert_eq!(v.body, "stability -= 1%");
    let e = doc
        .view(&path("e.march", &[("event", "E")]), &schemas())
        .unwrap();
    assert_eq!(e.field("title"), Some("\"T\""));
    assert_eq!(e.for_path, vec!["Country"]);
    assert_eq!(e.for_target.as_deref(), Some("BEL"));
    assert_eq!(e.children.len(), 2);
}

#[test]
fn unnamed_children_are_numbered() {
    let text = "test T for BEL {\n    setup { politicalPower += 50 }\n    expect { politicalPower >= 50 }\n    expect { stability > 10% }\n}\n";
    let doc = Doc::parse_with(text, &schemas()).unwrap();
    let t = doc
        .view(&path("t.march", &[("test", "T")]), &schemas())
        .unwrap();
    assert_eq!(t.block("setup"), Some("politicalPower += 50"));
    let segs: Vec<_> = t.children.iter().map(|c| c.segment.as_str()).collect();
    assert_eq!(segs, ["", "#2"]);
    let e2 = doc
        .view(
            &path("t.march", &[("test", "T"), ("expect", "#2")]),
            &schemas(),
        )
        .unwrap();
    assert_eq!(e2.body, "stability > 10%");
}

#[test]
fn canonical_block_text_matches_formatter() {
    let text = "focusTree B for BEL {\n  focus A {\n    name=\"A\"\n    reward {politicalPower+=1\n\n\n   stability += 1%}\n  }\n}\n";
    let doc = Doc::parse(text).unwrap();
    let v = doc
        .view(
            &path("b.march", &[("focusTree", "B"), ("focus", "A")]),
            &schemas(),
        )
        .unwrap();
    assert_eq!(
        v.block("reward"),
        Some("politicalPower += 1\n\nstability += 1%")
    );
}

#[test]
fn broken_file_is_reported() {
    assert!(matches!(
        Doc::parse("event E for Country BEL { title = }"),
        Err(SourceError::Broken(_))
    ));
}

#[test]
fn grouped_menu_contains_labelled_entries() {
    let data = pack().data();
    let cat = Catalog::build(data, Some("Country"), Mode::Effect);
    let (group, e) = cat.find("Political power").expect("political power entry");
    assert_eq!(group, "Politics");
    assert_eq!(e.template, Template::Text("politicalPower += 1".into()));
    assert_eq!(cat.groups[0].0, "Logic");
    assert!(cat.groups[0].1.iter().any(|e| e.label == "If / else"));
    assert!(
        cat.groups[0]
            .1
            .iter()
            .any(|e| e.label.starts_with("For each"))
    );
    // Every labelled group appears before "Other", and entries carry labels.
    let names: Vec<&str> = cat.groups.iter().map(|(g, _)| g.as_str()).collect();
    for g in ["Politics", "Stability & war support"] {
        assert!(names.contains(&g), "{names:?}");
    }
    let conds = Catalog::build(data, Some("Country"), Mode::Trigger);
    assert!(conds.find("At war").is_some());
    assert!(conds.groups[0].1.iter().any(|e| e.label == "Any of (or)"));
    // State effects do not offer country-only entries.
    let state = Catalog::build(data, Some("State"), Mode::Effect);
    assert!(state.find("Political power").is_none());
}

#[test]
fn templates_parse_as_rows() {
    let data = pack().data();
    let lex = lex();
    for (mode, scope) in [
        (Mode::Effect, "Country"),
        (Mode::Trigger, "Country"),
        (Mode::Effect, "State"),
    ] {
        for (g, entries) in &Catalog::build(data, Some(scope), mode).groups {
            for e in entries {
                let Template::Text(t) = &e.template else {
                    continue;
                };
                let items = parse_block(t, mode, &lex);
                assert_eq!(&print_block(&items), t, "{g}: {}", e.label);
                if e.labelled && g != "Logic" {
                    assert!(
                        !matches!(items[0].row, Row::Code(_)),
                        "{g}: {} gives a code row: {t}",
                        e.label
                    );
                }
            }
        }
    }
}

#[test]
fn filter_matches_label_and_name() {
    let data = pack().data();
    let cat = Catalog::build(data, Some("Country"), Mode::Effect);
    let f = cat.filter("political");
    assert!(f.find("Political power").is_some());
    let f = cat.filter("politicalPower");
    assert!(f.find("Political power").is_some());
    assert!(cat.filter("zzzz-nothing").is_empty());
}

/// Name comments written by the map picker keep rows rows: a `/* … */`
/// right after an argument or compared value belongs to the value.
#[test]
fn picked_name_comments_stay_rows() {
    let lex = lex();
    let t = "addVictoryPoints(province: Province(6555) /* Brussels, Brabant */, value: 5)\naddToFaction(BEL /* Belgium */)\ncapital.civilianFactories += 2 // Flanders\nif (controlsProvince(Province(6555) /* Brussels */)) { addToFaction(HOL /* Holland */) }";
    let items = parse_block(t, Mode::Effect, &lex);
    assert_eq!(print_block(&items), t);
    assert!(
        items.iter().all(|i| !matches!(i.row, Row::Code(_))),
        "{items:#?}"
    );
    match &items[0].row {
        Row::Call { args, .. } => {
            assert_eq!(args[0].value, "Province(6555) /* Brussels, Brabant */")
        }
        r => panic!("{r:?}"),
    }
    assert_eq!(items[2].trailing.as_deref(), Some("// Flanders"));

    let t = "isOwnedBy(BEL /* Belgium */)\ncontrolsProvince(Province(6555) /* Brussels */)";
    let items = parse_block(t, Mode::Trigger, &lex);
    assert_eq!(print_block(&items), t);
    assert!(
        items
            .iter()
            .all(|i| matches!(i.row, Row::Cond(Cond::Call { .. }))),
        "{items:#?}"
    );

    let c = "controlsProvince(Province(6555) /* Brussels */) && isOwnedBy(BEL /* Belgium */)";
    let conds = parse_cond_list(c, &lex);
    assert_eq!(conds.len(), 2, "{conds:#?}");
    assert!(conds.iter().all(|c| matches!(c, Cond::Call { .. })));
    assert_eq!(print_cond_list(&conds), c);
    // A comment before an argument is not the value's: like `march fmt`,
    // it moves before the statement.
    let items = parse_block("addToFaction(/* who */ BEL)", Mode::Effect, &lex);
    assert_eq!(print_block(&items), "/* who */\naddToFaction(BEL)");
    // In a one-line body and in a `where` filter.
    let t = "if (stability > 5%) { addToFaction(BEL /* Belgium */) }\nif (stability > 5%) { politicalPower += 1 /* why */ }\nfor (s in ownedStates where (s.isOwnedBy(BEL /* Belgium */))) { s.civilianFactories += 1 }";
    let items = parse_block(t, Mode::Effect, &lex);
    assert_eq!(print_block(&items), t);
    assert!(
        items.iter().all(|i| !matches!(i.row, Row::Code(_))),
        "{items:#?}"
    );
}

/// The Inspector reads the same file for every list, every frame: parsing
/// is remembered by text, and a changed text is parsed afresh.
#[test]
fn parse_with_reuses_the_parse_of_the_same_text() {
    let schemas = schemas();
    let text = "event A for Country {\n    title = \"A\"\n}\n";
    let a = Doc::parse_with(text, &schemas).unwrap();
    let b = Doc::parse_with(text, &schemas).unwrap();
    assert!(std::sync::Arc::ptr_eq(&a, &b));
    let changed = text.replace("\"A\"", "\"B\"");
    let c = Doc::parse_with(&changed, &schemas).unwrap();
    assert!(!std::sync::Arc::ptr_eq(&a, &c));
    assert!(c.orig.contains("\"B\""));
    // Broken text stays an error, also when asked again.
    for _ in 0..2 {
        assert!(matches!(
            Doc::parse_with("event {", &schemas),
            Err(SourceError::Broken(_))
        ));
    }
}
