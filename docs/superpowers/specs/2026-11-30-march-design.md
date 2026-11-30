# MARCH — Design

**MARCH Assembles Readable Clausewitz Hacks**

A statically typed programming language that compiles to Paradox script, plus a
Cargo-style build tool around it. First target: Hearts of Iron IV. Built so other
Clausewitz games (EU4, CK3, Stellaris, Victoria 3, Imperator) can be added later
without a rewrite.

Date: 2026-11-30

---

## 1. Intent and why

Writing HOI4 mods in raw Paradox script is slow and error-prone:

- Mistakes (wrong scope, typo in a flag, missing localisation key, malformed
  `.gfx`) only show up after launching the game, in `error.log`, or not at all.
- Lots of busywork: numbering event IDs by hand, writing a separate localisation
  file with BOM encoding, placing every focus with `x`/`y`, converting images to
  `.dds` and writing sprite definitions, copying near-identical blocks.
- No real way to reuse code between mods.

The user knows Python but wants **braces and static types**. They want a language
that is easier than Paradox script **and** tooling that makes it more than "a
different way to write a HOI4 mod": checking, reuse, dependencies, versioning, and
putting files in the right places automatically.

The user is the first user (a beginner HOI4 modder). Other modders using it later
is a goal, so libraries and sharing are part of the design.

## 2. Goals, non-goals, anti-goals

### Goals (first version)
- Compile `.march` source to valid HOI4 Paradox script + localisation.
- Catch scope/type/reference errors at compile time.
- Focus trees and events first; other HOI4 content reachable via the escape hatch.
- A single `march` command-line tool that creates, builds, installs and checks mods.
- Dependencies on other HOI4 mods and on MARCH libraries.
- A language server for editor support (autocomplete, hover, go-to-definition,
  errors as you type).

### Non-goals (for now — explicitly postponed by the user)
- `march publish` (Steam Workshop / Paradox Mods upload).
- `march doc` (generated documentation website).
- Doc comments (`///`). The syntax is **reserved** now so adding it later breaks nothing.
- Support for games other than HOI4 (architecture must allow it; see §7).
- A central package registry (git URLs and local paths only for now).
- Converting existing Paradox mods into MARCH (nice later, not v1).

### Anti-goals (would be a failure even if it "works")
- **Locking the core to HOI4** so that adding another game means starting over.
- Silently generating Paradox script the game rejects or ignores, when the
  compiler could have known.
- Breaking players' save games on a minor/patch update of the mod or of a library.
- Being a dead end: anything MARCH can't express yet must still be possible
  (escape hatch).
- Python-like dynamic behaviour (the user explicitly dislikes it).

## 3. Constraints

- Implementation language: **Rust** (user's decision).
- Output must be plain Paradox script that works alongside normal mods.
- HOI4 runtime limits apply: effects cannot return values, nesting depth is
  limited, no runtime data structures beyond variables/arrays on scopes,
  numbers are fixed-point with limited decimals.
- Localisation files must be UTF-8 with BOM.
- The user runs Linux; the tool must also work on Windows (most modders) and
  ideally macOS. Mod folder paths differ per OS.

## 4. Approaches considered

### 4.1 Implementation language
| Option | Trade-off |
|---|---|
| **Rust (chosen)** | Single fast binary, strong parser/LSP ecosystem, matches the user's taste (braces, static types, Cargo as model). Harder to learn. |
| C# | Easier to learn, could reuse .NET CWTools code, heavier distribution. |
| TypeScript | Easiest VS Code extension, needs Node, weaker types. |
| Python | Rejected: user dislikes dynamic typing. |

### 4.2 Multi-game architecture
| Option | Trade-off |
|---|---|
| All game knowledge in Rust | Full control, but every game or game update needs a compiler release. |
| All game knowledge as data + MARCH code | Anyone can add a game, but needs a very powerful comptime and hard things (layout, image conversion) get awkward. |
| **Mixed (chosen)** | Data for effects/triggers/scopes/folders; MARCH code for most game constructs; Rust only for hard parts (layout, graphics, descriptor format). |

### 4.3 Focus placement
| Option | Trade-off |
|---|---|
| Fully automatic | Least work, no control. |
| Relative only (`below X`) | Control without coordinates, more typing. |
| **Automatic with overrides (chosen)** | Works out of the box; `@layout(...)` or exact `x/y` per focus when needed. |

### 4.4 Library versioning in generated names
| Option | Trade-off |
|---|---|
| No prefix | Two mods using the same library silently overwrite each other. |
| Prefix with full version | Every patch update renames everything → breaks saves. |
| **Prefix with major version (chosen)** | Like Rust/Cargo: 1.x versions unify to one copy and keep stable names; 1.x and 2.x can coexist. |

## 5. The language

### 5.1 Basic syntax (decided by the user)
- `{ }` for blocks, `( )` for conditions.
- Newline ends a statement; `;` optional (allows two statements on one line).
- Static types everywhere; the compiler knows the type of every expression.
- `//` line comments (and `/* */` block comments — builder's call). `///` reserved.
- Conditions use `&&`, `||`, `!`, comparisons; compile to Paradox triggers
  (`AND`/`OR`/`NOT`, `limit = { }`, `trigger = { }`).
- Inline strings are user-visible text; the compiler generates localisation keys.

```
event BelgiumPeace for Country BEL {
    title = "A Peaceful Day"
    desc  = "Nothing is happening in Brussels."
    when (!atWar)

    option "Good" {
        politicalPower += 50
        if (government == Democratic && stability < 60%) {
            stability += 5%
        }
    }
}
```

The exact spelling of effects/triggers in MARCH (e.g. `politicalPower += 50` vs
`addPoliticalPower(50)`) is described in §5.11.

### 5.2 Types
- Primitives: `Bool`, `Int`, `Fixed` (Paradox's fixed-point decimal), `String`
  (localised text), `Ident` (an identifier, used by comptime code).
- **Scope types** from the game pack: for HOI4 `Country`, `State`, `Character`,
  `UnitLeader`, `Division`, etc. Effects and triggers are only valid on the scope
  types the game pack says they are valid on.
- **Unit types**: `70 days`, `5%`, and similar. The compiler converts them to the
  numbers Paradox expects (e.g. focus `time = 70 days` → `cost = 10`;
  `stability += 5%` → `add_stability = 0.05`) and rejects mismatches
  (e.g. `stability += 5` is an error or a hard warning — it would mean +500%).
- Enums for game concepts (ideologies, buildings, …) come from the game pack.
- Game objects that exist in base game files (country tags, states, ideas,
  technologies, GFX names) are typed references; unknown names are compile errors.

### 5.3 Effects vs triggers
- Statements in effect context compile to Paradox effects.
- Expressions in condition context compile to Paradox triggers.
- Scope changes: `BEL.stability += 5%`, `capital.civilianFactories += 1`,
  loops like `for (s in owned_states) { ... }` compile to Paradox iterators
  (`every_owned_state`, etc.). Exact iterator mapping comes from the game pack.

### 5.4 Functions
```
effect giveFactories(state: State, amount: Int) {
    state.civilianFactories += amount
}

trigger isStrong(country: Country) -> Bool {
    return country.factories > 50 && country.stability > 60%
}

comptime fn cost(tier: Int) -> Int { return tier * 70 }
```
- `effect` functions do things; `trigger` functions check things; `comptime fn`
  runs only during compilation.
- Functions are an **organising tool**; the compiler decides what reaches the
  game files:
  - small or used once → inlined
  - large and used in many places → one scripted effect / scripted trigger
  - unused → dropped
  - result computable at compile time → only the result is emitted
- `@inline` / `@scriptedEffect` force a choice.
- Effects cannot return values (game limit). Recursion is rejected.
- **Compile-time vs runtime values** [my call]: the type system tracks whether a
  value is known at compile time (`const`) or only at runtime (a Paradox
  variable, e.g. `extend` vars, `country.stability`). Arguments may be either.
  - Runtime arguments to a function emitted as one scripted effect are passed
    via temporary variables; runtime arithmetic is lowered to `set_variable` /
    `add_to_variable` etc. on temporaries.
  - Game pack data marks, per effect parameter, whether it accepts a variable;
    passing a runtime value where only a literal is allowed is a compile error.
  - When a function is called with different constant arguments, the compiler
    may specialise (one copy per distinct constant set) or inline; that choice is
    the builder's.

### 5.5 Classes (compile-time only)
Classes never appear in the game files; they generate content.

```
class IndustryBranch(state: State, start: Focus) {
    focus Infra requires (start) {
        name = "Infrastructure in ${state.name}"
        time = 35 days
        reward { state.infrastructure += 1 }
    }
    focus Factories requires (Infra) {
        name = "Factories in ${state.name}"
        time = 70 days
        reward { state.civilianFactories += 2 }
    }
}

focusTree Belgium for BEL {
    focus Industry { ... }
    IndustryBranch(Brabant, Industry)
    IndustryBranch(Flanders, Industry)
}
```
- Support methods, default parameter values and single inheritance
  (`class NavalBranch : IndustryBranch`), all resolved at compile time.
- Each instance gets unique generated IDs
  (e.g. `Belgium_IndustryBranch_Brabant_Infra`); `@id` overrides.
- Classes replace the earlier idea of `comptime struct`.

### 5.6 Extending scopes (runtime state)
```
extend Country {
    var warReadiness: Fixed = 0          // a variable stored on the country

    effect mobilize(level: Int) {
        this.warReadiness += level * 5%
        this.stability -= 2%
    }
}

BEL.mobilize(2)
```
Variables declared here become real Paradox variables on that scope; methods
follow the same inline/scripted rules as functions. No runtime classes/objects
(the game has nothing to back them with).

### 5.7 Compile-time features
- **`comptime { }` blocks** run during compilation with access to the base game's
  data (states, countries, ideologies, buildings…) and emit declarations:
  ```
  comptime {
      for (state in states where (state.owner == BEL)) {
          focus "Develop_${state.name}" { ... }
      }
  }
  ```
- **`static assert(cond, "message")`** fails the build if false.
- **`extern`** declares things defined outside the mod (base game or other mods)
  so they are type-checked:
  ```
  extern event kaiserreich.123
  extern flag  some_mod_flag: Country
  ```
- **Conditional compilation:** `@if(mod("kaiserreich")) { ... }`, `@if(debug) { ... }`.
  These are compile-time only: `mod(...)` is true when building the variant for
  that mod (`march build --with kaiserreich`), see §15.

### 5.8 Attributes
Compiler-only annotations, never emitted as-is:
`@id("...")`, `@layout(below: X)` / `@layout(x: 3, y: 2)`, `@renamedFrom(Old)`,
`@deprecated("...")`, `@allow(lintName)`, `@debugOnly`, `@inline`,
`@scriptedEffect`, `@if(...)`.

### 5.9 Escape hatch
```
paradox {
    add_ideas = my_raw_idea
}
```
Raw Paradox script passed through unchanged, usable as a statement, inside
conditions, or at top level (as a whole file's content). Ensures nothing is ever
blocked by missing MARCH features.

### 5.10 Modules
- One `.march` file = one module; `import focus_utils.layout` imports from a
  library or local module.
- Visibility (`pub` or similar) — builder's call, keep it simple.

### 5.11 Naming of game effects/triggers in MARCH
MARCH uses camelCase names derived from the game pack data
(`add_political_power` → `politicalPower += x` / `addPoliticalPower(x)`).
Common numeric properties get operator forms (`+=`, `-=`, `=`, comparisons);
everything else is a method call. Which effects get operator sugar is defined in
the game pack, not hard-coded.

## 6. HOI4 constructs in v1

### 6.1 Events
`event Name for <ScopeType> [TAG] { title, desc, picture?, when (...), option ... }`.
IDs auto-generated per mod namespace; `@id` to pin. Supports
`country_event` / `state_event` etc. based on scope type, `is_triggered_only`,
`mean_time_to_happen` (syntax builder's call), hidden events, and firing events
from effects (`fire(BelgiumPeace, delay: 3 days)`).

### 6.2 Focus trees
`focusTree Name for TAG { focus ... }`, with `requires (A && B)` / `requires (A || B)`
→ `prerequisite`, `excludes (X)` → `mutually_exclusive`, `time = N days`,
`available (...)`, `bypass (...)`, `reward { }`, `icon`, AI weight.

**Layout:** automatic based on `requires`, with per-focus overrides
(`@layout(below: X)`, `@layout(rightOf: X)`, exact `@layout(x:, y:)`).
The layout algorithm lives in Rust (game-pack hook).

### 6.3 Other content
National spirits, decisions, characters, etc. — via the escape hatch at first;
proper syntax added incrementally. Order after focus trees/events is the
builder's call.

## 7. Architecture: core + game packs

**Rule: the core never mentions HOI4.** Everything HOI4-specific lives in the
HOI4 game pack.

```
march (CLI)
 ├── core compiler       syntax, types, functions, classes, comptime, attributes,
 │                       modules, name prefixing, source maps — game-agnostic
 ├── build tool          project, dependencies, lock file, watch, fmt, install
 ├── language server     built on the core compiler
 └── game packs
      └── hoi4
           ├── data       effects, triggers, scopes, iterators, enums, folder
           │              layout, operator sugar (ideally derived from CWTools
           │              rule files — verify format/licence first)
           ├── MARCH code  event / focusTree / … constructs written as MARCH
           │              library code where practical
           └── Rust hooks  focus layout, .mod descriptor, image → .dds + .gfx,
                          error.log parsing, mod folder location per OS
```

### 7.1 How game constructs are defined [my call]
- The core has a **generic declaration grammar**:
  `<keyword> <Name> [for <Scope> [TAG]] [<clause> (<cond>)]* { <body> }`,
  where the body holds `key = value` fields, nested declarations and effect
  blocks. `event`, `focusTree`, `focus`, `option`, `requires`, `excludes`,
  `when`, `reward` are not core keywords.
- A **`construct` declaration** (written in MARCH) defines a keyword: its
  allowed clauses, fields and their types, nested constructs, which blocks are
  effect vs trigger context, scope inside each block, and how it lowers to
  Paradox script (via comptime code emitting `paradox` blocks, or by naming a
  Rust hook such as focus layout).
- The HOI4 game pack defines `event`, `focusTree`, etc. this way. The parser,
  type checker and language server only know the generic grammar + construct
  schemas, so they never mention HOI4.
- Only game packs declare constructs; libraries cannot (yet). See §15.

### 7.2 Packaging [my call]
- Game packs are Rust crates compiled into the `march` binary (simple, no plugin
  ABI). Their data files and MARCH code are shipped next to the binary and can
  be updated without recompiling. Adding a whole new game needs a `march`
  release; updating to a new HOI4 version usually only needs new data.
- Game data that comes from the game (states, tags, ideas, GFX) is always read
  from the **installed** game, so it matches the version the user actually has.
  `hoi4 = "1.16.*"` in `mod.toml` only sets `supported_version`, and `march`
  warns when the installed version doesn't match.

### 7.3 Without a game install [my call]
- Paradox's files are not redistributed (licence).
- With no install found, `march` runs in **degraded mode**: syntax, types,
  scopes, effects/triggers (from the pack data) are checked; references to base
  game objects (tags, states, GFX…) are accepted with a warning. This lets CI and
  library authors without the game build and test.

### 7.4 Other notes
- The game is selected in `mod.toml` (`game = "hoi4"`).
- Game base-data (states, tags, …) is read from the user's game install for
  type checking and comptime. Game install path: auto-detect Steam, overridable.
- A second game = a new game pack (data + MARCH code + a few Rust hooks), not
  core changes. If implementing HOI4 forces a core change that is HOI4-specific,
  that is a design bug.

## 8. Build tool

### 8.1 Commands (v1)
| Command | Does |
|---|---|
| `march new <name>` | Creates project folder, `mod.toml`, `src/main.march`, `icons/` |
| `march build` | Compiles to an output folder with correct Paradox layout, BOM localisation, `.mod` descriptor |
| `march install` | Builds and links/copies into the game's mod folder + writes the launcher `.mod` file |
| `march watch` | Rebuilds + reinstalls on save; prints the in-game `reload` command to use |
| `march check` | Type checks and lints without writing output |
| `march fmt` | Formats source |
| `march test` | Compiles `test { }` blocks into a debug event/decision that runs checks and logs results; the user triggers it in-game (console), then `march test --results` reads `game.log` and reports pass/fail. [My call] Launching HOI4 automatically is postponed until researched. |
| `march lsp` | Runs the language server (used by editor extensions) |

Postponed: `march publish`, `march doc`.

### 8.2 Project file
```toml
# mod.toml
[mod]
name    = "Belgium Rework"
id      = "belgium_rework"      # used as namespace/prefix
version = "0.3.0"
game    = "hoi4"
hoi4    = "1.16.*"              # → supported_version

[mods]                          # other HOI4 mods this one needs
some-mod = { workshop = 1234567890, load = "after" }

[libraries]                     # MARCH libraries
focus-utils = { git = "https://github.com/someone/focus-utils", version = "1.2" }
my-helpers  = { path = "../my-helpers" }
```
- `march.lock` records exact resolved library versions/commits.
- `[mods]` → `dependencies = { }` in the descriptor; tool warns if not installed.
- [My call] Declared `[mods]` are **read**: the tool locates them (Steam
  workshop folder by ID, or a local path), parses their Paradox files
  (including `replace_path`) and merges them into the game data used for type
  checking and the conflict checker. Their content is then available without
  `extern`. `extern` remains for anything that can't be found that way (mods not
  installed, things created dynamically). The reader must tolerate messy
  third-party script: on parse errors it warns and skips that file.

### 8.3 Libraries and name prefixing
- Library code is compiled into the mod; every generated name from library code
  is prefixed: `<mod_id>__<library>_v<MAJOR>__<name>`.
- All 1.x requirements resolve to one version (Cargo semantics); 1.x and 2.x can
  coexist with separate names and separate game state.
- Names from the mod's own code are prefixed with the mod ID (exact scheme
  builder's call) unless pinned with `@id`.
- The tool warns when an update would rename things existing saves depend on
  (events, flags, variables, focus IDs, ideas).

## 9. Checks and diagnostics
- Type/scope errors, unknown references (tags, states, GFX, events, flags).
- Missing localisation or icons.
- Events nothing fires; focuses that can never become available; flags checked
  but never set (and vice versa).
- Unit mistakes (`stability += 5`).
- **Mod conflict checker:** warns when this mod and another installed/declared
  mod write the same files or IDs.
- **`error.log` translator:** after a game run, map errors in generated files
  back to `.march` source lines using source maps emitted at build time.
- **Save-compatibility warnings** (see §8.3); `@renamedFrom` / `@id` to resolve.
- Lints can be silenced with `@allow(...)`.

## 10. Assets and localisation
- **Graphics:** PNGs in `icons/` (and similar folders) are converted to `.dds`
  and sprite definitions (`interface/*.gfx`) are generated; source refers to
  icons by name and the compiler checks they exist.
- **Flags:** one image → all three HOI4 flag sizes in the correct format.
- **Localisation:** inline strings are the default language (English).
  Other languages via `march` export/import of all text as a spreadsheet
  (CSV), with a report of missing translations per language. [My call: CSV,
  since translators can open it in any spreadsheet program.]
- **Focus tree preview:** render a tree to an image or browser view without
  launching HOI4 (in editor or via a command — builder's call).

## 11. Editor support
- Language server (LSP) providing: errors as you type, autocomplete for effects,
  tags, states, GFX names, hover info, go-to-definition.
- Primary editor target: VS Code (thin extension that launches `march lsp` and
  provides syntax highlighting). Other editors via standard LSP.

## 12. Decided by the user
- Name: MARCH (recursive acronym: *MARCH Assembles Readable Clausewitz Hacks*);
  command `march`; files `.march`.
- Braces for blocks, parentheses for conditions, newline-terminated, optional `;`.
- Static typing.
- Focus trees and events first.
- Build tool with dependencies on both mods and libraries; versioning.
- Prefixing with library name + version, multiple (major) versions coexisting.
- Focus layout automatic with overrides.
- All tooling features listed in §8–§11 except `publish` and `doc` (later).
- Attributes, comptime, static assert, extern, conditional compilation, escape hatch.
- Doc comments later.
- Functions and classes as organising tools that don't necessarily reach the script.
- Rust; mixed game-pack architecture; HOI4 only now, without locking in.

## 13. My calls (correctable)
- Major-version-only prefixes (for save compatibility).
- Compiler chooses inline vs scripted effect; `@inline`/`@scriptedEffect` to force.
- `extend <Scope>` for runtime variables/methods; no runtime classes.
- `comptime struct` folded into compile-time `class`.
- Recursion rejected.
- Localisation translation exchange via CSV.
- Libraries via git + local paths, no registry yet; `march.lock`.
- Effect naming: camelCase + operator sugar defined per game pack.
- VS Code as first editor target.

## 14. Left to the builder
- Parser technique and crate choices; internal IR design.
- Exact ID/prefix format for the mod's own generated names.
- Focus layout algorithm.
- `.dds` encoding library.
- Exact syntax for less central constructs (mean-time-to-happen, AI weights,
  visibility modifiers) — keep consistent with §5.
- Order of implementation phases.

## 15. Decided after review (by the user)
- **Libraries cannot declare constructs** — only game packs can. A future
  mechanism for libraries to add constructs must be designed with name clashes
  in mind (e.g. namespaced/qualified keywords or explicit aliasing on import),
  not a shared global keyword space. Not in v1; the construct system should not
  make that impossible (e.g. keep keyword lookup going through a resolver that
  could later be namespaced).
- **`@if(mod("..."))` = build variants.** `march build --with <mod>` (or a
  variant defined in `mod.toml`) produces a separate output with that code
  included, fully type-checked against that mod. No runtime mod detection in v1.

## 16. Work structure: decide the contracts first, then build in parallel
The user wants work to proceed in parallel. To make that safe, the shared
contracts are written and agreed **before** parallel work starts:

**Phase 0 — contracts (sequential, reviewed by the user):**
1. Language reference: full grammar (EBNF or similar), operators, literals,
   attributes, comptime, the generic declaration grammar, the `construct`
   schema format.
2. Game pack layout: folder structure and data file formats (effects, triggers,
   scopes, iterators, enums, operator sugar, "accepts variable" flags), how
   pack MARCH code and Rust hooks are registered.
3. `mod.toml` and `march.lock` schemas, output folder layout, name prefixing
   format, source map format.
4. Core Rust interfaces between components: AST, typed IR, diagnostics, the
   game-pack trait.

**Then parallel tracks** (each against the contracts, with tests):
- A. Parser + formatter (`march fmt`)
- B. Type checker + comptime evaluator
- C. Code generation (IR → Paradox script, localisation, source maps)
- D. HOI4 game pack: data (incl. CWTools rule import), `event`/`focusTree`
  constructs, focus layout, descriptor
- E. Build tool: `new`, `build`, `install`, `watch`, dependencies, lock file,
  build variants
- F. Assets: PNG → DDS, `.gfx` generation, flags, localisation CSV
- G. Checks: lints, mod conflict checker, `error.log` translator, save-compat
- H. Language server + VS Code extension (after A/B are usable)
- I. `march test`

Ordering/merging details are for the implementation plan.
