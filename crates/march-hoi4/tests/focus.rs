use common::ir::*;
use common::{lower, script};
use march_hoi4::layout::{FocusNode, layout};
use march_ir::ir::{IrBlock, IrClause, IrDecl, IrScopeRef, LayoutHint, RefExpr};
use std::collections::HashSet;

mod common;

fn node(id: &str, prereqs: &[&str], hint: Option<LayoutHint>) -> FocusNode {
    FocusNode {
        id: id.into(),
        prereqs: prereqs.iter().map(|s| s.to_string()).collect(),
        hint,
        span: sp(0),
    }
}

fn below(x: &str) -> Option<LayoutHint> {
    Some(LayoutHint::Below(x.into()))
}

#[test]
fn layout_basic_tree() {
    let nodes = [
        node("Industry", &[], None),
        node("Factories", &["Industry"], None),
        node("Neutrality", &["Industry"], None),
        node("Alliance", &["Industry"], None),
        node("Fortify", &["Factories", "Neutrality"], None),
    ];
    assert_eq!(
        layout(&nodes).unwrap(),
        vec![(2, 0), (0, 1), (2, 1), (4, 1), (0, 2)]
    );
}

#[test]
fn layout_hints_example() {
    let nodes = [
        node("Root", &[], None),
        node("Left", &["Root"], below("Root")),
        node("Right", &["Root"], Some(LayoutHint::RightOf("Left".into()))),
        node("Standalone", &[], Some(LayoutHint::At { x: 4, y: 0 })),
    ];
    assert_eq!(
        layout(&nodes).unwrap(),
        // The leftmost shift ignores pins: Root's branch starts at x = 0.
        vec![(0, 0), (0, 1), (2, 1), (4, 0)]
    );
}

fn offset(dx: i32, dy: i32) -> Option<LayoutHint> {
    Some(LayoutHint::Offset { dx, dy })
}

#[test]
fn offset_moves_only_that_focus() {
    let mut nodes = vec![
        node("A", &[], None),
        node("B", &["A"], None),
        node("C", &["A"], None),
        node("D", &["C"], None),
    ];
    let before = layout(&nodes).unwrap();
    nodes[2].hint = offset(3, 1);
    let after = layout(&nodes).unwrap();
    assert_eq!(after[2], (before[2].0 + 3, before[2].1 + 1));
    for i in [0, 1, 3] {
        assert_eq!(after[i], before[i], "focus {i} moved: {after:?}");
    }
}

#[test]
fn offset_onto_taken_cell_slides_only_itself() {
    let mut nodes = vec![
        node("A", &[], None),
        node("B", &["A"], None),
        node("C", &["A"], None),
    ];
    let before = layout(&nodes).unwrap();
    // Drag C left, exactly onto B: it slides on to the left of B.
    nodes[2].hint = offset(before[1].0 - before[2].0, 0);
    let after = layout(&nodes).unwrap();
    assert_eq!(&after[..2], &before[..2]);
    assert_spaced(&after);
    assert_eq!(after[2], (before[1].0 - 2, before[1].1));
}

#[test]
fn adding_a_pin_does_not_shift_others() {
    let mut nodes = vec![
        node("Root", &[], None),
        node("L", &["Root"], below("Root")),
        node("R", &["Root"], Some(LayoutHint::RightOf("L".into()))),
        node("S", &[], None),
    ];
    let before = layout(&nodes).unwrap();
    nodes[3].hint = Some(LayoutHint::At {
        x: before[3].0 + 4,
        y: 2,
    });
    let after = layout(&nodes).unwrap();
    assert_eq!(&after[..3], &before[..3]);
    assert_eq!(after[3], (before[3].0 + 4, 2));
}

#[test]
fn offset_left_of_zero_does_not_shift_others() {
    let mut nodes = vec![node("A", &[], None), node("B", &[], None)];
    let before = layout(&nodes).unwrap();
    nodes[0].hint = offset(-4, 0);
    let after = layout(&nodes).unwrap();
    assert_eq!(after[1], before[1]);
    assert_eq!(after[0], (before[0].0 - 4, 0));
}

#[test]
fn offset_dependants_keep_the_base_position() {
    // Children and `below` hints stay where they were: an offset moves that
    // focus alone.
    let mut nodes = vec![
        node("A", &[], None),
        node("B", &["A"], None),
        node("X", &[], below("A")),
    ];
    let before = layout(&nodes).unwrap();
    nodes[0].hint = offset(6, 0);
    let after = layout(&nodes).unwrap();
    assert_eq!(after[0], (before[0].0 + 6, 0));
    assert_eq!(&after[1..], &before[1..]);
}

#[test]
fn hint_targets_match_generated_suffix() {
    let nodes = [
        node("m__Root", &[], None),
        node("m__Child", &[], below("Root")),
    ];
    assert_eq!(layout(&nodes).unwrap(), vec![(0, 0), (0, 1)]);
}

#[test]
fn left_of_normalises_to_zero() {
    let nodes = [
        node("Root", &[], None),
        node("A", &[], Some(LayoutHint::LeftOf("Root".into()))),
    ];
    assert_eq!(layout(&nodes).unwrap(), vec![(2, 0), (0, 0)]);
}

#[test]
fn subtree_follows_moved_focus() {
    let nodes = [
        node("A", &[], Some(LayoutHint::At { x: 10, y: 0 })),
        node("B", &["A"], None),
        node("C", &["B"], None),
        node("D", &[], below("C")),
    ];
    assert_eq!(
        layout(&nodes).unwrap(),
        vec![(10, 0), (10, 1), (10, 2), (10, 3)]
    );
}

#[test]
fn hinted_focus_displaces_auto_focus() {
    // `X` claims the cell A's auto-placed child would take; the child moves right.
    let nodes = [
        node("A", &[], None),
        node("Child", &["A"], None),
        node("X", &[], below("A")),
    ];
    let pos = layout(&nodes).unwrap();
    assert_eq!(pos[2], (pos[0].0, 1));
    assert_eq!(pos[1].1, 1);
    assert_ne!(pos[1], pos[2]);
}

/// Focus boxes are two game units wide: no two on one row may be closer.
fn assert_spaced(pos: &[(i32, i32)]) {
    for (i, a) in pos.iter().enumerate() {
        for b in &pos[i + 1..] {
            assert!(
                a.1 != b.1 || (a.0 - b.0).abs() >= 2,
                "{a:?} and {b:?} overlap in {pos:?}"
            );
        }
    }
}

#[test]
fn right_of_follows_its_displaced_target() {
    // F's pin pushes A aside; E must still end up right of A.
    let nodes = [
        node("A", &[], None),
        node("E", &[], Some(LayoutHint::RightOf("A".into()))),
        node("F", &[], Some(LayoutHint::At { x: 0, y: 0 })),
    ];
    let pos = layout(&nodes).unwrap();
    assert_eq!(pos[2], (0, 0));
    assert_eq!(pos[1], (pos[0].0 + 2, pos[0].1), "{pos:?}");
    assert_spaced(&pos);
    assert_eq!(pos, [(2, 0), (4, 0), (0, 0)]);
}

#[test]
fn below_never_squeezes_between_siblings() {
    // A's children sit at x = 0 and x = 2; G below A (x = 1) must not land
    // between them.
    let nodes = [
        node("A", &[], None),
        node("A1", &["A"], None),
        node("A2", &["A"], None),
        node("G", &[], below("A")),
    ];
    let pos = layout(&nodes).unwrap();
    assert_eq!(pos[3], (pos[0].0, 1));
    assert_spaced(&pos);
    assert_eq!(pos, [(0, 0), (2, 1), (4, 1), (0, 1)]);
}

#[test]
fn displaced_focus_takes_its_subtree_along() {
    let nodes = [
        node("A", &[], None),
        node("C", &["A"], None),
        node("D", &["C"], None),
        node("X", &[], below("A")),
    ];
    let pos = layout(&nodes).unwrap();
    assert_eq!(pos[3], (pos[0].0, 1));
    assert_ne!(pos[1].0, pos[3].0);
    assert_eq!(pos[2], (pos[1].0, pos[1].1 + 1), "D stays under C: {pos:?}");
    assert_spaced(&pos);
}

#[test]
fn pins_closer_than_a_box_e1314() {
    let nodes = [
        node("A", &[], Some(LayoutHint::At { x: 0, y: 0 })),
        node("B", &[], Some(LayoutHint::At { x: 1, y: 0 })),
    ];
    assert_eq!(layout(&nodes).unwrap_err()[0].code, "E1314");
}

#[test]
fn prerequisite_cycle_does_not_hang() {
    let nodes = [node("A", &["B"], None), node("B", &["A"], None)];
    let pos = layout(&nodes).unwrap();
    assert_ne!(pos[0], pos[1]);
}

#[test]
fn no_overlap_many() {
    let mut seed: u64 = 42;
    let mut rand = |n: usize| {
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((seed >> 33) as usize) % n
    };
    for round in 0..50 {
        let count = 5 + round % 40;
        let mut nodes = Vec::new();
        for i in 0..count {
            let id = format!("F{i}");
            let mut prereqs = Vec::new();
            if i > 0 && rand(4) != 0 {
                prereqs.push(format!("F{}", rand(i)));
                if rand(3) == 0 {
                    prereqs.push(format!("F{}", rand(i)));
                }
            }
            let hint = if rand(7) == 0 {
                Some(LayoutHint::Offset {
                    dx: rand(9) as i32 - 4,
                    dy: rand(3) as i32,
                })
            } else if i > 0 && rand(5) == 0 {
                let t = format!("F{}", rand(i));
                Some(match rand(3) {
                    0 => LayoutHint::Below(t),
                    1 => LayoutHint::RightOf(t),
                    _ => LayoutHint::LeftOf(t),
                })
            } else {
                None
            };
            nodes.push(FocusNode {
                id,
                prereqs,
                hint,
                span: sp(0),
            });
        }
        let pos = layout(&nodes).unwrap();
        let unique: HashSet<_> = pos.iter().collect();
        assert_eq!(unique.len(), pos.len(), "overlap in round {round}");
        assert_spaced(&pos);
        let is_offset = |n: &FocusNode| matches!(n.hint, Some(LayoutHint::Offset { .. }));
        assert!(
            pos.iter()
                .zip(&nodes)
                .all(|(&(x, y), n)| is_offset(n) || x >= 0 && y >= 0)
        );
        // Offsets move one focus alone: everything else is where it is
        // without them.
        let unmoved: Vec<FocusNode> = nodes
            .iter()
            .map(|n| FocusNode {
                hint: n.hint.clone().filter(|_| !is_offset(n)),
                ..n.clone()
            })
            .collect();
        let base = layout(&unmoved).unwrap();
        for (i, n) in nodes.iter().enumerate() {
            if !is_offset(n) {
                assert_eq!(pos[i], base[i], "round {round}: {n:?} moved");
            }
        }
        // Hints hold relative to their target's position (the base position
        // of an offset target).
        for (i, n) in nodes.iter().enumerate() {
            let t = |name: &str| base[name[1..].parse::<usize>().unwrap()];
            match &n.hint {
                Some(LayoutHint::Below(name)) => {
                    assert_eq!(pos[i].1, t(name).1 + 1, "round {round}: {n:?}");
                }
                Some(LayoutHint::RightOf(name)) => {
                    assert_eq!(pos[i].1, t(name).1, "round {round}: {n:?}");
                    assert!(pos[i].0 > t(name).0, "round {round}: {n:?} {pos:?}");
                }
                Some(LayoutHint::LeftOf(name)) => {
                    assert_eq!(pos[i].1, t(name).1, "round {round}: {n:?}");
                    assert!(pos[i].0 < t(name).0, "round {round}: {n:?} {pos:?}");
                }
                _ => {}
            }
        }
        // Unhinted focuses sit below their prerequisites.
        for (i, n) in nodes.iter().enumerate() {
            if n.hint.is_none() && nodes.iter().all(|m| m.hint.is_none()) {
                for p in &n.prereqs {
                    let j: usize = p[1..].parse().unwrap();
                    assert!(pos[j].1 < pos[i].1);
                }
            }
        }
    }
}

#[test]
fn pin_clash_e1314() {
    let nodes = [
        node("A", &[], Some(LayoutHint::At { x: 0, y: 0 })),
        node("B", &[], Some(LayoutHint::At { x: 0, y: 0 })),
    ];
    let errs = layout(&nodes).unwrap_err();
    assert_eq!(errs[0].code, "E1314");
    assert_eq!(errs[0].secondary.len(), 1);
}

#[test]
fn hint_cycle_e1313() {
    let nodes = [node("A", &[], below("B")), node("B", &[], below("A"))];
    assert_eq!(layout(&nodes).unwrap_err()[0].code, "E1313");
}

#[test]
fn unknown_hint_target_e1312() {
    let nodes = [node("A", &[], below("Nope"))];
    assert_eq!(layout(&nodes).unwrap_err()[0].code, "E1312");
}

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

#[test]
fn focus_tree_lowering() {
    let mut industry = focus("m__Industry", None, None);
    industry.fields.insert("icon".into(), ident("production"));
    industry.fields.insert("time".into(), days(70));
    industry
        .blocks
        .insert("reward".into(), IrBlock::Effect(vec![pp(100)]));
    let mut alliance = focus(
        "m__Alliance",
        Some(id("m__Industry")),
        Some(id("m__Neutrality")),
    );
    alliance.fields.insert("time".into(), days(30));
    alliance.fields.insert("desc".into(), text("Find friends."));
    alliance.fields.insert("aiWeight".into(), int(3));
    alliance.clauses.insert(
        "available".into(),
        IrClause::Trigger(march_ir::ir::IrTrigger::Not(Box::new(trig(
            "has_war", "yes",
        )))),
    );
    alliance
        .clauses
        .insert("bypass".into(), IrClause::Trigger(trig("has_war", "yes")));
    let neutrality = focus("m__Neutrality", Some(id("m__Industry")), None);
    let out = lower(
        "focusTree",
        &input(
            tree(vec![industry, alliance, neutrality]),
            vec![loc("m__Industry.name", "Industrial Effort")],
        ),
    )
    .unwrap();
    let (path, text) = script(&out);
    assert_eq!(path, "common/national_focus/m_Belgium.txt");
    assert_eq!(
        text,
        "focus_tree = {\n\
         \tid = m__Belgium\n\
         \tcountry = {\n\
         \t\tfactor = 0\n\
         \t\tmodifier = {\n\
         \t\t\tadd = 20\n\
         \t\t\ttag = BEL\n\
         \t\t}\n\
         \t}\n\
         \tdefault = no\n\
         \tfocus = {\n\
         \t\tid = m__Industry\n\
         \t\ticon = GFX_production\n\
         \t\tx = 1\n\
         \t\ty = 0\n\
         \t\tcost = 10\n\
         \t\tai_will_do = {\n\
         \t\t\tfactor = 1\n\
         \t\t}\n\
         \t\tcompletion_reward = {\n\
         \t\t\tadd_political_power = 100\n\
         \t\t}\n\
         \t}\n\
         \tfocus = {\n\
         \t\tid = m__Alliance\n\
         \t\ticon = GFX_goal_unknown\n\
         \t\tx = 0\n\
         \t\ty = 1\n\
         \t\tcost = 4.286\n\
         \t\tprerequisite = {\n\
         \t\t\tfocus = m__Industry\n\
         \t\t}\n\
         \t\tmutually_exclusive = {\n\
         \t\t\tfocus = m__Neutrality\n\
         \t\t}\n\
         \t\tavailable = {\n\
         \t\t\tNOT = {\n\
         \t\t\t\thas_war = yes\n\
         \t\t\t}\n\
         \t\t}\n\
         \t\tbypass = {\n\
         \t\t\thas_war = yes\n\
         \t\t}\n\
         \t\tai_will_do = {\n\
         \t\t\tfactor = 3\n\
         \t\t}\n\
         \t}\n\
         \tfocus = {\n\
         \t\tid = m__Neutrality\n\
         \t\ticon = GFX_goal_unknown\n\
         \t\tx = 2\n\
         \t\ty = 1\n\
         \t\tcost = 10\n\
         \t\tprerequisite = {\n\
         \t\t\tfocus = m__Industry\n\
         \t\t}\n\
         \t\tmutually_exclusive = {\n\
         \t\t\tfocus = m__Alliance\n\
         \t\t}\n\
         \t\tai_will_do = {\n\
         \t\t\tfactor = 1\n\
         \t\t}\n\
         \t}\n\
         }\n"
    );
    let loc: Vec<(&str, &str)> = out
        .loc
        .iter()
        .map(|l| (l.key.as_str(), l.text.as_str()))
        .collect();
    assert_eq!(
        loc,
        vec![
            ("m__Industry", "Industrial Effort"),
            ("m__Alliance", "m__Alliance"),
            ("m__Alliance_desc", "Find friends."),
            ("m__Neutrality", "m__Neutrality"),
        ]
    );
}

#[test]
fn prerequisites_cnf() {
    // (A && B) || C  →  (A || C) && (B || C)
    let f = focus(
        "m__F",
        Some(RefExpr::Or(vec![
            RefExpr::And(vec![id("m__A"), id("m__B")]),
            id("m__C"),
        ])),
        None,
    );
    let tree = tree(vec![
        focus("m__A", None, None),
        focus("m__B", None, None),
        focus("m__C", None, None),
        f,
    ]);
    let (_, text) = script(&lower("focusTree", &input(tree, vec![])).unwrap());
    assert!(
        text.contains(
            "\t\tprerequisite = {\n\t\t\tfocus = m__A\n\t\t\tfocus = m__C\n\t\t}\n\
             \t\tprerequisite = {\n\t\t\tfocus = m__B\n\t\t\tfocus = m__C\n\t\t}\n"
        ),
        "{text}"
    );

    // (A || B) && C  →  two blocks as written.
    let g = focus(
        "m__G",
        Some(RefExpr::And(vec![
            RefExpr::Or(vec![id("m__A"), id("m__B")]),
            id("m__C"),
        ])),
        None,
    );
    let tree2 = super_tree(g);
    let (_, text) = script(&lower("focusTree", &input(tree2, vec![])).unwrap());
    assert!(
        text.contains(
            "\t\tprerequisite = {\n\t\t\tfocus = m__A\n\t\t\tfocus = m__B\n\t\t}\n\
             \t\tprerequisite = {\n\t\t\tfocus = m__C\n\t\t}\n"
        ),
        "{text}"
    );
}

fn super_tree(last: IrDecl) -> IrDecl {
    tree(vec![
        focus("m__A", None, None),
        focus("m__B", None, None),
        focus("m__C", None, None),
        last,
    ])
}

#[test]
fn layout_errors_surface_from_hook() {
    let mut a = focus("m__A", None, None);
    a.layout = Some(LayoutHint::Below("Missing".into()));
    let errs = lower("focusTree", &input(tree(vec![a]), vec![])).unwrap_err();
    assert_eq!(errs[0].code, "E1312");
}

#[test]
fn tree_target_must_be_a_tag() {
    let mut t = tree(vec![]);
    t.for_target = Some(IrScopeRef::Var("x".into()));
    assert_eq!(
        lower("focusTree", &input(t, vec![])).unwrap_err()[0].code,
        "E1311"
    );
    // No target: a tree no country picks unless `default`.
    let mut generic = tree(vec![]);
    generic.for_target = None;
    generic.fields.insert("default".into(), boolean(true));
    let (_, text) = script(&lower("focusTree", &input(generic, vec![])).unwrap());
    assert!(
        text.contains("\tcountry = {\n\t\tfactor = 2\n\t}\n\tdefault = yes\n"),
        "beats vanilla generic.txt (factor = 1), loses to country trees (add = 10): {text}"
    );
}

/// Vanilla 1.20: country trees `factor = 0 modifier = { add = 10 tag = T }`,
/// generic.txt `factor = 1 default = yes`. MARCH trees must win clearly.
#[test]
fn tree_weight_beats_vanilla_and_is_configurable() {
    let mut t = tree(vec![]);
    t.fields.insert("weight".into(), int(50));
    let (_, text) = script(&lower("focusTree", &input(t, vec![])).unwrap());
    assert!(
        text.contains("\tcountry = {\n\t\tfactor = 0\n\t\tmodifier = {\n\t\t\tadd = 50\n\t\t\ttag = BEL\n\t\t}\n\t}\n"),
        "{text}"
    );

    let mut generic = tree(vec![]);
    generic.for_target = None;
    generic.fields.insert("default".into(), boolean(true));
    generic.fields.insert("weight".into(), int(30));
    let (_, text) = script(&lower("focusTree", &input(generic, vec![])).unwrap());
    assert!(
        text.contains("\tcountry = {\n\t\tfactor = 30\n\t}\n"),
        "{text}"
    );

    // Both: the default weight for everyone, the tag's on top.
    let mut both = tree(vec![]);
    both.fields.insert("default".into(), boolean(true));
    let (_, text) = script(&lower("focusTree", &input(both, vec![])).unwrap());
    assert!(
        text.contains("\tcountry = {\n\t\tfactor = 2\n\t\tmodifier = {\n\t\t\tadd = 20\n\t\t\ttag = BEL\n\t\t}\n\t}\n"),
        "{text}"
    );
}

#[test]
fn tree_without_target_or_default_warns_w1316() {
    use march_gamepack::GamePack;
    let pack = march_hoi4::Hoi4Pack::bundled().unwrap();
    let hook = pack.hook("focusTree").unwrap();
    let mut orphan = tree(vec![]);
    orphan.for_target = None;
    let warnings = hook.lint(&input(orphan, vec![]));
    assert_eq!(warnings.len(), 1);
    assert_eq!(warnings[0].code, "W1316");
    assert!(hook.lint(&input(tree(vec![]), vec![])).is_empty());
}
