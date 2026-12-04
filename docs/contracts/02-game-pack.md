# Contract 2 — Game Pack Format

Status: **draft for review** (Phase 0). Normative for tracks B, C, D.
Code: `crates/march-gamepack` (data types, `GamePack`, `LoweringHook`),
`crates/march-hoi4` (HOI4 implementation), `packs/hoi4/` (HOI4 data and
MARCH code).

Spec: §7 (mixed architecture), §7.1–7.3.

## 1. What a game pack is

Everything game-specific lives in a game pack. A pack has three parts:

| Part | Where | Contains |
|---|---|---|
| **Data** | `packs/<id>/data/` + the generated layer | scopes, effects, triggers, properties (operator syntax), scope links, iterators, enums |
| **MARCH code** | `packs/<id>/lib/*.march` | `construct` declarations (`event`, `focusTree`, `focus`, `option`, …) and helper functions they lower with |
| **Rust** | `crates/march-<id>` | a `GamePack` impl: hooks for hard lowering (focus layout), descriptor writing, mod folder location |

The pack is selected by `game = "<id>"` in `mod.toml`. Adding a game = adding
these three parts; the core does not change (spec anti-goal).

## 2. Folder layout

```
packs/hoi4/
├── pack.toml               pack manifest
├── data/
│   └── overlay/*.toml      hand-written, typed data (committed)
└── lib/*.march             construct declarations (track D)
```

`pack.toml`:

```toml
id = "hoi4"
name = "Hearts of Iron IV"
game_versions = ">=1.16"              # versions the overlay was written for
steam_folder = "Hearts of Iron IV"    # under steamapps/common
steam_app_id = 394360                 # workshop: steamapps/workshop/content/<id>
default_game_version = "1.20.*"       # `march new` without an installed game
effects_doc = "documentation/effects_documentation.md"
triggers_doc = "documentation/triggers_documentation.md"
variables_doc = "documentation/dynamic_variables_documentation.md"   # optional (§4.7)

[mod_dir]                             # relative to the user's home folder; a leading
                                      # `Documents/` is the Documents folder (see below)
linux = ".local/share/Paradox Interactive/Hearts of Iron IV/mod"
windows = "Documents/Paradox Interactive/Hearts of Iron IV/mod"
macos = "Documents/Paradox Interactive/Hearts of Iron IV/mod"

[comptime_lists]                      # §5: MARCH list name -> GameData kind
states = "State"
countries = "Country"

[startup]                             # optional: GamePack::startup_effects (§6)
path = "common/on_actions/{mod_id}_on_actions.txt"
blocks = ["on_actions", "on_startup", "effect"]

[ideologies]                          # optional: where a new `ideology` goes (§7)
own_file = false                      # false: added to the game's 00_ideologies.txt
                                      # by a patch; true: <mod_id>_ideologies.txt
```

`pack.toml` is the single source of truth for these values: `march-hoi4`
reads it (`PackManifest`, unknown keys are errors) for the mod folder, the
Steam folder and app id, the documentation paths, the comptime lists and the
default `game_version` for new projects.

`[mod_dir]` paths resolve with `march_gamepack::platform::resolve_user_path`:
a leading `Documents/` means the user's Documents folder (Windows: the
Documents known folder, which follows redirection such as OneDrive, as the
game does; elsewhere `~/Documents`), anything else is relative to the home
folder (Windows: `%USERPROFILE%`, never an MSYS `HOME`).

## 3. Two data layers

**Generated layer.** HOI4 ships `documentation/effects_documentation.md` and
`triggers_documentation.md` with every effect and trigger and the scopes it
supports. Format (as of 1.20):

```
## add_political_power

* Supported Scopes: COUNTRY
* Supported Targets: none

```
add political power to country
```
```

`march pack sync [--game <id>] [--game-dir <folder>]` parses these from the
**installed** game into
`<user cache>/march/packs/hoi4/<game version>/generated.toml` (same TOML format
as the overlay, with `params = [{ name = "value", ty = "raw" }]`). It is
regenerated when the installed game version changes and is **never committed
or shipped** (Paradox's content, spec §7.3).

Library API (`march-hoi4`): `sync_generated(install, cache) -> Result<PathBuf, PackError>`
(also `Hoi4Pack::sync_generated`), `default_cache_dir()` (`$XDG_CACHE_HOME` or
`~/.cache` on Linux, `~/Library/Caches` on macOS, `%LOCALAPPDATA%` on Windows,
plus `march/packs/hoi4`), and `Hoi4Pack::load(root, Some(generated))` to merge
it under the overlay. The version folder is `rawVersion` from
`launcher-settings.json` with characters outside `[A-Za-z0-9._-]` replaced by
`_`; an existing file for that version is reused when its header carries the
current layer format line (`# march generated layer format: 3 (effects,
triggers, values, modifiers)`); a file written by an older MARCH is
regenerated.

**Modifiers** (`modifiers_doc`, HOI4 `modifiers_documentation.md`,
optional): every `## name` entry with a `* Number with N decimal places`
or `* Boolean` line becomes a `[[modifier]]` (§4.8) with `categories` from
`* **Categories**:` and `description` from `* **Description**:`. Templates
(`##  <span …></span>production_speed_<Building>_factor`) are expanded over
their `* **Modified types**:` list; a plain entry of the same name wins.
`march_name` is camelCase with a trailing `_factor` dropped unless a
modifier without it exists (`stability_factor` → `stability`,
`conscription_factor` → `conscriptionFactor`); `_factor` modifiers get
`unit = "percent"`, `Boolean` ones `ty = "bool"`, the rest no type
(`Fixed`). `march_hoi4::parse_modifiers(md, &mut data)`.

**Game values** (`variables_doc`, HOI4 `dynamic_variables_documentation.md`,
optional: a game without it syncs without values): every `### name` entry
followed by a `* description:` line, under a `## Dynamic variables for scope
<scope>` heading, becomes a `[[value]]` (§4.7) with `scopes = [<Scope>]`
(PascalCase as above, a `[[scope]]` entry added when new; `global` →
`scopes = []`); a name under several scopes is one entry with all of them.
The description is the entry text without the `* description:` marker, the
`![MD]` marker, fences and the `* (Auto generated …)` line (`### Example`
headings inside an entry are part of it). `ty` is left unset.
`march_hoi4::parse_values(md, &mut data)`.

**In the build tool** (game-agnostic, through `GamePack::generated_layer()`,
§6): the pack cache folder is `<march cache>/packs/<pack id>`, where
`<march cache>` is `$MARCH_CACHE_DIR`, else the OS user cache folder +
`march` (so HOI4's is `default_cache_dir()`). `march pack sync` calls
`GeneratedLayer::sync` for the game at `--game-dir` / `$MARCH_GAME_DIR` / the
detected install; the pack defaults to the current project's `mod.game`, else
the first compiled-in pack. Every command that opens a project (`build`,
`check`, `install`, `watch`, `loc`) loads the pack, finds the game install,
and when `GeneratedLayer::cached_path` exists reloads the pack with
`load_with(path)`; otherwise it runs on overlay data only and prints one line
`note: the installed game's data (version …) is not cached; … run `march pack
sync``. Without an install there is no note (degraded mode, spec §7.3).

Parsing rules: an entry is a `## name` heading (outside code fences) whose
section has a `* Supported Scopes:` line (other headings, e.g. the table of
contents, are skipped). Scopes `any` or empty → `scopes = []`. Each game scope
gets a `[[scope]]` entry named in PascalCase (`INDUSTRIAL_ORG` →
`IndustrialOrg`); overlay scope names follow the same rule. The description is
the section text without fences and `###` markers. The first entry with a
name wins.

**Overlay layer.** Hand-written TOML in `packs/<id>/data/overlay/` adds what
the docs lack: parameter types and units, `accepts_variable`, properties
(operator syntax), links, iterators, enums. Our own work, committed and
shipped.

Merging: `generated.overlay(overlay)` — an overlay entry replaces the
generated entry with the same key; everything else is kept.

| Situation | What MARCH knows |
|---|---|
| Game installed | everything: overlay entries fully typed, other effects/triggers callable with untyped (`raw`) arguments (below) |
| No game installed (CI, library authors) | overlay entries only; unknown effects are E0201 unless inside `paradox { }` (spec §7.3 degraded mode) |

**Untyped calls.** A call whose parameters are all `raw` (every generated
entry) does not bind arguments to parameters: no argument → `x = yes`;
one positional argument → `x = <value>`; named arguments → `x = { name =
value … }` (in source order); a `paradox { … }` argument → `x = { … }`
(its text, interpolated). A single identifier that names nothing in MARCH
(no local, item, tag, enum value or scope member) is written as it is,
with no E0201; any other expression is checked and written like a typed
argument (runtime variables allowed). A positional argument together with
other arguments is E0307.

## 4. Data file format

Every `*.toml` file in a data folder is loaded in file-name order and merged
(later files win). Unknown keys are errors.

### 4.1 `[[scope]]` — key: `name`
```toml
[[scope]]
name = "Country"        # MARCH type
game_name = "COUNTRY"   # as written in the game docs
bare_literal = true     # optional: objects are named by a bare identifier (`BEL`)
list = "countries"      # optional: compile-time list of all objects (also GamePack::comptime_lists)
equals_trigger = "tag"  # optional: trigger checking "this scope is X" (scope `==`, below)
every_effect = "every_country"  # optional: effect over every object of this type, from any scope
reference_only = true   # optional: objects are values only, never entered as a scope (HOI4 `Province`)
```

`reference_only`: an object of this type is passed to parameters typed
`{ scope = "<name>" }` (written as its id) but is no scope the game can
enter: a member, method or effect on it (`Province(5).x`, also an effect
valid in any scope) is E0301 ("a Province is a value, not a scope the game
can enter"). Its compile-time props are readable.

`every_effect` sets `extend` variables with a non-zero default when a game
starts (contract 1 §9.2, `GamePack::startup_effects` §6).

Every scope type `T` can name an object with `T(id)` (`State(6)`). With game
data, unknown ids are E0201; without (degraded mode) they are accepted with
W0301, and bare identifiers that look like tags (`BEL`: upper-case letters and
digits) are taken as objects of the first `bare_literal` scope. A game object's
prop `march_name` predeclares a bare name for it (`Brabant`). In compile-time
code, object props are readable (`state.owner`, `state.name`, `state.id`).
Their types: `name` is a `String`; `id` is an `Int` when it is a number
(states, provinces) and a `String` otherwise (tags); a prop value that is
the id of another object becomes that object (a tag always; a number only
when the prop is named after that scope type, so `province.state` is a
State but `state.manpower` stays a number); other numbers are `Int` or
`Fixed`, `yes`/`no` are `Bool`, anything else an `Ident`.

### 4.2 `[[effect]]` / `[[trigger]]` — key: `game_name`
```toml
[[effect]]
game_name = "add_building_construction"
march_name = "addBuildingConstruction"   # optional, default camelCase(game_name)
scopes = ["State"]                       # empty = any scope
description = "Add building levels to a state."
params = [
    { name = "type", ty = "ident" },
    { name = "level", ty = "int", accepts_variable = true },
    { name = "instant_build", ty = "bool", optional = true },
]
```

- A single parameter named `value` means the effect is written
  `game_name = <value>`; otherwise `game_name = { name = value … }`.
- `ty`: `"int"`, `"fixed"`, `"bool"`, `"ident"`, `"string"`, `"raw"`,
  `{ scope = "State" }`, `{ enum = "Ideology" }`, `{ ref = "Event" }`.
- `{ ref = "Kind" }`: a reference of that kind, written as its game-side name
  (generated ID or `extern` name). Kinds are a construct's `defines` kind
  (`Event`, `Focus`) or pack-defined kinds used only in data (HOI4: `Flag`,
  `Idea`), which `extern` can declare: `extern flag x` / `extern event x`
  name the kind with its first letter in lower case (`flag` → `Flag`,
  `event` → `Event`).
- `march_name` (parameter): the argument name in MARCH when it differs from
  the game key, e.g. `{ name = "days", march_name = "delay", … }` makes
  `fire(e, delay: 3 days)` write `days = 3`. Default: `name`.
- `unit`: `"percent"` or `"days"` (MARCH checks units, contract 1 §5.2).
- `accepts_variable`: whether a runtime value (`var:x`) may be passed
  (contract 1 §5.3, E0401 otherwise). Default `false`.
- `optional`: may be omitted. Default `false`.
- `ref_match` (on a `{ ref = … }` parameter; default empty): **overloads**.
  Several effects (or triggers) may share one `march_name`; when a
  parameter carries `ref_match`, the call is resolved by the referenced
  declaration: an entry is a candidate when every `ref_match` key equals
  what the reference knows — `scope` = its `for` scope type, any other key
  = one of its `Bool` fields as `"yes"`/`"no"` (schema default when not
  written). Keys the reference does not know (an `extern` without `: Type`
  knows nothing; `extern event X: State` knows `scope`, `extern event X:
  news` knows `news = yes`) match anything.
  The first candidate in file order whose `scopes` fit the call's scope
  wins; candidates but none fits → E0301 naming the effect and its
  scopes; no candidate → E0302. Values of the reference are read before
  the declaration is checked (literal fields, or constants).

```toml
[[effect]]
game_name = "news_event"
march_name = "fire"
scopes = ["Country"]
params = [
    { name = "id", ty = { ref = "Event" }, ref_match = { scope = "Country", news = "yes" } },
    { name = "days", march_name = "delay", ty = "int", unit = "days", optional = true },
]
```

In MARCH an effect is called as a method: `addBuildingConstruction(type: …, level: 2)`
or `capital.addBuildingConstruction(…)`.

### 4.3 `[[property]]` — key: (`scope`, `name`)
Operator syntax over effects and triggers.
```toml
[[property]]
name = "stability"          # MARCH name: `stability += 5%`, `stability < 30%`
scope = "Country"
effect = "add_stability"    # used by += -= =
trigger = "has_stability"   # used by comparisons / bool / ==
kinds = ["add_assign", "compare"]
unit = "percent"

[[property]]
name = "civilianFactories"
scope = "State"
effect = "add_building_construction"
kinds = ["add_assign"]
value_param = "level"                                   # value goes here
fixed = { type = "industrial_complex", instant_build = "yes" }   # written as-is
```

| `kinds` entry | MARCH | Paradox |
|---|---|---|
| `add_assign` | `p += v` / `p -= v` | `effect = v` / `effect = -v` |
| `assign` | `p = v` | `effect = v` |
| `compare` | `p < v` (`<= > >= == !=`) | `trigger < v`; `p == v` → `NOT = { trigger < v } NOT = { trigger > v }`, `p != v` → `OR = { trigger < v trigger > v }` (game value triggers never use `=`, which does not mean "equal"); other operators the game does not accept are rewritten (below) |
| `bool_property` | `p` / `!p` | `trigger = yes` / `NOT = { trigger = yes }` |
| `equals` | `p == v` / `p != v` | `trigger = v` / `NOT = { trigger = v }` |

`add_only = true` (default `false`): the game value cannot be lowered with the
effect (building levels added with `add_building_construction`). `p -= v` is
error E0306, and so is `p += v` with a negative constant `v`.

`value = "…"` (optional): the game value (§4.7) holding the property's
current value, written as it is where the game reads a variable
(`"stability"`, `"building_level@dockyard"`). It makes the property readable
in arithmetic and in comparisons its trigger cannot do (contract 1 §5.3); a
numeric property without it is E0309 there.

**Comparison operators.** Each pack declares which operators its game accepts
(`GamePack::compare_ops`). HOI4 script only uses `<`, `>` and `=` (checked
against the 1.20 game files), so code generation rewrites with
`march_pdx::lower_compare`: `>=` → `NOT = { x < v }`, `<=` → `NOT = { x > v }`,
`!=` → `NOT = { x = v }`. The same applies to variable comparisons (property `==`/`!=` never reach this: see the table).

### 4.4 `[[link]]` — key: (`from_scope`, `march_name`)
```toml
[[link]]
march_name = "capital"      # capital.civilianFactories += 1
game_name = "capital_scope"
from_scope = "Country"
to_scope = "State"
target = "CAPITAL"          # optional: the link inside a target value (`PREV.CAPITAL`)

[[link]]
march_name = "owner"
game_name = "owner"
from_scope = "State"
to_scope = "Country"
target = "OWNER"
equals_trigger = "is_owned_by"  # optional: from_scope trigger "the linked scope is X"
```

**Scope equality** (`a == b`, `a != b` on scopes; `!=` wraps `NOT`). Two
game objects without links (`BEL == GER`, `State(6) == State(7)`, and
everything in compile-time code, where `state.owner` is read from the
game files) are compared while compiling. Any other comparison (`this`,
`root`, `prev`, `from`, loop variables, links) is a trigger: one side is
the *chain* (its scope changes are nested around the trigger), the other
the *target* value. The trigger is the last link's `equals_trigger`
(dropping that scope change), else the chain's scope type's
`equals_trigger`. The target is written `THIS` / `PREV`(`.PREV`…) /
`ROOT` / `FROM` / a tag or id, followed by `.<target>` per link (one link
from the current scope alone: `OWNER`; more: `THIS.OWNER.CAPITAL`). Both
orientations are tried; the one with fewer scope changes plus target links
wins (the left side as chain on a tie). No equality trigger, or a link
without `target` on the target side in both orientations → E0305. A scope
of unknown type (`from`, `prev` at the top of a block) takes the other
side's type; both unknown → E0305. In compile-time code a comparison that
is not between two game objects is E0401. HOI4:

| MARCH | Paradox |
|---|---|
| `this == BEL` | `tag = BEL` |
| `capital.owner == BEL` | `capital_scope = { is_owned_by = BEL }` |
| `capital == State(6)` | `capital_scope = { state = 6 }` |
| `controller != owner` (state) | `NOT = { is_controlled_by = OWNER }` |
| `root == from` | `ROOT = { tag = FROM }` |

### 4.5 `[[iterator]]` — key: (`from_scope`, `march_name`)
```toml
[[iterator]]
march_name = "ownedStates"          # for (s in ownedStates where (…)) { … }
from_scope = "Country"
to_scope = "State"
effect_form = "every_owned_state"
trigger_form = "any_owned_state"    # optional
```

### 4.6 `[[enum]]` — key: `name`
```toml
[[enum]]
name = "Ideology"
values = [["Democratic", "democratic"], ["Fascist", "fascism"]]   # [MARCH, game]

[[enum]]
name = "LeaderTrait"
objects = "LeaderTrait"   # optional: values from GameData::objects["LeaderTrait"]
declared = { kind = "Trait", field = "kind", values = ["countryLeader"] }   # optional

[[enum]]
name = "NavyLeaderTrait"
objects = "UnitLeaderTrait"
objects_with = ["roles", "navyLeader"]   # optional

[[enum]]
name = "StartOpinion"
objects = "OpinionModifier"
declared = { kind = "OpinionModifier" }
ints = true   # optional
```

`objects` (optional): the installed game's objects of that kind
(`GamePack::load_game`) are values too, with MARCH name = game name
(`career_officer`). Without objects of that kind (degraded mode) any
identifier is accepted with W0301 and written as it is; with them an
unknown name is E0201. `values` defaults to empty. Values resolve where
the enum type is expected (fields, parameters).

`objects_with` (optional, `[prop, word]`): only the `objects` whose prop
`prop` (space-separated words) contains `word`, or that have no such
prop; another object of the kind is E0201 here (a navy trait of the game
in a general's `traits`).

`declared` (optional): the mod's own declarations are values too —
references of kind `kind` (a construct's `defines`) whose enum field
`field` has one of `values` (MARCH names); the value's game name is the
declaration's generated ID (`m__IronWill`). A reference of that kind
whose field has another value is E0302 ("`IronWill` is a Trait with
`kind = countryLeader`, but CorpsCommanderTrait takes kind `land`, …").
References carry their declaration's `Bool` and enum fields for this
(read before the declaration is checked). The keys of a `map K -> V`
block of such an enum take them too (`popularity { Monarchism = 30% }`):
a name that is not one of the enum's `values` is first looked up as a
declaration, then as a game object.

`ints` (optional, default `false`): a whole number (`Int` without a
unit) is a value too, written as it is; fractions, percentages and days
are not (E0302). For a map whose entries take a number or a name (a
setup's `opinion { NED += 20; FRA += Rivalry }`); the hook tells them
apart by the written value (a number or an identifier).

### 4.7 `[[value]]` — key: `game_name`
```toml
[[value]]
game_name = "army_experience"   # as written in script; may carry @target
march_name = "armyExperience"   # optional, default camelCase(game_name)
scopes = ["Country"]            # empty = any scope (global values)
ty = "fixed"                    # optional: "int" or "fixed" (default: Fixed)
unit = "percent"                # optional
description = "Army experience of the country."
```

A value the game computes and script reads like a variable (read-only).
In MARCH it is a member of its scopes, looked up after links, properties,
`extend` variables and iterators: `armyExperience`, `BEL.armyExperience`.
Assigning to it is E0308. The generated layer lists every documented value
(§3); overlay entries type them.

### 4.8 `[[modifier]]` — key: `game_name`
```toml
[[modifier]]
game_name = "stability_factor"   # as written in a modifier block
march_name = "stability"         # optional, default camelCase(game_name)
ty = "fixed"                     # optional: "int", "fixed" (default) or "bool"
unit = "percent"                 # optional
categories = ["country"]         # optional: the game's categories
label = "Stability"              # optional: display name for editors
group = "Politics"               # optional: editor group
description = ""
good_when = "higher"             # optional: "higher" (default), "lower" or "neutral"
```

What a modifier block (`block x: modifier`, contract 1 §8.4) may contain:
`stability = -5%` → `stability_factor = -0.05`. The generated layer lists
every documented modifier (§3); the overlay types the common ones and gives
them labels and groups (editors list modifiers by `group`, then `label`).
`good_when` is which values the game's tooltips show as good (green):
`higher` (positive is good), `lower` (positive is bad: consumer goods,
training time, costs) or `neutral`; editors colour previews with it
(`ModifierDef::good_when()`). HOI4's generated layer guesses it from the
name (`march_hoi4::modifier_good_when`); the overlay states it.

### 4.9 Editor labels and groups (MARCH Studio) — optional
Only the Studio's visual condition/effect lists read these; the compiler
ignores them (`[[modifier]]` has its own `label`/`group`, §4.8). All are optional and additive.

| Where | Key | Meaning |
|---|---|---|
| `[[effect]]`, `[[trigger]]`, `[[property]]` | `label` | Human-readable name of a row ("Add political power") |
| `[[effect]]`, `[[trigger]]`, `[[property]]` | `group` | Group in the "+ add" menu; missing → "Other" |
| `params = [{ … }]` | `label` | Label of the parameter's input ("Days", "Target country") |
| `[[link]]`, `[[iterator]]` | `label` | Name of a scope-change / loop row ("Capital state") |

The HOI4 groups are: Politics, Stability & war support, Industry &
buildings, Military, Diplomacy, Ideas & characters, Flags & variables,
Events & flow. A pack may use any names.

`[[label]]` gives the editor text of an entry defined in another file
(another overlay file or the generated layer) without redefining it. Key:
the entry it names, exactly one of `effect` / `trigger` (game name),
`property` (MARCH name; every scope, or only `scope` when given), `link` or
`iterator` (MARCH name, every `from_scope`). It fills `label`, `group` and
parameter labels (`params`, by game key) where the entry has none of its
own; it applies whatever order the files are merged in.

```toml
[[label]]
effect = "add_political_power"
label = "Add political power"
group = "Politics"
params = { value = "Amount" }
```

HOI4: entries the Studio's lists show first live in
`packs/hoi4/data/overlay/ui_*.toml` (fully typed, labelled; chosen by usage
count in vanilla 1.20 `common/national_focus` and `events`, counted by the
ignored test `crates/march-hoi4/tests/ui_usage.rs`); labels for entries in
the other overlay files are in `labels.toml`. An entry is defined in one
overlay file only (test `ui_entries_are_defined_once`).

### 4.10 `[[object]]` — key: (`enum`, `game_name`)
```toml
[[object]]
enum = "OnAction"
game_name = "on_declare_war"
name = "warDeclared"          # optional, default camelCase(game_name)
this = "Country"              # optional: no `this` → no scope
root = "Country"              # optional, default: same as `this`
from = "Country"              # optional: untyped when absent
from_from = "State"           # optional: the game's FROM.FROM
aliases = { attacker = "this", defender = "from" }   # → this|root|from|from.from
description = "`attacker` declared war on `defender`."
```

A value of enum `enum` that carries scopes: every object is also a value
`(name, game_name)` of its enum (the enum is created when no `[[enum]]`
declares it). A construct with `name object <enum>` and the schema entry
`scopes by object` (contract 1 §8.4) types the body of a declaration
named by the object with them: `this` (and `root`, unless `root` is
given) of that scope type, or no scope at all without `this`; `from`;
and each alias as a name in the body (`defender.addStability(5%)` →
`FROM = { add_stability = 0.05 }`). An alias of `this` is written
`ROOT` when `this` and `root` are the same scope (valid at any depth); a
`from.from` alias is written `FROM.FROM`. A type that is not a
`[[scope]]` of the pack leaves that scope untyped.
`PackData::object_scopes(enum, game_name) -> Option<ObjectScopes>` reads
them; the LSP shows `description` with the value's completion. The data
is the pack's, so it works without the game installed.

HOI4: the game's on_actions (`packs/hoi4/data/overlay/on_actions.toml`,
§7 `on`).

## 5. MARCH code (`lib/`)

`construct` declarations as in contract 1 §8.4, plus helper `comptime fn`s
they lower with. They are registered in the `ConstructRegistry` under the
pack id namespace. Only pack `lib/` files may contain `construct` (E0602).

Compile-time game data (`states`, `countries`, … for `comptime` code) is
provided by the pack reading the installed game's files. The predeclared list
names map to `GameData::objects` kinds through `GamePack::comptime_lists()`
(HOI4: `pack.toml` `[comptime_lists]`).

**HOI4 game data** (`load_game`):

| List | Kind | `id` | `name` | props |
|---|---|---|---|---|
| `countries: List<Country>` | `Country` | tag (`BEL`) from `common/country_tags/*.txt`; tags after `dynamic_tags = yes` skipped | English name (loc key = tag), else the tag | `file` (String) |
| `states: List<State>` | `State` | state id (`6`) from `history/states/*.txt`, sorted by id | English name (loc key from `name`, e.g. `STATE_6`), else the key | `owner` (Country tag), `category` (Ident), `manpower` (Int), `coastal` (Bool: any of its land provinces is coastal), `continent` (Ident: continent of its first known province, `europe`), `march_name` (below) |
| `provinces: List<Province>` | `Province` | land province id from `map/definition.csv` (the file `map/default.map` names), sorted | English victory point name (`VICTORY_POINTS_<id>`), else the id | `coastal` (Bool), `terrain` (Ident), `continent` (Ident, from `map/continent.txt`), `state` (the State listing it) |
| — | `SubIdeology` | each key of an ideology's `types` in `common/ideologies/*.txt` (`conservatism`) | the id | — |
| — | `PartyIdeology` | each key of `ideologies` in `common/ideologies/*.txt` (`democratic`) | the id | — |
| — | `LeaderTrait` | each key of `leader_traits` in `common/country_leader/*.txt` (country leader and advisor traits) | the id | — |
| — | `UnitLeaderTrait` | each key of `leader_traits` in `common/unit_leader/*.txt` (army and navy leader traits; `leader_skills` files are not traits) | the id | `roles` (the character roles taking it, by the trait's `type`, one name or a list: `land`/`corps_commander` → `corpsCommander fieldMarshal`, `field_marshal` → `fieldMarshal`, `navy` → `navyLeader`, `operative` → `operative`, others (`all`, `cavalry`, …) → all three commanders) |
| — | `GameDecisionCategory` | each top-level key of `common/decisions/categories/*.txt` (`political_actions`) | the id | — |
| — | `OpinionModifier` | each key of `opinion_modifiers` in `common/opinion_modifiers/*.txt` (`large_increase`; vanilla's two `guarantee`s once) | the id | — |
| — | `ResearchCategory` | each item of `technology_categories = { … }` in `common/technology_tags/*.txt` (`industry`) | the id | — |
| — | `Technology` | each key of `technologies` in `common/technologies/*.txt` (`infantry_weapons1`) | the id | `cells` (`folder:x:row …`, one per `folder = { name position }`; `@1938`-style constants of the tech's file resolved) |
| — | `TechFolder` | each key of `technology_folders` in `common/technology_tags/*.txt` (`infantry_folder`) | the id | `rows` (`year:row …`, the `@<year> = N` constants of the file holding most of the folder's technologies; none for folders without them) |
| — | `VisibleTechnology` | the technologies the research screen shows: those with a `<tech>_tree` gridbox in `interface/countrytechtreeview.gui`, and every technology reached from one by `path { leads_to_tech }` while staying in the folder | the id | `folders` (the folders it is shown in) |
| — | `UnitCategory` | each item of `sub_unit_categories` in `common/unit_tags/*.txt` (`category_light_infantry`) | the id | — |
| — | `EquipmentModule` | each key of `equipment_modules` in `common/units/equipment/modules/*.txt` except `limit` | the id | — |
| — | `EquipmentType` | each key of `equipments` in `common/units/equipment/*.txt` (types and archetypes: `infantry_equipment`, `light_tank_chassis`), then each top-level key of `common/equipment_groups/*.txt` (`mio_cat_eq_all_small_plane`) | the id | — |

The kinds after `provinces` back the enums of the same names (§4.6
`objects`).

In MARCH, `state.id`, `state.name` and `state.<prop>` read these; `owner` has
type `Country` and resolves through the `Country` objects. English
localisation is read from `localisation/english/*.yml`, then
`localisation/english/replace/*.yml` (wins). Script errors in game files are
ignored (the files are read tolerantly).

**Predeclared state names** (contract 1 §12): a state whose English name
gives a PascalCase identifier (`naming::sanitize`, then each `_`-separated
part capitalised: `Île-de-France` → `IleDeFrance`) that is unique among all
states and is not a country tag has prop `march_name`; the checker
predeclares that name as the constant `State(<id>)`.

**Numbered mod objects** (`adds object T numbered`, contract 1 §8.4). The
checker adds each active top-level declaration of such a construct to
`GameData::objects[T]` before checking anything, as `GameObject { id:
"<number>", name: <its plain `name = "…"` field, else its identifier>,
props: { march_name: <identifier>, mod_object: "yes" } }`
(`march_sema::numbered_props`), so its name resolves like a predeclared
game object name, `T(<number>)` exists, and comptime lists (`states`)
include it. Its number is the highest numeric id of `T` among the game's
own objects in that build's game data plus its 1-based place in
`march.ids.toml`'s `[numbered]` list for `T` (contract 3 §4); its
`IrDecl::generated_id` is that number. Which declarations are active
(`@if`, `@debugOnly`) is decided before numbering, so each variant numbers
its own build. Lowering hooks see the objects in `BuildContext::objects`
with the same props when `T` is one of `hook_objects()`. Without game
objects of `T` (degraded mode) the number is only the place in the list:
the declaration gets W0301, an object kind with only mod objects counts as
unchecked (`State(6)` stays W0301), and a build that writes output stops
with **E0705**. `CheckOutput::numbered` / `CompileResult::numbered`
(`march_project::ids::NumberedObject { kind, key, name, number, span,
degraded }`) list them; the build records them in `<mod_id>.ids.json` and
warns (**W0705**) when one's number differs from the last build's.

**Game data after the declarations.** After checking (with the numbered
objects added), the checker gives the pack the game data it used and the
program's top-level declarations
(`GamePack::game_after_declarations(&GameData, &[&IrDecl]) ->
Option<GameData>`, default `None`). `Some(data)` means the declarations
change what compile-time code should read; the program is then checked
again with `data` (same ids and numbered objects) and that second check is
the result, with `CheckOutput::game = Some(data)` for editors (completion
and hover read it instead of `with_numbered`). The hook is called once per
check; it returns `None` when nothing changes, so a program without such
declarations is checked once. HOI4: the state layout (§8.3), so
`Province(6446).state` is the state the province ends in and a changed or
new state's `coastal` / `continent` follow its provinces.

**Construct body convention.** A construct with `body: effect` (or
`trigger`) gets its loose statements in `IrDecl::blocks["body"]`. Children of
a declaration are lowered by the parent's hook: code generation calls hooks
for top-level declarations only (HOI4: `option`/`focus` have hooks that
produce nothing).

## 6. Rust side

```rust
pub trait GamePack: Send + Sync {
    fn id(&self) -> &str;
    fn data(&self) -> &PackData;
    fn lib_dir(&self) -> &Path;
    fn hook(&self, name: &str) -> Option<&dyn LoweringHook>;
    fn descriptor(&self, manifest: &Manifest, mod_dir: &Path) -> Vec<(PathBuf, Vec<u8>)>;
    fn default_mod_dir(&self, os: Os) -> Option<PathBuf>;
    fn detect_install(&self) -> Option<PathBuf>;
    fn load_game(&self, install: Option<&Path>) -> Result<GameData, PackError>;
    fn output_path(&self, kind: &OutputKind, mod_id: &str) -> String;
    fn variables(&self) -> &VariableSyntax;
    fn compare_ops(&self) -> &[PdxOp];
    fn comptime_lists(&self) -> Vec<(String, String)> { vec![] }
    fn preview(&self, decl: &IrDecl, loc: &[IrLoc])
        -> Option<Result<TreePreview, Vec<Diagnostic>>> { None }

    // Optional capabilities, all with defaults (a pack implements what its
    // game has; fake packs in tests need none of them):
    fn generated_layer(&self) -> Option<&dyn GeneratedLayer> { None }
    fn installed_version(&self, install: &Path) -> Option<String> { None }
    fn new_game_version(&self, installed: Option<&str>) -> Option<String> { None }
    fn steam_app_id(&self) -> Option<u64> { None }
    fn asset_spec(&self) -> Option<march_assets::AssetSpec> { None }
    /// Kinds of `GameData::objects` lowering hooks receive, with their
    /// props, in `BuildContext::objects` (contract 4 §3, `GameData::facts`),
    /// to check a new object against the game's of its kind (HOI4:
    /// `PartyIdeology`, `SubIdeology` for E1361) or place one (`Technology`,
    /// `TechFolder`, `VisibleTechnology`, `SubUnit`, `UnitCategory`).
    fn hook_objects(&self) -> &[&str] { &[] }
    /// The game data as the program's declarations leave it, for
    /// compile-time reads (§5, "Game data after the declarations").
    fn game_after_declarations(&self, game: &GameData, decls: &[&IrDecl])
        -> Option<GameData> { None }
    /// Descriptor `key=value` entries the launcher adds and `march install`
    /// keeps (HOI4: `remote_file_id`; contract 3 §6).
    fn descriptor_preserved_keys(&self) -> &[&str] { &[] }
    /// The game has temporary variables in effects (HOI4: yes, 1.20
    /// documents `set_temp_variable` … as effects in any scope): effect-side
    /// temporaries and runtime function arguments use them
    /// (`IrEffect::SetTemp`/`TempOp`, written with `VariableSyntax::temp_*`)
    /// and never reach save games.
    fn effect_temporaries(&self) -> bool { false }
    /// Prefix of global variables (HOI4: `global.`): without
    /// `effect_temporaries`, temporaries and runtime function arguments are
    /// stored there, since the callee may read them in another scope.
    /// `None`: kept on the caller's scope.
    fn global_variable_prefix(&self) -> Option<&str> { None }
    /// Lint, conflict-checker, error.log and `march test` rules
    /// (HOI4: packs/hoi4/checks.toml).
    fn check_rules(&self) -> Option<&CheckRules> { None }
    /// Container depth of an output file's top-level blocks (below).
    fn merge_depth(&self, path: &str) -> usize { 0 }
    /// Where effects run once when a new game starts: `StartupEffects {
    /// path, blocks }`, the effects nested in `blocks` (outermost first)
    /// in the file at `path`. `extend` variable defaults (contract 1 §9.2).
    fn startup_effects(&self, mod_id: &str) -> Option<StartupEffects> { None }
    /// How editors draw constructs (event window, focus boxes, sprite names).
    fn visuals(&self) -> Option<&dyn Visuals> { None }
    /// How to read the game's map for MARCH Studio (`march_map`).
    fn map_source(&self) -> Option<&dyn march_map::MapSource> { None }
}

pub trait GeneratedLayer: Send + Sync {
    fn cached_path(&self, install: &Path, cache: &Path) -> Result<PathBuf, PackError>;
    fn sync(&self, install: &Path, cache: &Path) -> Result<PathBuf, PackError>;
    fn load_with(&self, generated: &Path) -> Result<Box<dyn GamePack>, PackError>;
}

pub trait LoweringHook: Send + Sync {
    fn lower(&self, input: &LoweringInput) -> Result<LoweringOutput, Vec<Diagnostic>>;
    /// The hook writes all of its declaration's localisation itself.
    fn replaces_loc(&self) -> bool { false }
    /// Warnings about the declaration (same input as `lower`).
    fn lint(&self, input: &LoweringInput) -> Vec<Diagnostic> { vec![] }
    /// Checks across all declarations this hook lowers (HOI4 technologies:
    /// cycles, unshown chains, shared cells), once per build.
    fn check_all(&self, decls: &[&IrDecl], build: &BuildContext) -> Vec<Diagnostic> { vec![] }
    /// Output that comes from all of them together (HOI4: the state
    /// layout), once per build, after `check_all`, before the
    /// declarations are lowered one by one; each with its localisation.
    fn lower_all(&self, decls: &[(&IrDecl, &[IrLoc])], mod_id: &str, build: &BuildContext)
        -> Result<LoweringOutput, Vec<Diagnostic>> { Ok(Default::default()) }
}
```

- `LoweringOutput { files: Vec<OutputFile { path, nodes }>, loc: Vec<IrLoc> }`:
  a lowering decides which output file(s) its nodes go to (paths relative to
  the mod folder); the build tool concatenates nodes for the same path in
  source order, writing a top-level `key = value` node (not a block) that
  repeats one already in that file only once (HOI4 `add_namespace`, which
  every event lowering emits). Loc keys in `LoweringInput::loc` are built by the checker
  (contract 1 §11); lowerings may add entries. **Re-keyed localisation:** a
  hook whose `replaces_loc()` is `true` owns its declaration's
  localisation: code generation writes only `LoweringOutput::loc` for that
  declaration (children included) and drops `LoweringInput::loc`, so keys
  the game never reads (`<id>.name` when the game wants `<id>`) reach
  neither the localisation files nor `translations.csv`. Such a hook must
  output every entry it wants written. Otherwise the output's entries are
  added after the input's.
- `lint` warnings are added to the build's diagnostics after a successful
  `lower` (e.g. HOI4 W1316).
- `check_all` gets every declaration (plain and extend) whose schema names
  the hook, in source order, after all are lowered; its diagnostics are
  added to the build's. Game data reaches hooks through
  `LoweringInput::build`: `objects` holds the props of the
  `hook_objects()` kinds (`GameData::facts`), `declared` the ids the
  mod's own declarations define (contract 4 §3), `game_files` the game's
  files as the build sees them (`GameFiles { install, mods }`: `file(rel)`
  and `folder(dir)` look through the variant's `[mods]` first, honouring
  `replace_path`; empty without an install).
- `lower_all` output merges like a lowering's (files, localisation,
  patches). A hook that derives output from game files reports a missing
  install by returning patches of those files: the build turns them into
  E0909, while checking alone (editors) stays quiet.
- `load_game(None)` returns empty `GameData` (degraded mode). `GameData` holds
  the game version and objects by kind (`Country` → tags, `State` → states with
  props such as `owner`), used to resolve `BEL`/`State(6)` and for comptime
  lists. HOI4 reads the version from `launcher-settings.json`; tags and states
  are track D.
- `output_path` gives the paths of core-owned files (scripted effects,
  scripted triggers, localisation per language).
- `variables()` gives the game's variable effect/trigger names; core code
  generation never hard-codes them. `temp_set`/`temp_add`/`temp_sub`/
  `temp_mul`/`temp_div` are the trigger-side temporary variable forms
  conditions compute with (`IrTrigger::SetTemp`/`TempOp`; HOI4
  `set_temp_variable`, `add_to_temp_variable`, `subtract_from_temp_variable`,
  `multiply_temp_variable`, `divide_temp_variable`, triggers that are always
  true). `IrArg::GameValue` is written `name` or `<scope keys>.name`
  (`IrArg::ScopedVar`, another scope's variable, `<scope keys>.name`), and
  `IrTrigger::CompareGameValue` with the `check` trigger. With
  `effect_temporaries()` the same `temp_*` forms write effect-side
  temporaries (`IrEffect::SetTemp`/`TempOp`: `set_temp_variable = {
  m__give_n = … }`, read as `var:m__give_n`); otherwise variable names may
  carry `global_variable_prefix()` (`set_variable = { global.m__give_n = … }`,
  read as `var:global.m__give_n`).

- Packs are compiled into the `march` binary (spec §7.2); their `data/` and
  `lib/` folders ship next to it and can be updated without recompiling.
- `descriptor(manifest, mod_dir)` returns files relative to `target/<variant>/` (HOI4:
  `<mod_id>/descriptor.mod` and `<mod_id>.mod`, contract 3 §6). `mod_dir` is
  the folder the game loads the mod content from (for `march install`:
  `<game mod folder>/<mod_id>`); it becomes `path="…"` in `<mod_id>.mod` only,
  with forward slashes and `"`/`\` escaped. HOI4 writes `version`, `name`,
  `supported_version` (`mod.game_version`) and `dependencies = { … }` with
  every `[mods]` key of the manifest it is given (the build passes only the
  current variant's mods). The launcher matches dependencies by mod name, so a
  `[mods]` key should be the other mod's launcher name. No `tags`.
- `comptime_lists()` (default: none): `(MARCH list name, GameData kind)` pairs.
- `generated_layer()` (default: none): the generated data layer (§3).
  `cached_path(install, cache)` is where `sync` writes for that install (no
  writing); `sync` generates it unless it exists; `load_with(path)` returns
  the pack with that file merged under its overlay.
- `installed_version(install)` (default: unknown): the game version of an
  install. The build warns (**W0902**) when it is not covered by
  `mod.game_version` (spec §7.2): dot-separated parts compared in order, `*`
  matches the rest, a leading `v` is ignored, a pattern without `*` that is
  shorter than the version matches as a prefix (`march_build::version::matches`).
- `new_game_version(installed)` (default: none → the registration's
  `game_version`): the `game_version` `march new` writes, from the installed
  version (`--game-dir`, `$MARCH_GAME_DIR` or detected) or the pack's default.
- `steam_app_id()` (default: none): workshop `[mods]` are only looked up in
  `steamapps/workshop/content/<app id>/`.
- `asset_spec()` (default: none → `icons/`, `flags/` ignored): how asset
  images are converted (`march_assets::AssetSpec`, contract 3 §1a).
  `march-gamepack` depends on `march-assets` for these types.
- `map_source()` (default: none → no map view or map picker): how the
  game's map is read, for MARCH Studio (spec part 2; `march-gamepack`
  depends on `march-map` for the trait). `march-map` (contract 4) is
  game-agnostic; the pack only reads files:

  ```rust
  pub trait MapSource: Send + Sync {
      fn version(&self, install: &Path) -> Option<String>;   // cache key
      fn inputs(&self, install: &Path) -> Vec<PathBuf>;      // files/folders read
      fn read(&self, install: &Path) -> Result<MapInput, MapError>;
  }
  ```

  `MapInput { image: RgbImage, provinces: Vec<ProvinceDef>, adjacencies,
  states: Vec<State>, countries: Vec<Country>, regions: Vec<Region>,
  continents, wrap_x, warnings }` is plain data: the province bitmap
  (decoded with `march_map::read_bmp`, 24-bit uncompressed), definitions
  `{ id, color, kind: Land|Sea|Lake, coastal: Option<bool>, terrain,
  continent }`, adjacencies `{ from, to, kind: Crossing|Impassable, through }`,
  states at the start date `{ id, key, name, provinces, owner, controller,
  cores, claims, manpower, category, buildings, province_buildings,
  victory_points, impassable }`, countries `{ tag, name, color }`, regions
  `{ id, key, name, provinces }`. Problems in game files are
  `MapWarning::Source { file, message }`, never errors; only an unreadable
  province bitmap fails. Callers use `march_map::load_cached(source,
  install, <pack cache folder>)` (cache at `<pack cache>/<version>/map.bin`).
- Hooks are named by construct schemas: `lower with hook "focus"`.
- `merge_depth(path)` (default 0): code generation merges a lowering's
  top-level block into the last block with the same key already in that
  file (its children are appended), recursively for that many levels, so
  database files keep one wrapper: with depth 2,
  `ideas = { country = { A } }` + `ideas = { country = { B } }` →
  `ideas = { country = { A B } }`. Deeper blocks, scalars and raw text are
  never merged; source map lines stay exact. The `startup_effects` blocks
  are written first, so a lowering writing the same blocks (HOI4:
  `recruitAtStart` characters in `on_startup`) merges into them.
- `preview(decl, loc)` (default: `None`, nothing to preview): a
  `march_preview::TreePreview` of a declaration the pack can draw (spec §10),
  laid out exactly as in the generated files; `loc` are the checker's
  entries, used for display text. `Some(Err(..))` carries the same
  diagnostics lowering would report. `march_gamepack::previews(pack, decls,
  loc)` collects every preview of a program in source order (searching the
  children of declarations without one); `march_preview::render_html(&trees)`
  turns them into one self-contained HTML page (inline SVG; no network, no
  external files). Model: `TreePreview { title, nodes, edges }`,
  `PreviewNode { id, label, x, y, icon, cost_days, tooltip }` with `x`/`y`
  in game grid units (drawn at 96 × 130 px per unit), `PreviewEdge { from,
  to, kind }` with `EdgeKind::Prerequisite { group }` (edges into one node
  with the same group are alternatives, drawn dashed) or
  `EdgeKind::Exclusive` (red line with a marker, one per pair).
- `visuals()` (default: none → editors use a generic look): drawing data
  for tools such as MARCH Studio (`march_gamepack::visuals`), so no
  game-specific drawing lives in the core. `trait Visuals` (every method
  defaulted): `event_window() -> Option<&EventWindowTemplate>`,
  `focus_box() -> Option<&FocusBoxHints>`, `sprite_name(construct, field,
  value) -> String` (the sprite/GFX name to load for a field value; default
  the value) and `sprite_catalog(construct, field, install) -> Vec<String>`
  (values a picker offers, sorted; default none). `EventWindowTemplate`
  names the schema items it shows (`construct`, `title_field`,
  `desc_field`, `picture_field`, `option_child`, optional `triggered_field`,
  `mtth_field`, `hidden_field`) and the layout in the game's UI pixels
  (window `size`; `title`, `desc` (base height; it grows with the text and
  pushes what is below it down), `picture`, first option slot `options`
  plus `option_step`; `TextStyle { size, color, font: Body|Heading|Typewriter,
  align }` for title, description and options), optional `option_sprite`
  and `frame` art (`SpritePiece { sprite, rect }`), and fallback colours
  (`paper`, `ink`, `border`, `option_fill`) for when the game's art is not
  available. `FocusBoxHints { spacing, item_size, icon_size }` in pixels.
  Game art is loaded from the user's install at runtime, never shipped.
  HOI4: the 1.20 `interface/eventwindow.gui` layout (581 × 427, clipboard
  frame `GFX_event_report_*`, `GFX_event_option_entry` buttons), focus
  spacing 96 × 130; `event.picture` and `focus.icon` values get `GFX_`
  prepended; the picture catalog is every `spriteType` in
  `interface/*.gfx` whose texture is below `gfx/event_pictures/` (focus
  icons: `gfx/interface/goals/`), without `GFX_`.
  `spirit_tooltip() -> Option<&TooltipTemplate>`: how a national spirit's
  tooltip looks — the schema items it shows (`construct`, `name_field`,
  `desc_field`, `icon_field`, `modifiers_block`, `extra_blocks` shown when
  the construct has them), the icon sprites (`icon_prefix`, the mod's own
  `icons/<icon_dir>/`, `icon_size`), text sizes, a `kind_label`, and colours
  (`fill`, `border`, `title_color`, `text_color`, `desc_color`, and the
  value colours `good` / `bad` / `neutral` chosen by each modifier's
  `good_when`, §4.8). HOI4: the 1.20 tooltip text colours of
  `interface/core.gfx` (G 0,159,3; R 255,50,50; Y 255,189,0; name in H),
  idea icons 60 × 68, `spirit.picture` → `GFX_idea_<picture>`, catalog
  below `gfx/interface/ideas/` without `GFX_idea_`.

## 7. The HOI4 pack

**Overlay** (`packs/hoi4/data/overlay/`): scopes Country/State/Character
(equality triggers `tag`, `state`; none for Character) and the value-only
`Province` (`provinces.toml`; 1.20 has no PROVINCE scope: `Province(516)`
is written `516` in province parameters: `addBuildingConstruction(…,
province:)`, `addVictoryPoints`/`setVictoryPoints(province:, value:)`,
`controlsProvince(Province(516))`); iterators `allCountries`
(`every_country`/`any_country`) and `allStates` (`every_state`/`any_state`)
in every scope; `setFlag`/`clearFlag`/`hasFlag` take Country flags only
(`ref_match = { scope = "Country" }`; a `flag X for State` goes to
`setStateFlag`/`clrStateFlag`/`hasStateFlag`, `ui_flags.toml`); the `flag` construct (`packs/hoi4/lib/flag.march`, `name id
prefixed`, `defines Flag`, nothing written);
links `capital`, `owner`, `controller` (targets `CAPITAL`, `OWNER`,
`CONTROLLER`; equality triggers `is_owned_by`, `is_controlled_by`); iterators `ownedStates`,
`controlledStates`, `neighbors`, `neighborStates`; enums `Ideology` (the
four game ideologies, and the mod's `ideology`s: `declared = { kind =
"Ideology" }`) and
`EventRecipient` (`Controller`, `Owner`, `Occupied`, `From`, `Prev`, `Root` →
`controller` … `root`: the 1.20 `state_event` `trigger_for` values; a fixed tag
is not offered).
Country properties: `politicalPower` (fixed), `stability`, `warSupport`
(percent; `+= -=` and comparisons), `manpower`, `commandPower` (`+=`/`-=`),
`atWar`, `government`, `factories`, `civilianFactories`, `militaryFactories`
(comparisons). State properties: `civilianFactories`, `militaryFactories`,
`dockyards`, `infrastructure` (add-only), `isCoastal`. Game values
(`values.toml`, property `value` links): `politicalPower` →
`political_power`, `stability` → `stability`, `warSupport` →
`has_war_support` (1.20 documents no `war_support` variable; the
trigger-generated one is 0–1 like the trigger), `commandPower` →
`command_power`, `factories`/`civilianFactories`/`militaryFactories` →
`num_of_factories`/`num_of_civilian_factories`/`num_of_military_factories`;
state `civilianFactories` → `industrial_complex_level`, `militaryFactories`
→ `arms_factory_level`, `dockyards` → `building_level@dockyard`,
`infrastructure` → `infrastructure_level`; `manpower` has none (its game
variable may overflow). Value-only members: `navalFactories`
(`num_of_naval_factories`), `armyExperience`, `navyExperience`,
`airExperience`. Calls include
`fire(Event, delay: Days)` (overloads by event kind, as the event hook
chooses it: `country_event` for Country events, `news_event` for
`news = true`, both in Country scope; `state_event` in State scope;
`unit_leader_event` in Character scope; `state_event` and
`unit_leader_event` match `news = no`, so an extern news event is never
fired as one; `state_event` takes `triggerFor: EventRecipient` →
`trigger_for = controller`, as vanilla `events/USA.txt`), `hasFlag`/`setFlag`/`clearFlag`
(`Flag` refs), `addIdeas`/`removeIdeas`/`hasIdea`,
`addTimedIdea(idea, days: Days)` (`add_timed_idea = { idea days }`),
`swapIdeas(remove:, add:)` (`swap_ideas = { remove_idea add_idea }`)
(`Idea` refs), `recruitCharacter`/`retireCharacter`/`promoteCharacter`/
`hasCharacter` (`Character` refs), `activateDecision`/`activateMission`/
`removeMission`/`hasDecision`/`hasActiveMission` (`Decision` refs),
`isOwnedBy`, `tag`. Modifiers (`modifiers.toml`): the ~45 modifiers vanilla
national spirits use most, with units (`industrial_capacity_factory` and
other non-`_factor` percentages included), labels and groups (Politics,
Industry, Research, Manpower, Army); an ignored test checks their names
against the generated rule. Enums (`bonuses.toml`): `ResearchCategory`,
`EquipmentType` backed by game data (§5); modifiers `attackBonusAgainst`,
`defenseBonusAgainst` (percent) and `generateWargoalTensionAgainst` for
targeted modifiers. Enums (`decisions.toml`): `DecisionTarget`, `StateTarget`,
`TargetArray`, `DecisionMapMode`, and `GameDecisionCategory` backed by
game data (§5). Enums (`characters.toml`): `AdvisorSlot`
(`politicalAdvisor` … `highCommand` → the `character_slot`s of
`common/idea_tags/00_idea.txt`), `Gender`, and `SubIdeology`,
`LeaderTrait`, `UnitLeaderTrait`, `CorpsCommanderTrait`,
`FieldMarshalTrait`, `NavyLeaderTrait` backed by game data (§5) and
taking the mod's `trait`s of a fitting kind (`declared`), `TraitKind`,
`UnitTraitType`. Enums (`ui_diplomacy.toml`): `OpinionModifier` backed by
game data (`opinion_modifiers` of `common/opinion_modifiers/*.txt`, §5)
and taking the mod's `opinionModifier`s (`declared = { kind =
"OpinionModifier" }`): the `modifier` parameter of
`addOpinionModifier`/`reverseAddOpinionModifier`/`removeOpinionModifier`
and the value of `hasOpinionModifier`; (`setup.toml`) `StartOpinion`, the
same values plus whole numbers (`ints`, §4.6), for a setup's `opinion`.
`SubIdeology` (`characters.toml`) and `PartyIdeology` (`setup.toml`) also
take the mod's `subIdeology`s and `ideology`s (`declared`). Enums
(`ideology.toml`): `GameIdeology` (the game's ideologies only, `objects =
"PartyIdeology"`: what `extend ideology` names), `IdeologyAi`
(`democratic` … `neutral` → `ai_democratic` … `ai_neutral`) and
`IdeologyRule`, the 25 country rules an ideology's `rules` take (MARCH
name = camelCase of the game key): those 1.20's `00_ideologies.txt`
writes, those vanilla passes to `set_rule`, and the other rule keys the
1.20 executable lists with them (`can_create_factions`,
`can_join_factions`, `can_occupy_non_war`, `can_boost_own_ideology`,
`contributes_operatives`, `units_deployed_to_overlord`, …).
Enums (`technology.toml`): `TechFolder`, `UnitCategory`, `EquipmentModule`,
`VisibleTechnology` backed by game data (§5); `Technology` (`setup.toml`)
takes the mod's `technology`s too (`declared = { kind = "Technology" }`),
so a setup's `research` and a technology's `after` name either.
Every name is checked against the 1.20 documentation by an ignored
test (`crates/march-hoi4/tests/overlay.rs`), game values against
`dynamic_variables_documentation.md` (the part before `@`, in the scope
they are read in).

**Constructs** (`packs/hoi4/lib/`): `event` (for scope, `name id numeric`,
`defines Event`; fields `title`, `desc`, `picture`, `hidden`, `news`,
`triggeredOnly`, `fireOnlyOnce`, `meanTimeToHappen`; clause `when`; blocks
`immediate`, `after`; child `option` many), `option` (`name text`, clause
`when`, field `aiChance`, `body: effect`), `focusTree` (for Country,
`name id prefixed`, `defines FocusTree`, fields `default`, `weight`, child
`focus` many),
`focus` (contract 1 §8.4 plus `desc`, `aiWeight`), `test` (for Country,
`name id prefixed`, block `setup: effect`, child `expect` many) and `expect`
(`name none`, `body: trigger`) for `march test`; `spirit`,
`decisionCategory`/`decision` and `character` with its roles
`countryLeader`, `advisor`, `corpsCommander`, `fieldMarshal`, `navyLeader`
(design: `docs/superpowers/specs/2026-12-01-march-ideas-decisions-characters.md`;
fields are documented in the `.march` files):

```
test "Belgium gets factories" for BEL {
    setup { capital.civilianFactories += 2 }
    expect { capital.civilianFactories >= 2 }
    expect { stability > 10% }
}
```

A repeatable check is a child construct, not a repeatable clause: the
schema syntax and `IrDecl::clauses` (a map) hold one clause per name, while
children keep order and a span each. `expect { … }` is an `ident { … }`
body entry, which the checker reinterprets as the `name none` child
(contract 1 §8.2a). Several conditions in one `expect` must all hold.

**Hooks** (`march-hoi4`):

- `event` → `events/<mod_id>_events.txt`: `add_namespace = <mod_id>` then
  `country_event` (Country), `news_event` (Country with `news`), `state_event`
  (State) or `unit_leader_event` (Character), else E1310. Writes `id`,
  `title`/`desc` = `<id>.title`/`<id>.desc` when the text is non-empty,
  `picture = GFX_…` (not for hidden events; `GFX_` added when missing),
  `hidden`, `is_triggered_only = yes` when `triggeredOnly` and no
  `meanTimeToHappen`, `fire_only_once`, `mean_time_to_happen = { days }`,
  `trigger` = target check (`tag = BEL` / `state = 6`) + `when`, `immediate`,
  options (`name = <id>.option<n>`, `trigger`, `ai_chance = { base }`, body),
  `after`. Missing title/desc loc entries are added from the field text.
- `focusTree` → `common/national_focus/<mod_id>_<tree>.txt` (`<tree>` = the
  generated ID without `<mod_id>__`): `focus_tree = { id country = { … }
  default focus… }` (E1311 if the target is not a tag). The game gives each
  country the tree whose `country` block scores highest; vanilla 1.20 country
  trees score `factor = 0 modifier = { add = 10 tag = T }` and `generic.txt`
  `factor = 1` with `default = yes`. MARCH writes `factor = 0 modifier = {
  add = 20 tag = T }` for `for T`, `factor = 2` for `default = true` (beats
  the generic tree, not a country's own tree), both for a tree with both;
  `weight = N` (N > 0) replaces the 20, or the 2 of a tree without target.
  W1316 (hook `lint`): a tree with neither target nor `default` is used by
  no country. Loc is re-keyed (`replaces_loc`, §6). Each focus: `id`, `icon`, `x`, `y`, `cost` (= days / 7, three
  decimals), `prerequisite` blocks (the `requires` expression in conjunctive
  normal form: `&&` → blocks, `||` → focuses in one block),
  `mutually_exclusive` (written on both focuses), `available`, `bypass`,
  `ai_will_do = { factor }`, `completion_reward`. Loc: `<focus id>` and
  `<focus id>_desc` from the `name`/`desc` texts.
- **Layout** (`march_hoi4::layout`): rows by longest prerequisite path;
  columns by a tidy layout over each focus's lowest prerequisite (leaves two
  units apart, parents centred); then focuses are placed one by one, each
  after its anchor (hint target, else lowest prerequisite) — pins first,
  then other hinted focuses, then the rest: `At` exact, `Below` one row
  under, `RightOf`/`LeftOf` two units beside the anchor's *final* position,
  auto-placed focuses at their tidy offset from their parent's final
  position (so whole subtrees move); `Offset` focuses are placed as if
  unhinted (their base position). Boxes are two units wide: a focus
  closer than two units to a placed one on its row slides away (left for
  `LeftOf`, else right); pins that close are E1314. Auto-placed roots are
  shifted so that the same placement without pins and offsets starts at
  x = 0 (pins and offsets never change the shift). Last, each `Offset`
  focus (source order) moves by `(dx, dy)` from its base position,
  sliding on (left if `dx < 0`, else right) while closer than two units
  to another focus on its row; nothing else moves (dependants use the
  base position). Hint targets are generated IDs, or a MARCH
  name matching a unique `…__<name>` (E1312 otherwise); hint cycles are E1313.
- `spirit` → `common/ideas/<mod_id>_ideas.txt` (merge depth 2):
  `ideas = { country = { <id> = { picture allowed allowed_civil_war
  available visible cancel modifier on_add on_remove } } }`
  (`hidden_ideas` for `hidden = true`). `picture` as written (the game adds
  `GFX_idea_` unless it starts with `GFX_`); a `for` tag adds
  `original_tag = TAG` to `allowed`. Loc `<id>`, `<id>_desc` (re-keyed).
  After `modifier` come the bonus children (`packs/hoi4/lib/bonus.march`,
  hook `bonus` → empty output, lowered by the parent; the same for
  `trait`): all `researchBonus { category bonus }` as one `research_bonus
  = { <category> = 0.2 … }`, all `equipmentBonus { equipment instant
  <stats> }` as one `equipment_bonus = { <equipment> = { instant = yes
  <stat> = … } … }` (stats are `Percent` fields, written in snake case
  when not 0%: `buildCostIc` → `build_cost_ic`; the stats vanilla's
  equipment bonuses use), and one `targeted_modifier = { tag = TAG
  <modifiers> }` per `targetedModifier for TAG { modifiers { … } }`
  (shapes of 1.20 `common/ideas/army_spirits.txt`, `argentina.txt`).
  **E1320**: a `targetedModifier` without its `for` country. Idea
  `rule = { … }` blocks are not supported yet.
- `decisionCategory` → `common/decisions/categories/<mod_id>_decision_categories.txt`:
  `<id> = { icon priority visible_when_empty allowed visible }` (`for` tag
  → `original_tag` in `allowed`), and its decisions →
  `common/decisions/<mod_id>_decisions.txt` (merge depth 1): `<category id>
  = { <id> = { icon priority cost fire_only_once days_remove days_re_enable
  days_mission_timeout is_good allowed visible available activation
  cancel_trigger modifier complete_effect remove_effect timeout_effect
  cancel_effect ai_will_do = { factor } } }`. Defaults are not written,
  except `cost` (always, except on missions where it is 0) and
  `ai_will_do`. Loc `<id>`, `<id>_desc` for both. **E1317**: `activation`
  or `timeout` on a decision without `missionDays`.
  **Targeted decisions** (`common/decisions/_documentation.md`): `target =
  Country|State` (enum `DecisionTarget`, schema `from target`: `from` is
  the target in every clause and block) writes, after `icon`/`priority`,
  `state_target = yes|any_owned_state|any_controlled_state|<continent>`
  (State targets; field `stateTarget`), `targets = { … }` (`targetStates:
  List<State>` / `targetCountries: List<Country>`), `target_array =
  <array>` (`targetArray`, enum `TargetArray`: the acting country's arrays,
  written bare as vanilla does: `subjects`, `core_states`, …),
  `targets_dynamic = yes`, `target_non_existing = yes`, `on_map_mode`
  (`mapMode`, not written for `decisionView`), `target_root_trigger`
  (`targetRootIf`) and `target_trigger` (`targetIf`; an empty one on a
  Country target with no list or array, since vanilla targets a decision
  at every country by `target_trigger` alone). **E1319**: a targeting
  field on a decision without `target`, or one of the other kind (state
  list or `stateTarget` on a Country target, country list or
  `targetNonExisting` on a State target, an array of the other kind).
- `extendCategory` (for Country, `name object GameDecisionCategory`, child
  `decision` many) → only `common/decisions/<mod_id>_decisions.txt`
  (merge depth 1): `<game category> = { <decision id> = { … } }`, the same
  decision shape. The category itself is not written: vanilla lists the
  decisions of one category in many files (1.20: `political_actions` in
  44 files of common/decisions) and defines the category once in
  common/decisions/categories, so the mod's decisions join the game's. A
  `for` tag adds `original_tag = TAG` to each decision's `allowed`.
- `character` → `common/characters/<mod_id>_<TAG>.txt`
  (`<mod_id>_characters.txt` without a `for` tag; merge depth 1):
  `characters = { <id> = { name = <id> portraits = { civilian|army|navy =
  { large = GFX_… } } gender = female country_leader = { ideology traits }
  advisor = { slot idea_token cost allowed available visible traits on_add
  on_remove ai_will_do } corps_commander|field_marshal = { traits skill
  attack_skill defense_skill planning_skill logistics_skill visible }
  navy_leader = { … maneuvering_skill coordination_skill … } } }`. Portrait
  kinds follow the roles (civilian: leader/advisor, army: commanders, navy:
  admiral). `idea_token` = the ID, `<id>_<slot>` with several advisor
  roles. An advisor's `allowed` gets `original_tag = TAG`. `recruitAtStart`
  / `promoteAtStart` → `common/on_actions/<mod_id>_on_actions.txt` (merge
  depth 3): `on_actions = { on_startup = { effect = { TAG = {
  recruit_character = <id> promote_character = <id> } } } }` (`on_startup`
  runs once when a new game starts; history files are not touched).
  **E1318**: either without a `for` tag, or `promoteAtStart` without a
  `countryLeader` role. Loc `<id>`.
- `on` (for Country, `name object OnAction`, `scopes by object`, `body:
  effect`, `block randomEvents: map Int -> Event`;
  `packs/hoi4/lib/on_action.march`) → `common/on_actions/<mod_id>_on_actions.txt`
  (merge depth 3): `on_actions = { <on_action> = { effect = { … }
  random_events = { <weight> = <event id> … } } }`. The game merges every
  `common/on_actions` file, so the mod writes only its own. All blocks of
  the project for one on_action become one `effect` (and one
  `random_events`) in declaration order, after the start-of-game effects
  written first (`extend var` defaults, `character … recruitAtStart`).
  `OnAction` and the scopes of each are `[[object]]`s (§4.10) in
  `packs/hoi4/data/overlay/on_actions.toml`: 68 on_actions of 1.20
  `common/on_actions/_documentation.md` and vanilla
  `common/on_actions/*.txt`, with ROOT/FROM/FROM.FROM from the
  documentation's notes and vanilla's comments and usage (`warDeclared`:
  `attacker`/`defender`; `stateControlChanged`: `newController`,
  `oldController`, `state` = FROM.FROM; `navalInvasion`: THIS the invaded
  state, ROOT the `invader`; unit leader on_actions run in the leader's
  Character scope; `startup` in no scope). Not listed: La Résistance
  operative and MIO on_actions (scopes MARCH has no type for),
  `on_ruling_party_change_immediate` (deprecated), per-unit ones. `for
  TAG` on `daily`/`weekly`/`monthly` writes `on_daily_TAG` etc.; **E1371**
  on any other. **E1370**: a `randomEvents` weight that is not a positive
  whole number. An unknown name is E0201 (enum value).
- `trait` (`name id prefixed`, `defines Trait`; fields `kind: TraitKind`,
  `name`, `desc`, `traitType`, skills `attack` … `coordination`; block
  `modifiers`; children `equipmentBonus`, `targetedModifier`): kind
  `countryLeader` → `common/country_leader/<mod_id>_traits.txt` (merge
  depth 1): `leader_traits = { <id> = { random = no <modifiers> <bonuses>
  } }` (modifiers written in the trait, as in vanilla
  `country_leader/00_traits.txt`); other kinds →
  `common/unit_leader/<mod_id>_traits.txt` (merge depth 1): `leader_traits
  = { <id> = { type = land|corps_commander|field_marshal|navy|all
  trait_type = personality_trait <skill>_skill = N modifier = { … } } }`
  (fields of the `unit_leader/00_traits.txt` header). Loc `<id>`,
  `<id>_desc`. **E1321**: skills or `traitType` on a country leader trait,
  bonuses on a unit leader trait. The role enums take the mod's traits of
  a fitting kind (`[[enum]] declared`, §4.6): `LeaderTrait` (country
  leaders, advisors) `countryLeader`; `CorpsCommanderTrait` `land`,
  `corpsCommander`, `anyUnitLeader`; `FieldMarshalTrait` `land`,
  `corpsCommander`, `fieldMarshal`, `anyUnitLeader` (field marshals take
  corps commander traits, as in the game); `NavyLeaderTrait` `navy`,
  `anyUnitLeader`. The roles' `traits` are `List<LeaderTrait>`,
  `List<CorpsCommanderTrait>`, `List<FieldMarshalTrait>`,
  `List<NavyLeaderTrait>`.
- `opinionModifier` (`name id prefixed`, `defines OpinionModifier`;
  fields `name`, `value: Int`, `decay: Fixed = 0`, `days`/`months`/`years:
  Int = 0`, `trade: Bool = false`, `min: Int = -200`, `max: Int = 200`,
  `target: Bool = false`) → `common/opinion_modifiers/<mod_id>_opinion_modifiers.txt`
  (merge depth 1): `opinion_modifiers = { <id> = { value = N decay = X
  days|months|years = N trade = yes min_trust = N max_trust = N target =
  yes } }` (the keys of the game's `00_opinion_modifiers.txt` header and
  vanilla's second `guarantee`); `decay`, the timer, `trade`, `target` and
  `min`/`max` at their defaults are left out. Loc `<id>`. **E1380**: more
  than one of `days`, `months`, `years`. **W1380**: `value = 0`.
- `ideology` (`packs/hoi4/lib/ideology.march`, hook `ideology`; two
  schemas). New: `name id prefixed`, `defines Ideology`; fields `name`,
  `noun`, `desc` (Strings), `colour: List<Int>` (`rgb(r, g, b)`, a pack
  `comptime fn`), `canHostGovernmentInExile`, `canCollaborate`,
  `canBeBoosted = true`, `warImpactOnWorldTension = 0.25`,
  `factionImpactOnWorldTension = 0.1` (the game's non-aligned values),
  `ai: IdeologyAi = neutral`, `aiWantedUnitsFactor = 1`,
  `aiGiveCoreStateControlThreshold = 0`, `factionNames: List<String>`;
  blocks `rules: map Ident -> Bool`, `modifiers`, `factionModifiers`
  (modifier blocks); children `subIdeology` (`name id prefixed`, `defines
  SubIdeology`; `name`, `desc`, `canBeRandomlySelected = true`) and
  `party` (`name object Country`; `name`, `long`), both hook
  `ideologyPart` (empty output). Written as 1.20's `00_ideologies.txt`
  writes an ideology: `<id> = { types = { <sub> = { can_be_randomly_selected
  = no } } dynamic_faction_names = { "<id>_faction_1" } color = { r g b }
  rules = { can_create_factions = yes … } can_host_government_in_exile =
  yes war_impact_on_world_tension = X faction_impact_on_world_tension = Y
  can_collaborate = yes can_be_boosted = no modifiers = { … }
  faction_modifiers = { … } ai_<x> = yes ai_ideology_wanted_units_factor
  = X ai_give_core_state_control_threshold = N }` (Bools at their game
  default, a factor of 1 and a threshold of 0 are left out). Where it goes
  is `pack.toml [ideologies] own_file`: `false` (default; works whether or
  not the game merges a mod's own ideologies file, which the language gaps
  2 plan's Task 0 tests in game) → a `FilePatch` with
  `PatchTarget::File("common/ideologies/00_ideologies.txt")`, one step
  `within ["ideologies"]`, `Raw([<id> = { … }])`; `true` →
  `common/ideologies/<mod_id>_ideologies.txt` (merge depth 1:
  `ideologies = { … }`). Loc `<id>`, `<id>_noun` (`name` when empty),
  `<id>_desc`, the per-ideology modifiers' `<id>_drift` ("Daily <noun>
  Support"), `<id>_acceptance` ("Acceptance of <name> Diplomacy"),
  `<id>_drift_from_guarantees` ("Foreign <noun> Growth from Guarantees"),
  `<id>_faction_<n>`, each sub-ideology's `<sub>`/`<sub>_desc`, party
  names `<TAG>_<id>_party`/`<TAG>_<id>_party_long` (`name` when `long` is
  empty). Icon `icons/ideologies/<Name>.png` → `GFX_ideology_<mod_id>__<Name>_group`
  in `interface/<mod_id>_ideologies.gfx` (texture
  `gfx/interface/ideologies/<mod_id>/`): the sprite of `ideology <Name>`
  (the game's naming, `interface/countrypoliticsview.gfx`; an `@id`-pinned
  ideology needs the icon's name to match its id). Extend (`form extend`,
  `name object GameIdeology`, `body: patch`; the same fields without the
  texts and faction names, the same blocks, child `subIdeology`) →
  `FilePatch` with `PatchTarget::Holder { dir: "common/ideologies", path:
  ["ideologies", X] }` (so in the default mode new and changed
  ideologies share one patched `00_ideologies.txt`), steps within
  `["ideologies", X]`: `Set ["color"]`, `Set [<key>]` per field given,
  `ai` removes the other `ai_*` keys and sets its own, `Set ["rules",
  k]`, `Set ["modifiers", k]`, `Set ["faction_modifiers", k]`, `Set
  ["types", <sub id>]` per new sub-ideology; everything else is kept.
  **E1360** colour missing or not three values 0–255; **E1361** a new
  ideology or sub-ideology whose key, or MARCH name (its key without the
  mod prefix), is one of the game's (`BuildContext::objects`
  `PartyIdeology`/`SubIdeology`; clashes between the mod's own are
  E0203/E0701); **E1362** a `rules` name that is not an `IdeologyRule`
  (help: the MARCH name of a game key, or the closest); **W1360** a new
  ideology without sub-ideologies. The mod's ideologies are values of
  `Ideology` (`hasGovernment(Monarchism)`, `government == Monarchism`)
  and `PartyIdeology` (a setup's `ruling`, `popularity`), its
  sub-ideologies of `SubIdeology` (a country leader's `ideology`).
- `technology` (`packs/hoi4/lib/technology.march`; hook `technology`,
  `replaces_loc`). New: `name id prefixed`, `defines Technology`; fields
  `name`, `desc = ""`, `hidden = false`, `folder: Ident`, `x`/`y: Int = 0`
  (`y` from 1900 on is a year: the folder's row for it, `TechFolder`
  prop `rows`), `cost: Fixed = 1`, `year: Int = 1936`, `after:
  List<Technology>`, `categories: List<ResearchCategory>`, `enables:
  List<EquipmentType>`, `enablesUnits: List<SubUnit>`,
  `enablesEquipmentModules: List<EquipmentModule>`, `xor`/`dependencies:
  List<Technology>`, `aiWeight: Fixed = 1`; blocks `afterCost` (`map
  Technology -> Fixed`, the path's `research_cost_coeff`, default 1),
  `enablesBuildings` (`map Building -> Int`), `modifiers`,
  `onResearchComplete` (effect in Country); clauses `allowed`,
  `allowBranch`; children `stats for <sub-unit or unit category> { … }`
  (construct `stats`, `name none`, `body: patch`, typed stat fields,
  e.g. `softAttack: Fixed(Percent)`, `maxOrganisation: Fixed`; hook
  `bonus` → empty). → `common/technologies/<mod_id>_technologies.txt`
  (merge depth 2): `technologies = { <id> = { enable_equipments
  enable_subunits enable_equipment_modules enable_building = { building
  level } <modifiers> <stats target> = { <key> = v … } dependencies = {
  t = 1 } XOR allow allow_branch research_cost start_year folder = { name
  position = { x y } } categories on_research_complete ai_will_do = {
  factor } } }`; empty lists and blocks are left out. Loc `<id>`,
  `<id>_desc`. Each `after` (and `afterCost` key) adds `path = {
  leads_to_tech = <id> research_cost_coeff = c }` to the predecessor: in
  the mod's file for the mod's own technology (`BuildContext::is_declared`),
  else as a `Holder` patch of the game technology (§8.1). Icon
  `icons/technologies/<Name>.png` → `GFX_<id>_medium`
  (`interface/<mod_id>_technologies.gfx`).
  Extend (`extend technology <Technology> { … }`, `form extend`, `body:
  patch`): `cost`, `year`, the lists (`+=`/`-=`/`=`), `dependencies`,
  `xor`, `enablesBuildings` (`+=`/`=`), `modifiers { … }` (key by key),
  `modifiers -= [name]`, `stats for X { … }` (key by key), the clauses,
  `onResearchComplete`, `aiWeight`, `after += [T]` (a path to `T`) →
  `PatchStep`s within `["technologies", <tech>]` of a `Holder` patch.
  **E1350**: no `folder` on a technology that is not `hidden` (or one the
  game lacks). **E1351** (`check_all`): no chain of `after` reaches a
  `VisibleTechnology` of the technology's folder (without game data any
  game technology counts); the help names up to three shown technologies
  of the folder. **E1352**: an `after` cycle. **E1353**: `stats for` with
  no target or one that is not a `SubUnit`/`UnitCategory`. **E1354**: a
  year the folder has no row for (help lists its years). **E1355**:
  `after =`/`after -=` or `enablesBuildings -=` in an extend. **W1350**:
  two technologies (the mod's, or the mod's and the game's) on one cell.
  **W1351**: a year without game data (written as row 0).
- `option`, `focus`, `decision`, the character roles (hook
  `characterRole`), the bonus children (hook `bonus`) → empty output
  (lowered by their parent).
- `test`, `expect` → empty output: tests never reach a normal build. Debug
  builds call **`testRunner`** once (`checks.toml [tests]`, contract 4 §5)
  with a synthetic declaration (`generated_id` = `<mod_id>_tests.1`, field
  `run` = run ID, children = every `test` in source order) →
  `events/<mod_id>_tests.txt`: `add_namespace = <mod_id>_tests` and a
  `country_event` with `id`, `hidden = yes`, `is_triggered_only = yes` and
  `immediate = { log = "MARCH_TEST BEGIN <run>" … log = "MARCH_TEST END <run>" }`.
  Per test, in a `<TAG> = { … }` block when it has a `for` target (else in
  the scope the event is fired for): the `setup` effects, then per expect
  `n` (from 1) `if = { limit = { <expect> } log = "MARCH_TEST <test id> <n>
  PASS" } else = { log = "MARCH_TEST <test id> <n> FAIL" }`. Fields are
  separated by spaces because the 1.20 `log` documentation reserves
  `category|log`; `log` prints to game.log. A test without `expect` is
  E1315. Run in game with the console command `event <mod_id>_tests.1`
  (`event`: "Arguments: event id, <Target Country Tag>"; the tag only
  matters for tests without a `for` target).
- **Preview** (`march_hoi4::preview::focus_tree_preview`, `Hoi4Pack::preview`
  for `focusTree`): positions from the same code path as the hook (so equal
  to the written `x`/`y`, `@layout` included; layout errors E1312–E1314
  as in lowering); label = `<focus id>.name` loc entry, else the `name`
  text, else the focus ID; tooltip = `desc`; icon = the written `GFX_…`;
  cost = `time` in days; one edge per `prerequisite` member (`group` = block
  index); one exclusive edge per pair; references to focuses outside the
  tree are not drawn. Title = the tree's name (generated ID after `__`).

Hooks lower blocks and clauses with `march_codegen::{lower_effects,
lower_trigger}`.

**Startup effects** (`pack.toml [startup]`, `extend var` defaults):
`common/on_actions/<mod_id>_on_actions.txt` with `on_actions = { on_startup
= { effect = { every_country = { set_variable = { m__readiness = 0.1 } }
every_state = { … } } } }`. `on_startup` is listed in the 1.20
`common/on_actions/_documentation.md`; vanilla sets starting variables
there (`00_on_actions.txt`: `set_variable = { RAJ_agrarian_society_value =
-0.70 }`) and appends to arrays there without a guard, so it runs once per
new game, not when a save is loaded. `every_country` and `every_state`
(scopes `any`, 1.20 effects documentation) are the scopes' `every_effect`;
`every_character` is country-scoped, so `Character` has none (E0311).
on_actions blocks from several files are all run (vanilla has
`on_startup` in 15 files), so the mod's file adds to the game's.

**Generated layer and version**: `installed_version` = `rawVersion` from
`launcher-settings.json`; `new_game_version(Some("1.20.0.0"))` = `"1.20.*"`
(first two parts), `None` → `pack.toml` `default_game_version`; the
generated layer is §3's `sync_generated`. `steam_app_id` from `pack.toml`.

**Assets** (`asset_spec`):

| Folder in `icons/` | Texture (`.dds`, `DxtAuto`) | Sprites |
|---|---|---|
| (any other) | `gfx/interface/<mod_id>/<name>.dds` | `interface/<mod_id>_icons.gfx`: `GFX_<name>` |
| `focus/` | `gfx/interface/goals/<mod_id>/<name>.dds` | `interface/<mod_id>_goals.gfx`: `GFX_<name>`; `interface/<mod_id>_goals_shine.gfx`: `GFX_<name>_shine` |
| `ideas/` | `gfx/interface/ideas/<mod_id>/<name>.dds` | `interface/<mod_id>_ideas.gfx`: `GFX_idea_<name>` |
| `decisions/` | `gfx/interface/decisions/<mod_id>/<name>.dds` | `interface/<mod_id>_decisions.gfx`: `GFX_decision_<name>` |
| `decision_categories/` | `gfx/interface/decisions/categories/<mod_id>/<name>.dds` | `interface/<mod_id>_decision_categories.gfx`: `GFX_decision_category_<name>` |
| `portraits/` | `gfx/leaders/<mod_id>/<name>.dds` | `interface/<mod_id>_portraits.gfx`: `GFX_<name>` (character `portrait = <key>`; 156 × 210 like the game's) |
| `ideologies/` | `gfx/interface/ideologies/<mod_id>/<name>.dds` | `interface/<mod_id>_ideologies.gfx`: `GFX_ideology_<name>_group` (`icons/ideologies/Monarchism.png` is the icon of `ideology Monarchism`, whose id is the same `<name>`) |

Textures are `DxtAuto` (`march_assets::dds::DdsFormat`): DXT1 (BC1) when
every pixel is opaque, else DXT5 (BC3), no mipmaps, header like the game's
own (`gfx/interface/naval_deploy_button.dds`: FourCC, `LINEARSIZE` = block
data size, caps `0x1000`). HOI4 1.20 loads such textures in its interface
(`gfx/interface/*.dds`: 26 DXT1, 25 DXT5, sides not multiples of 4 such as
the 45 × 45 DXT5 `archipelago_icon.dds`); vanilla's own goal and idea icons
are uncompressed, which MARCH still offers (`Bgra8`). Other formats:
`Bgra8` (A8R8G8B8, lossless), `Dxt1`, `Dxt5`; blocks are encoded with
`texpresso` (cluster fit, colour weighted by alpha) and tested against an
independent decoder (`bcdec_rs`).

`<name>` is the generated name (`<mod_id>__<path parts>`). The shine sprite
is the game's standard focus shine: `effectFile = "gfx/FX/buttonstate.lua"`,
two `animation` blocks (`animationmaskfile` = the texture,
`animationtexturefile = "gfx/interface/goals/shine_overlay.dds"`,
`animationrotation` -90 and 90, `animationlooping = no`, `animationtime =
0.75`, `animationdelay = 0`, `animationblendmode = "add"`, `animationtype =
"scrolling"`, `animationrotationoffset = { x = 0 y = 0 }`,
`animationtexturescale = { x = 1 y = 1 }`), `legacy_lazy_load = no`.
Flags (`flags/BEL.png`): TGA, bottom-left origin, `gfx/flags/` 82×52,
`gfx/flags/medium/` 41×26, `gfx/flags/small/` 10×7; aspect tolerance 0.02.

**Reload hint** (`march watch`, `march-cli/src/packs.rs`): only commands
listed in the 1.20 `documentation/console_commands_documentation.md`:
`gfx/` → `reload_textures` (alias `rt`), `interface/` → `reloadinterface`,
`common/technologies/` → `reloadtechnologies`, `history/units/` →
`reloadoob <TAG>`. The console documents no command that reloads
localisation or other script files (`reload <file>`/`reloadloc` do not
exist there), so other changes get a "restart the game" line.

**Install detection**: the Steam folders per OS
(`march_gamepack::platform::steam_roots`: Linux `~/.local/share/Steam`,
`~/.steam/steam`, Flatpak and Snap; macOS `~/Library/Application
Support/Steam`; Windows the registry's `SteamPath`/`InstallPath`, then
`%ProgramFiles(x86)%\Steam` and `%ProgramFiles%\Steam`) and every library in
their `steamapps/libraryfolders.vdf`; the game folder is recognised by
`launcher-settings.json`. `platform::launch_game(app_id)` starts a game
through Steam (Linux `steam -applaunch <id>`, else `xdg-open
steam://rungameid/<id>`; Windows `cmd /C start "" steam://rungameid/<id>`;
macOS `open steam://rungameid/<id>`).

**Map** (`map_source`, `march_hoi4::map`): file names from
`map/default.map` (`definitions`, `provinces`, `adjacencies`, `continent`;
defaults `definition.csv`, `provinces.bmp`, `adjacencies.csv`,
`continent.txt`). `definition.csv` lines `id;r;g;b;type;coastal;terrain;continent`
(`sea`/`lake`/else land; `true`/`false`); id 0 is skipped. `adjacencies.csv`:
the header and lines not starting with a number are skipped, a line with
`From = -1` ends the list; `impassable` → `Impassable`, other types
(`sea`, empty) → `Crossing`; `Through` `-1` → none. `continent.txt`
`continents = { … }`. States from `history/states/*.txt` `state = { id
name manpower state_category impassable provinces history }`: `history`
entries `owner`, `controller`, `add_core_of`/`remove_core_of`,
`add_claim_by`/`remove_claim_by`, `buildings` (`name = level`, `<province>
= { name = level }`), `victory_points = { province value … }`; dated blocks
(`1939.1.1 = { … }`) on or before **1936.1.1** are applied in date order
after the undated entries, later ones are ignored. Regions from
`map/strategicregions/*.txt` (`strategic_region = { id name provinces }`).
Countries: `common/country_tags/*.txt` up to `dynamic_tags` (as game data),
colour `color = { r g b }`, `rgb { … }` or `hsv { h s v }` (0–1) from
the tag's `common/<file>`, overridden by `common/countries/colors.txt`
`TAG = { color = … }`. Names from the English localisation: state and
region `name` keys, countries `<TAG>` else `<TAG>_DEF`, else the key/tag.
`wrap_x = true` (the map wraps east–west). Inputs for the cache key:
`launcher-settings.json`, those map files, `map/strategicregions`,
`history/states`, `common/country_tags`, `common/countries`,
`localisation/english`. 1.20 on the development machine: 13413 provinces,
1081 states, 364 countries, 304 regions, no warnings; cold load 0.5 s,
warm (cache hit) 0.14 s in release (`crates/march-hoi4/tests/map.rs`,
ignored test `real_install_timings`).

**Install detection**: the default Steam folders per OS and every library in
`steamapps/libraryfolders.vdf`; the game folder is recognised by
`launcher-settings.json`.

**Starting armies** (Studio part 4, track C; `packs/hoi4/lib/army.march`,
`crates/march-hoi4/src/army/`). `army` is a child of a country `setup`
(also inside its `at <date>`, `withDlc "…"`, `withoutDlc "…"` sections);
the setup hook lowers it. Pinned constructs and field names (the Studio's
army editor builds on these):

| Construct | Name | Fields (default) | Children / blocks |
|---|---|---|---|
| `army` | none | — | `template`, `division`, `airWing`, `production` (many); `paradox { }` → land file before the divisions |
| `template` | text (how divisions refer to it) | `name: String` (`""` = the key), `regiments: List<List<SubUnit>>` (columns, each top to bottom), `support: List<SubUnit>` (`[]`), `namesGroup: Ident` (none) | `paradox { }` → inside `division_template` |
| `division` | text optional (`division "1e Inf" { … }` / `division { … }`) | `template: Ident`, `at: Province` (land), `experience: Percent` (0%), `equipment: Percent` (100%), `manpower: Percent` (100%), `nameOrder: Int` (0 = none) | `paradox { }` → inside `division` |
| `airWing` | none | `at: State`, `equipment: EquipmentType`, `amount: Int`, `name: String`, `creator: Ident`, `design: String` (`version_name`), `owner: Ident` | `ace { paradox { … } }`, `paradox { }` → inside the wing |
| `production` | none | `equipment: EquipmentType`, `factories: Int` (1), `progress: Percent` (0%), `efficiency: Int` (0 = not written), `creator: Ident`, `design: String`, `manufacturer: Ident` (`mio:<id>`), `amount: Int` (0), `name: String` | `paradox { }` → inside `add_equipment_production` |

Enum `SubUnit` (`data/overlay/army.toml`): land sub-units of
`common/units/*.txt` (those with a `group`), prop `group`. `SubUnit` and
`EquipmentType` objects carry prop `dlc` (`"; "`-separated DLC names) when
only a DLC unlocks them: technology `allow` / `allow_branch` `has_dlc` gates
(inherited along `path.leads_to_tech`, an item needing what every
technology enabling it needs) plus designer equipment (`_airframe` By Blood
Alone, `_chassis` No Step Back, `ship_hull_` Man the Guns). Equipment made by
`duplicate_archetypes` (`small_plane_cas_airframe_0`) is listed.

Output per army: `history/units/<mod>_<TAG>[_<y>[_<m>_<d>]][_<dlc slug>|_no_<dlc slug>].txt`
(land: templates, the army's `paradox`, `units`, `instant_effect` with the
production lines) and `…_air.txt` (`air_wings = { <state> = { <equipment> =
{ owner amount creator version_name } name ace } }`, wings in order, a run of
wings at one state in one block). The country history file
(`FilePatch` target `Country(TAG)`), per part — land (`set_oob`, `oob`)
when the army has templates, divisions, production or `paradox`; air
(`set_air_oob`) when it has wings; a part it lacks stays the game's:
setup-level army → `Remove` of the part's keys (top level and every DLC
branch, carried past later date blocks) then `Raw` `set_oob` /
`set_air_oob`; `withDlc` / `withoutDlc` → `Raw` `if = { limit = { has_dlc
= "X" } … }` (`NOT = { … }`), carried; `at <date>` → `AppendDateBlock`,
carried from that date. Rust: `army::setup_armies(input, tag)` (files,
`PatchStep`s, warnings), `army::lower_army`, `army::read_army_start`,
`army::import_army(start, country_nodes, at)` / `import_army_from_install`
(MARCH text of the game's all-DLC army; lossless: build → read gives the
same `ArmyStart`, all 1.20 countries at 1936 and 1939). The Studio's army
editor reaches these through two `GamePack` hooks that default to `None`:
`army_start(install, tag, at)` for the game's army, shown read-only, and
`import_army(install, tag, at)` for "Edit the army".

Diagnostics: **E1340** template over 5 columns, 5 rows or 5 support
companies; **E1341** unknown template, two templates with one key or one
game name; **E1342** DLC-only sub-unit / equipment outside `withDlc` that
the mod's `requires_dlc` doesn't list (names the DLC); **E1343** a second
army for the same players and date; **E1344** a statement other than
`paradox { }` in an army part; **W1340** no game data (sub-units and DLC
not checked).

## 8. Paradox script reader

`march_pdx::reader` (game-agnostic, for packs and the conflict checker):

- `read_script(text, file) -> (Vec<PdxNode>, Vec<Diagnostic>)`: `key = value`,
  `key < value` (`<= >= != ==`; `?=` reads as `=`), blocks, bare list items,
  quoted strings (`\"`, `\\` unescaped), `#` comments, BOM, CRLF. Words
  become `Int`, `Fixed` (≤ 3 decimals) or `Ident` (dates, `yes`, tags,
  `@name`). Script constants `@name = …` are skipped. `color = rgb { … }`
  reads as `color = rgb` plus a bare block. Never panics, never stops early:
  E1301 unmatched `}` (skipped), E1302 unclosed `{` (closed at end of file),
  E1303 unterminated string (ends at the line end), E1304 operator without
  key or value. All are errors; callers reading third-party files decide
  whether to warn and skip (spec §8.2). Nodes carry no spans.
- `read_loc(text, file) -> (language, entries, diagnostics)`: `l_<lang>:`
  header, ` key:0 "text"` (version optional; `\"`, `\\`, `\n` unescaped;
  inner unescaped quotes tolerated), E1305 for malformed lines.
- `read_script_verbatim(text, file)`: `read_script` for a file that is
  written back whole (a patched game file, §8.1): script constants are kept
  as nodes keyed `@name`, and quoted keys keep their quotes (stored quoted
  in `PdxNode::key`). Comments and layout are not kept; `?=` still reads as
  `=`. Values, operators and order survive `write_script`.

### 8.1 Patching a game file

`march_pdx::patch` (game-agnostic; Studio part 4, spec
`2026-12-02-march-studio-part4-setup-design.md` §2–3, §7). A pack turns a
setup into `PatchOp`s and applies them to the game's own parsed file; the
complete file is written back under the same name. What a DLC condition is,
is the pack's: `trait CondEval { is_dlc_branch(limit), takes(limit) }`
(the implementation carries the previewed DLC set).

- **Scopes.** `Set`, `RemoveItem`, `Remove` reach the top level and the
  body of every member of a *DLC chain*, recursively: an `if = { … }` with
  its `else_if` siblings and `else`, when any `if`/`else_if` `limit` is a
  DLC condition. Non-DLC `if`s and date blocks are not reached. `if`,
  `else_if`, `else`, `limit` and path keys compare case-insensitively.
- **New top-level content** (Set of a key the file never sets, AddItem
  without an existing key, `Raw`) goes before the first top-level date
  block, else at the end.
- `Set { path, value }`: replaces the value (operator kept) everywhere in
  scope; nested paths (`["set_politics", "ruling_party"]`) walk the parent
  blocks of every scope. Set nowhere: the missing part goes under the last
  top-level block of the longest existing prefix, else new content.
- `RemoveItem { path, item }`: a scalar `key = item` goes; inside
  `key = { … }` bare items equal to `item` and a keyed child named `item`
  go; a block this empties goes. `Ident`/`Str` of the same text are equal.
  Nothing removed → `PatchNote` "the game file doesn't have …" (Track B turns
  it into the warning).
- `AddItem { path, item }`: top level only, unconditional; appended to the
  last top-level list at `path`, else `key = item` after the last scalar
  `key = …`, else new content; nothing if already there at top level.
- `Remove { path }`: every node at `path` in scope; an emptied parent block
  goes. Nothing removed → note.
- `AppendDateBlock { date, nodes }`: after the last top-level block of that
  date (numeric compare), else before the first later one, else after the
  last date block, else at the end.
- `Raw(nodes)`: new top-level content, in order.
- `RemoveEverywhere { path, first }`: every node at `path` wherever it is,
  at top level, in every date block and in every `if`/`else_if`/`else`
  whatever its condition, at any depth; with `first`, only blocks whose
  first bare item is `first` (`victory_points = { 6560 5 }`). Emptied
  blocks go, date blocks too. For something leaving the file entirely,
  history included (a province moving to another state). No note.
- `drop_later_resets(nodes, path, from)`: removes `path` from every date
  block later than `from`, inside any `if`/`else_if`/`else` there too
  (whatever the condition); emptied parent blocks go, the date block stays;
  one note per removal: "the game changes this again on <date> — your value
  is kept".
- `view(nodes, at, cond)`: top-level nodes, then every date block ≤ `at` in
  date order (file order for equal dates), DLC chains whose every limit is a
  DLC condition replaced by the first member `cond.takes` (`else` always),
  without its `limit`; other chains kept whole.
- Dates are 3 or 4 dot-separated integers (`1939.1.1`, `1936.1.1.12`).
- Untouched nodes are never rebuilt: `write_script` of the patched tree
  differs from the original only where an op changed something.

`march_build::mods::game_file_layers(install, variant_mods, rel)`: the file
`rel` as it stands after a variant's `[mods]` — the last mod (in order) that
has it, else the install's, else `None`; a mod whose `descriptor.mod` has
`replace_path` equal to `rel`'s folder hides the layers before it (that
folder only).

`march_build::mods::game_folder_layers(install, variant_mods, dir)`: the
script files (`.txt`) of game folder `dir` as the game loads them after a
variant's `[mods]`: (relative path, file), by file name; a mod's file
replaces the game's (or an earlier mod's) file of the same name, and a mod
whose `replace_path` equals `dir` hides the files before it. Subfolders are
not included.

**Which file a `FilePatch` changes** (`march_ir::ir::PatchTarget`):

| Target | File |
|---|---|
| `Country(tag)` / `State(id)` | `StartData::country_file` / `state_file` (§8.2), after the variant's mods |
| `Holder { dir, path }` | the first file of `game_folder_layers(dir)` (load order) whose top level holds the block at `path` — `dir = "common/technologies"`, `path = ["technologies", "infantry_weapons1"]`: the file defining that technology |
| `File(rel)` | exactly `rel` (`common/ideologies/00_ideologies.txt`), after the variant's mods |

A `Holder` is how a hook lowers `extend <construct> <game object>`
(contract 1 §9.2) and a change to a game object made by a new one (a new
technology's `path` on the game tech it follows): the hook knows the
object's folder and key, not its file. Steps of a `Holder` patch name their
`within` from the top of the file, usually the holder path itself
(`["technologies", "infantry_weapons1"]`); where a key repeats at one level
(two top-level `technologies = { … }` blocks), `within` walks into the one
that holds the rest of the path.

**Grouping.** `march_build::game_patch::patched_files(patches, pack, env)`
resolves every patch, then applies all patches that resolve to the same
file, in declaration order, to **one** parse of it and writes it once
(files in the order of their first patch). Two `extend`s of objects in one
game file and a new object's change to that file therefore end up in one
output file with all their changes.

Diagnostics of the build: **E0909** no game install (any target), or no
`StartData` for a `Country`/`State` target; **E0910** the target does not
exist — for a `Holder` "the game has no `infantry_weapons99` to change in
common/technologies" ("the game and this variant's mods have …" with
`[mods]`), for a `File` "the game has no `<rel>` to change"; **W0904** a
`-=` that removes nothing; **W0905** (states) a likely-mistaken owner
change. A `Holder` / `File` target needs no `StartData`; without it DLC
branches are not told apart (`NoDlc`).

#### `form extend` (construct schemas)

A pack makes a construct extendable by declaring a second schema for the
same keyword with `form extend` (contract 1 §8.4):

```
construct technology {            // new technologies
    name id prefixed
    …
    lower with hook "technology"
}

construct technology {            // extend technology infantry_weapons1 { … }
    form extend
    name object Technology
    body: patch
    field cost: Fixed
    …
    lower with hook "technology"
}
```

`form extend` needs `name object T` and `body: patch` (**E0615**). The
registry (`ConstructRegistry`) keeps the two apart: `resolve` /
`resolve_named` return plain schemas only, `resolve_extend` the extend one,
`resolve_form(ns, keyword, DeclForm)` either; `iter()` yields a keyword's
plain schemas first. The hook receives `IrDecl::form` (`DeclForm::Plain` /
`DeclForm::Extend`) and returns `LoweringOutput::patches` for an extend
(usually `PatchTarget::Holder`).

### 8.2 Starting positions: `StartData` and setups

`GamePack::start_data(install) -> Option<Box<dyn StartData>>`
(`march_gamepack::start`, game-agnostic): what a pack can read about the
start of a game.

- `dlcs()` — every DLC the game knows, owned or not; `bookmarks()` — start
  dates, earliest first; `country_file(tag)` / `state_file(id)` — the file
  (relative to the install) holding a country's start or a state's setup;
  `read_country(nodes, at, dlc)` / `read_state(nodes, at, dlc)` — plain
  data (`CountryStart`, `StateStart`) for a player with `dlc` at `at`.
- `read_country_start(tag, nodes, at, dlc)` (default: `read_country`) —
  also what lives in other files (the starting army).
- `conditions(dlc: Option<&DlcSet>) -> Box<dyn CondEval>` (default: no DLC
  branches) — the pack's DLC conditions for `apply` / `view`.
- `CountryStart::value_text(field)` / `StateStart::value_text(field)` —
  a setup field's value as MARCH writes it (`stability` → `70%`,
  `politics.ruling` → `democratic`), for "game: …" hovers and the Studio.

**HOI4** (`crates/march-hoi4/src/start.rs`): DLC names from
`dlc_metadata/dlc_info/*.txt` (`dlcs = { dlcNNN = { name = "…" } }`);
bookmarks from `common/bookmarks/*.txt` (`bookmark = { name date }`, the
hour dropped); `history/countries/<TAG> - *.txt`, `history/states/<id>-*.txt`.
A `limit` is a DLC branch when it tests `has_dlc`, also inside `NOT` / `OR` /
`AND` (any case); other conditions in it count as true when evaluating.
The readers follow the effects in order (`add_ideas` / `remove_ideas`,
`set_technology`, `set_politics`, `set_popularities` in percent points,
`recruit_character` / `promote_character`, `give_guarantee`,
`set_autonomy`, `create_faction_from_template` / `add_to_faction`,
`set_country_flag`, `set_variable`; state `owner`, `controller`,
`add_core_of` / `remove_core_of`, claims, `buildings` with province
blocks, `victory_points`, `manpower`, `state_category`, `resources`).

**Setups** (`packs/hoi4/lib/setup.march`, hook `"setup"`): a country or
state `setup` lowers to one `FilePatch`:

| MARCH | country file |
|---|---|
| `capital`, `stability`, `warSupport`, `researchSlots`, `convoys` | `Set` `capital`, `set_stability`, `set_war_support`, `set_research_slots`, `set_convoys`, carried forward |
| `leader = X` | `AddItem recruit_character X`, `Set promote_character X` |
| `recruit`, `spirits`, `flags` `+=` / `-=` / `=` | `AddItem` / `RemoveItem` / `Remove`+`AddItem` on `recruit_character`, `add_ideas`, `set_country_flag` |
| `research += [x]` / `-= [x]` | `Raw set_technology = { x = 1 }` / `RemoveItem set_technology x` |
| `variables { x = v }` (`+=`, `-=`) | `Raw set_variable` (`add_to_variable`, `subtract_from_variable`) |
| `politics { ruling, lastElection, electionFrequency, electionsAllowed }` | `Set set_politics.*`, carried forward |
| `politics { popularity { i = p } }` | `Set set_popularities.i` (percent points), the whole block carried forward |
| `diplomacy { guarantee }` | `AddItem` / `RemoveItem give_guarantee` |
| `diplomacy { puppet += [X] }` | `Raw set_autonomy = { target = X autonomous_state = autonomy_puppet }` |
| `diplomacy { overlord = X; autonomy = A }` | `Raw X = { set_autonomy = { target = TAG autonomous_state = A } }` |
| `diplomacy { joinFaction = X }` | `Raw X = { add_to_faction = TAG }` |
| `diplomacy { opinion { X += n } }` | `Raw add_opinion_modifier = { target = X modifier = <mod>_setup_TAG_X }` + `common/opinion_modifiers/<mod>_setup_opinions.txt` |
| `diplomacy { opinion { X += M } }` (an opinion modifier, the mod's or the game's; `-=`) | `Raw add_opinion_modifier = { target = X modifier = M }` (`remove_opinion_modifier`) |
| `diplomacy { faction { template, name, members } }` | `Raw create_faction_from_template = { template name = <mod>_setup_TAG_faction }` + `add_to_faction` per member (default template `faction_template_generic`) |
| `withDlc "D" { … }` / `withoutDlc` | `Raw if = { limit = { has_dlc = "D" } … }` (`NOT`) with the entries as history effects |
| `at D { … }` | `AppendDateBlock D` with the entries as history effects; its sets carried forward from `D` |
| `army { … }` | the army hook (track C), same `FilePatch` |

State setups: `owner` (and `controller` = owner unless given), `controller`,
`cores` / `claims` (`add_core_of` / `add_claim_by`, `remove_…` inside
sections), `buildings { b = n }` (`Set buildings.b`),
`provinceBuildings Province(p) { b = n }` (`Set buildings.p.b`),
`victoryPoints { Province(p) = v }` (`Raw victory_points = { p v }`, after
the game's, so it wins) — all `within ["state", "history"]`; `manpower`,
`category` (`state_category`), `resources { r = n }` — `within ["state"]`
(not allowed inside `at` / `withDlc`). Errors E1322.

**The build** (`march_build::game_patch`): for each `FilePatch`,
`StartData::country_file` / `state_file` → `game_file_layers(install,
variant_mods, rel)` → `read_script_verbatim` (BOM kept) → each step's op on
its `within` block with `conditions(None)`, then `drop_later_resets` of its
`carry` paths → `write_script`, headed by `# Patched by MARCH from the
<pack> game file `<rel>`, game version <v>.`, written to `<mod>/<rel>`.
E0909 without install or `StartData`, E0910 without the file, W0904 for a
`RemoveItem` note, W0905 when the owner changed (at the first bookmark,
every DLC) to a country without a core while the state was a core of the
previous owner.

### 8.3 States and provinces (HOI4, Studio part 5)

Spec `2026-12-03-march-studio-part5-states-design.md`. Three constructs of
`packs/hoi4/lib/setup.march` share hook `"setup"`, because which state a
province is in is decided for the whole build at once:

- `setup State(n) { provinces += [Province(p)]; provinces -= [...] }` —
  moves provinces into / out of a game state. `provinces = [...]` and
  `provinces` inside `at` / `withDlc` are E1397; a `setup` of one of the
  mod's new states is E1398 (its setup goes in its `state`).
- `state Kempen { name; provinces; category; … }` — a new state
  (`name ident`, `adds object State numbered`, §5): numbered after the
  game's highest state, named by its MARCH name wherever a `State` is
  expected; everything a state setup takes, plus `name` (`STATE_<id>`) and
  `provinces`.
- `province Province(p) { terrain = t }` — a province's terrain (enum
  `Terrain`: `common/terrain` `categories`).

**Layout** (`crates/march-hoi4/src/states_layout.rs`): from the game's
assignment (`history/states`, read through `BuildContext::game_files`), a
province named in a new state or a `+=` goes there; a `-=` takes it out
(and must be named elsewhere, unless it is a lake). A province in no game
state (most lakes) can be added to a state the same way. Checked in
`check_all`: E1390–E1396, E1399, E1323, E1324, W1390–W1393 (contract 4):
a `-=` of a province the state does not hold (W1392, naming where it is),
`-=` in a new state (E1399), a new state without `name` (W1393: its MARCH
name becomes `STATE_<id>`), terrain of the wrong kind (E1323: water
categories, `is_water = yes` in `common/terrain` or used by the
definitions' sea and lake provinces, only on sea and lake provinces),
victory points or province buildings given in a state for a province that
ends in another (E1324), a state left with or made of only lakes (E1392,
E1393: the game has none, and nothing could be built or moved there; every
land province is in a game state, so every state then has a state to copy
building positions from). W1390 compares groups of touching provinces with
the game's: a game state the game already splits (islands) warns only when
the mod splits it further. The map
(`map/default.map`, the definitions, `provinces.bmp`, adjacencies) is read
once per process.

**Lowering** (`lower_all`, `crates/march-hoi4/src/states_lower.rs`):

- each game state whose provinces changed: a `FilePatch` of the file the
  layout read it from (`PatchTarget::File`, so a state a variant's mod adds
  or renames is found):
  `Set provinces` within `["state"]`; for a province that left,
  `RemoveEverywhere victory_points` (first item the province) and
  `buildings.<p>`; for one that came, its victory points (`Raw`) and
  province buildings (`Set buildings.p.b`) from its old state's file, and
  those in date blocks as `AppendDateBlock` of the same date. Those in an
  `if` / `else_if` / `else` branch go as an `if` whose `limit` is that
  branch's (with `NOT` of the earlier branches' limits);
- each new state: `history/states/<id>-<mod>_<Name>.txt` (`id`,
  `name = "STATE_<id>"`, `manpower`, `provinces`, `history` with the moved
  provinces' victory points and buildings, top level and dated), then its
  setup entries applied as on a game state; `STATE_<id>` in the mod's
  localisation;
- a province put back in its own game state writes nothing.

**Map files**, written whole and only when their content changes (two mods
writing one of them clash: the later one wins):

- `map/buildings.txt`: each line (`state;type;x;y;z;rotation;sea`) takes
  the final state of the province under pixel (`x`, `z`; `z` counts rows
  from the bottom); a line outside its state's provinces (a floating
  harbour at sea) follows the nearest of them. Every changed or new state
  then has exactly the game's per-state count of each type every game
  state has the same number of (`air_base` 1, `arms_factory` 6, …):
  extra lines that moved in go; missing ones are copied from the state it
  took most provinces from (a game state: its own) to the centres of its
  provinces, largest first and in turn (the second missing line of a type
  goes to the second largest, …; lakes only when the state has no land).
  No header line (the game's own file has none).
- the definitions file (`map/definition.csv`): the terrain column of each
  `province`.
- `map/supplyareas/*`: a new state joins the area of the state it took most
  provinces from.

Without an install, each such declaration lowers to an empty patch of a
map file, which the build reports as E0909.
