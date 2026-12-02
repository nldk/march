//! One event read out of its document's source: what the editor shows and
//! the spans the edit operations need. Read fresh from the text every frame
//! (parsing one file is fast), so it never goes stale after an edit, undo or
//! reload. Uses the real parser; a file with errors elsewhere still reads
//! (the parser recovers at item boundaries).

use march_diagnostics::FileId;
use march_edit::DeclPath;
use march_syntax::ast::{
    BodyEntry, BodyEntryKind, DeclName, ExprKind, GenericDecl, Item, ItemKind, StrLit, StrPart,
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

/// One option (child declaration) of the event.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OptionModel {
    pub path: DeclPath,
    /// Display text (escapes resolved; interpolations as `${…}` source).
    pub text: String,
    /// The name literal, quotes included.
    pub name_span: (u32, u32),
    /// The whole entry (attributes included).
    pub entry_span: (u32, u32),
    /// Source between the body braces; `None` without a body.
    pub body: Option<String>,
    /// Header and body clauses: name → condition source.
    pub clauses: BTreeMap<String, String>,
    /// Field name → value source.
    pub fields: BTreeMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EventModel {
    pub path: DeclPath,
    pub keyword: String,
    pub name: String,
    /// `for …` clause: (source text, start, end).
    pub for_clause: Option<(String, u32, u32)>,
    /// End of the name (where a missing `for` clause goes).
    pub name_end: u32,
    /// Field name → (value source, value).
    pub fields: BTreeMap<String, (String, TextValue)>,
    /// Field name → byte range of its value.
    pub field_spans: BTreeMap<String, (u32, u32)>,
    /// Clause name → condition source.
    pub clauses: BTreeMap<String, String>,
    /// Block name → statements source (between the braces).
    pub blocks: BTreeMap<String, String>,
    pub options: Vec<OptionModel>,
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

fn slice(src: &str, start: u32, end: u32) -> &str {
    src.get(start as usize..end as usize).unwrap_or("")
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

fn name_span(d: &GenericDecl) -> Option<(u32, u32)> {
    let n = d.name.as_ref()?;
    Some((n.span().start, n.span().end))
}

/// Source between the braces of `d`'s body.
fn body_source(d: &GenericDecl, src: &str) -> Option<String> {
    d.body.as_ref()?;
    let from = name_span(d).map_or(d.keyword.span.end, |s| s.1);
    let from = d
        .for_clause
        .as_ref()
        .map_or(from, |f| f.span.end)
        .max(d.clauses.last().map_or(from, |c| c.span.end));
    let head = slice(src, from, d.span.end);
    let open = from + head.find('{')? as u32 + 1;
    let close = d.span.end.saturating_sub(1).max(open);
    Some(slice(src, open, close).to_owned())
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

fn clauses_of(d: &GenericDecl, body: &[&BodyEntry], src: &str) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for c in &d.clauses {
        out.insert(
            c.name.text.clone(),
            slice(src, c.value.span.start, c.value.span.end).to_owned(),
        );
    }
    for e in body {
        if let BodyEntryKind::ClauseOrCall { name, args } = &e.kind
            && let (Some(first), Some(last)) = (args.first(), args.last())
        {
            out.insert(
                name.text.clone(),
                slice(src, first.value.span.start, last.value.span.end).to_owned(),
            );
        }
    }
    out
}

impl EventModel {
    /// The declaration at `path` in `text`, with its `option_child` children.
    pub fn read(text: &str, path: &DeclPath, option_child: &str) -> Option<EventModel> {
        let (file, _diags) = march_syntax::parse(FileId(0), text);
        let mut top = Vec::new();
        item_decls(&file.items, &mut top);
        let d = find(top, &path.segments, text)?;
        let mut body = Vec::new();
        entries(d.body.as_deref().unwrap_or(&[]), &mut body);

        let kids = children(d);
        let kid_names = segments_of(&kids, text);
        let segment_of = |n: &GenericDecl| {
            kids.iter()
                .position(|k| std::ptr::eq(*k, n))
                .map(|i| kid_names[i].clone())
        };
        let mut fields = BTreeMap::new();
        let mut field_spans = BTreeMap::new();
        let mut blocks = BTreeMap::new();
        let mut options = Vec::new();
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
                    field_spans.insert(key.text.clone(), (value.span.start, value.span.end));
                }
                BodyEntryKind::Block { name, stmts } => {
                    let src = match (stmts.first(), stmts.last()) {
                        (Some(a), Some(b)) => slice(text, a.span.start, b.span.end).to_owned(),
                        _ => String::new(),
                    };
                    blocks.insert(name.text.clone(), src);
                }
                BodyEntryKind::Nested(n) if n.keyword.text == option_child => {
                    let (Some(name), Some(span)) = (decl_name(n, text), name_span(n)) else {
                        continue;
                    };
                    let mut segments = path.segments.clone();
                    segments.extend(segment_of(n));
                    let mut obody = Vec::new();
                    entries(n.body.as_deref().unwrap_or(&[]), &mut obody);
                    let ofields = obody
                        .iter()
                        .filter_map(|e| match &e.kind {
                            BodyEntryKind::Field { key, value } => Some((
                                key.text.clone(),
                                slice(text, value.span.start, value.span.end).to_owned(),
                            )),
                            _ => None,
                        })
                        .collect();
                    options.push(OptionModel {
                        path: DeclPath {
                            file: path.file.clone(),
                            segments,
                        },
                        text: name,
                        name_span: span,
                        entry_span: (e.span.start, e.span.end),
                        body: body_source(n, text),
                        clauses: clauses_of(n, &obody, text),
                        fields: ofields,
                    });
                }
                _ => {}
            }
        }
        Some(EventModel {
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
            name_end: name_span(d).map_or(d.keyword.span.end, |s| s.1),
            clauses: clauses_of(d, &body, text),
            fields,
            field_spans,
            blocks,
            options,
        })
    }

    /// The value of a text field.
    pub fn field_text(&self, name: &str) -> TextValue {
        self.fields
            .get(name)
            .map_or(TextValue::Missing, |(_, v)| v.clone())
    }

    /// The source of a field's value, if written.
    pub fn field_source(&self, name: &str) -> Option<&str> {
        self.fields.get(name).map(|(s, _)| s.as_str())
    }
}

/// The innermost named declaration of `text` containing byte `offset`, as a
/// path (the same naming as [`EventModel::read`] uses).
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
/// escaped; `${…}` stays an interpolation (the editor shows interpolations
/// as their source).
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

    pub(crate) const EXAMPLE: &str = include_str!("../../../examples/valid/event_conditions.march");

    fn path(name: &str) -> DeclPath {
        DeclPath {
            file: PathBuf::from("src/events.march"),
            segments: vec![("event".into(), name.into())],
        }
    }

    #[test]
    fn reads_the_example_event() {
        let m = EventModel::read(EXAMPLE, &path("CrisisInBrussels"), "option").unwrap();
        assert_eq!(m.keyword, "event");
        assert_eq!(m.name, "CrisisInBrussels");
        assert_eq!(
            m.field_text("title"),
            TextValue::Literal("Crisis in Brussels".into())
        );
        assert_eq!(
            m.field_text("desc"),
            TextValue::Literal("The government is under pressure.".into())
        );
        assert_eq!(m.field_text("picture"), TextValue::Missing);
        assert_eq!(m.for_clause.as_ref().unwrap().0, "for Country BEL");
        assert_eq!(
            m.clauses.get("when").map(String::as_str),
            Some("!atWar && (government == Democratic || stability < 30%)")
        );
        let texts: Vec<&str> = m.options.iter().map(|o| o.text.as_str()).collect();
        assert_eq!(texts, ["Call new elections", "Ignore it"]);
        for o in &m.options {
            let entry = &EXAMPLE[o.entry_span.0 as usize..o.entry_span.1 as usize];
            assert!(entry.starts_with("option \""), "{entry}");
            assert!(entry.ends_with('}'), "{entry}");
            let name = &EXAMPLE[o.name_span.0 as usize..o.name_span.1 as usize];
            assert_eq!(name, quote(&o.text));
            assert_eq!(o.path.segments.last().unwrap().1, o.text);
        }
        let body = m.options[1].body.as_deref().unwrap();
        assert!(body.contains("warSupport -= 2%"), "{body}");
    }

    #[test]
    fn repeated_option_text_gets_a_numbered_path() {
        let text =
            "event A for Country {\n    option \"Ok\" {\n    }\n    option \"Ok\" {\n    }\n}\n";
        let m = EventModel::read(text, &path("A"), "option").unwrap();
        let segs: Vec<&str> = m
            .options
            .iter()
            .map(|o| o.path.segments[1].1.as_str())
            .collect();
        assert_eq!(segs, ["Ok", "Ok#2"]);
        assert_eq!(m.options[1].text, "Ok");
        let inside = m.options[1].entry_span.0 + 5;
        let at = decl_at(text, Path::new("src/events.march"), inside).unwrap();
        assert_eq!(at, m.options[1].path);
        let (file, _) = march_syntax::parse(FileId(0), text);
        let mut top = Vec::new();
        item_decls(&file.items, &mut top);
        let found = find(top, &m.options[1].path.segments, text).unwrap();
        assert_eq!(found.span.start, m.options[1].entry_span.0);
    }

    #[test]
    fn missing_event_reads_as_none() {
        assert!(EventModel::read(EXAMPLE, &path("Nope"), "option").is_none());
    }

    #[test]
    fn model_survives_broken_neighbour() {
        let text = format!(
            "event Broken for Country {{\n    title = \n}}\n\n{EXAMPLE}\nfocusTree {{ ((( \n"
        );
        let m = EventModel::read(&text, &path("CrisisInBrussels"), "option").unwrap();
        assert_eq!(m.options.len(), 2);
    }

    #[test]
    fn non_literal_title_reads_as_code() {
        let text =
            "const T = \"x\"\nevent A for Country {\n    title = T\n    desc = \"Hi ${T}!\"\n}\n";
        let m = EventModel::read(text, &path("A"), "option").unwrap();
        assert_eq!(m.field_text("title"), TextValue::Code("T".into()));
        assert_eq!(m.field_text("desc"), TextValue::Code("\"Hi ${T}!\"".into()));
    }

    #[test]
    fn option_text_with_quotes_round_trips() {
        for text in [
            "He said \"no\"",
            "back\\slash",
            "100$ ${x}",
            "Ça va — 日本",
            "tab\there",
        ] {
            let src = format!(
                "event A for Country {{\n    option {} {{\n    }}\n}}\n",
                quote(text)
            );
            let (_, diags) = march_syntax::parse(FileId(0), &src);
            assert!(diags.is_empty(), "{text}: {diags:?}");
            let m = EventModel::read(&src, &path("A"), "option").unwrap();
            assert_eq!(m.options[0].text, text);
        }
    }
}
