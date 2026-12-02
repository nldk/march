# Language Gaps 2 (technologies, ideologies, on_actions, opinion modifiers) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** close the four gaps of the spec: new and changed technologies, new and changed ideologies, typed on_actions, and opinion modifiers, each with checks, LSP, docs and examples.

**Architecture:** like part 3's gaps (`2026-12-02-part3-t4-gaps.md`): pack constructs in `packs/hoi4/lib/*.march`, lowering hooks in `crates/march-hoi4`, game data enums in `game_enums.rs` + overlay TOML. Changes to game objects reuse part 4's patch engine: one generic language form `extend <construct> <game object> { … }` (Track A) lowering to `FilePatch`es whose target is found by key in a game folder. Tracks A, D and E run in parallel; B and C start when A is merged.

**Tech Stack:** Rust (workspace crates), MARCH pack files, TOML overlay data, the installed HOI4 1.20 (read-only) for ignored real-game tests.

**Spec:** `docs/superpowers/specs/2026-12-03-march-language-gaps-2-design.md`

## Global Constraints

- Core crates name no game (enforced by the existing game-name check); everything HOI4 lives in `packs/hoi4` and `crates/march-hoi4`.
- Game files are read from the install at build time (layered for variants with `game_file_layers`), never copied into the repo.
- Changing a game file keeps everything the change doesn't mention (part 4's guarantee); never write a whole game file when a mod file would do.
- New objects get MARCH's generated prefixed id (`m__X` form of the project), pinnable with `@id("…")`; game objects are referred to by their bare game names (no `game.` prefix).
- New error codes: technologies E1350–E1359 / W1350–W1359, ideologies E1360–E1369 / W1360–, on_actions E1370–, opinion modifiers E1380–; generic `extend` form E0614–E0615.
- `CARGO_BUILD_JOBS=3` for every cargo command (14 GB RAM).
- Before reporting: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test --workspace --no-fail-fast` pass; ignored real-install tests run and pass.
- Each track updates: contract 1 (grammar, Track A only) / contract 2 (constructs, data), `docs/guide/02-language-tour.md`, `CHANGELOG.md`, `examples/valid/<x>.march` + `examples/invalid/<x>.march`, and adds a Studio Inspector test that the construct's fields show and edit through the generic field editing.
- Commits end with `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`.

## Review Focus

1. Two changes to game objects defined in the same game file (`extend technology infantry_weapons1`, `extend technology infantry_weapons2`, plus a new tech `after [infantry_weapons1]`) must produce **one** patched `infantry.txt` holding all three changes — Track A `patches_to_one_file_are_applied_together`, Track B `new_tech_after_and_extend_share_one_file`.
2. A build variant whose `[mods]` already change the game file: the change applies on top of the mod's version — Track A `extend_patches_the_variants_mod_file`.
3. A new tech reached only through another new tech that hangs off a visible game tech is visible; a chain with no visible anchor is E1351 — Track B `chain_of_new_techs_through_a_game_tech_is_visible`, `unanchored_chain_is_an_error`.
4. A new ideology used by part 4's setup (`politics { ruling = monarchism; popularity { monarchism = 30% … } }`) builds and writes the generated id — Track C `setup_can_rule_with_a_new_ideology`.
5. Two `on startup { }` blocks in different files plus the existing character/variable startup effects end up in one `on_startup` list without losing any — Track D `startup_blocks_merge_with_existing_startup_effects`.

---

### Task 0 (coordinator, before Track C): do mod ideology files merge?

- [ ] **Step 1:** write a probe mod (`march-ideology-probe`) in the user's HOI4 mod folder: `common/ideologies/zz_probe_ideologies.txt` with `ideologies = { probe_ideology = { types = { probe_sub = { } } color = { 100 100 100 } rules = { } } }`, localisation for both keys, and `common/scripted_triggers/zz_probe.txt` with `probe_check = { has_government = probe_ideology }`.
- [ ] **Step 2:** the user enables it and starts the game to the main menu once; read `logs/error.log`.
- Expected: no "invalid ideology"/unknown error naming `probe_ideology`, and democratic/fascism/communism/neutrality still load → **merge** (new ideologies go in the mod's own file). Errors naming it, or vanilla ideologies missing → **no merge** (new ideologies patch `00_ideologies.txt`).
- [ ] **Step 3:** record the result in the spec §5 and in Track C's brief; remove the probe mod.

---

### Track A: the `extend <construct>` form and patches found by key

**Files:**
- Modify: `crates/march-syntax` (parser + AST), `crates/march-sema/src/schema.rs`, `decl.rs`, `codes.rs`, `crates/march-ir/src/ir.rs`, `crates/march-build/src/game_patch.rs`, `crates/march-lsp` (completion of `extend <construct>`), `docs/contracts/01-language-reference.md` §9.2, `02-game-pack.md` §8
- Test: `crates/march-sema/tests/extend_construct.rs`, `crates/march-build/tests/game_patch_holder.rs`

**Interfaces:**
- Produces (syntax): `extend_construct = "extend" ident name construct_body`. Disambiguation: `extend Ident {` stays the existing type extension; `extend Ident` followed by anything else is an `extend_construct`. The first ident must name a pack construct that has `form extend` (else **E0614** "`x` cannot be extended; constructs that can: …").
- Produces (pack schema): a construct schema entry `form extend`. A keyword may have one plain schema and one `form extend` schema (`construct technology { … }` and `construct technology { form extend  name object Technology  body: patch … }`); lookup is by (keyword, form). `form extend` requires `name object T` and `body: patch` (**E0615** otherwise). A second `extend` of the same object reuses E0612 (both places named).
- Produces (IR): `PatchTarget::Holder { dir: String, path: Vec<String> }` — the file in game folder `dir` whose top level holds the block at `path` (`dir = "common/technologies"`, `path = ["technologies", "infantry_weapons1"]`); `PatchTarget::File(String)` — an exact relative path (`common/ideologies/00_ideologies.txt`).
- Produces (build): all `FilePatch`es that resolve to the same file are applied, in declaration order, to one parse of it and written once. A `Holder` the game (or variant mods) doesn't have → E0910 "the game has no `infantry_weapons99` to change in common/technologies".
- Produces (hook API): `IrDecl::form: DeclForm { Plain, Extend }` so one hook lowers both forms.

- [ ] **Step 1: failing tests**
  - `extend_construct_parses_and_type_extend_still_works` — `extend Country { var x: Int }` and `extend technology infantry_weapons1 { cost = 0.8 }` both parse to their item kinds.
  - `extend_of_a_construct_without_form_extend_is_e0614` — `extend spirit X {}` → E0614 listing extendable constructs.
  - `form_extend_needs_name_object_and_patch_body` → E0615.
  - `holder_finds_the_file_defining_the_key` — fixture install with `common/technologies/a.txt` (`technologies = { t1 = { … } }`) and `b.txt` (`t2`): a Holder for `t2` patches `b.txt`, output path `common/technologies/b.txt`.
  - `patches_to_one_file_are_applied_together` — two Holder patches for `t1` and a third adding `path` to `t1`: one output file with all three changes.
  - `extend_patches_the_variants_mod_file` — a variant mod replacing `a.txt`: the patch applies to the mod's version.
  - `missing_holder_is_e0910`.
- [ ] **Step 2:** run them (`cargo test -p march-sema --test extend_construct`, `-p march-build --test game_patch_holder`) — FAIL.
- [ ] **Step 3:** implement as pinned above. Holder search scans the folder's files after layering (game then variant mods, the game's own load order: by file name, a mod file replacing a game file of the same name), first file whose parsed top level has `path`.
- [ ] **Step 4:** tests PASS; the whole workspace still passes (setups unchanged).
- [ ] **Step 5:** contract 1 §9.2 gains "`extend` of a construct"; contract 2 §8 documents `form extend`, `Holder`, `File`, grouping. Commit `feat(gaps2 A): extend <construct> for changing game objects; patches found by key, grouped per file`.

---

### Track B: technologies (after A)

**Files:**
- Create: `packs/hoi4/lib/technology.march`, `crates/march-hoi4/src/technology.rs`, `packs/hoi4/data/overlay/technology.toml`
- Modify: `crates/march-hoi4/src/game_enums.rs`, `lib.rs` (hook registration), `assets.rs` (icons)
- Test: `crates/march-hoi4/tests/technology.rs`

**Interfaces:**
- Consumes: Track A's `form extend`, `PatchTarget::Holder`, `IrDecl::form`.
- Produces (game data enums): `Technology` (exists), `TechFolder` (`common/technology_tags/00_technology.txt` `technology_folders`), `ResearchCategory` (exists), `SubUnit` and `UnitCategory` (`common/units/*.txt`, `common/unit_tags/00_categories.txt`), `EquipmentModule`, `Building`; `VisibleTechnology` = techs with a `<tech>_tree` gridbox in `interface/countrytechtreeview.gui` plus every tech reachable from one by `leads_to_tech` in the same folder; per folder, the row constants (`@1936 = 2`) of the file its techs live in.
- Produces (language): `technology X { … }` with the spec's fields plus `hidden: Bool = false`; `stats for <SubUnit|UnitCategory> { softAttack = 5% … }` (child, many; stat names in `technology.toml`, camelCase → game key); `after [t (cost = 0.5)]` → `research_cost_coeff`; `enablesEquipmentModules`, `enablesBuildings`, `onResearchComplete { effect }`, `dependencies`, `xor`. `at (x = 2, y = 1938)`: `y` ≥ 1900 is a year looked up in the folder's row constants (**E1354** if the folder has no row for it), else a row number. `extend technology T { … }`: same fields as patches; `modifiers { k = v }` sets each key; `modifiers -= [k]`, `stats for c { … }` sets keys within that block; list fields take `+=`/`-=`.
- Produces (output): new techs in `common/technologies/<mod>_technologies.txt` (`technologies = { m__X = { … folder = { name = … position = { x = 2 y = 4 } } } }`, rows written as numbers); `after [game tech]` → a Holder patch adding `path = { leads_to_tech = m__X research_cost_coeff = c }` to that tech; loc `<id>`, `<id>_desc`; icon `icons/technologies/<name>.png` → `GFX_<id>_medium` in `interface/<mod>_technologies.gfx`.
- Codes: **E1350** unknown folder; **E1351** not reachable from a visible tech of its folder and not `hidden` (help: "add `after [<a visible tech of that folder>]`"); **W1350** two techs on one grid cell of a folder; **E1352** cycle in `after`; **E1353** unknown stat/sub-unit/category; **E1354** year not a row of the folder.

- [ ] **Step 1: failing tests**
  - `new_tech_writes_its_file_and_a_path_on_the_game_tech` — `after [infantry_weapons1]` → mod file has `m__BelgianRifle` with `folder = { name = infantry_folder position = { x = 2 y = 4 } }` (y = 1938 → 4), and the patched `infantry.txt` has `path = { leads_to_tech = m__BelgianRifle research_cost_coeff = 1 }` inside `infantry_weapons1`.
  - `new_tech_after_and_extend_share_one_file` (Review Focus 1).
  - `chain_of_new_techs_through_a_game_tech_is_visible`, `unanchored_chain_is_an_error` (E1351), `hidden_tech_needs_no_anchor` (Review Focus 3).
  - `stats_blocks_lower_to_unit_keys` — `stats for category_light_infantry { softAttack = 5% }` → `category_light_infantry = { soft_attack = 0.05 }`.
  - `extend_sets_one_modifier_and_keeps_the_rest` — `extend technology infantry_weapons2 { stats for category_light_infantry { softAttack = 10% } }` changes only that value; `category_cavalry` unchanged.
  - `year_not_in_folder_is_e1354`, `same_cell_is_w1350`, `after_cycle_is_e1352`, `unknown_stat_is_e1353`.
  - Ignored `real_game_tech_round_trip` — the real `infantry.txt` patched with one `extend` differs from the game's only in that value (normalised with the same writer, as part 4's `bel_one_change_round_trip`).
- [ ] **Step 2:** run `cargo test -p march-hoi4 --test technology` — FAIL.
- [ ] **Step 3:** implement the construct, the hook (`"technology"`, both forms), enums, icons, LSP completion/hover via the existing schema path.
- [ ] **Step 4:** tests PASS; ignored real-game test passes.
- [ ] **Step 5:** docs/examples per Global Constraints; commit `feat(gaps2 B): technologies, new and changed`.

---

### Track C: ideologies (after A and Task 0)

**Files:**
- Create: `packs/hoi4/lib/ideology.march`, `crates/march-hoi4/src/ideology.rs`, `packs/hoi4/data/overlay/ideology.toml` (rule names and ideology fields read from `00_ideologies.txt`)
- Modify: `game_enums.rs` (`Ideology`, `PartyIdeology`, `SubIdeology` gain the mod's via `[[enum]] declared`), `lib.rs`, `assets.rs`
- Test: `crates/march-hoi4/tests/ideology.rs`

**Interfaces:**
- Consumes: Track A (`extend ideology democratic { … }` → `PatchTarget::File("common/ideologies/00_ideologies.txt")`, path `["ideologies", "democratic"]`).
- Produces (language): `ideology X { name; noun; desc; colour = rgb(r, g, b); subIdeology Y { name; desc; canBeRandomlySelected = true } (child, many); rules { canCreateFactions = true … }; modifiers { … }; factionModifiers { … }; canHostGovernmentInExile; warImpactOnWorldTension; factionImpactOnWorldTension; canBeBoosted; canCollaborate; ai fields }`; `extend ideology democratic { subIdeology rexism { … }; rules { … }; modifiers { k = v } }`.
- Produces (output): per Task 0 — merge: `common/ideologies/<mod>_ideologies.txt` `ideologies = { m__Monarchism = { types = { m__absoluteMonarchy = { … } } color = { 130 60 160 } rules = { can_create_factions = yes … } … } }`; no merge: the same entry added to `00_ideologies.txt` by a `File` patch. Loc `<id>`, `<id>_noun`, `<id>_desc`, each sub-ideology `<sub>`, `<sub>_desc`. Icon `icons/ideologies/<name>.png` → `GFX_ideology_<id>_group` in `interface/<mod>_ideologies.gfx`.
- Codes: **E1360** colour missing; **E1361** sub-ideology name used by another ideology (game's or mod's); **E1362** unknown rule; **W1360** an ideology with no sub-ideology.

- [ ] **Step 1: failing tests**
  - `new_ideology_writes_entry_loc_and_icon`.
  - `extend_adds_a_sub_ideology_and_keeps_the_rest` — `00_ideologies.txt` patched: `democratic.types` gains `m__rexism`, every other key unchanged.
  - `setup_can_rule_with_a_new_ideology` (Review Focus 4).
  - `has_government_accepts_the_mod_ideology` — `hasGovernment(Monarchism)` type-checks and lowers to `has_government = m__Monarchism`.
  - `duplicate_sub_ideology_is_e1361`, `missing_colour_is_e1360`, `unknown_rule_is_e1362`.
  - Ignored `real_game_ideology_round_trip`.
- [ ] **Step 2–4:** run (FAIL), implement, run (PASS).
- [ ] **Step 5:** docs/examples; commit `feat(gaps2 C): ideologies, new and changed`.

---

### Track D: on_actions (parallel with A)

**Files:**
- Create: `packs/hoi4/lib/on_action.march`, `crates/march-hoi4/src/on_action.rs`, `packs/hoi4/data/overlay/on_actions.toml`
- Modify: `crates/march-sema` (generic: `scopes by object`), `game_enums.rs`, `lib.rs` (merge into the on_actions file the character hook and variable defaults already write)
- Test: `crates/march-hoi4/tests/on_action.rs`, `crates/march-sema/tests/scopes_by_object.rs`

**Interfaces:**
- Produces (data): `on_actions.toml` `[[on_action]] game_name = "on_declare_war"  name = "warDeclared"  this = "Country"  from = "Country"  aliases = { attacker = "this", defender = "from" }  description = "…"`; the list covers the game's on_actions documented in the install and used in vanilla (`on_startup` = `startup`, the daily/weekly/monthly ones, war, peace, capitulation, annexation, puppets, civil war, coups, character death, state control…); enum `OnAction` from it.
- Produces (sema, generic): schema entry `scopes by object` — a `name object T` declaration's body is typed with `this`/`from` and named aliases from the object's data (`GameData::object_scopes(enum, value) -> Option<ObjectScopes>`, `ObjectScopes { this: String, from: Option<String>, from_from: Option<String>, aliases: BTreeMap<String, String> }`).
- Produces (language): `on warDeclared { <effects using attacker, defender> }` (`construct on { name object OnAction  scopes by object  body: effect }`), and a child `randomEvents { 50 = BelgiumEvent.1 }`.
- Produces (output): `common/on_actions/<mod>_on_actions.txt` `on_actions = { on_declare_war = { effect = { … } } }`, one entry per game on_action, all blocks of the project merged in declaration order with the existing startup effects.
- Codes: unknown on_action is the existing unknown-object error; scope misuse the existing type errors; **E1370** `randomEvents` weight not a positive integer.

- [ ] **Step 1: failing tests**
  - `aliases_type_the_body` — in `on warDeclared`, `defender.stability` is a Country property; `defender.owner` (a State property) is a type error.
  - `on_war_declared_lowers_with_from` — `defender.addStability(5%)` → `FROM = { add_stability = 0.05 }`.
  - `startup_blocks_merge_with_existing_startup_effects` (Review Focus 5).
  - `random_events_lower` — `randomEvents { 50 = BelgiumEvent.1 }` → `random_events = { 50 = <event id> }`; `0 = …` → E1370.
  - Ignored `on_action_names_exist_in_the_game` — every `game_name` in the TOML appears in the install's on_actions documentation or vanilla files.
- [ ] **Step 2–4:** run (FAIL), implement, run (PASS).
- [ ] **Step 5:** docs/examples; commit `feat(gaps2 D): typed on_actions`.

---

### Track E: opinion modifiers (parallel with A)

**Files:**
- Create: `packs/hoi4/lib/opinion.march`, `crates/march-hoi4/src/opinion.rs`
- Modify: `game_enums.rs` (`OpinionModifier` = game's `common/opinion_modifiers/*.txt` keys + `declared`), `packs/hoi4/data/overlay/ui_diplomacy.toml` (the `modifier` params of add/reverse_add/remove_opinion_modifier and `has_opinion_modifier` become `OpinionModifier` objects), `packs/hoi4/lib/setup.march` (`diplomacy { opinion { … } }` takes them), `lib.rs`
- Test: `crates/march-hoi4/tests/opinion.rs`

**Interfaces:**
- Produces (language): `opinionModifier X { name; value: Int; decay: Fixed = 0; days|months|years: Int (at most one); trade: Bool = false; min: Int; max: Int; target: Bool = false }`, `name id prefixed`, `defines OpinionModifier`.
- Produces (output): `common/opinion_modifiers/<mod>_opinion_modifiers.txt` `opinion_modifiers = { m__Rivalry = { value = -20 decay = 1 months = 12 min = -50 max = 0 } }`; loc `<id>`.
- Codes: **E1380** more than one of days/months/years; **W1380** `value = 0`.

- [ ] **Step 1: failing tests**
  - `opinion_modifier_writes_its_file_and_loc`.
  - `add_opinion_modifier_takes_mod_and_game_modifiers` — `addOpinionModifier(target: FRA, modifier: Rivalry)` and `modifier: <a vanilla key>` both type-check; an unknown name errors (W0301 without game data).
  - `setup_opinion_uses_the_mod_modifier`.
  - `two_timers_is_e1380`, `zero_value_is_w1380`.
- [ ] **Step 2–4:** run (FAIL), implement, run (PASS).
- [ ] **Step 5:** docs/examples; commit `feat(gaps2 E): opinion modifiers`.

---

### Finish (coordinator)

- [ ] Merge each track `--no-ff` as it reports; full tests, clippy, fmt on main after each.
- [ ] Build the showcase with one of each (a tech after `infantry_weapons1`, an `extend technology`, a new ideology used in Belgium's setup, `on warDeclared`, an opinion modifier) against the real install; inspect the output files.
