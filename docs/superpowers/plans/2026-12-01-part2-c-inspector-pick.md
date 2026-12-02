# Part 2 track C — 🗺️ pick buttons in the Inspector and rows

> **For agentic workers:** REQUIRED SUB-SKILL: superpowers:executing-plans. TDD; steps use `- [ ]`.

**Goal:** Every Inspector field, `for` target and condition/effect row parameter typed State, Province or
Country (or a list of them) gets a 🗺️ button that asks the shell's map picker (`cx.picker.request`)
for a value, preselecting the current one, and writes the pick back with a name comment. Values that
are literals show the picked thing's name in a small chip. (Added by the coordinator: compile-time
`for … where` loop rows preview their filter on the map.)

**Architecture:**
- Name comments: the shared formatter `march_studio_ui::pick` (agent A: `Picked::to_march(ends_line)`,
  `with_names`, `PickNames`). No second formatter here.
- `march-edit`: `CheckSnapshot.game` (also added by agent E; main's version kept) gives views the
  game data of the latest check; the Inspector builds `PickNames` from it (cached per snapshot).
- `march-syntax` formatter: a one-line `/* … */` right after a value stays inline (before, `march fmt`
  and every Studio edit moved it before the statement, so `f(State(6) /* Flanders */)` did not survive).
- `march-studio-inspector`:
  - `InspectorEnv::{pick, pick_names, filter_previews, highlight}` (defaults: nothing); `StudioEnv`
    forwards to `cx.picker`, the latest check's game data, `map_highlight::filter_preview` and
    `cx.highlight`.
  - `model::pick`: `pick_kind(&ValueKind)`, `parse_current`, `names_from_game`, `value_name`, and the
    sentinel capture: the edit is built when the button is pressed, through the usual actions on a
    recording env (`env::Capture`), with `SENTINEL` as the value; `on_pick` substitutes
    `picked.to_march(ends_line)` (`//` when only blanks follow on the line, else `/* */`).
  - `value_input` → `geo_input`: value box (without its name comment), name chip, 🗺️ button; lists of
    scopes as name chips. `field_ui` and `for_row` use the same.
  - Rows: a one-line `/* … */` right after an argument / compared value belongs to the value, so rows
    with picked names stay rows.
  - Loop rows (`for (s in states where …)`): badge "N states match" (hover → `cx.highlight`) and
    "Show on map" (`show_on_map`).

## Tasks
- [x] 1. Shared formatter — replaced by agent A's `march_studio_ui::pick`.
- [x] 2. `CheckSnapshot.game`.
- [x] 3. Formatter keeps value comments inline; rows keep them.
- [x] 4. Inspector: `pick_kind`, sentinel capture + on_pick, env hooks; unit tests.
- [x] 5. UI: 🗺️ buttons in rows, fields, `for` target; name chips; harness tests (FakeEnv and the real
  Workspace + `StudioCtx`/`Picker`).
- [x] 6. Filter preview on loop rows.
- [x] 7. Screenshots (both themes): `target/studio-screens/inspector-pick-*.png`,
  `inspector-pick-rows-*.png`, `inspector-filter-*.png`.
- [x] 8. Merge main, full test/clippy/fmt.

## Limits
- `constraint` stays `None`: no pack data says what a parameter requires of a pick yet.
- Values that are not literals (`capital`, `this`, variables) get no preselection or chip.
- The HOI4 pack has no geographic construct fields or properties today; field / property paths are
  covered by unit tests (`SetField`, line-end `//`), not by a pack example.
- A `// name` trailing comment of a statement is not updated when the value is retyped by hand.
