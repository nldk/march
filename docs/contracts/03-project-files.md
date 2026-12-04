# Contract 3 — Project Files, IDs, Naming and Output Layout

Status: **draft for review** (Phase 0). Normative for tracks B, C, D, E, G.
Code: `crates/march-project` (types and pure functions live there; this
document explains them).

Spec: §8, §9, §15.

## 1. Project folder

```
my_mod/
├── mod.toml            project file (committed)
├── march.lock          resolved library versions (committed)
├── march.ids.toml      stable numeric IDs (committed — never delete)
├── src/                .march source; module path = path below src/
├── icons/              PNG images → .dds + .gfx (§1a)
├── flags/              flag images → .tga (§1a)
├── loc/translations.csv  translation table (§1b)
└── target/             build output (not committed)
```

## 1a. Assets (`icons/`, `flags/`)

`march build` / `check` convert every PNG below `icons/` and `flags/` with
the game pack's `asset_spec()` (contract 2 §6; HOI4 values in contract 2 §7)
through `march_assets::{build_icons, build_flags}`. Their outputs (textures,
`.gfx` sprite files written with `march_pdx::write_script`, flag images) are
added to the compiler's files: the same E0908 rules apply (a compiled file
and an asset with one path is E0908), and nothing is written on any error.
Other files there get W1002. Packs without an asset spec ignore the folders.

Every file in `icons/`, `flags/` and `loc/translations.csv` is registered in
the project's `SourceDb` when it is loaded (`Origin::Manifest`; images with
empty text, rendered as just `--> icons/a.png`), so asset diagnostics
(E1001–E1006, W1001–W1005) point at their file.

The built assets reach the compile stage: the build calls
`Compiler::compile_with_assets(project, variant, pack, &BuiltAssets)`
(default: `compile`, ignoring them), where `BuiltAssets { icons:
Vec<IconSprite>, flags: Vec<String> }` lists every icon (key, group,
generated name, texture, sprite names) and flag name. The checker resolves
icon references through it (`CheckInput::icons` = the generated names):
where an `Ident` is expected, a bare identifier equal to an icon's key with
`_` for folders (`icons/focus/industry.png` → `industry`,
`icons/events/brussels.png` → `events_brussels`) becomes the icon's
generated name (`<mod_id>__industry`); every other identifier is kept (a
game sprite, or the generated name written out). The missing-icon lint
(W1106) counts the icons' sprites as existing (contract 4 §2).
`BuildReport::assets` holds the same.

## 1b. Translations (`loc/translations.csv`)

The translation table (format: `march_assets::loc_csv`) holds the source
text and one column per language. The default-language text comes from the
compiler: `CompileResult::loc` (`Option<LocFile>`; contract 4 §2).

- **Build:** when the compiler provides `loc` and `loc/translations.csv`
  exists, one localisation file per table language is added at the pack's
  `OutputKind::Localisation { language }` path (`to_loc_files`, untranslated
  texts fall back to the source text). CSV errors (E1005/E1006) stop the
  build. The build reports no W1003–W1005 (that is `march loc report`).
- `march loc export [-o FILE] [--source FILE]`: refreshes the table from the
  source (keeps translations, adds the `[localisation] languages`) and
  writes it to `loc/translations.csv` (or `FILE`).
- `march loc import <CSV>`: merges a translator's file into
  `loc/translations.csv` (`march_assets::loc::import`).
- `march loc report [--source FILE]`: per language `N of M translated, …
  missing, … outdated`, plus W1003 (missing), W1004 (stale), W1005 (keys no
  longer used) pointing at the table.
- `--source FILE` reads the source text from a Paradox localisation file
  (`l_<language>:` header; malformed lines E1305) instead of compiling (check
  mode, which uses `--variant`/`--with`/`--debug` like `march check`).

## 2. `mod.toml`

```toml
[mod]
name         = "Belgium Rework"   # launcher display name
id           = "belgium_rework"   # namespace + prefix for generated names
version      = "0.3.0"            # semver, written to the descriptor
game         = "hoi4"             # game pack id
game_version = "1.20.*"           # descriptor supported_version
requires_dlc = ["La Resistance"]  # optional: DLC every player of the mod owns

[mods]                            # other mods this one depends on
kr        = { workshop = 1521695605, name = "Kaiserreich" }
local-mod = { path = "../other" }

[libraries]                       # MARCH libraries
focus-utils = { git = "https://github.com/someone/focus-utils", version = "1.2" }
pinned      = { git = "https://github.com/someone/pinned", rev = "a1b2c3d" }
my-helpers  = { path = "../my-helpers" }

[variants]                        # build variants (spec §15)
kaiserreich = { with = ["some-mod"] }

[localisation]                    # optional (§1b)
languages = ["french", "german"]  # translation columns besides the default language
```

Rules (enforced by `Manifest::parse`, unknown keys are errors):

| Key | Rule |
|---|---|
| `mod.id` | `^[a-z][a-z0-9_]*$`, no `__`, not ending in `_` (so `__` is always a separator) |
| `mod.version` | semver |
| `mods.<key>` | needs `workshop` or `path`; optional `name` = the mod's name in the launcher (default: the key). The key is the id for `mod("…")`, `--with` and `[variants]`; the descriptor lists every included mod's `name` under `dependencies`, which the game loads before this mod. (There is no `load` key: a descriptor cannot make the game load a mod after this one.) |
| `libraries.<name>` | needs `git` or `path`; `git` needs `version` (semver requirement) or `rev` |
| `variants.<name>.with` | every entry must be a key of `[mods]` |
| `mod.requires_dlc` | optional list of DLC names as the game writes them (`"By Blood Alone"`, default none): content only those DLC unlock may be used outside `withDlc` (HOI4 army: E1342) |
| `localisation.languages` | optional list of language names (default: none) |
| `mod.game_version` | descriptor `supported_version`; the build warns (W0902) when the installed game's version is not covered by it (contract 2 §6). `march new` writes the installed game's `<major>.<minor>.*` (`--game-dir`, `$MARCH_GAME_DIR`, or detected), else the pack's default |

**Deviation from spec §8.2:** the spec example wrote `hoi4 = "1.16.*"`. The key is
`game_version` so the core never names a game.

Build variants: `march build` builds variant `default` (no extra mods).
`march build --variant kaiserreich` builds the named `[variants]` entry (its
`with` list of `[mods]` keys). `march build --with some-mod` is an ad-hoc
variant named after that `[mods]` key. In MARCH code, `mod("some-mod")` takes a
`[mods]` key and is true when the build includes that mod. Output goes to
`target/<variant name>/`.

## 3. `march.lock`

```toml
[[library]]
name = "focus-utils"
version = "1.4.1"
source = "git+https://github.com/someone/focus-utils#9f8e7d6c..."
checksum = "sha256 hex of the library's source files"
```

`source` is `git+<url>#<commit>` or `path+<relative path>`. One entry per
(name, major version) — 1.x and 2.x of the same library may both appear.

## 3a. Libraries (`march-lib.toml`)

A MARCH library is a folder (or git repository) with:

```
my_lib/
├── march-lib.toml      [library] version = "1.2.3"; optional [libraries]
└── src/                .march source
```

- Git libraries are resolved from tags `v1.2.3` or `1.2.3`; the version in
  `march-lib.toml` must match the tag (E0904 otherwise).
- Git libraries may not have `path` dependencies.
- Library files appear in diagnostics as `<rel path>/src/…` (path libraries)
  or `name@version/src/…` (git libraries).
- Resolution is Cargo-style and greedy: one version per compatibility class
  (major, or `0.<minor>`); a locked version is kept while it still satisfies
  all requirements; resolution works offline when the lock is satisfied.

Build inclusion of `[mods]`: keys not named by any variant are always
included; the selected variant's (or `--with`) keys are added. `--with a
--with b` is an ad-hoc variant named `a+b`. A `[variants.default]` entry, if
present, is what a plain `march build` uses. `--debug` builds into the same
`target/<variant>/`.

## 4. `march.ids.toml` — stable numeric IDs

Paradox requires events to be `namespace.number`. If numbers were assigned in
source order, adding an event in the middle would renumber the rest and break
save games. So numbers are recorded:

```toml
next = 3

[ids]
"events.belgium::BelgiumPeace" = 1
"events.belgium::CrisisInBrussels" = 2
```

- Key: `<module path>::<name>` (`events.belgium::BelgiumPeace`; class
  instances: `<module>::<Class>_<Args…>_<Name>`). Moving a declaration to
  another module changes its key; `@renamedFrom("events.old::BelgiumPeace")`
  (a string: `<old module path>::<old name>`) keeps the number.
- `next = N` records the next number to hand out. It never decreases, so a
  number is never reused (also after pinning the highest key to a lower one).
- New keys get `next` (first is 1).
- Entries whose source disappeared stay in the file; their numbers are never
  reused. `march check` warns (W0702) about entries no build used: not this
  build, nor any other build kind recorded in `target/*/` (each
  `<mod_id>[.debug].ids.json` lists the keys its build used), so entries of
  other variants and of `@debugOnly` code are not stale. The advice is to
  keep the entry: deleting it lets the number be handed out again.
- `@id(12)` pins a number; pinning a number another key holds is error E0702.
- `@renamedFrom(Old)` (same module) or `@renamedFrom("events.old::Old")`
  (another module) moves the old key's number to the new key. For prefixed
  names (focuses) only the old name counts: the generated name stays
  `<mod_id>__Old`.
- Event ID = `<mod_id>.<number>`, e.g. `belgium_rework.2`. The namespace line
  `add_namespace = belgium_rework` is emitted in every event file.

**`[numbered]` — numbered mod objects.** A construct that `adds object T
numbered` (HOI4: a mod's new `state`) gives its declarations numbers after
the game's own, which the game needs without gaps. They are not taken
from `next`; each kind has its own ordered list:

```toml
[numbered]
State = ["map::Kempen", "map::NewLimburg"]
```

- Keys as above (`<module path>::<Name>`); `@renamedFrom(Old)` puts the
  new key in the old one's place.
- A build keeps the stored order of the keys it still declares, drops the
  ones it no longer declares and appends new ones in source order
  (`IdRegistry::numbered`). Number = the build's highest game id of that
  kind (after the variant's mods, as its game data has them) + the 1-based
  place: removing an object moves the later ones down, a game update that
  adds states moves them all up. Code names the objects by name, so
  nothing in the mod changes.
- No `@id` pins (E0704): a pinned number could leave a gap.
- `target/<variant>/<mod_id>.ids.json` records each build's numbers
  (`"numbered": { "State": { "map::Kempen": 1082 } }`); a build whose
  number for a key differs from the last build's warns **W0705** (saves
  made before do not match). Without game data a build that writes output
  stops with **E0705**.

## 5. Generated names

| What | Format | Example |
|---|---|---|
| Own declaration (also when nested, e.g. a focus in a focusTree) | `<mod_id>__<Name>` | `belgium_rework__Industry` |
| Declaration created by a class instance | `<mod_id>__<Class>_<Args…>_<Name>` | `belgium_rework__IndustryBranch_6_Infra` |
| Library declaration | `<mod_id>__<lib>_v<MAJOR>__<Name>` (`_v0_<MINOR>` below 1.0) | `belgium_rework__focus_utils_v1__do_thing` |
| `extend` variable | `<mod_id>__<var>` (library: as above) | `belgium_rework__warReadiness` |
| `@id("x")` | exactly `x` | |
| `extern` | exactly the game-side name | |

Plain nesting does **not** add the parent's name: names of `name id prefixed`
constructs must be unique per mod (E0701 otherwise). For class instances,
`Args…` are the instance's const arguments **in order**, each rendered as:
country tag → the tag (`BEL`); state → its numeric id (`6`); string literal →
the string; enum value → its MARCH name; number → its digits; reference to a
declaration (a `Focus`) → **skipped** (it does not identify the instance);
anything else → skipped. A subclass instance uses the subclass's name.
Example: `IndustryBranch(State(6), Industry)` → `…__IndustryBranch_6_Infra`.

Sanitising each part (`naming::sanitize`): Latin letters are ASCII-folded
(`Liège` → `Liege`), every other character outside `[A-Za-z0-9_]` becomes `_`,
runs of `_` collapse to one, and the joined segment is trimmed of leading and
trailing `_`.

Two sources producing the same final name is **error E0701** (both locations
shown). Example: focuses named `Liège` and `Liege`. A name with nothing left
after sanitising (only non-Latin text, e.g. `"日本"`) is **error E0703**; pin
one with `@id`. Letters that Unicode decomposition does not reduce are folded
with a table (`Ł`→`L`, `ß`→`ss`, `Ø`→`O`, `Æ`→`AE`, `Œ`→`OE`, `Đ`/`Ð`→`D`,
`Þ`→`Th`).

**0.x libraries:** below 1.0 the prefix includes the minor version
(`focus_utils_v0_3`), matching Cargo, where 0.2 and 0.3 are incompatible.

Only the **major** version is in library prefixes (spec §8.3): updating 1.2 →
1.4 keeps names (saves keep working); 1.x and 2.x coexist with separate names.

## 6. Output layout

```
target/<variant>/
├── <mod_id>.mod               launcher descriptor (path="..." points to the folder below)
├── <mod_id>.marchmap.json     source map
├── <mod_id>.ids.json          IDs of this build (save compatibility, track G);
│                              `<mod_id>.debug.ids.json` for --debug builds
├── <mod_id>.installed.ids.json  copy of the record of the build `march install`
│                              installed last (`<mod_id>.debug.installed.ids.json`);
│                              W1130 compares with it
├── <mod_id>.tests.json        tests of the last debug build (`march test`, contract 4 §5)
└── <mod_id>/
    ├── descriptor.mod
    ├── common/…  events/…  interface/…  gfx/…   (game pack decides folders)
    └── localisation/english/<mod_id>_l_english.yml
```

- `path="..."` in descriptors always uses forward slashes, also on Windows
  (`paths::descriptor_path_value`). Paths with spaces are fine (quoted).
- `march install` copies `target/<variant>/<mod_id>/` into the game's mod
  folder, adds the marker `<mod_id>/.march-install` and writes the `.mod`
  file next to it. An existing `<mod_id>/` or `<mod_id>.mod` is replaced
  only when the marker is there, or with `--force` (`install`, `test`,
  `watch`); otherwise install fails and changes nothing. Single-line
  descriptor entries named by `GamePack::descriptor_preserved_keys` (HOI4:
  `remote_file_id`) are carried over from the replaced descriptors when the
  new ones lack them.

## 7. Source map

`target/<variant>/<mod_id>.marchmap.json`:

```json
{ "entries": [
  { "out_file": "events/belgium_rework_events.txt", "out_line": 3,
    "src_file": "src/events/belgium.march", "src_start": 10, "src_end": 20 }
] }
```

`out_file` relative to the mod folder, `src_file` relative to the project root,
both with forward slashes; `out_line` 1-based; `src_*` byte offsets. Used by the
`error.log` translator (track G) and the language server.

## 8. Diagnostic codes used here

E0701 generated-name collision, E0702 pinned ID already used, E0703 empty
generated name, E0705 numbered object without game data, W0702 stale ID
entry, W0705 numbered object's number changed since the last build, W0902 installed game version not
covered by `game_version`, E1001–E1006 / W1001–W1005 assets and translations.
