//! Recursive-descent parser (contract 1). Never fails: syntax errors become
//! diagnostics and the parser skips to the next statement/item boundary.

mod decl;
mod expr;
mod item;
mod stmt;

use std::collections::HashMap;

use march_diagnostics::{Diagnostic, FileId, Span};

use crate::ast::{Attribute, Ident, SourceFile, StrLit, StrPart};
use crate::lexer::{self, StrSeg, Token, TokenKind};

type PResult<T> = Result<T, ()>;

/// Deepest nesting of expressions, statements, declaration bodies and items
/// the parser accepts (E0109). Real code stays far below; the limit keeps
/// every recursive stage (parser, checker, formatter, `Drop`) within small
/// thread stacks, so pathological input cannot abort the language server.
pub const MAX_NESTING: u32 = 100;

/// `@if(cond) {` seen: the condition and the offset of the `@`.
type GroupStart = (crate::ast::Expr, u32);

/// Attribute names known to the compiler (contract 1 §4).
const KNOWN_ATTRIBUTES: &[&str] = &[
    "id",
    "layout",
    "renamedFrom",
    "deprecated",
    "allow",
    "debugOnly",
    "inline",
    "scriptedEffect",
    "if",
    "file",
];

/// Everything the formatter needs besides the tree.
pub(crate) struct Parsed {
    pub file: SourceFile,
    pub diags: Vec<Diagnostic>,
    /// Spans of all comments (line, block and doc), in source order.
    pub comments: Vec<Span>,
    /// Span of every parenthesised expression (incl. the parens) → span of
    /// the expression inside them.
    pub parens: HashMap<(u32, u32), (u32, u32)>,
    /// Offset of each `}` → offset of its matching `{`.
    pub brace_open: HashMap<u32, u32>,
}

/// Parse a whole file. Always returns a tree.
pub fn parse(file: FileId, text: &str) -> (SourceFile, Vec<Diagnostic>) {
    let p = parse_full(file, text);
    (p.file, p.diags)
}

pub(crate) fn parse_full(file: FileId, text: &str) -> Parsed {
    let (tokens, mut diags) = lexer::lex(file, text);
    let mut comments = Vec::new();
    let mut docs = Vec::new();
    let mut brace_open = HashMap::new();
    let mut stack = Vec::new();
    let mut toks = Vec::with_capacity(tokens.len());
    for t in tokens {
        match &t.kind {
            TokenKind::LineComment | TokenKind::BlockComment => comments.push(t.span),
            TokenKind::DocComment(s) => {
                comments.push(t.span);
                docs.push((t.span, s.clone()));
            }
            _ => {
                match t.kind {
                    TokenKind::LBrace => stack.push(t.span.start),
                    TokenKind::RBrace => {
                        if let Some(open) = stack.pop() {
                            brace_open.insert(t.span.start, open);
                        }
                    }
                    _ => {}
                }
                toks.push(t);
            }
        }
    }
    let mut p = Parser::new(text, file, toks);
    p.docs = docs;
    let items = p.item_list(true);
    diags.append(&mut p.diags);
    Parsed {
        file: SourceFile {
            items,
            span: Span::new(file, 0, text.len() as u32),
        },
        diags,
        comments,
        parens: p.parens,
        brace_open,
    }
}

pub(crate) struct Parser<'a> {
    src: &'a str,
    file: FileId,
    toks: Vec<Token>,
    pos: usize,
    diags: Vec<Diagnostic>,
    /// > 0 inside `( )` / `[ ]`: newlines do not end anything.
    nl_ignore: u32,
    parens: HashMap<(u32, u32), (u32, u32)>,
    docs: Vec<(Span, String)>,
    doc_idx: usize,
    /// Current nesting depth ([`MAX_NESTING`]).
    depth: u32,
    /// E0109 was reported: the rest of the file is skipped silently.
    too_deep: bool,
}

impl<'a> Parser<'a> {
    fn new(src: &'a str, file: FileId, toks: Vec<Token>) -> Self {
        Parser {
            src,
            file,
            toks,
            pos: 0,
            diags: Vec::new(),
            nl_ignore: 0,
            parens: HashMap::new(),
            docs: Vec::new(),
            doc_idx: 0,
            depth: 0,
            too_deep: false,
        }
    }

    // --- cursor ------------------------------------------------------------

    fn nth(&self, n: usize) -> &Token {
        let i = (self.pos + n).min(self.toks.len() - 1);
        &self.toks[i]
    }

    fn tok(&self) -> &Token {
        self.nth(0)
    }

    fn peek(&self) -> &TokenKind {
        &self.tok().kind
    }

    fn at(&self, k: &TokenKind) -> bool {
        self.peek() == k
    }

    /// The current token starts a new line (and newlines matter here).
    fn nl_before(&self) -> bool {
        self.nl_ignore == 0 && self.tok().newline_before
    }

    /// Token `n` ahead is on the same line as the token before it.
    fn same_line(&self, n: usize) -> bool {
        self.nl_ignore > 0 || !self.nth(n).newline_before
    }

    fn bump(&mut self) -> Token {
        let t = self.tok().clone();
        if self.pos < self.toks.len() - 1 {
            self.pos += 1;
        }
        t
    }

    fn eat(&mut self, k: &TokenKind) -> bool {
        if self.at(k) {
            self.bump();
            true
        } else {
            false
        }
    }

    fn start(&self) -> u32 {
        self.tok().span.start
    }

    /// End offset of the last consumed token.
    fn prev_end(&self) -> u32 {
        if self.pos == 0 {
            self.tok().span.start
        } else {
            self.toks[self.pos - 1].span.end
        }
    }

    fn span_from(&self, start: u32) -> Span {
        Span::new(self.file, start, self.prev_end().max(start))
    }

    fn is_word(&self, w: &str) -> bool {
        matches!(self.peek(), TokenKind::Ident(s) if s == w)
    }

    // --- errors ------------------------------------------------------------

    fn error_here(&mut self, msg: impl Into<String>) {
        if self.too_deep {
            return;
        }
        let span = self.tok().span;
        let mut d = Diagnostic::error("E0102", msg, span);
        if let Some(h) = self.paradox_operator_help() {
            d = d.with_help(h);
        }
        self.diags.push(d);
    }

    /// Help for Paradox's `AND`/`OR`/`NOT` written where MARCH expects
    /// an operator.
    fn paradox_operator_help(&self) -> Option<&'static str> {
        match self.peek() {
            TokenKind::Ident(w) if w == "AND" => {
                Some("MARCH writes Paradox's `AND` as `&&`: `a && b`")
            }
            TokenKind::Ident(w) if w == "OR" => {
                Some("MARCH writes Paradox's `OR` as `||`: `a || b`")
            }
            TokenKind::Ident(w) if w == "NOT" => Some("MARCH writes Paradox's `NOT` as `!`: `!a`"),
            _ => None,
        }
    }

    /// Runs `f` one nesting level deeper. Past [`MAX_NESTING`]: E0109 once,
    /// then the parser jumps to the end of the file and everything unwinds.
    fn nested<T>(&mut self, f: impl FnOnce(&mut Self) -> PResult<T>) -> PResult<T> {
        if self.depth >= MAX_NESTING {
            if !self.too_deep {
                self.too_deep = true;
                let span = self.tok().span;
                self.diags.push(
                    Diagnostic::error(
                        "E0109",
                        format!("code is nested too deeply (more than {MAX_NESTING} levels)"),
                        span,
                    )
                    .with_help("split it up with functions or variables"),
                );
            }
            self.pos = self.toks.len() - 1;
            return Err(());
        }
        self.depth += 1;
        let out = f(self);
        self.depth -= 1;
        out
    }

    fn expected(&mut self, what: &str) {
        let found = self.peek().describe();
        self.error_here(format!("expected {what}, found {found}"));
    }

    fn expect(&mut self, k: TokenKind) -> PResult<Span> {
        if self.at(&k) {
            Ok(self.bump().span)
        } else {
            self.expected(&format!("`{}`", k.punct_str()));
            Err(())
        }
    }

    fn ident(&mut self) -> PResult<Ident> {
        match self.peek().clone() {
            TokenKind::Ident(text) => {
                let span = self.bump().span;
                Ok(Ident { text, span })
            }
            _ => {
                self.expected("an identifier");
                Err(())
            }
        }
    }

    /// An identifier or a keyword used as a name (attribute names, extern kinds).
    fn word(&mut self) -> PResult<Ident> {
        match self.peek().clone() {
            TokenKind::Kw(k) => {
                let span = self.bump().span;
                Ok(Ident {
                    text: k.as_str().to_owned(),
                    span,
                })
            }
            _ => self.ident(),
        }
    }

    fn expect_word(&mut self, w: &str) -> PResult<()> {
        if self.is_word(w) {
            self.bump();
            Ok(())
        } else {
            self.expected(&format!("`{w}`"));
            Err(())
        }
    }

    /// Run `f` with newlines ignored (inside `( )` / `[ ]`).
    fn in_parens<T>(&mut self, f: impl FnOnce(&mut Self) -> PResult<T>) -> PResult<T> {
        self.nl_ignore += 1;
        let r = f(self);
        self.nl_ignore -= 1;
        r
    }

    // --- lists and recovery ------------------------------------------------

    /// Parse `one` repeatedly until `}` or end of file, enforcing statement
    /// separation (§2.8) and recovering from errors.
    fn list<T>(&mut self, mut one: impl FnMut(&mut Self) -> PResult<T>) -> Vec<T> {
        let mut out = Vec::new();
        loop {
            while self.eat(&TokenKind::Semi) {}
            if matches!(self.peek(), TokenKind::RBrace | TokenKind::Eof) {
                break;
            }
            let before = self.pos;
            match one(self) {
                Ok(x) => {
                    out.push(x);
                    self.end_of_stmt();
                }
                Err(()) => self.recover(before),
            }
        }
        out
    }

    fn end_of_stmt(&mut self) {
        match self.peek() {
            TokenKind::Semi | TokenKind::RBrace | TokenKind::Eof => {}
            _ if self.nl_before() => {}
            _ => {
                let span = self.tok().span;
                let help = self
                    .paradox_operator_help()
                    .unwrap_or("put the next statement on its own line, or add `;`");
                self.diags.push(
                    Diagnostic::error(
                        "E0103",
                        "two statements on one line need a `;` or a newline between them",
                        span,
                    )
                    .with_help(help),
                );
            }
        }
    }

    /// Skip to the next statement boundary: a token on a new line, after a
    /// `;`, or before the `}` closing the current block.
    fn recover(&mut self, before: usize) {
        if self.pos == before && !matches!(self.peek(), TokenKind::Eof | TokenKind::RBrace) {
            self.bump();
        }
        self.nl_ignore = 0;
        loop {
            match self.peek() {
                TokenKind::Eof | TokenKind::RBrace => break,
                TokenKind::Semi => {
                    self.bump();
                    break;
                }
                _ if self.tok().newline_before && self.pos > before => break,
                TokenKind::LBrace => self.skip_braces(),
                _ => {
                    self.bump();
                }
            }
        }
    }

    fn skip_braces(&mut self) {
        let mut depth = 0;
        loop {
            match self.peek() {
                TokenKind::Eof => break,
                TokenKind::LBrace => depth += 1,
                TokenKind::RBrace => {
                    depth -= 1;
                    if depth == 0 {
                        self.bump();
                        break;
                    }
                }
                _ => {}
            }
            self.bump();
        }
    }

    /// `{ list }`; returns the items and the span of the braces.
    fn braced<T>(&mut self, one: impl FnMut(&mut Self) -> PResult<T>) -> PResult<(Vec<T>, Span)> {
        let open = self.expect(TokenKind::LBrace)?;
        let saved = self.nl_ignore;
        self.nl_ignore = 0;
        let items = self.list(one);
        self.nl_ignore = saved;
        self.close_brace()?;
        Ok((items, self.span_from(open.start)))
    }

    /// Expect `}`. A missing `}` at end of file is reported but the block is
    /// kept, so unfinished code (as typed in an editor) still has a tree.
    fn close_brace(&mut self) -> PResult<()> {
        if self.at(&TokenKind::Eof) {
            if self.too_deep {
                return Err(());
            }
            self.expected("`}`");
            return Ok(());
        }
        self.expect(TokenKind::RBrace).map(|_| ())
    }

    // --- attributes ----------------------------------------------------------

    /// Attributes before an item/entry/statement. If they end in
    /// `@if(cond) {`, returns the condition and the `@` offset; the caller
    /// parses the group's contents.
    fn attributes(&mut self) -> PResult<(Vec<Attribute>, Option<GroupStart>)> {
        let mut attrs = Vec::new();
        while self.at(&TokenKind::At) {
            let start = self.bump().span.start;
            let name = self.word()?;
            let mut args = Vec::new();
            if self.at(&TokenKind::LParen) && self.same_line(0) {
                args = self.call_args()?;
            }
            if name.text == "if" && self.at(&TokenKind::LBrace) {
                if args.len() != 1 || args[0].name.is_some() {
                    let span = self.span_from(start);
                    self.diags.push(Diagnostic::error(
                        "E0102",
                        "`@if` takes exactly one condition",
                        span,
                    ));
                    return Err(());
                }
                let cond = args.pop().map(|a| a.value).ok_or(())?;
                return Ok((attrs, Some((cond, start))));
            }
            if !KNOWN_ATTRIBUTES.contains(&name.text.as_str()) {
                self.diags.push(Diagnostic::error(
                    "E0106",
                    format!("unknown attribute `@{}`", name.text),
                    name.span,
                ));
            }
            attrs.push(Attribute {
                name,
                args,
                span: self.span_from(start),
            });
        }
        Ok((attrs, None))
    }

    // --- literals ------------------------------------------------------------

    fn str_lit(&mut self) -> PResult<StrLit> {
        match self.peek().clone() {
            TokenKind::Str(segs) => {
                let span = self.bump().span;
                Ok(self.make_str(&segs, span))
            }
            _ => {
                self.expected("a string");
                Err(())
            }
        }
    }

    fn make_str(&mut self, segs: &[StrSeg], span: Span) -> StrLit {
        let mut parts = Vec::new();
        for s in segs {
            match s {
                StrSeg::Text(t) => parts.push(StrPart::Text(t.clone())),
                StrSeg::Interp { start, end } => {
                    if let Some(e) = self.sub_expr(*start, *end) {
                        parts.push(StrPart::Interp(e));
                    }
                }
            }
        }
        StrLit { parts, span }
    }

    /// Parse the expression in `src[start..end]` (an interpolation).
    fn sub_expr(&mut self, start: u32, end: u32) -> Option<crate::ast::Expr> {
        let (toks, mut diags) = lexer::lex_range(self.file, self.src, start as usize, end as usize);
        self.diags.append(&mut diags);
        let toks: Vec<Token> = toks.into_iter().filter(|t| !t.kind.is_trivia()).collect();
        let mut sub = Parser::new(self.src, self.file, toks);
        sub.nl_ignore = 1;
        let r = sub.expr();
        if r.is_ok() && !sub.at(&TokenKind::Eof) {
            sub.expected("`}` after the interpolated expression");
        }
        self.diags.append(&mut sub.diags);
        self.parens.extend(sub.parens);
        r.ok()
    }
}
