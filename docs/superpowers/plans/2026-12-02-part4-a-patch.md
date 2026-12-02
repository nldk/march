# Part 4 Track A — Patch Engine Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: superpowers:executing-plans. Steps use checkbox (`- [ ]`) syntax.

**Goal:** Implement the pinned `march_pdx::patch` API (`apply`, `drop_later_resets`, `view`) and `march_build::mods::game_file_layers`, generically (no game named), so Track B can write a mod's setup as changes on top of the game's own history file.

**Spec:** `docs/superpowers/specs/2026-12-02-march-studio-part4-setup-design.md` §2 (DLC option A), §3 (build output), §7 (bookmarks, variants).
**Parent plan:** `docs/superpowers/plans/2026-12-02-march-studio-part4.md` (Track A, Review Focus 1–2).

## Constraints

- Keep the Task 0 signatures; only additive changes.
- No game named in `march-pdx` / `march-build` sources (`core_is_game_agnostic`).
- Test fixtures are small hand-written texts in the format of a country history file; the test `CondEval` is a test-only struct (`has_dlc = "X"` read from the limit, a `DlcSet`-like `Vec<String>` of owned DLC).
- `CARGO_BUILD_JOBS=3` for every cargo command.

## Semantics decided here (builder's calls)

**Scopes.** An op reaches *scopes*: the top level of the file plus the body of every member of a **DLC chain**, recursively (a DLC `if` inside a DLC branch is reached too). A chain is an `if = { … }` followed by any `else_if = { … }` siblings and an optional `else = { … }`; it is a DLC chain when any `if`/`else_if` `limit` is a DLC condition per `CondEval::is_dlc_branch`. `if`, `else_if`, `else`, `limit` compare case-insensitively (`IF`, `ELSE`); so do all keys in paths. Date blocks are **not** scopes of `apply` (they are bookmarks: `AppendDateBlock` and `drop_later_resets` handle them).

**Insertion point** for new top-level content (Set of a key the file never sets, AddItem without an existing key, Raw): just before the first top-level date block, else at the end — so the game's later bookmark blocks still run after it, whatever order the game executes the file in.

- **Set { path, value }**: replace the value (keep operator) of every node at `path` in every scope (nested paths walk parent blocks found in every scope). Nothing found: for a nested path, add the missing child to the last top-level parent block if one exists; else create the nested structure at the insertion point.
- **RemoveItem { path, item }**: in every scope, at every node with the path's key: a scalar equal to `item` → the node goes; a block → its bare items equal to `item` go, and also a keyed child whose key is `item` (`set_technology = { tech_x = 1 }`); a block emptied by this → the node goes. `Ident` and `Str` with the same text are equal. Nothing removed anywhere → note "the game file doesn't have X in path".
- **AddItem { path, item }**: top level only. Existing top-level block at path → push the bare item unless present; existing scalar(s) only → new `key = item` after the last one; nothing → new `key = item` at the insertion point (nested: created under the last top-level parent, or as a new parent).
- **Remove { path }**: delete every node at `path` in every scope; a parent block emptied by this goes too.
- **AppendDateBlock { date, nodes }**: after the last top-level block whose date equals `date` (numeric compare: `1939.1.1` = `1939.01.01`); else before the first later date block; else after the last date block; else at the end.
- **Raw(nodes)**: at the insertion point, in order.
- **drop_later_resets(nodes, path, from)**: in every top-level date block with date > `from`, remove nodes at `path` (also inside any `if`/`else_if`/`else` there, recursively — the signature has no `CondEval`, and any later re-set, conditional or not, would undo the mod's value); emptied parent blocks go. One note per removal: "the game changes this again on <date> — your value is kept".
- **view(nodes, at, cond)**: resolve(top-level non-date nodes) ++ for each date block with date ≤ `at`, in date order (stable): resolve(body). resolve: a DLC chain whose every `if`/`else_if` limit is DLC → the first member whose limit `cond.takes` (an `else` always takes) is spliced in (without `limit`), resolved recursively; none → nothing. Other chains are kept as they are.
- **Dates**: a key is a date when it is 3 or 4 dot-separated integers (`1939.1.1`, `1936.1.1.12`); compared as integer tuples.

**Write-back fidelity.** Nodes not touched are never rebuilt (ops mutate in place), so `write_script` of the patched tree equals that of the original outside the change. Reader gaps that lose content a patched file must keep: script constants (`@x = 5`) are skipped and quoted keys lose their quotes. Fix additively: `reader::read_script_verbatim` keeps both (for files written back whole); `read_script` unchanged.

**`game_file_layers(install, variant_mods, rel)`**: walk `variant_mods` last to first: a mod having `rel` wins; a mod whose `descriptor.mod` has `replace_path` equal to `rel`'s folder (and lacks the file) hides everything below it → `None`; finally the install's file; else `None`.

## Tasks

### Task 1: reader fidelity
- [ ] Test (`crates/march-pdx/tests/reader.rs`): `verbatim_keeps_constants_and_quoted_keys` — `@x = 5\n"a b" = { c = @x }` reads to nodes `@x = 5`, `"a b" = { c = @x }` and writes back the same text.
- [ ] Test: `history_fixture_round_trips` — the fixture reads, writes, reads again to an equal tree; operators (`<`, `>`), quoted strings, fixed numbers survive.
- [ ] Implement `read_script_verbatim` (shared core with a `keep: bool` flag). Run, commit.

### Task 2: helpers + Set
- [ ] Tests (`crates/march-pdx/tests/patch.rs`, fixture `BEL_LIKE` with `capital`, `oob`, `set_technology`, `set_popularities`, `set_politics`, `add_ideas` (scalar and list), `if = { limit = { has_dlc = "A" } … } else = { … }`, an `IF` upper-case chain, a non-DLC `if`, `set_variable`, date blocks `1939.1.1`): `set_replaces_top_level_value`, `set_reaches_else_branches`, `set_nested_path_in_dlc_branch`, `set_new_key_goes_before_date_blocks`, `set_does_not_touch_non_dlc_if`, `set_does_not_touch_date_blocks`.
- [ ] Implement date parsing, chain detection, `visit_scopes`, Set. Run, commit.

### Task 3: RemoveItem / AddItem / Remove
- [ ] Tests: `removal_reaches_every_dlc_branch`, `remove_item_repeated_key_and_list_forms`, `remove_item_empties_list_node`, `remove_item_missing_is_a_note`, `remove_item_keyed_child`, `add_item_appends_to_top_level_list`, `add_item_after_repeated_scalars`, `add_item_new_key`, `remove_deletes_every_occurrence`.
- [ ] Implement. Run, commit.

### Task 4: AppendDateBlock, Raw, drop_later_resets
- [ ] Tests: `append_date_block_after_game_blocks`, `append_date_block_in_date_order`, `append_date_block_without_dates_goes_last`, `raw_goes_before_date_blocks`, `drop_later_resets_removes_and_notes`, `drop_later_resets_reaches_ifs_in_date_blocks`, `drop_later_resets_keeps_earlier_and_equal_dates`.
- [ ] Implement. Run, commit.

### Task 5: view
- [ ] Tests: `view_all_dlc_vs_none`, `view_splices_date_blocks_up_to_at`, `view_else_if_chain_takes_first`, `view_keeps_non_dlc_if`.
- [ ] Implement. Run, commit.

### Task 6: preservation
- [ ] `patch_keeps_everything_else`: one Set on the fixture → `write_script` differs from the original only on that line; DLC ifs, `set_variable`, date blocks intact.
- [ ] Property-style test with a small deterministic PRNG: random fixture trees (keys from a small alphabet, DLC/non-DLC ifs, date blocks, lists), random op on a random key → the tree with every node of that key stripped (recursively) is unchanged; same for `drop_later_resets`.
- [ ] `no_game_named` is covered by `core_is_game_agnostic`. Commit.

### Task 7: `game_file_layers`
- [ ] Tests (`crates/march-build/tests/mods.rs`): `variant_patches_included_mods_file` (two mods, last wins, else install), `game_file_layers_none_when_nobody_has_it`, `replace_path_hides_game_file`.
- [ ] Implement. Commit.

### Task 8: docs and checks
- [ ] Contract 2 §8 (reader: `read_script_verbatim`) and a new §8.1 "Patching a game file"; contract 4 crate table + key types (`patch`, `game_file_layers`); CHANGELOG (Tool).
- [ ] `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test --workspace --no-fail-fast` (all with `CARGO_BUILD_JOBS=3`). Commit.
