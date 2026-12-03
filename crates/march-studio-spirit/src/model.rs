//! One spirit read out of its document's source: what the editor shows and
//! the spans the edit operations need. Read fresh from the text every frame
//! (parsing one file is fast), so it never goes stale after an edit, undo
//! or reload. Uses the real parser; a file with errors elsewhere still
//! reads (the parser recovers at item boundaries).

use march_diagnostics::FileId;
use march_edit::DeclPath;
use march_syntax::ast::{
    AssignOp, BodyEntry, BodyEntryKind, DeclName, ExprKind, GenericDecl, Item, ItemKind, StmtKind,
    StrLit, StrPart,
};
use std::collections::BTreeMap;
use std::path::Path;

/// The value of a text field as the editor can edit it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TextValue {
    /// A plain string literal: its text (escapes resolved).
    Literal(String),
    /// Anything else (a constant, an interpolated string): its source.
    Code(String),
    /// Not written (the schema default applies).
    Missing,
}

/// One `name = value` line of a modifier block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModifierEntry {
    /// MARCH name (`stability`).
    pub name: String,
    /// Value source (`-5%`).
    pub value: String,
    /// Byte range of the value.
    pub value_span: (u32, u32),
    /// Byte range of the whole statement.
    pub span: (u32, u32),
}

/// A block's statements.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BlockModel {
    /// Source between the first and last statement.
    pub source: String,
    /// Each statement's source, in order.
    pub statements: Vec<String>,
    /// The statements that are `name = value` lines; `None` when some
    /// statement is something else (a loop, an `if`), which the preview
    /// then lists as code.
    pub modifiers: Option<Vec<ModifierEntry>>,
    /// Per statement: the modifier it is, `None` for other code (a loop,
    /// an `if`). Lets the side panel show plain lines as rows even when the
    /// block mixes in code.
    pub lines: Vec<Option<ModifierEntry>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpiritModel {
    pub path: DeclPath,
    pub keyword: String,
    /// The declaration's name (`WarEconomy`).
    pub name: String,
    /// `for …` clause: (source text, start, end).
    pub for_clause: Option<(String, u32, u32)>,
    /// End of the name (where a missing `for` clause goes).
    pub name_end: u32,
    /// Field name → (value source, value).
    pub fields: BTreeMap<String, (String, TextValue)>,
    /// Clause name → condition source.
    pub clauses: BTreeMap<String, String>,
    /// Block name → statements.
    pub blocks: BTreeMap<String, BlockModel>,
}

fn slice(src: &str, start: u32, end: u32) -> &str {
    src.get(start as usize..end as usize).unwrap_or("")
}

/// Display text of a string literal: its text, or the raw source between
/// the quotes when it interpolates (march-edit's naming of `DeclPath`s).
fn str_text(lit: &StrLit, src: &str) -> String {
    let mut out = String::new();
    for part in &lit.parts {
        match part {
            StrPart::Text(t) => out.push_str(t),
            StrPart::Interp(_) => {
                let end = lit.span.end.saturating_sub(1).max(lit.span.start + 1);
                return slice(src, lit.span.start + 1, end).to_owned();
            }
        }
    }
    out
}

fn decl_name(d: &GenericDecl, src: &str) -> Option<String> {
    match d.name.as_ref()? {
        DeclName::Ident(i) => Some(i.text.clone()),
        DeclName::Str(s) => Some(str_text(s, src)),
        DeclName::Object(e) => src
            .get(e.span.start as usize..e.span.end as usize)
            .map(str::to_owned),
    }
}

/// `DeclPath` segments of sibling declarations: (keyword, name), the n-th
/// repeat of the same pair named `name#n` (march-edit's convention).
fn segments_of(siblings: &[&GenericDecl], src: &str) -> Vec<(String, String)> {
    let mut seen: BTreeMap<(String, String), usize> = BTreeMap::new();
    siblings
        .iter()
        .map(|d| {
            let name = decl_name(d, src).unwrap_or_default();
            let n = seen
                .entry((d.keyword.text.clone(), name.clone()))
                .or_insert(0);
            *n += 1;
            let seg = if *n > 1 { format!("{name}#{n}") } else { name };
            (d.keyword.text.clone(), seg)
        })
        .collect()
}

/// Declarations among top-level items (through conditional groups).
fn item_decls<'a>(items: &'a [Item], out: &mut Vec<&'a GenericDecl>) {
    for item in items {
        match &item.kind {
            ItemKind::Declaration(d) => out.push(d),
            ItemKind::CondGroup(g) => item_decls(&g.contents, out),
            _ => {}
        }
    }
}

/// Body entries, flattening conditional groups.
fn entries<'a>(body: &'a [BodyEntry], out: &mut Vec<&'a BodyEntry>) {
    for e in body {
        match &e.kind {
            BodyEntryKind::CondGroup(g) => entries(&g.contents, out),
            _ => out.push(e),
        }
    }
}

/// Generic declarations directly in `d`'s body.
fn children(d: &GenericDecl) -> Vec<&GenericDecl> {
    let mut es = Vec::new();
    entries(d.body.as_deref().unwrap_or(&[]), &mut es);
    es.into_iter()
        .filter_map(|e| match &e.kind {
            BodyEntryKind::Nested(n) => Some(n),
            _ => None,
        })
        .collect()
}

fn find<'a>(
    candidates: Vec<&'a GenericDecl>,
    segments: &[(String, String)],
    src: &str,
) -> Option<&'a GenericDecl> {
    let (first, rest) = segments.split_first()?;
    let names = segments_of(&candidates, src);
    let i = names.iter().position(|s| s == first)?;
    let d = candidates[i];
    if rest.is_empty() {
        return Some(d);
    }
    find(children(d), rest, src)
}

fn block_model(stmts: &[march_syntax::ast::Stmt], text: &str) -> BlockModel {
    let source = match (stmts.first(), stmts.last()) {
        (Some(a), Some(b)) => slice(text, a.span.start, b.span.end).to_owned(),
        _ => String::new(),
    };
    let statements = stmts
        .iter()
        .map(|s| slice(text, s.span.start, s.span.end).to_owned())
        .collect();
    let lines: Vec<Option<ModifierEntry>> = stmts
        .iter()
        .map(|s| match &s.kind {
            StmtKind::Assign {
                target,
                op: AssignOp::Assign,
                value,
            } => match &target.kind {
                ExprKind::Path(p) if p.len() == 1 => Some(ModifierEntry {
                    name: p[0].text.clone(),
                    value: slice(text, value.span.start, value.span.end).to_owned(),
                    value_span: (value.span.start, value.span.end),
                    span: (s.span.start, s.span.end),
                }),
                _ => None,
            },
            _ => None,
        })
        .collect();
    let modifiers = lines.iter().cloned().collect();
    BlockModel {
        source,
        statements,
        modifiers,
        lines,
    }
}

impl SpiritModel {
    /// The declaration at `path` in `text`.
    pub fn read(text: &str, path: &DeclPath) -> Option<SpiritModel> {
        let (file, _diags) = march_syntax::parse(FileId(0), text);
        let mut top = Vec::new();
        item_decls(&file.items, &mut top);
        let d = find(top, &path.segments, text)?;
        let mut body = Vec::new();
        entries(d.body.as_deref().unwrap_or(&[]), &mut body);

        let mut fields = BTreeMap::new();
        let mut blocks = BTreeMap::new();
        let mut clauses = BTreeMap::new();
        for c in &d.clauses {
            clauses.insert(
                c.name.text.clone(),
                slice(text, c.value.span.start, c.value.span.end).to_owned(),
            );
        }
        for e in &body {
            match &e.kind {
                BodyEntryKind::Field { key, value } => {
                    let source = slice(text, value.span.start, value.span.end).to_owned();
                    let v = match &value.kind {
                        ExprKind::Str(s)
                            if s.parts.iter().all(|p| matches!(p, StrPart::Text(_))) =>
                        {
                            TextValue::Literal(str_text(s, text))
                        }
                        _ => TextValue::Code(source.clone()),
                    };
                    fields.insert(key.text.clone(), (source, v));
                }
                BodyEntryKind::Block { name, stmts } => {
                    blocks.insert(name.text.clone(), block_model(stmts, text));
                }
                BodyEntryKind::ClauseOrCall { name, args } => {
                    if let (Some(first), Some(last)) = (args.first(), args.last()) {
                        clauses.insert(
                            name.text.clone(),
                            slice(text, first.value.span.start, last.value.span.end).to_owned(),
                        );
                    }
                }
                _ => {}
            }
        }
        Some(SpiritModel {
            path: path.clone(),
            keyword: d.keyword.text.clone(),
            name: decl_name(d, text).unwrap_or_default(),
            for_clause: d.for_clause.as_ref().map(|f| {
                (
                    slice(text, f.span.start, f.span.end).to_owned(),
                    f.span.start,
                    f.span.end,
                )
            }),
            name_end: match d.name.as_ref() {
                Some(n) => n.span().end,
                None => d.keyword.span.end,
            },
            fields,
            clauses,
            blocks,
        })
    }

    /// The value of a text field.
    pub fn field_text(&self, name: &str) -> TextValue {
        self.fields
            .get(name)
            .map_or(TextValue::Missing, |(_, v)| v.clone())
    }

    /// The `for` target (`BEL`), empty when not written.
    pub fn for_target(&self) -> &str {
        self.for_clause.as_ref().map_or("", |(t, ..)| {
            t.trim().strip_prefix("for").unwrap_or(t).trim()
        })
    }

    /// The source of a field's value, if written.
    pub fn field_source(&self, name: &str) -> Option<&str> {
        self.fields.get(name).map(|(s, _)| s.as_str())
    }

    /// The `name = value` lines of block `block` (empty when not written or
    /// not all lines are modifiers).
    pub fn modifiers(&self, block: &str) -> &[ModifierEntry] {
        self.blocks
            .get(block)
            .and_then(|b| b.modifiers.as_deref())
            .unwrap_or(&[])
    }
}

/// The innermost named declaration of `text` containing byte `offset`, as a
/// path (the same naming as [`SpiritModel::read`] uses).
pub fn decl_at(text: &str, file: &Path, offset: u32) -> Option<DeclPath> {
    let (parsed, _) = march_syntax::parse(FileId(0), text);
    let mut level = Vec::new();
    item_decls(&parsed.items, &mut level);
    let mut segments = Vec::new();
    while let Some(i) = level
        .iter()
        .position(|d| d.span.start <= offset && offset < d.span.end)
    {
        let d = level[i];
        segments.push(segments_of(&level, text).swap_remove(i));
        level = children(d);
    }
    (!segments.is_empty()).then(|| DeclPath {
        file: file.to_owned(),
        segments,
    })
}

/// `text` as a MARCH string literal. `"`, `\`, newlines and tabs are
/// escaped; `${…}` stays an interpolation.
pub fn quote(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => {}
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    pub(crate) const EXAMPLE: &str = include_str!("../../../examples/valid/spirit_basic.march");

    fn path(name: &str) -> DeclPath {
        DeclPath {
            file: PathBuf::from("src/spirits.march"),
            segments: vec![("spirit".into(), name.into())],
        }
    }

    #[test]
    fn reads_the_example_spirit() {
        let m = SpiritModel::read(EXAMPLE, &path("WarEconomy")).unwrap();
        assert_eq!(m.keyword, "spirit");
        assert_eq!(m.name, "WarEconomy");
        assert_eq!(m.for_clause.as_ref().unwrap().0, "for BEL");
        assert!(EXAMPLE[..m.name_end as usize].ends_with("\nspirit WarEconomy"));
        assert_eq!(
            m.field_text("name"),
            TextValue::Literal("War Economy".into())
        );
        assert_eq!(
            m.field_text("desc"),
            TextValue::Literal("The nation prepares for the worst.".into())
        );
        assert_eq!(m.field_source("picture"), Some("generic_production_bonus"));
        assert_eq!(m.field_text("hidden"), TextValue::Missing);
        assert_eq!(
            m.clauses.get("available").map(String::as_str),
            Some("!atWar")
        );
        assert_eq!(
            m.clauses.get("cancelIf").map(String::as_str),
            Some("stability < 20%")
        );
        let mods: Vec<(&str, &str)> = m
            .modifiers("modifiers")
            .iter()
            .map(|e| (e.name.as_str(), e.value.as_str()))
            .collect();
        assert_eq!(
            mods,
            [
                ("stability", "-5%"),
                ("productionSpeedIndustrialComplex", "10%"),
                ("politicalPowerGain", "0.1"),
            ]
        );
        for e in m.modifiers("modifiers") {
            assert_eq!(slice(EXAMPLE, e.value_span.0, e.value_span.1), e.value);
        }
        let on_add = &m.blocks["onAdd"];
        assert_eq!(on_add.source, "politicalPower += 10");
        assert_eq!(on_add.modifiers, None);
    }

    /// `stability = +50%` (a `+` as the game shows it): the value and its
    /// span include the `+`, so editing it replaces the whole value.
    #[test]
    fn plus_signed_value_is_read_whole_and_replaced_whole() {
        let text = "spirit Plus {\n    name = \"P\"\n    modifiers {\n        stability = +50%\n    }\n}\n";
        let m = SpiritModel::read(text, &path("Plus")).unwrap();
        let e = &m.modifiers("modifiers")[0];
        assert_eq!(e.value, "+50%");
        assert_eq!(slice(text, e.value_span.0, e.value_span.1), "+50%");
        let Some(march_edit::EditOp::ReplaceText {
            start,
            end,
            text: new,
            ..
        }) = crate::ops::set_modifier_value(&m, "modifiers", 0, "+60%")
        else {
            panic!("no edit");
        };
        let after = format!("{}{new}{}", &text[..start as usize], &text[end as usize..]);
        assert!(after.contains("stability = +60%\n"), "{after}");
        let (_, diags) = march_syntax::parse(FileId(0), &after);
        assert!(diags.is_empty(), "{diags:?}");
    }

    #[test]
    fn missing_spirit_reads_as_none() {
        assert!(SpiritModel::read(EXAMPLE, &path("Nope")).is_none());
    }

    #[test]
    fn model_survives_broken_neighbour() {
        let text = format!("spirit Broken {{\n    name = \n}}\n\n{EXAMPLE}\nfocusTree {{ ((( \n");
        let m = SpiritModel::read(&text, &path("ArmedNeutrality")).unwrap();
        assert_eq!(m.modifiers("modifiers").len(), 2);
    }

    #[test]
    fn non_literal_name_reads_as_code() {
        let text = "const T = \"x\"\nspirit A {\n    name = T\n    desc = \"Hi ${T}!\"\n}\n";
        let m = SpiritModel::read(text, &path("A")).unwrap();
        assert_eq!(m.field_text("name"), TextValue::Code("T".into()));
        assert_eq!(m.field_text("desc"), TextValue::Code("\"Hi ${T}!\"".into()));
    }

    #[test]
    fn a_loop_in_the_modifiers_is_code() {
        let text = "spirit A {\n    name = \"A\"\n    modifiers {\n        stability = 1%\n        if (true) { warSupport = 1% }\n    }\n}\n";
        let m = SpiritModel::read(text, &path("A")).unwrap();
        assert!(m.modifiers("modifiers").is_empty());
        assert_eq!(m.blocks["modifiers"].statements.len(), 2);
        // The side panel still gets the plain line.
        let lines = &m.blocks["modifiers"].lines;
        assert_eq!(
            lines[0].as_ref().map(|e| e.name.as_str()),
            Some("stability")
        );
        assert!(lines[1].is_none());
    }

    #[test]
    fn decl_at_finds_the_spirit() {
        let at = EXAMPLE.find("consumerGoods").unwrap() as u32;
        let p = decl_at(EXAMPLE, Path::new("src/spirits.march"), at).unwrap();
        assert_eq!(p, path("ArmedNeutrality"));
    }
}
