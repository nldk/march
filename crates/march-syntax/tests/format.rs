//! `march fmt`: canonical formatting, idempotence, AST preservation.

use std::path::PathBuf;

use march_diagnostics::FileId;
use march_syntax::format;

fn fmt(src: &str) -> String {
    match format(src) {
        Ok(s) => s,
        Err(d) => panic!("format failed for {src:?}: {d:#?}"),
    }
}

/// Assert `src` formats to `expected`, and `expected` is a fixed point.
fn check(src: &str, expected: &str) {
    let out = fmt(src);
    assert_eq!(
        out, expected,
        "\n--- got ---\n{out}\n--- expected ---\n{expected}"
    );
    assert_eq!(
        fmt(expected),
        expected,
        "expected output is not a fixed point"
    );
    assert_same_ast(src, &out);
}

fn strip_spans(v: &mut serde_json::Value) {
    match v {
        serde_json::Value::Object(m) => {
            m.remove("span");
            m.values_mut().for_each(strip_spans);
        }
        serde_json::Value::Array(a) => a.iter_mut().for_each(strip_spans),
        _ => {}
    }
}

fn ast_json(src: &str) -> serde_json::Value {
    let (file, diags) = march_syntax::parse(FileId(0), src);
    assert!(diags.is_empty(), "{diags:#?}");
    let mut v = serde_json::to_value(&file).unwrap();
    strip_spans(&mut v);
    v
}

fn assert_same_ast(a: &str, b: &str) {
    assert_eq!(ast_json(a), ast_json(b), "formatting changed the AST:\n{b}");
}

#[test]
fn canonical_layout() {
    check(
        "event   E for Country BEL{\ntitle=\"x\"\n  desc  = \"y\"; picture = p\n@id(3) option \"OK\" {politicalPower+=1}\n}\n",
        "event E for Country BEL {\n    title = \"x\"\n    desc = \"y\"\n    picture = p\n    @id(3)\n    option \"OK\" { politicalPower += 1 }\n}\n",
    );
}

#[test]
fn extend_of_a_construct_keeps_extend() {
    check(
        "extend   technology infantry_weapons1{cost=0.8\nafter += [t2]}\n\nextend Country {\nvar x: Int\n}\n",
        "extend technology infantry_weapons1 {\n    cost = 0.8\n    after += [t2]\n}\n\nextend Country {\n    var x: Int\n}\n",
    );
    check(
        "construct technology {\nform   extend\nname object Technology\nbody: patch\n}\n",
        "construct technology {\n    form extend\n    name object Technology\n    body: patch\n}\n",
    );
}

#[test]
fn one_line_block_with_two_statements_expands() {
    check(
        "effect f() { a += 1; b += 1 }",
        "effect f() {\n    a += 1\n    b += 1\n}\n",
    );
}

#[test]
fn if_else_chain() {
    check(
        "effect f() {\nif (a) {\nb()\n}\nelse if (c) {\nd()\n} else {\ne()\n}\n}",
        "effect f() {\n    if (a) {\n        b()\n    } else if (c) {\n        d()\n    } else {\n        e()\n    }\n}\n",
    );
}

#[test]
fn empty_blocks() {
    check(
        "effect f() {\n\n}\neffect g() { }",
        "effect f() {}\neffect g() {}\n",
    );
}

#[test]
fn attributes_on_own_lines() {
    check(
        "@inline effect f() {}\n@if(debug) { const A = 1 }",
        "@inline\neffect f() {}\n@if(debug) { const A = 1 }\n",
    );
}

#[test]
fn comments_are_kept() {
    check(
        "// header\n\n\n/// doc\neffect f() {   // after brace\n    a() // trailing\n    // own line\n\n\n    b()\n    /* end */\n}\n// tail\n",
        "// header\n\n/// doc\neffect f() { // after brace\n    a() // trailing\n    // own line\n\n    b()\n    /* end */\n}\n// tail\n",
    );
}

#[test]
fn comments_inside_expressions_move_before_the_statement() {
    check(
        "effect f() {\n    g(a, // c\n      b)\n}\n",
        "effect f() {\n    // c\n    g(a, b)\n}\n",
    );
}

/// A one-line `/* … */` right after a value stays after it (names the map
/// picker writes: `State(6) /* Flanders */`); one-line blocks stay so.
#[test]
fn block_comments_after_values_stay_inline() {
    check(
        "effect f() {\n    transferState(State(6)   /* Flanders */)\n    g(a /* x */, [State(6) /* Flanders */, State(34) /* Wallonia */])\n    if (owns(State(6) /* Flanders */) && x) { give(BEL /* Belgium */) }\n    capital = State(6) /* Flanders */\n}\n",
        "effect f() {\n    transferState(State(6) /* Flanders */)\n    g(a /* x */, [State(6) /* Flanders */, State(34) /* Wallonia */])\n    if (owns(State(6) /* Flanders */) && x) { give(BEL /* Belgium */) }\n    capital = State(6) /* Flanders */\n}\n",
    );
    // Before a value, or spanning lines: moved before the statement.
    check(
        "effect f() {\n    g(/* who */ a)\n    h(a /* one\n    two */)\n}\n",
        "effect f() {\n    /* who */\n    g(a)\n    /* one\n    two */\n    h(a)\n}\n",
    );
}

#[test]
fn comments_between_attributes_and_item() {
    check(
        "@inline\n// why\neffect f() {}\n",
        "// why\n@inline\neffect f() {}\n",
    );
}

#[test]
fn comment_keeps_block_expanded() {
    check(
        "focusTree T for BEL {\n    focus A { reward { x() } } // note\n    focus B {\n        // empty\n    }\n}\n",
        "focusTree T for BEL {\n    focus A { reward { x() } } // note\n    focus B {\n        // empty\n    }\n}\n",
    );
}

#[test]
fn blank_lines_collapse_to_one_and_none_at_block_edges() {
    check(
        "effect f() {\n\n\n    a()\n\n\n\n    b()\n\n}\n\n\n\nconst A = 1",
        "effect f() {\n    a()\n\n    b()\n}\n\nconst A = 1\n",
    );
}

#[test]
fn parentheses_are_kept_once() {
    check(
        "const X = (a && b) || c\nconst Y = ((a))\nconst Z = !(a || b)",
        "const X = (a && b) || c\nconst Y = (a)\nconst Z = !(a || b)\n",
    );
}

#[test]
fn literals_are_verbatim() {
    check(
        "const A = [1_000, 0.050, 5%, \"a\\$b ${x}\", 1 month, 2 years]",
        "const A = [1_000, 0.050, 5%, \"a\\$b ${x}\", 1 month, 2 years]\n",
    );
}

#[test]
fn raw_blocks_are_verbatim() {
    let src = "effect f() {\n        paradox {\n   a = { b = c }  # x }\n        }\n}\n";
    check(
        src,
        "effect f() {\n    paradox {\n   a = { b = c }  # x }\n        }\n}\n",
    );
}

#[test]
fn clause_or_call_spacing_is_kept() {
    check(
        "event E {\n    available (x)\n    fire(y)\n    when  (z)\n}\n",
        "event E {\n    available (x)\n    fire(y)\n    when (z)\n}\n",
    );
}

#[test]
fn header_forms() {
    check(
        "focus  F requires(A&&B)  excludes ( C ){}\nevent E for State(6) {}\nevent G for State State(6) when(x) {}\nchild focus",
        "focus F requires (A && B) excludes (C) {}\nevent E for State(6) {}\nevent G for State State(6) when (x) {}\nchild focus\n",
    );
}

#[test]
fn other_items() {
    let src = "import a.b.{C,D}\npub const K:List<Int>=[1,2]\nextern event KrCrisis=\"kr.1\"\nextern flag f:Country\nstatic assert(K<=3,\"m\")\nclass C(s:State,f:Focus=X):B(s){\ncomptime fn m()->Int{return 1}\nconst Q=1\nfocus Y{}\nB(s)\n}\nextend Country{\nvar r:Percent=0%\n@inline effect m(l:Int){}\n}\nconstruct focus for Country{\nname id prefixed\ndefines Focus\nlayout\nfield time:Days=70 days\nclause requires:refs Focus\nclause a:trigger\nblock reward:effect in Country\nblock m:modifier\nbody:decls\nchild option many\nlower with hook \"focus\"\n}\nconstruct e for scope{lower with comptime fn a.b}\ncomptime{let x=1}\n@file(\"x.txt\")\nparadox { a = b }\n";
    let expected = "import a.b.{C, D}\npub const K: List<Int> = [1, 2]\nextern event KrCrisis = \"kr.1\"\nextern flag f: Country\nstatic assert(K <= 3, \"m\")\nclass C(s: State, f: Focus = X) : B(s) {\n    comptime fn m() -> Int { return 1 }\n    const Q = 1\n    focus Y {}\n    B(s)\n}\nextend Country {\n    var r: Percent = 0%\n    @inline\n    effect m(l: Int) {}\n}\nconstruct focus for Country {\n    name id prefixed\n    defines Focus\n    layout\n    field time: Days = 70 days\n    clause requires: refs Focus\n    clause a: trigger\n    block reward: effect in Country\n    block m: modifier\n    body: decls\n    child option many\n    lower with hook \"focus\"\n}\nconstruct e for scope { lower with comptime fn a.b }\ncomptime { let x = 1 }\n@file(\"x.txt\")\nparadox { a = b }\n";
    check(src, expected);
}

#[test]
fn statements() {
    check(
        "effect f() {\nlet a:Int=1\nvar b=-a*(2+3)\nfor(s in xs where(s.ok)){s.x+=1}\nwhile(i<3){i+=1}\nreturn\n@if(debug){a()}\nfocus \"D_${n}\" {}\ncomptime{x()}\nthis.y -= 2%\nxs[0].z()\n}",
        "effect f() {\n    let a: Int = 1\n    var b = -a * (2 + 3)\n    for (s in xs where (s.ok)) { s.x += 1 }\n    while (i < 3) { i += 1 }\n    return\n    @if(debug) { a() }\n    focus \"D_${n}\" {}\n    comptime { x() }\n    this.y -= 2%\n    xs[0].z()\n}\n",
    );
}

#[test]
fn multi_line_expressions_are_joined() {
    check(
        "const A = a &&\n    b\n    || c\n",
        "const A = a && b || c\n",
    );
}

#[test]
fn crlf_and_bom_are_preserved() {
    check(
        "\u{feff}const A = 1\r\n\r\n\r\nconst B=2\r\n",
        "\u{feff}const A = 1\r\n\r\nconst B = 2\r\n",
    );
}

#[test]
fn empty_file() {
    assert_eq!(fmt(""), "");
    assert_eq!(fmt("\n\n"), "");
    assert_eq!(fmt("// only\n"), "// only\n");
}

#[test]
fn parse_errors_are_returned() {
    let err = format("effect f() {\n a += 1 b += 1\n}").unwrap_err();
    assert_eq!(err[0].code, "E0103");
}

fn corpus() -> Vec<(String, String)> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples");
    let mut out = Vec::new();
    for dir in ["valid", "invalid"] {
        for e in std::fs::read_dir(root.join(dir)).unwrap() {
            let p = e.unwrap().path();
            let src = std::fs::read_to_string(&p).unwrap();
            out.push((p.display().to_string(), src));
        }
    }
    out
}

#[test]
fn corpus_is_idempotent_and_keeps_the_ast() {
    let mut checked = 0;
    for (name, src) in corpus() {
        let Ok(once) = format(&src) else {
            assert!(
                name.contains("invalid"),
                "{name}: valid example failed to format"
            );
            continue;
        };
        let twice = fmt(&once);
        assert_eq!(twice, once, "{name}: not idempotent");
        assert_same_ast(&src, &once);
        checked += 1;
    }
    assert!(checked >= 12);
}

#[test]
fn corpus_comments_survive() {
    for (name, src) in corpus() {
        let Ok(out) = format(&src) else { continue };
        for line in src.lines() {
            if let Some(i) = line.find("//") {
                let comment = line[i..].trim_end();
                assert!(out.contains(comment), "{name}: lost comment {comment:?}");
            }
        }
    }
}

#[test]
fn pub_on_nested_declarations_and_extend_members() {
    check(
        "focusTree T for BEL {\n  pub focus A { name = \"A\" }\n}\nextend Country {\n  pub var x: Int = 0\n  pub effect f() { x += 1 }\n  var y: Int = 0\n}\n",
        "focusTree T for BEL {\n    pub focus A { name = \"A\" }\n}\nextend Country {\n    pub var x: Int = 0\n    pub effect f() { x += 1 }\n    var y: Int = 0\n}\n",
    );
}
