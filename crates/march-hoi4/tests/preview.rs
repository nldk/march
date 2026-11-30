use common::ir::*;
use common::lower;
use march_gamepack::{GamePack, previews};
use march_hoi4::Hoi4Pack;
use march_hoi4::preview::focus_tree_preview;
use march_ir::ir::{IrClause, IrDecl, IrScopeRef, LayoutHint, RefExpr};
use march_pdx::{PdxNode, PdxValue};
use march_preview::{EdgeKind, PreviewEdge, TreePreview};

mod common;

fn focus(id: &str, requires: Option<RefExpr>, excludes: Option<RefExpr>) -> IrDecl {
    let mut f = decl("focus", id);
    f.fields.insert("name".into(), text(id));
    if let Some(r) = requires {
        f.clauses.insert("requires".into(), IrClause::Refs(r));
    }
    if let Some(e) = excludes {
        f.clauses.insert("excludes".into(), IrClause::Refs(e));
    }
    f
}

fn id(s: &str) -> RefExpr {
    RefExpr::Id(s.into())
}

fn tree(children: Vec<IrDecl>) -> IrDecl {
    let mut t = decl("focusTree", "m__Belgium");
    t.for_scope = Some("Country".into());
    t.for_target = Some(IrScopeRef::Literal("BEL".into()));
    t.children = children;
    t
}

/// `(id, x, y)` of every focus in the hook's lowered script.
fn lowered_positions(tree: &IrDecl) -> Vec<(String, i64, i64)> {
    let out = lower("focusTree", &input(tree.clone(), vec![])).unwrap();
    let PdxValue::Block(body) = &out.files[0].nodes[0].value else {
        panic!("focus_tree block expected")
    };
    let field = |f: &[PdxNode], key: &str| -> PdxValue {
        f.iter().find(|n| n.key == key).unwrap().value.clone()
    };
    body.iter()
        .filter(|n| n.key == "focus")
        .map(|n| {
            let PdxValue::Block(f) = &n.value else {
                panic!()
            };
            let (PdxValue::Ident(id), PdxValue::Int(x), PdxValue::Int(y)) =
                (field(f, "id"), field(f, "x"), field(f, "y"))
            else {
                panic!("{f:?}")
            };
            (id, x, y)
        })
        .collect()
}

fn preview_positions(p: &TreePreview) -> Vec<(String, i64, i64)> {
    p.nodes
        .iter()
        .map(|n| (n.id.clone(), n.x.into(), n.y.into()))
        .collect()
}

fn edge(from: &str, to: &str, kind: EdgeKind) -> PreviewEdge {
    PreviewEdge {
        from: from.into(),
        to: to.into(),
        kind,
    }
}

fn pre(group: usize) -> EdgeKind {
    EdgeKind::Prerequisite { group }
}

/// Industry on top, Factories/Neutrality/Alliance below, Fortify needs two.
fn sample() -> IrDecl {
    tree(vec![
        focus("m__Industry", None, None),
        focus("m__Factories", Some(id("m__Industry")), None),
        focus("m__Neutrality", Some(id("m__Industry")), None),
        focus("m__Alliance", Some(id("m__Industry")), None),
        focus(
            "m__Fortify",
            Some(RefExpr::And(vec![id("m__Factories"), id("m__Neutrality")])),
            None,
        ),
    ])
}

#[test]
fn positions_match_lowered_script() {
    let t = sample();
    let p = focus_tree_preview(&t, &[]).unwrap();
    assert_eq!(preview_positions(&p), lowered_positions(&t));
    assert_eq!(p.title, "Belgium");
}

#[test]
fn positions_match_with_layout_override() {
    let mut t = sample();
    t.children[1].layout = Some(LayoutHint::At { x: 9, y: 3 });
    t.children[2].layout = Some(LayoutHint::Below("Factories".into()));
    t.children[3].layout = Some(LayoutHint::RightOf("m__Neutrality".into()));
    let mut standalone = focus("m__Standalone", None, None);
    standalone.layout = Some(LayoutHint::LeftOf("Industry".into()));
    t.children.push(standalone);
    let p = focus_tree_preview(&t, &[]).unwrap();
    let lowered = lowered_positions(&t);
    assert_eq!(preview_positions(&p), lowered);
    assert_eq!(lowered[1], ("m__Factories".into(), 9, 3));
    assert_eq!(lowered[2], ("m__Neutrality".into(), 9, 4));
}

#[test]
fn node_fields() {
    let mut t = sample();
    let industry = &mut t.children[0];
    industry.fields.insert("icon".into(), ident("production"));
    industry.fields.insert("time".into(), days(35));
    industry
        .fields
        .insert("desc".into(), text("More <factories> & more."));
    // Factories: label from the checker's loc entry; Alliance: field text;
    // Fortify: no name at all → its ID.
    t.children[4].fields.remove("name");
    let p = focus_tree_preview(
        &t,
        &[
            loc("m__Factories.name", "Civilian Factories"),
            loc("m__Industry.desc", "Loc desc wins."),
        ],
    )
    .unwrap();
    let n = &p.nodes;
    assert_eq!(n[0].icon.as_deref(), Some("GFX_production"));
    assert_eq!(n[0].cost_days, 35);
    assert_eq!(n[0].tooltip, "Loc desc wins.");
    assert_eq!(n[1].label, "Civilian Factories");
    assert_eq!(n[1].icon.as_deref(), Some("GFX_goal_unknown"));
    assert_eq!(n[1].cost_days, 70);
    assert_eq!(n[1].tooltip, "");
    assert_eq!(n[3].label, "m__Alliance");
    assert_eq!(n[4].label, "m__Fortify");
}

#[test]
fn edges_and_or_exclusive() {
    // G requires (A || B) && C; A excludes B.
    let t = tree(vec![
        focus("m__A", None, Some(id("m__B"))),
        focus("m__B", None, None),
        focus("m__C", None, None),
        focus(
            "m__G",
            Some(RefExpr::And(vec![
                RefExpr::Or(vec![id("m__A"), id("m__B")]),
                id("m__C"),
            ])),
            None,
        ),
    ]);
    let p = focus_tree_preview(&t, &[]).unwrap();
    assert_eq!(
        p.edges,
        vec![
            edge("m__A", "m__G", pre(0)),
            edge("m__B", "m__G", pre(0)),
            edge("m__C", "m__G", pre(1)),
            edge("m__A", "m__B", EdgeKind::Exclusive),
        ]
    );
}

#[test]
fn exclusive_pairs_once() {
    let t = tree(vec![
        focus("m__A", None, Some(id("m__B"))),
        focus("m__B", None, Some(id("m__A"))),
        focus(
            "m__C",
            None,
            Some(RefExpr::Or(vec![id("m__A"), id("m__B")])),
        ),
    ]);
    let p = focus_tree_preview(&t, &[]).unwrap();
    assert_eq!(
        p.edges,
        vec![
            edge("m__A", "m__B", EdgeKind::Exclusive),
            edge("m__A", "m__C", EdgeKind::Exclusive),
            edge("m__B", "m__C", EdgeKind::Exclusive),
        ]
    );
}

#[test]
fn refs_outside_tree_are_ignored() {
    let t = tree(vec![
        focus("m__A", Some(id("m__Elsewhere")), Some(id("m__Other"))),
        focus("m__B", Some(id("m__A")), None),
    ]);
    let p = focus_tree_preview(&t, &[]).unwrap();
    assert_eq!(p.edges, vec![edge("m__A", "m__B", pre(0))]);
    assert_eq!(preview_positions(&p), lowered_positions(&t));
}

#[test]
fn preview_reports_layout_errors() {
    let mut a = focus("m__A", None, None);
    a.layout = Some(LayoutHint::Below("Missing".into()));
    let errs = focus_tree_preview(&tree(vec![a]), &[]).unwrap_err();
    assert_eq!(errs[0].code, "E1312");
}

#[test]
fn pack_previews_only_focus_trees() {
    let pack = Hoi4Pack::bundled().unwrap();
    assert!(pack.preview(&decl("event", "m.1"), &[]).is_none());
    let p = pack.preview(&sample(), &[]).unwrap().unwrap();
    assert_eq!(p.nodes.len(), 5);
}

#[test]
fn previews_walks_decls() {
    let pack = Hoi4Pack::bundled().unwrap();
    let mut other = sample();
    other.generated_id = "m__France".into();
    let decls = vec![decl("event", "m.1"), sample(), other];
    let trees = previews(&pack, &decls, &[]).unwrap();
    let titles: Vec<&str> = trees.iter().map(|t| t.title.as_str()).collect();
    assert_eq!(titles, vec!["Belgium", "France"]);

    let mut bad = focus("m__A", None, None);
    bad.layout = Some(LayoutHint::Below("Missing".into()));
    let errs = previews(&pack, &[tree(vec![bad]), sample()], &[]).unwrap_err();
    assert_eq!(errs.len(), 1);
}
