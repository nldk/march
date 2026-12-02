# Studio Part 4, Track D: Country Setup Editor — Plan

> **For agentic workers:** executed inline (superpowers:executing-plans), TDD per task.

**Goal:** A scene tab for `setup <TAG>` declarations (and for a country that has
none yet): the country's starting position as tabs (Overview, Politics,
Spirits, Research, Diplomacy, Army, Flags & variables), every field showing the
game's value next to the mod's change (gold dot, "game: X", "↺ Reset to game"),
a bookmark switcher, a "Preview as: all DLC ▾" switch, and carry-forward notes
("The game changes … again on 1939.1.1 — your value is kept" + "Change it in
1939 too…"). Mockup: part4-setup.html sections 1 (layout A) and 1b.

**Architecture:** `crates/march-studio-setup` follows the part 3 editors.

- `fields` — **the one place** that knows the setup language's keywords and
  field names (`setup`, `capital`, `politics { ruling … popularity { } }`,
  `spirits += / -=`, `at <date> { }`, `withDlc "X" { }`, …) and how a date is
  written. Track B pins the grammar; when it lands only this module changes.
- `model` — `SetupModel::read(text, decl)`: the declaration read fresh every
  frame from the document's text as a small tree of entries (`key op value`
  with byte ranges) and groups (`politics { … }`, `at 1939.1.1 { … }`,
  `withDlc "X" { … }`), from the `march_syntax` AST. Typed accessors on top
  (`scalar(Field)`, `list(Field) → adds/removes`, `popularity()`, …).
- `effective` — what the mod's setup makes of the game's start:
  `overlay(game, model, at, dlc) → CountryStart` (assignment replaces, `+=`
  adds, `-=` removes; `at` blocks up to the bookmark; `withDlc` blocks when the
  previewed player owns the DLC), `changed(field)` per field, and
  carry-forward notes from the game's starts at later bookmarks. The host may
  instead return the reader over the patched tree (`patch::apply` + `view`,
  once Track A/B are on main) — `SetupHost::patched_country`; the overlay is
  the fallback and the reference for tests.
- `ops` — gestures → minimal `march_edit::EditOp`s (`ReplaceText` at exact
  byte ranges, `AddDecl` for a new setup): set a scalar (insert or replace),
  reset a field (remove exactly its entry; an emptied group goes too), list
  add/remove/restore, popularity, `at <date>` entries, flags and variables.
- `popularity` — split dragging: integer percents that always sum to 100.
- `host::SetupHost` — what the view needs from the Studio (documents, apply,
  game start data: bookmarks/DLCs/game country start per date and DLC set,
  catalogs of technologies/spirits/characters, flags, sprites, map picker,
  army view); implemented for `StudioCtx`, tests use fakes.
- `view` — the editor (header, tabs, rows, chips, stacked bar, research list,
  diplomacy chips with flags via `march_studio_ui::places`, flags/variables
  rows + code box, army tab hosting `march_studio_army::ArmyView`,
  "needs the game" `empty_state`).

**Shell:** `setup` keyword → `SceneKind::CountrySetup` (`StudioPackInfo::setup_keyword`);
country card "Edit starting position" and the Hierarchy's Countries list
(context menu) ask the shell through `march_studio_ui::shared::request_edit_setup(tag)`;
the shell opens the tag's `setup` (creating `setup TAG { }` in
`src/setup.march` when the project has none).

**Spec:** `docs/superpowers/specs/2026-12-02-march-studio-part4-setup-design.md` §2, §3 (Studio), §7.

## Tasks

1. **fields + model** — field table; `SetupModel::read` over fixtures
   (scalars, politics/popularity, list ops, diplomacy, flags, variables, `at`,
   `withDlc`). Tests: `reads_scalars_and_groups`, `reads_list_ops`,
   `reads_at_blocks`, `missing_decl_is_not_found`.
2. **popularity** — `drag_split`, `normalize`. Test `popularity_splits_sum_to_100`
   (property-style over many drags).
3. **effective** — overlay + changed + carry-forward notes. Tests
   `overlay_replaces_adds_removes`, `at_block_applies_from_its_date`,
   `with_dlc_applies_only_with_dlc`, `carry_forward_note_when_game_resets_later`.
4. **ops** — `set_scalar` (replace / insert into the right group, creating
   the group), `reset_field` (exact removal), list ops, popularity, `at`,
   `create_setup`. Tests: `reset_to_game_removes_only_that_change`,
   `set_inserts_into_existing_group`, `set_creates_group`, list add/remove
   round trips, every result re-parses.
5. **host + view** — tabs per mockup; kittest tests:
   `dlc_preview_switch_recomputes`, `setup_editor_without_game`,
   `reset_button_resets_field`, `bookmark_switch_shows_later_value`,
   `carry_forward_note_adds_at_block`, `research_marks_game_and_added`.
6. **screenshots** — every tab, both themes, plus "needs the game";
   `target/studio-screens/setup-*.png`; look at each, fix what looks wrong.
7. **shell** — keyword mapping, country card button, Hierarchy menu, open or
   create the setup; shell scenario `setup_stability_save_build` (ignored
   until Track B's lowering is on main).
8. **pack data** — game technologies (with category) and country ideas as
   `GameData` objects for the pickers (march-hoi4), `StartData` hook used when
   the pack provides it.
9. **finish** — merge main, docs (guide 07-studio, CHANGELOG), fmt, clippy,
   workspace tests.
