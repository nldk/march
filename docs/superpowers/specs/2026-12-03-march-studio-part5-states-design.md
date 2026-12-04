# MARCH Studio Part 5 — Editing States (design)

Date: 2026-12-03
Builds on: part 2 (the map, `march-map`'s `MapEdit` model with undo, the Map
tab), part 4 (`setup State(n)`, patch engine, Setup mode's owner brush, the
editable state card, `game_file_layers`), language gaps 2 (`PatchTarget::Holder`/`File`, patches grouped per file).

## 1. Intent and why

The user asked to start part 5 ("redrawing" the map, after part 4's starting
positions). They didn't have a first change in mind; they agreed to the
coordinator's proposal: part 5 is **editing states** — the map change country
mods make most (new borders inside a country: split a state, make a new one
for a city, move provinces between states), plus province terrain. Drawing
provinces (pixels) and new countries come later as their own parts.

They chose **approach A**: state edits are ordinary MARCH code, like part 4's
setups, compiled to changes on top of the game's files.

## 2. Goals, non-goals, anti-goals

### Goals

**Language** (HOI4 pack):
- `setup State(n)` gains `provinces += [Province(a), …]` and
  `provinces -= [Province(b), …]` (moving provinces in and out of a game state).
- A new construct for new states:
  ```
  state Kempen {
      name = "Kempen"                 // localisation STATE_<id>
      provinces = [Province(6446), Province(11506)]
      category = rural
      manpower = 120000
      owner = BEL                     // and everything a `setup State(n)` takes:
      cores += [BEL]                  // controller, claims, buildings,
      buildings { infrastructure = 3 } // victoryPoints, resources, provinceBuildings,
  }                                   // at/withDlc sections
  ```
  A province is in exactly one state: listing it in a new state (or in a
  game state's `+=`) takes it out of where it was; the build checks every
  province ends in one state.
- **Numbers of new states:** contiguous after the game's highest state (and the
  variant mods' states), stable across builds (kept in `march.ids.toml`),
  pinnable with `@id(1082)`. The game needs state numbers without gaps.
- **What moves with a province:** its victory points and its province
  buildings (`6560 = { naval_base = 3 }`) go to the state it now belongs to;
  the state's building positions in `map/buildings.txt` follow the
  province they stand in (lines whose position lies in a moved province get the
  new state's number); a new state gets positions for building types it has
  none for (at its provinces' centres, or copied from a neighbour's lines of
  that type). Airfield and rocket-site positions are part of that file.
- **Province terrain:** `province Province(6446) { terrain = forest }` (or in
  the Inspector) — the province's line in `map/definition.csv`.
- **Checks:** a province in two states or in none (E), a game state left
  without provinces (E: the game needs every number; merge into it instead, or
  keep one province), a new state with no provinces (E), sea/lake provinces in
  a state (E), provinces of one state not touching (W: legal in the game but
  usually a mistake), a state number taken (E), unknown terrain (E).

**Build output:**
- Game states changed → their history files patched (part 4 engine),
  `provinces = { … }` included.
- New states → new `history/states/<id>-<name>.txt` files (whole new files —
  nobody else has them) and `STATE_<id>` localisation.
- `map/buildings.txt` and `map/definition.csv` → written whole (the game
  reads only one of each), from the game's (after variant mods) with the
  changes applied; the file header names the game version it came from.

**Studio:**
- The Map tab gets a third mode next to Setup and Army: **▦ States** (one
  mode at a time, as now).
  ```
  [ ✎ Setup | ⚔ Army | ▦ States ]
  ┌ States ────────────────────────────────────────┐
  │ Painting into: [ Flanders (6) ▾ ]  [+ New state]│
  │ Click or drag provinces to move them here.      │
  │ Alt+click picks a state · Esc stops             │
  └─────────────────────────────────────────────────┘
  ```
  The map shows province borders in this mode; the state being painted is
  highlighted; a drag moves the provinces under it, one undo step, written as
  code at once (like part 4's owner brush).
- **New state:** from the card, or **Shift+click** provinces then **New state
  from 3 provinces**; it asks a name, then the Inspector's state card (part 4,
  editable) shows the new state.
- **Merge into…** (move every province of a state into another) is offered
  when the emptied state is a mod's new state (then removed); for a game state
  the card explains why it can't be emptied.
- **Province card:** terrain as a dropdown.
- The Hierarchy's States list shows new states (marked new) and changed ones.

**Also:** LSP completion/hover, contracts, guide (Studio and language tour),
CHANGELOG, examples, real-install tests (one moved province round-trips: the
game's files differ only where expected).

### Non-goals
- Drawing provinces (pixels), new provinces, rivers, heightmap — a later part.
- New countries (tag, colour, names, flag) — its own part, possibly next.
- Strategic regions, supply nodes, railways, adjacencies (they are by province
  and stay valid when states change).
- Removing a game state or renumbering the game's states.

### Anti-goals
- A build that the game loads with state errors (gaps, empty states, a
  province in two states, buildings without positions) — the checks must
  catch it first.
- Losing anything from a patched game file (part 4's guarantee).
- Moving a province silently dropping its victory points or buildings.

## 3. Approaches

- **A — MARCH code compiled to changes on the game's files (chosen by the
  user).** One language, checked, readable, compatible with other mods where
  the game allows it.
- B — Studio writing the game's map files directly: quicker, but no code to
  read or check, and whole copied state files that clash with other mods.
- C — a separate map data file (`map.toml`) converted by the build: a second
  way of working beside MARCH, invisible to checks and the editor.

## 4. Constraints

- Core crates name no game; everything HOI4 lives in `packs/hoi4` and
  `march-hoi4`; generic pieces (`MapEdit`, map rendering, Studio modes) stay
  game-agnostic.
- Game files are read from the install (layered for variants), never copied
  into the repo.
- `map/buildings.txt` and `map/definition.csv` can only be replaced whole: two
  mods changing them clash. Said in the guide; the build writes them only
  when the project changes something they hold.
- Same build/test discipline as parts 1–4 (CARGO_BUILD_JOBS=3, both themes'
  screenshots looked at, real-install ignored tests).

## 5. Calls made after the builder check (coordinator's, not the user's)

- **State numbers are always gap-free and follow the mod's list.** A new
  state's number is the build's highest game state (after that variant's mods)
  plus its place in the mod's ordered list of new states, kept in
  `march.ids.toml` (its own list, not the never-reused event counter). Removing
  a new state moves the later ones down; a game update that adds states moves
  them all up. Code refers to new states by name, so nothing in the mod has to
  change; the build warns (W) when a number differs from the last build's,
  because saves made before don't match. No `@id` pins for states (they could
  leave a gap). Each variant numbers its own build this way.
- **New states can be used everywhere a state can**: `capital = Kempen`,
  `State` arguments of effects and triggers, decision targets, comparisons,
  `setup Kempen { … }` is not needed (the `state` declaration holds its setup).
  The `State` type takes the mod's `state` declarations by name; the number
  reaches the output at build time. This is part of part 5.
- **"New state from N provinces" copies** owner, controller, cores, category
  and infrastructure from the state that gave it most of its provinces.
  Manpower, resources and factories stay in the old states (only victory
  points and province buildings move with provinces); the new state's card
  then shows them for editing.
- **Lakes**: lake provinces may be in states (the game has 118); only sea
  provinces in a state are an error. Lakes can be moved with the brush like
  land.
- **Building positions** apply to every changed state, not just new ones: a
  state that loses the province holding its only position of a type (air base,
  radar, fuel silo…) gets one generated in a province it keeps.

## 6. Left to the builder

- Exact names (`state` vs another keyword if it clashes; the mode's icon).
- How building positions for a new state are generated, within §2.
- How the States mode draws province borders and the painted state.
- The order of the work and how it splits into tracks.
