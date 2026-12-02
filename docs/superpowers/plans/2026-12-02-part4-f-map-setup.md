# Studio Part 4, Track F — Map "Setup" mode (redrawing the 1936 map)

> **For agentic workers:** REQUIRED SUB-SKILL: superpowers:executing-plans. Steps use checkbox (`- [ ]`) syntax.

**Goal:** On the Map tab, a "Setup" mode in which the user redraws the 1936
map: an owner brush (pick a country, click or drag over states, "also add a
core", one drag = one undo step, Esc stops), an editable state card (owner,
controller, cores, claims, category, manpower, buildings, resources, victory
points) with the game's value next to each change and "↺ Reset <state> to
game", multi-select (shift-click / shift-drag box) editing shared fields, a ●
on changed states, and the political colours, country labels, hover card and
country cards following the mod's owners live.

**Spec:** docs/superpowers/specs/2026-12-02-march-studio-part4-setup-design.md §2 (DLC), §3 (state setup, Map redrawing 4b).
**Mockup:** .superpowers/brainstorm/25614-1796214333/content/part4-setup.html, section 3.
**Parent plan:** docs/superpowers/plans/2026-12-02-march-studio-part4.md (Track F).

## Decisions (builder's)

- **Text model in one module** (`march-studio-inspector/src/model/state_setup.rs`):
  reads every `setup State(n) { … }` of the project's documents with its own
  small scanner (strings, comments, nesting), keeps unknown entries (`at …`,
  `withDlc …`, `provinceBuildings …`) verbatim, and writes minimal text edits.
  Keywords and field names are constants at the top of the module, so Track B's
  pinned names are a one-place change. Syntax as spec §3:
  `owner = NED`, `controller = NED`, `cores += [NED]`, `cores -= [BEL]`,
  `claims += […]`, `category = city`, `manpower = 1200000`,
  `buildings { arms_factory = 2 }`, `resources { steel = 6 }`,
  `victoryPoints { Province(6446) = 10 }`.
- **Game value** = the loaded game map's state (`march_map::State`), converted
  to the pinned `march_gamepack::start::StateStart`. **Effective** = game +
  the setup's changes (`state_setup::apply`), a pure function (same semantics
  as Track A/B's patch: plain assignment replaces, `+=`/`-=` add/remove,
  controller defaults to the new owner). When Track B's `StartData` lands, the
  game value can come from `read_state` instead (one function).
- **All DLC by default:** the HOI4 map loader evaluates `if = { limit = { has_dlc = … } }`
  branches (and `NOT`/`OR`/`AND` of them) as a player with every DLC, and reads
  `transfer_state_to`, so the game's 1936 owners are the all-DLC ones (e.g.
  Chengdu → Sichuan with *No Compromise, No Surrender*). Map cache format bumped.
- **Map recolouring:** `march_map::Layered` (a map plus replaced states) is the
  one place that answers "state / owner / states of a country" with the mod's
  states; `march-studio-map`'s `Scene` holds an optional state override
  (`MapView::set_state_override(Option<Arc<BTreeMap<StateId, State>>>)`), and
  political colours, owner borders, the political legend, country labels
  (rebuilt with cached pixel moments), the hover card and the selection's owner
  use it.
- **Mode switch:** `MapView::set_layers` adds toggle buttons ("✎ Setup") to the
  map's own toolbar card, next to the modes (Track E adds "Army" the same way);
  `MapView::layer()` says which is on.
- **Brush and selection input:** `march_studio_map::StateTool`, a generic
  `MapOverlay` (no game names): with a brush, primary click/drag collects the
  states under the pointer (the map does not pan; right/middle drag still
  pans); Alt+click picks the owner of the clicked state as the brush; Esc
  cancels a stroke or stops the brush; without a brush, Shift+click toggles a
  state in the multi-selection and Shift+drag draws a selection box. It paints
  the ● markers and the box, and reports events the Map panel turns into edits.
- **One drag = one undo step:** new `march_edit::Workspace::apply_all(ops)`
  applies several ops to the documents and records one (non-typing) undo entry
  per file; the model emits one `ReplaceText` per file per gesture.
- **New setups** go to the file that already holds the most `setup State(…)`
  declarations, else `src/map.march` (created).
- **Multi-select:** new `Selection::States(Vec<u32>)`; the Inspector shows a
  multi-state card (shared values or "mixed"; edits apply to every state as one
  undo step). On the map the selected states are drawn as selected.
- The setup world (setups, effective states, target file, Setup mode on/off)
  is computed by the Map panel when the documents change and published through
  the egui context (`state_setup::publish` / `state_setup::current`) for the
  Inspector, like `march_studio_ui::shared::map`.

## Tasks

- [ ] **F1 — DLC branches in the HOI4 map loader.** Test `state_history_takes_dlc_branches`
  (fixture state with an `IF has_dlc` `transfer_state_to` in a `1936.1.1` block, a
  `NOT = { has_dlc }` branch not taken, a non-DLC `if` ignored). Bump `march-map` cache FORMAT.
- [ ] **F2 — `march_map::Layered`.** `state`, `states`, `owner_of`, `country_states`;
  unit tests.
- [ ] **F3 — State override in `march-studio-map`.** Scene: `set_state_override`,
  effective lookups in `tables`, `modes::colors/legend/overlay/detail`, `hover_card`,
  `labels` (countries rebuilt; moments cached). View: `set_state_override`
  (rebuilds tables), hover flag, `flag()` accessor, toolbar `set_layers`/`layer`.
  Tests: `map_colours_follow_mod_owner` (scene level: colours, owner index, label,
  hover card, legend), `toolbar_layers_toggle` (kittest).
- [ ] **F4 — `Workspace::apply_all`.** Test: three ops → one undo restores all; a
  failing op applies nothing; a new file is created.
- [ ] **F5 — Text model.** `read_setups`, `Changes`, `apply`, edit functions
  (`set_owner`, `set_controller`, `add_core`/`remove_core`, claims, `set_category`,
  `set_manpower`, `set_building`, `set_resource`, `set_victory_points`, `reset_field`,
  `reset_state`, `paint_owner`) producing new text → `ReplaceText` ops. Tests:
  round trips, minimal edits (unrelated bytes untouched), unknown entries kept,
  reset-to-game removes the field, empty setup removed, `+=`/`-=` bookkeeping
  against the game's cores.
- [ ] **F6 — Setup world + Map panel wiring.** `SetupWorld` built from the
  documents when they change; override pushed to the map; `Selection::States`;
  Setup layer; brush card (country search with flags, "also add a core", hint,
  Esc), live preview during a stroke; stroke → `apply_all`.
  Tests (`crates/march-studio/tests/map_setup.rs`): `owner_brush_writes_state_setups`,
  `brush_drag_is_one_undo_step`, `map_colours_follow_mod_owner` (shell: a project
  with `setup State(10) { owner = HOL }` colours the map), `alt_click_picks_brush_country`,
  `esc_stops_the_brush`, `shift_click_multi_selects_states`.
- [ ] **F7 — Editable state card.** Setup mode: owner/controller (map picker),
  cores/claims (place chips + picker), category (combo), manpower (drag value),
  buildings (− n +), resources, victory points; gold dot + "game: X" tooltip +
  per-field reset; "↺ Reset <state> to game". Multi-state card. Country card
  states/manpower from the effective world. Tests (inspector, fake env):
  `card_edits_write_state_setup`, `reset_state_removes_setup`,
  `changed_fields_show_game_value`, `multi_select_edits_shared_fields`.
- [ ] **F8 — Screenshots** (`crates/march-studio/tests/map_setup_screens.rs`, ignored,
  real install + GPU): Setup mode with the brush card, a changed Flanders (●), the
  editable card; multi-select card; both themes → `target/studio-screens/map-setup/`.
  Look at each, fix.
- [ ] **F9 — Docs:** docs/guide/07-studio.md (Setup mode), CHANGELOG. fmt, clippy,
  full tests.

## Limits (known)

- Province buildings, `at <date>` and `withDlc` blocks inside a state setup are kept
  but not edited in the card (code only).
- The game value is the map loader's all-DLC reading; the DLC preview switch is
  Track D's (country editor); the map always shows the all-DLC world.
- The map picker's own map still shows the game's owners.
