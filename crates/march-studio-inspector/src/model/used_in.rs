//! "Used in": every place in the checked program that names a game object
//! (a state, province or country), from the checker's resolution table
//! (`CheckOutput::symbols`, `Target::GameObject`), each labelled with the
//! definition it sits in so the Inspector can jump there.

use march_diagnostics::{FileId, Span};
use march_ir::types::Type;
use march_sema::CheckOutput;
use march_sema::symbols::{DefInfo, DefKind, Target};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// One use of a game object.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Use {
    /// The innermost definition around the use (`event Hello`, `focus
    /// Start`), or the file and line when none encloses it.
    pub label: String,
    /// Project-relative file, forward slashes as the checker names it.
    pub file: PathBuf,
    /// Byte offset of the use in the file.
    pub offset: u32,
    /// 1-based line (0 when the text is not available).
    pub line: u32,
    /// The source line of the use, trimmed (empty without the text).
    pub snippet: String,
}

fn kind_word(kind: &DefKind) -> Option<String> {
    Some(match kind {
        DefKind::Declaration(keyword) => keyword.clone(),
        DefKind::Function => "function".into(),
        DefKind::Method => "method".into(),
        DefKind::Class => "class".into(),
        DefKind::Const => "const".into(),
        DefKind::Extern => "extern".into(),
        _ => return None,
    })
}

fn line_of(text: &str, offset: u32) -> (u32, String) {
    let offset = (offset as usize).min(text.len());
    let start = text[..offset].rfind('\n').map_or(0, |i| i + 1);
    let end = text[offset..].find('\n').map_or(text.len(), |i| offset + i);
    let line = 1 + text[..offset].bytes().filter(|b| *b == b'\n').count() as u32;
    (line, text[start..end].trim().to_owned())
}

/// Uses of the game object `kind`/`id` (`State`/`6`, `Country`/`BEL`) in
/// the project's own files (`own(file)`), sorted by file and position.
/// `source(file)` gives the current text of a file for lines and snippets.
pub fn used_in(
    out: &CheckOutput,
    kind: &str,
    id: &str,
    own: &dyn Fn(&Path) -> bool,
    source: &dyn Fn(&Path) -> Option<String>,
) -> Vec<Use> {
    // Names resolved to the object (`BEL`, `Flanders`) and constructor
    // literals (`State(6)`), which the checker records as expressions.
    let mut spans: Vec<Span> = out
        .symbols
        .refs
        .iter()
        .filter(|(_, t)| matches!(t, Target::GameObject { kind: k, id: i } if k == kind && i == id))
        .map(|(s, _)| *s)
        .collect();
    let literal = format!("{kind}(");
    let mut texts: HashMap<FileId, Option<String>> = HashMap::new();
    let mut text_of = |file: FileId| -> Option<String> {
        texts
            .entry(file)
            .or_insert_with(|| out.files.get(&file).and_then(|d| source(Path::new(d))))
            .clone()
    };
    for (span, e) in &out.symbols.exprs {
        if !matches!(&e.ty, Type::Scope(k) if k == kind) || e.value.as_deref() != Some(id) {
            continue;
        }
        let starts = text_of(span.file).is_some_and(|t| {
            t.get(span.start as usize..span.end as usize)
                .is_some_and(|s| s.starts_with(&literal))
        });
        if starts {
            spans.push(*span);
        }
    }
    let mut uses = Vec::new();
    for span in &spans {
        let Some(display) = out.files.get(&span.file) else {
            continue;
        };
        let file = PathBuf::from(display);
        if !own(&file) {
            continue;
        }
        let mut enclosing: Vec<_> = out
            .symbols
            .defs
            .iter()
            .filter(|d| {
                d.full_span.is_some_and(|f| {
                    f.file == span.file && f.start <= span.start && span.end <= f.end
                })
            })
            .filter_map(|d| {
                Some((
                    d.full_span?.end - d.full_span?.start,
                    d,
                    kind_word(&d.kind)?,
                ))
            })
            .collect();
        enclosing.sort_by_key(|(size, _, _)| *size);
        let named = |(_, d, word): &(u32, &DefInfo, String)| {
            (!d.name.is_empty()).then(|| format!("{word} {}", d.name))
        };
        let (line, snippet) =
            text_of(span.file).map_or((0, String::new()), |t| line_of(&t, span.start));
        let label = match enclosing.first() {
            Some(first) => named(first).unwrap_or_else(|| {
                // An unnamed one (an option): say what it is in.
                match enclosing.iter().skip(1).find_map(named) {
                    Some(outer) => format!("{} in {outer}", first.2),
                    None => first.2.clone(),
                }
            }),
            None => format!("{display}:{line}"),
        };
        uses.push(Use {
            label,
            file,
            offset: span.start,
            line,
            snippet,
        });
    }
    uses.sort_by(|a, b| (&a.file, a.offset).cmp(&(&b.file, b.offset)));
    uses.dedup_by(|a, b| a.file == b.file && a.offset == b.offset);
    uses
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_and_snippet() {
        let t = "a\n  b = BEL\nc";
        assert_eq!(line_of(t, 8), (2, "b = BEL".into()));
        assert_eq!(line_of(t, 0), (1, "a".into()));
        assert_eq!(line_of(t, 99), (3, "c".into()));
    }
}
