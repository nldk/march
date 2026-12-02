# MARCH Studio — Part 4 Design (the 1936 setup)

Date: 2026-12-02
Parent: `docs/superpowers/specs/2026-12-01-march-studio-part1-design.md` (§1 parts list:
"4. 1936 setup editing (owners, cores, buildings, country setup)")
Mockup: `.superpowers/brainstorm/25614-1796214333/content/part4-setup.html` (approved; layout A, tabs).
Builds on: part 2 (Map tab, map picker, state/province/country cards, `march_map`
data incl. `Country.capital`), part 3 (spirit, character editors; `trait`), the
`march-pdx` reader (`read_script` → `PdxNode`) and writer (`write_script`).

## 1. Intent and why

The user makes HOI4 mods mostly visually ("you should be able to do anything").
Parts 1–3 cover content that happens *during* the game (focuses, events,
spirits, decisions, characters). Part 4 covers **how the world looks when the
game starts**: first a country's **starting position** (the user's order:
"editing a starting position first then redrawing"), then **redrawing the 1936
map** (who owns which state). The user's own mod is a country rework (the
showcase "Belgium Rework"), so the common case is *changing an existing
country*, not inventing one.

## 2. Decisions the user made

- **Order:** 4a starting position of a country, then 4b redrawing the map.
- **Scope of a starting position** (proposed, accepted): basics, politics,
  starting spirits, starting research, diplomacy, flags/variables, later
  bookmarks, **and the starting army** (division templates, starting divisions
  placed on the map, air wings). **The navy editor is later** (not part 4): the
  game's navy is kept as-is, editable only as code.
- **Approach A — write only your changes on top of the game's file.** At build
  time MARCH reads the game's own file (e.g. `history/countries/BEL -
  Belgium.txt`), applies the mod's changes, and writes the complete file,
  keeping everything the mod didn't touch as it was. Studio shows the game's
  real values with the mod's changes highlighted.

- **DLC — option A, one setup for every player** (user's choice). The game's
  files put much of a country's start inside `if = { limit = { has_dlc = … } }`
  branches (BEL: starting spirits, recruited characters, the FRA/ENG
  guarantees, half the technologies, a 5-way land OOB chain and 2 air OOBs).
  - A change applies **whatever DLC the player owns**: a removal (`-=`) removes
    the item from every branch that holds it; a plain assignment replaces the
    value in every branch that sets that key (and at top level); an addition
    (`+=`, new keys) is unconditional.
  - DLC-only content is written explicitly: `withDlc "By Blood Alone" { … }`
    (any setup field, including `army`), written as a `has_dlc` `if`.
  - **One army for everyone.** "Edit the army" imports the branch the game uses
    for a player with **all DLC**, and the mod's army replaces every
    `set_oob` / `set_air_oob` branch. Using a DLC-only sub-unit or equipment
    outside `withDlc` is an **error** unless `mod.toml` declares the mod
    requires that DLC (`requires_dlc = ["…"]`, new field).
  - Studio, LSP hover ("game: 45%") and the "removing something the game file
    doesn't have" warning use the **all-DLC** view by default; Studio has a
    "Preview as a player with…" DLC switcher that recomputes what is shown.
  - The game's DLC list and which sub-units/equipment need which DLC come from
    the install (pack hook); the build fails clearly if it cannot tell.

## 3. Goals, non-goals, anti-goals

### Goals

**Language (pack `hoi4`, construct declarations in `packs/hoi4/lib/setup.march`
plus Rust hooks in `march-hoi4`):**

- **Country setup** — user-facing intent:
  ```
  setup BEL {
      capital = State(6)
      stability = 65%
      warSupport = 15%
      researchSlots = 3
      convoys = 40
      politics {
          ruling = democratic
          lastElection = 1932.11.27
          electionFrequency = 48
          electionsAllowed = true
          popularity { democratic = 60%; fascism = 15%; communism = 5%; neutrality = 20% }
      }
      leader = HubertPierlot          // a character (part 3); recruit + promote
      recruit += [PaulHenriSpaak]     // characters recruited at start
      spirits += [WarEconomy]         // mod or game spirits
      spirits -= [game.BEL_neutrality_idea]
      research += [game.infantry_weapons1]
      research -= [game.tech_support]
      diplomacy {
          guarantee += [NED, LUX]
          puppet += [...]
          faction { name = "…"; members = [...] }   // create/join
          opinion { NED += 20 }                     // starting opinion modifiers
      }
      flags += [belgium_rework_active]
      variables { neutrality_points = 10 }
      army { … }                      // §3 army below
      at 1939.1.1 { stability = 55% … }  // later bookmark: same fields
  }
  ```
  Exact keywords and grammar are the builder's (see §7); the semantics are
  fixed: **plain assignment replaces the game's value; `+=` / `-=` on lists
  add/remove items; anything not mentioned is kept from the game's file
  verbatim** (including DLC `if` blocks, `set_variable`, equipment variants,
  `create_equipment_variant`, `set_naval_oob`, and the game's own date blocks).
  Values are typed and checked like everywhere else (states via `State(n)`,
  countries via tags, characters/spirits by name, game objects via `game.`).

- **Army** (inside a country setup):
  ```
  army {
      template Infanterie {
          regiments [[infantry, infantry, infantry], [infantry, infantry, infantry], [artillery_brigade]]
          support [engineer, recon]
      }
      division "1e Infanterie" { template = Infanterie; at = Province(6446); experience = 10%; equipment = 80% }
      airWing at State(6) { equipment = game.fighter_equipment_1; amount = 24 }
  }
  ```
  **The army is replaced as a whole, not patched** (my call: the game's
  divisions are mostly unnamed, so "change division X" has no stable key).
  A setup without `army` keeps the game's army untouched. Studio's army tab
  has **"Edit the army"** which first copies the game's templates, divisions
  and air wings into the setup (one click), after which the mod owns the army.
  Templates and divisions are written to new mod OOB files
  (`history/units/<mod>_BEL_1936.txt`), and the country file's `oob = …` is
  pointed at them (per bookmark). Regiment/support types are checked against
  the game's `common/units` sub-units; at most 5×5 regiments and 5 support
  companies (E-code for over-full templates); a division's `at` must be a land
  province. The navy (`set_naval_oob` / naval OOB files) is left as the game's.

- **State setup** (4b):
  ```
  setup State(6) {
      owner = NED
      controller = NED          // defaults to owner if the owner changed and controller is not given
      cores += [NED]; cores -= [BEL]
      claims += [GER]
      category = city
      manpower = 1200000
      buildings { infrastructure = 4; arms_factory = 2; air_base = 1 }
      provinceBuildings Province(6446) { bunker = 2; naval_base = 3 }
      victoryPoints { Province(6446) = 10 }
      resources { steel = 6 }
      at 1939.1.1 { owner = GER }
  }
  ```
  Same patch semantics. Moving provinces between states and creating states is
  **part 5**, not here.

- **Build output:** for each setup, MARCH reads the game file of that country /
  state from the install (base game path, i.e. ignoring other mods), applies the
  changes on the `PdxNode` tree, and writes the complete file **under the same
  file name** so it overrides the game's: `history/countries/BEL -
  Belgium.txt`, `history/states/6-Flanders.txt`. Untouched nodes keep their
  order; changed values are replaced in place; new keys are appended in the
  place the game's files usually have them (builder's call). The output starts
  with a comment naming the game version it was based on.
- **Checks:**
  - a setup of an existing country/state **needs the game install** (error with
    a clear message when no install is configured — nothing to patch);
  - two setups of the same country/state in one project, or in the project and
    a dependency, is an error naming both places;
  - removing something the game file doesn't have (`spirits -= [X]` when X isn't
    there) is a warning;
  - a state's owner should have a core or the change is flagged as a warning
    only when the state was a core of the previous owner (likely mistake), never
    an error.
- **LSP / VS Code**: completion and hover inside setups like every construct
  (fields, tags, `State(`, characters, spirits, techs); hover on a field shows
  the game's 1936 value ("game: 45%").

**Studio:**

- **Country setup editor** (scene tab, `SceneKind::CountrySetup`), opened from
  the country card ("Edit starting position"), the Hierarchy's Countries list
  (part 2) and any `setup BEL` declaration. Header: flag, name, tag, and a
  **bookmark switcher** (1936 / 1939 / the game's bookmarks). Sections as **tabs**
  (user's choice from the mockup, layout A):
  - **Overview:** capital (map picker), stability, war support, research slots,
    convoys.
  - **Politics:** ruling party, popularity of each ideology as a stacked bar
    with draggable splits (always sums to 100%), elections; **leader** picked
    from the country's characters (part 3) with portrait; advisors recruited
    at start.
  - **Spirits:** chips (part 3 spirit tooltip on hover) + picker of mod and game
    spirits.
  - **Research:** the game's technologies grouped by category with search and
    checkboxes; shows which come from the game and which the mod added/removed.
  - **Diplomacy:** guarantees, puppets, faction, starting opinions — countries
    as named chips with flags and the map picker.
  - **Flags & variables:** list rows; code box for anything else.
  - **Army** tab (below).
  - Every field shows the game's value; a changed field is highlighted with a
    **"Reset to game"** action, which removes that change from the MARCH code.
  - Hovering or clicking anything shows where it is in the MARCH code, as in
    the other editors; edits go through the same document model (undo, save,
    autosave, minimal text edits).
- **Army tab:**
  - **Template designer** looking like the game's: 5 columns × 5 rows of
    regiment slots plus a column of 5 support slots, battalion icons from the
    game; pick a battalion per slot. Live numbers: combat width, battalion
    count, and approximate stats (soft/hard attack, defense, breakthrough,
    organisation, speed, IC cost) from the game's sub-unit and starting-tech
    equipment data — labelled "approximate" (the game also applies techs,
    doctrines and spirits; exact numbers are not a goal).
  - **Divisions:** a list (name, template, location, experience, equipment) and
    on the **Map tab an "Army" layer**: a counter per province with divisions;
    drag a counter to another province to move it; select a division to edit it
    in the Inspector; "+ Place division" then click a province.
  - **Air wings:** a list per state (plane type, amount), states via map picker.
  - Before the mod owns the army: the game's army is shown read-only with the
    "Edit the army" button (§3 army).
- **Map redrawing (4b)** on the Map tab, in a **"Setup" mode**:
  - the state card (part 2) becomes editable: owner, controller, cores, claims,
    category, manpower, buildings, resources, victory points;
  - **owner brush:** pick a country (search or click one of its states), then
    click or drag over states to give them to it; option "also add a core";
  - a multi-select of states edits shared fields at once;
  - changed states get a subtle marker on the map; "Reset to game" per state;
  - the political map, labels and the country cards update live from the
    changes (the map shows the mod's 1936 world, not only the game's).

### Non-goals (part 4)
- Navy editing (fleets, ships, ship designer) — later.
- Creating new countries/tags (tag, colour, names, flag) — later; part 4 edits
  existing countries. (I said earlier "the same `setup` works for a new country";
  that waits for a country construct.)
- Moving provinces between states, new states, drawing provinces, terrain —
  part 5.
- Exact division stats as the game computes them.
- Equipment designer / variants (`create_equipment_variant`) — kept from the
  game, code only.

### Anti-goals (failure even if it "works")
- **Losing the game's content.** A built country/state file must contain
  everything the game's file had except exactly what the mod changed. A setup
  that changes one value must not drop DLC blocks, variables or date blocks.
- **Copying the game into the project.** The project's MARCH code holds only
  the changes (the army after "Edit the army" is the one deliberate exception).
- **Silently stale output:** the build must say which game version a file was
  patched from, and rebuilding after a game update re-patches automatically.
- Editors that quietly rewrite unrelated MARCH text.

## 4. Constraints

- Core crates name no game; HOI4 specifics live in `march-hoi4` and
  `packs/hoi4` (enforced by a check).
- Multi-game: the patch-a-game-file mechanism is generic (pack declares which
  game file a setup patches and how keys map); HOI4 is the only implementation.
- The game's files are read from the install at build time and never copied
  into the repo, tests' fixtures included (fixtures are small hand-written
  files in the same format).
- egui 0.37 / eframe wgpu, both themes (Wartime default, Slate), kittest tests
  and reviewed screenshots, `CARGO_BUILD_JOBS` limited (14 GB RAM).

## 5. Approaches considered

- **A. Changes on top of the game's file (chosen by the user).** Small MARCH
  code, follows game patches, Studio can show game vs mod. Costs a robust
  read–patch–write on the Paradox tree and an install at build time.
- **B. Import the whole country once and own it.** Simple build, but a big
  project file with raw-code islands for what MARCH can't express, and it
  stops following game updates. Used only for the army ("Edit the army"),
  where patching has no stable keys.
- **C. Day-one effects** (changes applied by effects at game start). Avoids
  replacing files, but the country-select screen wouldn't show the changes and
  placing armies is clumsy. Rejected.

## 6. Order of work

1. Language: generic patch mechanism + country setup (no army) + state setup,
   with checks, output, LSP.
2. Studio country setup editor (all tabs except army) — can start on the
   language's construct schemas as soon as they are pinned.
3. Army: language part + template designer + Map "Army" layer.
4. Map "Setup" mode (owner brush, editable state card, live political map).

## 7. Calls made after the builder check (coordinator's, not the user's)

- **Army import is lossless.** Besides templates, divisions and air wings, the
  game's OOB files hold starting production (`instant_effect { add_equipment_production … }`),
  `create_colonial_division_template`, template `division_names_group`, ordered
  division names (`division_name { is_name_ordered = yes; name_order = N }`),
  `force_equipment_variants`, `start_manpower_factor`. The army language models
  ordered names (a division's name is optional → next from the namelist),
  `namesGroup` on templates, `manpower` on divisions and **starting production
  lines** (`production { equipment = …; factories = 3 }`); anything else from
  the imported file (colonial templates, equipment variant forcing) is kept as a
  verbatim Paradox block in the mod's OOB file and shown read-only in Studio.
- **Air wings** use the game's equipment of the all-DLC view (By Blood Alone:
  airframe designs with `version_name`/`creator`); `withDlc` / `requires_dlc`
  rules apply as for sub-units. A mod that must also work without By Blood
  Alone writes the legacy wings inside `withoutDlc "By Blood Alone" { … }`
  (the negative form of `withDlc`).
- **Bookmarks.** The bookmark switcher shows the **combined** value, as the game
  computes it: the 1936 content plus every date block up to the bookmark date.
  A change at 1936 **carries forward**: where a later game date block re-sets
  the same field (BEL's `1939.1.1` re-sets politics and removes 1936 spirits),
  the patch removes that re-set so the mod's value holds, and Studio says so
  ("the game changes this on 1939.1.1 — your value is kept"). `at 1939.1.1 { … }`
  is written as a new date block placed after the game's blocks of that date,
  so it wins; it changes only that bookmark onward. A 1936-only `army` replaces
  the 1936 OOB and also the game's later `set_oob` re-sets (same carry-forward
  rule) unless an `at … { army { … } }` gives a later one.
- **A setup writes only its own country's file.** Diplomacy where BEL is the
  senior side (guarantees, puppets, a faction BEL creates) uses the normal
  effects; links where BEL is the junior side ("BEL joins FRA's faction",
  "BEL is a puppet of NED") are written into BEL's file as scoped effects
  (`FRA = { add_to_faction = BEL }`), which the history file runs at start.
  Factions use whatever mechanism the installed game version uses (faction
  templates in current versions). The one-setup-per-country check stays per
  file.
- **Build variants with other mods** (`[variants]` with `[mods]`): the patched
  file is the one as it stands **after the included mods** (layered lookup:
  base game, then each included mod in order), so a variant built with e.g.
  Kaiserreich patches Kaiserreich's Belgium, not the base game's. The default
  variant patches the base game. If a setup targets a country/state the
  included mod doesn't have, it is an error in that variant.

## 8. Left to the builder

- Exact keywords/grammar (`setup BEL` vs `setup for BEL`, names of fields),
  as long as the semantics in §3 hold and it reads like the rest of MARCH.
- Where new keys are inserted in the patched file.
- How approximate division stats are computed (document the formula).
- How the bookmarks list is found (the game's `common/bookmarks`).
