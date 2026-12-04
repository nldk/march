# Studio Part 5 — Editing States Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Mods move provinces between states, make new states and change province terrain, in MARCH code and in Studio's new **States** map mode, and the build writes it as changes on the game's state files plus the map files that must be whole.

**Architecture:** A generic "numbered mod objects" mechanism (core) gives each `state` declaration a gap-free number after the build's game states and adds it to the game data before checking, so every `State` position accepts it by name. The HOI4 pack resolves all state declarations into one province→state layout (checked once), lowers it to state-file patches, new state files and whole `map/buildings.txt` / `map/definition.csv` / supply-area files. Studio reads the same code into `march_map::StateOverride` (which learns province membership) and writes code through `march-studio-setup` ops; the States mode is a third Map-tab mode beside Setup and Army.

**Tech Stack:** Rust, egui/wgpu (Studio), the MARCH pack schema (`packs/hoi4/lib/*.march`), part 4's patch engine (`march-build/src/game_patch.rs`).

**Spec:** `docs/superpowers/specs/2026-12-03-march-studio-part5-states-design.md` (read §2 and §5 before any task).

## Global Constraints

- Core crates (march-syntax, -sema, -ir, -pdx, -codegen, -driver, -build, -gamepack, -project, -map, -lsp, march-studio*) name no game; HOI4 lives in `packs/hoi4` and `crates/march-hoi4`.
- Game files are read from the install (layered for variants), never copied into the repo.
- `CARGO_BUILD_JOBS=3` for every cargo command an agent runs (14 GB RAM machine).
- Commits end with `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`. Agents commit on their worktree branch; they never merge into main or push.
- Gates before reporting: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test --workspace`, the track's `--ignored` real-install tests, Studio screenshots looked at in both themes.
- Codes: `E0705` (state numbers need game data at build), `W0705` (a new state's number differs from the last build's); `E1390`–`E1397`, `W1390`, `W1391` (§ Task 3). Add each to `docs/contracts/04-*.md`.

## Review Focus

1. **Dated blocks.** A game state file holds VPs or province buildings inside `1939.1.1 = { … }` (e.g. a naval base added later): moving that province carries those too, at the same date, into the new state. Test in Task 4.
2. **Moving a province back home.** In Studio, painting a province back into its game state leaves no code mentioning it, and the build output for that state equals the game's file token for token. Tests in Tasks 4 and 7.
3. **A variant with more game states.** A variant whose mods add states 1082–1120 numbers the mod's first new state 1121, and the default build numbers it 1082: no gap in either. Test in Task 1.
4. **Single-per-state building positions.** After any edit, every state has exactly one `air_base`, `radar_station`, `fuel_silo`, `rocket_site_spawn`, `nuclear_reactor_spawn`, `synthetic_refinery`, `stronghold_network` line in `map/buildings.txt`, including a state that lost the province holding one. Test in Task 5.
5. **`state` the keyword versus `state` the variable.** `on stateControlChanged { if (state.isCoastal) { … } }` and a local named `state` keep parsing and checking after the `state` construct exists. Test in Task 2.

---

## Track A — language and build (one agent, Tasks 1–5, in order)

### Task 1: Numbered mod objects (core)

**Files:**
- Modify: `crates/march-project/src/ids.rs` (ordered lists), `crates/march-sema/src/schema.rs` (schema entry), `crates/march-driver/src/*` and `crates/march-build/src/compiler.rs` (injection before checking; same path the LSP uses), `crates/march-build/src/build.rs` (`<mod_id>.ids.json`), `docs/contracts/02-game-pack.md`, `docs/contracts/03-project-files.md` §4
- Test: `crates/march-project/tests/ids.rs`, `crates/march-build/tests/numbered.rs`

**Interfaces:**
- Produces:
  - Schema entry `adds object <Kind> numbered` in a construct (e.g. `adds object State numbered`): each declaration of the construct becomes a game object of `<Kind>`.
  - `IdRegistry::numbered(&mut self, kind: &str, declared: &[String]) -> Vec<(String, u32)>` (key, 1-based position): keeps the stored order for keys still declared, drops keys no longer declared, appends new keys in the order given. Stored as
    ```toml
    [numbered]
    State = ["map::Kempen", "map::NewLimburg"]
    ```
    Keys use the event key format (`<module>::<Name>`); `@renamedFrom` moves a key in place.
  - Number = highest numeric id of `<Kind>` in that build's `GameData` + position. Injected as `GameObject { id: "<number>", props: { march_name: <Name>, mod_object: "yes" } }` appended to `GameData::objects[<Kind>]` before checking, so `Kempen`, `State(1082)`, `for (s in states …)` and LSP completion see it.
  - `<mod_id>.ids.json` gains `"numbered": { "State": { "map::Kempen": 1082 } }`. W0705 when a key's number differs from the file's previous build (message names old and new number and says saves from before won't match).
  - No game data: check-only runs degraded (object unchecked, as today's W for missing data); a build that writes output gives E0705.
  - `@id` on a numbered construct gets the existing "attribute not allowed here" diagnostic (spec §5: no pins).

- [ ] **Step 1: Failing tests** — `numbered_keeps_order_drops_removed_appends_new` (stored `[A,B,C]`, declared `[C,A,D]` → `[(A,1),(C,2),(D,3)]`, file now `[A,C,D]`); `numbered_renamed_from_keeps_place`; in `numbered.rs` with a fixture pack whose `State` list ends at 10: two declarations get 11 and 12; removing the first gives the second 11 and W0705; a variant fixture whose game data ends at 40 gives 41 (Review Focus 3); a bare `Kempen` passed where a `State` is expected checks clean.
- [ ] **Step 2: Run, see them fail** — `CARGO_BUILD_JOBS=3 cargo test -p march-project -p march-build numbered` → FAIL (no `numbered`).
- [ ] **Step 3: Implement** per the interface.
- [ ] **Step 4: Run, see them pass**; then `cargo test --workspace`.
- [ ] **Step 5: Commit** `feat(numbered): mod objects numbered after the game's, gap-free, by name`. Tell the coordinator: Track B's Task 7 waits for this commit.

### Task 2: The `state` and `province` constructs and `provinces` in `setup State(n)`

**Files:**
- Modify: `packs/hoi4/lib/setup.march`, `packs/hoi4/data/overlay/*.toml` (enum `Terrain` from the install's `common/terrain/*.txt` categories that are land/water types used in `definition.csv`), `crates/march-hoi4/src/game.rs` (Terrain enum, province `type`/`terrain`/`coastal` props if missing)
- Test: `crates/march-hoi4/tests/states_lang.rs`, `crates/march-syntax/tests/parser_item.rs`

**Interfaces:**
- Produces (pack schema):
  ```
  construct setup { … field provinces: List<Province> … }   // only += and -= allowed; `=` is E1397
  construct state {
      name ident                 // a plain identifier (add this name kind if none fits; not
                                 // `id numeric`: that is the never-reused event counter)
      adds object State numbered
      body: plain
      field name: String         // STATE_<id>
      field provinces: List<Province>
      // + every field, block, section and child of `setup State(n)`
      lower with hook "state"
  }
  construct province { name object Province; body: patch; field terrain: Terrain; lower with hook "province" }
  ```
  If sharing the field list with `setup` needs a schema feature (`fields like setup`), add it generically; otherwise list them.

- [ ] **Step 1: Failing tests** — `state_declaration_checks` (the spec §2 `Kempen` example checks clean); `state_used_as_capital_and_argument` (`setup BEL { capital = Kempen }`, `x == Kempen`, `Kempen.addCore(BEL)`-style effect taking a State); `setup_provinces_plus_minus`; `setup_provinces_assign_is_e1397`; `province_terrain_unknown_is_error` (`terrain = lava` → unknown enum value); `state_variable_still_parses` (Review Focus 5: `on stateControlChanged { if (state.isCoastal) { … } }` and `let state = …` check clean).
- [ ] **Step 2: Run, see them fail.**
- [ ] **Step 3: Implement** the schema and enum; hooks `state` and `province` registered with empty lowering (Task 4 fills them).
- [ ] **Step 4: Run, see them pass.**
- [ ] **Step 5: Commit** `feat(hoi4): state and province constructs, provinces += / -= in setup State(n)`.

### Task 3: The state layout and its checks (HOI4)

**Files:**
- Create: `crates/march-hoi4/src/states.rs`
- Modify: `crates/march-hoi4/src/lib.rs` (hooks' `check_all`), `crates/march-hoi4/src/map.rs` (province adjacency from the map data, if not already exposed)
- Test: `crates/march-hoi4/tests/states_layout.rs`

**Interfaces:**
- Consumes: Task 1 numbers (`BuildContext::objects` holds the injected `State` objects), Task 2 constructs.
- Produces:
  ```rust
  pub struct StateLayout {
      pub state_of: BTreeMap<ProvinceId, StateId>,      // final, every land/lake province
      pub changed: BTreeSet<StateId>,                   // game states whose province list changed
      pub new_states: Vec<NewState>,                    // id, decl name, provinces (sorted)
      pub moved: Vec<(ProvinceId, StateId /*from*/, StateId /*to*/)>,
  }
  pub fn resolve(map: &MapFacts, decls: &[&IrDecl]) -> (StateLayout, Vec<Diagnostic>)
  ```
  Rule: start from the game's assignment; a province named in a new state's `provinces` or a game state's `+=` goes there; `-=` takes it out. Diagnostics:
  - E1390 a province put in two states (both spans);
  - E1391 a land province left in no state;
  - E1392 a game state left with no provinces ("the game needs every state number; move a province back or merge the other way");
  - E1393 a new state with no provinces;
  - E1394 a sea province in a state (lakes are fine, spec §5);
  - E1395 a new state without `category`;
  - E1396 a province given terrain twice;
  - W1390 a state's provinces don't all touch;
  - W1391 a new state without `owner`.

- [ ] **Step 1: Failing tests** — one per code with a small fixture map (6 provinces, 2 states, 1 sea, 1 lake), plus `lake_in_state_is_fine` and `resolve_moves_and_records_from`.
- [ ] **Step 2: Run, see them fail.**
- [ ] **Step 3: Implement** `resolve`; call it from the `state` hook's `check_all` (once per build, cached in the hook for Tasks 4–5).
- [ ] **Step 4: Run, see them pass.**
- [ ] **Step 5: Commit** `feat(hoi4): one state layout per build, checked (E1390–E1396, W1390–W1391)`.

### Task 4: Lowering — state files and localisation

**Files:**
- Modify: `crates/march-hoi4/src/setup.rs` (game states: `provinces = { … }` replaced through the part 4 patch; VPs and province buildings moved out), `crates/march-hoi4/src/states.rs` (new state files)
- Test: `crates/march-hoi4/tests/states_lower.rs`, real-install ignored test `real_game_moved_province_round_trip`

**Interfaces:**
- Consumes: `StateLayout` (Task 3).
- Produces: for each changed game state a patch of `history/states/<n>-*.txt`; for each new state `history/states/<id>-<mod_id>_<Name>.txt` (whole file: `id`, `name = "STATE_<id>"`, `manpower`, `state_category`, `resources`, `provinces`, `history { owner, controller, cores, claims, buildings, victory_points, province buildings, dated blocks }`) and `STATE_<id>:0 "<name>"` in the mod's localisation. VPs and province buildings of a moved province, top-level and inside dated blocks, leave the old state's file and appear in the new state at the same place (Review Focus 1).

- [ ] **Step 1: Failing tests** — `moved_province_takes_vp_and_naval_base` (Flanders-like fixture: 6560 with `naval_base = 3` and `victory_points = { 6560 5 }` moves to `Kempen`); `dated_province_building_moves_at_its_date`; `new_state_file_and_loc`; `province_back_home_writes_nothing` (a `+=` that names the province's own game state → output for that state identical to the game's).
- [ ] **Step 2: Run, see them fail.**
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run, see them pass**; the real-install test moves province 6446 from state 6 into a new state and token-diffs `history/states/6-*.txt` against the game's: only the `provinces` list and that province's VP/buildings differ.
- [ ] **Step 5: Commit** `feat(hoi4): states lower to patched and new state files`.

### Task 5: Map files written whole — buildings, definition, supply areas

**Files:**
- Create: `crates/march-hoi4/src/map_files.rs`
- Test: `crates/march-hoi4/tests/map_files.rs`, real-install ignored test `real_game_buildings_one_per_state`

**Interfaces:**
- Consumes: `StateLayout`, the `province` declarations, the build's layered game files (variant mods first).
- Produces, only when something they hold changed (otherwise not written at all):
  - `map/buildings.txt` (`state;type;x;y;z;rotation;adjacent_sea`): every line's state = the final state of the province under pixel `(x, z)`; for every changed or new state and every type that every game state has exactly N lines of (per-state types, e.g. `air_base` 1, `industrial_complex` 6, `anti_air_building` 3), the state gets exactly N: missing lines are copied from the state it took most provinces from and moved to the centre of its largest province (y kept). A header comment names the game version.
  - `map/definition.csv`: the game's lines with each `province`'s terrain replaced.
  - `map/supplyareas/<n>-*.txt`: each new state appended to the supply area of the state it took most provinces from (whole file).
  - Contract/guide note: these three are whole files, and two mods changing them clash.

- [ ] **Step 1: Failing tests** — `buildings_follow_moved_province`; `state_losing_its_air_base_gets_one` (Review Focus 4: after the edit, the per-state types have exactly the game's count for every state); `new_state_gets_per_state_lines`; `definition_terrain_replaced_only_there`; `untouched_project_writes_no_map_files`.
- [ ] **Step 2: Run, see them fail.**
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run, see them pass**, including the real-install test.
- [ ] **Step 5: Commit** `feat(hoi4): buildings, definition and supply areas follow the state layout`. Then the language docs (Task 9 items for Track A) and report.

---

## Track B — Studio (one agent, Tasks 6–8, in order; starts in parallel with Track A)

### Task 6: `march_map` learns province membership

**Files:**
- Modify: `crates/march-map/src/layered.rs`, `crates/march-map/src/borders.rs` (kinds asked through `Layered`), `crates/march-studio-map/src/{scene.rs,view.rs,look.rs}` (colour tables and labels use `Layered`)
- Test: `crates/march-map/tests/layered.rs`

**Interfaces:**
- Produces:
  ```rust
  pub struct StateOverride { /* states: BTreeMap<StateId, State>, province index */ }
  impl StateOverride {
      pub fn new() -> Self;
      pub fn insert(&mut self, id: StateId, state: State);   // re-indexes its provinces
      pub fn get(&self, id: StateId) -> Option<&State>;
      pub fn iter(&self) -> impl Iterator<Item = (&StateId, &State)>;
      pub fn len(&self) -> usize; pub fn is_empty(&self) -> bool;
      pub fn state_of(&self, p: ProvinceId) -> Option<StateId>; // from overriding states' `provinces`
  }
  ```
  (replaces the `BTreeMap` alias; existing call sites move to these methods). `Layered::state_of` asks the override first; `Layered::states()` includes states the map doesn't have (new ones); state borders and state colours follow.

- [ ] **Step 1: Failing tests** — `override_moves_province_between_states`; `override_adds_new_state`; `border_between_moved_province_and_old_state_is_state_border`.
- [ ] **Step 2: Run, see them fail.**
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run, see them pass**; `cargo test -p march-studio-map -p march-studio` still pass (part 4 picker and Setup mode).
- [ ] **Step 5: Commit** `feat(map): state overrides carry province membership and new states`.

### Task 7: Reading and writing state code (Studio model)

Starts after Task 1 is on main (the coordinator merges it and tells you; merge main then).

**Files:**
- Modify: `crates/march-studio-inspector/src/model/state_setup.rs` (`Setups::read` reads `provinces +=/-=`, `state X { … }` and `province Province(n) { terrain }`; `SetupWorld::build` numbers new states with `march_project::IdRegistry::numbered` over the project's `march.ids.toml` and the map's highest state, and fills the override's membership)
- Create: `crates/march-studio-setup/src/states.rs` (ops)
- Test: `crates/march-studio-setup/tests/states_ops.rs`, `crates/march-studio-inspector/tests/state_world.rs`

**Interfaces:**
- Consumes: `IdRegistry::numbered` (Task 1), `StateOverride` (Task 6), `ops::setup_file` and `march_edit::EditOp`.
- Produces:
  ```rust
  pub enum Target { Game(StateId), New(String) }
  pub fn move_provinces(docs: &Docs, world: &SetupWorld, provinces: &[ProvinceId], to: Target) -> Vec<FileEdit>;
  pub fn new_state(docs: &Docs, world: &SetupWorld, name: &str, provinces: &[ProvinceId]) -> Vec<FileEdit>;
  pub fn merge_into(docs: &Docs, world: &SetupWorld, from: &str, to: Target) -> Vec<FileEdit>;
  pub fn set_terrain(docs: &Docs, world: &SetupWorld, p: ProvinceId, terrain: Option<&str>) -> Vec<FileEdit>; // None = back to game
  ```
  (`Docs`/`FileEdit`: whatever part 4's owner brush uses for multi-file edits; reuse it.) Rule for every move: a province whose target is its own game state gets every mention removed; otherwise it is added to the target's list (`provinces = [ … ]` of a new state, `provinces += [ … ]` of a game state's setup) and removed from every other list. Studio never writes `-=`. `new_state` writes, into the file `ops::setup_file` picks, `state <Ident> { name = "<name>"; provinces = [ … ]; owner; controller (if different); cores += [ … ]; category; buildings { infrastructure = n } }` copied from the state that gave most provinces (spec §5); the identifier is the name in CamelCase, made unique. `merge_into` only for new states: moves all, then deletes the declaration.

- [ ] **Step 1: Failing tests** — `move_to_game_state_writes_plus_eq`; `move_back_home_removes_every_mention` (Review Focus 2); `move_between_new_states`; `new_state_copies_from_main_donor` (owner, cores, category, infrastructure; no manpower or factories); `merge_new_state_removes_declaration`; `terrain_set_and_reset`; `world_numbers_new_states_like_the_build` (same numbers as Task 1's test fixture order).
- [ ] **Step 2: Run, see them fail.**
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run, see them pass.**
- [ ] **Step 5: Commit** `feat(studio): read and write state code (moves, new states, merge, terrain)`.

### Task 8: The States mode

**Files:**
- Create: `crates/march-studio/src/panels/map_states.rs`
- Modify: `crates/march-studio/src/panels/map.rs` (`MapEdit::States`, toolbar `[ ✎ Setup | ⚔ Army | ▦ States ]`), `crates/march-studio-map/src/*` (province borders shown in this mode, painted state highlighted), `crates/march-studio/src/panels/hierarchy.rs` (new states marked "new", changed ones marked), `crates/march-studio-inspector/src/model/state_card.rs` (card edits `state X` declarations; "Merge into…" for new states; game states explain they can't be emptied), the province card (terrain dropdown)
- Test: `crates/march-studio/tests/map_states.rs` (kittest + screenshots)

**Interfaces:**
- Consumes: Task 7's ops and `SetupWorld`, Task 6's override.
- Produces: the mode as drawn in spec §2:
  - "Painting into: [state ▾]" and "+ New state";
  - click or drag moves provinces into the painted state; one drag is one undo step, written at once;
  - Alt+click picks the state under the cursor;
  - Shift+click toggles provinces into a selection, then a "New state from N provinces" button asks for a name;
  - Esc stops painting;
  - sea provinces are not paintable (tooltip says why).

- [ ] **Step 1: Failing tests** — `drag_moves_provinces_one_undo_step`; `alt_click_picks_state`; `shift_select_then_new_state_asks_name_and_writes_code`; `undo_restores_text_and_map`; `sea_not_paintable`; `hierarchy_marks_new_state`; screenshots `map_states_light.png`, `map_states_dark.png` (look at both).
- [ ] **Step 2: Run, see them fail.**
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run, see them pass**; look at both screenshots.
- [ ] **Step 5: Commit** `feat(studio): States map mode — paint provinces, new states, merge, terrain`.

---

## Task 9: Docs, LSP, examples (split: Track A does language, Track B does Studio)

- Track A: `docs/contracts/02` (`adds object … numbered`), `03` §4 (`[numbered]`), `04` (codes); language tour section "States" after Technologies; `examples/valid/states.march` (the spec's Kempen plus a `+=` move and a `province` terrain); `examples/invalid/state_province_twice.march` (E1390); LSP test in `crates/march-lsp/tests/semantics_seam.rs`: `Kempen` is offered where a `State` is expected and hover shows its number.
- Track B: `docs/guide/07-studio.md` "States mode" section; the guide states that `map/buildings.txt`, `definition.csv` and supply areas are whole files that clash with other mods that change them.
- Both: CHANGELOG lines.

## Finish (coordinator)

- Merge Track A, then Track B (`--no-ff`); full tests, clippy, fmt.
- Build the showcase copy with a moved province, a new state used as a capital, and a terrain change against the real install; token-diff the changed state files, check `map/buildings.txt` per-state counts, read the new state file.
- Ask the user to try it in Studio and in-game.
