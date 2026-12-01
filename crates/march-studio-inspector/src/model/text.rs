//! Small text helpers shared by the model: indentation, comments, parens.

use march_diagnostics::{FileId, Span};
use march_syntax::lexer::{TokenKind, lex};

/// Column (bytes since the line start) of `offset`.
pub fn column(text: &str, offset: usize) -> usize {
    offset - text[..offset].rfind('\n').map_or(0, |i| i + 1)
}

/// Leading spaces/tabs of the line containing `offset`.
pub fn line_indent(text: &str, offset: usize) -> &str {
    let start = text[..offset].rfind('\n').map_or(0, |i| i + 1);
    let rest = &text[start..];
    &rest[..rest.len() - rest.trim_start_matches([' ', '\t']).len()]
}

/// Removes up to `n` leading spaces from every line but the first.
pub fn dedent(s: &str, n: usize) -> String {
    let mut out = String::with_capacity(s.len());
    for (i, line) in s.split('\n').enumerate() {
        if i > 0 {
            out.push('\n');
            let strip = line.len() - line.trim_start_matches(' ').len();
            out.push_str(&line[strip.min(n)..]);
        } else {
            out.push_str(line);
        }
    }
    out
}

/// Prefixes every non-empty line with `prefix`.
pub fn indent_all(s: &str, prefix: &str) -> String {
    s.split('\n')
        .map(|l| {
            if l.is_empty() {
                String::new()
            } else {
                format!("{prefix}{l}")
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Prefixes every non-empty line but the first with `prefix`.
pub fn indent_rest(s: &str, prefix: &str) -> String {
    let mut lines = s.split('\n');
    let mut out = lines.next().unwrap_or_default().to_owned();
    for l in lines {
        out.push('\n');
        if !l.is_empty() {
            out.push_str(prefix);
        }
        out.push_str(l);
    }
    out
}

/// Spans of every comment in `text` (sorted).
pub fn comments(text: &str) -> Vec<Span> {
    let (toks, _) = lex(FileId(0), text);
    toks.into_iter()
        .filter(|t| matches!(t.kind, TokenKind::LineComment | TokenKind::BlockComment))
        .map(|t| t.span)
        .collect()
}

/// Number of line breaks in `s`.
pub fn newlines(s: &str) -> usize {
    s.bytes().filter(|&b| b == b'\n').count()
}

/// `true` when `s` is one parenthesised expression: `(…)` whose first `(`
/// closes at the very end.
pub fn is_wrapped(s: &str) -> bool {
    let (toks, diags) = lex(FileId(0), s);
    if !diags.is_empty() {
        return false;
    }
    let toks: Vec<_> = toks
        .into_iter()
        .filter(|t| !t.kind.is_trivia() && t.kind != TokenKind::Eof)
        .collect();
    if toks.first().map(|t| &t.kind) != Some(&TokenKind::LParen) {
        return false;
    }
    let mut depth = 0i32;
    for (i, t) in toks.iter().enumerate() {
        match t.kind {
            TokenKind::LParen => depth += 1,
            TokenKind::RParen => {
                depth -= 1;
                if depth == 0 {
                    return i == toks.len() - 1;
                }
            }
            _ => {}
        }
    }
    false
}

/// A string literal's text for display: quotes removed, simple escapes
/// resolved. `None` if `s` is not a plain string literal.
pub fn unquote(s: &str) -> Option<String> {
    let inner = s.strip_prefix('"')?.strip_suffix('"')?;
    if inner.contains("${") {
        return None;
    }
    let mut out = String::new();
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next()? {
                'n' => out.push('\n'),
                't' => out.push('\t'),
                c => out.push(c),
            }
        } else if c == '"' {
            return None;
        } else {
            out.push(c);
        }
    }
    Some(out)
}

/// A MARCH string literal for `s`.
pub fn quote(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '$' => out.push_str("\\$"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wrapped_parens() {
        assert!(is_wrapped("(a || b)"));
        assert!(!is_wrapped("(a) || (b)"));
        assert!(!is_wrapped("a || b"));
        assert!(is_wrapped("((a) || b)"));
    }

    #[test]
    fn quoting() {
        assert_eq!(unquote("\"A \\\"b\\\"\"").unwrap(), "A \"b\"");
        assert_eq!(unquote(&quote("x\"y\\z")).unwrap(), "x\"y\\z");
    }
}
