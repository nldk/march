//! Navigation and rename: definitions, type definitions, references,
//! highlights, and renaming with save compatibility.

use crate::analysis::{Analysis, Origin};
use crate::pack::KEYWORDS;
use march_diagnostics::{FileId, Span};
use march_sema::Type;
use march_sema::symbols::{DefKind, Target};
use march_syntax::lexer::{TokenKind, lex};
use std::collections::BTreeMap;

/// Text edits per file: (span, new text).
pub type Edits = BTreeMap<FileId, Vec<(Span, String)>>;

impl Analysis {
    /// Precise definition from the resolution table: `Some(vec![])` when the
    /// name resolved to something without a place in source (a pack
    /// effect), `None` when the table knows nothing here.
    pub fn typed_definition(&mut self, id: FileId, offset: u32) -> Option<Vec<Span>> {
        let r = self.resolve(id, offset)?;
        Some(match r.target {
            Target::Def(s) => vec![s],
            _ => Vec::new(),
        })
    }

    /// The class (or declaration kind) a value's type names.
    pub fn type_definition(&mut self, id: FileId, offset: u32) -> Vec<Span> {
        let Some(table) = self.table(id) else {
            return Vec::new();
        };
        let ty = match self.resolve(id, offset) {
            Some(r) => r.def().and_then(|d| d.ty.clone()).or_else(|| {
                table
                    .exprs
                    .iter()
                    .filter(|(s, _)| s.file == id && s.start <= r.span.start && r.span.end == s.end)
                    .min_by_key(|(s, _)| s.end - s.start)
                    .map(|(_, e)| e.ty.clone())
            }),
            None => table.expr_at(id, offset).map(|(_, e)| e.ty.clone()),
        };
        let name = match ty {
            Some(Type::Class(n)) => n,
            Some(Type::List(t)) => match *t {
                Type::Class(n) => n,
                _ => return Vec::new(),
            },
            _ => return Vec::new(),
        };
        table
            .defs
            .iter()
            .filter(|d| d.kind == DefKind::Class && d.name == name)
            .map(|d| d.span)
            .collect()
    }

    /// Every place naming the same thing as the identifier at `offset`
    /// (its definition first when `include_def`). Without a resolution
    /// table: identifiers with the same text in the files checked together.
    pub fn references(&mut self, id: FileId, offset: u32, include_def: bool) -> Vec<Span> {
        if let Some(r) = self.resolve(id, offset) {
            let mut out = Vec::new();
            match &r.target {
                Target::Def(s) => {
                    if include_def {
                        out.push(*s);
                    }
                    out.extend(r.table.references(*s));
                }
                Target::Pack(p) => out.extend(r.table.pack_references(&p.game_name)),
                other => out.extend(
                    r.table
                        .refs
                        .iter()
                        .filter(|(_, t)| t == other)
                        .map(|(s, _)| *s),
                ),
            }
            return out;
        }
        let Some(word) = crate::hover::word_at(&self.doc(id).text, offset) else {
            return Vec::new();
        };
        let group = self.group_of(id);
        let mut out = Vec::new();
        for f in group {
            let (tokens, _) = lex(f, &self.doc(f).text);
            out.extend(
                tokens
                    .iter()
                    .filter(|t| matches!(&t.kind, TokenKind::Ident(n) if *n == word.text))
                    .map(|t| Span::new(f, t.span.start, t.span.end)),
            );
        }
        out
    }

    /// Whether the definition at `def` may be renamed: `Err` says why not.
    fn renamable(&mut self, id: FileId, offset: u32) -> Result<(Span, Span, String), String> {
        let Some(r) = self.resolve(id, offset) else {
            return Err("nothing to rename here".into());
        };
        let Target::Def(def_span) = r.target else {
            return Err(match r.target {
                Target::Pack(p) => format!(
                    "`{}` is defined by the game pack and cannot be renamed",
                    p.march_name
                ),
                _ => "this name is not defined in the project and cannot be renamed".into(),
            });
        };
        let def = r.table.def(def_span).ok_or("unknown definition")?;
        if def.kind == DefKind::Construct
            || matches!(self.doc(def_span.file).origin, Origin::PackLib(_))
        {
            return Err(format!(
                "`{}` is declared by the game pack and cannot be renamed",
                def.name
            ));
        }
        if def.name.is_empty() {
            return Err("this declaration has no name to rename".into());
        }
        Ok((r.span, def_span, def.name.clone()))
    }

    /// The identifier rename would change and its current text.
    pub fn prepare_rename(&mut self, id: FileId, offset: u32) -> Result<(Span, String), String> {
        let (span, _, name) = self.renamable(id, offset)?;
        Ok((span, name))
    }

    /// Edits renaming the definition at `offset` and all its uses. A
    /// declaration whose generated ID saves keep gets `@renamedFrom(Old)`;
    /// an `extend` variable gets `@id("<old game name>")`.
    pub fn rename(&mut self, id: FileId, offset: u32, new_name: &str) -> Result<Edits, String> {
        if !is_ident(new_name) || KEYWORDS.contains(&new_name) {
            return Err(format!("`{new_name}` is not a valid name"));
        }
        let (_, def_span, old) = self.renamable(id, offset)?;
        let table = self.table(id).ok_or("not checked")?;
        let def = table.def(def_span).ok_or("unknown definition")?.clone();
        let mut edits = Edits::new();
        let mut spans = vec![def_span];
        spans.extend(table.references(def_span));
        for s in spans {
            // Only spans whose text is the old name (not `this`, not a
            // string's interpolation).
            let text = &self.doc(s.file).text;
            if text.get(s.start as usize..s.end as usize) == Some(old.as_str()) {
                edits
                    .entry(s.file)
                    .or_default()
                    .push((s, new_name.to_owned()));
            }
        }
        let attr = match &def.kind {
            DefKind::Declaration(_) => Some(("renamedFrom", format!("@renamedFrom({old})"))),
            DefKind::ExtendVar => def
                .generated_ids
                .first()
                .map(|g| ("id", format!("@id(\"{g}\")"))),
            _ => None,
        };
        if let Some((name, attr)) = attr {
            let start = def.full_span.map_or(def_span.start, |s| s.start);
            let doc = self.doc(def_span.file);
            if !has_attribute_above(&doc.text, start, name) {
                let (line_start, indent) = line_start_and_indent(&doc.text, start);
                edits.entry(def_span.file).or_default().push((
                    Span::new(def_span.file, line_start, line_start),
                    format!("{indent}{attr}\n"),
                ));
            }
        }
        Ok(edits)
    }
}

pub fn is_ident(s: &str) -> bool {
    let mut c = s.chars();
    c.next()
        .is_some_and(|f| f.is_ascii_alphabetic() || f == '_')
        && c.all(|x| x.is_ascii_alphanumeric() || x == '_')
}

/// Start of the line holding `offset` and that line's indentation.
pub fn line_start_and_indent(text: &str, offset: u32) -> (u32, String) {
    let before = &text[..(offset as usize).min(text.len())];
    let start = before.rfind(['\n', '\r']).map_or(0, |i| i + 1);
    let indent: String = text[start..]
        .chars()
        .take_while(|c| *c == ' ' || *c == '\t')
        .collect();
    (start as u32, indent)
}

/// Whether one of the attribute lines directly above the line of `offset`
/// (or the text before it on its line) is `@name(…)`.
pub fn has_attribute_above(text: &str, offset: u32, name: &str) -> bool {
    let (start, _) = line_start_and_indent(text, offset);
    let pat = format!("@{name}");
    if text[start as usize..offset as usize].contains(&pat) {
        return true;
    }
    for line in text[..start as usize].lines().rev() {
        let t = line.trim();
        if !t.starts_with('@') {
            break;
        }
        if t.contains(&pat) {
            return true;
        }
    }
    false
}
