# Changelog

All notable changes to MARCH. Versions follow [semver](https://semver.org);
diagnostic codes are stable once released.

## 0.1.0 — unreleased

First version: a statically typed language for Hearts of Iron IV mods and
the `march` tool around it. End-to-end builds arrive with the type checker,
which is being finished; until it is plugged in, `march build`, `check`,
`install`, `watch`, `preview` and `loc export`/`report` (without `--source`)
stop with E0906.

### Language

- `+50%`, `+5`, `+1.5`: a `+` before a number literal is accepted (it is the
  literal itself), as modifier values are shown in the game and Studio.

- Braces for blocks, conditions in parentheses with `&&`, `||`, `!`;
  newline-terminated statements with optional `;`; nested block comments.
- Types with units: `Int`, `Fixed`, `Percent` (`5%`), `Days` (`70 days`),
  `Bool`, `String`, `Ident`, `List<T>`, scope types, enums and references
  from the game pack; unit mismatches such as `stability += 5` are errors.
- Effects and triggers as properties (`politicalPower += 50`,
  `stability < 30%`) and calls (`addIdeas(X)`), scope changes
  (`capital.`, `BEL.`, `State(6).`), iterators (`for (s in ownedStates where (…))`).
- Game values in calculations: `let x = stability * 2`,
  `readiness += stability / 2`, `warSupport += (100% - stability) / 10`,
  `BEL.politicalPower / 10`, `capital.civilianFactories * 10`, with units
  checked (`stability + 5` suggests `5%`). Conditions calculate with the
  game's temporary variables (`set_temp_variable` … `check_variable`) and
  compare game values directly (`stability > warSupport`). Read-only
  values `armyExperience`, `navyExperience`, `airExperience`,
  `navalFactories`, and every documented game value after
  `march pack sync`. `manpower` stays unreadable (E0309).
- Another scope's `extend` variable in calculations and comparisons:
  `readiness += BEL.readiness * 2` reads `BEL.m__readiness`;
  `capital.supply` is copied inside the capital (no more E0309).
- `effect`, `trigger` and `comptime fn` functions with defaults and named
  arguments; inlined or emitted as scripted effects/triggers automatically
  (`@inline`, `@scriptedEffect` to force).
- Compile-time classes with single inheritance that generate content;
  `extend Country { var … }` for persistent variables and methods;
  non-zero defaults (`var readiness: Percent = 10%`) are set for every
  country or state when a new game starts (`on_startup` in
  `common/on_actions/<mod_id>_on_actions.txt`).
- `const`, `comptime { }` blocks over the game's states and countries,
  `static assert`.
- Attributes: `@id`, `@renamedFrom`, `@layout`, `@deprecated`, `@allow`,
  `@debugOnly`, `@inline`, `@scriptedEffect`, `@if`, `@file`.
- `extern` declarations for content defined by the base game or other mods;
  `extern event X = "other.5": news` for another mod's news event.
- `fire(StateEvent, triggerFor: Controller)` writes the state event's
  `trigger_for` (`Controller`, `Owner`, `Occupied`, `From`, `Prev`, `Root`).
- Build variants with `@if(mod("…"))` and `@if(debug)`.
- `paradox { }` raw script as statement, condition or whole file.
- Modules (one per file), `import`, `pub`.
- Player-visible strings with `${…}` interpolation become localisation
  automatically (UTF-8 with BOM).
- Construct schemas may declare modifier blocks (`block x: modifier`,
  typed by the pack's `[[modifier]]` data) and use enums whose values come
  from the installed game (`[[enum]] objects`, W0301 without the game).
  Game packs can merge the wrapper blocks of database files
  (`GamePack::merge_depth`).
- `extend <construct> <game object> { … }` changes one of the game's
  objects through a pack construct (`extend technology infantry_weapons1
  { cost = 0.8 }`): the game file holding it is patched, everything not
  mentioned is kept. `extend Country { … }` (a type, then `{`) is still the
  type extension. Constructs opt in with a second schema `form extend`
  (`name object T`, `body: patch`); one hook lowers both forms
  (`IrDecl::form`). Errors E0614 (the construct cannot be extended; the
  message lists those that can), E0615 (a `form extend` schema without
  `name object` or `body: patch`), E0612 (a second `extend` of one
  object). The editor completes extendable constructs after `extend` and
  shows the extend schema on hover. For pack hooks: `PatchTarget::Holder
  { dir, path }` (the game file in `dir` whose top level holds `path`,
  searched after the variant's `[mods]` in load order) and
  `PatchTarget::File(path)`; every patch of one game file is applied to
  one parse of it, in declaration order, and the file written once
  (E0910 "the game has no `x` to change in <dir>").

- For pack authors: `name ident` and `adds object T numbered` in a
  construct schema (numbered mod objects, contract 2 §5);
  `LoweringHook::lower_all` (output from all of a hook's declarations
  together) and `BuildContext::game_files` (the game's files after the
  variant's mods); `PatchOp::RemoveEverywhere` (date blocks and every
  branch).

### Language: fixes from the showcase

- Declarations of every construct kind can be imported by name
  (`import events.politics.{DeManPlan}` of a `pub event`; was E0201).
- `pub` on nested declarations (`pub focus X` inside a tree) and on single
  `extend` members (`pub var x`, `pub effect f()`); using a private item,
  method or variable of another module says "`x` is private to module `m`;
  mark it `pub`" (E0202) instead of a scope error.
- `Bool` variables (`extend var banned: Bool`, `var` locals) store 1/0
  (was `set_variable = { x = yes }`, which the game does not read) and are
  conditions on their own: `when (banned)` → `check_variable = { x > 0 }`
  (was "expected Bool, found Bool").
- `extend` methods can be called without `this.` in their scope
  (`advanceReforms()`), and a free `effect`/`trigger` can run in another
  scope: `owner.industrialDividend()`.
- The mod's own flags: `flag RexBanned for Country` (prefixed name, typed;
  `flag X for State` uses the state flag effects). `extern flag` stays for
  flags of the game and other mods. `setFlag`/`hasFlag` take country
  flags only; state flags use `setStateFlag`/`hasStateFlag`.
- Warnings for silent mistakes: unused imports (W0202) and a local
  declaration with the name of an import (W0203). Unknown event pictures
  and focus icons were already W1106 when the game's sprites are known.
- Where an enum value is expected it wins over a game value of the same
  name (`slot = politicalAdvisor` after `march pack sync`, which also
  knows the value `political_advisor`); a scope parameter passed on to an
  effect parameter no longer fails while the function is checked.
- `x.value`: a `Percent` as a plain `Fixed` (`5%.value` = 0.05) and `Days`
  as a plain `Int`, at compile time and at runtime.

### HOI4 game pack

- Effect-side temporaries (calculations, `var` locals, runtime arguments of
  `effect` functions) are temporary variables (`set_temp_variable = {
  m__tmp_1 = … }`), not persistent `global.m__tmp_1` variables, so they
  stay out of save games (`GamePack::effect_temporaries`).

- `Province(516)` and the compile-time list `provinces` (land provinces of
  `map/definition.csv`, with `coastal`, `terrain`, `continent`, `state`);
  province parameters typed: `addBuildingConstruction(…, province:)`,
  `addVictoryPoints`/`setVictoryPoints`, `controlsProvince`. States gain the
  compile-time props `coastal` and `continent`.
- Iterators `allCountries` (`every_country`) and `allStates` (`every_state`)
  in every scope.
- Compile-time game data is typed: `s.id` is an `Int` for states and
  provinces (was a `String`), numeric props are numbers even when they
  equal another state's id, `yes`/`no` props are `Bool`.

- Constructs `event` (country, news, state and unit leader events; options,
  `immediate`, `after`, mean time to happen) and `focusTree`/`focus`
  (prerequisites with `&&`/`||`, mutual exclusion, `available`, `bypass`,
  rewards).
- Automatic focus layout with `@layout(below:/rightOf:/leftOf:/x:,y:)`
  overrides, and `@layout(dx:, dy:)` to move one focus from its automatic
  position without moving any other. The "leftmost focus at x = 0" shift
  no longer depends on pins: trees with `@layout(x:, y:)` pins may get
  different generated `x`/`y` once (pin-free trees are unchanged).
  overrides.
- National spirits (`spirit`) with typed `modifiers { … }` blocks
  (`stability = -5%` → `stability_factor = -0.05`; unknown modifiers are
  E0611), conditions and `onAdd`/`onRemove`; effects `addTimedIdea`,
  `swapIdeas` next to `addIdeas`/`removeIdeas`/`hasIdea`.
- Decisions: `decisionCategory` with `decision`s and missions
  (`missionDays`, `activation`, `timeout`; E1317 when they are used on a
  plain decision); `activateDecision`, `activateMission`, `removeMission`,
  `hasDecision`, `hasActiveMission`.
- Targeted decisions: `target = Country|State` types `from` as the target
  in every clause and block (construct schema entry `from <field>`);
  `targetStates`/`targetCountries` (`targets`), `stateTarget`
  (`state_target`), `targetArray`, `targetsDynamic`, `targetNonExisting`,
  `mapMode` (`on_map_mode`), `targetIf` (`target_trigger`),
  `targetRootIf` (`target_root_trigger`); E1319 for targeting fields that
  do not fit the target.
- Decisions in the game's own categories: `extendCategory political_actions
  for BEL { decision … }` writes only the decisions, under the game's
  category (checked against the installed game's categories; construct
  schema name kind `name object <Enum>`).
- Spirit bonuses: `researchBonus { category bonus }` (`research_bonus`),
  `equipmentBonus { equipment instant buildCostIc reliability … }`
  (`equipment_bonus`), `targetedModifier for TAG { modifiers { … } }`
  (`targeted_modifier`, E1320 without the country); research categories
  and equipment checked against the installed game.
- A block written inside a child declared `role { … }` (an advisor's
  `onAdd { … }`, a targeted modifier's `modifiers { … }`) is the child's
  block (it was an unknown construct, E0601).
- Typed on_actions: `on warDeclared { defender.addStability(5%) }` →
  `on_actions = { on_declare_war = { effect = { FROM = { add_stability =
  0.05 } } } }` in common/on_actions/<mod>_on_actions.txt. 68 on_actions
  of the 1.20 game (`startup`, `daily`/`weekly`/`monthly` and `for TAG`
  forms, war, peace, capitulation, annexation, puppets, civil wars,
  factions, autonomy, exiles, state control, coups, unit leaders, aces),
  each typed with the scopes the game runs it in and named aliases
  (`attacker`/`defender`, `winner`/`loser`, `state` = FROM.FROM);
  `randomEvents { 50 = MyEvent }` (`random_events`, E1370 for a weight
  that is not a positive whole number; E1371 for `for TAG` on an
  on_action without per-country form). All blocks merge per on_action
  with the startup effects of characters and `extend` variables. The
  scopes come from pack data: `[[object]]` entries (enum values with
  `this`/`root`/`from`/`from_from`/`aliases`) and the generic schema entry
  `scopes by object`; the editor completes the names with who is who.
- Mod-defined leader traits: `trait X { kind = countryLeader|land|
  corpsCommander|fieldMarshal|navy|anyUnitLeader … }` with modifiers,
  skills and bonuses, written to common/country_leader or
  common/unit_leader (E1321 for fields of the other family). Characters
  use them in their roles' `traits`; a trait whose kind does not fit the
  role is E0302. The game's unit leader traits are now checked per role
  (`CorpsCommanderTrait`, `FieldMarshalTrait`, `NavyLeaderTrait`: the
  traits whose `roles` include it, `[[enum]] objects_with`). Pack enums
  can take the mod's declarations (`[[enum]] declared`); Studio's trait
  picker offers the mod's traits to the roles their `kind` fits.
- Characters (`character`) with `countryLeader`, `advisor`,
  `corpsCommander`, `fieldMarshal` and `navyLeader` roles; ideologies and
  traits checked against the installed game; `recruitAtStart` /
  `promoteAtStart` through the `on_startup` on-action (E1318);
  `recruitCharacter`, `retireCharacter`, `promoteCharacter`,
  `hasCharacter`.
- `march pack sync` also reads every modifier of the installed game
  (generated layer format 3: older caches are regenerated).
- Asset folders `icons/decisions/` and `icons/decision_categories/`.
- Typed data for common country and state effects, triggers and properties;
  `march pack sync` adds every effect and trigger of the installed game
  version from its documentation.
- Game data for compile-time code: states (owner, category, manpower, name)
  and country tags from the installed game.

- Map data for MARCH Studio (`march-map`, through `GamePack::map_source`):
  the province bitmap as a GPU-ready id raster, provinces (neighbours,
  coast, terrain, label positions), 1936 states (owner, controller, cores,
  claims, buildings, victory points), country colours and names, strategic
  regions, border segments by kind, a binary cache (warm load 0.14 s) and
  an edit model with undo. `cargo run -p march-map --example render` draws
  the political map. Also state resources, 1.20 supply hubs and railways,
  and where the game's own map pictures are (`MapSource::look`: colour,
  water, height and river maps, read at runtime, never copied).

- Starting positions (Studio part 4): `setup BEL { … }` and
  `setup State(6) { … }` change the game's own history files — capital,
  stability, war support, research slots, convoys, politics and
  popularities, leader and recruited characters, spirits, technologies,
  guarantees, subjects, factions (from the installed game's templates),
  starting opinions, flags and variables; a state's owner (the controller
  follows), cores, claims, category, manpower, buildings, province
  buildings, victory points and resources. `=` replaces the game's value
  for every player whatever DLC they own and holds past the game's later
  bookmark re-sets; `+=` / `-=` add and remove list items; `at 1939.1.1
  { … }`, `withDlc "…" { … }` and `withoutDlc "…" { … }` for later
  bookmarks and DLC owners. The build writes the whole file under the
  game's name (after a variant's `[mods]`), headed by the game version it
  was patched from. Errors E0612 (two setups of one country or state,
  naming both), E0613 (bad date), E0909 (no game install), E0910 (no such
  file), E1322 (a change the history file cannot express); warnings W0904
  (`-=` of something the game file lacks) and W0905 (owner without a core
  on a former core state). VS Code shows the game's value on hover.
- Date literals (`1936.1.1`), object names after a keyword
  (`setup State(6)`), and for pack authors `body: patch`,
  `block x: map K -> V`, `section kw: T` and several constructs per
  keyword told apart by `name object T`.
- States and provinces (Studio part 5): `state Kempen { … }` makes a new
  state, numbered after the game's highest (`march.ids.toml [numbered]`,
  gap-free, W0705 when a number changes, E0705 without game data) and
  named by its MARCH name wherever a State is expected; `setup State(6) {
  provinces += […]; provinces -= […] }` moves provinces between game
  states (E1397 for `=`); `province Province(6446) { terrain = forest }`.
  A moved province takes its victory points and province buildings
  along, dated ones included. The build checks the whole layout (E1390
  province in two states, E1391 in none, E1392 game state left empty,
  E1393 new state without provinces, E1394 sea province, E1395 no
  category, E1396 terrain twice; W1390 provinces that do not touch, W1391
  no owner) and writes the patched and new state files with `STATE_<id>`,
  and, whole and only when changed, `map/buildings.txt` (every state keeps
  the game's per-state building positions), `map/definition.csv` and the
  supply areas.
  Further checks: W1392 a `provinces -=` of a province the state does not
  hold (names where it is), E1399 `provinces -=` in a new state, W1393 a
  new state without `name` (its MARCH name is written as `STATE_<id>`),
  E1323 water terrain on land or land terrain on sea and lakes, E1324
  victory points or province buildings given in a state the province has
  left (names where it is now), E1392/E1393 a state left with or made of
  only lakes. Missing building positions of one type are spread over the
  centres of a state's largest provinces instead of one pixel. W1390 no longer warns about states the
  game itself splits (islands), only when the mod splits one further.
  Compile-time reads see the mod's layout: `Province(6446).state` is the
  state the province ends in, and a changed or new state's `coastal`
  follows its provinces (packs: `GamePack::game_after_declarations`).
- Starting armies (Studio part 4): `army { … }` inside `setup BEL { … }`
  with division templates (at most 5×5 regiments and 5 support companies,
  E1340), divisions (named, or by `nameOrder` from the names group), air
  wings (designs with `creator` / `design`, aces) and production lines,
  per bookmark (`at 1939.1.1`) and per DLC (`withDlc` / `withoutDlc`).
  Written to the game's order-of-battle files and loaded from the
  country's history file for every player and every later bookmark,
  replacing only the parts the army has. Sub-units and equipment are
  checked against the installed game; one only a DLC unlocks is an error
  (E1342, naming the DLC) unless `mod.toml` `[mod] requires_dlc` lists it
  or the army is in `withDlc`. The game's armies import as this text
  without losing anything (all 1.20 countries at 1936 and 1939
  round-trip). Diagnostics E1340–E1344, W1340.
- A name the game doesn't have where a list also takes the mod's own
  declarations (`spirits += [RecoveryPlanSpirit]` with the spirit in
  another file) says where it is declared and how to import it; the
  language server offers the import as a quick fix.
- `name text optional` for constructs: a declaration with or without a
  name (`division "1e Infanterie" { … }` and `division { … }`).
- Lowering hooks get facts about the build (`LoweringInput::build`: the
  mod's `requires_dlc`, which game objects need a DLC).
- The patch engine also reaches `else_if` / `else` written inside the `if`
  block (1.20 BEL history); Paradox keys with spaces are written quoted
  (`"HMS Furious" = { … }`).
- Opinion modifiers: `opinionModifier X { name value decay days|months|years
  trade min max target }` written to
  `common/opinion_modifiers/<mod>_opinion_modifiers.txt` (`min`/`max` as
  the game's `min_trust`/`max_trust`) with its localisation; E1380 for
  more than one timer, W1380 for `value = 0`. The `modifier` of
  `addOpinionModifier`, `reverseAddOpinionModifier`,
  `removeOpinionModifier` and the new `hasOpinionModifier` take the mod's
  modifiers and the game's (checked against
  `common/opinion_modifiers`, W0301 without the game). A setup's
  `diplomacy { opinion { … } }` takes them next to numbers
  (`FRA += Rivalry`; `-=` removes one). Pack enums can take whole numbers
  too (`[[enum]] ints`).
- Ideologies: `ideology Monarchism { name noun desc colour = rgb(…) rules
  { canCreateFactions = true … } modifiers factionModifiers subIdeology x
  { … } party BEL { … } … }` and `extend ideology democratic {
  subIdeology x { … } rules { … } … }` (key by key, the rest kept). New
  ideologies are added to the game's `common/ideologies/00_ideologies.txt`
  together with the `extend` changes (one patched file), or written to
  the mod's own `<mod>_ideologies.txt` when `pack.toml [ideologies]
  own_file = true` (to be set once an in-game test shows the game merges
  such a file). Localisation (name, noun, description, drift/acceptance
  modifiers, sub-ideologies, faction and party names) and the icon
  (`icons/ideologies/<Name>.png` → `GFX_ideology_<id>_group`) are
  generated. The mod's ideologies and sub-ideologies are values of
  `Ideology` (`hasGovernment`, `government ==`), `PartyIdeology` (a
  setup's `ruling` and `popularity`) and `SubIdeology` (a leader's
  `ideology`). E1360 (colour), E1361 (a name the game's ideologies or
  sub-ideologies use), E1362 (unknown rule, with a suggestion), W1360 (no
  sub-ideology). For packs: `GamePack::hook_objects` and
  `BuildContext::objects` give hooks the game objects they check
  against (with their props); map keys of an `[[enum]] declared` take the mod's
  declarations.
- Technologies: `technology X { name folder x y cost year after
  categories enables … stats for category_light_infantry { softAttack =
  5% } allowed (…) }` written to
  `common/technologies/<mod>_technologies.txt` with its localisation and
  icon (`icons/technologies/X.png`); `y = 1938` is the folder's 1938 row,
  read from the game's `@1938` constants. `after = [infantry_weapons1]`
  adds the path to the new technology inside the game's own file, which
  is patched once with every change to it. `extend technology
  infantry_weapons2 { cost = 1.4  modifiers -= [researchSpeed]  stats for
  infantry { softAttack = 10% } }` changes a game technology key by key.
  A new technology must hang off one the research screen shows in its
  folder (E1351; `hidden = true` for one granted by effects), have a
  folder (E1350) and a year the folder has (E1354), not come after itself
  (E1352); `stats for` names a sub-unit or unit category (E1353); `extend`
  cannot replace or remove paths (E1355); two technologies on one cell
  warn (W1350), a year without the game installed too (W1351). A
  construct declared `for Ident` takes one bare name. Hooks get game
  facts and the mod's own ids (`BuildContext::objects` / `declared`) and
  a check over all their declarations (`LoweringHook::check_all`). The
  editor completes the game's technologies after `extend technology `,
  and the Inspector edits an `extend`'s fields.

### Tool

- W1130 (an id saves use is gone) compares with the last *installed*
  build (`march install` keeps `<mod_id>.installed.ids.json`), not the
  previous build: no noise while developing, before anything was installed.
- Compile-time code over game data is fast: game objects are indexed once
  per check, so `for (s in states where (s.owner == BEL))` over the game's
  1,000 states takes about 2 ms (was 400 ms); the showcase builds in about
  0.25 s (was 1.4 s).
- Patching a game file (groundwork for starting positions, Studio part 4):
  `march_pdx::patch` applies changes on top of the game's own parsed file
  and keeps everything else as it was, in order. A plain change replaces
  the value at top level and in every DLC branch (with its `else` /
  `else_if`); removing an item reaches every branch, in both the
  `add_ideas = X` and `add_ideas = { X Y }` forms; additions are
  unconditional; a later bookmark block goes after the game's blocks of
  that date. Later game re-sets of a changed value can be dropped with a
  note ("the game changes this again on 1939.1.1 — your value is kept"),
  and `view` gives what a player with a given set of DLC gets at a date.
  `read_script_verbatim` keeps script constants and quoted keys for files
  written back whole. `game_file_layers` finds the file as it stands after
  a variant's `[mods]` (last mod wins, `replace_path` respected).

- `march new`, `build`, `check`, `install`, `watch` (with in-game reload
  hints), `fmt`, `preview` (focus trees as HTML), `lsp`, `pack sync`,
  `loc export/import/report`, `log`, `check --conflicts`.
- `mod.toml` with `[mods]` dependencies (Workshop or path), MARCH
  `[libraries]` (git tags with semver requirements, git revisions, paths),
  `[variants]` and `[localisation]`.
- `march.lock` with checksums; Cargo-style resolution, one version per
  major; library names prefixed with the major version so updates keep
  save games working.
- `march.ids.toml`: stable event numbers; `@renamedFrom`/`@id` to keep them.
- Assets: PNG icons to `.dds` with generated sprite files (focus icons with
  shine, ideas, others), DXT5-compressed (DXT1 when opaque) like the game's
  interface textures, about a quarter of the uncompressed size; flags to
  the game's three TGA sizes.
- Translations through `loc/translations.csv`, with missing and outdated
  reports.
- Checks: events nothing fires, unreachable focuses, flags set but never
  checked (and the reverse), missing localisation and sprites,
  save-compatibility warnings between builds, mod conflict checker,
  `error.log` entries mapped back to `.march` lines through source maps.
- Warning when the installed game version is not covered by `game_version`.
- Reduced mode without a game install (CI, library authors).
- The HOI4 pack is compiled into the binary: `cargo install --path
  crates/march-cli` gives a self-contained `march`; `MARCH_PACKS_DIR` or a
  `packs/` folder next to the binary override it.
- Linux, Windows and macOS: on Windows the mod folder follows the
  Documents folder wherever it is (also when OneDrive moved it), Steam is
  found through the registry, and coloured output works in the classic
  console; on macOS the mod folder is `~/Documents/Paradox Interactive/…`
  and Steam is found in `~/Library/Application Support/Steam`.
  `scripts/cross-check.sh` checks that everything compiles for both.

### Editor

- Type-aware language server: diagnostics and lints as you type with quick
  fixes, scope- and context-aware completion with snippets, signature help,
  hover with types, scopes, generated IDs and localisation, go to
  definition/type definition, references, highlights, rename (adds
  `@renamedFrom` for declarations with generated IDs), inlay hints,
  workspace symbols, folding, document links, outline, formatting,
  semantic highlighting. It never fetches libraries.
- The language server and MARCH Studio's checking load the game pack like
  `march build`: the effect and trigger list synced from the installed game
  (`march pack sync`), the same game install (`MARCH_GAME_DIR` or detected)
  and the same "run `march pack sync`" note (shown as a warning message), so
  the editor reports exactly what `march build` reports.
- The language server checks each project once per burst of changes (after
  150 ms without changes), on a worker thread: opening every file of a
  project costs one check, and hover, completion and the other requests
  keep answering from the last check while the next one runs.
- VS Code extension (`editors/vscode`) with a TextMate grammar.
- MARCH Studio (`march studio`, `march-studio`): a Unity-style editor with a
  welcome screen, docked panels (Hierarchy, scene tabs, Inspector, Project,
  Console) remembered per project in `.march-studio/layout.json` (ignored
  by `march new`'s `.gitignore`), ▶ Play (save, build, install, start the
  game through Steam, then the game's error log in the Console), Build and
  Preview, live checking, saving with autosave, and a dialog when a file
  changes on disk while it has unsaved changes. Guide chapter
  [MARCH Studio](docs/guide/07-studio.md).
  - Focus tree editor (the game's layout, drag to move with
    `@layout(dx:, dy:)`, prerequisites, exclusions, new/delete) and event
    editor (an in-game-like window, click to edit, options, picture picker,
    fired-by list).
  - Schema-driven Inspector for every construct (focuses, events, national
    spirits, decisions, characters and their roles, tests) with conditions,
    effects and modifiers as rows and MARCH code rows for the rest.
  - The Hierarchy lists nested declarations (focuses, options, decisions,
    character roles) under their parent; its filter finds them too.
  - Wartime and Slate themes; bundled Inter, JetBrains Mono, Libre
    Baskerville and Phosphor icons (vendored: one egui in the build).
  - Checks with the same pack data as `march build`, including the
    installed game's synced effect list; an installed Studio carries the
    HOI4 pack like `march` (shared `march-embedded-packs` crate).
  - Adding a declaration after a multi-line sibling leaves a blank line
    between them, like the siblings.

### Studio

- The map picker shows the map as the mod starts it: after a `setup` changes
  a state's owner, controller or cores, the picker's colours, "show only"
  filter, search and field conditions (`owner == BEL`) follow it, like the
  Map tab.
- Reload project (⟳ in the toolbar, File menu, Ctrl+R): reads the sources,
  mod.toml and the game data again from disk; asks first about unsaved
  changes.
- Spirit editor (`march-studio-spirit`): double-click a national spirit to
  see it drawn like the game's tooltip, with click-to-edit name,
  description and modifier values, modifier values coloured good/bad the
  way the game does (`[[modifier]] good_when` in pack data: consumer goods,
  costs and times are bad when higher), remove on hover, the Inspector's
  grouped modifier picker, an icon picker over the game's `GFX_idea_`
  icons and the mod's `icons/ideas/`, conditions, on add/on remove effects
  and a "Used by" list (adds / removes / checks, with links). HOI4's look
  comes from the pack's `Visuals::spirit_tooltip()`.
- Map scene (`march-studio-map`): the installed game's map drawn on the
  GPU (wgpu shader over the province id raster; repainting a mode uploads
  a small per-province table), wrapping east–west, with eased pan and zoom
  (drag, wheel, arrows/WASD, +/−, F fits the selection, Home the map),
  borders by kind, country and state names in the theme's fonts, a hover
  card (state, owner, cores, category, buildings, victory points; tiny
  islands stay pickable) and click selection. Modes: political, states,
  terrain, strategic regions, supply (hubs and railways over
  infrastructure), resources, buildings, victory points and continents,
  each with a legend; the game's own look (terrain colours, relief, water,
  rivers) under any mode. Without the game it says what is missing.
- Map polish: smooth borders and rivers when zoomed in (no pixel stairs;
  hover picks the drawn shape), country names on each country's homeland
  (the landmass with its capital; colonies get a lighter label), turned
  and bent along it like the game's, thin countries in smaller type, flags in the
  hover card and legend, and closed map views free their GPU textures.
- Language server: inside `Province(` and `State(` completion lists the
  game's ids with their names (state, owner, terrain; type digits or a
  name), and hovering `Province(516)` / `State(6)` shows the name, state,
  owner and terrain from the same game data the checker uses.
- Character editor (`march-studio-character`): a character card like the
  game's (portrait, name, roles with their key values, trait chips;
  placeholder for a missing portrait) and a side panel with a portrait
  picker (the game's portraits, or a PNG dropped on the editor, copied to
  `icons/portraits/`), roles as switches with their settings, traits
  picked from those the role can have, game start and "recruited by / used
  in". The HOI4 pack's `character_card()` template, a `portraits` icon
  group (`icons/portraits/x.png` → `GFX_<mod>__x`, `gfx/leaders/<mod>/`),
  and trait game data with `roles` and English names.
- Decision editor: lists of places (`targetStates`, `targetCountries`,
  any `List<State>` / `List<Country>` / `List<Province>` field) show as
  named chips instead of a text box: `Flanders ×  Wallonia ×  + Add`,
  countries with their flag (else their map colour). Hover a chip for the
  id and owner (`State 6 · Flanders, owned by Belgium`); × takes just that
  item out of the source (its name comment and comma with it, nothing else
  changes); **+ Add** and 🗺 open the map picker with the list
  preselected, and the pick is written with its name comments. Names come
  from the loaded map, else the game data; without either, or for an
  unknown id, the chip shows the value (`State(6)`). A list that is not
  written as a literal (a variable, an expression) keeps its text box.
  Chips wrap in a narrow panel and long names are cut, never overflowing.
  The widget, list reading and the removal edit live in
  `march_studio_ui::places`.
- Map Setup mode (part 4, redrawing the 1936 map): the map always shows
  the states as the mod starts them (the game's history read as a player
  with every DLC, `has_dlc` branches and `transfer_state_to` included,
  plus the mod's `setup State(n) { … }`): political colours, borders,
  country labels, hover and Inspector cards follow live
  (`march_map::Layered`, `Scene::set_state_override`; the GPU raster is
  not re-uploaded). The toolbar's **✎ Setup** button turns on an owner
  brush (pick a country by search or Alt+click, click or drag across
  states, "also add a core", Esc stops; one drag is one undo step through
  the new `Workspace::apply_all`), Shift+click / Shift+drag multi-select,
  gold ● markers on changed states, and an editable state card (owner,
  controller, cores, claims, category, manpower, buildings, resources,
  victory points; gold dot with the game's value on hover, per-field ↺,
  "Reset <state> to game"), also for several states at once. Writes are
  minimal text edits that keep comments, spellings and the sections the
  card does not edit (`march_studio_inspector::model::state_setup`).
  Overlay seam: `march_studio_map::StateTool`; toolbar layers:
  `MapView::set_layers`.
- Country setup editor (`march-studio-setup`, Studio part 4): a country's
  starting position (`setup BEL { … }`) shown on top of the game's own
  history, in tabs: **Overview** (capital with a map picker, stability, war
  support, research slots, convoys), **Politics** (ruling party, a
  popularity bar with draggable splits that always sum to 100%, elections,
  the leader with portrait, recruited characters), **Spirits** (chips with
  their tooltip, a picker of the mod's and the game's spirits),
  **Research** (the game's technologies by research folder, with search,
  marked game / added by you / removed), **Diplomacy** (guarantees,
  puppets, faction, opinions as flag chips and map picks), **Flags &
  variables** and **Army** (`march-studio-army`). The header switches the
  bookmark and previews "as" all DLC, no DLC or a chosen set, recomputing
  every value. Every field shows the game's value; a changed one gets a
  dot, "game: X" and **↺ Reset to game**, which removes exactly that
  change. When the game changes a value again at a later bookmark, a note
  says so and **Change it in 1939 too…** writes an `at 1939.8.14 { … }`
  entry. Edits update `setup TAG` in place or write it on the first change
  (next to the project's other setups, else the main file). Opened from the
  Inspector's country card (**Edit starting position**), a Hierarchy
  country's menu, or any `setup TAG` declaration. Without the game it says
  it needs the game. HOI4 technologies carry their research folder
  (`category`, `categoryName`) and English names.
- Army editor (`march-studio-army`, Studio part 4): a country setup's
  **Army** tab. The game's army is shown read-only under a banner; **Edit
  the army** copies it into the setup in one undo step, and from then on
  the setup owns it. A division template designer like the game's: a
  support column of 5 slots and a 5 × 5 regiment grid with the game's
  battalion icons (short labels without the game). Click a slot to choose
  a sub-unit from a searchable picker grouped like the game's. It also
  shows the combat width and battalion count, and approximate soft/hard
  attack, defense, breakthrough, organisation, speed and production cost;
  the formula is in the crate docs. Templates over 5 × 5 are flagged and
  not editable. A template has a key (one word that divisions refer to)
  and a name in the game. The live check's army findings (E1340–E1344)
  are listed at the top, and Paradox parts kept as written (`paradox { }`)
  are shown read-only. Divisions are listed with their name (or "next from name
  list"), template and province name, and their experience, equipment
  and manpower are editable. **Show on map** opens them on the map. Air
  wings per state use the map picker, and production lines too. The HOI4
  pack reads the sub-units, equipment and technology unlocks from the
  install (`Visuals::army_catalog`, `march_gamepack::army`). Two new
  `GamePack` hooks, `army_start` and `import_army`, read the game's army
  and write it as MARCH; HOI4 implements them with `march_hoi4::army`.
- Map tab **⚔ Army** layer, a toolbar button next to **Setup**. The two
  are one choice that shares the map's overlay slot. In Army mode the map
  draws a ⚔ counter
  per province with that province's division count. Drag a counter to
  move its divisions (one edit to their `at = Province(n)`), click one to
  edit its divisions in a side card, or use **+ Place division** and then
  click a land province. The Army layer plugs into
  `march_studio_map::MapOverlay`.
- The segmented control (`widgets::segmented`) gives each option an
  accessible name.
- "Edit the army" no longer leaves the user with a list of E1342s: when
  the game's all-DLC army needs DLC the project doesn't require, the Army
  tab shows one notice naming the DLC (units counted) with **Require these
  DLC** (adds them to `requires_dlc` in `mod.toml`: a minimal text edit,
  written atomically, re-checked at once; not an undo step, the toast says
  so) and **Also keep an army for players without them** (the game's army
  for a player without those DLC becomes the setup's army, the imported
  one moves into nested `withDlc` sections; one undo step). New additive
  pack hooks `GamePack::army_start_for` / `import_army_for` (an army per
  `DlcSet`) and `army_dlc`; `Workspace::require_dlc`.
- Victory points on the state cards are named as in the game
  (`VICTORY_POINTS_<id>`: *Ghent*), the id on hover; province chips and
  the province card use the name too. The editable card has **+ Add
  victory point** (a province of the state, picked on the map).
- Hierarchy and other list rows cut text that doesn't fit with "…" (full
  text on hover) instead of wrapping it over the next row ("Decisions in
  game categories" in a narrow panel).
- Map States mode (part 5, editing states): the toolbar's **▦ States**
  layer paints provinces into a state ("Painting into: [state]", click or
  drag, Alt+click picks, Esc stops; one drag is one undo step), writing
  `provinces += [Province(n)]` in `setup State(n)` and
  `state Name { name = "…"; provinces = [ … ] … }` for new states; moving
  a province home removes every mention. Shift+click selects provinces for
  **New state from N provinces** (asks a name; owner, controller, cores,
  category and infrastructure from the main donor); **New state** makes
  an empty one. Sea provinces are refused (crossed ring, tooltip); a game
  state keeps its last province. Province borders show and the painted
  state is outlined. New states are numbered like the build
  (`IdRegistry::numbered` over `march.ids.toml`, declarations in module
  order). The Inspector edits new states (name, setup, **Merge into…**),
  explains why a game state can't be emptied, shows victory points in the
  state their province is in now, and offers province terrain as a
  dropdown (`province Province(n) { terrain = … }`). The Hierarchy lists
  new states (`1082 · new`) and marks changed ones. `march_map::StateOverride`
  now holds province membership, new states and terrain (`Layered`
  answers `state_of`, borders and outlines from it); overlay seam
  `march_studio_map::ProvinceTool`; ops in
  `march_studio_inspector::model::state_ops`.
- States mode polish: one gesture over several files is one undo step in
  all of them (`Workspace::apply_all` groups its entries; undo/redo in any
  of the files steps the others); list edits keep the list's layout and
  comments (one item per line stays one per line); state names with `"`
  or `\` round-trip; Esc in the name prompt closes it and keeps painting;
  **New state from N provinces** says how many provinces it left out and
  why; of duplicate declarations only the first (the live one) is
  written; **Merge into…** removes the declaration's `@attributes` too;
  the terrain dropdown's list is made once per map. The infrastructure
  building comes from the Studio's pack registry
  (`StudioPackInfo::infrastructure_building`; also used by the Supply
  mode), a new state's name key follows the map data's key format: no
  game's names in the Studio crates. A moved province takes its
  `provinceBuildings` entry and its victory points and province buildings
  in `at` / `withDlc` sections from the declaration it left to the one it
  joins (never E1324); a game state keeps a land province, and a new state
  of only lakes is refused with a message (never E1392 / E1393).

### Showcase

- `showcase/`: "Belgium Rework", a complete HOI4 mod written in MARCH —
  a 60-focus tree with class-generated branches over the game's states,
  28 events in chains, spirits, decisions, in-game tests, icons and a
  French translation table. A cargo test builds it against the installed
  game.
- The showcase uses the fixes above: declarations imported by name,
  methods without `this.`, its own `flag`s, `Province` constants for
  bunkers, `allCountries`, a `Bool` variable, `Percent.value`, and the
  `spirit`/`decisionCategory`/`decision`/`character` constructs instead of
  raw files (two characters added).

### Not yet

- `march test` (in progress), `march publish`, `march doc`, doc comments
  (`///` is reserved), other games than HOI4, a package registry.
