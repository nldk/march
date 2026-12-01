# Studio Track 4 — Inspector, Visual Lists and Row Pack Data — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** `march-studio-inspector`: a schema-driven Inspector for any declaration, visual condition/effect lists that round-trip to MARCH text exactly, and the HOI4 pack data (labels, groups, typed entries) the rows are built from.

**Architecture:** A headless model layer (no egui) parses the document text with `march_syntax`, locates the declaration named by a `DeclPath`, and turns blocks/clauses into rows whose printed text equals what `march fmt` prints; every user action becomes `march_edit::EditOp`s through an `InspectorEnv` trait (implemented for `StudioCtx` and for a test fake, because `Workspace` bodies are `todo!()` until Track 1 merges). An egui layer renders the model with a Wartime/Slate palette; screenshots come from `egui_kittest` (wgpu).

**Tech Stack:** Rust 2024, egui 0.37, egui-phosphor 0.14, egui_kittest 0.37 (dev, `wgpu`), march-syntax/sema/ir/gamepack/edit/studio-ui.

**Spec:** `docs/superpowers/specs/2026-12-01-march-studio-part1-design.md` (§5.2, §8a, §10) and the Track 4 brief in `docs/superpowers/plans/2026-12-01-march-studio-part1.md`.

## Global Constraints

- Pinned interfaces are kept exactly: `Inspector::new()`, `Inspector::ui(&mut self, ui, cx: &mut StudioCtx)`, `EffectList::ui(ui, cx, decl, block)`, `ConditionList::ui(ui, cx, decl, clause_or_block)`. Additions are reported.
- No edits to `march-edit` / `march-studio-ui` crates; no `hoi4` in `crates/march-studio-inspector/src`.
- Overlay data: only NEW `packs/hoi4/data/overlay/ui_*.toml` and `labels.toml`; never edit `country.toml`, `scopes.toml`, `state.toml`, `values.toml`.
- Row text == formatter text. A list or clause the rows cannot reproduce byte-for-byte is shown as code (never lossy).
- Game files are read at test time only (ignored tests); never copied.
- egui 0.37; `cargo test`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check` green.

## Review Focus

1. A block with comments / blank lines between statements → rows keep them (comment rows, `blank_before`) — test `rows_keep_comments_and_blank_lines`.
2. A statement the rows don't know (`let`, `paradox {}`, `@if`, user function with complex args) → a code row with its exact text — test `unknown_statements_become_code_rows`.
3. Parenthesised conditions the user wrote (`(a && b) || c`, `!(x)`) → groups keep parens; anything else falls back to code — test `conditions_round_trip_with_parens`.
4. Editing one row of a block containing a code row → the code row's text is re-emitted unchanged — test `editing_a_row_keeps_code_rows`.
5. Broken file (parse errors) → the inspector shows "fix the syntax error" and emits nothing — test `broken_file_emits_no_edits`.

---

### Task 1: Pack data — editor labels (done first, shared with the data sub-task)

**Files:** `crates/march-gamepack/src/data.rs`, `crates/march-gamepack/tests/load.rs`, `docs/contracts/02-game-pack.md` §4.8, `crates/march-hoi4/tests/ui_usage.rs` (ignored usage count), `packs/hoi4/data/overlay/ui_*.toml`, `packs/hoi4/data/overlay/labels.toml`, `crates/march-hoi4/tests/overlay.rs`.

**Produces:** `CallDef { label, group }`, `ParamDef { label }`, `PropertyDef { label, group }`, `LinkDef { label }`, `IteratorDef { label }`, `PackData.labels: Vec<LabelDef>`, `PackData::apply_labels()` (run by `from_toml` and `overlay`).

- [x] Test `labels_fill_entries_from_any_file` (both merge orders; own label wins).
- [x] Implement fields + `[[label]]`; fix struct literals in march-check/march-build tests and march-hoi4 docs.rs.
- [x] Data (delegated): ~150 labelled effects/triggers chosen from `ui_usage` counts; groups Politics, Stability & war support, Industry & buildings, Military, Diplomacy, Ideas & characters, Flags & variables, Events & flow. Tests `ui_entries_are_defined_once` (non-ignored) and the extended ignored docs test (param names appear in the docs section).

### Task 2: Locate declarations and canonical text (`src/model/source.rs`)

**Produces:**
- `pub fn find_decl(text: &str, path: &DeclPath) -> Result<DeclView, SourceError>` — `DeclView { keyword, name, for_path: Vec<String>, for_target: Option<String>, fields: Vec<FieldEntry{key, value}>, clauses: Vec<ClauseEntry{name, expr}>, blocks: Vec<BlockEntry{name, stmts_text}>, body_text: Option<String>, children: Vec<(keyword, name)>, attrs: Vec<(name, Option<args>)>, span }`; all texts are **canonical** (sliced from `march_syntax::format(text)` re-parsed).
- DeclPath segment name: identifier text, a string name's plain text, `#<n>` (1-based among same keyword) for `name none` constructs.
- `SourceError::{Broken(String), NotFound}`.

- [x] Tests: `finds_nested_option_by_text_name`, `canonical_block_text_matches_formatter`, `broken_file_is_reported`.

### Task 3: Effect rows (`src/model/rows.rs`)

**Produces:** `enum Row { Property{target, name, op, value}, Call{target, name, args: Vec<(Option<String>, String)>}, If{branches: Vec<(Vec<Cond>, Block)>, els: Option<Block>}, For{var, iter, filter: Option<Vec<Cond>>, body: Block}, Code(String), Comment(String) }` wrapped in `RowItem { row, blank_before, trailing: Option<String> }`; `Block { items, one_line }`; `parse_effects(stmts_text, &RowCtx) -> Vec<RowItem>`; `print_effects(&[RowItem]) -> String`. `RowCtx` holds the pack data (known properties/effects decide row vs code row).

- [x] Test `effect_rows_round_trip_examples`: every effect block / option body / function body in `examples/valid/*.march` → `print(parse(t)) == t`.
- [x] Tests `unknown_statements_become_code_rows`, `rows_keep_comments_and_blank_lines`, `editing_a_row_keeps_code_rows`.

### Task 4: Condition rows and reference chips (`src/model/conds.rs`)

**Produces:** `enum Cond { Compare{target, name, op, value}, Flag{target, name}, Call{target, name, args}, Not(Box<Cond>), Group{op: And|Or, items, parens}, Code(String) }`; `parse_condition_expr(&str) -> Vec<Cond>` (top-level `&&` list), `print_condition_expr`, `parse_trigger_block` / `print_trigger_block`; `RefsModel { groups: Vec<Vec<String>> }` (AND of OR groups) with `parse_refs(text, any: bool) -> Option<RefsModel>` and `print_refs`.

- [x] Tests `condition_rows_round_trip_examples` (all clauses + trigger blocks of examples), `conditions_round_trip_with_parens`, `refs_round_trip`.

### Task 5: "+ add" catalog (`src/model/catalog.rs`)

**Produces:** `Catalog::build(pack: &PackData, scope: Option<&str>, ctx: ListCtx) -> Catalog` with `groups: Vec<(String, Vec<CatalogEntry{label, detail, template: String, search: String}>)>`; labelled groups in the spec order, "Other" last; structural entries (If/else, For each …, All of/Any of/Not, MARCH code) in "Events & flow"; `Catalog::filter(&self, query) -> Catalog`.

- [x] Tests `grouped_menu_contains_labelled_entries` (e.g. "Add political power" under Politics for Country effects), `templates_parse_as_rows`, `filter_matches_label_and_name`.

### Task 6: Edit operations (`src/model/edit.rs`, `src/env.rs`)

**Produces:** `trait InspectorEnv { text, pack, schemas, decl_read_only, refs_of_kind, apply, select, sprite, notify_error }`; `StudioEnv<'a>(&mut StudioCtx)`; pure op builders `set_field`, `set_clause`, `set_block`, `set_body` (ReplaceText over the loose-statement range), `set_attribute`, `add_child`, `remove_child`, `move_child` (ReplaceText swap), `rename`.

- [x] Tests (fake env): `field_edit_emits_set_field`, `reward_row_edit_emits_set_block`, `option_body_edit_emits_replace_text`, `child_reorder_swaps_text`, `broken_file_emits_no_edits`.

### Task 7: UI (`src/ui/*`) and screenshots

Palette per theme (Wartime: #1f1d17/#26231b/#4a4433/brass #c9a75a, radius 3; Slate: #1b1e24/#22262d/blue #2d6cdf, radius 6), section headers, field rows, typed inputs (number+unit, enum/ref combo with search, bool toggle, icon picker with sprite + 🗺 reserved button for scope fields), row frames with phosphor icons, add menu popup with search, code boxes with syntax colouring from `march_syntax::lexer` and parse errors, read-only banner.

- [x] `tests/screens.rs` (ignored: needs a GPU): render the focus `Industry` and the event `CrisisInBrussels` inspectors in both themes to `target/studio-screens/inspector-{focus,event}-{wartime,slate}.png`; look at them.
- [x] Kittest interaction test `add_menu_click_emits_edit` (no GPU needed).

### Task 8: Finish

- [x] `git merge main`; `cargo test --workspace`; `cargo clippy --all-targets -- -D warnings`; `cargo fmt --check`.
