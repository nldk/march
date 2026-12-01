# Showcase Friction Fixes Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Remove the language friction the showcase mod (Belgium Rework) ran
into, then rewrite the showcase without its workarounds.

**Architecture:** Name resolution fixes live in `march-sema` (imports,
visibility, bare method calls, scope calls). Game knowledge stays in pack data
(`packs/hoi4/data/overlay/*.toml`, new data in new files) and `GamePack`
capabilities with defaults; core crates keep no HOI4 names
(`core_is_game_agnostic`). Lints live in `march-check`/`march-sema`; the
install record for W1130 in `march-build`.

**Tech Stack:** Rust 2024 workspace, existing crates only.

**Spec:** task brief (agent prompt, 2026-12-01) + contracts 1–4.

## Global Constraints

- Every generated form verified against HOI4 1.20 `documentation/*.md` and vanilla files; nothing copied.
- TDD per item: failing test first. Contracts 1/2/3/4, guide 02 tour and CHANGELOG updated with each item; new codes registered in contract 4.
- `march-sema` `game_prop`/`parse_prop` belong to the LSP/performance agent: change them minimally (item 7 only).
- Commits end with `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`.

## Decisions

- **Visibility.** Nested declarations take their top-level declaration's
  visibility; `pub` may also be written on a nested declaration (`pub focus X`
  inside a tree) and on `extend` members (`pub var`, `pub effect`), which makes
  that one public. Using a private item, method or variable of another module
  is E0202 "`x` is private to module `y`; mark it `pub`".
- **Imports by name** are resolved in two passes: names found among items
  (functions, consts, classes, externs) right away, the rest after
  declarations got their names (`collect_decl_names`).
- **Bool variables** are 0/1 numbers: `x = true` → `set_variable = { x = 1 }`,
  `when (x)` → `check_variable = { x > 0 }`, `!x` → `NOT = { … }`.
- **Bare method calls**: inside a scope, `name()` finds an `extend` method of
  the current scope type after items and before pack effects.
  `scope.freeEffect()` runs a free `effect`/`trigger` in that scope.
- **Province**: a pack `[[scope]]` (`list = "provinces"`, ids from
  `map/definition.csv` land provinces), literal `Province(1234)`;
  `addBuildingConstruction(province: …)`.
- **Comptime ids**: `id` of a game object is `Int` when it is numeric
  (states, provinces), else a `String`; numeric props are numbers.
- **Percent as number**: `x.value` on a `Percent`/`Days` gives the plain
  `Fixed`/`Int` (`5%.value` = 0.05; runtime too).
- **Effect temporaries**: packs opt in (`GamePack::effect_temporaries`) to
  temporaries written with the temp-variable syntax in effects
  (`IrEffect::SetTemp`/`TempOp`; HOI4 `set_temp_variable` is an effect in
  1.20 and vanilla reads temp variables across scopes in one execution).
- **W1130** compares against the record `march install` writes
  (`<mod_id>.installed.ids.json`), not the last build.
- **Own flags**: `flag Name: Country` item → `<mod_id>__Name`, kind `Flag`.

## Tasks

- [x] 1. Imports of declarations by name (sema test with `pub event` and `pub focusTree` children; E0201 gone).
- [x] 2. `pub` on nested declarations (parser + formatter + sema); `pub` on extend members; E0202 for private members (test message).
- [x] 3. Bool extend vars: set 0/1, condition `x > 0`, `!x`.
- [x] 4. Bare extend-method calls; free effect on another scope.
- [x] 5. Pack data: `allCountries` iterator, `addBuildingConstruction(province:)`, `flag` declarations.
- [x] 6. `Province` scope: pack data, game data from `map/definition.csv`, docs/examples.
- [x] 7. Comptime ids as Int; numeric props; state `coastal`/`continent` if the checker's data has them.
- [x] 8. Warnings: unknown event picture/focus icon sprite (W1106 machinery), unused import, local declaration shadowing an import.
- [x] 9. `.value` on Percent/Days.
- [x] 10. Effect-side temporaries with `set_temp_variable`.
- [x] 11. W1130 against the installed build's record.
- [x] 12. Showcase rewrite (imports by name, bare calls, own flags, Province, spirit/decision/character constructs); `march build` 0/0.
- [x] 13. Merge main, full test/clippy/fmt, ignored real-install tests.

## Left open

- W1106 (unknown event picture / focus icon) already ran in `march build`
  and `march check` when the game's sprites are known; editors
  (`march_driver::check_project_full`, the language server) still check
  without sprites.
- Province completion/hover in the language server (march-lsp is owned by
  the LSP work); provinces reach it through `Semantics::game()` objects.
- `trigger_form` of iterators (`any_country`) is pack data only: MARCH has
  no loop in conditions yet.
