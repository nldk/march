# MARCH Track A — Parser + Formatter Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Turn MARCH source text into `ast::SourceFile` + diagnostics (always a tree, with recovery) and provide an idempotent, AST-preserving canonical formatter.

**Architecture:** Hand-written lexer (one token per raw block, string interpolation recorded as byte ranges that the parser sub-parses), recursive-descent parser with a Pratt expression parser that reads the `newline_before` flag of tokens to implement contract 1 §2.8, and an AST-driven formatter that re-reads literal/raw tokens verbatim from the source and re-attaches comments by span.

**Tech Stack:** Rust 2024, `serde`, `march-diagnostics`; tests with `insta` (json) and `serde_json`.

**Spec:** `docs/superpowers/specs/2026-11-30-march-design.md`; normative: `docs/contracts/01-language-reference.md`, `docs/contracts/04-core-interfaces.md`, `crates/march-syntax/src/ast.rs`.

## Global Constraints

- Public API: `pub fn parse(file: FileId, text: &str) -> (ast::SourceFile, Vec<Diagnostic>)`, `pub fn format(text: &str) -> Result<String, Vec<Diagnostic>>`, `pub mod lexer`.
- Spans are byte offsets into the file as read, BOM included (BOM skipped, offsets not shifted).
- Decimal/Percent stored in thousandths (`1.5` → 1500, `5%` → 50); not representable in thousandths → E0104.
- Codes: E0101 unterminated string/raw block/block comment, E0102 unexpected token (also chained comparison), E0103 missing separator, E0104, E0105, E0106 unknown attribute, E0107 top-level raw block without `@file`. New: E0108 integer literal too large.
- Only `crates/march-syntax`, root `Cargo.toml` deps, and the E01xx rows of contract 4 may change. AST changes only additive.
- Formatter: 4-space indent, one statement per line, `{` on the same line, attributes on their own line, comments preserved, `format(format(x)) == format(x)`, AST (spans ignored) unchanged.
- Finish with `cargo test --workspace`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check` green.

## Decisions (gaps in the contract, decided here)

- Span conventions: `Item`/`Stmt`/`BodyEntry` spans start at their first attribute (or `pub`); a parenthesised expression's span includes its parentheses; `Block.span` covers `{`..`}`; `RawBlock.span` covers `paradox`..`}`; `StrLit.span` includes quotes.
- `for State(6)` (call target directly after `for`): `ForClause { path: [], target: Some(Call) }`. In the second position (after the type path) `Ident (` is a call target if the identifier starts with an uppercase letter (type names are PascalCase), otherwise a header clause (`for Country when (x)`).
- Declaration header parts (name, `for`, clauses) must be on the keyword's line; `{` may follow on a later line.
- Statement context: `ident ident|"str"|for|{` on one line is `StmtKind::Decl`. Body context follows §8.2a; `ident = e` and `ident(args)` are found by parsing a statement and reclassifying (`Assign{Path[ident], =}` → `Field`, `Expr(Call{Path[ident]})` → `ClauseOrCall`).
- A statement that ends with `}` is still followed by a newline, `;`, `}` or EOF (else E0103).
- Raw blocks: `${…}` interpolates outside `#` comments (also inside Paradox strings); only `\${` is an escape.
- `///` doc comments become `ItemKind::DocComment` in item lists (top level, item cond groups); elsewhere they are ordinary comments.
- Decimal "3 decimals max" is value-based (`1.5000` ok, `1.0005` E0104), same as Percent.
- Formatter keeps: BOM and CRLF style of the input, numeric/string/raw token text verbatim, user parentheses, one blank line where the source had ≥1, `name (args)` vs `name(args)` spacing of body clause-or-call entries, one-line blocks `{ x }` when the source block was one line with ≤1 child and no comments. Comments inside expressions/headers move to their own line before the enclosing statement.

## Review Focus

- Unterminated string/raw/comment at EOF must not loop or panic — test `lexer::unterminated_*`.
- Garbage input (random tokens, unbalanced braces) still returns a tree and terminates — test `parser::recovery_*`.
- Comments everywhere (after `{`, trailing, between attributes, inside args) survive formatting — test `format::comments_*`.
- Newline continuation (`&&` at line start, `.` at line start, operator at line end) vs a `-` at line start — test `parser::separation_*`.
- Non-ASCII text in strings and raw blocks (byte offsets) — covered by `unicode_text` corpus snapshot and `lexer::utf8_offsets`.

---

### Task 1: Lexer

**Files:** Create `crates/march-syntax/src/lexer.rs`; Modify `src/lib.rs`; Test `crates/march-syntax/tests/lexer.rs`.

**Interfaces — Produces:**
- `pub struct Token { pub kind: TokenKind, pub span: Span, pub newline_before: bool }`
- `pub enum TokenKind { Ident(String), Kw(Keyword), Int(i64), Decimal(i64), Percent(i64), Str(Vec<StrSeg>), Raw(RawTok), LineComment, BlockComment, DocComment(String), <punctuation>, Eof }`
- `pub enum StrSeg { Text(String), Interp { start: u32, end: u32 } }`, `pub struct RawTok { pub text: String, pub interps: Vec<(u32, u32, u32)> /* text offset, expr start, expr end */ }`
- `pub fn lex(file: FileId, text: &str) -> (Vec<Token>, Vec<Diagnostic>)` (comments included, ends with `Eof`); `pub fn lex_range(file, text, start, end)` for sub-ranges.

- [ ] Step 1: tests: keywords vs idents; `1_000`→Int(1000); `1.5`→Decimal(1500); `5%`→Percent(50), `12.5%`→125, `0.25%`→E0104, `1.0005`→E0104; escapes and `\q`→E0105; newline in string→E0101; `${state.name}` segment offsets; nested `/* /* */ */`; `newline_before` incl. after a comment; BOM offsets (first token at 3); raw block with `"}"`, `# }`, `\${`, `${x}` and unterminated → E0101.
- [ ] Step 2: `cargo test -p march-syntax --test lexer` fails (no module).
- [ ] Step 3: implement.
- [ ] Step 4: tests pass. Step 5: commit.

### Task 2: Expression + statement parser

**Files:** Create `src/parser/{mod.rs,expr.rs,stmt.rs}`; Test `tests/parser.rs`.

**Interfaces — Produces:** `pub fn parse(file, text) -> (SourceFile, Vec<Diagnostic>)`; `pub(crate) fn parse_full(file, text) -> Parsed { file, diags, comments: Vec<Span>, parens: HashSet<(u32,u32)>, brace_open: HashMap<u32,u32> /* '}' offset → '{' offset */ }`.

- [ ] Step 1: tests (parse a one-function file and inspect the body): precedence `a || b && c == d + e * f`; `a < b < c` → E0102; `-70 days` = Neg(Duration); `tier * 35 days`; `f(x, delay: 30 days)`; `this.isReady()` = Call(Field(This)); `a.b.c` = Path; `[1, 2][0]`; string interpolation expr; separation: `a +\n b` one stmt, `a\n&& b` one stmt, `a\n.b()` one stmt, `a\n-b` two stmts, `a += 1 b += 1` → E0103, `{ a += 1 }` ok, `a; b` ok; `if/else if/else`, `for (s in xs where (p))`, `while`, `return` with/without value, `let/var` with type, raw block as stmt and in `if (paradox {…})`.
- [ ] Step 2–4: fail, implement, pass. Step 5: commit.

### Task 3: Items, generic declarations, bodies, attributes, recovery

**Files:** Create `src/parser/{item.rs,decl.rs}`; Test `tests/parser.rs`.

- [ ] Step 1: tests: §8.2a table (Field, Block, Nested `ident ident`/`ident "str"`, ClauseOrCall, header `focus requires (X) {` → no name + clause, Stmt for `a.b += 1`); `for` clause forms (`for Country BEL`, `for BEL`, `for State(6)`, `for Country when (!atWar) {`); imports, const, fn kinds with params/defaults/ret, class with base, extend, construct schema (all entry kinds), extern, static assert, comptime, `@if(..) { }` at item/entry/stmt level, attribute args (named), E0106, E0107, doc comment items, `pub`; recovery: an error in one stmt still yields the later stmts and items.
- [ ] Step 2–4: fail, implement, pass. Step 5: commit.

### Task 4: Corpus + snapshots

**Files:** Test `tests/corpus.rs`, `tests/snapshots/*.snap`.

- [ ] Step 1: every `examples/valid/*.march` → zero errors; `unterminated_raw_block` → contains E0101; `missing_semicolon_ambiguity` → contains E0103; other invalid files → zero errors; insta json snapshots for `event_conditions`, `focus_tree_basic`, `class_branch`, `raw_paradox`, `extern_and_if`, `crlf_bom`, `functions`, `extend_country`.
- [ ] Step 2–4: run, fix, review snapshots. Step 5: commit.

### Task 5: Formatter

**Files:** Create `src/format.rs`; Test `tests/format.rs`.

**Interfaces — Consumes:** `parse_full`. **Produces:** `pub fn format(text: &str) -> Result<String, Vec<Diagnostic>>`.

- [ ] Step 1: tests: canonical output for a messy input (indent, `;` split, `desc  =` → `desc =`, attribute moved to own line, `{` same line, else on `}` line); comments (leading, trailing, after `{`, end of block, inside args → before stmt); blank lines collapsed to one; one-line block kept; raw block verbatim; parse error → `Err`; over the valid corpus: idempotent and AST-equal ignoring `span` keys.
- [ ] Step 2–4: fail, implement, pass. Step 5: commit.

### Task 6: Registry + verification

- [ ] Add E0108 to contract 4 table; `cargo test --workspace`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`; commit.
