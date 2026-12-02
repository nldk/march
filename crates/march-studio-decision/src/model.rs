//! One decision category read out of its document's source: the category
//! (an [`EventModel`] whose children are the decisions), each decision's own
//! fields, clauses and blocks, and the spans the edit operations need. Read
//! fresh from the text (cached while the text is unchanged), so it never goes
//! stale after an edit, undo or reload.

use march_diagnostics::FileId;
use march_edit::DeclPath;
use march_studio_event::model::{EventModel, TextValue};
use march_syntax::ast::{BodyEntry, BodyEntryKind, Item, ItemKind};

/// One decision of the category.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecisionEntry {
    /// The decision itself (its own children, if any, are not used).
    pub model: EventModel,
    /// What moves when the decision is reordered: the entry (attributes
    /// included) and the `///` doc comment lines right above it.
    pub span: (u32, u32),
    /// Spans of the `@if (…) { … }` groups the decision is inside,
    /// outermost first. Decisions only trade places within the same groups.
    pub groups: Vec<(u32, u32)>,
}

impl DecisionEntry {
    pub fn path(&self) -> &DeclPath {
        &self.model.path
    }

    /// The declared name (`ReformCabinet`).
    pub fn name(&self) -> &str {
        &self.model.name
    }

    /// The shown name: the name field's text, or the declared name.
    pub fn title(&self, field: &str) -> String {
        match self.model.field_text(field) {
            TextValue::Literal(s) if !s.is_empty() => s,
            TextValue::Code(c) => c,
            _ => self.model.name.clone(),
        }
    }

    /// The source of a field's value, if written.
    pub fn field(&self, name: &str) -> Option<&str> {
        self.model.field_source(name)
    }

    /// The condition source of a clause, if written.
    pub fn clause(&self, name: &str) -> Option<&str> {
        self.model.clauses.get(name).map(String::as_str)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CategoryModel {
    pub category: EventModel,
    pub decisions: Vec<DecisionEntry>,
}

impl CategoryModel {
    /// The declaration at `path` in `text` with its `child` declarations
    /// (`decision`).
    pub fn read(text: &str, path: &DeclPath, child: &str) -> Option<CategoryModel> {
        let category = EventModel::read(text, path, child)?;
        let groups = cond_groups(text);
        let decisions = category
            .options
            .iter()
            .filter_map(|o| {
                let model = EventModel::read(text, &o.path, "")?;
                let start = with_doc_comments(text, o.entry_span.0);
                let groups = groups
                    .iter()
                    .copied()
                    .filter(|g| g.0 <= o.entry_span.0 && o.entry_span.1 <= g.1)
                    .collect();
                Some(DecisionEntry {
                    model,
                    span: (start, o.entry_span.1),
                    groups,
                })
            })
            .collect();
        Some(CategoryModel {
            category,
            decisions,
        })
    }

    pub fn path(&self) -> &DeclPath {
        &self.category.path
    }

    /// Index of the decision at `path`.
    pub fn index_of(&self, path: &DeclPath) -> Option<usize> {
        self.decisions.iter().position(|d| d.path() == path)
    }

    /// Whether decision `from` can move to position `to` (both in range,
    /// and no `@if` group boundary between them).
    pub fn can_move(&self, from: usize, to: usize) -> bool {
        let n = self.decisions.len();
        if from >= n || to >= n || from == to {
            return false;
        }
        let (lo, hi) = (from.min(to), from.max(to));
        let first = &self.decisions[lo].groups;
        self.decisions[lo..=hi].iter().all(|d| &d.groups == first)
    }
}

/// `start` moved up over the `///` lines directly above it (only
/// whitespace before them on their lines).
fn with_doc_comments(text: &str, start: u32) -> u32 {
    let line_start = |at: usize| text[..at].rfind('\n').map_or(0, |i| i + 1);
    let mut begin = start as usize;
    // Only when the entry starts its line.
    let mut line = line_start(begin);
    if !text[line..begin].trim().is_empty() {
        return start;
    }
    while line > 0 {
        let prev = line_start(line - 1);
        let content = &text[prev..line - 1];
        if !content.trim().starts_with("///") {
            break;
        }
        begin = prev + (content.len() - content.trim_start().len());
        line = prev;
    }
    begin as u32
}

/// Spans of every `@if` group in the file (top level and in bodies).
fn cond_groups(text: &str) -> Vec<(u32, u32)> {
    let (file, _) = march_syntax::parse(FileId(0), text);
    let mut out = Vec::new();
    items(&file.items, &mut out);
    out
}

fn items(items_: &[Item], out: &mut Vec<(u32, u32)>) {
    for item in items_ {
        match &item.kind {
            ItemKind::CondGroup(g) => {
                out.push((g.span.start, g.span.end));
                items(&g.contents, out);
            }
            ItemKind::Declaration(d) => body(d.body.as_deref().unwrap_or(&[]), out),
            _ => {}
        }
    }
}

fn body(entries: &[BodyEntry], out: &mut Vec<(u32, u32)>) {
    for e in entries {
        match &e.kind {
            BodyEntryKind::CondGroup(g) => {
                out.push((g.span.start, g.span.end));
                body(&g.contents, out);
            }
            BodyEntryKind::Nested(d) => body(d.body.as_deref().unwrap_or(&[]), out),
            _ => {}
        }
    }
}

/// `30 days` / `30` → 30.
pub fn parse_days(src: &str) -> Option<i64> {
    let s = src.trim();
    let s = s
        .strip_suffix("days")
        .or_else(|| s.strip_suffix("day"))
        .unwrap_or(s);
    s.trim().parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    pub(crate) const EXAMPLE: &str = include_str!("../../../examples/valid/decisions_basic.march");

    fn path(name: &str) -> DeclPath {
        DeclPath {
            file: PathBuf::from("src/decisions.march"),
            segments: vec![("decisionCategory".into(), name.into())],
        }
    }

    #[test]
    fn reads_the_example_category() {
        let m = CategoryModel::read(EXAMPLE, &path("BelgianPolitics"), "decision").unwrap();
        assert_eq!(
            m.category.field_text("name"),
            TextValue::Literal("Belgian Politics".into())
        );
        assert_eq!(
            m.category.clauses.get("visible").map(String::as_str),
            Some("stability < 70%")
        );
        let names: Vec<&str> = m.decisions.iter().map(|d| d.name()).collect();
        assert_eq!(names, ["ReformCabinet", "GovernmentCrisis"]);
        let reform = &m.decisions[0];
        assert_eq!(reform.title("name"), "Reform the Cabinet");
        assert_eq!(reform.field("cost"), Some("50"));
        assert_eq!(reform.field("days"), Some("30 days"));
        assert_eq!(reform.clause("available"), Some("!atWar"));
        assert_eq!(
            reform.model.blocks.get("complete").map(String::as_str),
            Some("stability += 5%")
        );
        assert_eq!(
            reform.path().segments,
            vec![
                ("decisionCategory".to_owned(), "BelgianPolitics".to_owned()),
                ("decision".to_owned(), "ReformCabinet".to_owned()),
            ]
        );
        let entry = &EXAMPLE[reform.span.0 as usize..reform.span.1 as usize];
        assert!(entry.starts_with("decision ReformCabinet {"), "{entry}");
        assert!(entry.ends_with('}'));
        assert!(reform.groups.is_empty());
        assert_eq!(m.decisions[1].title("name"), "Government Crisis");
        assert!(m.can_move(0, 1));
        assert!(!m.can_move(0, 2));
        assert!(!m.can_move(1, 1));
    }

    #[test]
    fn doc_comments_travel_with_their_decision() {
        let text = "decisionCategory C {\n    name = \"C\"\n    // stays\n    /// The first.\n    ///   More.\n    @allow(W1)\n    decision A {\n    }\n    decision B {\n    }\n}\n";
        let m = CategoryModel::read(text, &path("C"), "decision").unwrap();
        let a = &text[m.decisions[0].span.0 as usize..m.decisions[0].span.1 as usize];
        assert!(
            a.starts_with("/// The first.\n    ///   More.\n    @allow(W1)\n    decision A"),
            "{a}"
        );
        // A decision sharing its line with something else keeps its start.
        let text = "decisionCategory C { name = \"C\" decision A { } }\n";
        let m = CategoryModel::read(text, &path("C"), "decision").unwrap();
        let a = &text[m.decisions[0].span.0 as usize..m.decisions[0].span.1 as usize];
        assert_eq!(a, "decision A { }");
    }

    #[test]
    fn decisions_in_if_groups_only_move_within_them() {
        let text = "decisionCategory C {\n    name = \"C\"\n    decision A {\n    }\n    @if(debug) {\n        decision B {\n        }\n        decision D {\n        }\n    }\n    decision E {\n    }\n}\n";
        let m = CategoryModel::read(text, &path("C"), "decision").unwrap();
        let names: Vec<&str> = m.decisions.iter().map(|d| d.name()).collect();
        assert_eq!(names, ["A", "B", "D", "E"]);
        assert!(m.decisions[0].groups.is_empty());
        assert_eq!(m.decisions[1].groups.len(), 1);
        assert!(m.can_move(1, 2));
        assert!(!m.can_move(0, 1));
        assert!(!m.can_move(2, 3));
        assert!(!m.can_move(0, 3));
    }

    #[test]
    fn missing_category_reads_as_none() {
        assert!(CategoryModel::read(EXAMPLE, &path("Nope"), "decision").is_none());
    }

    #[test]
    fn days() {
        assert_eq!(parse_days("30 days"), Some(30));
        assert_eq!(parse_days(" 1 day"), Some(1));
        assert_eq!(parse_days("7"), Some(7));
        assert_eq!(parse_days("x"), None);
    }
}
