//! "Fired by": every use of an event in the checked program (spec §7), from
//! the checker's resolution table (`CheckOutput::symbols`), each with the
//! declaration it sits in so the editor can jump there.

use crate::model::decl_at;
use march_edit::DeclPath;
use march_sema::CheckOutput;
use march_sema::symbols::DefKind;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FiredBy {
    /// `option "Go" in event Caller`; the file and line when no declaration
    /// encloses the use.
    pub label: String,
    /// The innermost declaration around the use, if any.
    pub decl: Option<DeclPath>,
    /// Project-relative file of the use.
    pub file: PathBuf,
    /// 1-based line of the use.
    pub line: u32,
}

fn slashed(p: &Path) -> String {
    p.to_string_lossy().replace('\\', "/")
}

fn segment_label((keyword, name): &(String, String)) -> String {
    if name.chars().all(|c| c.is_alphanumeric() || c == '_') {
        format!("{keyword} {name}")
    } else {
        format!("{keyword} \u{201c}{name}\u{201d}")
    }
}

/// Uses of the event at `event`. `source(file)` gives the text of a
/// project-relative file (the editor's document, so a jump lands on the
/// current text). Empty when the event is unknown to the check.
pub fn fired_by(
    out: &CheckOutput,
    event: &DeclPath,
    source: &dyn Fn(&Path) -> Option<String>,
) -> Vec<FiredBy> {
    let Some((keyword, name)) = event.segments.last() else {
        return Vec::new();
    };
    let file = slashed(&event.file);
    let def = out.symbols.defs.iter().find(|d| {
        d.name == *name
            && d.kind == DefKind::Declaration(keyword.clone())
            && out.files.get(&d.span.file).map(String::as_str) == Some(file.as_str())
    });
    let Some(def) = def else {
        return Vec::new();
    };
    let mut list = Vec::new();
    for span in out.symbols.references(def.span) {
        let Some(display) = out.files.get(&span.file) else {
            continue;
        };
        let rel = PathBuf::from(display);
        let text = source(&rel);
        let line = text.as_deref().map_or(0, |t| {
            1 + t
                .as_bytes()
                .iter()
                .take(span.start as usize)
                .filter(|b| **b == b'\n')
                .count() as u32
        });
        let decl = text.as_deref().and_then(|t| decl_at(t, &rel, span.start));
        let label = match &decl {
            Some(d) => d
                .segments
                .iter()
                .rev()
                .map(segment_label)
                .collect::<Vec<_>>()
                .join(" in "),
            None => format!("{display}:{line}"),
        };
        list.push(FiredBy {
            label,
            decl,
            file: rel,
            line,
        });
    }
    list.sort_by(|a, b| (&a.file, a.line).cmp(&(&b.file, b.line)));
    list.dedup();
    list
}
