# National Spirits, Decisions and Characters Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** `spirit`, `decisionCategory`/`decision` and `character` constructs in the HOI4 pack, with typed modifier blocks, typed references and game-data enums, generating script identical in shape to HOI4 1.20.

**Architecture:** Three new pack constructs (MARCH schemas in `packs/hoi4/lib`, Rust hooks in `crates/march-hoi4`). Three additive core changes: a `modifier` block kind (syntax → schema → IR → checker), enums whose values come from game data, and container merging of output files (`GamePack::merge_depth`).

**Tech Stack:** Rust workspace, TOML pack data, insta snapshots.

**Spec:** `docs/superpowers/specs/2026-12-01-march-ideas-decisions-characters.md`

## Global Constraints

- Core crates never mention a game (`crates/march-cli/tests/core_is_game_agnostic.rs`).
- Never copy Paradox content into the repo: fixtures are hand-written; generated layer stays in the user cache.
- Every diagnostic code is registered in contract 4 §4.
- Every ```march block in `docs/guide/02-language-tour.md` parses (`crates/march-cli/tests/guide.rs`).
- Commits end with `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`.

## Review Focus

- Two spirits / two characters for one tag / two recruited characters in one build: one wrapper block per file (merge test in Task 3, e2e in Task 9).
- A character with two advisor roles: distinct `idea_token`s (Task 8 test).
- Degraded mode (no game): traits and sub-ideologies accepted with W0301, never E0201 (Task 2 test).
- A modifier written with the game name (`stability_factor`) or its camelCase: E0611 with a help naming `stability` (Task 1 test).
- A project icon used as spirit picture / decision icon resolves to the generated sprite name (Task 6/7 tests).

---

### Task 1: Modifier block kind (core) and `[[modifier]]` data

**Files:** Modify `crates/march-syntax/src/{ast.rs,parser/item.rs,format.rs}`, `crates/march-ir/src/{construct.rs,ir.rs}`, `crates/march-gamepack/src/data.rs`, `crates/march-sema/src/{schema.rs,decl.rs,lowering.rs,codes.rs}`, new `crates/march-sema/src/modifier.rs`, `crates/march-codegen/src/functions.rs`, `crates/march-check/src/program.rs`, `crates/march-lsp/src/pack.rs`. Tests: `crates/march-syntax/tests/parser_items.rs`, `crates/march-sema/tests/modifiers.rs`.

**Interfaces — Produces:**
- `ast::Context::Modifier`; schema text `block x: modifier`.
- `construct::BlockCtx::Modifier`; `ir::IrBlock::Modifiers(Vec<IrModifier>)`; `ir::IrModifier::{Set { game_name: String, value: PdxValue, span: Span }, Raw { text: String, span: Span }}`.
- `data::ModifierDef { game_name, march_name, ty: Option<ParamType>, unit: Option<ParamUnit>, categories: Vec<String>, label: String, group: String, description: String }`, `PackData::modifiers` (TOML `[[modifier]]`, merged by `game_name`), `PackData::modifier(game_name)`.
- `march_codegen::lower_modifiers(&[IrModifier]) -> Vec<PdxNode>` (Bool → Int 1/0).

- [ ] Test: parser accepts `block modifiers: modifier`; formatter round-trips it.
- [ ] Test (`modifiers.rs`, fake pack with `[[modifier]] stability_factor → stability, percent`, `political_power_gain fixed`, `disable_x bool`): `modifiers { stability = -5% politicalPowerGain = 0.1 disableX = true }` → `IrBlock::Modifiers` with values `-0.05`, `0.1`, `1`; `stability = 5` → E0303; `stabilityFactor = 5%` → E0611 with help containing "`stability`"; `stability += 1%` → E0606; `stability = this.stability` → E0401; duplicate → E0606; `paradox { x = 1 }` kept raw.
- [ ] Implement; register E0611 in `codes.rs`; run `cargo test -p march-syntax -p march-sema`; commit.

### Task 2: Enums backed by game data (core)

**Files:** `crates/march-gamepack/src/data.rs` (`EnumDef::objects: Option<String>`, serde default), `crates/march-sema/src/expr.rs` (`enum_value`), tests in `crates/march-sema/tests/modifiers.rs` (or `enums.rs`).

**Produces:** an enum with `objects = "K"` accepts any `GameData::objects["K"]` id as a value (MARCH = game name); when that kind has no objects, any identifier is accepted with W0301 (`degraded`). Unknown with data → E0201.

- [ ] Tests for the three cases (field of type `List<T>` and `T`).
- [ ] Implement; commit.

### Task 3: Output container merging (core)

**Files:** `crates/march-gamepack/src/lib.rs` (`fn merge_depth(&self, path: &str) -> usize { 0 }` on `GamePack`), `crates/march-codegen/src/assemble.rs` (`FileAcc::push_merged`). Test: `crates/march-codegen/tests/generate.rs`.

- [ ] Test: fake pack with depth 2 for `a.txt`; two decls lowering `ideas = { country = { A = {x=1} } }` and `ideas = { country = { B = {y=2} } }` → one `ideas` block with A then B; a third file node after it keeps correct source-map lines (map line of B = line where `B = {` is written); depth 0 keeps two blocks.
- [ ] Implement: merge a top-level block into an existing same-key block, recursing while depth > 1; shift map lines ≥ insertion line by the inserted line count; commit.

### Task 4: Pack data — modifiers sync, overlay, enums, effects

**Files:** `crates/march-hoi4/src/docs.rs` (`pub fn parse_modifiers(md: &str, data: &mut PackData)`, `FORMAT_LINE` format 3), `packs/hoi4/pack.toml` (`modifiers_doc`), `crates/march-hoi4/src/manifest.rs`, `packs/hoi4/data/overlay/{modifiers.toml,characters.toml}` (+ effects in `country.toml`), `crates/march-hoi4/src/game.rs` + new `crates/march-hoi4/src/game_enums.rs` (objects `SubIdeology`, `LeaderTrait`, `UnitLeaderTrait`). Tests: `crates/march-hoi4/tests/docs.rs`, `overlay.rs`, `game.rs` (hand-written fixtures; ignored real-install checks).

- [ ] Test `parse_modifiers` on a hand-written doc snippet: number/bool/templated entries, `_factor` rule, categories.
- [ ] Ignored test: every overlay modifier exists in the real doc with the same `march_name`; overlay effects exist (existing test covers); real install has > 100 `LeaderTrait`s and `conservatism` in `SubIdeology`.
- [ ] Overlay: effects `add_timed_idea`, `swap_ideas`, `recruit_character`, `retire_character`, `promote_character`, `activate_decision`, `activate_mission`, `remove_mission`; triggers `has_character`, `has_decision`, `has_active_mission`; enums `AdvisorSlot`, `Gender`, `SubIdeology`/`LeaderTrait`/`UnitLeaderTrait` (objects).
- [ ] Commit.

### Task 5: Pack hooks infrastructure + assets

**Files:** `crates/march-hoi4/src/lib.rs` (hooks, `merge_depth`: `common/ideas/` 2, `common/characters/` 1, `common/on_actions/` 3, `common/decisions/` (not categories) 1), `crates/march-hoi4/src/util.rs` (`modifier_nodes`, `loc_entry`), `crates/march-hoi4/src/assets.rs` (groups `decisions/`, `decision_categories/`).

### Task 6: `spirit`

**Files:** `packs/hoi4/lib/spirit.march`, `crates/march-hoi4/src/spirit.rs`, test `crates/march-hoi4/tests/spirit.rs`.
- [ ] Tests: full spirit → exact nodes (spec §1); hidden → `hidden_ideas`; `GFX_idea_x` kept; loc `<id>`/`<id>_desc`.

### Task 7: `decisionCategory` / `decision`

**Files:** `packs/hoi4/lib/decision.march`, `crates/march-hoi4/src/decision.rs`, test `crates/march-hoi4/tests/decision.rs`.
- [ ] Tests: category + decision output per spec §2; mission fields; E1317.

### Task 8: `character`

**Files:** `packs/hoi4/lib/character.march`, `crates/march-hoi4/src/character.rs`, test `crates/march-hoi4/tests/character.rs`.
- [ ] Tests: roles and portraits per spec §3; two advisor roles → `<id>_political_advisor` tokens; on_startup recruit + promote; E1318 cases.

### Task 9: Examples, e2e snapshots, docs

**Files:** `examples/valid/{spirit_basic,decisions_basic,character_basic}.march`, `examples/invalid/{unknown_modifier,mission_fields_without_mission,recruit_without_target}.march`, `crates/march-cli/tests/e2e.rs` (+ snapshots), `docs/guide/02-language-tour.md`, `docs/contracts/0{1,2,4}*.md`, `CHANGELOG.md`.
- [ ] Snapshots read and compared with vanilla files; real-game corpus test passes (no W0301).
