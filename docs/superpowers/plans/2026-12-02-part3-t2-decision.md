# Studio Part 3, Track 2 — Decision Editor (category view)

> **For agentic workers:** executed inline (superpowers:executing-plans), TDD per task.

**Goal:** `DecisionView` over a `decisionCategory`: an in-game-like decisions
panel (header with icon/picture, each decision's icon, name, cost, duration
or mission timer; conditional decisions greyed with their condition summary
on hover), drag to reorder (source order), "+ New decision", a side panel
for the selected decision and the category, vanilla decisions read-only.

**Architecture:** `crates/march-studio-decision` mirrors the event editor:
`host` (trait `DecisionHost`, implemented for `StudioCtx`, fakes in tests),
`model` (category + decisions read from the document text every frame, via
`march_studio_event::model::EventModel`, plus `@if` group membership),
`ops` (gestures → `EditOp`s; reorder = one `ReplaceText` over the moved
range, entries permuted, separators fixed), `summary` (condition text →
short English), `view` (panel preview + side panel + icon picker). HOI4 look
via `Visuals::decision_panel()` (fields added to `DecisionPanelTemplate`)
and the game's own decisions of a category via a new default-empty
`Visuals::game_decisions(category, install)`; both implemented in
march-hoi4 from the 1.20 `interface/countrydecisionview.gui`/`.gfx` and
`common/decisions/*.txt` read at run time.

**Global constraints:** game-agnostic core; edits only as `EditOp`; both
themes; `CARGO_BUILD_JOBS=3`.

## Tasks
1. **Template + visuals** — extend `DecisionPanelTemplate` additively
   (frame border, header/icon/name/desc/picture rects, entry sprite, icon,
   name, cost, timer, select, progress sprites, fallback colours, field
   names); `Visuals::game_decisions` (default empty) + `GameDecision`.
   HOI4: `decision_panel()`, sprite names (`GFX_decision_<icon>`,
   `GFX_decision_category_<icon>`, `GFX_decision_cat_picture_<p>`),
   catalogs for the three fields, `game_decisions` from the install.
   Tests: template values, sprite names, catalog + game decisions from a
   fixture install.
2. **Category `picture` field** — `field picture: Ident = ""` on
   `decisionCategory`, lowered to `picture = GFX_…`. Test in march-hoi4.
3. **Model + ops** — read category and decisions; `move_decision(from,to)`
   (byte-exact outside the moved range, refused across `@if` groups),
   `add_decision` (free name), field/text ops. Unit tests.
4. **View** — panel preview (sprites or drawn fallback), hover controls,
   drag to reorder with insertion marker, "+ New decision", vanilla rows
   read-only with a badge, side panel (Decision | Category tabs: text, icon
   picker, cost/days/once/re-enable/priority, mission, conditions, effects,
   modifiers, AI weight, other schema fields generically incl. map picker
   for country/state-typed fields), icon/picture picker modal.
   kittest tests: select, edit, reorder (buttons + drag), new decision,
   side-panel edits, `vanilla_decisions_are_read_only`, renders without
   pack/check, missing category.
5. **Shell** — `SceneKind::DecisionCategory`, `decision_category_keyword`,
   seams entry, dock icon, Hierarchy "+ New decision" under categories
   (`NewDecl` with a parent). Shell test.
6. **Screens** — both themes, with and without game art, narrow; read and
   iterate.
7. **Finish** — merge main, workspace tests, clippy, fmt.
