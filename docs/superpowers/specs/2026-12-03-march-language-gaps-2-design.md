# MARCH Language Gaps 2 — Design (technologies, ideologies, on_actions, opinion modifiers)

Date: 2026-12-03
Builds on: the HOI4 pack's construct system (`packs/hoi4/lib/*.march`, Rust
hooks in `march-hoi4`), part 3's language gaps (pattern: construct + checks +
lowering + LSP + docs/examples), and part 4's patch engine (`march_pdx::patch`,
`FilePatch` lowering output, `game_file_layers`) for changing the game's files.

## 1. Intent and why

The user listed what MARCH still can't express ("technologies, ideologies,
on_actions, opinion modifiers") and asked to close those gaps, so a country
rework doesn't fall back to `paradox { }` blocks for them. For technologies
and ideologies the user wants **both**: adding new ones and changing the
game's existing ones.

## 2. Goals, non-goals, anti-goals

### Goals

**Technologies**
- New technologies, written in the mod's own `common/technologies/<mod>_technologies.txt`:
  ```
  technology BelgianRifle {
      name = "Belgian Rifle"; desc = "…"
      folder = infantry_folder
      at (x = 2, y = 1938)          // the folder grid; y may be a year as the game's @1936 constants
      cost = 1.5                    // research_cost
      year = 1938                   // start_year
      after [infantry_weapons1] // writes `path = { leads_to_tech = … }` on the predecessor(s)
      categories [infantry_tech]
      modifiers { … }               // the game's technology modifiers
      enables [infantry_equipment_2]   // enable_equipments
      enablesUnits [...]            // enable_subunits
      allowed (originalTag == BEL)  // allow / allow_branch
      aiWillDo { factor = 1 }
      xor [other_tech]
  }
  ```
  The research screen draws a tech placed in an existing folder (tab) and its
  connecting lines from the tech's own `folder`/`position`/`path` — no
  interface file changes. Icons: `icons/technologies/<name>.png` → the
  game's tech sprite naming (`GFX_<tech>_medium`), through the asset build.
  `after` on a game technology adds a `path` to that game tech, which is a
  change to a game file (patch, below).
- Changes to the game's technologies: `extend technology infantry_weapons1 { cost = 0.8; modifiers { … } }`
  with part 4's patch semantics (assignment replaces, `+=`/`-=` on lists,
  everything else kept), written as the patched game file under its own
  name (`common/technologies/infantry.txt`).
- Checks: folder exists (game's or none), position inside the folder grid and
  not on top of another tech in that folder (warning), predecessors exist, no
  cycles in `after`, modifier names/units, equipment/sub-units exist.

**Ideologies**
- New ideologies and sub-ideologies:
  ```
  ideology Monarchism {
      name = "Monarchism"; colour = rgb(130, 60, 160)
      subIdeologies {
          absoluteMonarchy { name = "Absolute Monarchy" }
          constitutionalMonarchy { name = "Constitutional Monarchy"; canBeRandomlySelected = false }
      }
      rules { canCreateFactions = true; canPuppet = true; … }   // the game's ideology rules
      modifiers { … }                 // modifiers for countries ruled by it
      factionModifiers { … }
      aiWillDo …
  }
  ```
  Icons (`icons/ideologies/`) and localisation (`<id>`, `<id>_noun`,
  `<id>_desc`, party names) are generated. Because the game keeps all
  ideologies in one file (`common/ideologies/00_ideologies.txt`), a new
  ideology is written by **patching that file** (add a top-level entry), not
  a separate file.
- Changes: `extend ideology democratic { subIdeology rexism { … }; rules { … } }`
  — same patch semantics.
- Ideology names become usable everywhere MARCH takes an ideology
  (`politics { ruling = monarchism }` in part 4's setup, `hasGovernment`, …).
- Checks: colour present, sub-ideology names unique across all ideologies,
  rules are the game's rule names.

**on_actions**
- `on <event> { … }` blocks, e.g. `on startup { … }`, `on warDeclared { … }`,
  `on capitulation { … }`, with the game's on_action list from game data
  (generated layer + overlay), each typed with the scopes the game gives it
  (`this`/`root`, `from` → named parameters like `attacker`, `defender`,
  `winner`). Written to the mod's own `common/on_actions/<mod>_on_actions.txt`
  (the game merges on_actions files; MARCH already writes this file for
  variable defaults — merge into it).
- Effects and random events (`randomEvents { 50 = BelgiumEvent.1 }`) both.
- Checks: unknown on_action, scope misuse.

**Opinion modifiers**
- `opinionModifier Rivalry { value = -20; decay = 1; months = 12; trade = false; min = -50; max = 0 }`
  written to `common/opinion_modifiers/<mod>_opinion_modifiers.txt`, with
  localisation.
- Usable in effects/triggers (`addOpinionModifier(target: FRA, modifier: Rivalry)`,
  `hasOpinionModifier`, part 4's `diplomacy { opinion { … } }`), and the game's
  own opinion modifiers by their game names.

**For all four:** LSP completion/hover, contracts, the language tour, CHANGELOG,
valid and invalid examples, checks with clear E/W codes; Studio's Inspector
shows the new constructs through its generic field editing (no new visual
editors).

### Non-goals
- A visual tech tree editor or ideology editor in Studio (a later Studio part).
- New research **folders** (tabs) — they need interface (`.gui`) work; later.
- Ideology-specific interface art beyond icons (party portraits, screens).
- Converting existing Paradox script (that is `march import`, designed next).

### Anti-goals
- Replacing whole game files when a change would do (breaks other mods).
- Losing anything from a patched game file (part 4's guarantee applies).
- A new tech that compiles but doesn't show up in the research screen without
  the user being told why (position/folder checks must catch it).

## 3. Approaches

- **Chosen: new content in the mod's own files; changes to game content via
  part 4's patch engine.** Ideologies are the exception for "new" too, because
  the game reads them from one file.
- Replacing whole game files: simpler, but clashes with every other mod
  touching the same file and stops following game patches. Rejected.
- Redefining a game object by name in a mod file: the game doesn't support it
  for technologies/ideologies (duplicates). Rejected.

## 4. Constraints

- Core crates name no game; all of this lives in `packs/hoi4` and `march-hoi4`
  (plus generic additions to the construct system if needed).
- Game files are read at build time from the install (layered for variants),
  never copied into the repo.
- Same build/test discipline as parts 1–4.

## 5. Calls made after the builder check (coordinator's, not the user's)

- **No `game.` namespace.** Game objects are referred to by their bare game
  names, as part 4 built it (`research += [tech_recon]`); `extend technology
  infantry_weapons1 { … }`. Mod and game names resolve through the existing
  enum/`declared` mechanism.
- **New technologies must hang off a visible technology.** The research
  screen only shows a tech reached through another tech's `leads_to_tech`, or
  one with its own `<tech>_tree` grid box in the interface file. So `after`
  must reach (directly or through other new techs) a technology that is shown
  in that folder; otherwise error, unless the tech says `hidden = true`
  (unlocked by effects, never on the research screen — allowed, and said so in
  hover). Free-standing new chains come with new research tabs (interface
  work, later).
- **The full technology format**, so a game tech can be rebuilt in MARCH:
  modifiers, **unit-stat blocks** (`stats for category_light_infantry {
  softAttack = 5% }`, `stats for infantry { … }` — sub-units, unit
  categories and stat names from game data), `enablesEquipmentModules`,
  `enablesBuildings`, `onResearchComplete { effect }`, `dependencies`, and
  `after` with a cost factor (`after [x (cost = 0.5)]` → `research_cost_coeff`).
  Doctrines (a separate system in the current game) are not covered.
- **`extend` merges key by key** (part 4's patch semantics): `modifiers { x = 5% }`
  sets `x` and leaves the tech's other modifiers and stat blocks alone;
  `modifiers -= [x]` removes one; the pack knows which keys of a tech are
  modifiers.
- **Where new ideologies go is settled by an in-game test first.** If the game
  merges a second `common/ideologies/<mod>_ideologies.txt` (expected for this
  kind of database), new ideologies go in the mod's own file and only
  `extend ideology` patches `00_ideologies.txt`; if it doesn't, both patch the
  game's file. The plan starts with a tiny test mod the user launches once
  (Studio's "Read game log" / `march log` confirms it).
- **Keys of new ideologies, sub-ideologies, technologies and opinion
  modifiers** follow the MARCH convention for everything a mod defines: a
  generated, prefixed id (no clashes with other mods), pinned with
  `@id("monarchism")` when the user wants an exact key. Localisation keys,
  party names and sprite names derive from that id; the `Ideology` and
  `PartyIdeology` enums gain the new values.

## 6. Left to the builder

- Exact field names beyond those above (follow the game's keys in camelCase,
  like the existing constructs).
- How `at (x, y)` maps year values to the game's `@1936`-style constants
  (read the folder's constants from the game file).
- The list of on_actions and their scopes (from the game's
  `common/on_actions/` documentation and vanilla usage; overlay data).
