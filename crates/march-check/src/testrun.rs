//! `march test` (spec §8.1), game-agnostic: the game pack's
//! [`TestRules`] say which construct declares tests and which hook writes
//! the in-game runner.
//!
//! - [`test_runner`] (debug builds): calls the runner hook once with every
//!   test and returns its output plus a [`TestIndex`] (written to
//!   `target/<variant>/<mod_id>.tests.json`, [`tests_file_name`]).
//! - [`parse_test_log`] + [`TestReport`]: read the results back from the
//!   game's log.
//!
//! **Log protocol.** The runner writes lines containing [`TEST_MARKER`]
//! followed by fields separated by whitespace or `|`; anything before the
//! marker (the game's `[time][date]: ` prefix) is ignored:
//!
//! ```text
//! MARCH_TEST BEGIN <run id>
//! MARCH_TEST <test id> <n> PASS|FAIL    (n = expect, from 1)
//! MARCH_TEST END <run id>
//! ```
//!
//! A run lasts from `BEGIN` to `END` (or the next `BEGIN`, or the end of
//! the log). Only the latest run is reported; other lines are ignored.

use crate::program::Program;
use march_codegen::{FnPlan, Item};
use march_diagnostics::{Diagnostic, FileId, LineIndex, Span};
use march_gamepack::GamePack;
use march_gamepack::checks::TestRules;
use march_ir::ir::{IrArg, IrDecl, Typed};
use march_ir::types::{Constness, Type};
use march_ir::{LoweringInput, LoweringOutput};
use march_pdx::{PdxValue, write_script};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};

/// Marks the runner's lines in the game's log.
pub const TEST_MARKER: &str = "MARCH_TEST";

/// A source file's shown path and text, for positions in the index.
#[derive(Debug, Clone, Copy)]
pub struct SourceText<'a> {
    pub display: &'a str,
    pub text: &'a str,
}

/// 1-based line and column in a source file (shown path).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourcePos {
    pub file: String,
    pub line: u32,
    pub column: u32,
}

impl std::fmt::Display for SourcePos {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}:{}:{}", self.file, self.line, self.column)
    }
}

/// One test as built.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TestEntry {
    /// Generated ID, as logged.
    pub id: String,
    /// Display name: the declaration's name as written.
    pub name: String,
    pub at: SourcePos,
    /// Where each `expect` is; expect `n` is `expects[n - 1]`.
    pub expects: Vec<SourcePos>,
}

/// `<mod_id>.tests.json`: the tests of the last debug build.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TestIndex {
    /// Logged by `BEGIN`/`END`; changes whenever the runner changes.
    pub run_id: String,
    pub runner_id: String,
    /// What the user types in game to run the tests.
    pub command: String,
    pub tests: Vec<TestEntry>,
}

impl TestIndex {
    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).expect("serialisable") + "\n"
    }

    pub fn from_json(text: &str) -> Result<TestIndex, serde_json::Error> {
        serde_json::from_str(text)
    }
}

/// `<mod_id>.tests.json`, next to the source map in `target/<variant>/`.
pub fn tests_file_name(mod_id: &str) -> String {
    format!("{mod_id}.tests.json")
}

/// FNV-1a, 32 bits: a short stable fingerprint.
fn fingerprint(text: &str) -> String {
    let mut hash: u32 = 0x811c_9dc5;
    for b in text.bytes() {
        hash ^= u32::from(b);
        hash = hash.wrapping_mul(0x0100_0193);
    }
    format!("{hash:08x}")
}

/// The name after the construct keyword in the declaration's source text
/// (attributes may come first): a string's content or an identifier.
fn written_name(text: &str, span: Span, keyword: &str) -> Option<String> {
    let src = text.get(span.start as usize..(span.end as usize).min(text.len()))?;
    let is_word = |c: char| c.is_alphanumeric() || c == '_';
    let mut from = 0;
    let rest = loop {
        let i = from + src[from..].find(keyword)?;
        let before_ok = src[..i].chars().next_back().is_none_or(|c| !is_word(c));
        let after = &src[i + keyword.len()..];
        if before_ok && after.starts_with(char::is_whitespace) {
            break after.trim_start();
        }
        from = i + keyword.len();
    };
    if let Some(quoted) = rest.strip_prefix('"') {
        let mut out = String::new();
        let mut chars = quoted.chars();
        while let Some(c) = chars.next() {
            match c {
                '"' => return Some(out),
                '\\' => out.push(chars.next()?),
                c => out.push(c),
            }
        }
        return None;
    }
    let name: String = rest.chars().take_while(|&c| is_word(c)).collect();
    (!name.is_empty()).then_some(name)
}

struct Positions<'a> {
    sources: &'a BTreeMap<FileId, SourceText<'a>>,
    program: &'a Program,
    lines: HashMap<FileId, LineIndex>,
}

impl Positions<'_> {
    fn pos(&mut self, span: Span) -> SourcePos {
        let source = self.sources.get(&span.file);
        let file = source
            .map(|s| s.display.to_owned())
            .or_else(|| self.program.code.files.get(&span.file).cloned())
            .unwrap_or_else(|| "?".to_owned());
        let (line, column) = match source {
            Some(s) => self
                .lines
                .entry(span.file)
                .or_insert_with(|| LineIndex::new(s.text))
                .line_col(span.start),
            None => (0, 0),
        };
        SourcePos { file, line, column }
    }
}

/// The runner for every top-level `rules.construct` declaration (inlined
/// calls replaced as code generation does) and the index of the tests.
/// `Ok(None)`: the program has no tests. `Err`: the runner hook's
/// diagnostics, or E1203 when the pack has no such hook.
pub fn test_runner(
    program: &Program,
    pack: &dyn GamePack,
    rules: &TestRules,
    sources: &BTreeMap<FileId, SourceText>,
) -> Result<Option<(LoweringOutput, TestIndex)>, Vec<Diagnostic>> {
    let decls: Vec<&IrDecl> = program
        .code
        .items
        .iter()
        .filter_map(|i| match i {
            Item::Decl { decl, .. } => Some(decl),
            _ => None,
        })
        .collect();
    let tests: Vec<&IrDecl> = decls
        .iter()
        .copied()
        .filter(|d| d.construct == rules.construct)
        .collect();
    let Some(first) = tests.first() else {
        return Ok(None);
    };
    let Some(hook) = pack.hook(&rules.runner_hook) else {
        return Err(vec![Diagnostic::error(
            "E1203",
            format!(
                "game pack `{}` has no lowering hook `{}` (test runner)",
                pack.id(),
                rules.runner_hook
            ),
            first.span,
        )]);
    };
    let (plan, _) = FnPlan::new(&program.code.functions, &decls);
    let mod_id = &program.code.mod_id;
    let runner_id = rules.runner_id(mod_id);
    let runner = |run: &str| {
        let mut decl = IrDecl {
            form: Default::default(),
            construct: rules.runner_hook.clone(),
            generated_id: runner_id.clone(),
            for_target: None,
            for_scope: None,
            fields: BTreeMap::new(),
            clauses: BTreeMap::new(),
            blocks: BTreeMap::new(),
            children: tests.iter().map(|t| plan.inline_decl(t)).collect(),
            layout: None,
            span: first.span,
        };
        decl.fields.insert(
            "run".to_owned(),
            Typed {
                node: IrArg::Const(PdxValue::Str(run.to_owned())),
                ty: Type::String,
                constness: Constness::Const,
                span: first.span,
            },
        );
        hook.lower(&LoweringInput {
            decl,
            loc: Vec::new(),
            mod_id: mod_id.clone(),
            build: Default::default(),
        })
    };
    // The run ID fingerprints the tests and the runner written without it.
    let draft = runner("")?;
    let text: String = tests
        .iter()
        .map(|t| format!("{}\n", t.generated_id))
        .chain(
            draft
                .files
                .iter()
                .map(|f| format!("{}\n{}", f.path, write_script(&f.nodes))),
        )
        .collect();
    let run_id = fingerprint(&text);
    let output = runner(&run_id)?;

    let mut positions = Positions {
        sources,
        program,
        lines: HashMap::new(),
    };
    let prefix = format!("{mod_id}__");
    let entries = tests
        .iter()
        .map(|t| TestEntry {
            id: t.generated_id.clone(),
            name: sources
                .get(&t.span.file)
                .and_then(|s| written_name(s.text, t.span, &rules.construct))
                .unwrap_or_else(|| {
                    let id = &t.generated_id;
                    id.strip_prefix(&prefix).unwrap_or(id).to_owned()
                }),
            at: positions.pos(t.span),
            expects: t
                .children
                .iter()
                .filter(|c| c.construct == rules.expect)
                .map(|c| positions.pos(c.span))
                .collect(),
        })
        .collect();
    Ok(Some((
        output,
        TestIndex {
            run_id,
            runner_id,
            command: rules.command(mod_id),
            tests: entries,
        },
    )))
}

/// One run of the tests in the log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TestRun {
    pub run_id: String,
    /// `END` was logged.
    pub complete: bool,
    /// `(test id, expect n)` → passed. A repeated line wins.
    pub results: BTreeMap<(String, u32), bool>,
}

/// The marker's fields on a log line, if it has the marker.
fn fields(line: &str) -> Option<Vec<&str>> {
    let at = line.find(TEST_MARKER)?;
    let rest = &line[at + TEST_MARKER.len()..];
    if !rest.is_empty() && !rest.starts_with(|c: char| c.is_whitespace() || c == '|') {
        return None;
    }
    Some(
        rest.split(|c: char| c.is_whitespace() || c == '|')
            .filter(|f| !f.is_empty())
            .collect(),
    )
}

/// Every run in the log, in order. Malformed lines are ignored.
pub fn parse_test_log(text: &str) -> Vec<TestRun> {
    let mut runs: Vec<TestRun> = Vec::new();
    let mut open = false;
    for line in text.lines() {
        let Some(f) = fields(line) else {
            continue;
        };
        match f.as_slice() {
            ["BEGIN", run] => {
                runs.push(TestRun {
                    run_id: (*run).to_owned(),
                    complete: false,
                    results: BTreeMap::new(),
                });
                open = true;
            }
            ["END", run] if open => {
                let current = runs.last_mut().expect("open run");
                if current.run_id == *run {
                    current.complete = true;
                    open = false;
                }
            }
            [test, n, verdict] if open => {
                let Ok(n) = n.parse::<u32>() else { continue };
                let pass = match *verdict {
                    "PASS" => true,
                    "FAIL" => false,
                    _ => continue,
                };
                if n > 0 {
                    let current = runs.last_mut().expect("open run");
                    current.results.insert(((*test).to_owned(), n), pass);
                }
            }
            _ => {}
        }
    }
    runs
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Pass,
    Fail,
    NotRun,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TestOutcome {
    pub entry: TestEntry,
    /// One per expect, in order.
    pub expects: Vec<Outcome>,
}

impl TestOutcome {
    /// Fail if any expect failed, else not run if any did not run.
    pub fn outcome(&self) -> Outcome {
        if self.expects.contains(&Outcome::Fail) {
            Outcome::Fail
        } else if self.expects.contains(&Outcome::NotRun) {
            Outcome::NotRun
        } else {
            Outcome::Pass
        }
    }
}

/// The latest run of the log against the built tests.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TestReport {
    /// `None`: no run in the log.
    pub run: Option<TestRun>,
    /// The run's ID is the index's (the log is from this build).
    pub same_build: bool,
    /// In index order.
    pub tests: Vec<TestOutcome>,
    /// Test IDs the run logged that the index does not have.
    pub unknown: Vec<String>,
}

impl TestReport {
    pub fn new(index: &TestIndex, runs: &[TestRun]) -> TestReport {
        let run = runs.last().cloned();
        let tests = index
            .tests
            .iter()
            .map(|t| TestOutcome {
                entry: t.clone(),
                expects: (1..=t.expects.len() as u32)
                    .map(
                        |n| match run.as_ref().and_then(|r| r.results.get(&(t.id.clone(), n))) {
                            Some(true) => Outcome::Pass,
                            Some(false) => Outcome::Fail,
                            None => Outcome::NotRun,
                        },
                    )
                    .collect(),
            })
            .collect();
        let mut unknown: Vec<String> = run
            .iter()
            .flat_map(|r| r.results.keys())
            .filter(|(id, _)| !index.tests.iter().any(|t| &t.id == id))
            .map(|(id, _)| id.clone())
            .collect();
        unknown.dedup();
        TestReport {
            same_build: run.as_ref().is_some_and(|r| r.run_id == index.run_id),
            run,
            tests,
            unknown,
        }
    }

    /// A run exists and every expect passed.
    pub fn ok(&self) -> bool {
        self.run.is_some() && self.tests.iter().all(|t| t.outcome() == Outcome::Pass)
    }

    fn count(&self, outcome: Outcome) -> usize {
        self.tests.iter().filter(|t| t.outcome() == outcome).count()
    }

    /// The report for the terminal, one line per test.
    pub fn render(&self) -> String {
        let Some(run) = &self.run else {
            return "No test run found in the log.\n".to_owned();
        };
        let mut out = String::new();
        for t in &self.tests {
            let label = match t.outcome() {
                Outcome::Pass => "PASS   ",
                Outcome::Fail => "FAIL   ",
                Outcome::NotRun => "NOT RUN",
            };
            out += &format!("{label}  {}  ({})\n", t.entry.name, t.entry.at);
            let none_ran = t.expects.iter().all(|e| *e == Outcome::NotRun);
            for (i, e) in t.expects.iter().enumerate() {
                let what = match e {
                    Outcome::Fail => "failed",
                    Outcome::NotRun if !none_ran => "did not run",
                    _ => continue,
                };
                out += &format!(
                    "         expect {} {what}  ({})\n",
                    i + 1,
                    t.entry.expects[i]
                );
            }
        }
        if !self.unknown.is_empty() {
            out += &format!(
                "note: the log has results for tests this build does not have: {}\n",
                self.unknown.join(", ")
            );
        }
        if !run.complete {
            out += "note: the run did not finish (no END line); the game may have stopped at a script error (see `march log`)\n";
        }
        if !self.same_build {
            out += &format!(
                "note: the run was made by another build of the tests (run {}); install this build, restart the game and run the tests again\n",
                run.run_id
            );
        }
        out += &format!(
            "{} tests: {} passed, {} failed, {} not run\n",
            self.tests.len(),
            self.count(Outcome::Pass),
            self.count(Outcome::Fail),
            self.count(Outcome::NotRun)
        );
        out
    }
}
