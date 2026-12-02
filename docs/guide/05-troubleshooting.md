# 5. Troubleshooting

Most mistakes in a MARCH mod are caught before the game starts. This
chapter shows how to read MARCH's messages, how to get the game's own
errors back to your source, and how to fix the most common errors.

The complete list of codes is the
[diagnostic registry](../contracts/04-core-interfaces.md#4-diagnostic-code-registry).

## Reading a diagnostic

```text
error[E0303]: unit mismatch: `stability` is Percent, `5` is Int
 --> src/events/crisis.march:9:22
  |
9 |         stability += 5
  |                      ^ expected Percent
  = help: did you mean `5%`?

1 error
```

- **`error` or `warning`** and a **code**. Errors stop the build and nothing
  is written; warnings are reported and the build continues.
- **`-->`** the file, line and column. Most editors and terminals let you
  click it. In VS Code the same message appears as a squiggle while you
  type.
- The source line with `^^^` under the problem. Some messages point at a
  second place with `---` (for example where a clashing name was first
  defined).
- **`help:`** what to do about it, when MARCH knows.

Codes are stable, so you can search this page or the registry for them.
The first digits tell you the area: `01` syntax, `02` names, `03` types and
scopes, `04` compile-time values, `05` functions, `06` constructs, `07`
generated names and ids, `09` the project, `10` images and translations,
`11` checks, `12`–`13` code generation and the game pack.

Fix errors from the top: one mistake (an unclosed `{`) can cause several
messages after it.

## Errors from the game: `march log`

Some problems only show up when the game loads your mod, in its
`error.log` — which talks about generated files like
`events/belgium_rework_events.txt` line 214. `march log` translates those
back:

```sh
march log
```

```text
warning[W1120]: Invalid event target: capital_scope
 --> src/events/crisis.march:12:9
   |
12 |         capital.politicalPower += 10
   |         ^^^^^^^^^^^^^^^^^^^^^^^^^^^^
   = help: the game reported this in events/belgium_rework_events.txt line 214

1 entry in /home/you/.local/share/Paradox Interactive/Hearts of Iron IV/logs/error.log is about this mod.
```

- It reads the game's `error.log` (pass `--log <file>` for another one) and
  keeps only entries about your mod's files.
- It uses the source map of the last `march build` of that variant
  (`target/<variant>/<mod id>.marchmap.json`), so build before playing and
  do not rebuild before running `march log` — or the lines may no longer
  match.
- Entries in files you wrote with `paradox { }` blocks point at the block.

The log is rewritten every time the game starts, so run `march log` after
the session where the problem appeared.

## Clashes with other mods: `march check --conflicts`

Two mods that write the same file or define the same id silently override
each other in HOI4 — the one loaded last wins. After building:

```sh
march build
march check --conflicts
```

compares your last build against every other mod in the game's mod folder,
the mods in `[mods]` and the base game:

| Code | Meaning | What to do |
|---|---|---|
| W1110 | another mod writes the same file | usually intentional only for overhaul compatibility patches; otherwise rename your file |
| W1111 | the same event / focus / idea / decision / scripted effect id is defined elsewhere | rename yours, or pin a unique name with `@id` |
| W1112 | the same localisation key is defined elsewhere | as above |
| W1113 | another mod's `replace_path` hides a folder you write to | your files there will not be loaded with that mod; move them or make a variant |
| W1114 | another mod's file could not be read | informational; that file was skipped |

Since MARCH prefixes every generated name with your mod id, conflicts
normally come from `@id(…)`, `extern`, or `paradox { }` blocks.

## Common errors

### E0102 unexpected token / E0103 missing separator

```march-invalid
effect twoOnOneLine() {
    politicalPower += 1 stability += 1%
}
```

Two statements on one line need a `;` between them (E0103), or put each on
its own line. E0102 is a general syntax error: check for a missing `)`,
`}` or `=` just before the marked position.

### E0201 unknown name

A name MARCH does not know: a typo (`politcalPower`), an event or focus
that does not exist, a country tag your game version does not have, or an
effect that only exists in your game's documentation and you have not run
`march pack sync`. For things defined by other mods or the base game that
MARCH cannot find, declare them with `extern` (see the
[language tour](02-language-tour.md#things-defined-elsewhere-extern)).

### E0301 effect or trigger not valid in this scope

```march-invalid
event WrongScope for Country BEL {
    title = "Wrong"
    option "OK" {
        capital.politicalPower += 10
    }
}
```

`capital` is a state, and political power belongs to countries. Fix the
scope: `politicalPower += 10` (the event's country), or
`capital.owner.politicalPower += 10`. Hover a name in VS Code to see which
scopes it works in.

### E0303 unit mismatch

```march-invalid
effect calm() {
    stability += 5
}
```

`stability` is a percentage; `5` would mean +500%. Write `5%`. The same
for durations: `time = 70` → `time = 70 days`. Calculations follow the same
rules: `stability + 5` and `1 - stability` are errors (write `5%`,
`100% - stability`), `stability * 2` is a percentage, and
`stability * 5%` is an error (a percentage of a percentage is not a
percentage; write `stability / 20`).

### E0309 runtime value not possible here

```march-invalid
effect draft() {
    politicalPower += manpower / 1000   // error[E0309]
}
```

Most game values can be used in calculations (`stability * 2`,
`capital.civilianFactories * 10`), but some properties have no game
value MARCH can read — the message names it. HOI4's `manpower` is one:
its game variable can overflow. Use the property only where its own
effect or trigger works (`manpower += 1000`), or read another value in a
`paradox { }` block. E0309 also appears for a runtime value passed to a
`trigger` function (pass it to an `effect` function, or compare it in the
condition directly). Another country's or state's `extend` variable can be
used like any value: `readiness += BEL.readiness / 2`.

### E0311 variable default not possible

```march-invalid
extend Character {
    var loyalty: Int = 5   // error[E0311]
}
```

A non-zero `extend var` default is set when a new game starts, for every
country or state. HOI4 has no effect that reaches every character from
there, so a character variable must start at 0: set it in an effect
(when the character is created or first used).

### E0306 cannot decrease this value

Building levels (`civilianFactories`, `militaryFactories`, `dockyards`,
`infrastructure` on a state) can only be added in HOI4 script. `-=` or
`+= -1` is an error; remove buildings with the game's own effect in a
`paradox { }` block.

### E0401 runtime value where a compile-time value is required

```march-invalid
focusTree Bad for BEL {
    comptime {
        focus "Grow_${stability}" {
            name = "Grow"
        }
    }
}
```

An id, a `static assert`, `@if`, a `comptime` block or text interpolation
needs values known while compiling. `stability` only exists inside the
running game. Use a constant, a `comptime fn`, or game data such as
`state.name`; to show a live value to the player, use Paradox's text
formatting inside the string (`"[Root.GetName]"`).

### E0402 static assert failed

Your own `static assert(cond, "message")` was false; the message is yours.

### E0501 recursion

Effect and trigger functions may not call themselves, directly or through
another function — the game cannot run recursion. Rewrite it as a loop
over a `List` in a `comptime fn`, or unroll it.

### E0601 unknown construct

The first word of a declaration (`event`, `focusTree`, `focus`, `option`)
is not something the game pack defines. Usually a typo
(`focustree` instead of `focusTree`). Content MARCH has no construct for
yet (technologies, ideologies, opinion modifiers, on_actions, …) can be
written with a `paradox { }` block for now.

### E0603 wrong `for` clause / E1310 / E1311

`focusTree Belgium for BEL` needs a country tag (E1311 for anything else);
`event … for Country`, `for State` or `for Character` picks the event kind
(E1310 for another scope type, or `news = true` on a non-country event).

### E0701 two things get the same name

```text
error[E0701]: `belgium_rework__Liege` is generated twice
 --> src/focus.march:4:11
  |
4 |     focus Liège {
  |           ^^^^^
```

Names are made ASCII (`Liège` → `Liege`), so two declarations can end up
with the same game name. Focus names must be unique in the whole mod, also
across different trees. Rename one, or pin one with `@id("…")`. E0703 is
the related case of a name with nothing left after that (only non-Latin
letters, like `"日本"`): give it an `@id`.

### E0702 pinned id already used

`@id(12)` asks for an event number that another event already has in
`march.ids.toml`. Pick a free number (higher than `next` in that file is
always free) or remove the `@id`.

### E0901–E0907 project problems

| Code | Meaning |
|---|---|
| E0901 | `mod.toml`, `march.lock`, `march.ids.toml` or `march-lib.toml` is invalid — the message names the key; unknown keys are errors too |
| E0902 | `game = "…"` names a game this `march` has no pack for |
| E0903 | `--variant` is not in `[variants]`, or `--with` is not a `[mods]` key |
| E0904 | a library cannot be found or fetched, or no tag matches its `version` (is `git` installed? is the tag `v1.2.3` and the same as `march-lib.toml`?) |
| E0905 | two requirements on one library cannot be met by one version |
| E0906 | the compiler is not part of this `march` build (only in builds made without it) |
| E0907 | a locked git library changed since `march.lock` was written |

### W0901 dependency not installed

A `[mods]` entry was not found: subscribe to the Workshop item (and let
Steam download it) or fix the `path`. The build continues, but references
into that mod cannot be checked.

### W0902 game version not covered

```text
warning[W0902]: the installed game is version 1.21.0.0, but mod.toml says game_version = "1.20.*"
 --> mod.toml:6:16
  |
6 | game_version = "1.20.*"
  |                ^^^^^^^^
  = help: update `game_version` once the mod works with this game version
```

The game was updated. Play-test the mod, then set
`game_version = "1.21.*"`. Also run `march pack sync` so MARCH knows the
new version's effects and triggers.

### W0903 game data not readable

MARCH reads country tags and states from the installed game. When it finds
no install (or `--game-dir` / `MARCH_GAME_DIR` points somewhere else) it
builds anyway, without checking them: `BEL` or `State(6)` then get one
W0301 each ("not checked: no game data"). Pass the game folder with
`--game-dir` to have them checked.

### W1101–W1107 lints

| Code | Meaning | Silence with |
|---|---|---|
| W1101 | an event nothing fires (no `fire(…)`, no `meanTimeToHappen`) | `@allow(neverFired)` |
| W1102 | a focus that can never be taken (prerequisite cycle, excluded by its own prerequisite, …) | `@allow(neverAvailable)` |
| W1103 | a flag or variable checked but never set | `@allow(neverSet)` |
| W1104 | a flag or variable set but never checked | `@allow(neverChecked)` |
| W1105 | player-visible text without localisation | `@allow(missingLoc)` |
| W1106 | a sprite (focus `icon`, event `picture`) that does not exist | `@allow(missingIcon)` |
| W1107 | `@allow(…)` names something that is not one of the lints above (a typo silences nothing) | fix the name |

Events fired only from the console or by another mod are the usual reason
to `@allow(neverFired)`.

### W1130 save games lose an id

See [save-compatibility warnings](04-projects-and-libraries.md#save-compatibility-warnings).

## Other problems

**"the installed game's data … is not cached"** — run `march pack sync`.

**The mod does not appear in the launcher.** Check that `march install`
printed `Installed into …` with the folder the launcher uses (on Linux,
the native and Proton versions use different folders; pass `--mod-dir` if
needed), and that `<mod id>.mod` sits next to the `<mod id>/` folder.

**Changes do not show up in game.** Events, focuses and localisation are
only loaded at game start; `march watch` tells you when a restart is
needed.

**Text shows as a raw key (`belgium_rework.1.title`).** The localisation
file is missing or was not loaded — usually the game was not restarted
after adding the event.

**`march` cannot find the game.** Pass `--game-dir` or set
`MARCH_GAME_DIR` to the folder that contains `launcher-settings.json`.

**`error: could not load game pack`.** If you set `MARCH_PACKS_DIR`, that
folder's `hoi4/` has an error (the message names the file); unset it to
use the pack built into `march`.
