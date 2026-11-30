# MARCH Full Language Server Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Turn `march lsp` into a type-aware language server: hover, navigation,
rename, scope-aware completion, signature help, quick fixes, workspace symbols,
folding, inlay hints, document links and resolution-based semantic tokens.

**Architecture:** `march_sema::check` fills an additive side table
(`CheckOutput::symbols: SymbolTable`) while it checks: identifier uses →
targets, definitions (with generated IDs, types, loc), expression types and
scope regions. The table is recorded through thin wrappers/hooks (renamed
`*_raw` functions plus one-line calls) so the checker's logic is untouched.
`march-lsp` depends on `march-sema` for the table type; the `Semantics` seam
gains `symbols()`/`game()` so `SemaSemantics` (march-driver) hands the table
over. Every LSP feature answers from the table first and falls back to the
syntactic index (partial programs, files the checker skipped).

**Tech Stack:** Rust, `lsp-server` 0.7 / `lsp-types` 0.97 (sync loop), TypeScript VS Code client.

**Spec:** the task brief "turning MARCH's language server into a full,
type-aware language server" (features 1–10 and the test list), plus
docs/contracts/01 (language), 02 (game pack), 04 (interfaces).

## Global Constraints

- march-sema changes are additive: new module `symbols.rs`; existing
  functions only get renamed to `*_raw` behind a recording wrapper or receive
  one-line `self.note_*` calls. No behaviour change, no new diagnostics.
- Spans in the table use the `FileId`s of `CheckInput` (the LSP's own ids).
- Never block on network: the LSP never fetches libraries (`Project::load`
  with default `LoadOptions` is offline already; keep it that way).
- Positions are UTF-16 (`LineMap`).
- Rename of a declaration with a generated game ID inserts `@renamedFrom(Old)`
  on its own line above the declaration (unless one is already there).
- Commit messages end with `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`.

## Review Focus

- Document with a parse error mid-edit (`capital.` with nothing after): hover
  and completion still answer (scope from the table's regions, chain types
  from pack links). Test: `completion_after_capital_dot_in_broken_document`.
- Class bodies pasted twice: one span has several generated IDs; hover lists
  all of them. Test: `hover_class_decl_lists_all_generated_ids`.
- Non-ASCII text before the cursor: all ranges in UTF-16. Test:
  `hover_and_rename_with_non_ascii`.
- Renaming to an invalid identifier or a keyword is refused (error response),
  renaming a pack effect / pack lib item is refused. Test:
  `rename_refuses_pack_items_and_bad_names`.
- Stale table after an edit is never used with old offsets: edits invalidate
  the cache, queries re-check on demand. Test:
  `hover_after_edit_uses_new_offsets`.

---

## File Structure

- `crates/march-sema/src/symbols.rs` (new): `SymbolTable` + recording
  helpers (`impl Checker { note_*; expr; name_value; member; call_expr }`
  wrappers).
- `crates/march-sema/src/{expr,calls,items,stmt,recursion,decl,cond,checker,ctx,lib}.rs`:
  renames + one-line hooks.
- `crates/march-lsp/src/analysis.rs`: cache `(diagnostics, symbols)` per
  check group; query helpers `table_for(file)`.
- `crates/march-lsp/src/resolve.rs` (new): target at offset, references of a
  target (table + syntactic fallback).
- `crates/march-lsp/src/{hover,completion}.rs`: type-aware.
- `crates/march-lsp/src/{signature,actions,inlay,folding,links,rename}.rs` (new).
- `crates/march-lsp/src/server.rs`: capabilities + request handlers + config.
- `crates/march-driver/src/lsp.rs`: keep last table / game data.
- `crates/march-driver/tests/lsp_features.rs` (new): in-process tests with
  `SemaSemantics` + `Hoi4Pack::bundled()` (reuses march-lsp's test client
  via `#[path]`).
- `editors/vscode`: inlay hint settings sent as `initializationOptions` and
  `workspace/didChangeConfiguration`; README; docs/guide 01 + 03.

## Task 1: Side table in march-sema

**Interfaces — Produces** (`march_sema::symbols`, re-exported at crate root):

```rust
pub struct SymbolTable {
    pub defs: BTreeMap<Span, DefInfo>,   // key: name span
    pub refs: BTreeMap<Span, Target>,    // key: identifier span of a use
    pub exprs: BTreeMap<Span, ExprInfo>, // key: expression span
    pub regions: Vec<Region>,            // blocks with their scope/mode
}
pub enum Target { Def(Span), Pack(PackRef), EnumValue{ty,value,game}, ScopeType(String),
                  GameObject{kind,id}, Keyword(String) /* root/prev/from/this */, Builtin(String) }
pub struct PackRef { pub kind: PackKind, pub march_name: String, pub game_name: String, pub scope: Option<String> }
pub enum PackKind { Effect, Trigger, Property, Link, Iterator }
pub struct DefInfo { pub name: String, pub kind: DefKind, pub span: Span, pub ty: Option<Type>,
                     pub detail: String, pub generated_ids: Vec<String>, pub loc: Vec<(String,String)>,
                     pub scope: Option<String>, pub value: Option<String> }
pub enum DefKind { Function, Method, Class, Const, Extern, ExtendVar, Param, Local{mutable:bool},
                   Declaration(String /*keyword*/), Construct }
pub struct ExprInfo { pub ty: Type, pub constant: bool, pub value: Option<String>, pub scope: Option<String> }
pub struct Region { pub span: Span, pub scope: Option<String>, pub mode: RegionMode }
pub enum RegionMode { Effect, Trigger, Comptime, Decls }
impl SymbolTable { fn target_at(&self, file, offset) -> Option<(Span,&Target)>;
                   fn def_at(&self, file, offset) -> Option<&DefInfo>;
                   fn expr_at(..) -> Option<(Span,&ExprInfo)> /* innermost */;
                   fn region_at(..) -> Option<&Region> /* innermost */;
                   fn references(&self, def: Span) -> Vec<Span>; }
```

- [ ] Tests in `crates/march-sema/tests/symbols.rs`: `stability` use → `Target::Pack` property with expr type `Percent`; call in file B → `Def(span of fn in A)`; event decl def has generated id `m.1`-style; param use → Def(param span) with kind Param; `capital` in an event option → link; region inside `option { }` has scope `Country`, mode Effect; broken file still records.
- [ ] Implement: wrappers `expr`/`name_value`/`member`/`call_expr` in symbols.rs (originals renamed `*_raw`); hooks `note_pack_call` in `pack_call`, `note_item_ref` in `item_value`, `bind_local` at let/var/for/param binds, `note_region` at function bodies/decl bodies/blocks/for bodies, `note_decl` in `nested_decl`; `finish()` adds defs for items, functions, extend vars and moves the table into `CheckOutput::symbols`.
- [ ] `cargo test -p march-sema` green, commit.

## Task 2: Seam + cache

- `Semantics::symbols(&self) -> Option<Arc<SymbolTable>>` (default `None`),
  `Semantics::game(&self) -> Option<&GameData>`; `SemaSemantics` keeps the last
  table. `Analysis` caches `(Vec<Diagnostic>, Option<Arc<SymbolTable>>)` per
  group; `Analysis::table(file) -> Option<Arc<SymbolTable>>` re-checks on demand.
- Test client harness reused from driver tests (`#[path]`); test
  `hover_shows_percent_for_stability_and_event_id`.

## Task 3: Hover (type, units, scope, constness, generated IDs, loc, pack docs, signature)
Tests: `hover_shows_percent_for_stability_and_event_id`, `hover_on_param_shows_type`,
`hover_function_call_shows_signature`, `hover_class_decl_lists_all_generated_ids`.

## Task 4: Navigation
definition / typeDefinition / references / documentHighlight from the table
(+ syntactic fallback). Tests: `definition_across_files`, `references_count`,
`document_highlight`, `type_definition_of_class_instance`.

## Task 5: Rename + prepareRename
Locals/params/functions/classes/extend vars/declarations; refuse pack items,
pack lib, invalid names; events/focuses (generated IDs) get `@renamedFrom(Old)`.
Tests: `rename_function_across_files`, `rename_event_inserts_renamed_from`,
`rename_refuses_pack_items_and_bad_names`.

## Task 6: Completion
Member chain type (table expr type at the receiver, else link walk from the
region scope), region mode filters effects/triggers, construct schema entries,
named args, enum values for enum-typed params, tags/states from GameData,
snippets. Tests: `completion_after_capital_dot` (has `civilianFactories`,
not `politicalPower`), `completion_after_capital_dot_in_broken_document`,
`completion_named_args_and_enum_values`, `completion_trigger_context`.

## Task 7: Signature help
MARCH functions (from the decl), pack calls (`CallDef` params, named), class
instantiations; active parameter by comma count / named arg. Test:
`signature_help_add_building_construction`.

## Task 8: Code actions
E0303 `5`→`5%`/`N days` (from help text), camelCase (`did you mean`),
`AND`/`OR`/`NOT` → `&&`/`||`/`!`, `@allow(lint)` for W11xx lints, missing
import (unknown name defined `pub` in another module), `@renamedFrom` for
W1130. Tests: `quick_fix_percent`, `quick_fix_allow_lint`, `quick_fix_import`.

## Task 9: Workspace symbols, folding, inlay hints, document links, semantic tokens
Inlay hints: generated IDs after declaration names, parameter names at call
sites; config `march.inlayHints.{generatedIds,parameterNames}`. Document links
for `@file("…")` (relative to the project's `src/`). Semantic tokens use refs
(scope/link → `namespace`/`property`, effect → `function`, trigger → `macro`
→ legend extended with modifiers `defaultLibrary`). Tests:
`workspace_symbols`, `folding_ranges`, `inlay_hint_event_id`,
`document_link_file_attr`, `semantic_tokens_distinguish_triggers`.

## Task 10: Client, docs, verification
VS Code settings + `initializationOptions`; README feature list; guide 01 VS
Code section, 03 `march lsp`; contract 04 seam note. `git merge main`, full
`cargo test --workspace`, clippy `-D warnings`, fmt, `npm run compile && npm test`.
