# Track I — `march test` Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** `test "…" for BEL { setup { … } expect { … } }` declarations become one in-game runner event (debug builds only) that logs PASS/FAIL per expect to `game.log`; `march test --results` reads the log and reports per test with source locations.

**Architecture:** Tests are a HOI4 pack construct (no core syntax). Lowering hooks see one declaration at a time, but a runner must list every test, so the per-test `test`/`expect` hooks produce nothing and the build — in debug builds only — calls the pack's `testRunner` hook once with a synthetic declaration whose children are all tests (names and paths come from pack data `checks.toml [tests]`, so the core stays game-agnostic). Tests therefore cannot ship in a normal build. The build also writes `target/<variant>/<mod_id>.tests.json` (test ids → name, source positions, run id, console command). A game-agnostic results module in `march-check` parses `game.log` lines carrying the `MARCH_TEST` marker.

**Tech Stack:** Rust workspace; `march-ir`, `march-codegen` (`lower_effects`/`lower_trigger`, `FnPlan::inline_decl`), `march-gamepack::checks::CheckRules`, `serde_json`, `clap`.

**Spec:** `docs/superpowers/specs/2026-11-30-march-design.md` §8.1; contracts 1 §8, 2 §5–§7, 4 §4.

## Global Constraints

- No `src/` file outside `march-hoi4` (and `march-cli/src/packs.rs`) may contain the string `hoi4` (`core_is_game_agnostic.rs`).
- Do not touch `march-sema`, the parser, IR or construct-schema types.
- `march-build` / `march-cli` changes are small and additive.
- Tests never appear in a non-debug build's output.
- Log protocol (core-defined): a line containing `MARCH_TEST` followed by fields separated by whitespace or `|`: `MARCH_TEST BEGIN <run>`, `MARCH_TEST END <run>`, `MARCH_TEST <test id> <n> PASS|FAIL` (n = 1-based expect index). The HOI4 hook writes spaces: the 1.20 `log` docs say `category|log` selects a category, so `|` inside the message is avoided.
- Console command (1.20 `console_commands_documentation.md`: `event` — "Arguments: event id, <Target Country Tag>"): `event <mod_id>_tests.1`.
- Finish green: `cargo test --workspace`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`.

## Review Focus

- Test without any `expect` → error E1315 (a test that checks nothing would always "pass"): runner hook test.
- Log written by an older build (run id differs from the index) → report still printed with a note: results test.
- Run that never logged `END` (game crashed / script error mid-run) → reported as incomplete; missing expects are NOT RUN: results test.
- Log lines with timestamps `[14:02:11][1936.01.01.12]: ` and malformed `MARCH_TEST` lines (missing fields, bad n) → ignored without panic: parser test.
- Test with no `for` target → its checks run in the scope the runner was fired for (no scope block): runner hook test.

---

### Task 1: Construct + no-op hooks

**Files:** Create `packs/hoi4/lib/test.march`; modify `crates/march-hoi4/src/lib.rs` (hooks `test`, `expect` → `event::ChildHook`); modify `crates/march-hoi4/tests/lib_files.rs`, `lib_parses.rs` (`checked >= 3`).

```
construct test for Country {
    name id prefixed
    block setup: effect
    child expect many
    lower with hook "test"
}
construct expect {
    name none
    body: trigger
    lower with hook "expect"
}
```

- [ ] Add `("test", "construct test for Country {", "test")`, `("expect", "construct expect {", "expect")` to `lib_files_declare_constructs`, and needles `child expect many`, `block setup: effect`; run → FAIL.
- [ ] Write the file and hook registrations; run `cargo test -p march-hoi4 --test lib_files --test lib_parses` → PASS. Commit.

### Task 2: `[tests]` rules + runner hook

**Files:** Modify `crates/march-gamepack/src/checks.rs` (`pub tests: Option<TestRules>`), `packs/hoi4/checks.toml`; create `crates/march-hoi4/src/testing.rs`; test `crates/march-hoi4/tests/testing.rs`.

**Interfaces — Produces:**
```rust
pub struct TestRules { pub construct: String, pub expect: String, pub runner_hook: String,
    pub runner_id: String /* "{mod_id}_tests.1" */, pub command: String /* "event {runner_id}" */,
    pub log: String /* relative to the parent of the user mod folder */ }
```
Hook `testRunner` input: `decl.generated_id` = runner id, `decl.fields["run"]` = `Str(run id)`, `decl.children` = test decls (blocks `setup`, children `expect` with `blocks["body"]` trigger). Output: one file `events/<mod_id>_tests.txt`: `add_namespace = <namespace of runner id>` then a `country_event` with `id`, `hidden = yes`, `is_triggered_only = yes`, `immediate = { log BEGIN; per test: [<target> = {] setup; per expect `if = { limit = { … } log = "… PASS" } else = { log = "… FAIL" }` [}]; log END }`. Target: `scope_keys` nesting; none → inline.

- [ ] Test `runner_snapshot_one_test` (setup `add_political_power = 50`, 2 expects, target BEL) → exact text; `runner_without_target_runs_inline`; `test_without_expect_is_e1315`; rules parse test in `checks.rs` and `Hoi4Pack::bundled().check_rules().unwrap().tests` present. Run → FAIL.
- [ ] Implement; run → PASS. Commit.

### Task 3: Index + runner generation in `march-check`

**Files:** Create `crates/march-check/src/testrun.rs` (export from `lib.rs`); test `crates/march-check/tests/testrun.rs` (with a fake pack whose `testRunner` hook records the decl).

**Interfaces — Produces:**
```rust
pub const TEST_MARKER: &str = "MARCH_TEST";
pub struct SourceText<'a> { pub display: &'a str, pub text: &'a str }
#[derive(Serialize, Deserialize)] pub struct SourcePos { pub file: String, pub line: u32, pub column: u32 }
#[derive(Serialize, Deserialize)] pub struct TestEntry { pub id: String, pub name: String, pub at: SourcePos, pub expects: Vec<SourcePos> }
#[derive(Serialize, Deserialize)] pub struct TestIndex { pub run_id: String, pub runner_id: String, pub command: String, pub tests: Vec<TestEntry> }
impl TestIndex { pub fn to_json(&self) -> String; pub fn from_json(&str) -> Result<Self, serde_json::Error> }
pub fn tests_file_name(mod_id: &str) -> String; // "<mod_id>.tests.json"
pub fn test_runner(program: &Program, pack: &dyn GamePack, rules: &TestRules,
    sources: &BTreeMap<FileId, SourceText>) -> Result<Option<(LoweringOutput, TestIndex)>, Vec<Diagnostic>>;
```
`None` when the program has no top-level `rules.construct` decls. Tests are inlined with `FnPlan::new(functions, top-level decls).inline_decl`. Run id = 8 hex digits FNV-1a of the runner script produced with an empty run id. Name = the string/identifier after the keyword at the decl span, else the id without `<mod_id>__`.

- [ ] Tests: `index_names_positions_and_command`, `no_tests_no_runner`, `run_id_is_stable_and_in_the_runner`. Run → FAIL. Implement → PASS. Commit.

### Task 4: Results parser + report

**Files:** same module; tests in `crates/march-check/tests/testrun.rs`.

**Interfaces — Produces:**
```rust
pub struct TestRun { pub run_id: String, pub complete: bool, pub results: BTreeMap<(String, u32), bool> }
pub fn parse_test_log(text: &str) -> Vec<TestRun>;
pub enum Outcome { Pass, Fail, NotRun }
pub struct TestOutcome { pub entry: TestEntry, pub expects: Vec<Outcome> }
pub struct TestReport { pub run: Option<TestRun>, pub same_build: bool, pub tests: Vec<TestOutcome>, pub unknown: Vec<String> }
impl TestReport { pub fn new(index: &TestIndex, runs: &[TestRun]) -> Self; pub fn ok(&self) -> bool; pub fn render(&self) -> String; }
```
Latest run = last BEGIN. `ok` = a run exists, no FAIL, no NOT RUN.

- [ ] Tests: timestamps, two runs latest wins, missing test = NOT RUN, malformed lines ignored, incomplete run, different build note, render text. FAIL → implement → PASS. Commit.

### Task 5: Build + session + CLI

**Files:** `crates/march-build/src/build.rs` (debug-only runner + index), `crates/march-build/src/checks.rs` (`Session::test_index`, `game_log_path`, `test_report`), `crates/march-cli/src/main.rs` (`Cmd::Test`); tests `crates/march-build/tests/checks.rs` (FakePack gains `hooks`), `crates/march-cli/tests/cli.rs`.

- [ ] Build test: debug build writes `events/widgets_tests.txt` + `widgets.tests.json`; non-debug build writes neither. CLI tests: `march test --results --log F` with fixture index + log → stdout report, exit 1 on FAIL, 0 on all pass, 1 when no index; `march test` → E0906. FAIL → implement → PASS. Commit.

### Task 6: Docs + final verification

- [ ] Contract 2 (`test`/`expect` constructs, `testRunner` hook, `[tests]` rules), contract 4 (E1315, `march-check` row, log protocol), contract 3 §6 (`<mod_id>.tests.json`). Run workspace tests, clippy, fmt. Commit.
