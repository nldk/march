# MARCH Final Integration Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Plug the parser, checker and code generator into `march build`, `march preview` and `march lsp`, and prove the whole pipeline end to end with the example corpus and the HOI4 pack.

**Architecture:** New game-agnostic crate `crates/march-driver` owns the compile stage: parse project + library sources, load the pack's `lib/`, build `march_sema::CheckInput`, run `check`, run `march_codegen::generate`, and assemble a `CompileResult` (files, source map, diagnostics, IDs, default-language `LocFile`, `Program`). It exposes `Driver` (implements `march_build::compiler::Compiler`), `check_project` (reused by `march preview`) and `SemaSemantics` (implements `march_lsp::Semantics`). `march-cli/src/tools.rs` plugs the three in. The session registers the pack's `lib/` files in the project's `SourceDb` so their diagnostics render with paths.

**Tech Stack:** Rust 2024 workspace; existing crates; insta + tempfile for tests.

**Spec:** `docs/superpowers/specs/2026-11-30-march-design.md`; contracts `docs/contracts/01–04`.

## Global Constraints

- No `src/` file outside `march-hoi4` mentions `hoi4` (except `march-cli/src/packs.rs`); `march-driver` is core.
- Nothing is written when any error exists; exit code 1 on errors.
- Codegen's `CodegenInput::translations` stays empty (the build's translation step writes other languages; E0908 otherwise).
- CLI tests never depend on the real install: pass `--game-dir <non-install dir>` (degraded mode). The real-install test is `#[ignore]`.
- Never install into the real mod folder in tests (`--mod-dir <tmp>`).
- Keep CLI changes minimal (`tools.rs`, one-line call-site changes in `main.rs`) — two other agents edit the CLI and packs.
- Commits end with `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`.
- Finish: `cargo test --workspace`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`.

## Review Focus

1. Two files named the same in different folders (`src/a/x.march`, `src/b/x.march`) → distinct modules `a.x`, `b.x`, no E0203. Test in Task 1 (`module_paths_follow_folders`).
2. Parse errors in one file → still report checker diagnostics for others, exit 1, nothing written. Test in Task 4 (invalid corpus: `missing_semicolon_ambiguity`).
3. Game install folder that is not an install (`--game-dir /tmp/x`) → degraded mode with W0301 warnings, no error. Test in Task 4.
4. Rebuild with no change → no file rewritten, `march.ids.toml` byte-identical. Test in Task 5.
5. Pack lib diagnostics (a broken pack) render with the pack file path. Test in Task 1 (`pack_lib_files_are_registered`).

---

### Task 1: `march-driver` crate — compile stage

**Files:** Create `crates/march-driver/{Cargo.toml,src/lib.rs}`, `crates/march-driver/tests/driver.rs`; modify `crates/march-build/src/{source.rs,session.rs}` (Origin::PackLib, register pack lib), `crates/march-codegen/src/{lib.rs,assemble.rs}` (`CodegenOutput::loc`).

**Interfaces (Produces):**
```rust
pub enum GameSource { Detect, Install(Option<PathBuf>) }
pub struct Driver { pub game: GameSource }
impl Compiler for Driver { fn compile(..); fn compile_with_assets(..) }
pub struct Checked { pub output: march_sema::CheckOutput, pub parse_diagnostics: Vec<Diagnostic> }
pub fn module_path(rel_below_src: &str) -> String;          // "events/belgium.march" → "events.belgium"
pub fn check_project(project: &Project, variant: &Variant, pack: &dyn GamePack, game: GameData) -> Checked;
pub fn load_game_data(pack: &dyn GamePack, game: &GameSource) -> (GameData, Vec<Diagnostic>);
// march-build
Origin::PackLib { pack: String }; pub fn register_pack_lib(sources: &mut SourceDb, pack: &dyn GamePack);
// march-codegen
CodegenOutput { .., pub loc: Option<LocFile> }   // default-language file as written
```
Library modules: `<import name>.<module_path>` with import name = library key with `-` → `_`; origin `NameOrigin::library(name, version)`. Pack lib FileIds: the registered ones if present, else from `sources.files().len()`. `CompileResult.loc` = `CodegenOutput.loc`; `ids = Some(output.ids)`; `program = Some(output.program(mod_id))` when checking ran (even with errors: no, only without errors).

- [ ] Tests: `builds_event_files_and_loc` (tempdir project with an event → files contain `events/<id>_events.txt`, loc path, `loc` Some with `title` key); `module_paths_follow_folders`; `parse_and_check_errors_are_returned`; `pack_lib_files_are_registered`; `ids_are_returned`.
- [ ] FAIL → implement → PASS → commit.

### Task 2: CLI wiring — compiler, preview, LSP

**Files:** `crates/march-cli/{Cargo.toml,src/tools.rs,src/main.rs}`, `crates/march-driver/src/lsp.rs`, test `crates/march-driver/tests/lsp.rs`.

- `tools::compiler()` → `Driver { game: Detect }`; `tools::compiler_for(&Session)` → `Install(session.game_install)` used by `main.rs::build`.
- `checked_program(session)` → `check_project` with session game data; decls from `Item::Decl`.
- `SemaSemantics` (per-root cache of mod id, ids, libraries; game data loaded once per pack id via `detect_install`): diagnostics of `check`; `definition` via span index of declared items (cheap: top-level decl / fn / const names → spans) — optional.
- [ ] Tests: driver `lsp_reports_checker_diagnostics` (E0303 for `stability += 5` through `Semantics::check`); CLI tests in Task 3.

### Task 3: End-to-end CLI tests (`crates/march-cli/tests/e2e.rs`)

- [ ] `new_build_install`: `march new` → build (`--game-dir <empty>`) → `descriptor.mod`, `<id>.mod`, `events/<id>_events.txt` containing `add_namespace`, `localisation/english/*_l_english.yml` starting with BOM; `march install --mod-dir <tmp>`.
- [ ] `valid_corpus_builds`: all `examples/valid/*.march` in one project (per-file when names collide) → exit 0, no `error[`; insta snapshots of the focus tree file (focus_tree_basic) and events file (event_conditions).
- [ ] `invalid_corpus_fails`: each invalid file → exit 1, stderr contains its code, `target/` absent.
- [ ] `preview_has_focus_labels`; `unfired_event_warns_w1101` (+ `@allow(neverFired)` silences); `rebuild_is_stable` (second build writes nothing: mtimes unchanged; ids file stable; inserting an event in the middle keeps existing numbers).
- [ ] `#[ignore] real_install_corpus` (game data from `~/.local/share/Steam/.../Hearts of Iron IV`).

### Task 4: Integration bugs + track B gaps

- [ ] For each bug the e2e tests or a careful read of the generated script reveal: failing test in the owning crate, fix, commit.
- [ ] `extend var` non-zero defaults; runtime-arg temp variables scope (check, fix or document).

### Task 5: Contracts

- [ ] Contract 4 §1 (crate table: `march-driver`), §2 pipeline describing the real driver. Full verification; commit.
