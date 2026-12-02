# Studio Part 2 — Track D: map picker in the event/focus editors and code Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 🗺️ map-picker actions on the event editor's "Fires for" target and geographic fields, on the focus tree's target country, and next to every `State(…)`/`Province(…)`/tag literal in code boxes and code tabs (plus "Insert from map…").

**Architecture:** Pure logic in `march-studio-ui::maplit` (literal detection over `march_syntax::lexer`, names from `GameData`, value/name-comment writing as exact `ReplaceText`s); a small UI layer (`maplit::overlay`) used by both `CodeBox` and the shell's code tab draws gutter icons, literal highlight + hover card and the context menu, and returns what was clicked. Requests go through `StudioCtx.picker` (`PickRequest`); the editors reach it through new defaulted host methods (`EventHost::request_pick`, `FocusHost::request_pick`). Game names come from the checker's own `GameData`, now carried on `CheckSnapshot::game`.

**Tech Stack:** Rust 2024, egui 0.37, march-syntax lexer, march-sema symbols, march-edit.

**Spec:** `docs/superpowers/specs/2026-12-01-march-studio-part2-map-design.md`; parent plan `docs/superpowers/plans/2026-12-01-march-studio-part2.md` (Track M3).

## Global Constraints
- Value format: `State(6)`, `Province(1234)`, bare tags `BEL`; name comment `// Flanders` when the value ends its line, else `/* Flanders */`. Provinces: `// Flanders, province 1234` (state name).
- Picks are `EditOp`s (`ReplaceText` over exactly the literal plus its own name comment; everything else byte-identical).
- Tags: from the latest check's symbols (`Target::GameObject { kind: "Country" }`) when the check saw the current text; else the game's tag list; else the `[A-Z][A-Z0-9]{2}` heuristic. Strings, comments and `paradox { }` blocks never yield literals.
- Views do not depend on the map crate; only `march_studio_ui::{PickKind, Picked, PickRequest}`.
- Swap the local `value_source` for agent C's `pick_source` once merged.

## Review Focus
1. Literal followed by other code on the line (`fortify(State(6), Brussels)`) → `/* Flanders */` right after it, never `//` that would comment out code (`comment_style_depends_on_rest_of_line`).
2. Repicking a literal that already has a name comment → the comment is replaced, not duplicated (`repick_replaces_existing_comment`).
3. Identifiers that look like tags but are not (`DEF` constant, `foo.BEL`, `ABC(…)` calls, named args) → no action (`tag_detection_uses_symbols`, `heuristic_skips_calls_members_and_args`).
4. Non-ASCII text before a literal → byte offsets stay exact (`offsets_are_bytes_with_unicode`).
5. Event without a target / with `for State State(977)` → button asks for the right kind and writes the clause correctly (`fires_for_requests`).

---

### Task 1: `CheckSnapshot::game`
- Modify `crates/march-edit/src/check.rs`, `lib.rs`: `pub game: Option<Arc<GameData>>` on `CheckSnapshot` (worker keeps its `GameData` in an `Arc`). Test: snapshot of a project has `game` set (empty data without install).

### Task 2: `march_studio_ui::maplit` (pure)
- `MapLitKind { State, Province, Country }`, `MapLiteral { kind, id: String, range: Range<usize> }`.
- `find_literals(text, tags: &TagOracle) -> Vec<MapLiteral>`; `TagOracle::{heuristic(), from_list(..), from_spans(..)}`.
- `Names::from_game(&GameData)` (`name`, `owner`, `state_of`); `hover_text(&MapLiteral, &Names) -> String` ("State 6 · Flanders, owner BEL").
- `value_source(&Picked) -> String`, `name_comment(&Picked, &Names) -> Option<String>`.
- `replace_value(file, text, range, &Picked, &Names) -> EditOp`, `insert_value(file, text, at, &Picked, &Names) -> EditOp`.
- Tests: Review Focus 1–4, strings/comments ignored, `Province(…)`, exact byte-identical replace.

### Task 3: overlay UI + `CodeBox::map_picks` + code tab
- `maplit::overlay(ui, &TextEditOutput, gutter: Rect, text, &[MapLiteral], &Names) -> Option<OverlayAction>` (`Pick(index)`, `Insert(PickKind, at)`).
- `CodeBox::map_picks(picker, MapPickTarget { file, base, names, tags })`.
- Shell `CodeTabs::ui` gets `&mut Picker`; requests `PickRequest` with `replace_value`/`insert_value`.
- Screenshots of a code tab (dark, light) with gutter icons and hover card → `target/studio-screens/`.

### Task 4: event editor
- `EventHost::request_pick(&mut self, PickRequest)` (default no-op; `StudioCtx` forwards).
- 🗺️ next to "Target" when the scope is Country/State/Province; 🗺️ on fields typed `Scope(State|Province|Country)` (and lists).
- `ops::set_for_picked(m, text, scope, &Picked, &Names) -> EditOp`. Tests: requests and edits.

### Task 5: focus tree editor
- Header chip "for BEL · Belgium 🗺️" under the title; `canvas::Action::PickCountry`; `FocusHost::{request_pick, for_target}` defaulted. Tests: action → request with `PickKind::Country`, current `BEL`; edit replaces the tag.

---

## Status (2026-12-02)

Done: Tasks 1–5. Changes from the plan while building:
- Name comments come from agent A's shared formatter (`Picked::to_march`,
  names via `pick::with_names` while the picker runs `on_pick`); `maplit`
  only decides *where* the value and its comment go. Hover cards still use
  `maplit::Names` (built once per `GameData` from `CheckSnapshot::game`).
- `CheckSnapshot::game` landed from track E first; ours was dropped in the
  merge (same field).
- The code tab keeps track E's filter bar on top; the map gutter is a 16 px
  column between line numbers and text. Shortcut: Ctrl+Shift+M inserts a
  state at the cursor; the context menu has "Insert from map…" (state,
  province, country).
- Focus trees: a "for BEL · Belgium" chip under the tree title (no
  default-tree country settings are shown in the editor; `default`/`weight`
  are plain fields in the Inspector).

Limits:
- `CodeBox::map_picks` exists and is tested, but no Inspector code box uses
  it yet (Inspector rows are track C's).
- Current values are parsed with the Inspector's `model::pick::parse_current`
  (track C); code literals are found with the lexer (`maplit::find_literals`).
- Event fields typed State/Province/Country get a 🗺️; the HOI4 event
  construct has none today, so only "Fires for" shows one in practice.
  A field written for the first time gets `/* name */` (SetField), later
  picks replace the value and its comment exactly.
- Tags in unchecked code (text newer than the last check) fall back to the
  game's tag list, then to the `[A-Z][A-Z0-9]{2}` shape.

Screenshots: `target/studio-screens/map-code/` (`cargo test -p march-studio
--test map_code -- --ignored`).
