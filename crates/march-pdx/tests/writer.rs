use march_pdx::*;

fn kv(key: &str, value: PdxValue) -> PdxNode {
    PdxNode::new(key, value)
}

#[test]
fn nested_block() {
    let nodes = vec![kv(
        "country_event",
        PdxValue::Block(vec![
            kv("id", PdxValue::Ident("m.1".into())),
            kv(
                "option",
                PdxValue::Block(vec![
                    kv("name", PdxValue::Ident("m.1.a".into())),
                    kv("add_political_power", PdxValue::Int(50)),
                ]),
            ),
            kv("hidden", PdxValue::Block(vec![])),
        ]),
    )];
    assert_eq!(
        write_script(&nodes),
        "country_event = {\n\tid = m.1\n\toption = {\n\t\tname = m.1.a\n\t\tadd_political_power = 50\n\t}\n\thidden = { }\n}\n"
    );
}

#[test]
fn fixed_display() {
    assert_eq!(Fixed::parse("0.05").unwrap().to_string(), "0.05");
    assert_eq!(Fixed::parse("1").unwrap().to_string(), "1");
    assert_eq!(Fixed::parse("1.000").unwrap().to_string(), "1");
    assert_eq!(Fixed::parse("-0.5").unwrap().to_string(), "-0.5");
    assert_eq!(Fixed::parse("12.125").unwrap().to_string(), "12.125");
    assert_eq!(Fixed(50).to_string(), "0.05");
    assert!(Fixed::parse("0.0001").is_none(), "more than 3 decimals");
}

#[test]
fn loc_bom_and_escape() {
    let file = LocFile {
        language: "english".into(),
        entries: vec![("m.1.t".into(), "Liège \"quoted\"\nnext".into())],
    };
    let bytes = write_loc(&file);
    assert_eq!(&bytes[..3], &[0xEF, 0xBB, 0xBF]);
    let text = String::from_utf8(bytes[3..].to_vec()).unwrap();
    assert_eq!(
        text,
        "l_english:\n m.1.t:0 \"Liège \\\"quoted\\\"\\nnext\"\n"
    );
}

#[test]
fn raw_passthrough_reindented() {
    let nodes = vec![kv(
        "effect",
        PdxValue::Block(vec![PdxNode::raw(
            "add_ideas = x\nif = {\n\tlimit = { always = yes }\n}",
        )]),
    )];
    assert_eq!(
        write_script(&nodes),
        "effect = {\n\tadd_ideas = x\n\tif = {\n\t\tlimit = { always = yes }\n\t}\n}\n"
    );
}

#[test]
fn operators_and_strings() {
    let nodes = vec![
        PdxNode {
            op: PdxOp::Lt,
            ..kv("stability", PdxValue::Fixed(Fixed(300)))
        },
        kv("set_country_flag", PdxValue::Str("a \"b\" \\ c".into())),
        PdxNode {
            comment: Some("generated".into()),
            ..kv("x", PdxValue::Int(-3))
        },
    ];
    assert_eq!(
        write_script(&nodes),
        "stability < 0.3\nset_country_flag = \"a \\\"b\\\" \\\\ c\"\nx = -3 # generated\n"
    );
}

#[test]
fn bare_list_items() {
    let nodes = vec![kv(
        "tags",
        PdxValue::Block(vec![
            PdxNode::bare(PdxValue::Ident("GER".into())),
            PdxNode::bare(PdxValue::Ident("ENG".into())),
        ]),
    )];
    assert_eq!(write_script(&nodes), "tags = {\n\tGER\n\tENG\n}\n");
}

#[test]
fn loc_escapes_backslash() {
    let file = LocFile {
        language: "english".into(),
        entries: vec![
            ("a".into(), "ends with \\".into()),
            ("b".into(), "C:\\new".into()),
        ],
    };
    let text = String::from_utf8(write_loc(&file)[3..].to_vec()).unwrap();
    assert_eq!(
        text,
        "l_english:\n a:0 \"ends with \\\\\"\n b:0 \"C:\\\\new\"\n"
    );
}

#[test]
fn compare_lowering_for_games_without_ge_le_ne() {
    let only = [PdxOp::Lt, PdxOp::Gt, PdxOp::Eq];
    assert_eq!(lower_compare(PdxOp::Lt, &only), (PdxOp::Lt, false));
    assert_eq!(lower_compare(PdxOp::Ge, &only), (PdxOp::Lt, true));
    assert_eq!(lower_compare(PdxOp::Le, &only), (PdxOp::Gt, true));
    assert_eq!(lower_compare(PdxOp::Ne, &only), (PdxOp::Eq, true));
    let all = [
        PdxOp::Lt,
        PdxOp::Gt,
        PdxOp::Eq,
        PdxOp::Ge,
        PdxOp::Le,
        PdxOp::Ne,
    ];
    assert_eq!(lower_compare(PdxOp::Ge, &all), (PdxOp::Ge, false));
}

#[test]
fn line_count_matches_writer() {
    let nodes = vec![
        kv(
            "a",
            PdxValue::Block(vec![
                kv("b", PdxValue::Int(1)),
                kv(
                    "c",
                    PdxValue::Block(vec![kv("d", PdxValue::Ident("yes".into()))]),
                ),
                PdxNode::raw("x = 1\ny = {\n}"),
            ]),
        ),
        kv("empty", PdxValue::Block(vec![])),
        PdxNode::raw("one\ntwo\nthree"),
        kv("s", PdxValue::Str("multi\nline".into())),
    ];
    for n in &nodes {
        assert_eq!(
            line_count(n),
            write_script(std::slice::from_ref(n)).lines().count(),
            "{n:?}"
        );
    }
}

#[test]
fn raw_blank_lines_have_no_indent() {
    let nodes = vec![kv("k", PdxValue::Block(vec![PdxNode::raw("a\n\nb")]))];
    assert_eq!(write_script(&nodes), "k = {\n\ta\n\n\tb\n}\n");
}

#[test]
fn key_with_space_is_quoted() {
    let text = "\"HMS Furious\" = {\n\tamount = 9\n}\n";
    let (nodes, diags) = reader::read_script(text, march_diagnostics::FileId(0));
    assert!(diags.is_empty(), "{diags:?}");
    assert_eq!(nodes[0].key, "HMS Furious");
    assert_eq!(write_script(&nodes), text);
}
