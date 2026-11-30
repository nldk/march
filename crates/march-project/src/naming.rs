//! Generated names: `<mod_id>__<parts>` and `<mod_id>__<lib>_v<MAJOR>__<parts>`.
//! `__` only ever appears as a separator.

use march_diagnostics::{Diagnostic, Span};
use std::collections::HashMap;
use unicode_normalization::UnicodeNormalization;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NameOrigin {
    Own,
    Library { name: String, major: u64 },
}

/// ASCII-folds Latin letters (`è` → `e`), replaces every other character
/// outside `[A-Za-z0-9_]` with `_`, and collapses runs of `_` to one.
pub fn sanitize(part: &str) -> String {
    let mut out = String::with_capacity(part.len());
    for c in part.nfd() {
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

pub fn generated_name(mod_id: &str, origin: &NameOrigin, parts: &[&str]) -> String {
    let body = segment(parts);
    match origin {
        NameOrigin::Own => format!("{mod_id}__{body}"),
        NameOrigin::Library { name, major } => {
            format!("{mod_id}__{}_v{major}__{body}", segment(&[name]))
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
