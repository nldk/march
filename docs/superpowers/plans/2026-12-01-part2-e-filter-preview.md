# Studio Part 2, Track E: `where`-Filter Preview Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Show on the Map tab which states/provinces/countries a `for (x in <list> where (…))` selects, evaluated exactly like the build, and give the map picker a compile-time constraint check.

**Architecture:** Two halves. (1) `march-sema` records, while checking, the result of every `where` filter over a compile-time list (`SymbolTable::filters`, so preview = build by construction) and offers a standalone evaluator `march_sema::filter::GameQuery` (game data + pack, no project) for picker constraints and ad-hoc filters, sharing the loop's own filter step. (2) `march-studio-ui` gets a generic `MapHighlight` request on `StudioCtx`; the code tab sets it from the filter under the cursor; `march-studio-map` draws it (tint + outline + count badge) and fits the camera on "Show on map".

**Tech Stack:** Rust 2024, egui 0.37, wgpu (WGSL), march-sema comptime evaluator.

**Spec:** `docs/superpowers/specs/2026-12-01-march-studio-part2-map-design.md` (goal "Filter preview"); parent plan `docs/superpowers/plans/2026-12-01-march-studio-part2.md` (track M3).

## Global Constraints
- Additive only in shared crates (`march-sema`, `march-edit`, `march-studio-ui`); keep `game_prop`/`parse_prop` and `GameIndex` lookups as they are (hash lookups, no scans).
- Results equal what `for (s in states where (…))` produces in a build.
- Filter over all states < 20 ms (release).
- Core crates game-agnostic: no `hoi4` in `src/` of studio crates.

## Review Focus
1. Filter that is only known in the game (`s.isCoastal` trigger, runtime iterator `ownedStates`) → no wrong preview; an explanation instead (`runtime_filter_is_not_previewed`).
2. A `for` inside a function body checked generically (parameter in the filter) → no "0 match" preview from the generic pass (`generic_pass_is_not_recorded`).
3. A loop evaluated several times (class instances) → union of the matches (`class_instances_union`).
4. Code edited since the last check → the preview keeps the last current result, never uses shifted spans (`stale_check_is_ignored`).
5. Constraint with an error (`owner == NOPE`) → `Err(diagnostics)`, not "nothing matches" (`bad_constraint_is_an_error`).

---

### Task 1: march-sema — recorded filters + `GameQuery`
**Files:** Create `crates/march-sema/src/filter.rs`, `crates/march-sema/tests/filter.rs`; modify `stmt.rs` (both `for` sites use one `where_keeps` step), `items.rs` (`const_bool_known`), `expr.rs` (`subject` for bare names), `checker.rs` (`with_game`, `subject`, setup phases), `symbols.rs` (`FilterInfo`, `SymbolTable::filters`, `filter_at`), `lib.rs`.

**Produces:**
- `SymbolTable::filters: Vec<FilterInfo>`; `FilterInfo { span, filter, var, kind: Option<String>, ids: Vec<String>, total: usize, runs: u32, unknown: bool }`; `SymbolTable::filter_at(file, offset) -> Option<&FilterInfo>`.
- `filter::GameQuery::new(game: &GameData, pack: &dyn GamePack)`; `.filter(list_or_kind, var, condition) -> Result<Vec<String>, Vec<Diagnostic>>`; `.matching(kind, constraint) -> Result<Vec<String>, _>` (bare names and `this` are the candidate); `.matches(kind, id, constraint) -> Result<bool, _>`. Free functions `filter_objects`, `matches`.
- Tests: API == loop result for owner, coastal, continent, id ranges, `contains`; constraint matching; Review Focus 2, 3, 5; ignored perf test over the installed game (< 20 ms).
- Commit early (picker track depends on it).

### Task 2: game data on the check snapshot
`march-edit`: `CheckSnapshot::game: Option<Arc<GameData>>` and `pack: Option<Arc<dyn GamePack>>` (the layered pack the check used), so the Studio can run `GameQuery`.

### Task 3: `MapHighlight` in march-studio-ui
`MapHighlight { set, clear, get, generation, show_on_map, take_show, take_fit }`, `Highlight { objects: Picked, label, note }`; `StudioCtx::highlight`. `filter_preview(ws, file, offset) -> Option<FilterPreview>` from the current snapshot (Review Focus 1, 4). Unit tests.

### Task 4: map overlay
`Tables` flag `FLAG_HIGHLIGHT`, `Scene::mark_highlight`, shader tint + outline + dim the rest, count badge, fit-to-highlight. Tests on table state; screenshots both themes in `target/studio-screens/`.

### Task 5: shell wiring
Code tab: filter under the cursor → highlight + bar "12 states match · Show on map"; Show on map opens/focuses the Map tab (when the map tab exists) and fits. Final: merge main, workspace tests, clippy, fmt.

## Status (done)
- Tasks 1–5 implemented. Measured on the 1.20 install (release): game data index 3 ms; `filter` over 1,081 states 0.6–2 ms; `matching` over all provinces 11 ms.
- Screenshots: `target/studio-screens/map_filter_highlight{,_game}_{wartime,slate}.png` (`cargo test --release -p march-studio-map --test highlight_screens -- --ignored`).
- Shell: "Show on map" sets `MapHighlight::show_on_map`; the Map tab (track B) consumes `take_show()` and its `MapView::ui` follows the request (`sync_highlight`, `take_fit`).
- Limits: loops the game runs (`ownedStates`, `allStates`) are not previewed; `GameQuery` has no project context (constants/functions of the mod are not visible to constraints, only the game's objects and the pack); the fit box of a highlight across the date line spans the map.
