# 3. CLI reference

Every `march` command and flag, from `march <command> --help` of version
0.1.0. A test (`crates/march-cli/tests/guide.rs`) fails when a command or
flag is missing here.

```text
march <COMMAND>

  new      Create a new mod project folder
  build    Compile the mod into target/<variant>/
  check    Check the mod without writing anything
  log      Show the game's error.log entries about this mod at their .march source
  install  Build, then copy the mod into the game's mod folder
  watch    Rebuild and reinstall whenever sources, assets or mod.toml change
  fmt      Format the project's .march files
  preview  Render the mod's trees (e.g. focus trees) to one HTML page
  lsp      Run the language server on stdin/stdout
  studio   Open MARCH Studio, the visual editor (installed next to `march`)
  pack     Game pack data
  loc      Translations: loc/translations.csv
  help     Print this message or the help of the given subcommand(s)
```

`march --version` prints the version; `march help <command>` or
`march <command> --help` the help of one command. Every command exits with
status 0 on success and 1 when it reported an error.

## Common flags

Most commands that work on a project share these flags:

| Flag | Meaning |
|---|---|
| `-C`, `--project <DIR>` | Project folder. Default: the current folder, or the nearest parent folder with a `mod.toml` (so you can run `march` from `src/events/`). |
| `--variant <VARIANT>` | Build a named variant from `[variants]` in `mod.toml`. Cannot be combined with `--with`. |
| `--with <MOD>` | Build against a `[mods]` entry; repeatable (`--with a --with b` builds the ad-hoc variant `a+b`). |
| `--debug` | Include `@debugOnly` code and `@if(debug)` blocks. Builds into the same `target/<variant>/`. |
| `--game-dir <DIR>` | The HOI4 install folder. Default: `$MARCH_GAME_DIR`, else detected from Steam. |

Without `--variant`/`--with` the variant is `default` (or `[variants.default]`
if `mod.toml` defines it). See [Projects and libraries](04-projects-and-libraries.md#variants).

## `march new`

```text
march new [OPTIONS] <PATH>
```

Creates the folder `<PATH>` with `mod.toml`, `src/main.march` (a first
event), `icons/` and a `.gitignore`. The folder name becomes the mod's
display name.

| Flag | Meaning |
|---|---|
| `<PATH>` | Folder to create; it must not exist or must be empty. |
| `--id <ID>` | Mod id. Default: derived from the folder name (`Belgium Rework` → `belgium_rework`). Must match `^[a-z][a-z0-9_]*$`, without `__` and not ending in `_`. |
| `--game <GAME>` | Game pack. Default: the first one compiled in (`hoi4`). |
| `--game-dir <DIR>` | Game install used for the default `game_version` (`<major>.<minor>.*` of the installed version). Default: `$MARCH_GAME_DIR`, else detected; without an install the pack's default (`1.20.*`). |

## `march build`

```text
march build [-C DIR] [--variant V | --with MOD…] [--debug] [--game-dir DIR]
```

Compiles the project into `target/<variant>/`: the mod folder
`target/<variant>/<mod_id>/`, the launcher descriptor
`target/<variant>/<mod_id>.mod` and the source map
`target/<variant>/<mod_id>.marchmap.json`. It also resolves libraries
(writing `march.lock`), assigns event numbers (writing `march.ids.toml`),
converts `icons/` and `flags/`, writes translations from
`loc/translations.csv`, and runs the lints.

Nothing is written when there is any error. Warnings are printed but do not
stop the build. Prints `Built `<variant>` → <folder>` on success.

Flags: the [common flags](#common-flags).

## `march check`

```text
march check [-C DIR] [--variant V | --with MOD…] [--debug] [--game-dir DIR]
march check --conflicts [--mod-dir DIR] [-C DIR] [--variant V | --with MOD…]
```

Without `--conflicts`: does everything `march build` does except writing
files, and prints `No errors.` when there are none.

| Flag | Meaning |
|---|---|
| `--conflicts` | Instead: compare the last build with the other installed mods, the `[mods]` dependencies and the base game. Reports another mod writing the same file (W1110), defining the same event/focus/idea/decision/scripted effect id (W1111) or localisation key (W1112), or a `replace_path` that hides one of your folders (W1113). Needs a previous `march build` of that variant. |
| `--mod-dir <DIR>` | With `--conflicts`: the folder with the other mods. Default: the game's user mod folder. |

## `march install`

```text
march install [-C DIR] [--variant V | --with MOD…] [--debug] [--game-dir DIR] [--mod-dir DIR] [--force]
```

Builds, then copies `target/<variant>/<mod_id>/` into the game's mod
folder and writes `<mod_id>.mod` next to it (with `path=` pointing at the
copy). The new copy is assembled next to the old one and swapped in, so a
failed install leaves the previous one intact. Only `<mod_id>/` and
`<mod_id>.mod` are ever touched.

Every install leaves a marker file, `<mod_id>/.march-install`. If
`<mod_id>/` or `<mod_id>.mod` already exists *without* that marker — a mod
you made by hand, or one from the launcher with the same ID — `march
install` refuses and changes nothing; rename your mod (`id` in
`mod.toml`), move the other one away, or pass `--force` to replace it.
Entries the launcher added to the old `.mod` (the workshop
`remote_file_id`) are kept.

| Flag | Meaning |
|---|---|
| `--mod-dir <DIR>` | Mod folder to install into. Default: the game's user mod folder (`~/.local/share/Paradox Interactive/Hearts of Iron IV/mod` on Linux, `Documents/Paradox Interactive/Hearts of Iron IV/mod` on Windows and macOS). |
| `--force` | Replace a `<mod_id>/` folder or `<mod_id>.mod` that MARCH did not install. Its files are deleted. |

## `march watch`

```text
march watch [-C DIR] [--variant V | --with MOD…] [--debug] [--game-dir DIR] [--mod-dir DIR] [--no-install] [--force]
```

Builds and installs once, then rebuilds and reinstalls whenever a file below
`src/`, `icons/`, `flags/`, `loc/`, `mod.toml` or a path library changes
(changes within 300 ms are batched). After each install it prints the game
console commands that reload what changed (`reload_textures`,
`reloadinterface`, …) or says that a restart is needed. Errors are printed
and watching continues. Stop with Ctrl-C.

| Flag | Meaning |
|---|---|
| `--mod-dir <DIR>` | Mod folder to install into (as for `march install`). |
| `--no-install` | Only rebuild into `target/`, do not install. |
| `--force` | As for `march install`. |

## `march fmt`

```text
march fmt [--check] [-C DIR]
```

Formats every `.march` file below `src/` in place (four-space indentation,
one statement per line, normalised spacing). Files with syntax errors are
reported and left unchanged.

| Flag | Meaning |
|---|---|
| `--check` | Write nothing; list the files that would change and exit with status 1 if there are any. For CI. |
| `-C`, `--project <DIR>` | Project folder (as in the common flags). |

## `march preview`

```text
march preview [-C DIR] [--variant V | --with MOD…] [--debug] [--game-dir DIR] [--out FILE]
```

Draws every focus tree of the mod, laid out exactly as in the generated
files (including `@layout`), into one self-contained HTML page — open it in
a browser. Prerequisites are lines, alternatives (`||`) dashed, mutually
exclusive focuses joined by a red line. Hover a focus for its description
and cost.

| Flag | Meaning |
|---|---|
| `--out <FILE>` | Page to write. Default: `target/preview.html` in the project. |

## `march log`

```text
march log [-C DIR] [--variant V | --with MOD…] [--game-dir DIR] [--log FILE]
```

Reads the game's `error.log`, keeps the entries about this mod's generated
files and shows each one at the `.march` line it came from (W1120), using
the source map of the last build. Run it after playing with the mod. See
[Troubleshooting](05-troubleshooting.md#errors-from-the-game-march-log).

| Flag | Meaning |
|---|---|
| `--log <FILE>` | The log to read. Default: the game's `error.log` (Linux: `~/.local/share/Paradox Interactive/Hearts of Iron IV/logs/error.log`; Windows/macOS: `Documents/Paradox Interactive/Hearts of Iron IV/logs/error.log`). |

## `march lsp`

```text
march lsp [--stdio]
```

Runs the language server on stdin/stdout. Editors start this for you (the
VS Code extension runs `march lsp --stdio`); you do not run it by hand. It
is type-aware — it runs the same checker as `march build` on the project as
you type (debounced; libraries come from the cache, it never fetches) — and
provides:

- errors and warnings as you type, including the build's lints
  (W1101–W1105) and save-compatibility warnings (W1130);
- quick fixes: `5` → `5%` / `5 days`, `add_political_power` →
  `addPoliticalPower`, Paradox `AND`/`OR`/`NOT` → `&&`/`||`/`!`, add
  `@allow(lint)`, add a missing `import`, add `@renamedFrom(Old)` /
  `@id(…)` for W1130;
- completion that knows the scope and context at the cursor (after
  `capital.` the members of `State`; triggers in conditions, effects in
  effect blocks), the fields, clauses, blocks and children of the
  enclosing declaration, named arguments, enum values, locals, tags and
  states of the installed game, and snippets (`event`, `focusTree`,
  `focus`, `option`, `class`, `effect`, `trigger`);
- signature help for functions, classes and game effects/triggers;
- hover with the type (with units), scope, compile-time value, generated
  game ID (`belgium_rework.3`), localisation text, function signature or
  game pack documentation;
- go to definition and type definition, find references and highlights
  across the project, its libraries and the game pack's `lib/`;
- rename of functions, classes, parameters, locals, `extend` variables and
  declarations. Renaming an event, focus or other declaration with a
  generated ID adds `@renamedFrom(OldName)` above it (unless it already has
  one) so existing saves keep working; renaming an `extend` variable pins its
  old game name with `@id("…")`. Game pack names cannot be renamed;
- workspace symbols, folding, document links for `@file("…")` (to the file
  the last build wrote), inlay hints (generated IDs after declaration names,
  parameter names at call sites; settings `march.inlayHints.generatedIds`
  and `march.inlayHints.parameterNames`, or `initializationOptions`
  `{ "inlayHints": { … } }` for other editors), outline, formatting and
  semantic highlighting that tells effects, triggers, scope links,
  parameters and declarations apart.

| Flag | Meaning |
|---|---|
| `--stdio` | Use stdin/stdout (the default and only transport). Accepted because editors pass it; for other editors configure the server command as `march lsp --stdio` or `march lsp`. |

## `march studio`

```text
march studio [DIR]
```

Starts MARCH Studio, the visual editor, and returns. With `DIR` it opens
that project (or the project folder above it); without, it shows the
Studio's welcome screen with your recent projects. The Studio is the
`march-studio` program installed next to `march`; `march studio` looks
for it there, then on `PATH` (`$MARCH_STUDIO` overrides both) and says
where it looked if it is not installed.

In the Studio, ▶ Play (F5) saves all files, builds the selected variant,
installs it like `march install` (it asks before replacing a mod folder
MARCH did not install, as `--force` would) and starts the game through
Steam; afterwards the Console shows the game's error log at its `.march`
source, like `march log`. Build and Preview do what `march build` and
`march preview` do. Edits are saved to the `.march` files (Ctrl+S, Ctrl+Shift+S,
autosave every 2 minutes and when the window loses focus); the panel layout
is kept in `.march-studio/layout.json` in the project, which `march new`
lists in `.gitignore`.

## `march pack sync`

```text
march pack sync [--game GAME] [--game-dir DIR]
```

Reads the effect and trigger documentation of the installed game
(`documentation/effects_documentation.md` and
`triggers_documentation.md`) into MARCH's cache
(`~/.cache/march/packs/hoi4/<game version>/generated.toml` on Linux), so
every effect and trigger of your game version can be used. Run it once and
again after each game update; builds print a note when it is missing.

| Flag | Meaning |
|---|---|
| `--game <GAME>` | Game pack. Default: the `game` of the project you are in, else the first one compiled in. |
| `--game-dir <DIR>` | Game install folder. Default: `$MARCH_GAME_DIR`, else detected. |

## `march loc export`

```text
march loc export [-o FILE] [--source FILE] [common flags]
```

Refreshes the translation table `loc/translations.csv` from the mod's
current text: new texts are added, translations are kept, and texts whose
English changed are marked outdated. Columns are the default language plus
`[localisation] languages` from `mod.toml`. Send the file to translators.

| Flag | Meaning |
|---|---|
| `-o`, `--out <FILE>` | Write the table here instead of `loc/translations.csv`. |
| `--source <FILE>` | Take the English text from this Paradox localisation file (`l_english:` header) instead of compiling the mod. |

Also takes the [common flags](#common-flags) (used when compiling).

## `march loc import`

```text
march loc import [-C DIR] <FILE>
```

Merges a CSV returned by a translator into `loc/translations.csv`.

| Flag | Meaning |
|---|---|
| `<FILE>` | The translated CSV. |
| `-C`, `--project <DIR>` | Project folder. |

## `march loc report`

```text
march loc report [--source FILE] [common flags]
```

Prints per language how many texts are translated, missing and outdated,
with warnings W1003 (missing), W1004 (outdated) and W1005 (keys the mod no
longer uses) pointing into the table.

| Flag | Meaning |
|---|---|
| `--source <FILE>` | As for `march loc export`. |

## `march test`

```text
march test [-C DIR] [--variant V | --with MOD…] [--game-dir DIR] [--mod-dir DIR] [--force]
march test --results [-C DIR] [--log FILE]
```

In-game tests. A `test` declaration sets something up and checks
conditions afterwards:

```march
test "Belgium gets power" for BEL {
    setup { politicalPower += 50 }
    expect { politicalPower >= 50 }
    expect {
        stability > 10%
        !atWar
    }
}
```

`march test` builds the debug variant (as `--debug`), installs it like
`march install` and prints the console command that runs every test, e.g.
`event belgium_rework_tests.1`. Start the game with the mod, load a game,
open the console (`~`) and run it: each `expect` writes PASS or FAIL to the
game's `game.log`. Then `march test --results` reads the log and reports
each test with its source location; it exits with 1 when a check failed,
did not run, or no run is in the log. Tests are only built into debug
builds: `march build` never ships them. The list of tests of the last debug
build is kept in `target/<variant>/<mod_id>.tests.json`.

| Flag | Meaning |
|---|---|
| `--mod-dir <DIR>` | Mod folder to install into (as for `march install`). |
| `--force` | As for `march install`. |
| `--results` | Instead of building: report the latest test run from the game's log. |
| `--log <FILE>` | With `--results`: the log to read. Default: the game's `logs/game.log` next to its user mod folder. |

## Environment variables

| Variable | Meaning |
|---|---|
| `MARCH_GAME_DIR` | The game install folder (same as `--game-dir`). |
| `MARCH_PACKS_DIR` | A folder with game packs (`<dir>/hoi4/pack.toml`, …) used instead of the pack compiled into `march`. |
| `MARCH_STUDIO` | The `march-studio` program `march studio` starts, instead of the one next to `march` or on `PATH`. |
| `MARCH_CACHE_DIR` | MARCH's cache folder (synced game data, git libraries, the unpacked built-in pack). Default: `~/.cache/march` on Linux (`$XDG_CACHE_HOME/march` if set), `~/Library/Caches/march` on macOS, `%LOCALAPPDATA%\march` on Windows. |
| `NO_COLOR` | Set to anything to print diagnostics without colours. Colours are also off when output is not a terminal. |
