# Part 4 Track B — Country and State Setup Language

> **For agentic workers:** REQUIRED SUB-SKILL: superpowers:executing-plans. Steps use checkbox (`- [ ]`) syntax.

**Goal:** `setup BEL { … }` and `setup State(6) { … }` in MARCH, written as changes on top of the game's own history files (`history/countries/BEL - Belgium.txt`, `history/states/6-Belgium.txt`), with HOI4 `StartData`, checks, LSP and docs.

**Spec:** `docs/superpowers/specs/2026-12-02-march-studio-part4-setup-design.md` (§2 DLC rules and §7 calls binding).
**Parent plan:** `docs/superpowers/plans/2026-12-02-march-studio-part4.md` (Track B, Review Focus 1, 3, 5).

## Constraints
- Core crates name no game (`core_is_game_agnostic`); HOI4 only in `march-hoi4` and `packs/hoi4`.
- Game files are read from the install, never copied; fixtures are small hand-written files.
- `CARGO_BUILD_JOBS=3` for every cargo command.
- Army lowering is Track C's: the setup declares `child army one`, the setup hook leaves `army` children to Track C's code.

## Grammar decisions (pinned in the `feat(part 4 B pin)` commit)

| Need | Decision | Why |
|---|---|---|
| `setup State(6)`, `provinceBuildings Province(6446)` | parser: a PascalCase declaration name directly followed by `(` is an object name `DeclName::Object(call)` (lowercase stays a header clause, `focus requires (X)`) | reads like the spec; the parser still never consults schemas |
| `at 1939.1.1`, `lastElection = 1932.11.27` | lexer: date literal (three dot-separated digit runs) → `ExprKind::Date`, type `Date`; month/day checked (E0613) | dates are everywhere in history files |
| one keyword `setup` for countries and states | schema overloading: several constructs may share a keyword when each is `name object T` with a different `T`; a declaration takes the one of its name's type | `setup BEL` / `setup State(6)` as the user asked |
| `name object Country` / `State` / `Province` / `Date` | `name object` takes enums (as before), scope types and `Date`; the game id (`BEL`, `6`, `1939.1.1`) is the generated id | no new name kind needed |
| `+=` / `-=`, no required fields | `body: patch`: `f = v` sets, `f += [..]`/`f -= [..]` on `List` fields → `IrBlock::Entries` under the field name; no defaults, nothing required | patch semantics: unset = the game's value |
| `popularity { democratic = 60% }`, `opinion { NED += 20 }`, `victoryPoints { Province(6446) = 10 }` | `block x: map K -> V` (and `body: map K -> V`) → `IrBlock::Entries(Vec<IrEntry{key, op, value}>)` | generic key/value blocks |
| `at`, `withDlc`, `withoutDlc` | `section kw: T`: a nested `kw <name> { … }` with the same entries as its construct → child `IrDecl { construct: kw, generated_id: name }` | one schema serves the 1936 setup, bookmarks and DLC branches |
| duplicates | E0612: a second top-level `body: patch` declaration for the same object (project or library), labelled at the first | one file per object |

Field names: see `packs/hoi4/lib/setup.march` (country: capital, stability, warSupport, researchSlots, convoys, leader, recruit, spirits, research, flags, variables, politics{ruling, lastElection, electionFrequency, electionsAllowed, popularity}, diplomacy{guarantee, puppet, overlord, autonomy, joinFaction, opinion, faction{template, name, members}}, army; state: owner, controller, cores, claims, category, manpower, buildings, victoryPoints, resources, provinceBuildings).

## Lowering design
- Hook `setup` → `LoweringOutput::patches: Vec<FilePatch { target: PatchTarget::Country(tag)|State(id), steps: Vec<PatchStep { within, op, carry, carry_from, span }> }>` (march-ir, generic) plus normal files (opinion modifiers, faction name localisation).
- Codegen passes patches through (`CodegenOutput::patches`), the driver into `CompileResult::patches`; `march-build` applies them: `StartData::country_file`/`state_file` → `game_file_layers(install, variant mods, rel)` → `read_script_verbatim` → `apply` per step on the block at `within` (state: `["state","history"]` for history fields, `["state"]` for manpower/category/resources) → `drop_later_resets` for `carry` paths → write under the same path with a first line `# Patched by MARCH from Hearts of Iron IV <version> …` (the version string comes from the pack; the core writes "the game").
- Country mapping: capital → `capital`; stability → `set_stability`; warSupport → `set_war_support`; researchSlots → `set_research_slots`; convoys → `set_convoys`; politics → `set_politics.{ruling_party,last_election,election_frequency,elections_allowed}`, popularity → `set_popularities` (Set of the whole block); spirits ± → `add_ideas`; research ± → `set_technology` (`tech = 1`); recruit → `recruit_character`; leader → `recruit_character` + `promote_character`; flags → `set_country_flag`; variables → `set_variable = { x = v }`; guarantee → `give_guarantee`; puppet → `set_autonomy`; overlord / joinFaction → `<other> = { … }` (Raw); faction → `create_faction_from_template = { template name }` + `add_to_faction`; opinion → `add_opinion_modifier` with a generated static modifier file `common/opinion_modifiers/<mod>_setup_opinions.txt`.
- `withDlc "X" { … }` → Raw `if = { limit = { has_dlc = "X" } … }` (withoutDlc: `NOT`); `at D { … }` → `AppendDateBlock`.
- Carry-forward: every top-level Set carries its path (ruling party past BEL's 1939 `set_politics`).
- State: owner Set + controller defaulting to owner (`controller` Set when owner changes and no controller given); cores ± → `add_core_of`; claims ± → `add_claim_by`.

## Checks
- No install configured and patches exist → **E0909** at the setup ("a setup changes the game's own file … needs the game install"); no panic (`setup_without_install_is_an_error`).
- Target file missing (in install or variant mods) → **E0910**.
- `-=` of something the file lacks → **W0904** (from Track A's `PatchNote`s on `RemoveItem`).
- State owner change where the new owner has no core and the state was a core of the previous owner → **W0905** (generic, via `StartData::read_state` before/after).
- `requires_dlc = [...]` in `[mod]` (march-project), documented; used by Track C.

## HOI4 StartData (`march-hoi4/src/start.rs`)
- `dlcs()` from `dlc_metadata/dlc_info/*.txt` (`dlcs = { dlcNNN = { name = "…" } }`) — the full list, owned or not.
- `bookmarks()` from `common/bookmarks/*.txt` (`bookmarks = { bookmark = { name date } }`), sorted by date, unique.
- `country_file(tag)`: `history/countries/<TAG> - *.txt`; `state_file(id)`: `history/states/<id>-*.txt`.
- `read_country` / `read_state`: `view(nodes, at, &Hoi4Cond(dlc))` then read keys.
- `Hoi4Cond`: `has_dlc` (also inside `NOT`/`OR`/`AND`, `not`, any case) is a DLC branch; `takes` evaluates with the `DlcSet`.
- GameData objects for the new enums (`PartyIdeology`, `Idea`, `Technology`, `Character`, `StateCategory`, `Building`, `Resource`, `FactionTemplate`, `AutonomyLevel`, `Dlc`).

## Tasks
- [x] Task 1 (pin): grammar, schema DSL, IR, `setup.march`, enums, hook stub, checker tests (`crates/march-hoi4/tests/setup.rs`). Commit `feat(part 4 B pin): …`.
- [x] Task 2: merge main (Track A); HOI4 StartData + CondEval + game enums; tests on fixtures.
- [x] Task 3: setup hook → FilePatch; tests on PatchOps.
- [x] Task 4: build apply step (patches → files), E0909/E0910/W0904/W0905, version header; tests `change_carries_past_game_reset`, `setup_without_install_is_an_error`, `state_owner_change_output`, ignored `bel_one_change_round_trip`.
- [x] Task 5: `requires_dlc` in mod.toml (landed with track C; reused).
- [x] Task 6: LSP completion/hover inside setups incl. "game: <value>".
- [x] Task 7: docs (contracts 01/02/03/04, guide "Starting positions"), CHANGELOG, examples valid/invalid.
- [x] Task 8: fmt, clippy, full tests; report.
