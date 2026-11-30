use march_preview::{EdgeKind, PreviewEdge, PreviewNode, TreePreview, render_html};

fn node(id: &str, label: &str, x: i32, y: i32) -> PreviewNode {
    PreviewNode {
        id: id.into(),
        label: label.into(),
        x,
        y,
        icon: None,
        cost_days: 70,
        tooltip: String::new(),
    }
}

fn prereq(from: &str, to: &str, group: usize) -> PreviewEdge {
    PreviewEdge {
        from: from.into(),
        to: to.into(),
        kind: EdgeKind::Prerequisite { group },
    }
}

fn excl(from: &str, to: &str) -> PreviewEdge {
    PreviewEdge {
        from: from.into(),
        to: to.into(),
        kind: EdgeKind::Exclusive,
    }
}

/// Root on top; A and B below it (exclusive); C needs Root and (A or B).
fn small_tree() -> TreePreview {
    let mut root = node("m__Root", "Industrial Effort", 2, 0);
    root.icon = Some("GFX_production".into());
    root.cost_days = 35;
    root.tooltip = "Build more factories.".into();
    TreePreview {
        title: "Belgium".into(),
        nodes: vec![
            root,
            node("m__A", "Alliance", 0, 1),
            node("m__B", "Neutrality", 4, 1),
            node(
                "m__C",
                "A rather long focus name that needs wrapping over lines",
                2,
                2,
            ),
        ],
        edges: vec![
            prereq("m__Root", "m__A", 0),
            prereq("m__Root", "m__B", 0),
            prereq("m__Root", "m__C", 0),
            prereq("m__A", "m__C", 1),
            prereq("m__B", "m__C", 1),
            excl("m__A", "m__B"),
        ],
    }
}

/// Lines of the page containing `needle`.
fn lines_with<'a>(html: &'a str, needle: &str) -> Vec<&'a str> {
    html.lines().filter(|l| l.contains(needle)).collect()
}

#[test]
fn snapshot_small_tree() {
    insta::assert_snapshot!(render_html(&[small_tree()]));
}

#[test]
fn deterministic() {
    assert_eq!(render_html(&[small_tree()]), render_html(&[small_tree()]));
}

#[test]
fn escapes_user_text() {
    let mut tree = small_tree();
    tree.title = "<b>Title</b> & co".into();
    tree.nodes[0].label = "</text><script>alert(1)</script>".into();
    tree.nodes[1].label = "a & \"b\" 'c'".into();
    tree.nodes[2].label = "Liège 日本".into();
    tree.nodes[0].tooltip = "<img src=x onerror=alert(1)>".into();
    tree.nodes[0].id = "m__\"><svg".into();
    for e in &mut tree.edges {
        if e.from == "m__Root" {
            e.from = tree.nodes[0].id.clone();
        }
    }
    let html = render_html(&[tree]);
    assert!(!html.contains("<script>alert"), "{html}");
    assert!(!html.contains("<img"));
    assert!(!html.contains("<b>Title"));
    assert!(!html.contains("\"><svg"));
    assert!(html.contains("&lt;/text&gt;&lt;script&gt;alert(1)"));
    assert!(html.contains("&lt;b&gt;Title&lt;/b&gt; &amp; co"));
    assert!(html.contains("a &amp; &quot;b&quot; &#39;c&#39;"));
    assert!(html.contains("Liège 日本"));
    assert!(html.contains("<meta charset=\"utf-8\">"));
    // The renamed root still has its edges.
    assert_eq!(lines_with(&html, "class=\"prereq").len(), 5);
}

#[test]
fn and_prerequisite_is_solid() {
    let html = render_html(&[small_tree()]);
    let solid = lines_with(&html, "class=\"prereq\"");
    assert_eq!(solid.len(), 3, "{solid:?}");
}

#[test]
fn or_group_is_dashed() {
    let html = render_html(&[small_tree()]);
    let dashed = lines_with(&html, "class=\"prereq or\"");
    assert_eq!(dashed.len(), 2, "{dashed:?}");
    assert!(html.contains(".prereq.or"));
    assert!(html.contains("stroke-dasharray"));
}

#[test]
fn exclusive_is_red_marker() {
    let html = render_html(&[small_tree()]);
    assert_eq!(lines_with(&html, "class=\"excl\"").len(), 1);
    assert_eq!(lines_with(&html, "class=\"excl-mark\"").len(), 1);
    assert!(html.contains("--excl:"));
}

#[test]
fn labels_and_costs_are_shown() {
    let html = render_html(&[small_tree()]);
    assert!(html.contains(">Industrial Effort<"));
    assert!(html.contains(">35 days<"));
    assert!(html.contains(">70 days<"));
    // Long labels wrap into several lines; the full label stays in the tooltip.
    assert!(lines_with(&html, "<tspan").len() >= 2);
    assert!(html.contains("A rather long focus name that needs wrapping over lines"));
    assert!(html.contains("Build more factories."));
    assert!(html.contains("GFX_production"));
}

#[test]
fn positions_follow_game_spacing() {
    let html = render_html(&[small_tree()]);
    // Box centres are UNIT_X / UNIT_Y apart per game unit.
    let a = format!("data-x=\"{}\"", 0);
    let b = format!("data-x=\"{}\"", 4 * march_preview::UNIT_X);
    assert!(html.contains(&a) && html.contains(&b), "{html}");
    assert!(html.contains(&format!("data-y=\"{}\"", 2 * march_preview::UNIT_Y)));
}

#[test]
fn dangling_edges_are_skipped() {
    let mut tree = small_tree();
    tree.edges.push(prereq("m__Elsewhere", "m__A", 1));
    tree.edges.push(excl("m__A", "m__Nowhere"));
    let html = render_html(&[tree]);
    assert_eq!(lines_with(&html, "class=\"prereq").len(), 5);
    assert_eq!(lines_with(&html, "class=\"excl\"").len(), 1);
}

#[test]
fn no_external_resources() {
    let html = render_html(&[small_tree()]);
    assert!(!html.contains("http://"));
    assert!(!html.contains("https://"));
    assert!(!html.contains("src="));
    assert!(!html.contains("@import"));
}

#[test]
fn several_trees_get_a_selector() {
    let mut other = small_tree();
    other.title = "France".into();
    let one = render_html(&[small_tree()]);
    assert!(!one.contains("<select"));
    let two = render_html(&[small_tree(), other]);
    assert!(two.contains("<select"));
    assert!(two.contains(">Belgium</option>"));
    assert!(two.contains(">France</option>"));
    assert_eq!(lines_with(&two, "<svg class=\"tree\"").len(), 2);
}

#[test]
fn empty_tree_renders() {
    let html = render_html(&[TreePreview {
        title: "Empty".into(),
        nodes: vec![],
        edges: vec![],
    }]);
    assert!(html.contains("<svg"));
}
