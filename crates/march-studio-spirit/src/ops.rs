//! What each editor gesture writes: user intents → `march_edit::EditOp`s.
//! Pure functions over a [`SpiritModel`] read from the current text, so the
//! spans in `ReplaceText` always match the document. Modifier edits replace
//! only the text they touch, so comments and layout in the block survive.

use crate::model::{ModifierEntry, SpiritModel, quote};
use march_edit::EditOp;

/// The text of a string field (name, description) was edited. Empty text
/// removes the field (its default applies) unless the field is `required`
/// (then `None`: nothing to write).
pub fn set_text(m: &SpiritModel, field: &str, text: &str, required: bool) -> Option<EditOp> {
    if text.is_empty() && required {
        return None;
    }
    Some(EditOp::SetField {
        decl: m.path.clone(),
        field: field.to_owned(),
        value: (!text.is_empty()).then(|| quote(text)),
    })
}

/// A field edited as MARCH code (a value that is not a plain literal).
pub fn set_code(m: &SpiritModel, field: &str, code: &str) -> Option<EditOp> {
    let code = code.trim();
    (!code.is_empty()).then(|| EditOp::SetField {
        decl: m.path.clone(),
        field: field.to_owned(),
        value: Some(code.to_owned()),
    })
}

/// A field set from a typed input or a picker (an icon, a bool). The
/// schema default removes the field, keeping the source short.
pub fn set_value(m: &SpiritModel, field: &str, value: &str, default: Option<&str>) -> EditOp {
    let value = value.trim();
    EditOp::SetField {
        decl: m.path.clone(),
        field: field.to_owned(),
        value: (!value.is_empty() && default != Some(value)).then(|| value.to_owned()),
    }
}

/// The `for` target (`BEL`): replaces the written clause, inserts one after
/// the name, or removes it when empty.
pub fn set_for(m: &SpiritModel, target: &str) -> Option<EditOp> {
    let target = target.trim();
    if target == m.for_target() {
        return None;
    }
    let (start, end, text) = match (&m.for_clause, target.is_empty()) {
        // ` for BEL` with the space before it.
        (Some((_, start, end)), true) => (m.name_end.min(*start), *end, String::new()),
        (Some((_, start, end)), false) => (*start, *end, format!("for {target}")),
        (None, true) => return None,
        (None, false) => (m.name_end, m.name_end, format!(" for {target}")),
    };
    Some(EditOp::ReplaceText {
        file: m.path.file.clone(),
        start,
        end,
        text,
    })
}

/// The value of modifier `index` of `block` was edited: only the value's
/// text is replaced. `None`: no such line, empty or unchanged value.
pub fn set_modifier_value(
    m: &SpiritModel,
    block: &str,
    index: usize,
    value: &str,
) -> Option<EditOp> {
    set_entry_value(m, m.modifiers(block).get(index)?, value)
}

/// Like [`set_modifier_value`], for statement `line` of `block` (counting
/// every statement, code ones too). `None` when that line is not a modifier.
pub fn set_line_value(m: &SpiritModel, block: &str, line: usize, value: &str) -> Option<EditOp> {
    let e = m.blocks.get(block)?.lines.get(line)?.as_ref()?;
    set_entry_value(m, e, value)
}

fn set_entry_value(m: &SpiritModel, e: &ModifierEntry, value: &str) -> Option<EditOp> {
    let value = value.trim();
    if value.is_empty() || value == e.value {
        return None;
    }
    Some(EditOp::ReplaceText {
        file: m.path.file.clone(),
        start: e.value_span.0,
        end: e.value_span.1,
        text: value.to_owned(),
    })
}

/// Modifier `index` of `block` was removed: its line goes (the whole block
/// when it was the last one). `text` is the document the model was read
/// from.
pub fn remove_modifier(m: &SpiritModel, text: &str, block: &str, index: usize) -> Option<EditOp> {
    remove_entry(m, text, block, m.modifiers(block).get(index)?)
}

/// Like [`remove_modifier`], for statement `line` of `block` (counting
/// every statement, code ones too). `None` when that line is not a modifier.
pub fn remove_line(m: &SpiritModel, text: &str, block: &str, line: usize) -> Option<EditOp> {
    let e = m.blocks.get(block)?.lines.get(line)?.as_ref()?;
    remove_entry(m, text, block, e)
}

fn remove_entry(m: &SpiritModel, text: &str, block: &str, e: &ModifierEntry) -> Option<EditOp> {
    if m.blocks.get(block).is_some_and(|b| b.statements.len() == 1) {
        return Some(EditOp::SetBlock {
            decl: m.path.clone(),
            block: block.to_owned(),
            body: None,
        });
    }
    let (mut start, mut end) = (e.span.0 as usize, e.span.1 as usize);
    let line_start = text[..start].rfind('\n').map_or(0, |i| i + 1);
    let line_end = text[end..].find('\n').map_or(text.len(), |i| end + i);
    let alone = text[line_start..start].trim().is_empty() && text[end..line_end].trim().is_empty();
    if alone && line_start > 0 {
        // The line and the newline before it.
        start = line_start - 1;
        end = line_end;
    } else {
        // Shares a line: the statement and the spaces after it.
        let after = text[end..line_end].len() - text[end..line_end].trim_start().len();
        end += after;
    }
    Some(EditOp::ReplaceText {
        file: m.path.file.clone(),
        start: start as u32,
        end: end as u32,
        text: String::new(),
    })
}

/// `statement` (`stability = 5%`) appended to `block`: after its last
/// statement on a new line with the same indentation, or as a new block.
pub fn add_modifier(m: &SpiritModel, text: &str, block: &str, statement: &str) -> Option<EditOp> {
    let statement = statement.trim();
    if statement.is_empty() {
        return None;
    }
    match m.blocks.get(block).filter(|b| !b.statements.is_empty()) {
        Some(_) => {
            let end = block_end(m, text, block)?;
            let line_start = text[..end].rfind('\n').map_or(0, |i| i + 1);
            let indent: String = text[line_start..]
                .chars()
                .take_while(|c| *c == ' ' || *c == '\t')
                .collect();
            Some(EditOp::ReplaceText {
                file: m.path.file.clone(),
                start: end as u32,
                end: end as u32,
                text: format!("\n{indent}{statement}"),
            })
        }
        None => Some(EditOp::SetBlock {
            decl: m.path.clone(),
            block: block.to_owned(),
            body: Some(statement.to_owned()),
        }),
    }
}

/// End of the last statement of `block` in `text`.
fn block_end(m: &SpiritModel, text: &str, block: &str) -> Option<usize> {
    let b = m.blocks.get(block)?;
    if let Some(e) = m.modifiers(block).last() {
        return Some(e.span.1 as usize);
    }
    // Not all lines are modifiers: find the block's source in the text.
    let start = text.find(&b.source)?;
    Some(start + b.source.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use march_edit::DeclPath;
    use std::path::PathBuf;

    const EXAMPLE: &str = include_str!("../../../examples/valid/spirit_basic.march");

    fn spirit_path(name: &str) -> DeclPath {
        DeclPath {
            file: PathBuf::from("src/spirits.march"),
            segments: vec![("spirit".into(), name.into())],
        }
    }

    fn model(text: &str, name: &str) -> SpiritModel {
        SpiritModel::read(text, &spirit_path(name)).unwrap()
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
            decl: spirit_path("WarEconomy"),
            field: field.into(),
            value: value.map(str::to_owned),
        }
    }

    #[test]
    fn name_and_description_edits_set_quoted_fields() {
        let m = model(EXAMPLE, "WarEconomy");
        assert_eq!(
            set_text(&m, "name", "Total \"War\"", true),
            Some(set_field("name", Some(r#""Total \"War\"""#)))
        );
        assert_eq!(
            set_text(&m, "desc", "Line one\nline two", false),
            Some(set_field("desc", Some(r#""Line one\nline two""#)))
        );
        // An empty description goes back to the default; a name is required.
        assert_eq!(
            set_text(&m, "desc", "", false),
            Some(set_field("desc", None))
        );
        assert_eq!(set_text(&m, "name", "", true), None);
        assert_eq!(
            set_code(&m, "name", " NAME_CONST "),
            Some(set_field("name", Some("NAME_CONST")))
        );
    }

    #[test]
    fn picking_an_icon_sets_the_picture() {
        let m = model(EXAMPLE, "WarEconomy");
        assert_eq!(
            set_value(
                &m,
                "picture",
                "generic_morale_bonus",
                Some("generic_production_bonus")
            ),
            set_field("picture", Some("generic_morale_bonus"))
        );
        // The default keeps the source short.
        assert_eq!(
            set_value(
                &m,
                "picture",
                "generic_production_bonus",
                Some("generic_production_bonus")
            ),
            set_field("picture", None)
        );
    }

    #[test]
    fn modifier_value_edit_replaces_only_the_value() {
        let m = model(EXAMPLE, "WarEconomy");
        let op = set_modifier_value(&m, "modifiers", 1, "15%").unwrap();
        let after = replace(EXAMPLE, &op);
        assert!(
            after.contains("productionSpeedIndustrialComplex = 15%\n"),
            "{after}"
        );
        assert_eq!(after.len(), EXAMPLE.len());
        assert_eq!(set_modifier_value(&m, "modifiers", 1, "10%"), None);
        assert_eq!(set_modifier_value(&m, "modifiers", 1, " "), None);
        assert_eq!(set_modifier_value(&m, "modifiers", 9, "1"), None);
    }

    #[test]
    fn removing_a_modifier_removes_its_line() {
        let m = model(EXAMPLE, "WarEconomy");
        let op = remove_modifier(&m, EXAMPLE, "modifiers", 0).unwrap();
        let after = replace(EXAMPLE, &op);
        assert!(
            after.contains("    modifiers {\n        productionSpeedIndustrialComplex = 10%\n"),
            "{after}"
        );
        assert!(!after.contains("stability = -5%"), "{after}");
        let m2 = SpiritModel::read(&after, &spirit_path("WarEconomy")).unwrap();
        assert_eq!(m2.modifiers("modifiers").len(), 2);
    }

    #[test]
    fn plain_lines_of_a_block_mixing_in_code_edit_and_remove() {
        let text = "spirit A {\n    name = \"A\"\n    modifiers {\n        stability = 1%\n        if (atWar) { warSupport = 1% }\n        warSupport = 2%\n    }\n}\n";
        let m = model(text, "A");
        // Statement 1 is code: neither op touches it.
        assert!(set_line_value(&m, "modifiers", 1, "3%").is_none());
        assert!(remove_line(&m, text, "modifiers", 1).is_none());
        let after = replace(text, &set_line_value(&m, "modifiers", 2, "3%").unwrap());
        assert!(after.contains("        warSupport = 3%\n    }"), "{after}");
        let after = replace(text, &remove_line(&m, text, "modifiers", 0).unwrap());
        assert!(
            after.contains(
                "    modifiers {\n        if (atWar) { warSupport = 1% }\n        warSupport = 2%\n"
            ),
            "{after}"
        );
    }

    #[test]
    fn removing_a_modifier_sharing_its_line() {
        let text =
            "spirit A {\n    name = \"A\"\n    modifiers { stability = 1%  warSupport = 2% }\n}\n";
        let m = model(text, "A");
        let after = replace(text, &remove_modifier(&m, text, "modifiers", 0).unwrap());
        assert!(after.contains("modifiers { warSupport = 2% }"), "{after}");
    }

    #[test]
    fn removing_the_last_modifier_removes_the_block() {
        let text =
            "spirit A {\n    name = \"A\"\n    modifiers {\n        stability = 1%\n    }\n}\n";
        let m = model(text, "A");
        assert_eq!(
            remove_modifier(&m, text, "modifiers", 0),
            Some(EditOp::SetBlock {
                decl: spirit_path("A"),
                block: "modifiers".into(),
                body: None,
            })
        );
    }

    #[test]
    fn adding_a_modifier_appends_a_line() {
        let m = model(EXAMPLE, "ArmedNeutrality");
        let op = add_modifier(&m, EXAMPLE, "modifiers", "stability = 0%").unwrap();
        let after = replace(EXAMPLE, &op);
        assert!(
            after.contains("        consumerGoods = 5%\n        stability = 0%\n    }"),
            "{after}"
        );
        let m2 = SpiritModel::read(&after, &spirit_path("ArmedNeutrality")).unwrap();
        assert_eq!(m2.modifiers("modifiers").len(), 3);
    }

    #[test]
    fn for_target_edits() {
        let m = model(EXAMPLE, "WarEconomy");
        let after = replace(EXAMPLE, &set_for(&m, "FRA").unwrap());
        assert!(after.starts_with("// National spirits"), "{after}");
        assert!(after.contains("spirit WarEconomy for FRA {"), "{after}");
        let after = replace(EXAMPLE, &set_for(&m, "").unwrap());
        assert!(after.contains("spirit WarEconomy {"), "{after}");
        assert_eq!(set_for(&m, "BEL"), None);
        let m = model(EXAMPLE, "ArmedNeutrality");
        let after = replace(EXAMPLE, &set_for(&m, "HOL").unwrap());
        assert!(
            after.contains("spirit ArmedNeutrality for HOL {"),
            "{after}"
        );
        assert_eq!(set_for(&m, ""), None);
    }

    #[test]
    fn adding_the_first_modifier_writes_the_block() {
        let text = "spirit A {\n    name = \"A\"\n}\n";
        let m = model(text, "A");
        assert_eq!(
            add_modifier(&m, text, "modifiers", "warSupport = 0%"),
            Some(EditOp::SetBlock {
                decl: spirit_path("A"),
                block: "modifiers".into(),
                body: Some("warSupport = 0%".into()),
            })
        );
    }
}
