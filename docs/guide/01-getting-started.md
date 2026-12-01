# 1. Getting started

This chapter takes you from nothing to a mod that shows up in the Hearts of
Iron IV launcher: install `march`, create a project, write an event, build
it, install it, and edit it with live feedback in VS Code.

> **Status (0.1.0, unreleased).** Everything in this guide works: building,
> checking, installing, watching, previewing, testing and the language
> server.

## Install `march`

MARCH is written in Rust and runs on Linux, Windows (10 and later) and
macOS. You need the Rust toolchain and Git once; after that `march` is a
single program.

1. Install Rust and Git:

   - **Linux:** `curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh`,
     and Git from your distribution (`sudo apt install git`,
     `sudo pacman -S git`, …).
   - **Windows:** download and run `rustup-init.exe` from
     <https://rustup.rs>. Accept its offer to install the Visual Studio
     Build Tools ("Desktop development with C++"): Rust needs their linker.
     Install Git from <https://git-scm.com/download/win>. Then open a new
     terminal (PowerShell or Windows Terminal) so the `PATH` changes apply.
   - **macOS:** run `xcode-select --install` (Apple's command line tools:
     the linker and Git), then
     `curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh`.

   The repository pins its Rust version (`rust-toolchain.toml`); rustup
   downloads it on the first build.
2. Get the MARCH source and install the `march` command:

   ```sh
   git clone <the MARCH repository> march
   cd march
   cargo install --path crates/march-cli
   ```

   This puts `march` in `~/.cargo/bin` (Windows:
   `%USERPROFILE%\.cargo\bin`), which rustup already added to your `PATH`.
3. Check it works:

   ```sh
   march --version
   ```

The HOI4 game pack (the data that tells MARCH which effects, triggers and
scopes exist) is compiled into the `march` binary, so nothing else needs to
be copied. The first time `march` runs it unpacks that data into its cache
folder (`~/.cache/march/bundled-packs/` on Linux,
`~/Library/Caches/march/bundled-packs/` on macOS,
`%LOCALAPPDATA%\march\bundled-packs\` on Windows). If you want to edit the
pack data without rebuilding `march`, point `MARCH_PACKS_DIR` at a folder
that contains `hoi4/` (see [How it works](06-how-it-works.md#where-march-finds-a-game-pack)).

To update later, pull the new source and run the same `cargo install`
command again.

### Tell MARCH about your game (optional but recommended)

MARCH finds a Steam install of HOI4 by itself: it looks up Steam (Windows:
the registry, then `Program Files`; macOS:
`~/Library/Application Support/Steam`; Linux: the native, Flatpak and Snap
Steam folders) and searches all its library folders. If yours is somewhere
else, pass `--game-dir <folder>` or set `MARCH_GAME_DIR`.

Then run once, and again after each game update:

```sh
march pack sync
```

This reads the effect and trigger documentation that ships with your
installed game into MARCH's cache, so every effect and trigger of your game
version is known — not just the ones the HOI4 pack describes in detail.
Without it you see this note on every build:

```text
note: the installed game's data (version 1.20.0.0) is not cached; effects and
triggers without typed pack data are unknown until you run `march pack sync`
```

Without a game install at all (for example on a CI server) MARCH still
works in a reduced mode: syntax, types, scopes and the pack's typed effects
are checked; references to things in the base game (country tags, states,
sprites) are accepted with a warning.

## Create a project

```sh
march new "Belgium Rework"
cd "Belgium Rework"
```

The folder name becomes the mod's name in the launcher; the id
(`belgium_rework`) is derived from it — pass `--id` to choose another. You
get:

```text
Belgium Rework/
├── mod.toml         the project file
├── src/main.march   your first event
├── icons/           PNG images for focus icons, ideas, … (converted for you)
└── .gitignore       ignores target/ (the build output) and .march-studio/
                     (MARCH Studio's panel layout)
```

`mod.toml` describes the mod:

```toml
[mod]
name = "Belgium Rework"
id = "belgium_rework"
version = "0.1.0"
game = "hoi4"
game_version = "1.20.*"

[mods]

[libraries]
```

`id` is used as the prefix of every name MARCH generates (event ids,
focus ids, variables), so two mods never clash. Pick it once; changing it
later renames everything in your players' save games. `game_version` is the
HOI4 version the launcher shows as supported; `march new` fills in the
version of your installed game. Chapter 4 covers the other sections.

Any folder layout below `src/` works. Every `.march` file is compiled; a
file's *module path* is its path below `src/` with dots:
`src/events/belgium.march` is the module `events.belgium`.

## Your first event

Replace `src/main.march` with:

```march
event BelgiumPeace for Country BEL {
    title = "A Peaceful Day"
    desc = "Nothing is happening in Brussels."
    meanTimeToHappen = 30 days
    when (!atWar && stability > 50%)

    option "Enjoy the quiet" {
        politicalPower += 50
    }

    option "Prepare anyway" {
        warSupport += 2%
        capital.civilianFactories += 1
    }
}
```

Reading it from the top:

- `event BelgiumPeace for Country BEL` — a country event that only fires
  for Belgium (`BEL`). `BelgiumPeace` is the name you use in MARCH code;
  the game sees a generated id such as `belgium_rework.1`.
- `title`, `desc` — the text players see. MARCH writes the localisation
  file (with the BOM the game insists on) for you.
- `meanTimeToHappen = 30 days` — the game checks the event on its own and
  fires it on average after 30 days. Without it the event only fires when
  something fires it (`fire(BelgiumPeace)`).
- `when (...)` — the condition, with `&&`, `||` and `!`.
- `option "..." { ... }` — each button and what it does.
- `stability > 50%` and `warSupport += 2%` are percentages; MARCH checks
  you did not write `warSupport += 2` (which would mean +200%).
- `capital.civilianFactories += 1` runs in Belgium's capital state.

The same event in raw Paradox script would be about 30 lines across two
files.

## Build

```sh
march build
```

MARCH compiles everything below `src/`, converts the images in `icons/`,
and writes the finished mod to `target/default/`:

```text
target/default/
├── belgium_rework.mod             the launcher's descriptor
├── belgium_rework.marchmap.json   maps generated lines back to your .march code
├── belgium_rework.ids.json        ids save games use (to warn when one disappears)
└── belgium_rework/
    ├── descriptor.mod
    ├── events/belgium_rework_events.txt
    └── localisation/english/belgium_rework_l_english.yml
```

If something is wrong, nothing is written and you get errors that point at
your code — see [Troubleshooting](05-troubleshooting.md). `march check`
runs the same checks without writing anything.

## Install and enable in the launcher

```sh
march install
```

This builds, then copies `target/default/belgium_rework/` into the game's
mod folder together with `belgium_rework.mod`:

| OS | Mod folder |
|---|---|
| Linux | `~/.local/share/Paradox Interactive/Hearts of Iron IV/mod` |
| Windows | `Documents\Paradox Interactive\Hearts of Iron IV\mod` |
| macOS | `~/Documents/Paradox Interactive/Hearts of Iron IV/mod` |

On Windows "Documents" is your real Documents folder, wherever it is: if
OneDrive (or a company policy) moved it, for example to
`C:\Users\you\OneDrive\Documents`, MARCH installs there, just like the
game.

(`--mod-dir <folder>` installs somewhere else.) `march install` only ever
touches `belgium_rework/` and `belgium_rework.mod` in that folder; other
mods are left alone.

Then:

1. Start the Paradox launcher.
2. Open **Playsets** (or **All installed mods**) — "Belgium Rework" is listed.
3. Add it to your playset, make sure the playset is active, and press **Play**.
4. Start a game as Belgium. With the example above the event fires within a
   month or two of peace; to see it at once, open the console with `~` and
   type `event belgium_rework.1` (the number is in `march.ids.toml`).

You only need to enable the mod once. Every later `march install` replaces
the files in place.

## Edit, rebuild, reload: `march watch`

```sh
march watch
```

`march watch` builds and installs once, then waits. Each time you save a
`.march` file, an image or `mod.toml`, it rebuilds and reinstalls, and
tells you how to see the change in the running game:

```text
Installed into /home/you/.local/share/Paradox Interactive/Hearts of Iron IV/mod/belgium_rework
In the game console (`~`), reload what changed:
  reload_textures
2 changed files (events, focuses, localisation, …) have no reload command in the game console; restart the game to load them.
```

HOI4 can reload textures (`reload_textures`) and interface files
(`reloadinterface`) while running. Events, focuses and localisation need a
restart of the game — `march watch` says so instead of suggesting a command
that does nothing. Use `--no-install` to only rebuild.

## Editor support (VS Code)

The VS Code extension in `editors/vscode` gives you syntax highlighting and
runs `march lsp`, which type-checks your project as you type:

- errors, warnings and lints as you type, with quick fixes (`5` → `5%`,
  camelCase names, `AND` → `&&`, `@allow(…)`, missing imports,
  `@renamedFrom` for renamed IDs);
- completion that knows the scope (`capital.` offers `State` members) and
  whether you are writing a condition or an effect, named arguments, enum
  values, tags and states, and snippets for events, focus trees and focuses;
- signature help, and hover showing types with units, scopes, generated
  game IDs (`belgium_rework.3`) and localisation text;
- go to definition, find references and rename across files — renaming an
  event or focus adds `@renamedFrom(OldName)` so old saves keep working;
- inlay hints with generated IDs and parameter names (settings
  `march.inlayHints.generatedIds` / `march.inlayHints.parameterNames`),
  workspace symbols, folding, an outline and formatting on save.

The language server reports exactly what `march build` reports: it loads the
game pack the same way, with the effect and trigger list of your installed
game once you have run `march pack sync` (until then VS Code shows the same
"run `march pack sync`" note as a warning), and it reads the game from the
same place (`MARCH_GAME_DIR`, else the detected install). It checks a project
once a burst of changes has settled (150 ms after your last keystroke) on a
background thread, so opening many files costs one check and hover and
completion stay responsive while it runs.

```sh
cd editors/vscode
npm install
npm run compile
npx @vscode/vsce package            # writes march-0.1.0.vsix
code --install-extension march-0.1.0.vsix
```

The extension starts `march` from your `PATH`. If VS Code cannot find it
(common on Windows or when VS Code was started from a desktop icon), set
**MARCH: Server Path** (`march.serverPath`) to the full path, for example
`/home/you/.cargo/bin/march` (Windows: `C:\Users\you\.cargo\bin\march.exe`,
macOS: `/Users/you/.cargo/bin/march`). Details: `editors/vscode/README.md`.

Other editors that speak the Language Server Protocol can run `march lsp`
on stdin/stdout.

Formatting from the command line: `march fmt` formats every file below
`src/`; `march fmt --check` only lists files that would change (useful in
CI).

## Next

- [Language tour](02-language-tour.md) — everything you can write.
- [CLI reference](03-cli-reference.md) — every command and flag.
- [Projects and libraries](04-projects-and-libraries.md) — `mod.toml`,
  depending on other mods, sharing code, translations.
