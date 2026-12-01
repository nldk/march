//! What each editor gesture writes: user intents → `march_edit::EditOp`s.
//! Pure functions over an [`EventModel`] read from the current text, so the
//! spans in `ReplaceText` always match the document.

use crate::model::{EventModel, quote};
use march_edit::{DeclPath, EditOp};

/// The text of a string field (title, description) was edited. Empty text
/// removes the field (the schema default, `""`, applies).
pub fn set_text(m: &EventModel, field: &str, text: &str) -> EditOp {
    EditOp::SetField {
        decl: m.path.clone(),
        field: field.to_owned(),
        value: (!text.is_empty()).then(|| quote(text)),
    }
}

/// A field edited as MARCH code (a value that is not a plain literal).
pub fn set_code(m: &EventModel, field: &str, code: &str) -> EditOp {
    let code = code.trim();
    EditOp::SetField {
        decl: m.path.clone(),
        field: field.to_owned(),
        value: (!code.is_empty()).then(|| code.to_owned()),
    }
}

/// A field set from a typed input (bool, number, duration, identifier).
/// The schema default removes the field, keeping the source short.
pub fn set_value(m: &EventModel, field: &str, value: &str, default: Option<&str>) -> EditOp {
    let value = value.trim();
    EditOp::SetField {
        decl: m.path.clone(),
        field: field.to_owned(),
        value: (!value.is_empty() && default != Some(value)).then(|| value.to_owned()),
    }
}

/// The picture (an identifier) was picked.
pub fn set_picture(m: &EventModel, field: &str, value: &str) -> EditOp {
    set_value(m, field, value, None)
}

/// The text of option `index` was edited: its name literal is replaced.
/// `None`: no such option, or empty text (an option needs a name).
pub fn set_option_text(m: &EventModel, index: usize, text: &str) -> Option<EditOp> {
    let o = m.options.get(index)?;
    if text.is_empty() {
        return None;
    }
    Some(EditOp::ReplaceText {
        file: m.path.file.clone(),
        start: o.name_span.0,
        end: o.name_span.1,
        text: quote(text),
    })
}

/// A new option at the end, named "New option" (numbered when taken, so its
/// path stays unique).
pub fn add_option(m: &EventModel, keyword: &str) -> EditOp {
    let taken = |n: &str| m.options.iter().any(|o| o.text == n);
    let mut name = "New option".to_owned();
    let mut n = 2;
    while taken(&name) {
        name = format!("New option {n}");
        n += 1;
    }
    EditOp::AddDecl {
        file: m.path.file.clone(),
        parent: Some(m.path.clone()),
        text: format!("{keyword} {} {{\n}}", quote(&name)),
    }
}

pub fn remove_option(m: &EventModel, index: usize) -> Option<EditOp> {
    Some(EditOp::RemoveDecl {
        decl: m.options.get(index)?.path.clone(),
    })
}

/// Swaps option `index` with its neighbour above (`up`) or below, as one
/// text replacement over both entries; what lies between them (blank lines,
/// comments) stays where it is. `text` is the document the model was read
/// from. `None` at the ends.
pub fn move_option(m: &EventModel, text: &str, index: usize, up: bool) -> Option<EditOp> {
    let first = if up { index.checked_sub(1)? } else { index };
    let (a, b) = (m.options.get(first)?, m.options.get(first + 1)?);
    let s = |from: u32, to: u32| text.get(from as usize..to as usize);
    let swapped = format!(
        "{}{}{}",
        s(b.entry_span.0, b.entry_span.1)?,
        s(a.entry_span.1, b.entry_span.0)?,
        s(a.entry_span.0, a.entry_span.1)?
    );
    Some(EditOp::ReplaceText {
        file: m.path.file.clone(),
        start: a.entry_span.0,
        end: b.entry_span.1,
        text: swapped,
    })
}

/// The `for` clause: scope type and optional target (`for Country BEL`).
/// Replaces the written clause, or inserts one after the name.
pub fn set_for(m: &EventModel, scope: &str, target: &str) -> EditOp {
    let clause = match (scope.trim(), target.trim()) {
        ("", _) => String::new(),
        (s, "") => format!("for {s}"),
        (s, t) => format!("for {s} {t}"),
    };
    let (start, end, text) = match &m.for_clause {
        Some((_, start, end)) => (*start, *end, clause),
        None if clause.is_empty() => (m.name_end, m.name_end, String::new()),
        None => (m.name_end, m.name_end, format!(" {clause}")),
    };
    EditOp::ReplaceText {
        file: m.path.file.clone(),
        start,
        end,
        text,
    }
}

/// The declaration an option's effects belong to.
pub fn option_path(m: &EventModel, index: usize) -> Option<&DeclPath> {
    m.options.get(index).map(|o| &o.path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::EventModel;
    use march_diagnostics::FileId;
    use std::path::PathBuf;

    const EXAMPLE: &str = include_str!("../../../examples/valid/event_conditions.march");

    fn event_path(name: &str) -> DeclPath {
        DeclPath {
            file: PathBuf::from("src/events.march"),
            segments: vec![("event".into(), name.into())],
        }
    }

    fn model(text: &str, name: &str) -> EventModel {
        EventModel::read(text, &event_path(name), "option").unwrap()
    }

    fn crisis() -> EventModel {
        model(EXAMPLE, "CrisisInBrussels")
    }

    /// Applies a `ReplaceText` the way the document model does.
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

    fn set_field(field: &str, value: Option<&str>) -> EditOp {
        EditOp::SetField {
            decl: event_path("CrisisInBrussels"),
            field: field.into(),
            value: value.map(str::to_owned),
        }
    }

    #[test]
    fn title_edit_sets_a_quoted_field() {
        let m = crisis();
        assert_eq!(
            set_text(&m, "title", "Riots in \"Brussels\""),
            set_field("title", Some(r#""Riots in \"Brussels\"""#))
        );
        assert_eq!(
            set_text(&m, "desc", "Line one\nline two"),
            set_field("desc", Some(r#""Line one\nline two""#))
        );
    }

    #[test]
    fn empty_title_removes_the_field() {
        assert_eq!(set_text(&crisis(), "title", ""), set_field("title", None));
    }

    #[test]
    fn non_literal_title_edits_as_code() {
        let m = crisis();
        assert_eq!(
            set_code(&m, "title", "  TITLE  "),
            set_field("title", Some("TITLE"))
        );
        assert_eq!(set_code(&m, "title", " "), set_field("title", None));
    }

    #[test]
    fn picture_and_values() {
        let m = crisis();
        assert_eq!(
            set_picture(&m, "picture", "report_event_generic_riot"),
            set_field("picture", Some("report_event_generic_riot"))
        );
        assert_eq!(
            set_value(&m, "hidden", "true", Some("false")),
            set_field("hidden", Some("true"))
        );
        assert_eq!(
            set_value(&m, "hidden", "false", Some("false")),
            set_field("hidden", None)
        );
        assert_eq!(
            set_value(&m, "meanTimeToHappen", "30 days", Some("0 days")),
            set_field("meanTimeToHappen", Some("30 days"))
        );
    }

    #[test]
    fn option_text_replaces_only_the_name_literal() {
        let m = crisis();
        let op = set_option_text(&m, 1, "Let it \"burn\"").unwrap();
        let EditOp::ReplaceText {
            file, start, end, ..
        } = &op
        else {
            panic!()
        };
        assert_eq!(file, &PathBuf::from("src/events.march"));
        assert_eq!(&EXAMPLE[*start as usize..*end as usize], "\"Ignore it\"");
        let after = replace(EXAMPLE, &op);
        let m2 = model(&after, "CrisisInBrussels");
        assert_eq!(m2.options[1].text, "Let it \"burn\"");
        assert_eq!(m2.options[1].body, m.options[1].body);
        assert!(set_option_text(&m, 1, "").is_none());
        assert!(set_option_text(&m, 5, "x").is_none());
    }

    #[test]
    fn add_option_appends_a_child_with_a_free_name() {
        let m = crisis();
        assert_eq!(
            add_option(&m, "option"),
            EditOp::AddDecl {
                file: PathBuf::from("src/events.march"),
                parent: Some(event_path("CrisisInBrussels")),
                text: "option \"New option\" {\n}".into(),
            }
        );
        let text = "event A for Country {\n    option \"New option\" {\n    }\n}\n";
        let EditOp::AddDecl { text, .. } = add_option(&model(text, "A"), "option") else {
            panic!()
        };
        assert_eq!(text, "option \"New option 2\" {\n}");
        // The added text parses as an option.
        let src = format!("event A for Country {{\n{text}\n}}\n");
        assert_eq!(model(&src, "A").options.len(), 1);
    }

    #[test]
    fn add_option_to_event_without_body() {
        let m = model("event A for Country\n", "A");
        assert!(m.options.is_empty());
        let EditOp::AddDecl { parent, .. } = add_option(&m, "option") else {
            panic!()
        };
        assert_eq!(parent, Some(event_path("A")));
    }

    #[test]
    fn remove_option_removes_its_declaration() {
        let m = crisis();
        let mut path = event_path("CrisisInBrussels");
        path.segments.push(("option".into(), "Ignore it".into()));
        assert_eq!(
            remove_option(&m, 1),
            Some(EditOp::RemoveDecl { decl: path })
        );
        assert_eq!(remove_option(&m, 2), None);
    }

    #[test]
    fn move_option_swaps_neighbours_and_keeps_what_is_between() {
        let text = EXAMPLE.replace(
            "    option \"Ignore it\"",
            "    // second thoughts\n    @allow(W1)\n    option \"Ignore it\"",
        );
        let m = model(&text, "CrisisInBrussels");
        let down = move_option(&m, &text, 0, false).unwrap();
        let up = move_option(&m, &text, 1, true).unwrap();
        assert_eq!(down, up);
        let after = replace(&text, &down);
        let (_, diags) = march_syntax::parse(FileId(0), &after);
        assert!(diags.is_empty(), "{diags:?}\n{after}");
        let m2 = model(&after, "CrisisInBrussels");
        let texts: Vec<&str> = m2.options.iter().map(|o| o.text.as_str()).collect();
        assert_eq!(texts, ["Ignore it", "Call new elections"]);
        assert_eq!(m2.options[0].body, m.options[1].body);
        // The comment stays between the two; the attribute moves with its option.
        let comment = after.find("// second thoughts").unwrap();
        assert!(after.find("@allow(W1)\n    option \"Ignore it\"").unwrap() < comment);
        assert!(comment < after.find("option \"Call new elections\"").unwrap());
        // Everything outside the two options is unchanged.
        let (s, e) = (
            m.options[0].entry_span.0 as usize,
            m.options[1].entry_span.1 as usize,
        );
        assert_eq!(&after[..s], &text[..s]);
        assert_eq!(&after[after.len() - (text.len() - e)..], &text[e..]);
        assert!(move_option(&m, &text, 0, true).is_none());
        assert!(move_option(&m, &text, 1, false).is_none());
    }

    #[test]
    fn for_clause_is_replaced_or_inserted() {
        let m = crisis();
        let op = set_for(&m, "Country", "FRA");
        let after = replace(EXAMPLE, &op);
        assert!(
            after.contains("event CrisisInBrussels for Country FRA {"),
            "{after}"
        );
        let m2 = model("event A {\n}\n", "A");
        let after = replace("event A {\n}\n", &set_for(&m2, "State", ""));
        assert_eq!(after, "event A for State {\n}\n");
    }
}
