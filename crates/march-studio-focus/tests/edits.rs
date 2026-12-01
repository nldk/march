//! Gestures → `EditOp`s, checked against a real re-check of the edited
//! source where the result depends on the compiler.

mod support;

use march_edit::EditOp;
use march_studio_focus::edits::{self, Anchor};
use march_studio_focus::model::TreeModel;
use support::*;

fn basic() -> (march_hoi4::Hoi4Pack, TreeModel) {
    let pack = pack();
    let m = model(&pack, &example("focus_tree_basic.march"), "Belgium");
    (pack, m)
}

fn idx(m: &TreeModel, name: &str) -> usize {
    m.nodes.iter().position(|n| n.name == name).unwrap()
}

fn pos(m: &TreeModel) -> Vec<(String, (i32, i32))> {
    m.nodes
        .iter()
        .map(|n| (n.name.clone(), (n.x, n.y)))
        .collect()
}

/// Inserts `@layout(args)` before `focus <name>` in the source.
fn with_layout(text: &str, name: &str, args: &str) -> String {
    let at = text.find(&format!("focus {name} ")).unwrap();
    format!("{}@layout({args})\n    {}", &text[..at], &text[at..])
}

#[test]
fn drag_writes_offset_and_others_do_not_move() {
    let (pack, mut m) = basic();
    let before = pos(&m);
    let a = idx(&m, "Alliance");
    let target = (m.nodes[a].x + 2, m.nodes[a].y + 1);
    let ops = edits::move_to(&mut m, &pack, &[(a, target)]).unwrap();
    assert_eq!(ops.len(), 1);
    let (name, args) = hint_of(&ops[0]);
    assert_eq!(name, "Alliance");
    assert_eq!(args.as_deref(), Some("dx: 2, dy: 1"));
    if let EditOp::SetAttribute { decl, .. } = &ops[0] {
        assert_eq!(decl.segments[0], ("focusTree".into(), "Belgium".into()));
    }

    // The canvas shows it at once…
    let after = pos(&m);
    assert_eq!(after[a].1, target);
    for (i, p) in before.iter().enumerate() {
        if i != a {
            assert_eq!(&after[i], p, "{} moved", p.0);
        }
    }
    // …and the compiler agrees once the edit is in the file.
    let text = with_layout(
        &example("focus_tree_basic.march"),
        "Alliance",
        "dx: 2, dy: 1",
    );
    let rechecked = model(&pack, &text, "Belgium");
    assert_eq!(pos(&rechecked), after);
}

#[test]
fn drag_back_removes_offset_and_multi_drag() {
    let (pack, mut m) = basic();
    let before = pos(&m);
    let (f, n) = (idx(&m, "Fortify"), idx(&m, "Neutrality"));
    let ops = edits::move_to(
        &mut m,
        &pack,
        &[
            (f, (before[f].1.0 + 6, before[f].1.1)),
            (n, (before[n].1.0 + 6, before[n].1.1)),
        ],
    )
    .unwrap();
    assert_eq!(ops.len(), 2);
    assert_eq!(hint_of(&ops[0]).1.as_deref(), Some("dx: 6"));
    assert_eq!(pos(&m)[f].1, (before[f].1.0 + 6, before[f].1.1));
    // Back to where the layout puts it: the attribute goes.
    let ops = edits::move_to(&mut m, &pack, &[(f, before[f].1)]).unwrap();
    assert_eq!(hint_of(&ops[0]), ("Fortify".into(), None));
    assert_eq!(pos(&m)[f], before[f]);
}

#[test]
fn anchor_pin_and_clear() {
    let (pack, mut m) = basic();
    let (f, a) = (idx(&m, "Fortify"), idx(&m, "Alliance"));
    let op = edits::anchor(&mut m, &pack, f, Anchor::Below, a).unwrap();
    assert_eq!(hint_of(&op).1.as_deref(), Some("below: Alliance"));
    assert_eq!(
        (m.nodes[f].x, m.nodes[f].y),
        (m.nodes[a].x, m.nodes[a].y + 1)
    );
    let op = edits::pin_here(&mut m, &pack, f).unwrap();
    let (x, y) = (m.nodes[f].x, m.nodes[f].y);
    assert_eq!(hint_of(&op).1, Some(format!("x: {x}, y: {y}")));
    let op = edits::clear_layout(&mut m, &pack, f).unwrap();
    assert_eq!(hint_of(&op).1, None);
}

fn clause_of(op: &EditOp) -> (&str, &str, Option<&str>) {
    match op {
        EditOp::SetClause { decl, clause, expr } => (
            decl.segments.last().unwrap().1.as_str(),
            clause.as_str(),
            expr.as_deref(),
        ),
        other => panic!("{other:?}"),
    }
}

#[test]
fn add_prerequisite_and() {
    let (pack, mut m) = basic();
    let (fortify, alliance) = (idx(&m, "Fortify"), idx(&m, "Alliance"));
    let op = edits::add_prerequisite(&mut m, &pack, fortify, alliance, false).unwrap();
    assert_eq!(
        clause_of(&op),
        (
            "Fortify",
            "requires",
            Some("(Factories || Neutrality) && Alliance")
        )
    );
    assert!(
        m.edges
            .iter()
            .any(|e| e.from == alliance && e.to == fortify)
    );
    // Duplicates and cycles are refused.
    assert!(edits::add_prerequisite(&mut m, &pack, fortify, alliance, false).is_err());
    let industry = idx(&m, "Industry");
    assert!(edits::add_prerequisite(&mut m, &pack, industry, fortify, false).is_err());
    assert!(edits::add_prerequisite(&mut m, &pack, industry, industry, false).is_err());
}

#[test]
fn add_prerequisite_or_joins_group() {
    let (pack, mut m) = basic();
    let (fortify, alliance) = (idx(&m, "Fortify"), idx(&m, "Alliance"));
    let op = edits::add_prerequisite(&mut m, &pack, fortify, alliance, true).unwrap();
    assert_eq!(
        clause_of(&op),
        (
            "Fortify",
            "requires",
            Some("Factories || Neutrality || Alliance")
        )
    );
    // A single prerequisite becomes an OR pair.
    let factories = idx(&m, "Factories");
    let op = edits::add_prerequisite(&mut m, &pack, alliance, factories, true).unwrap();
    assert_eq!(
        clause_of(&op),
        ("Alliance", "requires", Some("Industry || Factories"))
    );
    // A focus without prerequisites gets a plain one.
    let industry = idx(&m, "Industry");
    let neutrality = idx(&m, "Neutrality");
    let op = edits::remove_prerequisite(&mut m, &pack, neutrality, industry).unwrap();
    assert_eq!(clause_of(&op).2, None);
    let op = edits::add_prerequisite(&mut m, &pack, neutrality, factories, true).unwrap();
    assert_eq!(
        clause_of(&op),
        ("Neutrality", "requires", Some("Factories"))
    );
}

#[test]
fn remove_last_prerequisite_removes_clause() {
    let (pack, mut m) = basic();
    let (fortify, factories, neutrality) = (
        idx(&m, "Fortify"),
        idx(&m, "Factories"),
        idx(&m, "Neutrality"),
    );
    let op = edits::remove_prerequisite(&mut m, &pack, fortify, factories).unwrap();
    assert_eq!(clause_of(&op), ("Fortify", "requires", Some("Neutrality")));
    let op = edits::remove_prerequisite(&mut m, &pack, fortify, neutrality).unwrap();
    assert_eq!(clause_of(&op), ("Fortify", "requires", None));
    assert_eq!(m.nodes[fortify].y, 0, "now a root");
    assert!(edits::remove_prerequisite(&mut m, &pack, fortify, neutrality).is_err());
}

#[test]
fn exclusive_pair_ops() {
    let (pack, mut m) = basic();
    let (factories, alliance, neutrality) = (
        idx(&m, "Factories"),
        idx(&m, "Alliance"),
        idx(&m, "Neutrality"),
    );
    let op = edits::set_exclusive(&mut m, &pack, factories, alliance).unwrap();
    assert_eq!(clause_of(&op), ("Factories", "excludes", Some("Alliance")));
    assert!(edits::exclusive(&m, factories, alliance));
    assert!(edits::set_exclusive(&mut m, &pack, alliance, factories).is_err());
    let op = edits::set_exclusive(&mut m, &pack, factories, neutrality).unwrap();
    assert_eq!(
        clause_of(&op),
        ("Factories", "excludes", Some("Alliance || Neutrality"))
    );
    // Declared on both sides in the source: both go.
    let ops = edits::remove_exclusive(&mut m, &pack, alliance, neutrality).unwrap();
    let got: Vec<_> = ops.iter().map(clause_of).collect();
    assert_eq!(
        got,
        [
            ("Alliance", "excludes", None),
            ("Neutrality", "excludes", None)
        ]
    );
    assert!(!edits::exclusive(&m, alliance, neutrality));
}

#[test]
fn new_focus_lands_on_clicked_cell() {
    let (pack, mut m) = basic();
    let before = pos(&m);
    let op = edits::new_focus(&mut m, &pack, "Coastal_Forts", (8, 3)).unwrap();
    let EditOp::AddDecl { file, parent, text } = &op else {
        panic!("{op:?}")
    };
    assert_eq!(file, std::path::Path::new(FILE));
    assert_eq!(parent.as_ref(), Some(&tree_path("Belgium")));
    assert!(text.starts_with("@layout(dx: "), "{text}");
    assert!(
        text.contains("focus Coastal_Forts {\n    name = \"Coastal Forts\"\n}"),
        "{text}"
    );
    let new = m.nodes.iter().find(|n| n.name == "Coastal_Forts").unwrap();
    assert_eq!((new.x, new.y), (8, 3));
    assert_eq!(&pos(&m)[..5], &before[..]);
    // The compiler agrees.
    let src = example("focus_tree_basic.march");
    let end = src.rfind('}').unwrap();
    let text = format!("{}\n{}{}", &src[..end], text, &src[end..]);
    let rechecked = model(&pack, &text, "Belgium");
    assert_eq!(pos(&rechecked), pos(&m));

    assert!(edits::new_focus(&mut m, &pack, "Industry", (0, 9)).is_err());
    assert!(edits::new_focus(&mut m, &pack, "9lives", (0, 9)).is_err());
    assert!(edits::new_focus(&mut m, &pack, "", (0, 9)).is_err());
}

#[test]
fn delete_removes_references() {
    let (pack, mut m) = basic();
    let neutrality = idx(&m, "Neutrality");
    assert!(edits::delete_warning(&m, neutrality).contains("W1130"));
    let ops = edits::delete_focus(&mut m, &pack, neutrality).unwrap();
    let last = ops.last().unwrap();
    assert!(matches!(last, EditOp::RemoveDecl { decl } if decl.segments[1].1 == "Neutrality"));
    let refs: Vec<_> = ops[..ops.len() - 1].iter().map(clause_of).collect();
    assert_eq!(
        refs,
        [
            ("Alliance", "excludes", None),
            ("Fortify", "requires", Some("Factories"))
        ]
    );
    assert!(m.nodes.iter().all(|n| n.name != "Neutrality"));
    assert_eq!(m.nodes.len(), 4);
}

#[test]
fn read_only_focus_produces_no_ops() {
    let pack = pack();
    let mut m = model(&pack, &example("class_branch.march"), "BelgiumIndustry");
    let gen_ = m.nodes.iter().position(|n| n.read_only).unwrap();
    let ind = m.nodes.iter().position(|n| n.name == "Industry").unwrap();
    let target = (m.nodes[gen_].x + 10, m.nodes[gen_].y);
    assert!(
        edits::move_to(&mut m, &pack, &[(gen_, target)])
            .unwrap()
            .is_empty()
    );
    assert!(edits::pin_here(&mut m, &pack, gen_).is_err());
    assert!(edits::delete_focus(&mut m, &pack, gen_).is_err());
    assert!(edits::add_prerequisite(&mut m, &pack, gen_, ind, false).is_err());
    let err = edits::clear_layout(&mut m, &pack, gen_).unwrap_err();
    assert!(err.contains("generated"), "{err}");
}
