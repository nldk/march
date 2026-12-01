//! MARCH syntax highlighting from the real lexer (`march_syntax::lexer`), so
//! code boxes colour exactly what the compiler sees.

use crate::Theme;
use egui::text::{LayoutJob, TextFormat};
use egui::{Color32, FontId, Stroke};
use march_diagnostics::FileId;
use march_syntax::lexer::{TokenKind, lex};
use std::ops::Range;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenClass {
    Plain,
    Keyword,
    Ident,
    /// Capitalised identifier (types, classes, constructors).
    Type,
    /// Identifier followed by `(`.
    Function,
    /// `@` and the name after it.
    Attribute,
    String,
    Number,
    Comment,
    Punct,
}

/// Severity of a code-box diagnostic.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum DiagLevel {
    Note,
    Warning,
    Error,
}

/// A diagnostic shown inside a code box: a byte range of the box's text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodeDiagnostic {
    pub range: Range<usize>,
    pub level: DiagLevel,
    pub message: String,
}

impl CodeDiagnostic {
    pub fn error(range: Range<usize>, message: impl Into<String>) -> Self {
        CodeDiagnostic {
            range,
            level: DiagLevel::Error,
            message: message.into(),
        }
    }

    pub fn warning(range: Range<usize>, message: impl Into<String>) -> Self {
        CodeDiagnostic {
            range,
            level: DiagLevel::Warning,
            message: message.into(),
        }
    }

    /// From a compiler diagnostic whose spans are offsets into the same text
    /// as the box (`offset` is subtracted, for boxes showing part of a file).
    pub fn from_diagnostic(d: &march_diagnostics::Diagnostic, offset: u32) -> Self {
        use march_diagnostics::Severity;
        let span = d.primary.span;
        CodeDiagnostic {
            range: span.start.saturating_sub(offset) as usize
                ..span.end.saturating_sub(offset) as usize,
            level: match d.severity {
                Severity::Error => DiagLevel::Error,
                Severity::Warning => DiagLevel::Warning,
                Severity::Note => DiagLevel::Note,
            },
            message: format!("{}: {}", d.code, d.message),
        }
    }
}

/// Classifies `text` into sorted, gap-free ranges covering every byte.
/// Never panics, whatever the text (half-typed code included).
pub fn classify(text: &str) -> Vec<(Range<usize>, TokenClass)> {
    let (tokens, _) = lex(FileId(0), text);
    let significant: Vec<usize> = tokens
        .iter()
        .enumerate()
        .filter(|(_, t)| !t.kind.is_trivia() && t.kind != TokenKind::Eof)
        .map(|(i, _)| i)
        .collect();
    let mut out: Vec<(Range<usize>, TokenClass)> = Vec::new();
    let mut pos = 0usize;
    let push = |out: &mut Vec<(Range<usize>, TokenClass)>, r: Range<usize>, c: TokenClass| {
        if r.start >= r.end {
            return;
        }
        match out.last_mut() {
            Some((last, lc)) if *lc == c && last.end == r.start => last.end = r.end,
            _ => out.push((r, c)),
        }
    };
    let mut sig_pos = 0usize;
    for (i, tok) in tokens.iter().enumerate() {
        if tok.kind == TokenKind::Eof {
            continue;
        }
        let start = (tok.span.start as usize).clamp(pos, text.len());
        let end = (tok.span.end as usize).clamp(start, text.len());
        if !text.is_char_boundary(start) || !text.is_char_boundary(end) {
            continue;
        }
        while sig_pos < significant.len() && significant[sig_pos] < i {
            sig_pos += 1;
        }
        let prev = sig_pos
            .checked_sub(1)
            .and_then(|j| significant.get(j))
            .map(|&j| &tokens[j].kind);
        let next = significant
            .get(if significant.get(sig_pos) == Some(&i) {
                sig_pos + 1
            } else {
                sig_pos
            })
            .map(|&j| &tokens[j].kind);
        let class = match &tok.kind {
            TokenKind::Kw(_) => TokenClass::Keyword,
            TokenKind::Ident(name) => {
                let statement_start = tok.newline_before
                    || matches!(
                        prev,
                        None | Some(
                            TokenKind::LBrace
                                | TokenKind::RBrace
                                | TokenKind::Semi
                                | TokenKind::RParen
                        )
                    );
                let opens_decl = matches!(
                    next,
                    Some(TokenKind::Ident(_) | TokenKind::Str(_) | TokenKind::LBrace)
                );
                if prev == Some(&TokenKind::At) {
                    TokenClass::Attribute
                } else if statement_start && opens_decl {
                    // Construct keywords (`focus`, `event`, `option`) and
                    // block names (`reward {`) are identifiers to the lexer.
                    TokenClass::Keyword
                } else if next == Some(&TokenKind::LParen) {
                    TokenClass::Function
                } else if name.starts_with(|c: char| c.is_ascii_uppercase()) {
                    TokenClass::Type
                } else {
                    TokenClass::Ident
                }
            }
            TokenKind::Int(_) | TokenKind::Decimal(_) | TokenKind::Percent(_) => TokenClass::Number,
            TokenKind::Str(_) | TokenKind::Raw(_) => TokenClass::String,
            TokenKind::LineComment | TokenKind::BlockComment | TokenKind::DocComment(_) => {
                TokenClass::Comment
            }
            TokenKind::At => TokenClass::Attribute,
            _ => TokenClass::Punct,
        };
        push(&mut out, pos..start, TokenClass::Plain);
        push(&mut out, start..end, class);
        pos = end;
    }
    push(&mut out, pos..text.len(), TokenClass::Plain);
    out
}

pub fn class_color(theme: &Theme, class: TokenClass) -> Color32 {
    let p = &theme.palette;
    match class {
        TokenClass::Plain | TokenClass::Ident => p.syn_ident,
        TokenClass::Keyword => p.syn_keyword,
        TokenClass::Type => p.syn_type,
        TokenClass::Function => p.syn_function,
        TokenClass::Attribute => p.syn_attribute,
        TokenClass::String => p.syn_string,
        TokenClass::Number => p.syn_number,
        TokenClass::Comment => p.syn_comment,
        TokenClass::Punct => p.syn_punct,
    }
}

pub fn level_color(theme: &Theme, level: DiagLevel) -> Color32 {
    match level {
        DiagLevel::Error => theme.palette.error,
        DiagLevel::Warning => theme.palette.warning,
        DiagLevel::Note => theme.palette.info,
    }
}

fn floor_boundary(text: &str, mut i: usize) -> usize {
    i = i.min(text.len());
    while !text.is_char_boundary(i) {
        i -= 1;
    }
    i
}

/// Diagnostic ranges clamped to char boundaries and at least one character
/// wide (a zero-width error at the end marks the last character).
pub fn normalized_ranges(text: &str, diags: &[CodeDiagnostic]) -> Vec<(Range<usize>, DiagLevel)> {
    diags
        .iter()
        .filter_map(|d| {
            let mut s = floor_boundary(text, d.range.start);
            let mut e = floor_boundary(text, d.range.end.max(d.range.start));
            if s == e {
                if let Some(c) = text[e..].chars().next().filter(|c| *c != '\n') {
                    e += c.len_utf8();
                } else if let Some(c) = text[..s].chars().next_back() {
                    s -= c.len_utf8();
                } else {
                    return None;
                }
            }
            Some((s..e, d.level))
        })
        .collect()
}

/// A highlighted layout job; diagnostic ranges are underlined in their
/// level's colour.
pub fn layout_job(text: &str, theme: &Theme, font: FontId, diags: &[CodeDiagnostic]) -> LayoutJob {
    let marks = normalized_ranges(text, diags);
    let mut job = LayoutJob::default();
    for (range, class) in classify(text) {
        let mut cuts = vec![range.start, range.end];
        for (r, _) in &marks {
            for b in [r.start, r.end] {
                if b > range.start && b < range.end {
                    cuts.push(b);
                }
            }
        }
        cuts.sort_unstable();
        cuts.dedup();
        for w in cuts.windows(2) {
            let (s, e) = (w[0], w[1]);
            let level = marks
                .iter()
                .filter(|(r, _)| r.start < e && s < r.end)
                .map(|(_, l)| *l)
                .max();
            let mut format = TextFormat {
                font_id: font.clone(),
                color: class_color(theme, class),
                italics: class == TokenClass::Comment,
                ..TextFormat::default()
            };
            if let Some(level) = level {
                let c = level_color(theme, level);
                format.underline = Stroke::new(1.5, c);
                format.background = c.gamma_multiply(0.12);
            }
            job.append(&text[s..e], 0.0, format);
        }
    }
    job
}

#[cfg(test)]
mod tests {
    use super::*;

    fn classes_of(text: &str) -> Vec<(&str, TokenClass)> {
        classify(text)
            .into_iter()
            .filter(|(_, c)| *c != TokenClass::Plain)
            .map(|(r, c)| (&text[r], c))
            .collect()
    }

    fn covers(text: &str) {
        let parts = classify(text);
        let mut pos = 0;
        for (r, _) in &parts {
            assert_eq!(r.start, pos, "gap in {text:?}: {parts:?}");
            assert!(r.end > r.start);
            pos = r.end;
        }
        assert_eq!(pos, text.len(), "{text:?}");
    }

    #[test]
    fn classify_marks_keywords_strings_comments_numbers() {
        let text = "focus a { time = 35 // x\n name: \"Hi\" }";
        covers(text);
        let c = classes_of(text);
        assert!(c.contains(&("focus", TokenClass::Keyword)), "{c:?}");
        assert!(c.contains(&("35", TokenClass::Number)), "{c:?}");
        assert!(c.contains(&("// x", TokenClass::Comment)), "{c:?}");
        assert!(c.contains(&("\"Hi\"", TokenClass::String)), "{c:?}");
        assert!(c.contains(&("a", TokenClass::Ident)), "{c:?}");
        assert!(c.contains(&("time", TokenClass::Ident)), "{c:?}");
        let c = classes_of("let x = 1\nreward { y = 2 }");
        assert!(c.contains(&("let", TokenClass::Keyword)), "{c:?}");
        assert!(c.contains(&("reward", TokenClass::Keyword)), "{c:?}");
        assert!(c.contains(&("y", TokenClass::Ident)), "{c:?}");
    }

    #[test]
    fn classify_covers_every_byte_of_broken_code() {
        for text in [
            "",
            "\"unterminated",
            "}}} {{ ((",
            "paradox {",
            "focus é { x = \"ü",
            "/* open comment",
            "\u{feff}focus a {}",
            "@",
            "x = 1.5.5 %%",
        ] {
            covers(text);
        }
    }

    #[test]
    fn identifier_before_paren_is_function() {
        let c = classes_of("add_stability(0.1)");
        assert_eq!(c[0], ("add_stability", TokenClass::Function));
        assert!(c.contains(&("0.1", TokenClass::Number)));
    }

    #[test]
    fn ident_after_at_is_attribute() {
        let c = classes_of("@layout(below: a) focus B {}");
        assert_eq!(c[0], ("@layout", TokenClass::Attribute));
        assert!(c.contains(&("B", TokenClass::Type)));
    }

    #[test]
    fn diagnostics_underline_their_range() {
        let theme = Theme::get(crate::ThemeKind::Wartime);
        let text = "x = foo";
        let job = layout_job(
            text,
            &theme,
            FontId::monospace(12.0),
            &[CodeDiagnostic::error(4..7, "unknown")],
        );
        let underlined: String = job
            .sections
            .iter()
            .filter(|s| s.format.underline.width > 0.0)
            .map(|s| &job.text[s.byte_range.start.0..s.byte_range.end.0])
            .collect();
        assert_eq!(underlined, "foo");
        // Zero-width at the end marks the last character.
        let r = normalized_ranges(text, &[CodeDiagnostic::error(7..7, "x")]);
        assert_eq!(r[0].0, 6..7);
    }
}
