# MARCH Phase 0 — Contracts Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Pin down every shared contract of MARCH (language, game pack format, project files, core Rust interfaces) as reviewed documents plus compiling, tested Rust crates, so the nine build tracks (spec §16 A–I) can then run in parallel.

**Architecture:** One Cargo workspace at the repo root. Contracts 1–3 are Markdown documents under `docs/contracts/` backed by an example corpus and by serde types that parse real sample files. Contract 4 is code: small crates holding only types, traits and the few pure functions every track shares (diagnostics, AST, typed IR, Paradox output tree, game pack trait, project files, naming). No parser, type checker or code generator is written in this phase.

**Tech Stack:** Rust 1.99 (edition 2024), Cargo workspace, `serde` + `toml` (data files), `serde_json` (AST snapshots), `semver`, `thiserror`, `clap` (CLI stub), `insta` (snapshot tests).

**Spec:** `docs/superpowers/specs/2026-11-30-march-design.md`

## Global Constraints

- Language name MARCH; binary `march`; source extension `.march`; project file `mod.toml`; lock file `march.lock`.
- Core crates (everything except `march-hoi4`) must not mention HOI4 in their `src/` code (spec §7 "the core never mentions HOI4"). Task 1 adds a test that enforces this; core tests use neutral names (`game`, `widget`).
- Blocks `{ }`, conditions `( )`, newline terminates statements, `;` optional. `///` reserved (lexed as doc comment, ignored in v1).
- Generated names: own mod `<mod_id>__<name>`, library `<mod_id>__<lib>_v<MAJOR>__<name>` (spec §8.3).
- Localisation output: UTF-8 **with BOM**, header `l_english:`, entries ` key:0 "text"`.
- Paradox's game files are never copied into the repo (licence, spec §7.3).
- Target platforms: Linux, Windows, macOS.
- Postponed, do not build: `publish`, `doc`, doc-comment semantics, library-defined constructs, runtime mod detection.

## Review Focus

1. Non-ASCII user text (`"Liège"`, `"Ł"`, `"日本"`) and text containing `"` or `\` → must survive into localisation and Paradox output byte-exact/escaped (Task 5).
2. Paths containing spaces (`Hearts of Iron IV`, `Paradox Interactive`) and Windows paths → `.mod` descriptor `path="..."` uses forward slashes and quotes (Task 6).
3. `paradox { }` raw blocks containing `}` or `{` inside strings or `#` comments → must not end the block early (Task 3 corpus + grammar rule).
4. Two source names that collide after prefixing/sanitising (`Liège` vs `Liege`, `a__b` vs `a` + `b`) → reported as a collision, never silently merged (Task 6).
5. Source files with CRLF line endings or a UTF-8 BOM → treated identically to LF/no-BOM, spans still correct (Task 3 corpus, Task 2 `LineIndex`).

## File Structure

```
Cargo.toml                         workspace
crates/
  march-diagnostics/src/lib.rs     FileId, Span, LineIndex, Severity, Diagnostic, Label
  march-syntax/src/ast.rs          AST types (contract only; parser comes in track A)
  march-syntax/src/lib.rs
  march-ir/src/types.rs            Type, Constness, UnitKind
  march-ir/src/ir.rs               typed IR
  march-ir/src/construct.rs        ConstructSchema
  march-ir/src/lib.rs
  march-pdx/src/lib.rs             PdxNode tree, writer, LocFile writer
  march-gamepack/src/data.rs       pack data file serde types
  march-gamepack/src/lib.rs        GamePack trait, PackData loader
  march-project/src/manifest.rs    mod.toml
  march-project/src/lock.rs        march.lock
  march-project/src/ids.rs         march.ids.toml (stable numeric IDs)
  march-project/src/naming.rs      prefixing + sanitising
  march-project/src/paths.rs       output layout + descriptor
  march-project/src/lib.rs
  march-hoi4/src/lib.rs            stub GamePack impl proving the trait
  march-cli/src/main.rs            `march --version`
packs/hoi4/data/overlay/*.toml     hand-written typed effect/trigger data (sample)
packs/hoi4/lib/                    (empty; MARCH constructs come in track D)
docs/contracts/01-language-reference.md
docs/contracts/02-game-pack.md
docs/contracts/03-project-files.md
docs/contracts/04-core-interfaces.md
examples/valid/*.march
examples/invalid/*.march
tests/core_is_game_agnostic.rs     (in march-cli crate tests dir)
```

---

### Task 1: Workspace skeleton and game-agnostic guard

**Files:**
- Create: `Cargo.toml`, `rust-toolchain.toml` (channel `1.99`), `.gitignore` (`target/`), `crates/*/Cargo.toml` + empty `lib.rs` for every crate above, `crates/march-cli/src/main.rs`, `crates/march-cli/tests/core_is_game_agnostic.rs`
- Test: `crates/march-cli/tests/core_is_game_agnostic.rs`, `crates/march-cli/tests/version.rs`

**Interfaces:**
- Produces: crate names `march-diagnostics`, `march-syntax`, `march-ir`, `march-pdx`, `march-gamepack`, `march-project`, `march-hoi4`, `march-cli` (bin name `march`). Workspace-level `[workspace.dependencies]` for serde (derive), toml, serde_json, semver (serde feature), thiserror, clap (derive), insta.

- [ ] **Step 1:** `git init` at `/home/niel/Code/HOI4Modding`, create `.gitignore`, commit the existing `docs/` as the first commit (`docs: add MARCH design spec and phase 0 plan`).
- [ ] **Step 2: Write failing tests**
  - `version.rs`: run the `march` binary with `--version` (via `env!("CARGO_BIN_EXE_march")`), assert stdout starts with `march 0.1.0`.
  - `core_is_game_agnostic.rs`: for every `.rs` file under `crates/*/src/` except `crates/march-hoi4/`, assert no case-insensitive match of `hoi4`; failure message lists file:line.
- [ ] **Step 3:** Run `cargo test` → `version` fails (no CLI yet).
- [ ] **Step 4:** Implement `march-cli` with clap: `#[command(name = "march", version)]`, no subcommands yet.
- [ ] **Step 5:** `cargo test && cargo clippy --all-targets -- -D warnings && cargo fmt --check` → all pass.
- [ ] **Step 6:** Commit `chore: cargo workspace skeleton`.

---

### Task 2: Diagnostics crate

**Files:**
- Create: `crates/march-diagnostics/src/lib.rs`
- Test: same file, `#[cfg(test)]`

**Interfaces:**
- Produces:
  - `pub struct FileId(pub u32)` (Copy, Eq, Hash, Debug, Serialize)
  - `pub struct Span { pub file: FileId, pub start: u32, pub end: u32 }` (byte offsets, half-open) with `fn len(&self) -> u32`, `fn join(self, other: Span) -> Span` (panics on different files)
  - `pub struct LineIndex` with `fn new(text: &str) -> Self`, `fn line_col(&self, offset: u32) -> (u32, u32)` (1-based line, 1-based column counted in chars), handling `\n`, `\r\n` and a leading BOM (BOM bytes are not a column)
  - `pub enum Severity { Error, Warning, Note }`
  - `pub struct Label { pub span: Span, pub message: String }`
  - `pub struct Diagnostic { pub severity: Severity, pub code: &'static str, pub message: String, pub primary: Label, pub secondary: Vec<Label>, pub help: Option<String> }` with builder fns `Diagnostic::error(code, message, span)`, `.with_label(span, msg)`, `.with_help(msg)`
  - Diagnostic codes are `E####` / `W####` strings; registry lives in `docs/contracts/04-core-interfaces.md`.

- [ ] **Step 1: Write failing tests**
  - `line_col_lf`: `"ab\ncd"`, offset 3 → `(2,1)`.
  - `line_col_crlf`: `"ab\r\ncd"`, offset 4 → `(2,1)`.
  - `line_col_bom`: `"\u{feff}ab"`, offset 3 (the `a`) → `(1,1)`.
  - `line_col_multibyte`: `"é x"`, offset 3 (`x`, after 2-byte `é` and space) → `(1,3)`.
  - `span_join`: `Span{0,2,4}.join(Span{0,6,9})` → `Span{0,2,9}`.
- [ ] **Step 2:** `cargo test -p march-diagnostics` → fails to compile.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** `cargo test -p march-diagnostics` → pass.
- [ ] **Step 5:** Commit `feat(diagnostics): spans, line index, diagnostics`.

---

### Task 3: Contract 1 — language reference and example corpus

**Files:**
- Create: `docs/contracts/01-language-reference.md`, `examples/valid/*.march`, `examples/invalid/*.march`, `examples/README.md`

**Interfaces:**
- Produces: the normative grammar every other track implements; corpus files later used as parser/type-checker tests. Each `examples/invalid/*.march` starts with a line `// expect: E#### <short reason>`; the code must be registered in contract 4's table (Task 7).

The reference must decide and write down, consistent with spec §5–§6 and §15:

- [ ] **Step 1: Lexical rules.** UTF-8 source, optional BOM, CRLF ≡ LF. Comments `//`, `/* */` (nesting: yes), `///` doc comment token (ignored). Identifiers `[A-Za-z_][A-Za-z0-9_]*`. Literals: integer, decimal (`1.5`), percent (`5%` = 0.05), duration (`70 days`, `2 weeks`, `1 month` = 30 days, `1 year` = 365 days), string `"..."` with escapes `\" \\ \n` and interpolation `${expr}`, bool `true/false`. Statement separator: newline or `;`; a newline does not end a statement inside `( )` or after a binary operator / `,` / `=`.
- [ ] **Step 2: Raw `paradox { }` block.** Lexed as one token: content up to the matching `}`, counting braces but ignoring braces inside `"..."` strings and after `#` until end of line (Paradox comment). Allowed in statement, condition and top-level positions. Interpolation `${expr}` allowed inside (compile-time values only).
- [ ] **Step 3: Core keywords (exhaustive list).** `import pub let var const effect trigger comptime fn class extend construct extern static assert if else for in where while return true false paradox this`. Everything else (`event`, `focusTree`, `option`, `requires`, …) is an ordinary identifier resolved through construct schemas.
- [ ] **Step 4: Grammar (EBNF).** Items: `import`, `effect`/`trigger`/`comptime fn` declarations, `class` (params, `: Base`, defaults, methods), `extend <ScopeType> { var ...; effect ... }`, `construct` declarations (game packs only — reject in user code with an error code), `extern` declarations, `comptime { }`, `static assert(...)`, attributes `@name` / `@name(args)` (positional and `key: value`), and the **generic declaration**: `Keyword Name [for Type [Name]] { Clause* Body }` where a clause is `ident (expr)` before or inside the body and body entries are `key = expr`, nested generic declarations, statements, or named blocks `ident { stmts }`. Expressions: precedence table (`||` < `&&` < comparison < `+ -` < `* /` < unary `! -` < postfix `.field`, call, index), assignment ops `= += -= *= /=` as statements only, string interpolation, `x days` unit application on any int expr.
- [ ] **Step 5: `construct` schema syntax** (for game pack authors): fields (`field name: Type [= default]`), clauses (`clause name (Trigger|Focus|...)`), named blocks with context (`block reward: effect`, `block available: trigger`), nested constructs allowed, scope of `this` inside the construct, ID kind (`id namespaced_numeric` for events, `id prefixed_name` for focuses), and how lowering is named (`lower with comptime fn ...` or `lower with hook "name"`). Name lookup for construct keywords goes through a resolver keyed by `(namespace, keyword)`; v1 has only the game pack namespace (keeps spec §15 future namespacing possible).
- [ ] **Step 6: Semantics notes** (short): effect vs trigger context, constness rules (spec §5.4), unit checking (§5.2), function emission rules (§5.4), class instantiation and generated IDs (§5.5), `extend` (§5.6), `@if` build variants (§15).
- [ ] **Step 7: Example corpus.** At least these valid files, each exercising the named feature, using the HOI4 constructs as the pack will define them: `event_basic`, `event_conditions` (`&&`/`||`/`!`, nested `if/else`), `focus_tree_basic` (requires/excludes/time/reward), `focus_tree_layout` (`@layout` overrides), `functions` (effect + trigger + comptime fn), `class_branch` (spec §5.5 example), `extend_country`, `comptime_loop` (spec §5.7), `attributes` (every attribute in spec §5.8), `extern_and_if` (`extern`, `@if(mod(...))`, `@if(debug)`), `raw_paradox` (braces in strings and `#` comments), `crlf_bom` (saved with CRLF + BOM), `unicode_text` (`"Liège"`). Invalid files: `effect_in_wrong_scope`, `unit_mismatch` (`stability += 5`), `runtime_where_const_required`, `recursion`, `unknown_construct`, `construct_in_user_code`, `unterminated_raw_block`, `missing_semicolon_ambiguity` (two expressions on one line without `;`).
- [ ] **Step 8:** Self-check: every example follows the grammar as written; every `expect:` code is listed for Task 7. Commit `docs(contracts): language reference and example corpus`.

---

### Task 4: AST crate

**Files:**
- Create: `crates/march-syntax/src/ast.rs`, `crates/march-syntax/src/lib.rs`
- Test: `crates/march-syntax/tests/ast_serde.rs`

**Interfaces:**
- Consumes: `Span` (Task 2); grammar (Task 3).
- Produces (all `#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]`, every node carries `span: Span`):
  - `pub struct SourceFile { pub items: Vec<Item>, pub span: Span }`
  - `pub enum Item { Import(Import), Function(FunctionDecl), Class(ClassDecl), Extend(ExtendDecl), Construct(ConstructDecl), Extern(ExternDecl), Comptime(Block), StaticAssert(StaticAssert), Declaration(GenericDecl), Raw(RawBlock) }`
  - `pub struct Attribute { pub name: Ident, pub args: Vec<AttrArg>, pub span: Span }`; every `Item` variant's struct and `GenericDecl`, `BodyEntry` carry `attrs: Vec<Attribute>`
  - `pub struct GenericDecl { pub attrs, pub keyword: Ident, pub name: Option<NameExpr>, pub for_clause: Option<ForClause>, pub clauses: Vec<Clause>, pub body: Vec<BodyEntry>, pub span }`
  - `pub enum BodyEntry { Field { key: Ident, value: Expr }, Clause(Clause), Block { name: Ident, stmts: Vec<Stmt> }, Nested(GenericDecl), Stmt(Stmt) }`
  - `pub enum FnKind { Effect, Trigger, Comptime }`; `FunctionDecl { attrs, kind, name, params: Vec<Param>, ret: Option<TypeExpr>, body: Block }`
  - `pub enum Stmt { Let, Var, Assign { target: Expr, op: AssignOp, value: Expr }, Expr(Expr), If, For { var: Ident, iter: Expr, filter: Option<Expr>, body: Block }, While, Return(Option<Expr>), Raw(RawBlock), Decl(GenericDecl) }`
  - `pub enum Expr { Int, Decimal, Percent, Duration { amount: Box<Expr>, unit: DurationUnit }, Str(Vec<StrPart>), Bool, Path(Vec<Ident>), Field, Call, Index, Unary, Binary, List, This, Raw(RawBlock) }`
  - `pub struct RawBlock { pub text: String, pub interpolations: Vec<(u32, Expr)>, pub span: Span }`
  - `pub struct Ident { pub text: String, pub span: Span }`
  The implementer fills in remaining fields so every construct in the Task 3 grammar has a node; anything the grammar has that the AST cannot represent is a defect.

- [ ] **Step 1: Write failing test** `ast_roundtrip`: hand-build the AST for a 3-line event (`event E for Country BEL { title = "T" option "O" { politicalPower += 50 } }`), serialize to JSON and back, assert equal; `insta::assert_json_snapshot!` of it.
- [ ] **Step 2:** `cargo test -p march-syntax` → compile failure.
- [ ] **Step 3:** Implement `ast.rs`.
- [ ] **Step 4:** `cargo test -p march-syntax` → pass (accept snapshot with `cargo insta accept` after reviewing it).
- [ ] **Step 5:** Commit `feat(syntax): AST contract`.

---

### Task 5: Paradox output tree and writers (`march-pdx`)

**Files:**
- Create: `crates/march-pdx/src/lib.rs`
- Test: `crates/march-pdx/tests/writer.rs`

**Interfaces:**
- Produces:
  - `pub enum PdxValue { Ident(String), Str(String), Int(i64), Fixed(Fixed), Block(Vec<PdxNode>), Raw(String) }`
  - `pub struct Fixed(pub i64)` — thousandths (Paradox 3-decimal fixed point); `Fixed::from_str("0.05")`, `Display` trims trailing zeros (`0.050` → `0.05`, `1.000` → `1`)
  - `pub enum PdxOp { Eq, Lt, Gt, Le, Ge, Ne }`
  - `pub struct PdxNode { pub key: String, pub op: PdxOp, pub value: PdxValue, pub comment: Option<String> }` and `PdxNode::bare(value)` for list items (no key)
  - `pub fn write_script(nodes: &[PdxNode]) -> String` — tab indentation, `key = value`, blocks `key = {` … `}`, empty block `key = { }`, `\n` line endings, trailing newline, comments as `# text`
  - `pub struct LocFile { pub language: String, pub entries: Vec<(String, String)> }`; `pub fn write_loc(file: &LocFile) -> Vec<u8>` — BOM + `l_<language>:\n` + ` key:0 "text"\n`; inside text `"` → `\"`, newline → `\n`, non-ASCII kept as UTF-8
  - `pub fn quote(s: &str) -> String` used for `Str` values (escapes `"` and `\`)

- [ ] **Step 1: Write failing tests**
  - `nested_block`: `country_event = { id = m.1 option = { name = m.1.a add_political_power = 50 } }` → exact multi-line string with tabs.
  - `fixed_display`: `0.05`, `1`, `-0.5`, `12.125`.
  - `loc_bom_and_escape`: entry `("m.1.t", "Liège \"quoted\"")` → bytes start `EF BB BF`, contain ` m.1.t:0 "Liège \"quoted\""`.
  - `raw_passthrough`: `PdxValue::Raw("add_ideas = x")` inside a block is written verbatim, re-indented.
  - `operators`: `stability < 0.3` written as `stability < 0.3`.
- [ ] **Step 2:** run → fail. **Step 3:** implement. **Step 4:** `cargo test -p march-pdx` → pass.
- [ ] **Step 5:** Commit `feat(pdx): output tree, script and localisation writers`.

---

### Task 6: Contract 3 — project files, IDs, naming, output layout (`march-project`)

**Files:**
- Create: `docs/contracts/03-project-files.md`, `crates/march-project/src/{lib,manifest,lock,ids,naming,paths}.rs`
- Test: `crates/march-project/tests/{manifest,naming,ids,paths}.rs`, fixtures in `crates/march-project/tests/fixtures/`

**Decisions this contract records:**
- `march.ids.toml` (committed with the mod): stable numeric event IDs. Key = source-qualified name (`events/belgium.march::BelgiumPeace`), value = integer. New events get `max+1`; removed entries stay (never reused) — this keeps saves working when events are reordered (spec §8.3 save compat). `@id` overrides and is recorded.
- Event IDs: `<mod_id>.<n>` (Paradox requires `namespace.number`); namespace = mod id.
- Other generated names: `<mod_id>__<Name>`; class instances `<mod_id>__<Outer>_<Class>_<Arg...>_<Name>`; library `<mod_id>__<lib>_v<MAJOR>__<name>`. Sanitising: ASCII-fold Latin letters (`è`→`e`), other non-`[A-Za-z0-9_]` → `_`, runs of `_` limited so `__` only appears as separator. Collision after sanitising → error `E0701` listing both sources.
- Output layout: `target/<variant>/<mod_id>/` mirroring game folders; variant `default` or the `--with <mod>` name; descriptor files `descriptor.mod` inside and `<mod_id>.mod` beside it.

**Interfaces:**
- Produces:
  - `pub struct Manifest { pub r#mod: ModSection, pub mods: BTreeMap<String, ModDep>, pub libraries: BTreeMap<String, LibDep>, pub variants: BTreeMap<String, Variant> }`; `ModSection { name, id, version: semver::Version, game: String, game_version: String /* key `game_version`; deviation from spec example `hoi4 = ...`, recorded in contract 3 */ }`; `ModDep { workshop: Option<u64>, path: Option<PathBuf>, load: LoadOrder /* Before|After, default After */ }`; `LibDep { git: Option<String>, path: Option<PathBuf>, version: Option<semver::VersionReq>, rev: Option<String> }`; `Variant { with: Vec<String> }`
  - `Manifest::parse(text: &str) -> Result<Manifest, ManifestError>` with errors for: id not matching `^[a-z][a-z0-9_]*$`, lib with neither git nor path, lib git without version or rev
  - `pub struct Lockfile { pub libraries: Vec<LockedLib { name, version, source, checksum }> }` + parse/serialize
  - `pub struct IdRegistry` with `load(text) / to_string()`, `fn assign(&mut self, key: &str) -> u32` (existing or `max+1`), `fn pin(&mut self, key: &str, id: u32) -> Result<(), IdError>` (error if id used by another key)
  - `pub enum NameOrigin { Own, Library { name: String, major: u64 } }`; `pub fn generated_name(mod_id: &str, origin: &NameOrigin, parts: &[&str]) -> String`; `pub fn sanitize(part: &str) -> String`; `pub struct NameTable` with `fn insert(&mut self, generated: String, source: Span) -> Result<(), Diagnostic>` (E0701 on collision)
  - `pub fn output_dir(project_root: &Path, variant: &str, mod_id: &str) -> PathBuf`; `pub fn descriptor_path_value(mod_dir: &Path) -> String` (forward slashes, used inside `path="..."`)

- [ ] **Step 1: Write failing tests**
  - `manifest_full`: parse spec §8.2 example (with `id = "belgium_rework"`) → fields equal; `version == 0.3.0`; `some-mod.workshop == Some(1234567890)`, `load == After`.
  - `manifest_bad_id`: `id = "Belgium Rework"` → `ManifestError::InvalidId`.
  - `manifest_lib_missing_source`: → error.
  - `names`: `generated_name("belgium_rework", Own, &["BelgiumPeace"]) == "belgium_rework__BelgiumPeace"`; library `focus_utils` major 1, `["do_thing"]` → `"belgium_rework__focus_utils_v1__do_thing"`; class instance `["Belgium","IndustryBranch","Brabant","Infra"]` → `"belgium_rework__Belgium_IndustryBranch_Brabant_Infra"`.
  - `sanitize_unicode`: `"Liège"` → `"Liege"`, `"a b-c"` → `"a_b_c"`, `"a__b"` → `"a_b"`.
  - `collision`: insert `sanitize("Liège")` and `sanitize("Liege")`-based names → second returns E0701.
  - `ids_stable`: registry with `{a=1,b=2}`, assign `c` → 3, remove nothing, assign `a` → 1; `pin("d", 2)` → error.
  - `descriptor_path_windows`: `Path::new(r"C:\Users\x\Documents\Paradox Interactive\Hearts of Iron IV\mod\m")` → `"C:/Users/x/Documents/Paradox Interactive/Hearts of Iron IV/mod/m"` (test the string conversion function on a `&str` so it runs on Linux).
- [ ] **Step 2:** run → fail. **Step 3:** implement. **Step 4:** `cargo test -p march-project` → pass.
- [ ] **Step 5:** Write `docs/contracts/03-project-files.md` (every key of `mod.toml`, `march.lock`, `march.ids.toml`, naming rules with examples, output layout tree, source map format: `target/<variant>/<mod_id>.marchmap.json` = list of `{out_file, out_line, src_file, src_start, src_end}`). Commit `feat(project): manifest, lock, id registry, naming, layout`.

---

### Task 7: Contract 4 — typed IR and core interfaces (`march-ir`)

**Files:**
- Create: `crates/march-ir/src/{lib,types,ir,construct}.rs`, `docs/contracts/04-core-interfaces.md`
- Test: `crates/march-ir/tests/types.rs`

**Interfaces:**
- Consumes: `Span`, `Diagnostic` (Task 2); `PdxNode` (Task 5).
- Produces:
  - `pub enum UnitKind { None, Percent, Days }`
  - `pub enum Constness { Const, Runtime }`
  - `pub enum Type { Bool, Int(UnitKind), Fixed(UnitKind), String, Ident, Scope(String), Enum(String), Ref(String) /* typed reference to a game object kind, e.g. "Focus" */, List(Box<Type>), Class(String), Unit }`
  - `impl Type { pub fn is_assignable_to(&self, target: &Type) -> bool }` — `Int(u)` → `Fixed(u)` ok; unit must match exactly (`Int(None)` → `Fixed(Percent)` is **not** assignable; that is the `stability += 5` case)
  - `pub struct Typed<T> { pub node: T, pub ty: Type, pub constness: Constness, pub span: Span }`
  - IR: `pub enum IrEffect { Call { game_name: String, scope: String, args: Vec<IrArg> }, If { cond: IrTrigger, then: Vec<IrEffect>, els: Vec<IrEffect> }, Scoped { target: IrScopeRef, body: Vec<IrEffect> }, Iterate { effect_form: String, filter: Option<IrTrigger>, body: Vec<IrEffect> }, SetVar { .. }, AddVar { .. }, CallScripted { name: String }, Raw(String) }`; `pub enum IrTrigger { Call { .. }, Compare { game_name: String, op: march_pdx::PdxOp, value: IrArg }, And(Vec<IrTrigger>), Or(Vec<IrTrigger>), Not(Box<IrTrigger>), Scoped { .. }, Any { trigger_form: String, body: Box<IrTrigger> }, Raw(String) }`; `pub enum IrArg { Const(march_pdx::PdxValue), Var(String), Block(Vec<(String, IrArg)>) }`; `pub enum IrScopeRef { This, Root, Prev, From, Tag(String), Var(String), Path(Vec<String>) }`
  - `pub struct IrDecl { pub construct: String, pub generated_id: String, pub fields: BTreeMap<String, Typed<IrArg>>, pub blocks: BTreeMap<String, IrBlock>, pub children: Vec<IrDecl>, pub span: Span }`; `pub enum IrBlock { Effect(Vec<IrEffect>), Trigger(IrTrigger) }`; `pub struct IrLoc { pub key: String, pub text: String, pub span: Span }`
  - `pub struct LoweringInput { pub decl: IrDecl, pub loc: Vec<IrLoc> }` (used by `LoweringHook`, Task 8)
  - `construct.rs`: `pub struct ConstructSchema { pub namespace: String, pub keyword: String, pub for_scope: Option<String>, pub fields: Vec<FieldSchema { name, ty: Type, default: Option<String>, required: bool }>, pub clauses: Vec<ClauseSchema { name, kind: ClauseKind /* Trigger | RefList(String) */ }>, pub blocks: Vec<BlockSchema { name, ctx: BlockCtx /* Effect | Trigger */, scope: Option<String> }>, pub children: Vec<String>, pub id_kind: IdKind /* NamespacedNumeric | PrefixedName */, pub lowering: Lowering /* Comptime(String) | Hook(String) */ }`; `pub struct ConstructRegistry` with `fn register(&mut self, s: ConstructSchema) -> Result<(), Diagnostic>` and `fn resolve(&self, namespace_path: &[&str], keyword: &str) -> Option<&ConstructSchema>`

- [ ] **Step 1: Write failing tests**
  - `unit_assignability`: `Int(None)` → `Fixed(None)` true; `Int(None)` → `Fixed(Percent)` false; `Fixed(Percent)` → `Fixed(Percent)` true; `Int(Days)` → `Int(Days)` true.
  - `registry_duplicate`: registering `("game","widget")` twice → Diagnostic code `E0801`.
  - `registry_resolve`: register `("game","widget")`; `resolve(&["game"], "widget")` is Some; `resolve(&["game"], "gadget")` is None.
- [ ] **Step 2:** run → fail. **Step 3:** implement. **Step 4:** `cargo test --workspace` → pass, including `core_is_game_agnostic`.
- [ ] **Step 5:** Write `docs/contracts/04-core-interfaces.md`: crate dependency graph (diagnostics ← syntax, pdx ← ir ← gamepack; project ← gamepack; hoi4 → gamepack; cli → all), the pipeline `source → AST (A) → typed IR (B) → PdxNode + LocFile (C, hooks from D) → files (E)`, which track owns which crate, and the **diagnostic code registry** table (E01xx lexing/parsing, E02xx names, E03xx types/scopes, E04xx constness, E05xx functions/recursion, E06xx constructs, E07xx naming/IDs, E08xx registry, W prefix same ranges) including every code used in `examples/invalid/`. Commit `feat(ir): typed IR, construct schema, core interface doc`.

---

### Task 8: Contract 2 — game pack format (`march-gamepack`, `march-hoi4` stub)

**Files:**
- Create: `docs/contracts/02-game-pack.md`, `crates/march-gamepack/src/{lib,data}.rs`, `crates/march-hoi4/src/lib.rs`, `packs/hoi4/data/overlay/country.toml`, `packs/hoi4/data/overlay/scopes.toml`, `packs/hoi4/pack.toml`
- Test: `crates/march-gamepack/tests/load.rs`, `crates/march-hoi4/tests/stub.rs`

**Decisions this contract records** (my calls within spec §7, write into the doc):
- Two data layers. **Generated layer:** `march pack sync` (track D) reads the installed game's `documentation/effects_documentation.md` and `triggers_documentation.md` (format: `## name`, `* Supported Scopes: A, B`, `* Supported Targets: …`, fenced description) into `<cache>/packs/hoi4/<game-version>/generated.toml`; never committed (Paradox content). **Overlay layer:** hand-written TOML in `packs/hoi4/data/overlay/` adding parameter types, operator sugar, "accepts variable", MARCH names. Overlay wins; generated-only entries are usable as untyped calls (`addPoliticalPower(...)` with raw args) — degraded but not blocked.
- Without an install there is no generated layer: only overlay entries are known (spec §7.3 degraded mode).
- Pack folder: `pack.toml` (id, display name, supported game versions, descriptor kind, mod folder per OS, docs paths), `data/overlay/*.toml`, `lib/*.march` (constructs), Rust hooks registered via the `GamePack` trait.

**Interfaces:**
- Consumes: `Manifest` (Task 6), `LoweringInput` (Task 7), `PdxNode` (Task 5), `Diagnostic` (Task 2).
- Produces (`march-gamepack`):
  - `pub struct ScopeDef { pub name: String /* MARCH type, e.g. "Country" */, pub game_name: String /* "COUNTRY" */ }`
  - `pub enum ParamType { Int, Fixed, Bool, Ident, String, Scope(String), Enum(String), Raw }`
  - `pub struct ParamDef { pub name: String, pub ty: ParamType, pub accepts_variable: bool, pub unit: Option<String> /* "percent" | "days" */ }`
  - `pub enum Sugar { AddAssign, Assign, Compare }`; `pub struct SugarDef { pub property: String, pub kinds: Vec<Sugar> }`
  - `pub struct EffectDef { pub game_name: String, pub march_name: String, pub scopes: Vec<String>, pub params: Vec<ParamDef>, pub sugar: Option<SugarDef>, pub description: String }`; `TriggerDef` same shape
  - `pub struct IteratorDef { pub march_name: String, pub from_scope: String, pub to_scope: String, pub effect_form: String /* every_owned_state */, pub trigger_form: Option<String> /* any_owned_state */ }`
  - `pub struct EnumDef { pub name: String, pub values: Vec<(String /*march*/, String /*game*/)> }`
  - `pub struct PackData { pub scopes, pub effects, pub triggers, pub iterators, pub enums }` with `PackData::load_dir(path: &Path) -> Result<PackData, PackError>` merging all `*.toml`, and `PackData::overlay(self, over: PackData) -> PackData`
  - `pub fn camel_case(game_name: &str) -> String` (`add_political_power` → `addPoliticalPower`)
  - `pub trait GamePack { fn id(&self) -> &str; fn data(&self) -> &PackData; fn lib_dir(&self) -> &Path; fn hook(&self, name: &str) -> Option<&dyn LoweringHook>; fn descriptor(&self, manifest: &march_project::Manifest, out: &Path) -> Vec<(PathBuf, Vec<u8>)>; fn default_mod_dir(&self, os: Os) -> Option<PathBuf>; }` — `march-gamepack` depends on `march-project` and `march-pdx`
  - `pub trait LoweringHook { fn lower(&self, input: &march_ir::LoweringInput) -> Result<Vec<march_pdx::PdxNode>, Vec<march_diagnostics::Diagnostic>>; }` (`LoweringInput` from Task 7)
  - `pub enum Os { Linux, Windows, MacOs }`
- `march-hoi4`: `pub struct Hoi4Pack` implementing `GamePack` with overlay data loaded from `packs/hoi4/data/overlay`, no hooks yet, `descriptor` returning an empty Vec (track E fills it).

- [ ] **Step 1: Write failing tests**
  - `load_overlay`: load `packs/hoi4/data/overlay`; assert effect `add_political_power` exists with `march_name == "politicalPower"`, scopes `["Country"]`, sugar `AddAssign`; effect `add_stability` param unit `percent`; scope `State` ↔ `STATE`; iterator `ownedStates` → `every_owned_state` / `any_owned_state`.
  - `overlay_wins`: base PackData with `add_stability` description "a", overlay with "b" → merged has "b"; base-only entries remain.
  - `camel_case`: `add_political_power` → `addPoliticalPower`, `has_war` → `hasWar`.
  - `hoi4_stub` (in `march-hoi4`): `Hoi4Pack::new().id() == "hoi4"`.
- [ ] **Step 2:** run → fail.
- [ ] **Step 3:** Write overlay sample: scopes `Country/State/Character`; effects `add_political_power` (sugar property `politicalPower`), `add_stability` (property `stability`, percent), `add_war_support` (percent), `add_building_construction` (State, params type/level/instant_build); triggers `has_war` (march `atWar`), `has_government` (property `government`, enum `Ideology`), `stability` (Compare, percent); iterator `ownedStates`; enum `Ideology` (Democratic/democratic, Fascist/fascism, Communist/communism, Neutral/neutrality). Implement crate and stub.
- [ ] **Step 4:** `cargo test -p march-gamepack -p march-hoi4` → pass.
- [ ] **Step 5:** Write `docs/contracts/02-game-pack.md` covering the decisions above, every TOML key with an example, and the generated-layer markdown format with the sample entries above. Commit `feat(gamepack): pack data format, GamePack trait, hoi4 stub`.

---

### Task 9: Contract review gate

- [ ] **Step 1:** `cargo test --workspace && cargo clippy --all-targets -- -D warnings && cargo fmt --check` → all pass.
- [ ] **Step 2:** Cross-check: every `expect:` code in `examples/invalid/` appears in contract 4's table; every AST node needed by the grammar exists; contracts 1–4 don't contradict the spec (list any deliberate deviation at the top of the relevant contract).
- [ ] **Step 3:** Present the four contract documents to the user for review (spec §16: "reviewed by the user"). Do not start tracks A–I until approved. After approval, write one implementation plan per track.
