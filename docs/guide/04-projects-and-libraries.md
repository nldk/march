# 4. Projects and libraries

This chapter covers the files around your code: `mod.toml`, build variants,
depending on other mods, sharing code as libraries, the files MARCH writes
to keep save games working, images, and translations.

The exact rules are in [contract 3](../contracts/03-project-files.md).

## The project folder

```text
my_mod/
├── mod.toml             the project file                 (commit it)
├── march.lock           exact library versions          (commit it)
├── march.ids.toml       event numbers                   (commit it — never delete)
├── src/                 your .march code
├── icons/               PNG images → game textures and sprites
├── flags/               PNG country flags → the game's three flag sizes
├── loc/translations.csv translations into other languages
└── target/              build output                    (do not commit)
```

## `mod.toml`

```toml
[mod]
name         = "Belgium Rework"   # name shown in the launcher
id           = "belgium_rework"   # prefix of every generated name
version      = "0.3.0"            # your mod's version (semver: MAJOR.MINOR.PATCH)
game         = "hoi4"             # game pack
game_version = "1.20.*"           # supported_version shown in the launcher

[mods]                            # other mods this one needs
r56         = { workshop = 820260968, name = "Road to 56" }
kaiserreich = { workshop = 1521695605, name = "Kaiserreich" }
local-mod   = { path = "../other_mod" }

[libraries]                       # MARCH libraries
focus-utils = { git = "https://github.com/someone/focus-utils", version = "1.2" }
pinned      = { git = "https://github.com/someone/pinned", rev = "a1b2c3d" }
my-helpers  = { path = "../my-helpers" }

[variants]                        # optional build variants
kr = { with = ["kaiserreich"] }

[localisation]                    # optional
languages = ["french", "german"]
```

Unknown keys are an error (E0901), so typos are caught.

- **`id`**: lower case letters, digits and `_`, starting with a letter, no
  `__`, not ending in `_`. It prefixes every name MARCH generates
  (`belgium_rework.1`, `belgium_rework__Industry`). Changing it renames
  everything, which breaks existing save games.
- **`version`**: your mod's version, written to the descriptor.
- **`game_version`**: the HOI4 version the launcher shows as supported.
  `*` matches anything after it (`1.20.*` covers `1.20.0` and `1.20.5`).
  When your installed game is not covered, every build warns (W0902) —
  update it after checking your mod still works with the new game version.

## Depending on other mods: `[mods]`

Each entry is a mod your mod needs, found either in the Steam Workshop
folder (`workshop = <id>`, the number in the Workshop URL) or on disk
(`path = "…"`, relative to `mod.toml`).

- The key is the id you use in your code (`mod("kr")`), with `--with` and
  in `[variants]`.
- Every entry of the build's variant is written into your descriptor's
  `dependencies`, which the game loads **before** your mod. The launcher
  matches dependencies **by the other mod's name**: set `name` to the name
  the launcher shows, e.g. `kr = { workshop = 1521695605, name =
  "Kaiserreich" }`. Without `name` the key is written.
- Refer to the other mod's events, ideas, flags and focuses with `extern`
  declarations. `march check --conflicts` reads the other mods' files to
  find clashes; broken files are skipped with a warning (W1114).
- A mod that is not installed is warning W0901.
- There is no way to load your mod *before* a dependency: the game always
  loads dependencies first.

## Variants

Sometimes you want one version of your mod for the base game and another
for use with a big overhaul mod. Wrap the overhaul-specific code in
`@if(mod("<key>")) { … }` (see the
[language tour](02-language-tour.md#build-variants-if)) and build it as a
**variant**:

```sh
march build                    # variant "default": only the [mods] no variant names
march build --with kaiserreich # ad-hoc variant "kaiserreich"
march build --variant kr       # named variant from [variants]
```

- `[mods]` entries that no variant mentions are always part of the build.
  Those named in a variant's `with` list are only included in that variant.
- Each variant is a full build in `target/<variant>/`, checked against the
  mods it includes, with only those mods in its descriptor dependencies.
- `[variants.default]`, if present, is what plain `march build` uses.
- `march install --variant kr` installs that variant (the installed folder
  is still `<mod id>/`, so only one variant is installed at a time).

## Libraries

A library is MARCH code shared between mods: helper functions, classes such
as a reusable focus branch, constants. Library code is compiled into each
mod that uses it.

### Using a library

```toml
[libraries]
focus-utils = { git = "https://github.com/someone/focus-utils", version = "1.2" }
my-helpers  = { path = "../my-helpers" }
```

```march
import focus_utils.layout.{IndustryBranch}
import my_helpers.economy
```

(The library name's `-` becomes `_` in imports.)

- **`git` + `version`**: a semver requirement, like Cargo: `"1.2"` accepts
  1.2.0 and later 1.x versions. Versions come from the repository's git tags
  (`v1.2.3` or `1.2.3`). Needs `git` on your `PATH`; clones are cached in
  `~/.cache/march/git/`.
- **`git` + `rev`**: a fixed commit.
- **`path`**: a folder on disk — handy while developing a library next to
  your mod. `march watch` also rebuilds when it changes.

### `march.lock`

The first build writes `march.lock` with the exact version, commit and a
checksum of each library:

```toml
[[library]]
name = "focus-utils"
version = "1.4.1"
source = "git+https://github.com/someone/focus-utils#9f8e7d6c…"
checksum = "…"
```

Commit it: everyone building your mod gets the same library code, and builds
work offline. A locked version is kept as long as it satisfies `mod.toml`.
To move to a newer version, raise the requirement in `mod.toml` (or delete
the library's entry from `march.lock`) and build. If a locked git library's
files no longer match their checksum, the build stops (E0907).

### Library names never clash

Everything a library generates is prefixed with your mod id **and** the
library's major version: `belgium_rework__focus_utils_v1__Infra`. So:

- two mods that both use `focus-utils` do not overwrite each other;
- updating from 1.2 to 1.4 keeps the names, so save games keep working;
- 1.x and 2.x can be used side by side (each has its own names and state).

Below 1.0 the minor version counts as major (`focus_utils_v0_3`), as in
Cargo. All requirements on one major version are resolved to a single
version; requirements that cannot be satisfied together are E0905.

### Writing a library

```text
my-helpers/
├── march-lib.toml
└── src/
    └── economy.march
```

```toml
# march-lib.toml
[library]
version = "1.0.0"

[libraries]          # optional: libraries this one uses
```

Mark what users may import with `pub`:

```march
pub effect boostIndustry(amount: Int = 1) {
    capital.civilianFactories += amount
}

pub class IndustryBranch(state: State, start: Focus) {
    focus Infra requires (start) {
        name = "Infrastructure in ${state.name}"
        reward { state.infrastructure += 1 }
    }
}
```

To publish a version, set `version` in `march-lib.toml`, commit, and tag
the commit `v1.0.0` (the tag must match the file, E0904 otherwise). Git
libraries may not depend on `path` libraries. Libraries cannot define new
constructs (keywords like `event`); only game packs can.

## `march.ids.toml` and save games

HOI4 event ids are numbers (`belgium_rework.7`), and save games store them.
If MARCH numbered events in source order, adding an event in the middle
would renumber everything after it and break every save. So the numbers are
recorded:

```toml
next = 3

[ids]
"events.belgium::BelgiumPeace" = 1
"events.belgium::CrisisInBrussels" = 2
```

- Each event is keyed by `<module>::<name>`. New events get `next`.
- **Commit this file and never delete it.** Numbers are never reused, not
  even for deleted events.
- Renaming an event changes its key. Keep its number with `@renamedFrom`
  and the old name:

  ```march
  @renamedFrom(BelgiumPeace)
  event QuietDayInBrussels for Country BEL {
      title = "A Peaceful Day"
      option "OK" { politicalPower += 1 }
  }
  ```

- Moving an event to another file changes its key too
  (`events.old::BelgiumPeace` → `events.belgium::BelgiumPeace`). Name the
  old module and name in a string to keep the number:

  ```march
  @renamedFrom("events.old::BelgiumPeace")
  event BelgiumPeace for Country BEL {
      title = "Peace"
      option "OK" { politicalPower += 1 }
  }
  ```
- `@id(12)` pins a number by hand; a number another event already has is
  E0702.
- Entries no build uses are reported as W0702 (entries of other variants
  or of `@debugOnly` code count as used once you have built those). Keep
  them: their numbers stay reserved, so no new event takes over a number an
  old save still refers to.

### Save-compatibility warnings

Every build records the ids that saves depend on (events, focus trees,
focuses, flags, variables — not the compiler's own temporary variables) in
`target/<variant>/<mod id>.ids.json` (`<mod id>.debug.ids.json` for
`--debug` builds, so debug-only events never count as lost). `march
install` (and `march test`, `march watch`, which install too) keeps a copy
of the installed build's record, `<mod id>.installed.ids.json`: only a
game that ran an installed build can have saved its ids. Later builds of
the same variant and kind compare with it: when an id the installed build
had disappears or is renamed, you get W1130. Before the first install
nothing warns, so renaming things while you develop is quiet:

```text
warning[W1130]: focus `belgium_rework__Industry` was renamed to `belgium_rework__Industrialisation`; existing saves lose it
  = help: save games made with the previous build refer to `belgium_rework__Industry`;
          use @renamedFrom(<old name>) or @id("belgium_rework__Industry") to keep it
```

Fix it with `@renamedFrom(Industry)` on the renamed declaration, or ignore
it if no save of the installed version matters (installing the new build
makes it the new reference and the warning goes away).

## Images: `icons/` and `flags/`

Put PNG files in `icons/`; MARCH converts them to `.dds` textures and
writes the sprite definitions (`interface/*.gfx`). The sub-folder decides
the kind:

| You add | Sprite name | Use it as |
|---|---|---|
| `icons/focus/industry.png` | `GFX_belgium_rework__industry` (plus the `_shine` animation) | `icon = industry` on a focus |
| `icons/ideas/neutrality.png` | `GFX_idea_belgium_rework__neutrality` | a national spirit's picture |
| `icons/events/brussels.png` (any other folder) | `GFX_belgium_rework__events_brussels` | `picture = events_brussels` on an event |

In code, name an icon by its path below its kind's folder, with `_` for
sub-folders (`icons/army/tank.png` → `army_tank`); MARCH writes the
generated name. Any other name is used as written, so the game's own
sprites work too (`icon = goal_generic_production`). Writing the generated
name (`belgium_rework__industry`) also works.

For flags, name the file after the country tag: `flags/BEL.png`. MARCH writes
the three sizes the game needs (82×52, 41×26 and 10×7, TGA). An image with a
different aspect ratio is stretched (W1001).

Image problems are reported against the file: not a PNG (E1001), two images
with the same resulting name (E1002), other files in these folders (W1002).

## Translations

The text in your `.march` files is English (the default language). Other
languages live in one table, `loc/translations.csv`, which translators can
open in any spreadsheet program.

1. List the languages in `mod.toml`:

   ```toml
   [localisation]
   languages = ["french", "german"]
   ```

2. Create or refresh the table:

   ```sh
   march loc export
   ```

   ```text
   key,english,french,german,french_hash,german_hash
   belgium_rework.1.title,A Peaceful Day,,,,
   belgium_rework.1.desc,Nothing is happening in Brussels.,,,,
   ```

   Send the file (or `march loc export -o for_translator.csv`) to your
   translators. They fill in the language columns; the `_hash` columns at
   the end are for MARCH and can be ignored.

3. Merge what comes back:

   ```sh
   march loc import translated.csv
   ```

4. See what is missing:

   ```sh
   march loc report
   ```

   ```text
   french: 12 of 14 translated, 2 missing, 0 outdated
   german: 9 of 14 translated, 3 missing, 2 outdated
   ```

   *Outdated* means the English text changed after it was translated
   (W1004). `march loc export` keeps all translations, adds new texts and
   keeps outdated ones marked until they are re-translated.

Every build writes one localisation file per language; untranslated texts
fall back to English, so the game never shows raw keys. A broken table
(E1005) or a key listed twice (E1006) stops the build.
