//! The canvas model: positions are the pack's (equal to what the hook
//! writes), generated focuses are read-only.

mod support;

use march_preview::EdgeKind;
use march_studio_focus::model::TreeModel;
use support::*;

#[test]
fn positions_equal_hook_output() {
    let pack = pack();
    let mut checked = 0;
    for file in [
        "focus_tree_basic.march",
        "focus_tree_layout.march",
        "class_branch.march",
        "attributes.march",
        "functions.march",
    ] {
        let text = example(file);
        let out = check(&pack, &text);
        let decls = decls(&out, &text);
        for tree in trees(&out) {
            let name = tree.generated_id.trim_start_matches("m__");
            let model = TreeModel::build(&tree_path(name), &out, &decls, &pack).unwrap();
            assert!(model.errors.is_empty(), "{file}: {:?}", model.errors);
            let hook = hook_positions(&pack, &out, tree);
            assert_eq!(model.nodes.len(), hook.len(), "{file} {name}");
            for n in &model.nodes {
                assert_eq!(Some(&(n.x, n.y)), hook.get(&n.id), "{file} {}", n.id);
                checked += 1;
            }
        }
    }
    assert!(checked >= 15, "only {checked} focuses compared");
}

#[test]
fn basic_tree_nodes_and_edges() {
    let pack = pack();
    let m = model(&pack, &example("focus_tree_basic.march"), "Belgium");
    let names: Vec<&str> = m.nodes.iter().map(|n| n.name.as_str()).collect();
    assert_eq!(
        names,
        ["Industry", "Factories", "Neutrality", "Alliance", "Fortify"]
    );
    let n = &m.nodes[0];
    assert_eq!(n.label, "Industrial Effort");
    assert_eq!(n.icon.as_deref(), Some("GFX_goal_generic_production"));
    assert_eq!(n.days, 70);
    assert!(!n.read_only && n.decl.is_some());
    assert_eq!(m.schema.prereq_clause.as_deref(), Some("requires"));
    assert_eq!(m.schema.exclusive_clause.as_deref(), Some("excludes"));
    assert_eq!(m.schema.child_keyword, "focus");
    assert_eq!(m.schema.required_text_fields, ["name"]);
    let find = |s: &str| m.nodes.iter().position(|n| n.name == s).unwrap();
    let fortify_in: Vec<_> = m.edges.iter().filter(|e| e.to == find("Fortify")).collect();
    assert_eq!(fortify_in.len(), 2);
    assert!(
        fortify_in
            .iter()
            .all(|e| e.kind == EdgeKind::Prerequisite { group: 0 })
    );
    assert_eq!(
        m.edges
            .iter()
            .filter(|e| e.kind == EdgeKind::Exclusive)
            .count(),
        1
    );
}

#[test]
fn generated_focus_is_read_only() {
    let pack = pack();
    let m = model(&pack, &example("class_branch.march"), "BelgiumIndustry");
    let industry = m.nodes.iter().find(|n| n.name == "Industry").unwrap();
    assert!(!industry.read_only);
    let generated: Vec<_> = m.nodes.iter().filter(|n| n.read_only).collect();
    assert!(generated.len() >= 5, "{generated:?}");
    assert!(generated.iter().all(|n| n.decl.is_none()));
    assert!(
        generated
            .iter()
            .all(|n| n.source.as_deref() == Some(std::path::Path::new(FILE)))
    );
}

#[test]
fn model_keeps_last_good_on_layout_error() {
    let pack = pack();
    let mut m = model(&pack, &example("focus_tree_basic.march"), "Belgium");
    let before = m.nodes.clone();
    // Two pins on one cell: E1314.
    for c in &mut m.ir.children[..2] {
        c.layout = Some(march_ir::ir::LayoutHint::At { x: 0, y: 0 });
    }
    assert!(!m.relayout(&pack));
    assert_eq!(m.nodes, before);
    assert!(!m.errors.is_empty());
}

#[test]
fn missing_tree_is_an_error_not_a_panic() {
    let pack = pack();
    let text = example("focus_tree_basic.march");
    let out = check(&pack, &text);
    assert!(TreeModel::build(&tree_path("Nope"), &out, &decls(&out, &text), &pack).is_err());
}
