# Showcase Mod ("Belgium Rework") Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A large, realistic MARCH project in `showcase/` (mod id `showcase_belgium`) that builds with zero errors, loads in HOI4 1.20, serves as the MARCH Studio demo, and is built by a cargo integration test.

**Architecture:** A `march new`-style project: `mod.toml`, `src/` split into modules (`common`, `tree/*`, `events/*`, `tests`), `icons/` with generated PNGs, `loc/translations.csv`. Only files under `showcase/`, one test file and docs change; language problems are reported, not fixed.

**Tech Stack:** MARCH (`target/release/march`), the HOI4 pack compiled into the binary, the installed HOI4 1.20 for comptime game data, Python (stdlib `zlib`/`struct`) for icon PNGs, Rust integration test.

**Spec:** the task brief (showcase mod request, 2026-12-01).

## Global Constraints

- Mod id `showcase_belgium`, name "Belgium Rework"; layout as produced by `march new`.
- ~60 focuses (industry, politics with mutually exclusive paths, military, diplomacy); classes for state-development branches over real Belgian states (6 Flanders, 34 Wallonia, 977 Antwerp, 980 Ardennes) found by comptime over game data; `@layout`; `requires`/`excludes`.
- ~25 events in chains: news events, state events, fired from focuses and decisions, options with conditions, game-value arithmetic.
- Functions, `extend` vars, `test` blocks, a few generated focus icons, translations CSV with some French.
- `march build` zero errors, minimal warnings (each remaining one explained).
- No game files copied; real tags/states/sprites referenced by name only.
- Spirits/decisions/characters: use constructs if they reach main, else raw `paradox { }` with `@file`, and record the gap.

## Review Focus

- Building without an installed game (CI): the comptime state list is empty — the test must skip, not fail, when HOI4 is missing.
- Generated focus `x`/`y` overlap or off-screen positions from `@layout` mixed with class branches — check `march preview` and the output file.
- Localisation keys with non-ASCII text (`Liège`, French column) — check BOM/UTF-8 in the output.
- Event ids stable across rebuilds (`march.ids.toml` committed).
- Warm rebuild speed and LSP check time on a project of this size.

---

### Task 1: Project skeleton and common module
**Files:** `showcase/mod.toml`, `showcase/.gitignore`, `showcase/src/common.march`
- [ ] `march new` into a scratch dir, copy layout, set id/name, add `[localisation] languages = ["french"]`.
- [ ] `common.march`: `extend Country` vars (`reformProgress`, `neutralityPressure`…), effects/triggers/comptime fns used by tree and events.
- [ ] `march build -C showcase` → `Built`. Commit.

### Task 2: Focus tree (~60 focuses)
**Files:** `showcase/src/tree/*.march`
- [ ] Industry branch + `StateDevelopment` class instantiated by comptime over `states where (owner == BEL)` (European ones), coastal subclass.
- [ ] Politics with three exclusive paths, military, diplomacy; `@layout` overrides. `march preview` sanity check. Commit.

### Task 3: Events (~25) and decisions
**Files:** `showcase/src/events/*.march`
- [ ] Chains fired from focus rewards; news events; state events; option conditions; game-value arithmetic. Commit.

### Task 4: Tests, icons, translations
**Files:** `showcase/src/tests.march`, `showcase/tools/make_icons.py`, `showcase/icons/focus/*.png`, `showcase/loc/translations.csv`
- [ ] `test` blocks; icons drawn programmatically; `march loc export` then fill French for a handful. Commit.

### Task 5: Integration test and verification
**Files:** `crates/march-cli/tests/showcase.rs`
- [ ] Test copies `showcase/` to a temp dir, runs `march build` with the installed game (skips with a message when none), asserts success and no `error[`. Assert a few generated files exist.
- [ ] Timings (cold/warm build, LSP check) with the release binary; read generated script.
- [ ] `git merge main`, `cargo test --workspace`, clippy, fmt. Commit.
