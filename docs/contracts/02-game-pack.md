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
effects_doc = "documentation/effects_documentation.md"
triggers_doc = "documentation/triggers_documentation.md"

[mod_dir]                             # relative to the user's home folder
linux = ".local/share/Paradox Interactive/Hearts of Iron IV/mod"
windows = "Documents/Paradox Interactive/Hearts of Iron IV/mod"
macos = "Documents/Paradox Interactive/Hearts of Iron IV/mod"
```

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

`march pack sync` (track D) parses these from the **installed** game into
`<user cache>/march/packs/hoi4/<game version>/generated.toml` (same TOML format
as the overlay, with `params = [{ name = "value", ty = "raw" }]`). It is
regenerated when the installed game version changes and is **never committed
or shipped** (Paradox's content, spec §7.3).

**Overlay layer.** Hand-written TOML in `packs/<id>/data/overlay/` adds what
the docs lack: parameter types and units, `accepts_variable`, properties
(operator syntax), links, iterators, enums. Our own work, committed and
shipped.

Merging: `generated.overlay(overlay)` — an overlay entry replaces the
generated entry with the same key; everything else is kept.

| Situation | What MARCH knows |
|---|---|
| Game installed | everything: overlay entries fully typed, other effects/triggers callable with untyped (`raw`) arguments |
| No game installed (CI, library authors) | overlay entries only; unknown effects are E0201 unless inside `paradox { }` (spec §7.3 degraded mode) |

## 4. Data file format

Every `*.toml` file in a data folder is loaded in file-name order and merged
(later files win). Unknown keys are errors.

### 4.1 `[[scope]]` — key: `name`
```toml
[[scope]]
name = "Country"        # MARCH type
game_name = "COUNTRY"   # as written in the game docs
```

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
  `{ scope = "State" }`, `{ enum = "Ideology" }`.
- `unit`: `"percent"` or `"days"` (MARCH checks units, contract 1 §5.2).
- `accepts_variable`: whether a runtime value (`var:x`) may be passed
  (contract 1 §5.3, E0401 otherwise). Default `false`.
- `optional`: may be omitted. Default `false`.

In MARCH an effect is called as a method: `addBuildingConstruction(type: …, level: 2)`
or `capital.addBuildingConstruction(…)`.

### 4.3 `[[property]]` — key: (`scope`, `name`)
Operator syntax over effects and triggers.
```toml
[[property]]
name = "stability"          # MARCH name: `stability += 5%`, `stability < 30%`
scope = "Country"
effect = "add_stability"    # used by += -= =
trigger = "stability"       # used by comparisons / bool / ==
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
| `compare` | `p < v` (`<= > >= == !=`) | `trigger < v`; operators the game does not accept are rewritten (below) |
| `bool_property` | `p` / `!p` | `trigger = yes` / `NOT = { trigger = yes }` |
| `equals` | `p == v` / `p != v` | `trigger = v` / `NOT = { trigger = v }` |

**Comparison operators.** Each pack declares which operators its game accepts
(`GamePack::compare_ops`). HOI4 script only uses `<`, `>` and `=` (checked
against the 1.20 game files), so code generation rewrites with
`march_pdx::lower_compare`: `>=` → `NOT = { x < v }`, `<=` → `NOT = { x > v }`,
`!=` → `NOT = { x = v }`. The same applies to variable comparisons.

### 4.4 `[[link]]` — key: (`from_scope`, `march_name`)
```toml
[[link]]
march_name = "capital"      # capital.civilianFactories += 1
game_name = "capital_scope"
from_scope = "Country"
to_scope = "State"
```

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
```

## 5. MARCH code (`lib/`)

`construct` declarations as in contract 1 §8.4, plus helper `comptime fn`s
they lower with. They are registered in the `ConstructRegistry` under the
pack id namespace. Only pack `lib/` files may contain `construct` (E0602).

Compile-time game data (`states`, `countries`, … for `comptime` code) is
provided by the pack reading the installed game's files (track D decides the
exact list and their types; names must be listed in the pack's docs).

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
}

pub trait LoweringHook: Send + Sync {
    fn lower(&self, input: &LoweringInput) -> Result<LoweringOutput, Vec<Diagnostic>>;
}
```

- `LoweringOutput { files: Vec<OutputFile { path, nodes }>, loc: Vec<IrLoc> }`:
  a lowering decides which output file(s) its nodes go to (paths relative to
  the mod folder); the build tool concatenates nodes for the same path in
  source order. Loc keys in `LoweringInput::loc` are built by the checker
  (contract 1 §11); lowerings may add entries.
- `load_game(None)` returns empty `GameData` (degraded mode). `GameData` holds
  the game version and objects by kind (`Country` → tags, `State` → states with
  props such as `owner`), used to resolve `BEL`/`State(6)` and for comptime
  lists. HOI4 reads the version from `launcher-settings.json`; tags and states
  are track D.
- `output_path` gives the paths of core-owned files (scripted effects,
  scripted triggers, localisation per language).
- `variables()` gives the game's variable effect/trigger names; core code
  generation never hard-codes them.

- Packs are compiled into the `march` binary (spec §7.2); their `data/` and
  `lib/` folders ship next to it and can be updated without recompiling.
- `descriptor` returns files relative to `target/<variant>/` (HOI4:
  `<mod_id>/descriptor.mod` and `<mod_id>.mod`, contract 3 §6).
- Hooks are named by construct schemas: `lower with hook "focus"`.

## 7. Phase 0 state of the HOI4 pack

- `packs/hoi4/data/overlay/` holds a sample: scopes Country/State/Character,
  links `capital`/`owner`, iterator `ownedStates`, enum `Ideology`, effects
  `add_political_power`, `add_stability`, `add_war_support`,
  `add_building_construction`, triggers `has_war`, `has_government`,
  `stability`, `has_political_power`, and the properties used by the example
  corpus's basic files.
- `Hoi4Pack` loads the overlay; no hooks, empty descriptor, mod folder per OS.
  Everything else is track D.
