# Belgium Rework — the MARCH showcase mod

A complete Hearts of Iron IV mod written entirely in MARCH: a realistic
project to try the language, the tools and MARCH Studio on, and a mod you
can load in HOI4 1.20.

```sh
march pack sync            # once: read your game's effect list
march build -C showcase    # → showcase/target/default/
march install -C showcase  # then enable "Belgium Rework" in the launcher
march preview -C showcase  # the focus tree as an HTML page
```

The build needs an installed game: the development branches are generated
from the game's own state list, and some effects (`addPopularity`,
`setPolitics`, `addTechBonus`, …) are only known after `march pack sync`.

## What is in it

| Part | Where | Shows |
|---|---|---|
| 60 focuses in four branches (industry, politics, military, diplomacy) | `src/tree/belgium.march` | `requires`/`excludes`, three mutually exclusive political roads, `available`/`bypass`, `@layout` (`x:`/`y:` for the branch roots, `rightOf:`, `below:`), cross-branch prerequisites, game-value arithmetic in `available` and in rewards |
| Development branches per home province | `src/tree/branches.march` | classes with inheritance (`PortDevelopment : StateDevelopment`), `comptime` over the game's `states` (a harbour where the state is `coastal`), `@if` inside a class |
| 28 events in chains | `src/events/*.march` | country, state and news events, options with conditions and `aiChance`, an event for the Netherlands answered by events back to Belgium, a `meanTimeToHappen` event, `fire(…, delay:)`, a free effect run for a state's owner (`owner.industrialDividend()`) |
| Variables, methods, functions | `src/common.march` | `pub extend Country`/`State` with variables (a `Bool` one too) and methods called without `this.`, `effect`/`trigger`/`comptime fn`, `const`, `static assert`, the mod's own `flag`s, `Province(…)` constants for bunkers, a loop over `allCountries`, `Percent.value` |
| National spirits | `src/spirits.march` | `spirit` with typed modifiers, own and base-game pictures, `cancelIf` |
| Decisions and characters | `src/decisions.march` | a `decisionCategory` with three decisions (one-off, timed, re-enabled), an advisor and a general recruited by an event and a focus; declarations imported by name (`import events.military.{Mobilisation}`) |
| In-game tests | `src/tests.march` | `test` blocks for `march test` |
| Icons | `icons/`, drawn by `tools/make_icons.py` | focus icons and spirit pictures from PNG |
| Translations | `loc/translations.csv` | a French column, partly filled |

The icons are generated, not copied: `python3 showcase/tools/make_icons.py`
redraws them.

`crates/march-cli/tests/showcase.rs` builds this project against the
installed game and checks that it has no errors or warnings.
