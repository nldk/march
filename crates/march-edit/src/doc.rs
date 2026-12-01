//! Parse state of a document and text helpers (lines, indentation).

use crate::Document;
use crate::history::History;
use march_diagnostics::{Diagnostic, FileId, LineIndex, Severity};
use march_syntax::ast::SourceFile;
use march_syntax::lexer::{self, TokenKind};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

/// One parse of a text.
#[derive(Debug)]
pub(crate) struct Parse {
    pub ast: SourceFile,
    /// Parse errors (lexer and parser), in source order.
    pub errors: Vec<Diagnostic>,
    /// Offset of each `}` → offset of its `{`.
    pub braces: HashMap<u32, u32>,
}

impl Parse {
    pub fn new(file: FileId, text: &str) -> Parse {
        let (ast, diags) = march_syntax::parse(file, text);
        let (tokens, _) = lexer::lex(file, text);
        let mut braces = HashMap::new();
        let mut stack = Vec::new();
        for t in &tokens {
            match t.kind {
                TokenKind::LBrace => stack.push(t.span.start),
                TokenKind::RBrace => {
                    if let Some(open) = stack.pop() {
                        braces.insert(t.span.start, open);
                    }
                }
                _ => {}
            }
        }
        let errors = diags
            .into_iter()
            .filter(|d| d.severity == Severity::Error)
            .collect();
        Parse {
            ast,
            errors,
            braces,
        }
    }

    pub fn has_errors(&self) -> bool {
        !self.errors.is_empty()
    }

    /// The first error overlapping `start..end`.
    pub fn error_in(&self, start: u32, end: u32) -> Option<&Diagnostic> {
        self.errors.iter().find(|d| {
            let s = d.primary.span;
            s.start <= end && s.end.max(s.start + 1) > start
        })
    }
}

/// "line 3: expected `}`".
pub(crate) fn describe(text: &str, d: &Diagnostic) -> String {
    let (line, _) = LineIndex::new(text).line_col(d.primary.span.start);
    format!("line {}: {}", line + 1, d.message)
}

impl Document {
    pub(crate) fn new(
        path: PathBuf,
        text: String,
        file_id: FileId,
        saved: Option<String>,
        version: u64,
    ) -> Document {
        let parse = Arc::new(Parse::new(file_id, &text));
        let good = (!parse.has_errors()).then(|| (text.clone(), parse.clone()));
        let dirty = saved.as_deref() != Some(text.as_str());
        Document {
            path,
            text,
            dirty,
            version,
            file_id,
            parse,
            good,
            saved,
            history: History::default(),
            dirty_since: dirty.then(Instant::now),
            conflict: None,
        }
    }

    /// Replaces the text (edit, undo, reload): re-parses and updates the
    /// dirty state.
    pub(crate) fn set_text(&mut self, text: String, version: u64) {
        self.parse = Arc::new(Parse::new(self.file_id, &text));
        if !self.parse.has_errors() {
            self.good = Some((text.clone(), self.parse.clone()));
        }
        self.text = text;
        self.version = version;
        self.refresh_dirty();
    }

    pub(crate) fn refresh_dirty(&mut self) {
        self.dirty = self.saved.as_deref() != Some(self.text.as_str());
        if !self.dirty {
            self.dirty_since = None;
        } else if self.dirty_since.is_none() {
            self.dirty_since = Some(Instant::now());
        }
    }
}

// --- text helpers -----------------------------------------------------------

/// Start of the line containing `pos`.
pub(crate) fn line_start(text: &str, pos: usize) -> usize {
    text[..pos].rfind('\n').map_or(0, |i| i + 1)
}

/// Offset of the `\n` ending the line containing `pos` (or the text's end).
pub(crate) fn line_end(text: &str, pos: usize) -> usize {
    text[pos..].find('\n').map_or(text.len(), |i| pos + i)
}

/// Offset just after the line containing `pos` (after its `\n`).
pub(crate) fn next_line(text: &str, pos: usize) -> usize {
    let e = line_end(text, pos);
    if e < text.len() { e + 1 } else { e }
}

/// Leading whitespace of the line containing `pos`.
pub(crate) fn indent_at(text: &str, pos: usize) -> &str {
    let s = line_start(text, pos);
    let rest = &text[s..];
    let n = rest.len() - rest.trim_start_matches([' ', '\t']).len();
    &rest[..n]
}

/// Only spaces/tabs between `a` and `b`.
pub(crate) fn blank(text: &str, a: usize, b: usize) -> bool {
    text[a..b]
        .chars()
        .all(|c| c == ' ' || c == '\t' || c == '\r')
}

/// The text after `pos` up to the end of its line is blank or a line comment.
pub(crate) fn rest_of_line_free(text: &str, pos: usize) -> bool {
    let e = line_end(text, pos);
    let rest = text[pos..e].trim_start_matches([' ', '\t']);
    rest.trim_end_matches('\r').is_empty() || rest.starts_with("//")
}

/// The file's newline style (from its first line ending).
pub(crate) fn newline(text: &str) -> &'static str {
    match text.find('\n') {
        Some(i) if i > 0 && text.as_bytes()[i - 1] == b'\r' => "\r\n",
        _ => "\n",
    }
}

/// One indentation level as the file writes it: a tab if the first
/// indented line starts with one, else the smallest space indent (2–8),
/// else four spaces.
pub(crate) fn indent_unit(text: &str) -> String {
    let mut smallest: Option<usize> = None;
    for line in text.lines() {
        if line.trim().is_empty() {
            continue;
        }
        if line.starts_with('\t') {
            if smallest.is_none() {
                return "\t".into();
            }
            continue;
        }
        let n = line.len() - line.trim_start_matches(' ').len();
        if n >= 2 {
            smallest = Some(smallest.map_or(n, |s: usize| s.min(n)));
        }
    }
    " ".repeat(smallest.filter(|n| *n <= 8).unwrap_or(4))
}

/// `text` with every line break in the file's style.
pub(crate) fn with_newlines(text: &str, nl: &str) -> String {
    let lf = text.replace("\r\n", "\n");
    if nl == "\n" { lf } else { lf.replace('\n', nl) }
}

/// Formatter output (four spaces per level, `\n`) placed at a line indented
/// with `base`: later lines get `base` plus the file's indent unit per level.
pub(crate) fn reindent(formatted: &str, base: &str, unit: &str, nl: &str) -> String {
    let mut out = String::new();
    for (i, line) in formatted.split('\n').enumerate() {
        if i > 0 {
            out.push_str(nl);
            if line.is_empty() {
                continue;
            }
            out.push_str(base);
            let spaces = line.len() - line.trim_start_matches(' ').len();
            out.push_str(&unit.repeat(spaces / 4));
            out.push_str(&line[spaces - spaces % 4..]);
        } else {
            out.push_str(line);
        }
    }
    out
}

/// Replace `start..end` of `text` with `new`.
pub(crate) fn splice(text: &str, start: usize, end: usize, new: &str) -> String {
    let mut out = String::with_capacity(text.len() + new.len());
    out.push_str(&text[..start]);
    out.push_str(new);
    out.push_str(&text[end..]);
    out
}
