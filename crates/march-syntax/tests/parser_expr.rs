mod common;
use common::*;

#[test]
fn precedence_levels() {
    assert_eq!(
        ex("a || b && c == d + e * f"),
        "(|| a (&& b (== c (+ d (* e f)))))"
    );
}

#[test]
fn left_associative() {
    assert_eq!(ex("a - b - c"), "(- (- a b) c)");
    assert_eq!(ex("a / b * c"), "(* (/ a b) c)");
}

#[test]
fn parentheses_group() {
    assert_eq!(ex("(a || b) && c"), "(&& (|| a b) c)");
}

#[test]
fn chained_comparison_is_e0102() {
    assert_eq!(codes("const X = a < b < c"), vec!["E0102"]);
}

#[test]
fn unary_operators() {
    assert_eq!(ex("!a && -b"), "(&& (! a) (neg b))");
    assert_eq!(ex("!this.isReady()"), "(! (call (. this isReady)))");
}

/// `+50%` as the game and Studio show modifier values: a leading `+` on a
/// number literal is the literal itself; on anything else it stays an error.
#[test]
fn plus_before_a_number_literal_is_the_literal() {
    assert_eq!(ex("+50%"), "pct:500");
    assert_eq!(ex("+5"), "5");
    assert_eq!(ex("+1.5"), "dec:1500");
    assert_eq!(ex("[+5%, -5%]"), "[pct:50 (neg pct:50)]");
    assert_eq!(ex("a + +5"), "(+ a 5)");
    assert_eq!(codes("const X = +a"), vec!["E0102"]);
}

#[test]
fn literals() {
    assert_eq!(
        ex("[1, 1.5, 5%, true, false]"),
        "[1 dec:1500 pct:50 true false]"
    );
    assert_eq!(ex("\"Liège\""), "\"Liège\"");
}

#[test]
fn durations() {
    assert_eq!(ex("70 days"), "(Days 70)");
    assert_eq!(ex("1 year"), "(Years 1)");
    assert_eq!(ex("2 weeks + 1 month"), "(+ (Weeks 2) (Months 1))");
    assert_eq!(ex("-70 days"), "(neg (Days 70))");
    assert_eq!(ex("tier * 35 days"), "(* tier (Days 35))");
    assert_eq!(ex("cost(3) days"), "(Days (call cost 3))");
}

#[test]
fn unit_word_alone_is_identifier() {
    assert_eq!(ex("days"), "days");
    assert_eq!(ex("[days]"), "[days]");
}

#[test]
fn paths_fields_calls_index() {
    assert_eq!(ex("a.b.c"), "a.b.c");
    assert_eq!(ex("a.b(1).c"), "(. (call a.b 1) c)");
    assert_eq!(ex("this.x"), "(. this x)");
    assert_eq!(ex("xs[0]"), "([] xs 0)");
    assert_eq!(
        ex("fire(Crisis, delay: 30 days)"),
        "(call fire Crisis delay:(Days 30))"
    );
    assert_eq!(ex("State(6)"), "(call State 6)");
}

#[test]
fn trailing_comma_in_args_and_lists() {
    assert_eq!(ex("f(a, b,)"), "(call f a b)");
    assert_eq!(ex("[a,\n b,\n]"), "[a b]");
}

#[test]
fn string_interpolation() {
    assert_eq!(
        ex("\"In ${state.name}, ${n + 1}!\""),
        "\"In ${state.name}, ${(+ n 1)}!\""
    );
}

#[test]
fn interpolation_spans_are_file_offsets() {
    let f = parse_ok("const X = \"a${bc}\"");
    let march_syntax::ast::ItemKind::Const(c) = &f.items[0].kind else {
        panic!()
    };
    let march_syntax::ast::ExprKind::Str(s) = &c.value.kind else {
        panic!()
    };
    let march_syntax::ast::StrPart::Interp(e) = &s.parts[1] else {
        panic!()
    };
    assert_eq!((e.span.start, e.span.end), (14, 16));
}

#[test]
fn raw_block_in_condition() {
    assert_eq!(
        stmts("if (paradox { has_dlc = \"X\" }) { a() }"),
        vec![r#"if raw" has_dlc = \"X\" " {(call a)}"#]
    );
}

#[test]
fn raw_block_interpolation_parsed() {
    let f = parse_ok("effect f() {\n paradox { x = ${n * 2} }\n}");
    let march_syntax::ast::ItemKind::Function(func) = &f.items[0].kind else {
        panic!()
    };
    let march_syntax::ast::StmtKind::Raw(r) = &func.body.stmts[0].kind else {
        panic!()
    };
    assert_eq!(r.text, " x =  ");
    assert_eq!(r.interpolations.len(), 1);
    assert_eq!(r.interpolations[0].0, 5);
    assert_eq!(expr(&r.interpolations[0].1), "(* n 2)");
}

// --- statements -----------------------------------------------------------

#[test]
fn assignment_operators() {
    assert_eq!(
        stmts("a = 1\na += 1\na -= 1\na *= 2\na /= 2\nBEL.stability += 5%"),
        vec![
            "a Assign 1",
            "a AddAssign 1",
            "a SubAssign 1",
            "a MulAssign 2",
            "a DivAssign 2",
            "BEL.stability AddAssign pct:50"
        ]
    );
}

#[test]
fn let_var_return() {
    assert_eq!(
        stmts("let a = 1\nvar b: Int = 2\nreturn a\nreturn"),
        vec!["let a = 1", "var b:Int = 2", "return a", "return"]
    );
}

#[test]
fn return_without_value_before_brace() {
    assert_eq!(stmts("if (a) { return }"), vec!["if a {return}"]);
}

#[test]
fn generic_type_directly_followed_by_equals() {
    assert_eq!(
        stmts("let xs: List<Int>= []"),
        vec!["let xs:List<Int> = []"]
    );
}

#[test]
fn if_else_chain() {
    assert_eq!(
        stmts("if (a) {\n x()\n} else if (b) {\n y()\n}\nelse {\n z()\n}"),
        vec!["if a {(call x)} b {(call y)} else {(call z)}"]
    );
}

#[test]
fn for_with_filter_and_while() {
    assert_eq!(
        stmts("for (s in ownedStates where (s.isCoastal)) { s.x += 1 }\nwhile (i < 3) { i += 1 }"),
        vec![
            "for s in ownedStates where s.isCoastal {s.x AddAssign 1}",
            "while (< i 3) {i AddAssign 1}"
        ]
    );
}

#[test]
fn generic_list_type() {
    assert_eq!(
        stmts("let xs: List<List<Focus>> = []"),
        vec!["let xs:List<List<Focus>> = []"]
    );
}

// --- statement separation (contract 1 §2.8) -------------------------------

#[test]
fn separation_operator_at_line_end_continues() {
    assert_eq!(stmts("a = b +\n c"), vec!["a Assign (+ b c)"]);
    assert_eq!(stmts("a =\n c"), vec!["a Assign c"]);
}

#[test]
fn separation_and_or_dot_at_line_start_continue() {
    assert_eq!(
        stmts("let a = b\n && c\n || d"),
        vec!["let a = (|| (&& b c) d)"]
    );
    assert_eq!(stmts("x\n .y()"), vec!["(call x.y)"]);
    assert_eq!(stmts("f(x)\n .y()"), vec!["(call (. (call f x) y))"]);
}

#[test]
fn separation_minus_at_line_start_starts_new_statement() {
    assert_eq!(stmts("a = b\n-c"), vec!["a Assign b", "(neg c)"]);
}

#[test]
fn separation_call_paren_on_next_line_is_new_statement() {
    assert_eq!(stmts("a = b\n(c)"), vec!["a Assign b", "c"]);
}

#[test]
fn separation_inside_parens_ignores_newlines() {
    assert_eq!(stmts("f(a,\n b\n - c\n)"), vec!["(call f a (- b c))"]);
    assert_eq!(stmts("let a = (b\n + c)"), vec!["let a = (+ b c)"]);
}

#[test]
fn separation_semicolon_and_brace() {
    assert_eq!(
        stmts("a += 1; b += 1"),
        vec!["a AddAssign 1", "b AddAssign 1"]
    );
    assert_eq!(stmts("if (x) { a += 1 }"), vec!["if x {a AddAssign 1}"]);
}

#[test]
fn separation_unit_on_next_line_is_not_a_unit() {
    assert_eq!(stmts("a = 70\ndays()"), vec!["a Assign 70", "(call days)"]);
}

#[test]
fn two_statements_on_one_line_is_e0103() {
    assert_eq!(
        codes("effect f() {\n politicalPower += 1 stability += 1%\n}"),
        vec!["E0103"]
    );
}

#[test]
fn e0103_still_parses_both_statements() {
    let (f, _) = parse("effect f() {\n a += 1 b += 1\n}");
    let march_syntax::ast::ItemKind::Function(func) = &f.items[0].kind else {
        panic!()
    };
    assert_eq!(func.body.stmts.len(), 2);
}

#[test]
fn statement_after_block_on_same_line_is_e0103() {
    assert_eq!(codes("effect f() {\n if (a) { b() } c()\n}"), vec!["E0103"]);
}

#[test]
fn decl_statement_in_comptime() {
    assert_eq!(
        stmts("comptime {\n for (s in states) {\n focus \"D_${s.name}\" { name = \"x\" }\n }\n}"),
        vec!["comptime {for s in states {decl focus \"D_${s.name}\" {field name = \"x\"}}}"]
    );
}

#[test]
fn stmt_level_cond_group_and_attributes() {
    assert_eq!(
        stmts("@if(debug) { a += 1 }\n@debugOnly\nb += 1"),
        vec!["@if debug {a AddAssign 1}", "@debugOnly() b AddAssign 1"]
    );
}

#[test]
fn spans_are_byte_offsets() {
    let f = parse_ok("const X = (a + b)");
    let march_syntax::ast::ItemKind::Const(c) = &f.items[0].kind else {
        panic!()
    };
    assert_eq!((c.value.span.start, c.value.span.end), (10, 17));
    assert_eq!((f.items[0].span.start, f.items[0].span.end), (0, 17));
}
