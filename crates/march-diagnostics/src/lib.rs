//! Source positions and diagnostics shared by every MARCH component.

use serde::{Deserialize, Serialize};

/// Identifies one source file within a compilation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct FileId(pub u32);

/// A half-open byte range `[start, end)` within one file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Span {
    pub file: FileId,
    pub start: u32,
    pub end: u32,
}

impl Span {
    pub fn new(file: FileId, start: u32, end: u32) -> Self {
        Span { file, start, end }
    }

    pub fn len(&self) -> u32 {
        self.end - self.start
    }

    pub fn is_empty(&self) -> bool {
        self.start == self.end
    }

    /// Smallest span covering both. Panics if the spans are in different files.
    pub fn join(self, other: Span) -> Span {
        assert_eq!(
            self.file, other.file,
            "cannot join spans from different files"
        );
        Span {
            file: self.file,
            start: self.start.min(other.start),
            end: self.end.max(other.end),
        }
    }
}

/// Maps byte offsets to 1-based (line, column). Columns count chars; a leading
/// UTF-8 BOM is not a column; `\r\n` and `\n` both end a line.
#[derive(Debug, Clone)]
pub struct LineIndex {
    text: String,
    line_starts: Vec<u32>,
}

impl LineIndex {
    pub fn new(text: &str) -> Self {
        let mut line_starts = vec![0];
        for (i, b) in text.bytes().enumerate() {
            if b == b'\n' {
                line_starts.push(i as u32 + 1);
            }
        }
        LineIndex {
            text: text.to_owned(),
            line_starts,
        }
    }

    pub fn line_col(&self, offset: u32) -> (u32, u32) {
        let line = self.line_starts.partition_point(|&s| s <= offset) - 1;
        let start = self.line_starts[line] as usize;
        let prefix = &self.text[start..offset as usize];
        let col = prefix.chars().filter(|&c| c != '\u{feff}').count() as u32 + 1;
        (line as u32 + 1, col)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Severity {
    Error,
    Warning,
    Note,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Label {
    pub span: Span,
    pub message: String,
}

/// A compiler message. `code` is `E####` or `W####`, registered in
/// `docs/contracts/04-core-interfaces.md`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Diagnostic {
    pub severity: Severity,
    pub code: &'static str,
    pub message: String,
    pub primary: Label,
    pub secondary: Vec<Label>,
    pub help: Option<String>,
}

impl Diagnostic {
    pub fn new(
        severity: Severity,
        code: &'static str,
        message: impl Into<String>,
        span: Span,
    ) -> Self {
        Diagnostic {
            severity,
            code,
            message: message.into(),
            primary: Label {
                span,
                message: String::new(),
            },
            secondary: Vec::new(),
            help: None,
        }
    }

    pub fn error(code: &'static str, message: impl Into<String>, span: Span) -> Self {
        Self::new(Severity::Error, code, message, span)
    }

    pub fn warning(code: &'static str, message: impl Into<String>, span: Span) -> Self {
        Self::new(Severity::Warning, code, message, span)
    }

    pub fn with_label(mut self, span: Span, message: impl Into<String>) -> Self {
        self.secondary.push(Label {
            span,
            message: message.into(),
        });
        self
    }

    pub fn with_help(mut self, help: impl Into<String>) -> Self {
        self.help = Some(help.into());
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_col_lf() {
        assert_eq!(LineIndex::new("ab\ncd").line_col(3), (2, 1));
    }

    #[test]
    fn line_col_crlf() {
        assert_eq!(LineIndex::new("ab\r\ncd").line_col(4), (2, 1));
    }

    #[test]
    fn line_col_bom() {
        assert_eq!(LineIndex::new("\u{feff}ab").line_col(3), (1, 1));
    }

    #[test]
    fn line_col_multibyte() {
        assert_eq!(LineIndex::new("é x").line_col(3), (1, 3));
    }

    #[test]
    fn span_join() {
        let a = Span {
            file: FileId(0),
            start: 2,
            end: 4,
        };
        let b = Span {
            file: FileId(0),
            start: 6,
            end: 9,
        };
        assert_eq!(
            a.join(b),
            Span {
                file: FileId(0),
                start: 2,
                end: 9
            }
        );
        assert_eq!(a.len(), 2);
    }

    #[test]
    fn diagnostic_builder() {
        let s = Span {
            file: FileId(1),
            start: 0,
            end: 1,
        };
        let d = Diagnostic::error("E0301", "wrong scope", s)
            .with_label(s, "here")
            .with_help("move it");
        assert_eq!(d.severity, Severity::Error);
        assert_eq!(d.code, "E0301");
        assert_eq!(d.secondary.len(), 1);
        assert_eq!(d.help.as_deref(), Some("move it"));
    }
}
