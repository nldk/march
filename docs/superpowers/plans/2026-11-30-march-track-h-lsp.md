# Track H: Language Server and VS Code Extension Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** `march lsp` — a synchronous LSP server (syntax + game pack data, no type checker yet) — plus a thin VS Code extension with a TextMate grammar that launches it.

**Architecture:** New crate `march-lsp`. `server.rs` owns the `lsp-server` message loop and LSP type conversion; `analysis.rs` owns all knowledge (open documents, project files, parsed ASTs, symbol index, pack info) and answers queries in byte offsets; `position.rs` converts byte offsets ⇄ LSP UTF-16 positions. A `Semantics` trait in `analysis.rs` is the seam where `march_sema::check` plugs in later. The CLI plugs the server in through `march_build::tools::LanguageServer`, handing it the CLI's pack registry so the crate never names a game.

**Tech Stack:** Rust 2024, `lsp-server` 0.7, `lsp-types` 0.95 (uses `url::Url`, which has `to_file_path`/`from_file_path`), `serde_json`; VS Code extension in TypeScript with `vscode-languageclient` 9.

**Spec:** `docs/superpowers/specs/2026-11-30-march-design.md` §11; contracts 1 (§2 lexical, §4 attributes, §8 constructs) and 4.

## Global Constraints

- `crates/march-lsp/src/**` must not contain the string `hoi4` (case-insensitive; enforced by `crates/march-cli/tests/core_is_game_agnostic.rs`). Game data only via `GamePack::data()` and `GamePack::lib_dir()`.
- Edits only in: `crates/march-lsp` (new), `editors/vscode` (new), `crates/march-cli/src/tools.rs`, `crates/march-cli/tests/*`, `crates/march-cli/Cargo.toml`, root `Cargo.toml`, contract 4 table.
- LSP positions are UTF-16 code units; a leading BOM is not a column; `\r\n`, `\n`, lone `\r` each end a line (same rule as `march_diagnostics::LineIndex`).
- Keywords (contract 1 §2.3, exhaustive): `import pub let var const effect trigger comptime fn class extend construct extern static assert if else for in where while return true false paradox this`.
- Attributes (contract 1 §4): `id layout renamedFrom deprecated allow debugOnly inline scriptedEffect if file`.
- No new diagnostic codes expected (E14xx reserved if needed).
- `cargo test --workspace`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check` green at the end. Commits end with `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`.

## Review Focus

1. Stale/out-of-range positions from the client (position past end of line or file, inside a surrogate pair) — must clamp, never panic. Test in Task 1.
2. Requests for a URI that was never opened and is not in any project (hover/completion/definition on an unknown file) — must answer `null`/empty, not crash. Test in Task 2.
3. A file outside any `mod.toml` project — still gets parse diagnostics, formatting, symbols, and pack data from the first registered pack. Test in Task 6.
4. Formatting a file with syntax errors — returns no edits (not an error response that VS Code shows as a popup). Test in Task 2.
5. Pack fails to load or has no `lib/` folder — server still runs with keyword/attribute completion only. Test in Task 3.

---

### Task 1: Crate skeleton and UTF-16 position mapping

**Files:**
- Create: `crates/march-lsp/Cargo.toml`, `crates/march-lsp/src/lib.rs`, `crates/march-lsp/src/position.rs`
- Modify: root `Cargo.toml` (workspace deps `lsp-server = "0.7"`, `lsp-types = "0.95"`, `march-lsp = { path = "crates/march-lsp" }`)

**Interfaces:**
- Produces: `pub struct LineMap` with `LineMap::new(text: &str)`, `fn position(&self, offset: u32) -> lsp_types::Position`, `fn offset(&self, pos: Position) -> u32`, `fn range(&self, start: u32, end: u32) -> lsp_types::Range`, `fn end(&self) -> Position`.

- [ ] **Step 1: Unit tests in `position.rs`**: `"aé日本x"` offset of `x` (byte 9) → character 4; `"😀x"` offset 4 → character 2; BOM file `"\u{feff}ab"` offset 3 → (0,0); CRLF `"a\r\nb"` offset 3 → (1,0); lone CR; `offset` round-trips each of those; `offset(Position{line:0, character:99})` clamps to end of line (before the newline); line past end → text length; character inside a surrogate pair snaps to the char start.
- [ ] **Step 2: Run `cargo test -p march-lsp position`, expect compile failure.**
- [ ] **Step 3: Implement `LineMap`** (line starts like `LineIndex`; UTF-16 counting over `text[line_start..offset]`, skipping `\u{feff}`).
- [ ] **Step 4: Tests pass.**
- [ ] **Step 5: Commit** `feat(lsp): crate skeleton and UTF-16 position mapping`.

### Task 2: Server loop, document sync, parse diagnostics, formatting

**Files:**
- Create: `crates/march-lsp/src/server.rs`, `crates/march-lsp/src/analysis.rs`, `crates/march-lsp/tests/common/mod.rs`, `crates/march-lsp/tests/lsp.rs`

**Interfaces:**
- Consumes: `LineMap`.
- Produces:
  - `pub struct Config { pub packs: &'static [march_build::session::PackRegistration] }`
  - `pub fn run(connection: lsp_server::Connection, config: Config) -> Result<(), String>` — performs `initialize`, the main loop, and returns after `shutdown`/`exit`.
  - `pub struct MarchLanguageServer { pub packs: &'static [PackRegistration] }` implementing `march_build::tools::LanguageServer` via `Connection::stdio()` + `run`.
  - `analysis::Analysis` with `open(path, text)`, `change(path, text)`, `close(path)`, `file_of(path) -> Option<FileId>`, `text(FileId) -> &str`, `diagnostics(FileId) -> Vec<Diagnostic>` (parser + `Semantics`), `format(FileId) -> Option<String>`.
  - Test helper `common::Client` with `start(config) -> Client`, `request<R: lsp_types::request::Request>(params) -> R::Result`, `notify<N>(params)`, `wait_diagnostics(uri) -> PublishDiagnosticsParams`, `open(uri, text)`, `shutdown()`.
- Capabilities: full text sync (`TextDocumentSyncKind::FULL`), `documentFormattingProvider`, plus the ones later tasks add. Diagnostics are published for dirty files when the receiver queue is empty (debounce by draining).

- [ ] **Step 1: Tests in `tests/lsp.rs`**:
  - `diagnostics_use_utf16_columns`: open `"// é 日本\nconst s = \"日本é\" }\n"` (error token `}` after non-ASCII text on the same line); assert the first diagnostic has `code == "E0102"`, `source == "march"`, `severity == ERROR` and range start `(1, 16)` (UTF-16; the byte column would be 21).
  - `diagnostics_clear_after_fix`: change to valid text → empty diagnostics list.
  - `formatting_returns_whole_document_edit`: open `"effect a() {\npoliticalPower += 1\n}\n"` → one `TextEdit` with range (0,0)–end and `new_text == "effect a() {\n    politicalPower += 1\n}\n"`.
  - `formatting_with_syntax_error_returns_no_edits` (Review Focus 4).
  - `requests_on_unknown_uri_return_null` (Review Focus 2): hover/definition on never-opened URI → `None`.
- [ ] **Step 2: Run, expect failure.**
- [ ] **Step 3: Implement `server.rs` and the document part of `analysis.rs`.** Convert `march_diagnostics::Diagnostic` → `lsp_types::Diagnostic`: severity map (Note → Information), `code` string, message plus `\nhelp: …` when present, secondary labels → `related_information` (same file only).
- [ ] **Step 4: Tests pass.**
- [ ] **Step 5: Commit** `feat(lsp): document sync, parse diagnostics and formatting`.

### Task 3: Pack info and completion

**Files:**
- Create: `crates/march-lsp/src/pack.rs`, `crates/march-lsp/src/completion.rs`, `crates/march-lsp/tests/fixtures/pack_lib/constructs.march`
- Modify: `analysis.rs`, `server.rs`, `tests/common/mod.rs`, `crates/march-lsp/Cargo.toml` (dev-dep `march-hoi4`)

**Interfaces:**
- Produces: `pack::PackInfo { pub id: String, pub data: PackData, pub constructs: Vec<ConstructInfo>, pub lib_files: Vec<(PathBuf, String)> }` built by `PackInfo::load(pack: &dyn GamePack) -> PackInfo` (parses `lib_dir/**/*.march`, collects `ItemKind::Construct`); `ConstructInfo { keyword, fields: Vec<(String, String)>, clauses: Vec<String>, blocks: Vec<String>, children: Vec<String>, span, path }`.
- `completion::complete(analysis, file, offset) -> Vec<lsp_types::CompletionItem>`; contexts: after `@` → attributes only; after `.` → effects/triggers/properties/links/iterators; otherwise keywords, construct keywords, effects, triggers, properties, scope and enum type names, project symbols, plus fields/clauses/blocks/children of the innermost enclosing declaration's construct.
- Test pack (tests only): `common::test_packs()` returning a `PackRegistration` whose `load` wraps `march_hoi4::Hoi4Pack::bundled()` and overrides `lib_dir` with the bundled `lib/` when it holds `.march` files, else `tests/fixtures/pack_lib` (declares `event`, `option`, `focusTree`, `focus` constructs per contract 1 §8.4).

- [ ] **Step 1: Tests**: `completion_has_properties_and_constructs` (labels contain `politicalPower`, `event`, `addPoliticalPower`, `if`); `completion_after_at_lists_attributes` (contains `layout`, not `event`); `completion_inside_event_offers_schema_fields` (contains `title`, `option`); `completion_without_pack_still_offers_keywords` (registration whose `load` returns `Err`) — Review Focus 5.
- [ ] **Step 2: Run, expect failure.**
- [ ] **Step 3: Implement**; pack loaded lazily per pack id, chosen by `mod.game` (or the first registration outside projects); load errors are logged via `window/logMessage` once.
- [ ] **Step 4: Tests pass.**
- [ ] **Step 5: Commit** `feat(lsp): completion from keywords, constructs and pack data`.

### Task 4: Hover

**Files:** Create `crates/march-lsp/src/hover.rs`; modify `analysis.rs`, `server.rs`, `tests/lsp.rs`.

**Interfaces:**
- Consumes: `PackInfo`, symbol index (Task 5 adds project symbols; hover of project symbols lands there).
- Produces: `hover::hover(analysis, file, offset) -> Option<(String /*markdown*/, (u32, u32) /*ident range*/)>`; `analysis::ident_at(text, offset) -> Option<(u32, u32, &str)>` (via `march_syntax::lexer::lex`, ident or keyword token containing or ending at offset).

- [ ] **Step 1: Tests**: `hover_effect_shows_description` — file `effect a() {\n    addPoliticalPower(5)\n}`, hover inside `addPoliticalPower` → markdown contains `addPoliticalPower(value: Int)`, `add_political_power`, `Add political power to the country.`; `hover_property` on `stability` → contains `Percent` and `Country`; `hover_construct_keyword` on `event` → contains `construct event`.
- [ ] **Step 2–4: fail, implement, pass.**
- [ ] **Step 5: Commit** `feat(lsp): hover for effects, triggers, properties and constructs`.

### Task 5: Symbol index and document outline

**Files:** Create `crates/march-lsp/src/symbols.rs`; modify `analysis.rs`, `server.rs`, `tests/lsp.rs`.

**Interfaces:**
- Produces: `symbols::Symbol { name: String, detail: String, kind: SymKind, span: Span, name_span: Span, children: Vec<Symbol> }`, `SymKind { Function, Class, Const, Construct, Declaration, Extern, ExtendVar, Extend }`; `symbols::collect(file: &ast::SourceFile, text: &str) -> Vec<Symbol>` (walks items, cond groups, class/extend entries, nested generic decls in bodies and statements; declarations named by string get the string's text as name; unnamed declarations get the keyword). `detail` = keyword or header text (e.g. `effect giveFactories(state: State, amount: Int = 1)`).

- [ ] **Step 1: Test** `outline_of_focus_tree_basic`: open `examples/valid/focus_tree_basic.march`, request `textDocument/documentSymbol` → nested response: one root `Belgium` (detail `focusTree`) with children `Industry, Factories, Neutrality, Alliance, Fortify` (detail `focus`). Kinds: declarations → `SymbolKind::OBJECT`, functions → `FUNCTION`, classes → `CLASS`, consts → `CONSTANT`, constructs → `STRUCT`, externs → `VARIABLE`, extend vars → `PROPERTY`, extend → `NAMESPACE`); also `outline_of_functions_example` root names `giveFactories, isStrong, cost, smallBoost, bigBoost, StrongBelgium, CostDemo`, and `hover_project_function` shows its header.
- [ ] **Step 2–4: fail, implement, pass.**
- [ ] **Step 5: Commit** `feat(lsp): document symbols`.

### Task 6: Project discovery and go-to-definition

**Files:** Create `crates/march-lsp/src/workspace.rs`; modify `analysis.rs`, `server.rs`, `tests/lsp.rs`.

**Interfaces:**
- Produces: `workspace::discover(path: &Path) -> Option<ProjectFiles>` where `ProjectFiles { root: PathBuf, game: Option<String>, files: Vec<(PathBuf, String)> }` — `find_root` from the file's folder, then `Project::load` (own + library sources); if that fails, walk `root/src` for `*.march`. `Analysis::definition(file, offset) -> Vec<(PathBuf, Span)>`: `Semantics::definition` first, else every index symbol (project, libraries, pack lib constructs) named like the identifier, same-file matches first; symbols of kind `Declaration` only match identifier names, not string names.
- Paths are canonicalised (`fs::canonicalize`, falling back to the given path) before use as keys.

- [ ] **Step 1: Tests**: `definition_across_files` — temp project (`mod.toml` written by `march_build::new::new_project` or a hand-written minimal manifest with `[mod] name id version game="<test pack id>" game_version`), `src/lib.march` with `effect boost() {\n    politicalPower += 1\n}`, `src/main.march` using `boost()` inside an effect; open only `main.march`; definition at `boost` → `Location` with `src/lib.march` URI and range of the name `boost` (line 0, chars 7–12). `definition_of_construct_keyword_goes_to_pack_lib`. `file_outside_project_gets_diagnostics` (Review Focus 3).
- [ ] **Step 2–4: fail, implement, pass.** Opened files in a project replace the disk text; `didClose` reverts to disk text.
- [ ] **Step 5: Commit** `feat(lsp): project discovery and go-to-definition`.

### Task 7: Semantic tokens

**Files:** Create `crates/march-lsp/src/semantic.rs`; modify `server.rs`, `tests/lsp.rs`.

**Interfaces:** `semantic::tokens(analysis, file) -> Vec<lsp_types::SemanticToken>` over identifier tokens only (TextMate handles the lexical layer): legend `[keyword, function, property, type, decorator, class, variable]`; construct keywords → `keyword`, effects/triggers/project functions → `function`, properties/links → `property`, scope/enum types → `type`, `@name` → `decorator`, project classes → `class`. Others unclassified (omitted).

- [ ] **Step 1: Test** `semantic_tokens_classify_identifiers` on `event E for Country BEL {\n    option "a" { politicalPower += 1 }\n}`: decoded tokens include (`event`, keyword), (`Country`, type), (`option`, keyword), (`politicalPower`, property). Positions in UTF-16.
- [ ] **Step 2–4: fail, implement, pass.**
- [ ] **Step 5: Commit** `feat(lsp): semantic tokens for identifiers`.

### Task 8: Plug into the CLI

**Files:** Modify `crates/march-cli/src/tools.rs` (`language_server()` → `Some(Box::new(march_lsp::MarchLanguageServer { packs: crate::packs::packs() }))`), `crates/march-cli/Cargo.toml`, `crates/march-cli/tests/cli.rs`.

- [ ] **Step 1: Replace** `lsp_says_it_is_not_available_yet` with `lsp_answers_initialize_and_exits`: spawn `march lsp`, write `Content-Length`-framed `initialize`, `initialized`, `shutdown`, `exit`; assert exit status 0 and stdout contains `"capabilities"` and `"documentFormattingProvider"`.
- [ ] **Step 2–4: fail, implement, pass.**
- [ ] **Step 5: Commit** `feat(cli): march lsp runs the language server`.

### Task 9: VS Code extension

**Files:** Create `editors/vscode/{package.json, tsconfig.json, language-configuration.json, syntaxes/march.tmLanguage.json, src/extension.ts, README.md, .vscodeignore, .gitignore}`; test `crates/march-lsp/tests/vscode_grammar.rs`.

**Interfaces:** language id `march`, extension `.march`, scope `source.march`; setting `march.serverPath` (default `march`), `march.trace.server`; client runs `<serverPath> lsp` over stdio.

- [ ] **Step 1: Test** `vscode_grammar.rs`: parses `package.json`, `language-configuration.json`, grammar with `serde_json`; grammar `scopeName == "source.march"`; every contract keyword appears in the grammar's keyword regex(es); `package.json` contributes language `march` with `.march` and grammar path that exists; repository has rules for `///` doc comments, `${` interpolation, `paradox` raw block with an embedded pattern, `@` attributes, percent and duration numbers.
- [ ] **Step 2–4: fail, write files, pass.** Try `npm install && npm run compile` (network present); do not commit `node_modules`/`out`.
- [ ] **Step 5: Commit** `feat(vscode): extension with TextMate grammar and LSP client`.

### Task 10: Final verification

- [ ] `cargo test --workspace`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check` all green; commit any fixes.

## The type-checker seam

`analysis::Semantics` trait (default impl `SyntaxOnly`):

```rust
pub trait Semantics: Send {
    /// Re-run after any change; gets every parsed file of the project.
    fn check(&mut self, files: &[ParsedFile<'_>], pack: Option<&dyn GamePack>) -> Vec<Diagnostic>;
    /// Precise definition of the name at `offset`, if resolved.
    fn definition(&self, file: FileId, offset: u32) -> Option<Span> { None }
    /// Scope type at `offset` (e.g. "Country") so completion filters pack calls.
    fn scope_at(&self, file: FileId, offset: u32) -> Option<String> { None }
    /// Markdown for the expression at `offset` (its type), if known.
    fn hover(&self, file: FileId, offset: u32) -> Option<String> { None }
}
```

As built: `check` runs per project group (the project's own and library files plus the pack's `lib/` files; a loose file alone with the pack's files), each `ParsedFile` carries its `Origin` (`Project(root)`, `PackLib(id)`, `Loose`), results are cached until the next change, and every open file is republished after any change. `Config { packs, semantics: fn() -> Box<dyn Semantics> }` selects the implementation; `march_sema` plugs in with a small adapter and `march-cli/src/tools.rs` sets `semantics`. `tests/semantics_seam.rs` exercises the seam with a fake checker.
