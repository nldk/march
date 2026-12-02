mod common;

use common::*;
use march_codegen::{
    CodegenInput, CodegenOutput, Emission, EmitHint, FnBody, FnDef, INLINE_MAX_SIZE, Item,
    Translation, generate,
};
use march_diagnostics::{FileId, Span};
use march_ir::LoweringOutput;
use march_ir::construct::{
    BodyCtx, ConstructRegistry, ConstructSchema, ForKind, Lowering, NameKind,
};
use march_ir::ir::{IrArg, IrBlock, IrDecl, IrEffect, IrLoc, IrTrigger, OutputFile};
use march_pdx::{LocFile, PdxNode, PdxOp, PdxValue, write_loc};
use march_project::paths::SourceMapEntry;
use std::collections::BTreeMap;

fn schema(keyword: &str, lowering: Lowering) -> ConstructSchema {
    ConstructSchema {
        form: Default::default(),
        namespace: "testgame".into(),
        keyword: keyword.into(),
        for_kind: ForKind::None,
        name: NameKind::IdPrefixed,
        defines: None,
        fields: vec![],
        clauses: vec![],
        blocks: vec![],
        body: BodyCtx::None,
        children: vec![],
        layout: false,
        from_field: None,
        lowering,
        span: sp(0, 0),
        body_map: None,
        sections: Vec::new(),
    }
}

fn registry() -> ConstructRegistry {
    let mut r = ConstructRegistry::default();
    r.register(schema("widget", Lowering::Hook("widget".into())))
        .unwrap();
    r.register(schema("gadget", Lowering::Comptime("lib::gadget".into())))
        .unwrap();
    r.register(schema("nohook", Lowering::Hook("missing".into())))
        .unwrap();
    r
}

fn x(n: i64, span: Span) -> IrEffect {
    IrEffect::Call {
        game_name: "x".into(),
        args: vec![("value".into(), IrArg::Const(PdxValue::Int(n)))],
        span,
    }
}

fn call(name: &str) -> IrEffect {
    IrEffect::CallScripted {
        name: name.into(),
        span: sp(0, 1),
    }
}

fn decl(construct: &str, id: &str, effects: Vec<IrEffect>, span: Span) -> IrDecl {
    let mut blocks = BTreeMap::new();
    if !effects.is_empty() {
        blocks.insert("on_use".to_string(), IrBlock::Effect(effects));
    }
    IrDecl {
        form: Default::default(),
        construct: construct.into(),
        generated_id: id.into(),
        for_target: None,
        for_scope: None,
        fields: BTreeMap::new(),
        clauses: BTreeMap::new(),
        blocks,
        children: vec![],
        layout: None,
        span,
    }
}

fn widget(id: &str) -> Item {
    Item::Decl {
        decl: decl("widget", id, vec![], sp(0, 1)),
        loc: vec![],
    }
}

fn input(items: Vec<Item>) -> CodegenInput {
    let mut files = BTreeMap::new();
    files.insert(FileId(0), "src/main.march".to_string());
    CodegenInput {
        mod_id: "m".into(),
        files,
        items,
        ..Default::default()
    }
}

fn run(input: &CodegenInput) -> CodegenOutput {
    generate(input, &registry(), &TestPack::new())
}

fn file<'a>(out: &'a CodegenOutput, path: &str) -> &'a str {
    let f = out
        .files
        .iter()
        .find(|f| f.path == path)
        .unwrap_or_else(|| panic!("no file {path}; have {:?}", paths(out)));
    std::str::from_utf8(&f.bytes).unwrap()
}

fn paths(out: &CodegenOutput) -> Vec<&str> {
    out.files.iter().map(|f| f.path.as_str()).collect()
}

fn codes(out: &CodegenOutput) -> Vec<&str> {
    out.diagnostics.iter().map(|d| d.code).collect()
}

fn entry(out_file: &str, out_line: u32, start: u32, end: u32) -> SourceMapEntry {
    SourceMapEntry {
        out_file: out_file.into(),
        out_line,
        src_file: "src/main.march".into(),
        src_start: start,
        src_end: end,
    }
}

#[test]
fn an_extend_decl_is_lowered_by_its_form_extend_schema() {
    use march_ir::ir::DeclForm;
    let mut reg = registry();
    let mut ext = schema("widget", Lowering::Hook("missing_extend".into()));
    ext.form = DeclForm::Extend;
    ext.name = NameKind::Object("Technology".into());
    ext.body = BodyCtx::Patch;
    reg.register(ext).unwrap();
    let mut changed = decl("widget", "infantry_weapons1", vec![], sp(0, 1));
    changed.form = DeclForm::Extend;
    let out = generate(
        &input(vec![
            widget("m__W"),
            Item::Decl {
                decl: changed,
                loc: vec![],
            },
        ]),
        &reg,
        &TestPack::new(),
    );
    // The plain one goes through hook `widget`, the extend one through the
    // extend schema's hook (which the test pack lacks).
    let msgs: Vec<&str> = out.diagnostics.iter().map(|d| d.message.as_str()).collect();
    assert_eq!(msgs.len(), 1, "{msgs:?}");
    assert!(msgs[0].contains("missing_extend"), "{msgs:?}");
}

#[test]
fn empty_input_writes_nothing() {
    let out = run(&input(vec![]));
    assert!(out.files.is_empty());
    assert!(out.diagnostics.is_empty());
}

#[test]
fn multiple_decls_concatenated_in_order() {
    let out = run(&input(vec![
        widget("w1"),
        Item::Raw {
            path: "widgets/m.txt".into(),
            text: "  # hand written\n  extra = yes\n".into(),
            span: sp(5, 6),
        },
        widget("w2"),
        Item::Raw {
            path: "other/a.txt".into(),
            text: "a = b".into(),
            span: sp(7, 8),
        },
    ]));
    assert!(out.diagnostics.is_empty(), "{:?}", out.diagnostics);
    assert_eq!(
        file(&out, "widgets/m.txt"),
        "widget = {\n\tid = w1\n}\n# hand written\nextra = yes\nwidget = {\n\tid = w2\n}\n"
    );
    assert_eq!(file(&out, "other/a.txt"), "a = b\n");
    assert_eq!(
        paths(&out),
        vec!["loc/english/m.yml", "other/a.txt", "widgets/m.txt"],
        "files are sorted by path"
    );
    let loc = file(&out, "loc/english/m.yml");
    assert!(loc.find("w1.extra").unwrap() < loc.find("w2.extra").unwrap());
}

#[test]
fn scripted_functions_written_to_pack_paths() {
    let big: Vec<IrEffect> = (0..=INLINE_MAX_SIZE as i64)
        .map(|n| x(n, sp(0, 1)))
        .collect();
    let a = IrTrigger::Always(true);
    let big_trigger = IrTrigger::Or(vec![a.clone(), a.clone(), a.clone(), a.clone(), a]);
    let fns = vec![
        FnDef {
            name: "m__grow".into(),
            body: FnBody::Effect(big),
            hint: EmitHint::Auto,
            external_uses: 0,
            span: sp(0, 1),
        },
        FnDef {
            name: "m__ok".into(),
            body: FnBody::Trigger(big_trigger),
            hint: EmitHint::Auto,
            external_uses: 0,
            span: sp(0, 1),
        },
        FnDef {
            name: "m__unused".into(),
            body: FnBody::Effect(vec![]),
            hint: EmitHint::Auto,
            external_uses: 0,
            span: sp(0, 1),
        },
    ];
    let uses = || {
        vec![IrEffect::If {
            cond: IrTrigger::CallScripted {
                name: "m__ok".into(),
                span: sp(0, 1),
            },
            then: vec![call("m__grow")],
            els: vec![],
            span: sp(0, 1),
        }]
    };
    let mut inp = input(vec![
        Item::Decl {
            decl: decl("widget", "w1", uses(), sp(0, 1)),
            loc: vec![],
        },
        Item::Decl {
            decl: decl("widget", "w2", uses(), sp(0, 1)),
            loc: vec![],
        },
    ]);
    inp.functions = fns;
    let out = run(&inp);
    assert!(out.diagnostics.is_empty(), "{:?}", out.diagnostics);
    assert_eq!(out.functions["m__grow"], Emission::Scripted);
    assert_eq!(out.functions["m__ok"], Emission::Scripted);
    assert_eq!(out.functions["m__unused"], Emission::Dropped);
    assert_eq!(
        file(&out, "fx/m_fx.txt"),
        "m__grow = {\n\tx = 0\n\tx = 1\n\tx = 2\n\tx = 3\n\tx = 4\n}\n"
    );
    assert_eq!(
        file(&out, "tr/m_tr.txt"),
        "m__ok = {\n\tOR = {\n\t\talways = yes\n\t\talways = yes\n\t\talways = yes\n\t\talways = yes\n\t\talways = yes\n\t}\n}\n"
    );
    assert!(file(&out, "widgets/m.txt").contains("\t\t\tm__ok = yes\n"));
    assert!(file(&out, "widgets/m.txt").contains("\t\tm__grow = yes\n"));
}

#[test]
fn hook_sees_inlined_body() {
    let mut inp = input(vec![Item::Decl {
        decl: decl("widget", "w1", vec![call("m__f")], sp(0, 1)),
        loc: vec![],
    }]);
    inp.functions = vec![FnDef {
        name: "m__f".into(),
        body: FnBody::Effect(vec![x(7, sp(0, 1))]),
        hint: EmitHint::Auto,
        external_uses: 0,
        span: sp(0, 1),
    }];
    let out = run(&inp);
    assert_eq!(
        file(&out, "widgets/m.txt"),
        "widget = {\n\tid = w1\n\ton_use = {\n\t\tx = 7\n\t}\n}\n"
    );
    assert!(!paths(&out).contains(&"fx/m_fx.txt"));
}

#[test]
fn source_map_lines() {
    let mut inp = input(vec![
        Item::Decl {
            decl: decl("widget", "w1", vec![], sp(0, 10)),
            loc: vec![IrLoc {
                key: "w1.name".into(),
                text: "One".into(),
                span: sp(3, 8),
            }],
        },
        widget("w2"), // span (0, 1)
        Item::Raw {
            path: "widgets/m.txt".into(),
            text: "a = b\nc = d".into(),
            span: sp(50, 60),
        },
        Item::Decl {
            // file not in `files`: no entry
            decl: decl("widget", "w3", vec![], Span::new(FileId(9), 0, 1)),
            loc: vec![],
        },
    ]);
    inp.functions = vec![FnDef {
        name: "m__f".into(),
        body: FnBody::Effect(vec![
            x(1, sp(20, 25)),
            IrEffect::If {
                cond: IrTrigger::Compare {
                    game_name: "y".into(),
                    op: PdxOp::Ge,
                    value: IrArg::Const(PdxValue::Int(2)),
                    span: sp(31, 33),
                },
                then: vec![x(3, sp(35, 38))],
                els: vec![],
                span: sp(30, 40),
            },
        ]),
        hint: EmitHint::Scripted,
        external_uses: 0,
        span: sp(15, 45),
    }];
    let out = run(&inp);
    assert!(out.diagnostics.is_empty(), "{:?}", out.diagnostics);
    // fx/m_fx.txt:
    // 1 m__f = {        15..45
    // 2 	x = 1          20..25
    // 3 	if = {         30..40
    // 4 		limit = {
    // 5 			NOT = {    31..33
    // 6 				y < 2  31..33
    // 7 			}
    // 8 		}
    // 9 		x = 3      35..38
    let fx: Vec<_> = out
        .source_map
        .entries
        .iter()
        .filter(|e| e.out_file == "fx/m_fx.txt")
        .cloned()
        .collect();
    assert_eq!(
        fx,
        vec![
            entry("fx/m_fx.txt", 1, 15, 45),
            entry("fx/m_fx.txt", 2, 20, 25),
            entry("fx/m_fx.txt", 3, 30, 40),
            entry("fx/m_fx.txt", 5, 31, 33),
            entry("fx/m_fx.txt", 6, 31, 33),
            entry("fx/m_fx.txt", 9, 35, 38),
        ]
    );
    let widgets: Vec<_> = out
        .source_map
        .entries
        .iter()
        .filter(|e| e.out_file == "widgets/m.txt")
        .cloned()
        .collect();
    assert_eq!(
        widgets,
        vec![
            entry("widgets/m.txt", 1, 0, 10),
            entry("widgets/m.txt", 4, 0, 1),
            entry("widgets/m.txt", 7, 50, 60),
        ]
    );
    let loc: Vec<_> = out
        .source_map
        .entries
        .iter()
        .filter(|e| e.out_file == "loc/english/m.yml")
        .cloned()
        .collect();
    assert_eq!(
        loc,
        vec![
            entry("loc/english/m.yml", 2, 3, 8),  // w1.name
            entry("loc/english/m.yml", 3, 0, 10), // w1.extra (hook, decl span)
            entry("loc/english/m.yml", 4, 0, 1),  // w2.extra
        ]
    );
    let text = file(&out, "fx/m_fx.txt");
    assert_eq!(text.lines().nth(8), Some("\t\tx = 3"));
}

#[test]
fn loc_non_ascii_and_backslash() {
    let out = run(&input(vec![Item::Decl {
        decl: decl("widget", "w1", vec![], sp(0, 1)),
        loc: vec![
            IrLoc {
                key: "w1.title".into(),
                text: "Liège \"q\" C:\\x".into(),
                span: sp(0, 1),
            },
            IrLoc {
                key: "w1.desc".into(),
                text: "日本\nŁódź".into(),
                span: sp(0, 1),
            },
        ],
    }]));
    let f = out
        .files
        .iter()
        .find(|f| f.path == "loc/english/m.yml")
        .unwrap();
    let mut expected = vec![0xEF, 0xBB, 0xBF];
    expected.extend_from_slice(
        "l_english:\n w1.title:0 \"Liège \\\"q\\\" C:\\\\x\"\n w1.desc:0 \"日本\\nŁódź\"\n w1.extra:0 \"Extra\"\n"
            .as_bytes(),
    );
    assert_eq!(f.bytes, expected);
}

#[test]
fn duplicate_loc_key() {
    let loc = |text: &str| IrLoc {
        key: "k".into(),
        text: text.into(),
        span: sp(0, 1),
    };
    let mut inp = input(vec![]);
    inp.loc = vec![loc("same"), loc("same")];
    let out = run(&inp);
    assert!(out.diagnostics.is_empty());
    assert_eq!(
        out.files[0].bytes,
        write_loc(&LocFile {
            language: "english".into(),
            entries: vec![("k".into(), "same".into())]
        })
    );
    inp.loc.push(loc("different"));
    assert_eq!(codes(&run(&inp)), vec!["E1205"]);
}

#[test]
fn default_language_loc_is_returned() {
    // The build makes other languages from it (`CompileResult::loc`).
    let mut inp = input(vec![]);
    inp.loc = vec![IrLoc {
        key: "a".into(),
        text: "Hello".into(),
        span: sp(0, 1),
    }];
    let out = run(&inp);
    let loc = out.loc.expect("default-language loc");
    assert_eq!(loc.language, "english");
    assert_eq!(loc.entries, vec![("a".to_string(), "Hello".to_string())]);
    assert!(run(&input(vec![])).loc.is_none());
}

#[test]
fn translations_fall_back() {
    let mut inp = input(vec![]);
    inp.loc = vec![
        IrLoc {
            key: "a".into(),
            text: "Hello".into(),
            span: sp(0, 1),
        },
        IrLoc {
            key: "b".into(),
            text: "World".into(),
            span: sp(0, 1),
        },
    ];
    let mut entries = BTreeMap::new();
    entries.insert("b".to_string(), "Monde".to_string());
    entries.insert("zzz".to_string(), "unused".to_string());
    inp.translations = vec![Translation {
        language: "french".into(),
        entries,
    }];
    let out = run(&inp);
    assert_eq!(
        out.files
            .iter()
            .find(|f| f.path == "loc/french/m.yml")
            .unwrap()
            .bytes,
        write_loc(&LocFile {
            language: "french".into(),
            entries: vec![("a".into(), "Hello".into()), ("b".into(), "Monde".into())]
        })
    );
}

#[test]
fn missing_hook_is_e1203() {
    let out = run(&input(vec![
        Item::Decl {
            decl: decl("nohook", "a", vec![], sp(0, 1)),
            loc: vec![],
        },
        Item::Decl {
            decl: decl("unknown", "b", vec![], sp(0, 1)),
            loc: vec![],
        },
        Item::Decl {
            decl: decl("gadget", "c", vec![], sp(0, 1)),
            loc: vec![],
        },
    ]));
    assert_eq!(codes(&out), vec!["E1203", "E1203", "E1203"]);
}

#[test]
fn hook_errors_pass_through() {
    let out = run(&input(vec![widget("fail"), widget("ok")]));
    assert_eq!(codes(&out), vec!["E9999"]);
    assert!(file(&out, "widgets/m.txt").contains("id = ok"));
}

#[test]
fn comptime_lowered_item() {
    let out = run(&input(vec![
        widget("w1"),
        Item::Lowered {
            output: LoweringOutput {
                files: vec![OutputFile {
                    path: "widgets/m.txt".into(),
                    nodes: vec![PdxNode::new("gadget", PdxValue::Ident("g".into()))],
                }],
                loc: vec![IrLoc {
                    key: "g.extra".into(),
                    text: "G".into(),
                    span: sp(0, 1),
                }],
                ..Default::default()
            },
            loc: vec![IrLoc {
                key: "g.name".into(),
                text: "Gadget".into(),
                span: sp(0, 1),
            }],
            span: sp(70, 80),
        },
    ]));
    assert_eq!(
        file(&out, "widgets/m.txt"),
        "widget = {\n\tid = w1\n}\ngadget = g\n"
    );
    assert!(
        out.source_map
            .entries
            .contains(&entry("widgets/m.txt", 4, 70, 80))
    );
    let loc = file(&out, "loc/english/m.yml");
    assert!(loc.find("g.name").unwrap() < loc.find("g.extra").unwrap());
}

#[test]
fn bad_output_path_is_rejected() {
    let raw = |path: &str| Item::Raw {
        path: path.into(),
        text: "a = b".into(),
        span: sp(0, 1),
    };
    let out = run(&input(vec![
        widget("escape"),
        raw("/abs.txt"),
        raw("dir\\x.txt"),
        raw("C:/x.txt"),
        raw("a/./b.txt"),
        raw(""),
        raw("fine/ok.txt"),
    ]));
    assert_eq!(codes(&out), vec!["E1204"; 6]);
    assert_eq!(paths(&out), vec!["fine/ok.txt", "loc/english/m.yml"]);
}

fn block(key: &str, nodes: Vec<PdxNode>) -> PdxNode {
    PdxNode::new(key, PdxValue::Block(nodes))
}

fn lowered(path: &str, nodes: Vec<PdxNode>, span: Span) -> Item {
    Item::Lowered {
        output: LoweringOutput {
            files: vec![OutputFile {
                path: path.into(),
                nodes,
            }],
            loc: vec![],
            ..Default::default()
        },
        loc: vec![],
        span,
    }
}

fn entry_of(key: &str, n: i64) -> PdxNode {
    let wrapped = block(key, vec![PdxNode::new("v", PdxValue::Int(n))]);
    block("ideas", vec![block("country", vec![wrapped])])
}

/// `GamePack::merge_depth`: wrapper blocks of one file are merged, so the
/// file has one `ideas = { country = { … } }`; source map lines stay exact.
#[test]
fn container_blocks_are_merged_to_the_pack_depth() {
    let other = block("other", vec![PdxNode::new("z", PdxValue::Int(3))]);
    let out = run(&input(vec![
        lowered("db/m.txt", vec![entry_of("A", 1)], sp(10, 20)),
        lowered("db/m.txt", vec![entry_of("B", 2), other], sp(30, 40)),
        lowered("db/m.txt", vec![entry_of("C", 4)], sp(50, 60)),
    ]));
    assert_eq!(
        file(&out, "db/m.txt"),
        "ideas = {\n\tcountry = {\n\t\tA = {\n\t\t\tv = 1\n\t\t}\n\t\tB = {\n\t\t\tv = 2\n\t\t}\n\t\tC = {\n\t\t\tv = 4\n\t\t}\n\t}\n}\nother = {\n\tz = 3\n}\n"
    );
    let map: Vec<(u32, u32)> = out
        .source_map
        .entries
        .iter()
        .filter(|e| e.out_file == "db/m.txt")
        .map(|e| (e.out_line, e.src_start))
        .collect();
    for want in [(1, 10), (6, 30), (9, 50), (14, 30)] {
        assert!(map.contains(&want), "{want:?} not in {map:?}");
    }
}

#[test]
fn files_without_merge_depth_keep_repeated_blocks() {
    let out = run(&input(vec![
        lowered("other/m.txt", vec![entry_of("A", 1)], sp(10, 20)),
        lowered("other/m.txt", vec![entry_of("B", 2)], sp(30, 40)),
    ]));
    assert_eq!(file(&out, "other/m.txt").matches("ideas = {").count(), 2);
}

fn var(
    name: &str,
    scope: &str,
    ty: march_ir::types::Type,
    default: PdxValue,
) -> march_ir::ir::IrVar {
    march_ir::ir::IrVar {
        name: name.into(),
        scope: scope.into(),
        ty,
        default: IrArg::Const(default),
        span: sp(0, 1),
    }
}

#[test]
fn variable_defaults_are_set_when_a_game_starts() {
    use march_ir::types::{Type, UnitKind};
    let mut inp = input(vec![]);
    inp.vars = vec![
        var(
            "m__a",
            "Thing",
            Type::Fixed(UnitKind::Percent),
            fixed("0.1"),
        ),
        var(
            "m__zero",
            "Thing",
            Type::Int(UnitKind::None),
            PdxValue::Int(0),
        ),
        var("m__p", "Place", Type::Int(UnitKind::None), PdxValue::Int(3)),
        var("m__b", "Thing", Type::Int(UnitKind::None), PdxValue::Int(5)),
        var("m__on", "Thing", Type::Bool, ident("yes")),
        var("m__off", "Thing", Type::Bool, ident("no")),
    ];
    let out = generate(&inp, &registry(), &TestPack::with_startup());
    assert!(out.diagnostics.is_empty(), "{:?}", out.diagnostics);
    // Grouped per scope type in declaration order; zero defaults are the
    // game's own; Bool `true` is the number 1.
    assert_eq!(
        file(&out, "start/m_start.txt"),
        "hooks = {\n\ton_start = {\n\t\trun = {\n\
         \t\t\tevery_thing = {\n\
         \t\t\t\tset_var = {\n\t\t\t\t\tm__a = 0.1\n\t\t\t\t}\n\
         \t\t\t\tset_var = {\n\t\t\t\t\tm__b = 5\n\t\t\t\t}\n\
         \t\t\t\tset_var = {\n\t\t\t\t\tm__on = 1\n\t\t\t\t}\n\
         \t\t\t}\n\
         \t\t\tevery_place = {\n\
         \t\t\t\tset_var = {\n\t\t\t\t\tm__p = 3\n\t\t\t\t}\n\
         \t\t\t}\n\
         \t\t}\n\t}\n}\n"
    );
}

/// A lowering writing the pack's startup blocks (HOI4: `recruitAtStart`
/// characters in `on_startup`) merges into the variable initialiser, so the
/// file keeps one wrapper; source map lines stay exact.
#[test]
fn lowerings_merge_into_the_startup_blocks() {
    use march_ir::types::{Type, UnitKind};
    let mut inp = input(vec![lowered(
        "start/m_start.txt",
        vec![block(
            "hooks",
            vec![block(
                "on_start",
                vec![block(
                    "run",
                    vec![PdxNode::new("recruit", PdxValue::Ident("x".into()))],
                )],
            )],
        )],
        sp(70, 80),
    )]);
    inp.vars = vec![var(
        "m__b",
        "Thing",
        Type::Int(UnitKind::None),
        PdxValue::Int(5),
    )];
    let out = generate(&inp, &registry(), &TestPack::with_startup());
    assert!(out.diagnostics.is_empty(), "{:?}", out.diagnostics);
    assert_eq!(
        file(&out, "start/m_start.txt"),
        "hooks = {\n\ton_start = {\n\t\trun = {\n\
         \t\t\tevery_thing = {\n\
         \t\t\t\tset_var = {\n\t\t\t\t\tm__b = 5\n\t\t\t\t}\n\
         \t\t\t}\n\
         \t\t\trecruit = x\n\
         \t\t}\n\t}\n}\n"
    );
    let map: Vec<(u32, u32)> = out
        .source_map
        .entries
        .iter()
        .filter(|e| e.out_file == "start/m_start.txt")
        .map(|e| (e.out_line, e.src_start))
        .collect();
    assert!(map.contains(&(9, 70)), "{map:?}");
}

#[test]
fn no_startup_file_without_nonzero_defaults() {
    use march_ir::types::{Type, UnitKind};
    let mut inp = input(vec![]);
    inp.vars = vec![var(
        "m__z",
        "Thing",
        Type::Int(UnitKind::None),
        PdxValue::Int(0),
    )];
    let out = generate(&inp, &registry(), &TestPack::with_startup());
    assert!(paths(&out).is_empty(), "{:?}", paths(&out));
}
