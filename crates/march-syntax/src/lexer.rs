//! Lexer for MARCH source text (contract 1 §1–§2).
//!
//! Produces every token including comments, each with a `newline_before`
//! flag the parser uses for statement separation (§2.8). A `paradox { … }`
//! raw block is one token. String interpolations are recorded as byte ranges
//! of the source; the parser lexes and parses those ranges itself.

use march_diagnostics::{Diagnostic, FileId, Span};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Keyword {
    Import,
    Pub,
    Let,
    Var,
    Const,
    Effect,
    Trigger,
    Comptime,
    Fn,
    Class,
    Extend,
    Construct,
    Extern,
    Static,
    Assert,
    If,
    Else,
    For,
    In,
    Where,
    While,
    Return,
    True,
    False,
    Paradox,
    This,
}

impl Keyword {
    pub fn lookup(s: &str) -> Option<Keyword> {
        use Keyword::*;
        Some(match s {
            "import" => Import,
            "pub" => Pub,
            "let" => Let,
            "var" => Var,
            "const" => Const,
            "effect" => Effect,
            "trigger" => Trigger,
            "comptime" => Comptime,
            "fn" => Fn,
            "class" => Class,
            "extend" => Extend,
            "construct" => Construct,
            "extern" => Extern,
            "static" => Static,
            "assert" => Assert,
            "if" => If,
            "else" => Else,
            "for" => For,
            "in" => In,
            "where" => Where,
            "while" => While,
            "return" => Return,
            "true" => True,
            "false" => False,
            "paradox" => Paradox,
            "this" => This,
            _ => return None,
        })
    }

    pub fn as_str(self) -> &'static str {
        use Keyword::*;
        match self {
            Import => "import",
            Pub => "pub",
            Let => "let",
            Var => "var",
            Const => "const",
            Effect => "effect",
            Trigger => "trigger",
            Comptime => "comptime",
            Fn => "fn",
            Class => "class",
            Extend => "extend",
            Construct => "construct",
            Extern => "extern",
            Static => "static",
            Assert => "assert",
            If => "if",
            Else => "else",
            For => "for",
            In => "in",
            Where => "where",
            While => "while",
            Return => "return",
            True => "true",
            False => "false",
            Paradox => "paradox",
            This => "this",
        }
    }
}

/// A piece of a string literal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StrSeg {
    /// Text with escapes resolved.
    Text(String),
    /// `${expr}`: byte range of `expr` in the file.
    Interp { start: u32, end: u32 },
}

/// The contents of a `paradox { … }` token.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawTok {
    /// Text between the braces, `${…}` removed and `\${` turned into `${`.
    pub text: String,
    /// `(offset in text, expression start, expression end)`; the expression
    /// range is a byte range of the file.
    pub interps: Vec<(u32, u32, u32)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TokenKind {
    Ident(String),
    Kw(Keyword),
    Int(i64),
    /// Thousandths.
    Decimal(i64),
    /// Thousandths of the fraction (`5%` → 50).
    Percent(i64),
    /// A game date, `1936.1.1`: year, month, day (as written, not checked).
    Date(u32, u32, u32),
    Str(Vec<StrSeg>),
    Raw(RawTok),
    LineComment,
    BlockComment,
    /// `/// text` (text without the slashes and one leading space).
    DocComment(String),
    LParen,
    RParen,
    LBrace,
    RBrace,
    LBracket,
    RBracket,
    Comma,
    Dot,
    Colon,
    Semi,
    At,
    Arrow,
    Eq,
    EqEq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    Plus,
    Minus,
    Star,
    Slash,
    PlusEq,
    MinusEq,
    StarEq,
    SlashEq,
    AndAnd,
    OrOr,
    Bang,
    Eof,
}

impl TokenKind {
    pub fn is_trivia(&self) -> bool {
        matches!(
            self,
            TokenKind::LineComment | TokenKind::BlockComment | TokenKind::DocComment(_)
        )
    }

    /// Short description for error messages.
    pub fn describe(&self) -> String {
        use TokenKind::*;
        match self {
            Ident(s) => format!("identifier `{s}`"),
            Kw(k) => format!("`{}`", k.as_str()),
            Int(_) | Decimal(_) | Percent(_) => "number".into(),
            Date(..) => "date".into(),
            Str(_) => "string".into(),
            Raw(_) => "`paradox { … }` block".into(),
            LineComment | BlockComment | DocComment(_) => "comment".into(),
            Eof => "end of file".into(),
            other => format!("`{}`", other.punct_str()),
        }
    }

    /// Source spelling of punctuation tokens (empty for others).
    pub fn punct_str(&self) -> &'static str {
        use TokenKind::*;
        match self {
            LParen => "(",
            RParen => ")",
            LBrace => "{",
            RBrace => "}",
            LBracket => "[",
            RBracket => "]",
            Comma => ",",
            Dot => ".",
            Colon => ":",
            Semi => ";",
            At => "@",
            Arrow => "->",
            Eq => "=",
            EqEq => "==",
            Ne => "!=",
            Lt => "<",
            Le => "<=",
            Gt => ">",
            Ge => ">=",
            Plus => "+",
            Minus => "-",
            Star => "*",
            Slash => "/",
            PlusEq => "+=",
            MinusEq => "-=",
            StarEq => "*=",
            SlashEq => "/=",
            AndAnd => "&&",
            OrOr => "||",
            Bang => "!",
            _ => "",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Token {
    pub kind: TokenKind,
    pub span: Span,
    /// A newline (or a block comment containing one) separates this token
    /// from the previous non-comment token.
    pub newline_before: bool,
}

/// Lex a whole file. The result always ends with an `Eof` token.
pub fn lex(file: FileId, text: &str) -> (Vec<Token>, Vec<Diagnostic>) {
    let start = if text.starts_with('\u{feff}') { 3 } else { 0 };
    lex_range(file, text, start, text.len())
}

/// Lex `text[start..end]`; spans stay relative to the whole `text`.
pub fn lex_range(
    file: FileId,
    text: &str,
    start: usize,
    end: usize,
) -> (Vec<Token>, Vec<Diagnostic>) {
    let mut lx = Lexer {
        src: text,
        b: text.as_bytes(),
        pos: start,
        end,
        file,
        tokens: Vec::new(),
        diags: Vec::new(),
        newline: false,
    };
    lx.run();
    (lx.tokens, lx.diags)
}

struct Lexer<'a> {
    src: &'a str,
    b: &'a [u8],
    pos: usize,
    end: usize,
    file: FileId,
    tokens: Vec<Token>,
    diags: Vec<Diagnostic>,
    newline: bool,
}

impl Lexer<'_> {
    fn span(&self, start: usize, end: usize) -> Span {
        Span::new(self.file, start as u32, end as u32)
    }

    fn at(&self, i: usize) -> Option<u8> {
        if i < self.end { Some(self.b[i]) } else { None }
    }

    fn push(&mut self, kind: TokenKind, start: usize) {
        let trivia = kind.is_trivia();
        self.tokens.push(Token {
            kind,
            span: self.span(start, self.pos),
            newline_before: self.newline,
        });
        if !trivia {
            self.newline = false;
        }
    }

    fn error(&mut self, code: &'static str, msg: impl Into<String>, start: usize, end: usize) {
        let span = self.span(start, end);
        self.diags.push(Diagnostic::error(code, msg, span));
    }

    fn run(&mut self) {
        while self.pos < self.end {
            let c = self.b[self.pos];
            let start = self.pos;
            match c {
                b' ' | b'\t' => self.pos += 1,
                b'\n' | b'\r' => {
                    self.newline = true;
                    self.pos += 1;
                }
                b'/' if self.at(start + 1) == Some(b'/') => self.line_comment(),
                b'/' if self.at(start + 1) == Some(b'*') => self.block_comment(),
                b'"' => {
                    let segs = self.string();
                    self.push(TokenKind::Str(segs), start);
                }
                b'0'..=b'9' => self.number(),
                b'A'..=b'Z' | b'a'..=b'z' | b'_' => self.word(),
                _ => self.punct(),
            }
        }
        let start = self.end;
        self.pos = self.end;
        self.push(TokenKind::Eof, start);
    }

    fn line_comment(&mut self) {
        let start = self.pos;
        while let Some(c) = self.at(self.pos) {
            if c == b'\n' || c == b'\r' {
                break;
            }
            self.pos += 1;
        }
        let text = &self.src[start..self.pos];
        let kind = if text.starts_with("///") && !text.starts_with("////") {
            let body = &text[3..];
            let body = body.strip_prefix(' ').unwrap_or(body);
            TokenKind::DocComment(body.trim_end().to_owned())
        } else {
            TokenKind::LineComment
        };
        self.push(kind, start);
    }

    fn block_comment(&mut self) {
        let start = self.pos;
        self.pos += 2;
        let mut depth = 1;
        let mut has_newline = false;
        while depth > 0 {
            match self.at(self.pos) {
                None => {
                    self.error("E0101", "unterminated block comment", start, start + 2);
                    break;
                }
                Some(b'/') if self.at(self.pos + 1) == Some(b'*') => {
                    depth += 1;
                    self.pos += 2;
                }
                Some(b'*') if self.at(self.pos + 1) == Some(b'/') => {
                    depth -= 1;
                    self.pos += 2;
                }
                Some(c) => {
                    if c == b'\n' || c == b'\r' {
                        has_newline = true;
                    }
                    self.pos += 1;
                }
            }
        }
        self.push(TokenKind::BlockComment, start);
        if has_newline {
            self.newline = true;
        }
    }

    fn next_char(&self) -> char {
        self.src[self.pos..].chars().next().unwrap_or('\0')
    }

    /// Lex a string literal starting at `"`; returns its segments.
    fn string(&mut self) -> Vec<StrSeg> {
        let start = self.pos;
        self.pos += 1;
        let mut segs = Vec::new();
        let mut text = String::new();
        loop {
            match self.at(self.pos) {
                None | Some(b'\n') | Some(b'\r') => {
                    self.error("E0101", "unterminated string", start, self.pos);
                    break;
                }
                Some(b'"') => {
                    self.pos += 1;
                    break;
                }
                Some(b'\\') => {
                    let esc_start = self.pos;
                    self.pos += 1;
                    match self.at(self.pos) {
                        None | Some(b'\n') | Some(b'\r') => continue,
                        Some(c) => {
                            let ch = self.next_char();
                            self.pos += ch.len_utf8();
                            match c {
                                b'"' => text.push('"'),
                                b'\\' => text.push('\\'),
                                b'n' => text.push('\n'),
                                b't' => text.push('\t'),
                                b'$' => text.push('$'),
                                _ => {
                                    self.error(
                                        "E0105",
                                        format!("invalid escape `\\{ch}`"),
                                        esc_start,
                                        self.pos,
                                    );
                                    text.push('\\');
                                    text.push(ch);
                                }
                            }
                        }
                    }
                }
                Some(b'$') if self.at(self.pos + 1) == Some(b'{') => {
                    let expr_start = self.pos + 2;
                    match skip_interp(self.b, expr_start, self.end, false) {
                        Some(close) => {
                            if !text.is_empty() {
                                segs.push(StrSeg::Text(std::mem::take(&mut text)));
                            }
                            segs.push(StrSeg::Interp {
                                start: expr_start as u32,
                                end: close as u32,
                            });
                            self.pos = close + 1;
                        }
                        None => {
                            // Consume to end of line; the string is unterminated.
                            while let Some(c) = self.at(self.pos) {
                                if c == b'\n' || c == b'\r' {
                                    break;
                                }
                                self.pos += 1;
                            }
                            self.error("E0101", "unterminated string", start, self.pos);
                            break;
                        }
                    }
                }
                Some(_) => {
                    let ch = self.next_char();
                    text.push(ch);
                    self.pos += ch.len_utf8();
                }
            }
        }
        if !text.is_empty() || segs.is_empty() {
            segs.push(StrSeg::Text(text));
        }
        segs
    }

    /// `1936.1.1` at `pos`: (end, year, month, day). Three dot-separated
    /// runs of digits, not followed by another digit, `.` or letter.
    fn date_at(&self, pos: usize) -> Option<(usize, u32, u32, u32)> {
        let mut parts = [0u32; 3];
        let mut p = pos;
        for (i, part) in parts.iter_mut().enumerate() {
            if i > 0 {
                if self.at(p) != Some(b'.') {
                    return None;
                }
                p += 1;
            }
            let digits = p;
            while let Some(c @ b'0'..=b'9') = self.at(p) {
                *part = part.checked_mul(10)?.checked_add(u32::from(c - b'0'))?;
                p += 1;
            }
            if p == digits || p - digits > 5 {
                return None;
            }
        }
        match self.at(p) {
            Some(b'.' | b'0'..=b'9' | b'A'..=b'Z' | b'a'..=b'z' | b'_' | b'%') => None,
            _ => Some((p, parts[0], parts[1], parts[2])),
        }
    }

    fn number(&mut self) {
        let start = self.pos;
        if let Some((end, y, m, d)) = self.date_at(start) {
            self.pos = end;
            self.push(TokenKind::Date(y, m, d), start);
            return;
        }
        let mut mantissa: i128 = 0;
        let mut overflow = false;
        let mut scale: u32 = 0;
        let mut digit =
            |m: &mut i128, d: u8| match m.checked_mul(10).and_then(|v| v.checked_add(d as i128)) {
                Some(v) => *m = v,
                None => overflow = true,
            };
        while let Some(c) = self.at(self.pos) {
            match c {
                b'0'..=b'9' => digit(&mut mantissa, c - b'0'),
                b'_' => {}
                _ => break,
            }
            self.pos += 1;
        }
        let mut is_decimal = false;
        if self.at(self.pos) == Some(b'.') && matches!(self.at(self.pos + 1), Some(b'0'..=b'9')) {
            is_decimal = true;
            self.pos += 1;
            while let Some(c) = self.at(self.pos) {
                match c {
                    b'0'..=b'9' => {
                        digit(&mut mantissa, c - b'0');
                        scale += 1;
                    }
                    b'_' => {}
                    _ => break,
                }
                self.pos += 1;
            }
        }
        let is_percent = self.at(self.pos) == Some(b'%');
        if is_percent {
            self.pos += 1;
        }
        if overflow {
            self.error("E0108", "number literal is too large", start, self.pos);
            self.push(TokenKind::Int(0), start);
            return;
        }
        if !is_decimal && !is_percent {
            match i64::try_from(mantissa) {
                Ok(v) => self.push(TokenKind::Int(v), start),
                Err(_) => {
                    self.error("E0108", "integer literal is too large", start, self.pos);
                    self.push(TokenKind::Int(0), start);
                }
            }
            return;
        }
        // value in thousandths = mantissa * mul / 10^scale
        let mul: i128 = if is_percent { 10 } else { 1000 };
        let value = if scale > 30 {
            None
        } else {
            let div = 10i128.pow(scale);
            mantissa
                .checked_mul(mul)
                .and_then(|n| if n % div == 0 { Some(n / div) } else { None })
        };
        let value = match value {
            Some(v) => v,
            None => {
                self.error(
                    "E0104",
                    "number has more than 3 decimals (Paradox fixed-point precision is 0.001)",
                    start,
                    self.pos,
                );
                0
            }
        };
        let value = match i64::try_from(value) {
            Ok(v) => v,
            Err(_) => {
                self.error("E0108", "number literal is too large", start, self.pos);
                0
            }
        };
        let kind = if is_percent {
            TokenKind::Percent(value)
        } else {
            TokenKind::Decimal(value)
        };
        self.push(kind, start);
    }

    fn word(&mut self) {
        let start = self.pos;
        while let Some(b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'_') = self.at(self.pos) {
            self.pos += 1;
        }
        let w = &self.src[start..self.pos];
        match Keyword::lookup(w) {
            Some(Keyword::Paradox) => {
                // Raw block if the next non-blank character is `{`.
                let mut i = self.pos;
                while let Some(b' ' | b'\t' | b'\n' | b'\r') = self.at(i) {
                    i += 1;
                }
                if self.at(i) == Some(b'{') {
                    self.raw_block(start, i);
                } else {
                    self.push(TokenKind::Kw(Keyword::Paradox), start);
                }
            }
            Some(k) => self.push(TokenKind::Kw(k), start),
            None => self.push(TokenKind::Ident(w.to_owned()), start),
        }
    }

    /// `start` is the `paradox` keyword, `open` the `{`.
    fn raw_block(&mut self, start: usize, open: usize) {
        self.pos = open + 1;
        let mut text = String::new();
        let mut interps = Vec::new();
        let mut depth = 1;
        let mut in_string = false;
        loop {
            let Some(c) = self.at(self.pos) else {
                self.error(
                    "E0101",
                    "unterminated `paradox { … }` block",
                    start,
                    open + 1,
                );
                break;
            };
            if c == b'\\'
                && self.at(self.pos + 1) == Some(b'$')
                && self.at(self.pos + 2) == Some(b'{')
            {
                text.push_str("${");
                self.pos += 3;
                if !in_string {
                    // The literal `{` still pairs with a `}` in the raw text.
                    depth += 1;
                }
                continue;
            }
            if c == b'$' && self.at(self.pos + 1) == Some(b'{') {
                let expr_start = self.pos + 2;
                if let Some(close) = skip_interp(self.b, expr_start, self.end, true) {
                    interps.push((text.len() as u32, expr_start as u32, close as u32));
                    self.pos = close + 1;
                    continue;
                }
                // Unterminated interpolation: treat as text; EOF will report.
            }
            if in_string {
                match c {
                    b'\\' if self.at(self.pos + 1).is_some() => {
                        text.push('\\');
                        self.pos += 1;
                        let ch = self.next_char();
                        text.push(ch);
                        self.pos += ch.len_utf8();
                        continue;
                    }
                    b'"' => in_string = false,
                    _ => {}
                }
            } else {
                match c {
                    b'"' => in_string = true,
                    b'#' => {
                        while let Some(c) = self.at(self.pos) {
                            if c == b'\n' || c == b'\r' {
                                break;
                            }
                            let ch = self.next_char();
                            text.push(ch);
                            self.pos += ch.len_utf8();
                        }
                        continue;
                    }
                    b'{' => depth += 1,
                    b'}' => {
                        depth -= 1;
                        if depth == 0 {
                            self.pos += 1;
                            break;
                        }
                    }
                    _ => {}
                }
            }
            let ch = self.next_char();
            text.push(ch);
            self.pos += ch.len_utf8();
        }
        self.push(TokenKind::Raw(RawTok { text, interps }), start);
    }

    fn punct(&mut self) {
        use TokenKind::*;
        let start = self.pos;
        let c = self.b[self.pos];
        let n = self.at(self.pos + 1);
        let (kind, len) = match (c, n) {
            (b'(', _) => (LParen, 1),
            (b')', _) => (RParen, 1),
            (b'{', _) => (LBrace, 1),
            (b'}', _) => (RBrace, 1),
            (b'[', _) => (LBracket, 1),
            (b']', _) => (RBracket, 1),
            (b',', _) => (Comma, 1),
            (b'.', _) => (Dot, 1),
            (b':', _) => (Colon, 1),
            (b';', _) => (Semi, 1),
            (b'@', _) => (At, 1),
            (b'-', Some(b'>')) => (Arrow, 2),
            (b'=', Some(b'=')) => (EqEq, 2),
            (b'=', _) => (Eq, 1),
            (b'!', Some(b'=')) => (Ne, 2),
            (b'!', _) => (Bang, 1),
            (b'<', Some(b'=')) => (Le, 2),
            (b'<', _) => (Lt, 1),
            (b'>', Some(b'=')) => (Ge, 2),
            (b'>', _) => (Gt, 1),
            (b'+', Some(b'=')) => (PlusEq, 2),
            (b'+', _) => (Plus, 1),
            (b'-', Some(b'=')) => (MinusEq, 2),
            (b'-', _) => (Minus, 1),
            (b'*', Some(b'=')) => (StarEq, 2),
            (b'*', _) => (Star, 1),
            (b'/', Some(b'=')) => (SlashEq, 2),
            (b'/', _) => (Slash, 1),
            (b'&', Some(b'&')) => (AndAnd, 2),
            (b'|', Some(b'|')) => (OrOr, 2),
            _ => {
                let ch = self.next_char();
                self.pos += ch.len_utf8();
                self.error(
                    "E0102",
                    format!("unexpected character `{ch}`"),
                    start,
                    self.pos,
                );
                return;
            }
        };
        self.pos += len;
        self.push(kind, start);
    }
}

/// From just after `${`, find the `}` that closes the interpolation.
/// Nested braces count; MARCH strings inside are skipped. Returns the
/// offset of the closing `}`.
fn skip_interp(b: &[u8], mut i: usize, end: usize, allow_newline: bool) -> Option<usize> {
    let mut depth = 1;
    while i < end {
        match b[i] {
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
            b'"' => {
                i = skip_string(b, i, end)?;
                continue;
            }
            b'\n' | b'\r' if !allow_newline => return None,
            _ => {}
        }
        i += 1;
    }
    None
}

/// From a `"`, return the offset just past the closing `"`.
fn skip_string(b: &[u8], mut i: usize, end: usize) -> Option<usize> {
    i += 1;
    while i < end {
        match b[i] {
            b'"' => return Some(i + 1),
            b'\\' => i += 2,
            b'\n' | b'\r' => return None,
            b'$' if i + 1 < end && b[i + 1] == b'{' => {
                i = skip_interp(b, i + 2, end, false)? + 1;
            }
            _ => i += 1,
        }
    }
    None
}
