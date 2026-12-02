//! What each gesture of the decision editor writes: user intents →
//! `march_edit::EditOp`s. Pure functions over a [`CategoryModel`] read from
//! the current text, so spans always match the document. Field edits reuse
//! the event editor's (`march_studio_event::ops`) on the decision's model.

use crate::model::CategoryModel;
use march_edit::EditOp;
use march_studio_event::model::EventModel;
use march_studio_ui::PickKind;
use march_studio_ui::places;

/// Moves decision `from` to position `to` (source order), as one text
/// replacement over the decisions from the first to the last moved: the
/// decisions trade places, what lies between them (blank lines, comments,
/// other entries) stays where it is; nothing outside that range changes.
/// `text` is the document the model was read from. `None` when the move is
/// not possible (see [`CategoryModel::can_move`]).
pub fn move_decision(m: &CategoryModel, text: &str, from: usize, to: usize) -> Option<EditOp> {
    if !m.can_move(from, to) {
        return None;
    }
    let (lo, hi) = (from.min(to), from.max(to));
    let spans: Vec<(u32, u32)> = m.decisions[lo..=hi].iter().map(|d| d.span).collect();
    let s = |(a, b): (u32, u32)| text.get(a as usize..b as usize);
    let mut order: Vec<usize> = (0..spans.len()).collect();
    let moved = order.remove(from - lo);
    order.insert(to - lo, moved);
    let mut out = String::new();
    for (k, &i) in order.iter().enumerate() {
        out.push_str(s(spans[i])?);
        if k + 1 < spans.len() {
            out.push_str(s((spans[k].1, spans[k + 1].0))?);
        }
    }
    Some(EditOp::ReplaceText {
        file: m.path().file.clone(),
        start: spans[0].0,
        end: spans[spans.len() - 1].1,
        text: out,
    })
}

/// A free declaration name: `base`, else `base2`, `base3`…
pub fn free_name(base: &str, taken: &dyn Fn(&str) -> bool) -> String {
    if !taken(base) {
        return base.to_owned();
    }
    (2..)
        .map(|n| format!("{base}{n}"))
        .find(|n| !taken(n))
        .expect("some number is free")
}

/// A new decision at the end of the category, named `name` (see
/// [`free_name`]), with a shown name and a starting cost.
pub fn add_decision(
    m: &CategoryModel,
    keyword: &str,
    name: &str,
    name_field: &str,
    cost_field: &str,
) -> EditOp {
    EditOp::AddDecl {
        file: m.path().file.clone(),
        parent: Some(m.path().clone()),
        text: format!(
            "{keyword} {name} {{\n    {name_field} = \"New decision\"\n    {cost_field} = 25\n}}"
        ),
    }
}

/// Takes item `index` out of the literal list of places in field `field`
/// of `m` (a chip's ×): only that item, its name comment and its comma
/// change (`march_studio_ui::places::remove_entry`). `text` is the
/// document `m` was read from; `kind` the field's list kind. `None` when
/// the field is not written or not a literal list.
pub fn remove_list_item(
    m: &EventModel,
    text: &str,
    field: &str,
    kind: PickKind,
    index: usize,
) -> Option<EditOp> {
    let (s, e) = *m.field_spans.get(field)?;
    places::remove_op(&m.path.file, text, s as usize..e as usize, kind, index)
}

pub fn remove_decision(m: &CategoryModel, index: usize) -> Option<EditOp> {
    Some(EditOp::RemoveDecl {
        decl: m.decisions.get(index)?.path().clone(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use march_diagnostics::FileId;
    use march_edit::DeclPath;
    use std::path::PathBuf;

    const EXAMPLE: &str = include_str!("../../../examples/valid/decisions_basic.march");

    fn path(name: &str) -> DeclPath {
        DeclPath {
            file: PathBuf::from("src/decisions.march"),
            segments: vec![("decisionCategory".into(), name.into())],
        }
    }

    fn model(text: &str, name: &str) -> CategoryModel {
        CategoryModel::read(text, &path(name), "decision").unwrap()
    }

    fn replace(text: &str, op: &EditOp) -> String {
        let EditOp::ReplaceText {
            start,
            end,
            text: t,
            ..
        } = op
        else {
            panic!("not ReplaceText: {op:?}")
        };
        format!(
            "{}{}{}",
            &text[..*start as usize],
            t,
            &text[*end as usize..]
        )
    }

    fn names(m: &CategoryModel) -> Vec<String> {
        m.decisions.iter().map(|d| d.name().to_owned()).collect()
    }

    const FOUR: &str = "// Before.\ndecisionCategory C for BEL {\n    name = \"C\"\n\n    /// First.\n    decision A {\n        cost = 1\n    }\n\n    // between A and B\n    decision B {\n        cost = 2\n    }\n    icon = generic\n    @allow(W1)\n    decision D { cost = 3 }\n\n    decision E {\n        cost = 4\n    }\n}\n// After.\n";

    #[test]
    fn reorder_keeps_other_text_byte_identical() {
        let m = model(FOUR, "C");
        for (from, to, want) in [
            (0, 3, ["B", "D", "E", "A"]),
            (3, 0, ["E", "A", "B", "D"]),
            (1, 2, ["A", "D", "B", "E"]),
            (2, 1, ["A", "D", "B", "E"]),
            (0, 1, ["B", "A", "D", "E"]),
        ] {
            let op = move_decision(&m, FOUR, from, to).unwrap();
            let EditOp::ReplaceText { start, end, .. } = &op else {
                panic!()
            };
            let after = replace(FOUR, &op);
            let (_, diags) = march_syntax::parse(FileId(0), &after);
            assert!(diags.is_empty(), "{diags:?}\n{after}");
            let m2 = model(&after, "C");
            assert_eq!(names(&m2), want, "{from}→{to}\n{after}");
            // Byte-identical before and after the replaced range.
            let (s, e) = (*start as usize, *end as usize);
            assert_eq!(&after[..s], &FOUR[..s]);
            assert_eq!(&after[after.len() - (FOUR.len() - e)..], &FOUR[e..]);
            // Every decision's text is unchanged, only its place.
            for d in &m.decisions {
                let i = m2.index_of(&path_of(d.name())).unwrap();
                let span = m2.decisions[i].span;
                assert_eq!(
                    &after[span.0 as usize..span.1 as usize],
                    &FOUR[d.span.0 as usize..d.span.1 as usize]
                );
            }
            // Comments and other entries between decisions stay put.
            for kept in ["    // between A and B\n", "    icon = generic\n"] {
                assert_eq!(after.matches(kept).count(), 1, "{after}");
            }
        }
        // The doc comment moved with A; the attribute with D.
        let after = replace(FOUR, &move_decision(&m, FOUR, 0, 3).unwrap());
        assert!(after.contains("/// First.\n    decision A {"), "{after}");
        assert!(after.contains("@allow(W1)\n    decision D {"), "{after}");
        assert!(move_decision(&m, FOUR, 0, 0).is_none());
        assert!(move_decision(&m, FOUR, 0, 4).is_none());
    }

    fn path_of(decision: &str) -> DeclPath {
        let mut p = path("C");
        p.segments.push(("decision".into(), decision.into()));
        p
    }

    #[test]
    fn reorder_refuses_crossing_an_if_group() {
        let text = "decisionCategory C {\n    decision A {\n    }\n    @if(debug) {\n        decision B {\n        }\n    }\n}\n";
        let m = model(text, "C");
        assert!(move_decision(&m, text, 0, 1).is_none());
    }

    #[test]
    fn new_decision_gets_a_free_name_and_parses() {
        let m = model(EXAMPLE, "BelgianPolitics");
        let taken = |n: &str| m.decisions.iter().any(|d| d.name() == n);
        assert_eq!(free_name("ReformCabinet", &taken), "ReformCabinet2");
        assert_eq!(free_name("NewDecision", &taken), "NewDecision");
        let op = add_decision(&m, "decision", "NewDecision", "name", "cost");
        let EditOp::AddDecl { file, parent, text } = &op else {
            panic!()
        };
        assert_eq!(file, &PathBuf::from("src/decisions.march"));
        assert_eq!(parent.as_ref(), Some(&path("BelgianPolitics")));
        let src = format!("decisionCategory C {{\n{text}\n}}\n");
        let m2 = model(&src, "C");
        assert_eq!(names(&m2), ["NewDecision"]);
        assert_eq!(m2.decisions[0].title("name"), "New decision");
        assert_eq!(m2.decisions[0].field("cost"), Some("25"));
    }

    const LISTS: &str = "// Before.\ndecisionCategory C for BEL {\n    decision A {\n        targetStates = [State(6) /* Flanders */, State(7) /* Wallonia */, State(8)] // keep\n        targetCountries = [\n            BEL, // Belgium\n            HOL, // Netherlands\n            LUX // Luxembourg\n        ]\n        cost = 5\n    }\n    decision B {\n        targetStates = [State(6) /* Flanders */]\n        targetCountries = coreCountries\n    }\n}\n// After.\n";

    fn decision(text: &str, name: &str) -> EventModel {
        let m = model(text, "C");
        let i = m.index_of(&path_of(name)).unwrap();
        m.decisions[i].model.clone()
    }

    /// Removes item `i` of `field` of decision `d` in [`LISTS`]; checks
    /// that only the removed bytes changed and the result parses.
    fn remove_item(d: &str, field: &str, kind: PickKind, i: usize) -> String {
        let op = remove_list_item(&decision(LISTS, d), LISTS, field, kind, i).unwrap();
        let EditOp::ReplaceText {
            start, end, text, ..
        } = &op
        else {
            panic!("{op:?}")
        };
        assert!(text.is_empty(), "only deletes: {text:?}");
        let after = replace(LISTS, &op);
        let (s, e) = (*start as usize, *end as usize);
        assert_eq!(&after[..s], &LISTS[..s]);
        assert_eq!(&after[s..], &LISTS[e..]);
        let (_, diags) = march_syntax::parse(FileId(0), &after);
        assert!(diags.is_empty(), "{diags:?}\n{after}");
        after
    }

    fn field_after(after: &str, d: &str, field: &str) -> String {
        decision(after, d).field_source(field).unwrap().to_owned()
    }

    #[test]
    fn removing_a_chip_edits_only_that_item() {
        let k = PickKind::States;
        // First, middle, last of a one-line list with name comments; the
        // comment after the list stays.
        let after = remove_item("A", "targetStates", k, 0);
        assert_eq!(
            field_after(&after, "A", "targetStates"),
            "[State(7) /* Wallonia */, State(8)]"
        );
        assert!(after.contains("State(8)] // keep\n"), "{after}");
        let after = remove_item("A", "targetStates", k, 1);
        assert_eq!(
            field_after(&after, "A", "targetStates"),
            "[State(6) /* Flanders */, State(8)]"
        );
        let after = remove_item("A", "targetStates", k, 2);
        assert_eq!(
            field_after(&after, "A", "targetStates"),
            "[State(6) /* Flanders */, State(7) /* Wallonia */]"
        );
        // The only item: an empty list.
        let after = remove_item("B", "targetStates", k, 0);
        assert_eq!(field_after(&after, "B", "targetStates"), "[]");
    }

    #[test]
    fn removing_a_chip_of_a_list_over_lines_takes_its_line_comment() {
        let k = PickKind::Countries;
        let after = remove_item("A", "targetCountries", k, 0);
        assert!(
            after.contains("targetCountries = [\n            HOL, // Netherlands\n            LUX // Luxembourg\n        ]\n"),
            "{after}"
        );
        let after = remove_item("A", "targetCountries", k, 2);
        assert!(
            after.contains("targetCountries = [\n            BEL, // Belgium\n            HOL, // Netherlands\n        ]\n"),
            "{after}"
        );
        assert!(!after.contains("Luxembourg"));
    }

    #[test]
    fn removing_from_what_is_not_a_literal_list_does_nothing() {
        let b = decision(LISTS, "B");
        assert!(remove_list_item(&b, LISTS, "targetCountries", PickKind::Countries, 0).is_none());
        assert!(remove_list_item(&b, LISTS, "nothing", PickKind::States, 0).is_none());
        assert!(remove_list_item(&b, LISTS, "targetStates", PickKind::States, 1).is_none());
    }

    #[test]
    fn remove_decision_removes_its_declaration() {
        let m = model(EXAMPLE, "BelgianPolitics");
        let mut p = path("BelgianPolitics");
        p.segments
            .push(("decision".into(), "GovernmentCrisis".into()));
        assert_eq!(remove_decision(&m, 1), Some(EditOp::RemoveDecl { decl: p }));
        assert_eq!(remove_decision(&m, 2), None);
    }
}
