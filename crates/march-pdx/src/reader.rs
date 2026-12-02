//! Tolerant reader for Paradox script and localisation files. Game-agnostic:
//! used by game packs (installed game data) and by the conflict checker
//! (other mods' files).
//!
//! The reader never panics and never stops early: problems are reported as
//! diagnostics and reading continues. All reader diagnostics are errors;
//! callers that read third-party files may downgrade or ignore them.
//!
//! Codes: E1301 unmatched `}`, E1302 unclosed `{`, E1303 unterminated
//! string, E1304 operator without key or value, E1305 malformed
//! localisation line.

use crate::{Fixed, PdxNode, PdxOp, PdxValue};
use march_diagnostics::{Diagnostic, FileId, Span};

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Word(String),
    Str(String),
    Op(PdxOp),
    Open,
    Close,
}

struct Token {
    tok: Tok,
    start: usize,
    end: usize,
}

fn span(file: FileId, start: usize, end: usize) -> Span {
    Span::new(file, start as u32, end as u32)
}

fn is_word_end(c: u8) -> bool {
    c.is_ascii_whitespace() || matches!(c, b'{' | b'}' | b'=' | b'<' | b'>' | b'"' | b'#')
}

fn lex(text: &str, file: FileId, diags: &mut Vec<Diagnostic>) -> Vec<Token> {
    let bytes = text.as_bytes();
    let mut i = if text.starts_with('\u{feff}') { 3 } else { 0 };
    let mut out = Vec::new();
    while i < bytes.len() {
        let c = bytes[i];
        let start = i;
        let next = bytes.get(i + 1).copied();
        let tok = match c {
            _ if c.is_ascii_whitespace() => {
                i += 1;
                continue;
            }
            b'#' => {
                while i < bytes.len() && bytes[i] != b'\n' {
                    i += 1;
                }
                continue;
            }
            b'{' => {
                i += 1;
                Tok::Open
            }
            b'}' => {
                i += 1;
                Tok::Close
            }
            b'<' | b'>' | b'=' => {
                let with_eq = next == Some(b'=');
                i += if with_eq { 2 } else { 1 };
                Tok::Op(match (c, with_eq) {
                    (b'<', false) => PdxOp::Lt,
                    (b'<', true) => PdxOp::Le,
                    (b'>', false) => PdxOp::Gt,
                    (b'>', true) => PdxOp::Ge,
                    _ => PdxOp::Eq,
                })
            }
            b'!' | b'?' if next == Some(b'=') => {
                i += 2;
                Tok::Op(if c == b'!' { PdxOp::Ne } else { PdxOp::Eq })
            }
            b'"' => {
                i += 1;
                let mut s = String::new();
                let mut seg = i;
                let mut terminated = false;
                while i < bytes.len() {
                    match bytes[i] {
                        b'"' => {
                            s.push_str(&text[seg..i]);
                            i += 1;
                            terminated = true;
                            break;
                        }
                        b'\n' | b'\r' => break,
                        b'\\' if matches!(bytes.get(i + 1), Some(b'"') | Some(b'\\')) => {
                            s.push_str(&text[seg..i]);
                            s.push(bytes[i + 1] as char);
                            i += 2;
                            seg = i;
                        }
                        _ => i += 1,
                    }
                }
                if !terminated {
                    s.push_str(&text[seg..i]);
                    diags.push(Diagnostic::error(
                        "E1303",
                        "unterminated string",
                        span(file, start, i),
                    ));
                }
                Tok::Str(s)
            }
            _ => {
                while i < bytes.len() {
                    let b = bytes[i];
                    if is_word_end(b)
                        || (matches!(b, b'!' | b'?')
                            && bytes.get(i + 1) == Some(&b'=')
                            && i > start)
                    {
                        break;
                    }
                    i += 1;
                }
                Tok::Word(text[start..i].to_string())
            }
        };
        out.push(Token { tok, start, end: i });
    }
    out
}

/// `5` → Int, `0.05` → Fixed, everything else (dates, `yes`, `GER`) → Ident.
fn word_value(word: String) -> PdxValue {
    if let Ok(i) = word.parse::<i64>() {
        return PdxValue::Int(i);
    }
    if word.contains('.')
        && let Some(f) = Fixed::parse(&word)
    {
        return PdxValue::Fixed(f);
    }
    PdxValue::Ident(word)
}

enum FrameKind {
    Root,
    Bare,
    Keyed { key: String, op: PdxOp, drop: bool },
}

struct Frame {
    kind: FrameKind,
    open: (usize, usize),
    nodes: Vec<PdxNode>,
}

impl Frame {
    fn into_node(self) -> Option<PdxNode> {
        let value = PdxValue::Block(self.nodes);
        match self.kind {
            FrameKind::Root => None,
            FrameKind::Bare => Some(PdxNode::bare(value)),
            FrameKind::Keyed { drop: true, .. } => None,
            FrameKind::Keyed { key, op, .. } => Some(PdxNode {
                key,
                op,
                value,
                comment: None,
            }),
        }
    }
}

/// Reads Paradox script (`key = value`, `key < value`, blocks, bare lists,
/// quoted strings, `#` comments). A leading BOM and CRLF are accepted.
/// Script constants (`@name = value`) are skipped; `@name` used as a value
/// is kept as an identifier. A tagged block such as `color = rgb { 1 2 3 }`
/// reads as `color = rgb` followed by a bare block (and writes back the same
/// way). Spans are byte offsets into `text`, BOM included.
pub fn read_script(text: &str, file: FileId) -> (Vec<PdxNode>, Vec<Diagnostic>) {
    read(text, file, false)
}

/// [`read_script`] for a file that is written back whole (a patched game
/// file, `march_pdx::patch`): script constants (`@name = value`) are kept as
/// nodes with key `@name`, and a quoted key keeps its quotes (the key is
/// stored quoted and escaped, e.g. `"a b"`), so `write_script` gives them
/// back. Comments and layout are still not kept.
pub fn read_script_verbatim(text: &str, file: FileId) -> (Vec<PdxNode>, Vec<Diagnostic>) {
    read(text, file, true)
}

fn read(text: &str, file: FileId, verbatim: bool) -> (Vec<PdxNode>, Vec<Diagnostic>) {
    let mut diags = Vec::new();
    let tokens = lex(text, file, &mut diags);
    let mut stack = vec![Frame {
        kind: FrameKind::Root,
        open: (0, 0),
        nodes: Vec::new(),
    }];
    let mut i = 0;
    while i < tokens.len() {
        let t = &tokens[i];
        i += 1;
        match &t.tok {
            Tok::Close => {
                if stack.len() > 1 {
                    let frame = stack.pop().expect("len > 1");
                    if let Some(node) = frame.into_node() {
                        stack.last_mut().expect("root").nodes.push(node);
                    }
                } else {
                    diags.push(Diagnostic::error(
                        "E1301",
                        "`}` without a matching `{`",
                        span(file, t.start, t.end),
                    ));
                }
            }
            Tok::Open => stack.push(Frame {
                kind: FrameKind::Bare,
                open: (t.start, t.end),
                nodes: Vec::new(),
            }),
            Tok::Op(op) => diags.push(Diagnostic::error(
                "E1304",
                format!("`{}` without a key", op.as_str()),
                span(file, t.start, t.end),
            )),
            Tok::Word(_) | Tok::Str(_) => {
                let (key, is_word) = match &t.tok {
                    Tok::Word(w) => (w.clone(), true),
                    Tok::Str(s) => (s.clone(), false),
                    _ => unreachable!(),
                };
                let Some(Token {
                    tok: Tok::Op(op),
                    start: op_start,
                    end: op_end,
                }) = tokens.get(i)
                else {
                    let value = if is_word {
                        word_value(key)
                    } else {
                        PdxValue::Str(key)
                    };
                    stack
                        .last_mut()
                        .expect("root")
                        .nodes
                        .push(PdxNode::bare(value));
                    continue;
                };
                let op = *op;
                i += 1;
                let drop = !verbatim && is_word && key.starts_with('@');
                let key = if verbatim && !is_word {
                    crate::quote(&key)
                } else {
                    key
                };
                match tokens.get(i).map(|v| (&v.tok, v.start, v.end)) {
                    Some((Tok::Word(w), _, _)) => {
                        i += 1;
                        if !drop {
                            stack.last_mut().expect("root").nodes.push(PdxNode {
                                key,
                                op,
                                value: word_value(w.clone()),
                                comment: None,
                            });
                        }
                    }
                    Some((Tok::Str(s), _, _)) => {
                        i += 1;
                        if !drop {
                            stack.last_mut().expect("root").nodes.push(PdxNode {
                                key,
                                op,
                                value: PdxValue::Str(s.clone()),
                                comment: None,
                            });
                        }
                    }
                    Some((Tok::Open, start, end)) => {
                        i += 1;
                        stack.push(Frame {
                            kind: FrameKind::Keyed { key, op, drop },
                            open: (start, end),
                            nodes: Vec::new(),
                        });
                    }
                    _ => diags.push(Diagnostic::error(
                        "E1304",
                        format!("`{key} {}` has no value", op.as_str()),
                        span(file, *op_start, *op_end),
                    )),
                }
            }
        }
    }
    while stack.len() > 1 {
        let frame = stack.pop().expect("len > 1");
        diags.push(Diagnostic::error(
            "E1302",
            "`{` is never closed",
            span(file, frame.open.0, frame.open.1),
        ));
        if let Some(node) = frame.into_node() {
            stack.last_mut().expect("root").nodes.push(node);
        }
    }
    let root = stack.pop().expect("root");
    (root.nodes, diags)
}

/// Unescapes `\"`, `\\` and `\n` (the escapes `write_loc` produces).
fn unescape_loc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('"') => out.push('"'),
            Some('\\') => out.push('\\'),
            Some('n') => out.push('\n'),
            Some(other) => {
                out.push('\\');
                out.push(other);
            }
            None => out.push('\\'),
        }
    }
    out
}

/// The quoted text of a localisation value: from the first `"` to the
/// closing `"` that is followed only by whitespace or a `#` comment (inner
/// unescaped quotes are tolerated, as the game does).
fn loc_value(rest: &str) -> Option<&str> {
    let body = rest.strip_prefix('"')?;
    let bytes = body.as_bytes();
    let mut i = 0;
    let mut found = None;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => i += 2,
            b'"' => {
                let after = body[i + 1..].trim_start();
                found = Some(i);
                if after.is_empty() || after.starts_with('#') {
                    return Some(&body[..i]);
                }
                i += 1;
            }
            _ => i += 1,
        }
    }
    found.map(|i| &body[..i])
}

/// Reads a localisation file: optional BOM, `l_<language>:` header, then
/// ` key:0 "text"` (the version number is optional). Returns the language,
/// the entries in file order and diagnostics (E1305 for malformed lines).
pub fn read_loc(
    text: &str,
    file: FileId,
) -> (Option<String>, Vec<(String, String)>, Vec<Diagnostic>) {
    let mut language = None;
    let mut entries = Vec::new();
    let mut diags = Vec::new();
    let mut offset = 0;
    for raw_line in text.split('\n') {
        let line_start = offset;
        offset += raw_line.len() + 1;
        let line = raw_line.strip_prefix('\u{feff}').unwrap_or(raw_line).trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if language.is_none()
            && entries.is_empty()
            && let Some(lang) = line.strip_prefix("l_").and_then(|l| l.strip_suffix(':'))
        {
            language = Some(lang.to_string());
            continue;
        }
        let parsed = line.split_once(':').and_then(|(key, rest)| {
            let key = key.trim();
            let rest = rest
                .trim_start_matches(|c: char| c.is_ascii_digit())
                .trim_start();
            let valid_key = !key.is_empty() && !key.contains(char::is_whitespace);
            valid_key
                .then(|| loc_value(rest))
                .flatten()
                .map(|v| (key.to_string(), unescape_loc(v)))
        });
        match parsed {
            Some(entry) => entries.push(entry),
            None => diags.push(Diagnostic::error(
                "E1305",
                "malformed localisation line (expected `key:0 \"text\"`)",
                span(file, line_start, line_start + raw_line.trim_end().len()),
            )),
        }
    }
    (language, entries, diags)
}
