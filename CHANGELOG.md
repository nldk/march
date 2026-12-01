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

### HOI4 game pack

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
  the political map.

### Tool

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

### Showcase

- `showcase/`: "Belgium Rework", a complete HOI4 mod written in MARCH —
  a 60-focus tree with class-generated branches over the game's states,
  28 events in chains, spirits, decisions, in-game tests, icons and a
  French translation table. A cargo test builds it against the installed
  game.

### Not yet

- `march test` (in progress), `march publish`, `march doc`, doc comments
  (`///` is reserved), other games than HOI4, a package registry.
