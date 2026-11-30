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
├── icons/              PNG images → .dds + .gfx (track F)
├── flags/              flag images (track F)
├── loc/                translation CSVs (track F)
└── target/             build output (not committed)
```

## 2. `mod.toml`

```toml
[mod]
name         = "Belgium Rework"   # launcher display name
id           = "belgium_rework"   # namespace + prefix for generated names
version      = "0.3.0"            # semver, written to the descriptor
game         = "hoi4"             # game pack id
game_version = "1.20.*"           # descriptor supported_version

[mods]                            # other mods this one depends on
some-mod  = { workshop = 1234567890, load = "after" }
local-mod = { path = "../other", load = "before" }

[libraries]                       # MARCH libraries
focus-utils = { git = "https://github.com/someone/focus-utils", version = "1.2" }
pinned      = { git = "https://github.com/someone/pinned", rev = "a1b2c3d" }
my-helpers  = { path = "../my-helpers" }

[variants]                        # build variants (spec §15)
kaiserreich = { with = ["some-mod"] }
```

Rules (enforced by `Manifest::parse`, unknown keys are errors):

| Key | Rule |
|---|---|
| `mod.id` | `^[a-z][a-z0-9_]*$`, no `__`, not ending in `_` (so `__` is always a separator) |
| `mod.version` | semver |
| `mods.<name>` | needs `workshop` or `path`; `load` is `before`/`after`, default `after` |
| `libraries.<name>` | needs `git` or `path`; `git` needs `version` (semver requirement) or `rev` |
| `variants.<name>.with` | every entry must be a key of `[mods]` |

**Deviation from spec §8.2:** the spec example wrote `hoi4 = "1.16.*"`. The key is
`game_version` so the core never names a game.

Build variants: `march build` builds variant `default` (no extra mods);
`march build --with kaiserreich` or `march build --variant kaiserreich` builds
with the variant's mods. In MARCH code, `mod("some-mod")` is true only in
variants that list it.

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

## 4. `march.ids.toml` — stable numeric IDs

Paradox requires events to be `namespace.number`. If numbers were assigned in
source order, adding an event in the middle would renumber the rest and break
save games. So numbers are recorded:

```toml
[ids]
"src/events/belgium.march::BelgiumPeace" = 1
"src/events/belgium.march::CrisisInBrussels" = 2
```

- Key: `<source path>::<qualified name>` (class instances: the instance path).
- New keys get `max + 1` (first is 1).
- Entries whose source disappeared stay in the file; their numbers are never
  reused. `march check` warns (W0702) about stale entries; deleting them is the
  user's decision.
- `@id(12)` pins a number; pinning a number another key holds is error E0702.
- `@renamedFrom(Old)` moves the old key's number to the new key.
- Event ID = `<mod_id>.<number>`, e.g. `belgium_rework.2`. The namespace line
  `add_namespace = belgium_rework` is emitted in every event file.

## 5. Generated names

| What | Format | Example |
|---|---|---|
| Own declaration | `<mod_id>__<Name>` | `belgium_rework__Industry` |
| Nested / class instance | `<mod_id>__<Outer>_<Class>_<Args…>_<Name>` | `belgium_rework__Belgium_IndustryBranch_Brabant_Infra` |
| Library declaration | `<mod_id>__<lib>_v<MAJOR>__<Name>` | `belgium_rework__focus_utils_v1__do_thing` |
| `extend` variable | `<mod_id>__<var>` (library: as above) | `belgium_rework__warReadiness` |
| `@id("x")` | exactly `x` | |
| `extern` | exactly the game-side name | |

Sanitising each part (`naming::sanitize`): Latin letters are ASCII-folded
(`Liège` → `Liege`), every other character outside `[A-Za-z0-9_]` becomes `_`,
runs of `_` collapse to one, and the joined segment is trimmed of leading and
trailing `_`.

Two sources producing the same final name is **error E0701** (both locations
shown). Example: focuses named `Liège` and `Liege`.

Only the **major** version is in library prefixes (spec §8.3): updating 1.2 →
1.4 keeps names (saves keep working); 1.x and 2.x coexist with separate names.

## 6. Output layout

```
target/<variant>/
├── <mod_id>.mod               launcher descriptor (path="..." points to the folder below)
├── <mod_id>.marchmap.json     source map
└── <mod_id>/
    ├── descriptor.mod
    ├── common/…  events/…  interface/…  gfx/…   (game pack decides folders)
    └── localisation/english/<mod_id>_l_english.yml
```

- `path="..."` in descriptors always uses forward slashes, also on Windows
  (`paths::descriptor_path_value`). Paths with spaces are fine (quoted).
- `march install` copies (or links, track E decides) `target/<variant>/<mod_id>/`
  into the game's mod folder and writes the `.mod` file next to it.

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

E0701 generated-name collision, E0702 pinned ID already used, W0702 stale ID
entry.
