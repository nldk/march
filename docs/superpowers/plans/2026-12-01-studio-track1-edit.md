# Studio Track 1 — `march-edit` (headless document model) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Implement the pinned `march_edit::Workspace` API: in-memory documents, source-preserving edits, per-file undo/redo, atomic saving and autosave, external-change handling and background checking with the same checker as `march build`.

**Architecture:** One `Document` per `src/**/*.march` file holds text, current parse (plus last good parse), the brace map from the lexer and undo/redo stacks. Every `EditOp` is turned into text splices on one file: splice raw text, re-parse, re-print just the touched node(s) with the new `march_syntax::format_node`, re-parse again and refuse the edit if it introduced parse errors. A notify watcher feeds `poll_external`; a worker thread checks the in-memory texts through `march_driver` and publishes `CheckSnapshot`s into a shared slot (latest version wins).

**Tech Stack:** Rust 2024, march-syntax / march-sema / march-driver / march-build, notify 8, tempfile (tests), march-hoi4 (tests only).

**Spec:** `docs/superpowers/specs/2026-12-01-march-studio-part1-design.md` (§5.1, §5.3, §8b), parent plan `docs/superpowers/plans/2026-12-01-march-studio-part1.md` (Task 0 pinned interfaces, Track 1).

## Global Constraints

- Pinned signatures in `crates/march-edit/src/lib.rs` must not change; additions allowed and reported.
- Edits rewrite only the affected node's span; untouched text byte-identical (comments kept).
- Same parser/checker as `march build` (no second implementation); project loading uses `LoadOptions { offline: true }`.
- No `hoi4` in `crates/march-edit/src` (game-agnostic); march-hoi4 only as dev-dependency.
- Never panic on broken files: `EditError::Broken`, listing keeps the last good parse.
- Must compile on Windows/macOS (atomic save via rename in the same folder; no Linux-only APIs).
- `cargo test`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check` green; tests use temp dirs only.

## Review Focus

1. Hand-written file with comments and odd spacing, one field edited → bytes outside the node identical (`untouched_text_is_byte_identical`, Task 3).
2. File edited externally while Studio has unsaved changes → `Conflict`, nothing lost, save refuses until resolved (`external_change_while_dirty_is_a_conflict`, Task 6).
3. Half-typed declaration → edits on it return `EditError::Broken` with the parser message, other declarations stay editable, listing uses the last good parse (`edit_on_broken_file_is_refused_cleanly`, Task 4).
4. Large project → `request_check` returns immediately, result computed on a worker thread, stale results never replace newer ones (`check_runs_off_thread`, `stale_check_results_are_dropped`, Task 7).
5. Edit value text that does not parse (`time = 70 days {`) → `EditError::Invalid`, document unchanged (`invalid_value_is_refused`, Task 3).

## File Structure

- `crates/march-syntax/src/format.rs` — add `pub fn format_node(text: &str, start: u32, end: u32) -> Option<String>` (re-exported from lib.rs).
- `crates/march-driver/src/lib.rs` — add `pub fn check_project_full(project, variant, pack, game, assets) -> Checked` (check + codegen diagnostics + lints/save-compat, as the build reports them); lints shared with `lsp.rs`.
- `crates/march-edit/src/lib.rs` — public types, `Workspace` (thin; delegates).
- `crates/march-edit/src/doc.rs` — `Document` internals: parse state, brace map, line/indent helpers.
- `crates/march-edit/src/find.rs` — `DeclPath` resolution and `decls()` listing.
- `crates/march-edit/src/ops.rs` — `EditOp` → splices (SetField/Clause/Block/Attribute, Add/Remove/Rename, ReplaceText).
- `crates/march-edit/src/schema.rs` — construct schema summaries read from the pack's `lib/` ASTs (name kind, fields, clauses, blocks, body).
- `crates/march-edit/src/history.rs` — undo/redo of inverse text edits, coalescing of typing.
- `crates/march-edit/src/disk.rs` — atomic save, watcher, external-change processing.
- `crates/march-edit/src/check.rs` — worker thread and snapshots.
- `crates/march-edit/tests/*.rs` — integration tests (temp project with `mod.toml` + `src/`).

---

### Task 1: `format_node` in march-syntax

**Files:** Modify `crates/march-syntax/src/format.rs`, `crates/march-syntax/src/lib.rs`; Test `crates/march-syntax/tests/format_node.rs`.

**Interfaces — Produces:** `march_syntax::format_node(text: &str, start: u32, end: u32) -> Option<String>`: prints the consecutive sibling nodes (items, body entries, statements, class/extend/schema entries) lying inside `start..end` with the formatter's rules, comments in the range kept, indentation relative to 0, lines joined with `\n`, no trailing newline. Finds the list by descending into the node that contains the range; `None` if a node partly overlaps the range, nothing matches, or a parse error lies inside the range (errors elsewhere are fine).

- [ ] Tests: `formats_one_field_entry` (`time =   70 days` → `time = 70 days`), `formats_nested_block_with_comment` (block with a `// c` line keeps it, inner lines indented 4), `two_sibling_statements`, `partial_overlap_is_none`, `error_inside_range_is_none`, `error_elsewhere_is_fine`.
- [ ] Implement: `find_list` descent over `Node` children; reuse `Formatter::list`.
- [ ] `cargo test -p march-syntax` green; commit `feat(syntax): format_node prints one node`.

### Task 2: Workspace open, documents, decl listing and resolution

**Files:** `lib.rs`, `doc.rs`, `find.rs`, `schema.rs`; Cargo deps march-driver, march-build, notify; dev-deps tempfile, march-hoi4; Test `tests/listing.rs`.

**Interfaces — Produces:** `Workspace::open` reads `mod.toml` presence (else `EditError::Invalid`), every `src/**/*.march` (paths project-relative, e.g. `src/main.march`), library files (read-only, path = their display path) via `Project::load` offline. `decls()` lists generic declarations at every depth (through `@if` groups), plus functions/classes/consts/externs/extend at top level (keywords `effect`, `trigger`, `comptime fn`, `class`, `const`, `extern`, `extend`). Segment name: identifier text, string content (raw text between quotes when interpolated), `""` for unnamed; repeated (keyword, name) siblings get `name#2`, `name#3`. `read_only` for declarations inside `comptime` blocks/statements, class bodies, library files, and (broken files) declarations not found or overlapping errors in the current parse. `generated_id` from the latest snapshot's `SymbolTable` defs (by name span when the file is unchanged since the check, else by keyword + name). Additions: `Workspace::decl(&self, &DeclPath) -> Option<&GenericDecl>`, `Workspace::ast(&self, file) -> Option<&SourceFile>`.

- [ ] Tests: `lists_nested_focuses_and_options`, `string_names_and_duplicates`, `comptime_class_and_library_decls_are_read_only`, `open_without_manifest_is_an_error`.
- [ ] Implement; commit.

### Task 3: Field, clause, block and attribute edits

**Files:** `ops.rs`, `doc.rs`; Test `tests/edits.rs`.

Algorithm per op: compute splices on the current text → apply → re-parse → `format_node` over the new node range, re-indented with the node line's indentation (4-space groups converted to the file's indent unit; file newline style) → re-parse; if the error count grew, refuse with `Invalid` and keep the old text. Insertions go on their own line after the anchor's line (after a trailing comment); one-line blocks/declarations without a body are re-printed whole (smallest enclosing declaration). Removal deletes whole lines when the node is alone on its lines (incl. a trailing comment), else the span plus adjacent spaces. Clauses: header clause or body `name(expr)`; new `refs` clauses go in the header, others in the body (schema). `SetBlock` with `block == "body"` on a `body: effect|trigger` construct replaces the loose statements. `SetAttribute`: `Some("")` → bare `@name`.

- [ ] Tests: `untouched_text_is_byte_identical`, `set_existing_field`, `add_field_after_last_field`, `remove_field_removes_line`, `add_field_to_one_line_decl`, `set_header_clause_and_remove`, `set_body_clause`, `set_block_replaces_and_keeps_one_line_style`, `set_option_body`, `attribute_add_replace_remove`, `invalid_value_is_refused`, `crlf_file_keeps_crlf`, property test `field_edits_on_every_valid_example`.
- [ ] Implement; commit.

### Task 4: Add/Remove/Rename/ReplaceText and broken files

**Test:** `tests/structure.rs`. `AddDecl` appends at the end of file (blank-line separated) or as last entry of the parent; unknown file → new in-memory dirty document (must be `.march` below the root). `RemoveDecl` removes the item with its attributes and preceding `///` docs, collapsing a doubled blank line. `RenameDecl` replaces the name (string names re-quoted and escaped), adds `@renamedFrom(Old)` when the construct schema name is `id numeric|prefixed` and the declaration has no `@id`/`@renamedFrom`; same-file references renamed via fresh check symbols, else sibling header clauses / attribute args naming the old identifier. `ReplaceText` checks bounds/char boundaries only (may break the file).

- [ ] Tests: `add_decl_top_level_and_nested`, `add_decl_creates_new_file`, `remove_decl_with_attributes`, `rename_adds_renamed_from`, `rename_option_text_has_no_renamed_from`, `rename_updates_requires`, `replace_text_bounds`, `edit_on_broken_file_is_refused_cleanly`.
- [ ] Implement; commit.

### Task 5: Undo/redo

**Files:** `history.rs`. Each applied edit stores one inverse replacement (common prefix/suffix diff of before/after). Undo/redo per file; survive saves; cleared on reload; consecutive `ReplaceText` typing within 1 s at the previous end coalesces. `dirty` = text differs from last saved/loaded text. Additions: `can_undo(file) -> bool`, `can_redo(file) -> bool`.

- [ ] Tests: `undo_redo_round_trip`, `new_edit_clears_redo`, `undo_to_saved_state_is_clean`, `typing_coalesces`, `undo_survives_save`.
- [ ] Implement; commit.

### Task 6: Saving, autosave and external changes

**Files:** `disk.rs`. Atomic save: write `.<name>.march-edit.tmp` in the same folder, `sync_all`, rename. Watcher (notify, recursive on `src/`) events → `poll_external`; own writes ignored by comparing disk content with the last saved text. Clean doc changed → `Reloaded` (undo cleared); dirty → `Conflict` once per distinct disk content; `resolve_conflict(keep_mine=true)` makes the next save overwrite, `false` loads the disk text. `save` refuses an unresolved conflict and detects a not-yet-polled external change (queued `Conflict`). `save_all` skips conflicted files. `autosave_due(now)` = some dirty doc's first unsaved edit ≥ 120 s before `now`. Additions: `rescan() -> Vec<ExternalChange>` (compare every file with disk, also new/deleted files), `conflict_text(file) -> Option<&str>`.

- [ ] Tests: `save_and_reload`, `save_is_atomic_and_creates_new_files`, `own_write_is_ignored`, `external_change_on_clean_file_reloads`, `external_change_while_dirty_is_a_conflict`, `resolve_keep_mine_then_save_overwrites`, `resolve_load_file`, `autosave_due_after_two_minutes`, `deleted_file`.
- [ ] Implement; commit.

### Task 7: Background checking

**Files:** `check.rs`; march-driver `check_project_full`. Worker thread (64 MiB stack, spawned on first request, exits when the workspace drops) receives `(version, texts)`; drains to the newest request; loads the project offline, registers the pack lib, overrides own file texts (new docs appended as own files), builds icon names once per icon set, loads game data once (`GameSource` default `from_env`), runs `check_project_full`, maps diagnostics to display paths, stores the snapshot if its version is newer, calls the notify callback. Panics in the checker become an error diagnostic. Additions: `set_game_source(GameSource)`, `set_variant(VariantSpec, debug: bool)`, `set_check_notify(Arc<dyn Fn() + Send + Sync>)`, `check_is_current() -> bool`.

- [ ] Tests: `check_runs_off_thread`, `check_sees_unsaved_text`, `stale_check_results_are_dropped`, `check_reports_parse_errors_of_broken_file`, plus driver test `check_project_full_reports_lints`.
- [ ] Implement; commit.

### Task 8: Finish

- [ ] `git merge main`; `cargo test --workspace`; `cargo clippy --all-targets -- -D warnings`; `cargo fmt --check`; commit.
