# Part 2 track C — 🗺️ pick buttons in the Inspector and rows

> **For agentic workers:** REQUIRED SUB-SKILL: superpowers:executing-plans. TDD; steps use `- [ ]`.

**Goal:** Every Inspector field, `for` target and condition/effect row parameter typed State, Province or
Country (or a list of them) gets a 🗺️ button that asks the shell's map picker (`cx.picker.request`)
for a value, preselecting the current one, and writes the pick back with a name comment. Values that
are literals show the picked thing's name in a small chip.

**Architecture:**
- `march-studio-ui::pick` (shared, committed first for agent D): `PickNames` trait + `NameTable`
  (from `GameData`), `pick_value`, `pick_source` (inline `/* name */`), `pick_source_eol`
  (`// name`), `parse_picked(text, kind)`, `PickKind::{is_list, item, of_scope}`.
- `march-edit`: `CheckSnapshot.game: Option<Arc<GameData>>` so views get names from the latest check.
- `march-studio-inspector`:
  - `InspectorEnv::{names, pick}` (default: no names, request dropped); `StudioEnv` forwards to
    `cx.picker` and builds a cached `NameTable` from the latest check's game data.
  - `model::pick`: `pick_kind(&ValueKind)`, sentinel capture: the edit is computed *now* with a
    sentinel identifier as the value (through the normal actions, on a capturing env), and
    `on_pick` substitutes the picked source text for the sentinel (`//` form when the value ends a
    line, else `/* */`). So fields, clauses, blocks/rows, unnamed children and `for` targets all
    reuse their existing edit paths.
  - `value_input`: 🗺️ button for pickable kinds (sets the value to the sentinel and records the ask on
    `ListEnv`); name chip next to literal values; lists of scopes as name chips.
  - Rows stay rows with name comments: a `/* … */` right after an argument / compared value /
    property value belongs to the value text.

**Tests:** kind mapping per field/param type (State, Province, Country, lists; none for others);
preselection parsing; on_pick output for single values (`//` and `/* */`) and lists; rows with
name comments stay rows; harness click on 🗺️ queues a `PickRequest` on a `Picker`; screenshots of
rows with buttons and chips in both themes.

## Tasks
- [ ] 1. `march-studio-ui::pick` helper + tests; commit (self-contained).
- [ ] 2. `CheckSnapshot.game`; commit.
- [ ] 3. Inspector: `pick_kind`, sentinel capture + on_pick, env hooks; unit tests.
- [ ] 4. Rows: value comments round-trip; tests.
- [ ] 5. UI: 🗺️ buttons in `value_input`, `field_ui`, `for_row`; name chips; harness tests.
- [ ] 6. Screenshots (both themes), iterate.
- [ ] 7. Merge main, full test/clippy/fmt.

## Limits
- `constraint` stays `None`: no pack data says what a parameter requires of a pick yet.
- Values that are not literals (`capital`, `this`, variables) get no preselection or chip.
