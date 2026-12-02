//! `march test`: the runner and index built from the program, and results
//! read back from the game's log.
mod common;

use common::*;
use march_check::{
    Outcome, Program, SourcePos, SourceText, TestEntry, TestIndex, TestReport, parse_test_log,
    test_runner, tests_file_name,
};
use march_codegen::{CodegenInput, EmitHint, FnBody, FnDef, Item};
use march_diagnostics::{Diagnostic, FileId};
use march_gamepack::checks::{CheckRules, TestRules};
use march_gamepack::data::{PackData, PackError};
use march_gamepack::{GameData, GamePack, LoweringHook, Os, OutputKind, VariableSyntax};
use march_ir::ir::{IrBlock, IrDecl, IrEffect, IrScopeRef};
use march_ir::{LoweringInput, LoweringOutput, OutputFile};
use march_pdx::{PdxNode, PdxOp, PdxValue};
use march_project::Manifest;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

const SRC: &str = "test \"Belgium gets factories\" for BEL {\n    setup { x }\n    expect { a }\n    expect { b }\n}\n@allow(neverSet)\ntest Plain for Country {\n    expect { c }\n}\n";

fn at(needle: &str) -> u32 {
    SRC.find(needle).unwrap() as u32
}

fn rules() -> TestRules {
    let toml = "[tests]\nconstruct = \"test\"\nexpect = \"expect\"\nrunner_hook = \"runner\"\nrunner_id = \"{mod_id}_tests.1\"\ncommand = \"event {runner_id}\"\nlog = \"logs/game.log\"\n";
    CheckRules::from_toml(toml).unwrap().tests.unwrap()
}

/// Records the declarations it gets; writes `t/<mod>.txt` with `run = …`.
struct RecordingHook(Mutex<Vec<IrDecl>>);

impl LoweringHook for RecordingHook {
    fn lower(&self, input: &LoweringInput) -> Result<LoweringOutput, Vec<Diagnostic>> {
        self.0.lock().unwrap().push(input.decl.clone());
        if input.decl.children.iter().any(|c| c.children.is_empty()) {
            return Err(vec![Diagnostic::error(
                "E1315",
                "no expect",
                input.decl.span,
            )]);
        }
        let run = match &input.decl.fields["run"].node {
            march_ir::ir::IrArg::Const(PdxValue::Str(s)) => s.clone(),
            other => panic!("{other:?}"),
        };
        Ok(LoweringOutput {
            files: vec![OutputFile {
                path: format!("t/{}.txt", input.mod_id),
                nodes: vec![PdxNode::new("run", PdxValue::Str(run))],
            }],
            loc: Vec::new(),
            ..Default::default()
        })
    }
}

struct Pack {
    data: PackData,
    hook: RecordingHook,
}

const VARS: VariableSyntax = VariableSyntax {
    set: "set",
    add: "add",
    sub: "sub",
    mul: "mul",
    div: "div",
    check: "check",
    reference_prefix: "var:",
    temp_set: "set_temp",
    temp_add: "add_temp",
    temp_sub: "sub_temp",
    temp_mul: "mul_temp",
    temp_div: "div_temp",
};

impl GamePack for Pack {
    fn id(&self) -> &str {
        "g"
    }
    fn data(&self) -> &PackData {
        &self.data
    }
    fn lib_dir(&self) -> &Path {
        Path::new("lib")
    }
    fn hook(&self, name: &str) -> Option<&dyn LoweringHook> {
        (name == "runner").then_some(&self.hook as &dyn LoweringHook)
    }
    fn descriptor(&self, _: &Manifest, _: &Path) -> Vec<(PathBuf, Vec<u8>)> {
        Vec::new()
    }
    fn default_mod_dir(&self, _: Os) -> Option<PathBuf> {
        None
    }
    fn detect_install(&self) -> Option<PathBuf> {
        None
    }
    fn load_game(&self, _: Option<&Path>) -> Result<GameData, PackError> {
        Ok(GameData::default())
    }
    fn output_path(&self, _: &OutputKind, mod_id: &str) -> String {
        format!("x/{mod_id}")
    }
    fn variables(&self) -> &VariableSyntax {
        &VARS
    }
    fn compare_ops(&self) -> &[PdxOp] {
        &[PdxOp::Lt, PdxOp::Gt, PdxOp::Eq]
    }
}

fn pack() -> Pack {
    Pack {
        data: PackData::default(),
        hook: RecordingHook(Mutex::new(Vec::new())),
    }
}

fn expect(start: u32) -> IrDecl {
    let mut e = decl("expect", "", sp(start, start + 10));
    e.blocks
        .insert("body".into(), IrBlock::Trigger(tcall("t", "yes", sp(0, 1))));
    e
}

fn tests() -> Vec<IrDecl> {
    let mut a = decl("test", "m__Belgium_gets_factories", sp(0, at("}\n@")));
    a.for_target = Some(IrScopeRef::Literal("BEL".into()));
    a.blocks.insert(
        "setup".into(),
        IrBlock::Effect(vec![IrEffect::CallScripted {
            name: "m__helper".into(),
            span: sp(0, 1),
        }]),
    );
    a.children = vec![expect(at("expect { a")), expect(at("expect { b"))];
    let mut b = decl("test", "m__Plain", sp(at("@allow"), SRC.len() as u32));
    b.children = vec![expect(at("expect { c"))];
    vec![a, b]
}

fn program(decls: Vec<IrDecl>) -> Program {
    let mut items: Vec<Item> = vec![Item::Decl {
        decl: decl("event", "m.1", sp(0, 1)),
        loc: Vec::new(),
    }];
    items.extend(decls.into_iter().map(|decl| Item::Decl {
        decl,
        loc: Vec::new(),
    }));
    Program {
        code: CodegenInput {
            mod_id: "m".into(),
            items,
            functions: vec![FnDef {
                name: "m__helper".into(),
                body: FnBody::Effect(vec![call("add_x", "1", sp(0, 1))]),
                hint: EmitHint::Inline,
                external_uses: 0,
                span: sp(0, 1),
            }],
            ..CodegenInput::default()
        },
        ..Program::default()
    }
}

fn sources() -> BTreeMap<FileId, SourceText<'static>> {
    [(
        FileId(1),
        SourceText {
            display: "src/tests.march",
            text: SRC,
        },
    )]
    .into()
}

fn pos(line: u32, column: u32) -> SourcePos {
    SourcePos {
        file: "src/tests.march".into(),
        line,
        column,
    }
}

#[test]
fn index_names_positions_and_command() {
    let pack = pack();
    let (output, index) = test_runner(&program(tests()), &pack, &rules(), &sources())
        .unwrap()
        .unwrap();
    assert_eq!(index.runner_id, "m_tests.1");
    assert_eq!(index.command, "event m_tests.1");
    assert_eq!(
        index.tests,
        vec![
            TestEntry {
                id: "m__Belgium_gets_factories".into(),
                name: "Belgium gets factories".into(),
                at: pos(1, 1),
                expects: vec![pos(3, 5), pos(4, 5)],
            },
            TestEntry {
                id: "m__Plain".into(),
                name: "Plain".into(),
                at: pos(6, 1),
                expects: vec![pos(8, 5)],
            },
        ]
    );
    assert_eq!(output.files[0].path, "t/m.txt");
    assert_eq!(tests_file_name("m"), "m.tests.json");
    assert_eq!(TestIndex::from_json(&index.to_json()).unwrap(), index);

    // The hook got one synthetic declaration with the tests, calls inlined.
    let seen = pack.hook.0.lock().unwrap();
    let last = seen.last().unwrap();
    assert_eq!(last.construct, "runner");
    assert_eq!(last.generated_id, "m_tests.1");
    assert_eq!(last.children.len(), 2);
    let Some(IrBlock::Effect(setup)) = last.children[0].blocks.get("setup") else {
        panic!()
    };
    assert!(
        matches!(&setup[0], IrEffect::Call { game_name, .. } if game_name == "add_x"),
        "{setup:?}"
    );
}

#[test]
fn run_id_is_stable_and_in_the_runner() {
    let (out1, index1) = test_runner(&program(tests()), &pack(), &rules(), &sources())
        .unwrap()
        .unwrap();
    let (_, index2) = test_runner(&program(tests()), &pack(), &rules(), &sources())
        .unwrap()
        .unwrap();
    assert_eq!(index1.run_id.len(), 8);
    assert_eq!(index1.run_id, index2.run_id);
    assert_eq!(
        out1.files[0].nodes[0].value,
        PdxValue::Str(index1.run_id.clone())
    );
    let mut fewer = tests();
    fewer.pop();
    let (_, index3) = test_runner(&program(fewer), &pack(), &rules(), &sources())
        .unwrap()
        .unwrap();
    assert_ne!(index3.run_id, index1.run_id);
}

#[test]
fn no_tests_no_runner_and_hook_errors_pass_through() {
    assert!(
        test_runner(&program(vec![]), &pack(), &rules(), &sources())
            .unwrap()
            .is_none()
    );
    let mut t = tests();
    t[1].children.clear();
    let err = test_runner(&program(t), &pack(), &rules(), &sources()).unwrap_err();
    assert_eq!(err[0].code, "E1315");
}

fn index() -> TestIndex {
    TestIndex {
        run_id: "r1".into(),
        runner_id: "m_tests.1".into(),
        command: "event m_tests.1".into(),
        tests: vec![
            TestEntry {
                id: "m__A".into(),
                name: "Belgium gets factories".into(),
                at: pos(1, 1),
                expects: vec![pos(3, 5), pos(4, 5)],
            },
            TestEntry {
                id: "m__B".into(),
                name: "Plain".into(),
                at: pos(6, 1),
                expects: vec![pos(8, 5)],
            },
        ],
    }
}

const LOG: &str = "[14:00:00][no_game_date]: 4490 defines loaded\n\
[14:02:11][1936.01.01.12]: MARCH_TEST BEGIN old\n\
[14:02:11][1936.01.01.12]: MARCH_TEST m__B 1 FAIL\n\
[14:02:11][1936.01.01.12]: MARCH_TEST END old\n\
[14:05:00][1936.01.02.12]: MARCH_TEST BEGIN r1\n\
[14:05:00][1936.01.02.12]: MARCH_TEST m__A 1 PASS\n\
[14:05:00][1936.01.02.12]: MARCH_TEST|m__A|2|FAIL\r\n\
[14:05:00][1936.01.02.12]: MARCH_TEST m__B x PASS\n\
[14:05:00][1936.01.02.12]: MARCH_TEST m__B\n\
[14:05:00][1936.01.02.12]: MARCH_TEST m__B 0 PASS\n\
[14:05:00][1936.01.02.12]: MARCH_TEST m__B 1 MAYBE\n\
[14:05:00][1936.01.02.12]: MARCH_TEST m__Gone 1 PASS\n\
[14:05:00][1936.01.02.12]: Empire of Vietnam is declaring war on Belgium\n\
[14:05:00][1936.01.02.12]: MARCH_TEST END r1\n";

#[test]
fn log_runs_are_parsed_and_the_latest_wins() {
    let runs = parse_test_log(LOG);
    assert_eq!(runs.len(), 2);
    assert_eq!(runs[0].run_id, "old");
    assert!(runs[0].complete);
    assert_eq!(runs[1].results.len(), 3, "{:?}", runs[1].results);
    assert!(!runs[1].results[&("m__A".to_owned(), 2)]);

    let report = TestReport::new(&index(), &runs);
    assert!(report.same_build);
    assert_eq!(report.run.as_ref().unwrap().run_id, "r1");
    assert_eq!(
        report.tests[0].expects,
        [Outcome::Pass, Outcome::Fail],
        "pipe separators work"
    );
    assert_eq!(
        report.tests[1].expects,
        [Outcome::NotRun],
        "older run ignored"
    );
    assert_eq!(report.unknown, ["m__Gone"]);
    assert!(!report.ok());
    assert_eq!(
        report.render(),
        "FAIL     Belgium gets factories  (src/tests.march:1:1)\n\
         \x20        expect 2 failed  (src/tests.march:4:5)\n\
         NOT RUN  Plain  (src/tests.march:6:1)\n\
         note: the log has results for tests this build does not have: m__Gone\n\
         2 tests: 0 passed, 1 failed, 1 not run\n"
    );
}

#[test]
fn all_passing_is_ok() {
    let log = "[1][2]: MARCH_TEST BEGIN r1\n[1][2]: MARCH_TEST m__A 1 PASS\n[1][2]: MARCH_TEST m__A 2 PASS\n[1][2]: MARCH_TEST m__B 1 PASS\n[1][2]: MARCH_TEST END r1\n";
    let report = TestReport::new(&index(), &parse_test_log(log));
    assert!(report.ok(), "{}", report.render());
    assert_eq!(
        report.render(),
        "PASS     Belgium gets factories  (src/tests.march:1:1)\n\
         PASS     Plain  (src/tests.march:6:1)\n\
         2 tests: 2 passed, 0 failed, 0 not run\n"
    );
}

#[test]
fn nothing_ran_incomplete_and_other_build() {
    let none = TestReport::new(
        &index(),
        &parse_test_log("[1][2]: hello\nMARCH_TEST m__A 1 PASS\n"),
    );
    assert!(none.run.is_none());
    assert!(!none.ok());
    assert_eq!(none.render(), "No test run found in the log.\n");

    let log = "MARCH_TEST BEGIN zzz\nMARCH_TEST m__A 1 PASS\n";
    let report = TestReport::new(&index(), &parse_test_log(log));
    assert!(!report.same_build);
    assert!(!report.run.as_ref().unwrap().complete);
    assert_eq!(report.tests[0].expects, [Outcome::Pass, Outcome::NotRun]);
    let text = report.render();
    assert!(
        text.contains("NOT RUN  Belgium gets factories  (src/tests.march:1:1)\n         expect 2 did not run  (src/tests.march:4:5)\n"),
        "{text}"
    );
    assert!(text.contains("note: the run did not finish"), "{text}");
    assert!(
        text.contains("note: the run was made by another build"),
        "{text}"
    );
    assert!(!report.ok());
}
