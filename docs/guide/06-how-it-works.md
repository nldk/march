# 6. How it works

A short look under the hood: what happens on `march build`, what a game
pack is, and how another Clausewitz game could be added. The details are in
the [design](../superpowers/specs/2026-11-30-march-design.md) and
[contracts](../contracts/).

## The pipeline

```text
src/**/*.march
   │  1. parse                 → syntax tree            (march-syntax)
   │  2. check                 → typed declarations     (type checker)
   │     names, imports, types, units, scopes,
   │     comptime code, classes, ids (march.ids.toml)
   │  3. generate              → Paradox script + loc   (march-codegen + game pack hooks)
   │  4. write                 → target/<variant>/      (march-build)
   │     descriptor, source map, icons, flags, translations
   │  5. check                 → lints, save compatibility (march-check)
   ▼
target/<variant>/<mod id>/     → march install → the game's mod folder
```

1. **Parse.** Each file becomes a syntax tree. The parser knows only the
   generic shape of a declaration (`keyword Name for … clause (…) { … }`),
   not what `event` or `focus` mean.
2. **Check.** The checker resolves every name and computes every type,
   including units (`Percent`, `Days`) and whether a value is known at
   compile time. It runs `comptime` code and pastes class instances. It
   learns what `event`, `focus` and the rest are from the game pack's
   *construct* declarations, and which effects, triggers and properties
   exist from the pack's data. Event numbers come from `march.ids.toml`.
3. **Generate.** Effects and conditions become Paradox effect and trigger
   blocks; functions are inlined or emitted as scripted effects/triggers.
   Each construct is lowered by the game pack (for HOI4: the event writer
   and the focus tree writer, which also does the automatic layout).
4. **Write.** The build tool puts every file where the game expects it,
   writes the localisation with a BOM, converts images, adds the
   descriptor and a source map (which generated line came from which
   `.march` line). Nothing is written if any stage reported an error.
5. **Checks** run on the result: unused events, unreachable focuses,
   flags set but never checked, missing text or icons, and ids that saves
   depend on.

`march check` stops before writing; `march preview` takes the checked focus
trees from step 2 and draws them; the language server runs steps 1–2 on
every keystroke.

## Game packs

The core of MARCH — parser, checker, code generator, build tool — never
mentions HOI4. Everything game-specific is in a **game pack**, chosen by
`game = "hoi4"` in `mod.toml`. A pack has three parts:

| Part | HOI4 | What it holds |
|---|---|---|
| Data | `packs/hoi4/data/overlay/*.toml` | scopes, effects, triggers with typed parameters and units, properties (`stability += 5%`), links (`capital`), iterators (`ownedStates`), enums (`Ideology`) |
| MARCH code | `packs/hoi4/lib/*.march` | the constructs `event`, `option`, `focusTree`, `focus`: their fields, clauses, blocks and which Rust hook writes them |
| Rust | `crates/march-hoi4` | the hooks (event and focus tree output, focus layout), launcher descriptor, finding the game install and mod folder, reading the game's states and tags, image formats, `error.log` location |

The hand-written data covers the common effects in detail. `march pack sync`
adds a second, generated layer from the documentation files your installed
game ships (`documentation/effects_documentation.md`), so every effect of
your game version is callable. That layer stays in your cache and is never
distributed, since it is Paradox's content.

For example, this is how the HOI4 pack defines `option`:

```march
construct option {
    name text
    clause when: trigger
    field aiChance: Int = 0
    body: effect
    lower with hook "option"
}
```

(Only game packs may contain `construct` declarations; in a mod or library
it is error E0602.)

### Where `march` finds a game pack

In order:

1. `$MARCH_PACKS_DIR/hoi4/` if the variable is set;
2. `packs/hoi4/` next to the `march` executable;
3. `../share/march/packs/hoi4/` relative to the executable (for system
   installs into `/usr/local/bin` + `/usr/local/share/march/packs`);
4. the copy compiled into `march` itself, unpacked on first use into
   `<cache>/bundled-packs/hoi4-<hash>/` (`~/.cache/march` on Linux).

So a plain `cargo install` just works, and you can still try out changed
pack data without recompiling: copy `packs/` somewhere, edit it, and point
`MARCH_PACKS_DIR` at it.

## Adding another Clausewitz game later

EU4, CK3, Stellaris, Victoria 3 and Imperator share the Clausewitz script
format, so they fit the same core. Adding one means writing a new pack, not
changing the core:

1. **Data**: `packs/<game>/pack.toml` (Steam folder and app id, mod folder
   per OS, where the game's effect documentation is), scopes, the common
   effects and triggers with types, properties and iterators.
2. **Constructs**: `packs/<game>/lib/*.march` declaring that game's content
   (for EU4: `event`, `decision`, `mission`, …).
3. **Rust**: a crate `march-<game>` implementing the `GamePack` trait —
   lowering hooks for anything that is not a straight translation, the
   descriptor format, and reading the installed game's data.
4. **Registration**: one entry in `crates/march-cli/src/packs.rs`, the only
   place in the core that names games. `build.rs` embeds every folder in
   `packs/` automatically.

A test (`crates/march-cli/tests/core_is_game_agnostic.rs`) fails if game
names leak into the core crates.
