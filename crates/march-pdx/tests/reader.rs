use march_diagnostics::FileId;
use march_pdx::reader::{read_loc, read_script, read_script_verbatim};
use march_pdx::*;

const F: FileId = FileId(0);

fn kv(key: &str, value: PdxValue) -> PdxNode {
    PdxNode::new(key, value)
}

fn ident(s: &str) -> PdxValue {
    PdxValue::Ident(s.into())
}

fn ok(text: &str) -> Vec<PdxNode> {
    let (nodes, diags) = read_script(text, F);
    assert!(diags.is_empty(), "unexpected diagnostics: {diags:?}");
    nodes
}

fn codes(text: &str) -> Vec<&'static str> {
    read_script(text, F).1.iter().map(|d| d.code).collect()
}

#[test]
fn key_values() {
    assert_eq!(
        ok("a = b\nc = 5 d=-2"),
        vec![
            kv("a", ident("b")),
            kv("c", PdxValue::Int(5)),
            kv("d", PdxValue::Int(-2))
        ]
    );
}

#[test]
fn nested_blocks() {
    assert_eq!(
        ok("x = { y = { z = yes } w = 1 }"),
        vec![kv(
            "x",
            PdxValue::Block(vec![
                kv("y", PdxValue::Block(vec![kv("z", ident("yes"))])),
                kv("w", PdxValue::Int(1)),
            ])
        )]
    );
    assert_eq!(ok("e = {}"), vec![kv("e", PdxValue::Block(vec![]))]);
}

#[test]
fn bare_list() {
    assert_eq!(
        ok("tags = { GER ENG 12 \"x y\" }"),
        vec![kv(
            "tags",
            PdxValue::Block(vec![
                PdxNode::bare(ident("GER")),
                PdxNode::bare(ident("ENG")),
                PdxNode::bare(PdxValue::Int(12)),
                PdxNode::bare(PdxValue::Str("x y".into())),
            ])
        )]
    );
    // A tagged block reads as `key = tag` followed by a bare block.
    assert_eq!(
        ok("color = rgb { 1 2 3 }"),
        vec![
            kv("color", ident("rgb")),
            PdxNode::bare(PdxValue::Block(vec![
                PdxNode::bare(PdxValue::Int(1)),
                PdxNode::bare(PdxValue::Int(2)),
                PdxNode::bare(PdxValue::Int(3)),
            ])),
        ]
    );
}

#[test]
fn comparison_ops() {
    let nodes = ok("a < 1 b > 2 c <= 3 d >= 4 e != 5 f == 6 g ?= 7");
    let ops: Vec<PdxOp> = nodes.iter().map(|n| n.op).collect();
    assert_eq!(
        ops,
        vec![
            PdxOp::Lt,
            PdxOp::Gt,
            PdxOp::Le,
            PdxOp::Ge,
            PdxOp::Ne,
            PdxOp::Eq,
            PdxOp::Eq
        ]
    );
    assert_eq!(nodes[4].key, "e");
    assert_eq!(nodes[4].value, PdxValue::Int(5));
}

#[test]
fn quoted_strings() {
    assert_eq!(
        ok(r#"name = "STATE_6" "quoted key" = "a \"b\" \\ # not a comment {""#),
        vec![
            kv("name", PdxValue::Str("STATE_6".into())),
            kv(
                "quoted key",
                PdxValue::Str("a \"b\" \\ # not a comment {".into())
            ),
        ]
    );
}

#[test]
fn bom_crlf_comments() {
    let text =
        "\u{feff}# header } {\r\na = 1 # trailing \" comment\r\nb = { # c }\r\n c = 2\r\n}\r";
    assert_eq!(
        ok(text),
        vec![
            kv("a", PdxValue::Int(1)),
            kv("b", PdxValue::Block(vec![kv("c", PdxValue::Int(2))])),
        ]
    );
}

#[test]
fn at_vars_skipped() {
    assert_eq!(
        ok("@cost = 10\nfocus = { cost = @cost @inner = 2 }"),
        vec![kv(
            "focus",
            PdxValue::Block(vec![kv("cost", ident("@cost"))])
        )]
    );
}

#[test]
fn numbers_and_dates() {
    assert_eq!(
        ok("a = 0.05 b = 1936.1.1 c = 1.23456 d = -0.5 e = 99999999999999999999 f = 1.0"),
        vec![
            kv("a", PdxValue::Fixed(Fixed(50))),
            kv("b", ident("1936.1.1")),
            kv("c", ident("1.23456")),
            kv("d", PdxValue::Fixed(Fixed(-500))),
            kv("e", ident("99999999999999999999")),
            kv("f", PdxValue::Fixed(Fixed(1000))),
        ]
    );
    // Dated blocks are ordinary keys.
    assert_eq!(
        ok("1939.1.1 = { owner = GER }")[0].key,
        "1939.1.1".to_string()
    );
}

#[test]
fn unbalanced_close() {
    let (nodes, diags) = read_script("a = 1 } b = 2", F);
    assert_eq!(
        nodes,
        vec![kv("a", PdxValue::Int(1)), kv("b", PdxValue::Int(2))]
    );
    assert_eq!(diags.len(), 1);
    assert_eq!(diags[0].code, "E1301");
    assert_eq!(
        (diags[0].primary.span.start, diags[0].primary.span.end),
        (6, 7)
    );
}

#[test]
fn unclosed_open() {
    let (nodes, diags) = read_script("a = { b = { c = 1", F);
    assert_eq!(
        nodes,
        vec![kv(
            "a",
            PdxValue::Block(vec![kv(
                "b",
                PdxValue::Block(vec![kv("c", PdxValue::Int(1))])
            )])
        )]
    );
    assert_eq!(codes("a = { b = { c = 1"), vec!["E1302", "E1302"]);
    assert!(diags.iter().all(|d| d.primary.span.file == F));
}

#[test]
fn unterminated_string() {
    let (nodes, diags) = read_script("a = \"oops\nb = 2", F);
    assert_eq!(diags.len(), 1);
    assert_eq!(diags[0].code, "E1303");
    assert_eq!(nodes[0], kv("a", PdxValue::Str("oops".into())));
    assert_eq!(nodes[1], kv("b", PdxValue::Int(2)));
}

#[test]
fn missing_value() {
    assert_eq!(codes("a = }"), vec!["E1304", "E1301"]);
    assert_eq!(codes("a ="), vec!["E1304"]);
    assert_eq!(codes("= 5"), vec!["E1304"]);
    let (nodes, _) = read_script("x = { a = } b = 1", F);
    assert_eq!(
        nodes,
        vec![kv("x", PdxValue::Block(vec![])), kv("b", PdxValue::Int(1))]
    );
}

#[test]
fn never_panics_on_garbage() {
    let samples = [
        "",
        "{",
        "}",
        "\"",
        "=",
        "<=>",
        "a = = = b",
        "{{{{}}}}}}",
        "\u{feff}",
        "\\",
        "#",
        "a=\"\\",
        "@",
        "@=",
        "a ! = b",
        "a ?",
        "é = ü { ¶ }",
        "a = { b = \"c }",
        "\r\r\r",
        "1 2 3 = 4",
    ];
    for s in samples {
        let _ = read_script(s, F);
    }
    // Deep nesting must not overflow the stack.
    let deep = "a = {".repeat(2_000);
    let (_, diags) = read_script(&deep, F);
    assert_eq!(diags.len(), 2_000);
}

#[test]
fn roundtrip_with_writer() {
    let text = "focus = {\n\tid = x\n\tx = 1\n\tprerequisite = {\n\t\tfocus = a\n\t\tfocus = b\n\t}\n\tcost = 1.5\n\tname = \"A b\"\n\tlist = { A B }\n}\nc < 5\n";
    let nodes = ok(text);
    let again = ok(&write_script(&nodes));
    assert_eq!(nodes, again);
}

#[test]
fn verbatim_keeps_constants_and_quoted_keys() {
    let text = "@x = 5\n\"a \\\"b\\\"\" = {\n\tc = @x\n}\nd = \"e\"\n";
    let (nodes, diags) = read_script_verbatim(text, F);
    assert!(diags.is_empty(), "{diags:?}");
    assert_eq!(
        nodes,
        vec![
            kv("@x", PdxValue::Int(5)),
            kv(
                "\"a \\\"b\\\"\"",
                PdxValue::Block(vec![kv("c", ident("@x"))])
            ),
            kv("d", PdxValue::Str("e".into())),
        ]
    );
    assert_eq!(write_script(&nodes), text);
    // `read_script` keeps skipping constants and unquoting keys.
    assert_eq!(ok(text)[0].key, "a \"b\"");
}

#[test]
fn verbatim_constant_block_is_kept() {
    let (nodes, diags) = read_script_verbatim("@c = { 1 2 }", F);
    assert!(diags.is_empty());
    assert_eq!(
        nodes,
        vec![kv(
            "@c",
            PdxValue::Block(vec![
                PdxNode::bare(PdxValue::Int(1)),
                PdxNode::bare(PdxValue::Int(2))
            ])
        )]
    );
}

#[test]
fn history_like_file_round_trips() {
    let text = "capital = 6\noob = \"BEL_1936\"\nset_research_slots = 3\nset_stability = 0.65\nif = {\n\tlimit = {\n\t\thas_dlc = \"A\"\n\t\tNOT = { x > 2 }\n\t\ty < 1.5\n\t}\n\tadd_ideas = { a b }\n}\nelse = {\n\tadd_ideas = c\n}\n1939.1.1 = {\n\tset_politics = {\n\t\truling_party = d\n\t\tlast_election = \"1935.5.24\"\n\t}\n}\n";
    let (nodes, diags) = read_script_verbatim(text, F);
    assert!(diags.is_empty());
    let written = write_script(&nodes);
    assert_eq!(read_script_verbatim(&written, F).0, nodes);
    assert!(written.contains("y < 1.5"));
    assert!(written.contains("1939.1.1 = {"));
    assert!(written.contains("last_election = \"1935.5.24\""));
}

#[test]
fn loc_file() {
    let text = "\u{feff}l_english:\n # comment\n STATE_6:0 \"Flanders\"\n BEL: \"Belgium\" # c\n Q:1 \"say \\\"hi\\\" \\\\ there\"\n\n bad line\n";
    let (lang, entries, diags) = read_loc(text, F);
    assert_eq!(lang.as_deref(), Some("english"));
    assert_eq!(
        entries,
        vec![
            ("STATE_6".to_string(), "Flanders".to_string()),
            ("BEL".to_string(), "Belgium".to_string()),
            ("Q".to_string(), "say \"hi\" \\ there".to_string()),
        ]
    );
    assert_eq!(diags.len(), 1);
    assert_eq!(diags[0].code, "E1305");
}

#[test]
fn loc_roundtrip_with_writer() {
    let file = LocFile {
        language: "french".into(),
        entries: vec![("k".into(), "Liège \"x\" \\ y\nz".into())],
    };
    let bytes = write_loc(&file);
    let (lang, entries, diags) = read_loc(std::str::from_utf8(&bytes).unwrap(), F);
    assert!(diags.is_empty());
    assert_eq!(lang.as_deref(), Some("french"));
    assert_eq!(entries, file.entries);
}
