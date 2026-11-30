# Fix pass (build side) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Fix review findings I1, layout, I2, I5, I6 and two minor ones in the build side of MARCH.

**Architecture:** Each finding is a local change with its own failing test. Two additive interface changes: `LoweringHook` gains default methods `replaces_loc()` and `lint()`; `GamePack` gains `descriptor_preserved_keys()`; `CheckOutput`/`Program` gain `temporaries`.

**Tech Stack:** Rust workspace, cargo test/clippy/fmt.

**Spec:** the review findings handed to this agent (I1, layout, I2, I5, I6, minor).

## Global Constraints

- Stay out of `crates/march-sema` (except the minimal additive `temporaries` record), `crates/march-hoi4/src/event.rs`, `packs/hoi4/data/overlay`, `crates/march-hoi4/src/docs.rs`, and the guide's language tour outside the focus-tree paragraph.
- New codes registered in contract 4 §codes.
- Core crates never mention a game (`core_is_game_agnostic` test).
- `march_preview` positions equal hook positions.

## Review Focus

- Pins closer than two units on one row → E1314 (not silent overlap).
- A `rightOf` target that itself had to move: the hinted focus follows the final position.
- A MARCH install made before the marker existed: refused with a message naming `--force`.
- A project whose `target/` was cleaned: W0702 must not advise deleting entries.
- Deeply nested `else if` chains / unary operators, not only brackets.

---

### Task 1: I6 — hook-owned localisation
- Test (`march-codegen/tests/generate.rs`): a hook with `replaces_loc() == true` → only its output keys in the loc file; CSV export via `march-cli` e2e: each focus text once.
- `LoweringHook::replaces_loc(&self) -> bool { false }`; `FocusTreeHook` → true; codegen skips `decl_loc` when true. Contract 2 §6.

### Task 2: I1 — focus tree selection
- Tests in `march-hoi4/tests/focus.rs`: tagged → `factor = 0 modifier = { add = 20 tag = BEL }`; `default = true` → `factor = 2`; `weight = 50` overrides; neither → W1316 from `lint`.
- `focus.march`: `field weight: Int = 0` (0 = automatic). `LoweringHook::lint(&self, &LoweringInput) -> Vec<Diagnostic>` called by codegen. Docs: contract 2 §7, guide focus paragraph, contract 4 code.

### Task 3: Layout
- Tests: `right_of_follows_displaced_target` (A, E rightOf A, F at 0,0 → E.x = A.x + 2), `below_never_squeezes_between_siblings`, `rows_keep_box_width` property over random trees (|dx| ≥ 2 per row), `pins_too_close_e1314`.
- Rewrite placement: each focus placed after its anchor (primary parent, or hint target), pinned → hinted → auto among ready ones; auto/below shift right, rightOf right, leftOf left until ≥ 2 units from every placed focus on the row; auto children use their tidy offset from the parent's final position.

### Task 4: I2 — install safety
- Tests (`march-build/tests/install.rs`): foreign folder refused, files kept; `force` replaces; marker written; `remote_file_id` preserved.
- `install_with(built, manifest, pack, mod_dir, InstallOptions { force })`; `GamePack::descriptor_preserved_keys()` (HOI4: `remote_file_id`); CLI `--force` on install/test/watch; CLI reference.

### Task 5: I5 — save checks
- Tests: temporaries excluded from `SavedIds`; debug build then release build → no W1130/W0702; variant kr then default → no W0702; W0702 help no longer says delete.
- `Program::temporaries` (from sema `Checker::temp`/param vars); ids record per build kind `<mod>.ids.json` / `<mod>.debug.ids.json` with `used_keys`; W0702 consults every record under `target/*/`.

### Task 6: Minor
- `add_namespace` duplicates: codegen drops a repeated identical top-level scalar node from hook output in one file.
- Parser nesting limit E0109 (bracket depth > 100) with test on 5000 parens / nested ifs.
