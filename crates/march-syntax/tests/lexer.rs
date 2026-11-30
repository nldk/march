use march_diagnostics::{Diagnostic, FileId};
use march_syntax::lexer::{Keyword, StrSeg, Token, TokenKind, lex};

fn toks(src: &str) -> (Vec<Token>, Vec<Diagnostic>) {
    lex(FileId(0), src)
}

/// Kinds without comments and without the final Eof.
fn kinds(src: &str) -> Vec<TokenKind> {
    let (t, d) = toks(src);
    assert!(d.is_empty(), "unexpected diagnostics: {d:?}");
    t.into_iter()
        .map(|t| t.kind)
        .filter(|k| {
            !matches!(
                k,
                TokenKind::LineComment | TokenKind::BlockComment | TokenKind::Eof
            )
        })
        .collect()
}

fn codes(src: &str) -> Vec<&'static str> {
    toks(src).1.iter().map(|d| d.code).collect()
}

#[test]
fn keywords_and_identifiers() {
    assert_eq!(
        kinds("effect event this focusTree"),
        vec![
            TokenKind::Kw(Keyword::Effect),
            TokenKind::Ident("event".into()),
            TokenKind::Kw(Keyword::This),
            TokenKind::Ident("focusTree".into()),
        ]
    );
}

#[test]
fn integers_with_underscores() {
    assert_eq!(
        kinds("1_000 42"),
        vec![TokenKind::Int(1000), TokenKind::Int(42)]
    );
}

#[test]
fn integer_too_large_is_e0108() {
    assert_eq!(codes("99999999999999999999"), vec!["E0108"]);
}

#[test]
fn decimals_in_thousandths() {
    assert_eq!(
        kinds("1.5 0.05 1.5000"),
        vec![
            TokenKind::Decimal(1500),
            TokenKind::Decimal(50),
            TokenKind::Decimal(1500)
        ]
    );
}

#[test]
fn decimal_with_too_many_places_is_e0104() {
    assert_eq!(codes("1.0005"), vec!["E0104"]);
}

#[test]
fn percents_in_thousandths() {
    assert_eq!(
        kinds("5% 12.5% 100%"),
        vec![
            TokenKind::Percent(50),
            TokenKind::Percent(125),
            TokenKind::Percent(1000)
        ]
    );
}

#[test]
fn percent_with_too_many_places_is_e0104() {
    assert_eq!(codes("0.25%"), vec!["E0104"]);
}

#[test]
fn int_followed_by_dot_ident_is_not_decimal() {
    assert_eq!(
        kinds("1.foo"),
        vec![
            TokenKind::Int(1),
            TokenKind::Dot,
            TokenKind::Ident("foo".into())
        ]
    );
}

#[test]
fn operators() {
    use TokenKind::*;
    assert_eq!(
        kinds("= == != < <= > >= + - * / += -= *= /= && || ! -> . , : ; @ ( ) [ ] { }"),
        vec![
            Eq, EqEq, Ne, Lt, Le, Gt, Ge, Plus, Minus, Star, Slash, PlusEq, MinusEq, StarEq,
            SlashEq, AndAnd, OrOr, Bang, Arrow, Dot, Comma, Colon, Semi, At, LParen, RParen,
            LBracket, RBracket, LBrace, RBrace
        ]
    );
}

#[test]
fn string_escapes_resolved() {
    assert_eq!(
        kinds(r#""a\"b\\c\n\t\$""#),
        vec![TokenKind::Str(vec![StrSeg::Text("a\"b\\c\n\t$".into())])]
    );
}

#[test]
fn bad_escape_is_e0105() {
    assert_eq!(codes(r#""a\qb""#), vec!["E0105"]);
}

#[test]
fn newline_in_string_is_e0101() {
    assert_eq!(codes("\"abc\nx"), vec!["E0101"]);
}

#[test]
fn unterminated_string_at_eof_is_e0101() {
    assert_eq!(codes("\"abc"), vec!["E0101"]);
}

#[test]
fn string_interpolation_records_expression_range() {
    let src = r#""In ${state.name}!""#;
    assert_eq!(
        kinds(src),
        vec![TokenKind::Str(vec![
            StrSeg::Text("In ".into()),
            StrSeg::Interp { start: 6, end: 16 },
            StrSeg::Text("!".into()),
        ])]
    );
    assert_eq!(&src[6..16], "state.name");
}

#[test]
fn dollar_without_brace_is_literal() {
    assert_eq!(
        kinds(r#""a $ b \${x}""#),
        vec![TokenKind::Str(vec![StrSeg::Text("a $ b ${x}".into())])]
    );
}

#[test]
fn nested_block_comments() {
    assert_eq!(
        kinds("/* a /* b */ c */ x"),
        vec![TokenKind::Ident("x".into())]
    );
}

#[test]
fn unterminated_block_comment_is_e0101() {
    assert_eq!(codes("/* a /* b */"), vec!["E0101"]);
}

#[test]
fn doc_comment_token() {
    assert_eq!(
        kinds("/// hello\nx"),
        vec![
            TokenKind::DocComment("hello".into()),
            TokenKind::Ident("x".into())
        ]
    );
}

#[test]
fn newline_before_flags() {
    let (t, _) = toks("a b\nc // x\nd /* \n */ e");
    let flags: Vec<(String, bool)> = t
        .iter()
        .filter_map(|t| match &t.kind {
            TokenKind::Ident(s) => Some((s.clone(), t.newline_before)),
            _ => None,
        })
        .collect();
    assert_eq!(
        flags,
        vec![
            ("a".into(), false),
            ("b".into(), false),
            ("c".into(), true),
            ("d".into(), true),
            ("e".into(), true),
        ]
    );
}

#[test]
fn crlf_and_lone_cr_are_newlines() {
    let (t, _) = toks("a\r\nb\rc");
    let nl: Vec<bool> = t.iter().map(|t| t.newline_before).collect();
    assert_eq!(nl, vec![false, true, true, false]);
}

#[test]
fn bom_is_skipped_but_offsets_keep_it() {
    let (t, d) = toks("\u{feff}x");
    assert!(d.is_empty());
    assert_eq!(t[0].kind, TokenKind::Ident("x".into()));
    assert_eq!((t[0].span.start, t[0].span.end), (3, 4));
}

#[test]
fn utf8_offsets() {
    let (t, _) = toks("\"Liège\" x");
    assert_eq!((t[0].span.start, t[0].span.end), (0, 8));
    assert_eq!(t[1].span.start, 9);
}

fn raw(src: &str) -> march_syntax::lexer::RawTok {
    let (t, d) = toks(src);
    assert!(d.is_empty(), "{d:?}");
    match &t[0].kind {
        TokenKind::Raw(r) => r.clone(),
        k => panic!("expected raw, got {k:?}"),
    }
}

#[test]
fn raw_block_is_one_token() {
    let (t, _) = toks("paradox { a = { b = c } } x");
    assert!(matches!(t[0].kind, TokenKind::Raw(_)));
    assert_eq!((t[0].span.start, t[0].span.end), (0, 25));
    assert_eq!(t[1].kind, TokenKind::Ident("x".into()));
    assert_eq!(raw("paradox { a = { b = c } }").text, " a = { b = c } ");
}

#[test]
fn raw_block_braces_in_strings_and_comments_do_not_count() {
    let r = raw("paradox {\n a = \"x}\" # } \"q\n b = \"\\\"}\"\n}");
    assert_eq!(r.text, "\n a = \"x}\" # } \"q\n b = \"\\\"}\"\n");
}

#[test]
fn raw_block_interpolation() {
    let src = "paradox { a = ${n + 1} b = \\${c} }";
    let r = raw(src);
    assert_eq!(r.text, " a =  b = ${c} ");
    assert_eq!(r.interps.len(), 1);
    let (at, s, e) = r.interps[0];
    assert_eq!(at, 4);
    assert_eq!(&src[s as usize..e as usize], "n + 1");
}

#[test]
fn unterminated_raw_block_is_e0101() {
    assert_eq!(codes("paradox {\n a = \"oops}\"\n"), vec!["E0101"]);
}

#[test]
fn paradox_without_brace_is_keyword() {
    assert_eq!(
        kinds("paradox x"),
        vec![
            TokenKind::Kw(Keyword::Paradox),
            TokenKind::Ident("x".into())
        ]
    );
}

#[test]
fn unknown_character_is_e0102() {
    assert_eq!(codes("a ? b"), vec!["E0102"]);
}

#[test]
fn ends_with_eof() {
    let (t, _) = toks("");
    assert_eq!(t.len(), 1);
    assert_eq!(t[0].kind, TokenKind::Eof);
}
