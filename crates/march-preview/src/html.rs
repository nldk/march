//! HTML + inline SVG renderer.
//!
//! Everything is integer pixel arithmetic over the input order, so the same
//! trees always give the same bytes. All user text goes through [`esc`].

use crate::{EdgeKind, PreviewNode, TreePreview};
use std::collections::HashMap;
use std::fmt::Write;

/// Pixels per game unit, horizontally and vertically (the game's grid).
pub const UNIT_X: i32 = 96;
pub const UNIT_Y: i32 = 130;
/// Box size in pixels.
pub const BOX_W: i32 = 168;
pub const BOX_H: i32 = 84;

/// Empty space around the outermost boxes.
const MARGIN: i32 = 40;
/// Label wrapping: columns per line (wide characters count two), lines.
const LINE_COLS: usize = 22;
const MAX_LINES: usize = 3;
const LINE_H: i32 = 15;

/// Escapes text for HTML text and attribute values. Control characters
/// other than tab and newline become U+FFFD.
fn esc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            '\t' | '\n' => out.push(c),
            c if c.is_control() => out.push('\u{FFFD}'),
            c => out.push(c),
        }
    }
    out
}

/// Rough display width: East Asian scripts take two columns.
fn width(c: char) -> usize {
    if (c as u32) >= 0x2E80 { 2 } else { 1 }
}

/// Greedy word wrap into at most [`MAX_LINES`] lines of [`LINE_COLS`]
/// columns; words longer than a line are split; overflow ends in `…`.
fn wrap(text: &str) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    let mut line = String::new();
    let mut cols = 0;
    for word in text.split_whitespace() {
        let w: usize = word.chars().map(width).sum();
        if cols > 0 && cols + 1 + w <= LINE_COLS {
            line.push(' ');
            line.push_str(word);
            cols += 1 + w;
            continue;
        }
        if cols > 0 {
            lines.push(std::mem::take(&mut line));
            cols = 0;
        }
        for c in word.chars() {
            if cols + width(c) > LINE_COLS {
                lines.push(std::mem::take(&mut line));
                cols = 0;
            }
            line.push(c);
            cols += width(c);
        }
    }
    if !line.is_empty() {
        lines.push(line);
    }
    if lines.len() > MAX_LINES {
        lines.truncate(MAX_LINES);
        let last = &mut lines[MAX_LINES - 1];
        while last.chars().map(width).sum::<usize>() + 1 > LINE_COLS {
            last.pop();
        }
        last.push('…');
    }
    lines
}

/// Box centre in pixels.
fn centre(n: &PreviewNode) -> (i32, i32) {
    (n.x * UNIT_X, n.y * UNIT_Y)
}

fn tooltip(n: &PreviewNode) -> String {
    let mut t = format!("{}\n{} · {} days", n.label, n.id, n.cost_days);
    if let Some(icon) = &n.icon {
        let _ = write!(t, " · {icon}");
    }
    if !n.tooltip.is_empty() {
        let _ = write!(t, "\n\n{}", n.tooltip);
    }
    t
}

fn render_tree(out: &mut String, index: usize, tree: &TreePreview) {
    let mut by_id: HashMap<&str, &PreviewNode> = HashMap::new();
    for n in &tree.nodes {
        by_id.entry(n.id.as_str()).or_insert(n);
    }
    let edges: Vec<_> = tree
        .edges
        .iter()
        .filter_map(|e| Some((e, *by_id.get(e.from.as_str())?, *by_id.get(e.to.as_str())?)))
        .collect();
    let mut group_size: HashMap<(&str, usize), usize> = HashMap::new();
    for (e, _, _) in &edges {
        if let EdgeKind::Prerequisite { group } = e.kind {
            *group_size.entry((e.to.as_str(), group)).or_default() += 1;
        }
    }

    let (hw, hh) = (BOX_W / 2, BOX_H / 2);
    let view = if tree.nodes.is_empty() {
        (0, 0, 400, 200)
    } else {
        let xs = tree.nodes.iter().map(|n| centre(n).0);
        let ys = tree.nodes.iter().map(|n| centre(n).1);
        let (x0, x1) = (xs.clone().min().unwrap_or(0), xs.max().unwrap_or(0));
        let (y0, y1) = (ys.clone().min().unwrap_or(0), ys.max().unwrap_or(0));
        (
            x0 - hw - MARGIN,
            y0 - hh - MARGIN,
            x1 - x0 + BOX_W + 2 * MARGIN,
            y1 - y0 + BOX_H + 2 * MARGIN,
        )
    };
    let hidden = if index == 0 { "" } else { " hidden" };
    let _ = writeln!(
        out,
        "<section class=\"view\" data-index=\"{index}\"{hidden}>\n\
         <svg class=\"tree\" viewBox=\"{} {} {} {}\" role=\"img\" aria-label=\"{}\">",
        view.0,
        view.1,
        view.2,
        view.3,
        esc(&tree.title)
    );

    // Prerequisites: elbow from the bottom of `from` to the top of `to`.
    out.push_str("<g class=\"edges\">\n");
    for (e, a, b) in &edges {
        let EdgeKind::Prerequisite { group } = e.kind else {
            continue;
        };
        let or = group_size[&(e.to.as_str(), group)] > 1;
        let ((ax, ay), (bx, by)) = (centre(a), centre(b));
        let (start, end) = (ay + hh, by - hh);
        let mid = end - (UNIT_Y - BOX_H) / 2;
        let _ = writeln!(
            out,
            "<path class=\"prereq{}\" data-from=\"{}\" data-to=\"{}\" d=\"M{ax} {start}V{mid}H{bx}V{end}\"/>",
            if or { " or" } else { "" },
            esc(&e.from),
            esc(&e.to)
        );
    }
    out.push_str("</g>\n<g class=\"nodes\">\n");

    for n in &tree.nodes {
        let (cx, cy) = centre(n);
        let _ = writeln!(
            out,
            "<g class=\"focus\" tabindex=\"0\" data-id=\"{}\" data-x=\"{cx}\" data-y=\"{cy}\">\n\
             <title>{}</title>\n\
             <rect x=\"{}\" y=\"{}\" width=\"{BOX_W}\" height=\"{BOX_H}\" rx=\"6\"/>",
            esc(&n.id),
            esc(&tooltip(n)),
            cx - hw,
            cy - hh
        );
        let lines = wrap(&n.label);
        let first = cy - 6 - (lines.len().max(1) as i32 - 1) * LINE_H / 2;
        let _ = write!(out, "<text class=\"label\" x=\"{cx}\" y=\"{first}\">");
        for (i, line) in lines.iter().enumerate() {
            let dy = if i == 0 { 0 } else { LINE_H };
            let _ = write!(
                out,
                "{}<tspan x=\"{cx}\" dy=\"{dy}\">{}</tspan>",
                if i == 0 { "" } else { "\n" },
                esc(line)
            );
        }
        let _ = writeln!(
            out,
            "</text>\n<text class=\"cost\" x=\"{cx}\" y=\"{}\">{} days</text>\n</g>",
            cy + hh - 9,
            n.cost_days
        );
    }
    out.push_str("</g>\n<g class=\"exclusions\">\n");

    // Exclusions: red line between the facing sides, marker in the middle.
    for (e, a, b) in &edges {
        if e.kind != EdgeKind::Exclusive {
            continue;
        }
        let ((ax, ay), (bx, by)) = (centre(a), centre(b));
        let (p, q) = if ay == by || (ax - bx).abs() >= BOX_W {
            let s = if ax <= bx { 1 } else { -1 };
            ((ax + s * hw, ay), (bx - s * hw, by))
        } else {
            let s = if ay <= by { 1 } else { -1 };
            ((ax, ay + s * hh), (bx, by - s * hh))
        };
        let (mx, my) = ((p.0 + q.0).div_euclid(2), (p.1 + q.1).div_euclid(2));
        let _ = writeln!(
            out,
            "<line class=\"excl\" data-from=\"{}\" data-to=\"{}\" x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\"/>",
            esc(&e.from),
            esc(&e.to),
            p.0,
            p.1,
            q.0,
            q.1
        );
        let _ = writeln!(
            out,
            "<g class=\"excl-mark\"><title>mutually exclusive</title><circle cx=\"{mx}\" cy=\"{my}\" r=\"9\"/><path d=\"M{} {}L{} {}\"/></g>",
            mx - 5,
            my + 5,
            mx + 5,
            my - 5
        );
    }
    out.push_str("</g>\n</svg>\n</section>\n");
}

const STYLE: &str = r#"<style>
:root {
  color-scheme: light dark;
  --bg: #f4f1ea; --fg: #1f1d1a; --muted: #6d675d;
  --box: #fffdf8; --box-stroke: #8c806a; --line: #5b5347;
  --excl: #c62828; --accent: #2f6fde;
}
@media (prefers-color-scheme: dark) {
  :root {
    --bg: #16171a; --fg: #e9e6e0; --muted: #9b958a;
    --box: #23252a; --box-stroke: #7a705e; --line: #aaa192;
    --excl: #ef5350; --accent: #7aa7ff;
  }
}
* { box-sizing: border-box; }
html, body { margin: 0; height: 100%; background: var(--bg); color: var(--fg);
  font: 14px/1.4 system-ui, -apple-system, "Segoe UI", sans-serif; }
body { display: flex; flex-direction: column; }
header { display: flex; gap: 16px; align-items: center; flex-wrap: wrap;
  padding: 8px 16px; border-bottom: 1px solid var(--box-stroke); }
h1 { font-size: 16px; margin: 0; }
select { font: inherit; color: inherit; background: var(--box);
  border: 1px solid var(--box-stroke); border-radius: 4px; padding: 2px 6px; }
.hint { color: var(--muted); font-size: 12px; }
.legend { display: flex; gap: 12px; color: var(--muted); font-size: 12px; align-items: center; }
.legend svg { vertical-align: middle; }
main { flex: 1; min-height: 0; position: relative; }
.view { position: absolute; inset: 0; }
.view[hidden] { display: none; }
svg.tree { width: 100%; height: 100%; display: block; cursor: grab; touch-action: none;
  user-select: none; -webkit-user-select: none; }
svg.tree.dragging { cursor: grabbing; }
.prereq, .lg-req, .lg-or { fill: none; stroke: var(--line); stroke-width: 2; }
.prereq.or, .lg-or { stroke-dasharray: 7 5; }
.excl, .lg-excl { stroke: var(--excl); stroke-width: 2.5; }
.excl-mark circle { fill: var(--bg); stroke: var(--excl); stroke-width: 2.5; }
.excl-mark path { stroke: var(--excl); stroke-width: 2.5; }
.focus rect { fill: var(--box); stroke: var(--box-stroke); stroke-width: 1.5; }
.focus:hover rect, .focus:focus rect, .focus.hl rect { stroke: var(--accent); stroke-width: 3; }
.focus:focus { outline: none; }
.label { fill: var(--fg); font-size: 13px; font-weight: 600; text-anchor: middle; }
.cost { fill: var(--muted); font-size: 11px; text-anchor: middle; }
.prereq.hl { stroke: var(--accent); stroke-width: 3; }
.excl.hl { stroke-width: 4; }
</style>
"#;

const SCRIPT: &str = r#"<script>
(function () {
  "use strict";
  var views = document.querySelectorAll(".view");
  function box(svg) { var v = svg.viewBox.baseVal; return [v.x, v.y, v.width, v.height]; }
  function set(svg, b) { svg.setAttribute("viewBox", b.join(" ")); }
  function point(svg, e) {
    var m = svg.getScreenCTM();
    if (!m) { return null; }
    var p = svg.createSVGPoint(); p.x = e.clientX; p.y = e.clientY;
    return p.matrixTransform(m.inverse());
  }
  views.forEach(function (view) {
    var svg = view.querySelector("svg");
    var initial = box(svg);
    var drag = null;
    svg.addEventListener("wheel", function (e) {
      e.preventDefault();
      var p = point(svg, e); if (!p) { return; }
      var k = Math.pow(1.0015, e.deltaY), b = box(svg);
      var w = b[2] * k, h = b[3] * k;
      if (w < 50 || w > initial[2] * 20) { return; }
      set(svg, [p.x - (p.x - b[0]) * k, p.y - (p.y - b[1]) * k, w, h]);
    }, { passive: false });
    svg.addEventListener("pointerdown", function (e) {
      if (e.button !== 0) { return; }
      var m = svg.getScreenCTM(); if (!m) { return; }
      drag = { x: e.clientX, y: e.clientY, b: box(svg), s: 1 / m.a };
      svg.setPointerCapture(e.pointerId); svg.classList.add("dragging");
    });
    svg.addEventListener("pointermove", function (e) {
      if (!drag) { return; }
      var b = drag.b.slice();
      b[0] -= (e.clientX - drag.x) * drag.s; b[1] -= (e.clientY - drag.y) * drag.s;
      set(svg, b);
    });
    function end() { drag = null; svg.classList.remove("dragging"); }
    svg.addEventListener("pointerup", end);
    svg.addEventListener("pointercancel", end);
    svg.addEventListener("dblclick", function () { set(svg, initial); });
    view.resetView = function () { set(svg, initial); };
    var edges = svg.querySelectorAll("[data-from]");
    svg.querySelectorAll(".focus").forEach(function (node) {
      var id = node.getAttribute("data-id");
      function mark(on) {
        node.classList.toggle("hl", on);
        edges.forEach(function (edge) {
          if (edge.getAttribute("data-from") === id || edge.getAttribute("data-to") === id) {
            edge.classList.toggle("hl", on);
          }
        });
      }
      node.addEventListener("mouseenter", function () { mark(true); });
      node.addEventListener("mouseleave", function () { mark(false); });
    });
  });
  var select = document.getElementById("tree-select");
  if (select) {
    select.addEventListener("change", function () {
      views.forEach(function (v) { v.hidden = v.getAttribute("data-index") !== select.value; });
    });
  }
  document.addEventListener("keydown", function (e) {
    if (e.key !== "0" || e.target.tagName === "SELECT") { return; }
    views.forEach(function (v) { if (!v.hidden && v.resetView) { v.resetView(); } });
  });
})();
</script>
"#;

const LEGEND: &str = "<span class=\"legend\">\
<span><svg width=\"28\" height=\"8\"><path class=\"lg-req\" d=\"M0 4H28\"/></svg> required</span>\
<span><svg width=\"28\" height=\"8\"><path class=\"lg-or\" d=\"M0 4H28\"/></svg> one of</span>\
<span><svg width=\"28\" height=\"8\"><path class=\"lg-excl\" d=\"M0 4H28\"/></svg> mutually exclusive</span>\
</span>";

/// One self-contained HTML page showing `trees` (a selector switches between
/// them when there are several). No network access is needed to view it.
pub fn render_html(trees: &[TreePreview]) -> String {
    let page_title = match trees {
        [one] => one.title.as_str(),
        _ => "Tree preview",
    };
    let mut out = String::new();
    let _ = writeln!(
        out,
        "<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n\
         <title>{}</title>",
        esc(page_title)
    );
    out.push_str(STYLE);
    out.push_str("</head>\n<body>\n<header>\n");
    if trees.len() > 1 {
        out.push_str("<select id=\"tree-select\" aria-label=\"Tree\">\n");
        for (i, t) in trees.iter().enumerate() {
            let _ = writeln!(out, "<option value=\"{i}\">{}</option>", esc(&t.title));
        }
        out.push_str("</select>\n");
    } else {
        let _ = writeln!(out, "<h1>{}</h1>", esc(page_title));
    }
    out.push_str(LEGEND);
    out.push_str(
        "\n<span class=\"hint\">Drag to pan · wheel to zoom · double-click or 0 to reset · hover for details</span>\n</header>\n<main>\n",
    );
    for (i, tree) in trees.iter().enumerate() {
        render_tree(&mut out, i, tree);
    }
    out.push_str("</main>\n");
    out.push_str(SCRIPT);
    out.push_str("</body>\n</html>\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wrap_short_and_long() {
        assert_eq!(wrap("Industrial Effort"), vec!["Industrial Effort"]);
        assert_eq!(
            wrap("A rather long focus name that needs wrapping"),
            vec!["A rather long focus", "name that needs", "wrapping"]
        );
        let many = wrap("one two three four five six seven eight nine ten eleven twelve thirteen");
        assert_eq!(many.len(), MAX_LINES);
        assert!(many[2].ends_with('…'));
        assert_eq!(wrap(&"x".repeat(30)), vec!["x".repeat(22), "x".repeat(8)]);
        assert!(wrap("").is_empty());
        // Wide characters count two columns.
        assert_eq!(wrap(&"日".repeat(12)).len(), 2);
    }

    #[test]
    fn esc_controls() {
        assert_eq!(esc("a\u{0}b\nc"), "a\u{FFFD}b\nc");
    }
}
