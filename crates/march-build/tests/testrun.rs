//! `march test` in the build: debug builds write the runner and
//! `<mod_id>.tests.json`; normal builds contain no tests.
mod common;

use common::*;
use march_build::build::{BuildMode, build};
use march_build::checks::test_log_path;
use march_build::session::{Options, PackRegistration, Session};
use march_build::variant::{VariantSpec, resolve_variant};
use march_check::{Outcome, Program, TestIndex};
use march_codegen::{CodegenInput, Item};
use march_diagnostics::{Diagnostic, FileId, Span};
use march_gamepack::checks::CheckRules;
use march_gamepack::{GamePack, LoweringHook};
use march_ir::ir::{IrBlock, IrDecl, IrTrigger};
use march_ir::{LoweringInput, LoweringOutput, OutputFile};
use march_pdx::{PdxNode, PdxValue};
use std::fs;
use std::path::Path;

const SRC: &str = "test \"Hello there\" for X {\n    expect { a }\n}\n";

/// Writes `events/<mod>_tests.txt` with `id = <runner id>`.
struct Runner;

impl LoweringHook for Runner {
    fn lower(&self, input: &LoweringInput) -> Result<LoweringOutput, Vec<Diagnostic>> {
        if input.decl.children.iter().any(|t| t.children.is_empty()) {
            return Err(vec![Diagnostic::error(
                "E1315",
                "no expect",
                input.decl.span,
            )]);
        }
        Ok(LoweringOutput {
            files: vec![OutputFile {
                path: format!("events/{}_tests.txt", input.mod_id),
                nodes: vec![PdxNode::new(
                    "id",
                    PdxValue::Ident(input.decl.generated_id.clone()),
                )],
            }],
            loc: Vec::new(),
            ..Default::default()
        })
    }
}

fn rules() -> CheckRules {
    CheckRules::from_toml(
        "[tests]\nconstruct = \"test\"\nexpect = \"expect\"\nrunner_hook = \"runner\"\n\
         runner_id = \"{mod_id}_tests.1\"\ncommand = \"event {runner_id}\"\nlog = \"logs/game.log\"\n",
    )
    .unwrap()
}

fn pack() -> FakePack {
    FakePack {
        checks: Some(rules()),
        hooks: vec![("runner", Box::new(Runner))],
        ..FakePack::default()
    }
}

fn sp(start: u32, end: u32) -> Span {
    Span::new(FileId(1), start, end)
}

fn decl(construct: &str, id: &str, span: Span) -> IrDecl {
    IrDecl {
        form: Default::default(),
        construct: construct.into(),
        generated_id: id.into(),
        for_target: None,
        for_scope: None,
        fields: Default::default(),
        clauses: Default::default(),
        blocks: Default::default(),
        children: Vec::new(),
        layout: None,
        span,
    }
}

fn program(with_expect: bool) -> Program {
    let mut test = decl("test", "widgets__Hello_there", sp(0, SRC.len() as u32));
    if with_expect {
        let mut e = decl("expect", "", sp(31, 43));
        e.blocks
            .insert("body".into(), IrBlock::Trigger(IrTrigger::Always(true)));
        test.children.push(e);
    }
    Program {
        code: CodegenInput {
            mod_id: "widgets".into(),
            items: vec![Item::Decl {
                decl: test,
                loc: Vec::new(),
            }],
            ..CodegenInput::default()
        },
        ..Program::default()
    }
}

fn compiler(with_expect: bool) -> FakeCompiler {
    FakeCompiler {
        program: Some(program(with_expect)),
        ..FakeCompiler::default()
    }
}

#[test]
fn debug_builds_write_the_runner_and_index_normal_builds_do_not() {
    let tmp = tempfile::tempdir().unwrap();
    let p = project(tmp.path(), &[("src/main.march", SRC)]);
    let runner = tmp
        .path()
        .join("target/default/widgets/events/widgets_tests.txt");
    let index = tmp.path().join("target/default/widgets.tests.json");

    let normal = resolve_variant(&p.manifest, &VariantSpec::Default, false).unwrap();
    let report = build(&p, &normal, &pack(), &compiler(true), BuildMode::Write).unwrap();
    assert!(report.written, "{:?}", report.diagnostics);
    assert!(!runner.exists() && !index.exists());

    let debug = resolve_variant(&p.manifest, &VariantSpec::Default, true).unwrap();
    let report = build(&p, &debug, &pack(), &compiler(true), BuildMode::Write).unwrap();
    assert!(report.written, "{:?}", report.diagnostics);
    assert_eq!(
        fs::read_to_string(&runner).unwrap(),
        "id = widgets_tests.1\n"
    );
    let index = TestIndex::from_json(&fs::read_to_string(&index).unwrap()).unwrap();
    assert_eq!(index.command, "event widgets_tests.1");
    assert_eq!(index.tests[0].name, "Hello there");
    assert_eq!(index.tests[0].at.file, "src/main.march");
    assert_eq!(
        (
            index.tests[0].expects[0].line,
            index.tests[0].expects[0].column
        ),
        (2, 5)
    );

    // A normal build afterwards removes the runner from the mod folder.
    build(&p, &normal, &pack(), &compiler(true), BuildMode::Write).unwrap();
    assert!(!runner.exists());
}

#[test]
fn debug_build_without_tests_removes_the_old_index() {
    let tmp = tempfile::tempdir().unwrap();
    let p = project(tmp.path(), &[("src/main.march", SRC)]);
    let index = tmp.path().join("target/default/widgets.tests.json");
    let debug = resolve_variant(&p.manifest, &VariantSpec::Default, true).unwrap();
    build(&p, &debug, &pack(), &compiler(true), BuildMode::Write).unwrap();
    assert!(index.exists());
    let none = FakeCompiler {
        program: Some(Program::default()),
        ..FakeCompiler::default()
    };
    let report = build(&p, &debug, &pack(), &none, BuildMode::Write).unwrap();
    assert!(report.written, "{:?}", report.diagnostics);
    assert!(!index.exists());
}

#[test]
fn runner_hook_errors_stop_debug_builds() {
    let tmp = tempfile::tempdir().unwrap();
    let p = project(tmp.path(), &[("src/main.march", SRC)]);
    let debug = resolve_variant(&p.manifest, &VariantSpec::Default, true).unwrap();
    let report = build(&p, &debug, &pack(), &compiler(false), BuildMode::Write).unwrap();
    assert!(report.has_errors());
    assert_eq!(report.diagnostics[0].code, "E1315");
    assert!(!report.written);
}

fn load_pack() -> Result<Box<dyn GamePack>, String> {
    Ok(Box::new(FakePack {
        checks: Some(rules()),
        mod_dir: Some(std::env::temp_dir().join("march-fake-home/mods")),
        ..FakePack::default()
    }))
}

fn no_hint(_: &[String]) -> Vec<String> {
    Vec::new()
}

const PACKS: &[PackRegistration] = &[PackRegistration {
    id: "game",
    load: load_pack,
    game_version: "1.*",
    main_template: "",
    reload_hint: no_hint,
}];

fn session(root: &Path) -> Session<'static> {
    let opts = Options {
        project_dir: root.to_owned(),
        variant: VariantSpec::Default,
        debug: true,
        cache_dir: None,
        game_dir: Some(root.join("no-game")),
    };
    Session::open(&opts, PACKS).unwrap_or_else(|e| panic!("{e:?}"))
}

#[test]
fn session_reports_results_from_a_log() {
    let tmp = tempfile::tempdir().unwrap();
    let p = project(tmp.path(), &[("src/main.march", SRC)]);
    let s = session(tmp.path());
    let err = s
        .test_report(Path::new("nope.log"))
        .unwrap_err()
        .to_string();
    assert!(err.contains("march test"), "{err}");

    let debug = resolve_variant(&p.manifest, &VariantSpec::Default, true).unwrap();
    build(&p, &debug, &pack(), &compiler(true), BuildMode::Write).unwrap();
    let index = s.test_index().unwrap();
    let log = tmp.path().join("game.log");
    write(
        tmp.path(),
        "game.log",
        &format!(
            "[1][2]: MARCH_TEST BEGIN {0}\n[1][2]: MARCH_TEST widgets__Hello_there 1 FAIL\n[1][2]: MARCH_TEST END {0}\n",
            index.run_id
        ),
    );
    let report = s.test_report(&log).unwrap();
    assert!(report.same_build);
    assert_eq!(report.tests[0].expects, [Outcome::Fail]);
    assert!(s.test_report(&tmp.path().join("missing.log")).is_err());

    assert_eq!(
        test_log_path(&*s.pack).unwrap(),
        std::env::temp_dir().join("march-fake-home/logs/game.log")
    );
}
