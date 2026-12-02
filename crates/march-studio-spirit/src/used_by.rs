//! "Used by": every use of a spirit in the checked program (spec §7), from
//! the checker's resolution table (`CheckOutput::symbols`), with the
//! declaration it sits in (a focus, a decision, an event option) and what
//! the use does: adds, removes or checks the spirit. The kind of use comes
//! from the call around the reference and the pack's data: a trigger
//! checks, an effect adds, unless the effect or the argument is named
//! "remove…" (`removeIdeas(X)`, `swapIdeas(remove: X, …)`).

use crate::model::decl_at;
use march_edit::DeclPath;
use march_gamepack::data::PackData;
use march_sema::CheckOutput;
use march_sema::symbols::DefKind;
use std::path::{Path, PathBuf};

/// What a use does with the spirit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum UseKind {
    Adds,
    Removes,
    Checks,
    /// Anything else (a reference in a list, a constant).
    Mentions,
}

impl UseKind {
    pub fn verb(self) -> &'static str {
        match self {
            UseKind::Adds => "adds",
            UseKind::Removes => "removes",
            UseKind::Checks => "checks",
            UseKind::Mentions => "mentions",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsedBy {
    /// `focus Start in focusTree Main`; the file and line when no
    /// declaration encloses the use.
    pub label: String,
    pub kind: UseKind,
    /// The call around the reference (`addIdeas`), if any.
    pub call: Option<String>,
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

fn is_ident(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// The call whose argument list holds byte `at` of `text`, and the label of
/// that argument (`swapIdeas(remove: X)` → (`swapIdeas`, `remove`)).
pub fn enclosing_call(text: &str, at: usize) -> Option<(String, Option<String>)> {
    let before = text.get(..at)?;
    // A module path before the name (`spirits.`), then `label:`.
    let mut trimmed = before.trim_end();
    while let Some(t) = trimmed.strip_suffix('.') {
        trimmed = t.trim_end_matches(is_ident).trim_end();
    }
    let label = trimmed.strip_suffix(':').and_then(|t| {
        let t = t.trim_end();
        let start = t.rfind(|c: char| !is_ident(c)).map_or(0, |i| i + 1);
        let word = &t[start..];
        (!word.is_empty()).then(|| word.to_owned())
    });
    // The unmatched `(` before it.
    let mut depth = 0i32;
    for (i, c) in before.char_indices().rev() {
        match c {
            ')' | ']' => depth += 1,
            '(' | '[' if depth > 0 => depth -= 1,
            '(' => {
                let head = before[..i].trim_end();
                let start = head.rfind(|c: char| !is_ident(c)).map_or(0, |j| j + 1);
                let name = &head[start..];
                return (!name.is_empty()).then(|| (name.to_owned(), label));
            }
            // Left the statement (or inside a list): no call.
            '[' | '{' | '}' => return None,
            _ => {}
        }
    }
    None
}

/// What calling `call` (with the reference as argument `label`) does.
pub fn use_kind(data: &PackData, call: Option<&str>, label: Option<&str>) -> UseKind {
    let Some(call) = call else {
        return UseKind::Mentions;
    };
    let is_effect = data.effects.iter().any(|e| e.march_name == call);
    let is_trigger = data.triggers.iter().any(|t| t.march_name == call);
    let removes = |s: &str| s.to_lowercase().contains("remove");
    if is_effect {
        if removes(call) || label.is_some_and(removes) {
            UseKind::Removes
        } else {
            UseKind::Adds
        }
    } else if is_trigger {
        UseKind::Checks
    } else {
        UseKind::Mentions
    }
}

/// Uses of the spirit at `spirit`. `source(file)` gives the text of a
/// project-relative file (the editor's document, so a jump lands on the
/// current text). Empty when the spirit is unknown to the check.
pub fn used_by(
    out: &CheckOutput,
    data: &PackData,
    spirit: &DeclPath,
    source: &dyn Fn(&Path) -> Option<String>,
) -> Vec<UsedBy> {
    let Some((keyword, name)) = spirit.segments.last() else {
        return Vec::new();
    };
    let file = slashed(&spirit.file);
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
        let call = text
            .as_deref()
            .and_then(|t| enclosing_call(t, span.start as usize));
        let kind = use_kind(
            data,
            call.as_ref().map(|c| c.0.as_str()),
            call.as_ref().and_then(|c| c.1.as_deref()),
        );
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
        list.push(UsedBy {
            label,
            kind,
            call: call.map(|c| c.0),
            decl,
            file: rel,
            line,
        });
    }
    list.sort_by(|a, b| (&a.file, a.line, a.kind).cmp(&(&b.file, b.line, b.kind)));
    list.dedup();
    list
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_call_around_a_reference() {
        let t = "x { addIdeas(WarEconomy) }";
        let at = t.find("WarEconomy").unwrap();
        assert_eq!(enclosing_call(t, at), Some(("addIdeas".into(), None)));
        let t = "swapIdeas(remove: A, add: WarEconomy)";
        let at = t.find("WarEconomy").unwrap();
        assert_eq!(
            enclosing_call(t, at),
            Some(("swapIdeas".into(), Some("add".into())))
        );
        let t = "if (hasIdea(f(1), WarEconomy)) {";
        let at = t.find("WarEconomy").unwrap();
        assert_eq!(enclosing_call(t, at), Some(("hasIdea".into(), None)));
        let t = "swapIdeas(remove: spirits.WarEconomy, add: B)";
        let at = t.find("WarEconomy").unwrap();
        assert_eq!(
            enclosing_call(t, at),
            Some(("swapIdeas".into(), Some("remove".into())))
        );
        let t = "ideas = [WarEconomy]";
        assert_eq!(enclosing_call(t, t.find("War").unwrap()), None);
    }
}
