//! Generated names: `<mod_id>__<parts>` and `<mod_id>__<lib>_v<MAJOR>__<parts>`.
//! `__` only ever appears as a separator.

use march_diagnostics::{Diagnostic, Span};
use std::collections::HashMap;
use unicode_normalization::UnicodeNormalization;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NameOrigin {
    Own,
    /// `compat` is the version part of the prefix: `1` for 1.x, `0_3` for 0.3.x.
    Library {
        name: String,
        compat: String,
    },
}

impl NameOrigin {
    /// Library origin with Cargo compatibility rules: below 1.0 the minor
    /// version is part of the prefix (0.2 and 0.3 are incompatible).
    pub fn library(name: &str, version: &semver::Version) -> NameOrigin {
        let compat = if version.major == 0 {
            format!("0_{}", version.minor)
        } else {
            version.major.to_string()
        };
        NameOrigin::Library {
            name: name.to_owned(),
            compat,
        }
    }
}

/// ASCII-folds Latin letters (`è` → `e`), replaces every other character
/// outside `[A-Za-z0-9_]` with `_`, and collapses runs of `_` to one.
pub fn sanitize(part: &str) -> String {
    let mut folded = String::with_capacity(part.len());
    for c in part.chars() {
        match fold(c) {
            Some(s) => folded.push_str(s),
            None => folded.push(c),
        }
    }
    let mut out = String::with_capacity(folded.len());
    for c in folded.nfd() {
        if unicode_normalization::char::is_combining_mark(c) {
            continue;
        }
        let c = if c.is_ascii_alphanumeric() || c == '_' {
            c
        } else {
            '_'
        };
        if c == '_' && out.ends_with('_') {
            continue;
        }
        out.push(c);
    }
    out
}

/// Latin letters that Unicode decomposition does not reduce to ASCII.
fn fold(c: char) -> Option<&'static str> {
    Some(match c {
        'Ł' => "L",
        'ł' => "l",
        'ß' => "ss",
        'Ø' => "O",
        'ø' => "o",
        'Æ' => "AE",
        'æ' => "ae",
        'Œ' => "OE",
        'œ' => "oe",
        'Đ' => "D",
        'đ' => "d",
        'Þ' => "Th",
        'þ' => "th",
        'Ð' => "D",
        'ð' => "d",
        'ı' => "i",
        _ => return None,
    })
}

/// Sanitised parts joined with `_`, without leading/trailing `_` or `__`
/// runs, so a part can never produce a separator.
fn segment(parts: &[&str]) -> String {
    let joined = parts
        .iter()
        .map(|p| sanitize(p))
        .collect::<Vec<_>>()
        .join("_");
    sanitize(&joined).trim_matches('_').to_owned()
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum NameError {
    /// Nothing usable is left after sanitising (e.g. only non-Latin text).
    #[error("`{0}` has no letters or digits usable in a generated name; pin one with @id")]
    Empty(String),
}

impl NameError {
    pub fn to_diagnostic(&self, span: Span) -> Diagnostic {
        Diagnostic::error("E0703", self.to_string(), span)
    }
}

/// Like [`generated_name`], but errors when the name part would be empty.
/// Use this for anything derived from user input.
pub fn try_generated_name(
    mod_id: &str,
    origin: &NameOrigin,
    parts: &[&str],
) -> Result<String, NameError> {
    if segment(parts).is_empty() {
        return Err(NameError::Empty(parts.join(" ")));
    }
    Ok(generated_name(mod_id, origin, parts))
}

/// Builds a generated name. Callers must ensure the parts sanitise to
/// something non-empty (see [`try_generated_name`]).
pub fn generated_name(mod_id: &str, origin: &NameOrigin, parts: &[&str]) -> String {
    let body = segment(parts);
    match origin {
        NameOrigin::Own => format!("{mod_id}__{body}"),
        NameOrigin::Library { name, compat } => {
            format!("{mod_id}__{}_v{compat}__{body}", segment(&[name]))
        }
    }
}

/// Detects two sources producing the same generated name.
#[derive(Debug, Default)]
pub struct NameTable {
    names: HashMap<String, Span>,
}

impl NameTable {
    pub fn insert(&mut self, generated: String, source: Span) -> Result<(), Diagnostic> {
        if let Some(&first) = self.names.get(&generated) {
            return Err(Diagnostic::error(
                "E0701",
                format!("generated name `{generated}` is produced twice"),
                source,
            )
            .with_label(first, "first produced here")
            .with_help("rename one of them or pin a name with @id"));
        }
        self.names.insert(generated, source);
        Ok(())
    }
}
