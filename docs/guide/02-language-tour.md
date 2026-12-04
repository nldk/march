# 2. Language tour

This chapter walks through everything you can write in a `.march` file, with
small examples. If you know Python, most of it will feel familiar — except
that blocks use braces and every value has a type the compiler checks before
the game ever sees your mod.

The full, precise rules are in the
[language reference](../contracts/01-language-reference.md); this is the
friendly version.

## Contents

1. [Syntax basics](#syntax-basics)
2. [Types and units](#types-and-units)
3. [Effects, triggers and scopes](#effects-triggers-and-scopes)
4. [Events and options](#events-and-options)
5. [Focus trees](#focus-trees)
6. [National spirits](#national-spirits)
7. [Decisions](#decisions)
8. [Characters](#characters)
9. [Opinion modifiers](#opinion-modifiers)
10. [Ideologies](#ideologies)
11. [When things happen: `on`](#when-things-happen-on)
12. [Technologies](#technologies)
13. [States and provinces](#states-and-provinces)
14. [Functions](#functions)
15. [Classes](#classes)
16. [Variables on countries and states: `extend`](#variables-on-countries-and-states-extend)
17. [Compile-time code: `const`, `comptime`, `static assert`](#compile-time-code)
18. [Attributes](#attributes)
19. [Things defined elsewhere: `extern`](#things-defined-elsewhere-extern)
20. [Build variants: `@if`](#build-variants-if)
21. [Raw Paradox script: `paradox { }`](#raw-paradox-script-paradox--)
22. [Modules and imports](#modules-and-imports)
23. [Text and localisation](#text-and-localisation)

## Syntax basics

```march
// A line comment.
/* A block comment. /* They nest. */ */

event Example for Country BEL {
    title = "Example"
    option "OK" {
        if (stability < 30%) {
            stability += 5%
        } else {
            politicalPower += 25
        }
    }
}
```

- **Braces** `{ }` make blocks. Indentation is only for people; `march fmt`
  keeps it tidy (four spaces).
- **Conditions go in parentheses**: `if (…)`, `when (…)`, `requires (…)`.
  Inside them use `&&` (and), `||` (or) and `!` (not) — MARCH turns those
  into Paradox's `AND`, `OR` and `NOT` blocks.
- **A newline ends a statement.** `;` is optional; you need it only to put
  two statements on one line:

  ```march
  effect twoInOne() {
      politicalPower += 1; stability += 1%
  }
  ```

  Without the `;` that line is an error (E0103):

  ```march-invalid
  effect twoInOne() {
      politicalPower += 1 stability += 1%
  }
  ```

- A line that ends with an operator, `,`, `(` or `.` continues on the next
  line, so long conditions can be split:

  ```march
  trigger readyForWar() -> Bool {
      return !atWar &&
          stability > 50% &&
          warSupport > 60%
  }
  ```

  (`march fmt` puts one statement per line and currently joins such
  split expressions back onto one line.)

- One-line blocks work: `option "OK" { politicalPower += 1 }`.
- Names are case-sensitive. MARCH uses `camelCase` for effects, triggers
  and properties (`politicalPower`, `addIdeas`) and `PascalCase` for types
  and your own declarations (`Country`, `BelgiumPeace`) by convention.
- Reserved words: `import pub let var const effect trigger comptime fn
  class extend construct extern static assert if else for in where while
  return true false paradox this`. Words like `event`, `focus`, `option`
  are *not* keywords — the HOI4 game pack defines them (see
  [How it works](06-how-it-works.md)).

## Types and units

Every expression has a type. The basic ones:

| Type | Examples | Notes |
|---|---|---|
| `Int` | `0`, `42`, `1_000` | whole numbers |
| `Fixed` | `1.5`, `0.05` | Paradox decimals, at most 3 digits after the point |
| `Percent` | `5%`, `12.5%` | `5%` is the value `0.05` |
| `Days` | `70 days`, `2 weeks`, `1 month`, `1 year` | week = 7, month = 30, year = 365 days |
| `Bool` | `true`, `false` | |
| `String` | `"Liège"` | text the player sees (becomes localisation) |
| `Ident` | `goal_unknown` | a name, e.g. a sprite or a building type |
| `List<T>` | `[1, 2, 3]` | compile time only |

Plus **scope types** from the game pack (`Country`, `State`, `Character`),
**enums** (`Ideology`: `Democratic`, `Fascist`, `Communist`, `Neutral`),
**reference types** for things you declare (`Event`, `Focus`) and your own
**classes**.

### Units catch real bugs

Paradox stores stability as a fraction: `add_stability = 0.05` means +5%.
Writing `0.5` by accident gives +50%, and the game never tells you. In
MARCH, `stability` has the type `Percent`, so you write what you mean:

```march
effect calmDown() {
    stability += 5%        // add_stability = 0.05
    warSupport -= 2.5%     // add_war_support = -0.025
}
```

and a plain number is rejected:

```march-invalid
effect calmDown() {
    stability += 5         // error[E0303]: unit mismatch — did you mean `5%`?
}
```

The same goes for time: a focus `time` is `Days`, so `time = 70` is an error
and `time = 70 days` is right (MARCH writes the game's `cost = 10`, because
the game counts focus cost in weeks).

Arithmetic keeps units honest: `Percent * Int` is `Percent`, `Days * Int`
is `Days`, `Percent + Percent` is `Percent`, but `Percent + Fixed` is an
error. An `Int` may be used where a `Fixed` is expected, not the other way
round.

When you mean the plain number, say so with `.value`: `5%.value` is `0.05`
and `(2 weeks).value` is `14`.

```march
extend Country {
    var rexistStrength: Percent = 10%
}

effect payTheRexists() {
    politicalPower -= rexistStrength.value * 100   // 10% → 10 political power
}
```

### Compile time and run time

MARCH tracks whether a value is known while compiling (a literal, a `const`,
the result of a `comptime fn`) or only inside the running game (a country's
`stability`, a variable). Some places need a compile-time value — an `@id`,
a `static assert`, text in an id — and give error E0401 if you pass a game
value there. Chapter 5 shows what that looks like.

## Effects, triggers and scopes

Paradox script has **effects** (do something) and **triggers** (check
something). MARCH decides which one you mean from where you write it:
statements in an `option`, `reward`, `immediate` or `effect` function are
effects; expressions in `when (…)`, `if (…)`, `available (…)` or a
`trigger` function are triggers.

### Properties: operators instead of effect names

Common values have operator syntax:

```march
effect properties() {
    politicalPower += 50          // add_political_power = 50
    stability -= 5%               // add_stability = -0.05
    manpower += 10000             // add_manpower = 10000
    commandPower += 10            // add_command_power = 10
    if (atWar && warSupport < 30%) {
        warSupport += 10%
    }
    if (government == Democratic) {
        politicalPower += 10      // has_government = democratic
    }
}
```

Comparisons the game does not have are rewritten: HOI4 only knows `<`, `>`
and `=`, so `stability >= 50%` becomes `NOT = { has_stability < 0.5 }`.

Country properties in the HOI4 pack: `politicalPower`, `stability`,
`warSupport`, `manpower`, `commandPower`, `atWar`, `government`,
`factories`, `civilianFactories`, `militaryFactories`. State properties:
`civilianFactories`, `militaryFactories`, `dockyards`, `infrastructure`
(these four can only be increased — `-=` is error E0306) and `isCoastal`.

### Everything else: calls

Other effects and triggers are called like functions, with the game's name
in camelCase (`add_ideas` → `addIdeas`):

```march
extern idea BelgianNeutrality
extern flag BrusselsCalm

effect calls() {
    addIdeas(BelgianNeutrality)
    setFlag(BrusselsCalm)
    if (hasFlag(BrusselsCalm)) {
        removeIdeas(BelgianNeutrality)
    }
}
```

Named arguments are written `name: value`, after the positional ones:

```march
effect build() {
    capital.addBuildingConstruction(type: arms_factory, level: 2, instant_build: true)
}
```

After `march pack sync`, every effect and trigger in your game's
documentation can be called this way. The documentation does not say what
arguments they take, so MARCH passes them through: nothing gives
`x = yes`, one value gives `x = value`, named arguments give a block, and
a `paradox { }` block is written as the block. A name MARCH does not know
is written as it is (a game name):

```march
effect untyped() {
    addTimedIdea(idea: GER_character_token_air_chief, days: 30)
    // add_timed_idea = { idea = GER_character_token_air_chief days = 30 }
    addTimedIdea(paradox { idea = my_idea days = 30 })
    // add_timed_idea = { idea = my_idea days = 30 }
}
```

One value and named arguments together are error E0307. Without the
game's data (no install, or no `march pack sync`), such calls are unknown
(E0201) — use a `paradox { }` statement there. The HOI4 pack's
hand-written data adds types, units and scope checks for the most common
effects and triggers.

### Scopes

Every effect runs *on* something: a country, a state, a character. That is
the **scope**. Inside a country event the scope is that country.

- `this` is the current scope; `this.stability` and `stability` mean the
  same thing.
- `capital.` switches to the country's capital state;
  `owner.` and `controller.` go from a state to a country.
- `BEL.` switches to a country by its tag; `State(6).` to a state by its
  number.
- `root`, `prev` and `from` are Paradox's `ROOT`, `PREV` and `FROM`.

```march
effect scopes() {
    capital.infrastructure += 1          // capital_scope = { add_building_construction = … }
    BEL.politicalPower += 25             // BEL = { add_political_power = 25 }
    State(6).civilianFactories += 1
}
```

Scopes can be compared with `==` and `!=`. Unless both sides are fixed
game objects (`BEL == GER` is simply false), the game decides, with the
game pack's "is this the same scope" triggers:

```march
event Liberation for State {
    when (owner == BEL && controller != owner)   // is_owned_by = BEL  NOT = { is_controlled_by = OWNER }
    option "OK" {
        if (owner.capital == this) {              // state = THIS.OWNER.CAPITAL
            owner.politicalPower += 10
        }
    }
}

effect checks() {
    if (this == BEL) { politicalPower += 1 }           // tag = BEL
    if (capital == State(6)) { politicalPower += 1 }   // capital_scope = { state = 6 }
    if (root == from) { politicalPower += 1 }          // ROOT = { tag = FROM }
}
```

The type of `from` (and of `prev` at the top of a block) is not known;
it takes the type of the other side. A comparison the pack has no trigger
for (two characters, say) is error E0305.

MARCH checks that each effect fits its scope. `politicalPower` belongs to
countries, so this is error E0301:

```march-invalid
event WrongScope for Country BEL {
    option "OK" {
        capital.politicalPower += 10   // error[E0301]: capital is a State
    }
}
```

### Loops over states and countries

`for` loops over a game **iterator** and becomes Paradox's `every_…`
effect, with `where (…)` as its `limit`:

```march
effect developCoast() {
    for (s in ownedStates where (s.isCoastal)) {
        s.dockyards += 1
    }
}
```

The HOI4 pack's iterators: `ownedStates`, `controlledStates`, `neighbors`
(countries) and `neighborStates`, and from anywhere `allCountries`
(`every_country`) and `allStates` (`every_state`):

```march
effect announce(news: Event) {
    for (c in allCountries) {
        c.fire(news)
    }
}
```

### Provinces

Provinces are named like states, `Province(516)`, and checked against the
game's map. A province is not a scope in HOI4 — you cannot run effects
"in" it — but province parameters take one:

```march
effect fortifyBrussels() {
    State(6).addBuildingConstruction(type: bunker, level: 2, province: Province(516))
    if (controlsProvince(Province(516))) {
        setVictoryPoints(province: Province(516), value: 10)
    }
}
```

In compile-time code `provinces` lists them, with `p.coastal`,
`p.terrain`, `p.continent` and `p.state`.

### Local values

`let` names a value; `var` is a local you can change (it becomes a
temporary Paradox variable when it holds a game value):

```march
effect locals() {
    let bonus = 10
    var total = politicalPower
    total += bonus
}
```

### Calculating with game values

Game values such as `stability`, `politicalPower` or a state's
`civilianFactories` can be used in calculations. MARCH copies them into
the game's temporary variables (`set_temp_variable`, gone when the effect
has run, never in a save game) and does the arithmetic there:

```march
extend Country {
    var readiness: Percent = 0%
}

effect rally() {
    let doubled = stability * 2           // a Percent
    warSupport += doubled
    readiness += stability / 2
    warSupport += (100% - stability) / 10
    politicalPower += BEL.politicalPower / 10
    if (politicalPower > capital.civilianFactories * 10) {
        stability += 1%
    }
}
```

Units still apply: `stability * 2` is a `Percent`, `stability + 5` is an
error (write `5%`), and so is `1 - stability` (write `100% - stability`).
`let` keeps the value it had when it was set. Some read-only values
have no operator of their own but can be read: `armyExperience`,
`navyExperience`, `airExperience`, `navalFactories` — and, once
`march pack sync` has read the installed game, every value the game
documents as a "dynamic variable" (as a decimal number).

Conditions can calculate too; MARCH writes the game's temporary
variables right inside the condition:

```march
event Ready for Country BEL {
    title = "Ready"
    when (stability > warSupport && politicalPower > capital.civilianFactories * 10)
    option "OK" {
        warSupport += 1%
    }
}
```

`manpower` cannot be used this way (error E0309): the game's own
manpower variable can overflow, so the pack does not offer it.

## Events and options

```march
event CrisisInBrussels for Country BEL {
    title = "Crisis in Brussels"
    desc = "The government is under pressure."
    picture = report_event_generic_read_write
    when (!atWar && (government == Democratic || stability < 30%))

    immediate {
        politicalPower -= 10
    }

    option "Call new elections" {
        stability += 5%
    }

    option "Blame the opposition" when (stability > 20%) {
        aiChance = 10
        warSupport += 2%
    }

    option "Ignore it" {
        fire(CrisisInBrussels, delay: 30 days)
    }
}
```

- `for Country BEL` — the scope type picks the kind of event:
  `Country` → country event, `State` → state event (`for State State(6)`),
  `Character` → unit leader event. The target (`BEL`) is optional; without
  it the event can fire for any country.
- Fields (all optional): `title`, `desc`, `picture` (a sprite; `GFX_` is
  added for you), `hidden` (`true` for invisible events), `news` (`true`
  for a news event), `fireOnlyOnce`, `triggeredOnly`, `meanTimeToHappen`.
- `when (…)` is the event's condition. By default an event only fires when
  something fires it; with `meanTimeToHappen = 30 days` the game checks
  `when` itself and fires it on average after that time.
- `immediate { }` runs as soon as the event fires; `after { }` after an
  option is chosen.
- Each `option "Text"` is a button. An option can have its own `when (…)`
  (only shown when true) and `aiChance` (the AI's base weight).
- `fire(Event, delay: …)` fires an event; it is checked like any reference,
  so a typo in the event name is an error at compile time, not a silent
  no-op in game. It writes the effect for the event's kind:
  `country_event`, `news_event` (`news = true`), `state_event` (an event
  `for State`, fired in a state: `capital.fire(StateEvent)`) or
  `unit_leader_event` (`for Character`). Firing a state event on a
  country is error E0301. A state event can say which country it is
  for: `capital.fire(StateEvent, triggerFor: Controller)` (also `Owner`,
  `Occupied`, `From`, `Prev`, `Root`) writes `trigger_for = controller`.

Each event gets a numeric id (`belgium_rework.2`). MARCH remembers the
numbers in `march.ids.toml` so adding or reordering events never changes
existing ids — see [Projects and libraries](04-projects-and-libraries.md#marchidstoml-and-save-games).

## Focus trees

```march
focusTree Belgium for BEL {
    focus Industry {
        name = "Industrial Effort"
        desc = "Modernise the Walloon industry."
        icon = goal_generic_production
        time = 70 days
        reward {
            politicalPower += 100
        }
    }

    focus Factories requires (Industry) {
        name = "Build Factories"
        reward { capital.civilianFactories += 2 }
    }

    focus Neutrality requires (Industry) excludes (Alliance) {
        name = "Armed Neutrality"
        reward { warSupport += 5% }
    }

    focus Alliance requires (Industry) excludes (Neutrality) {
        name = "Seek Allies"
        available (!atWar)
        reward { stability += 5% }
    }

    focus Fortify requires (Factories || Neutrality) {
        name = "Fortify the Border"
        time = 35 days
        bypass (militaryFactories > 30)
        aiWeight = 5
        reward { politicalPower += 50 }
    }
}
```

- `focusTree Belgium for BEL` — a tree for Belgium; it replaces Belgium's
  vanilla tree. `default = true` makes it the tree for every country without
  its own (instead of the vanilla generic tree). A tree with neither is used
  by no country (warning W1316). When several mods give a country a tree,
  the highest `weight` wins: MARCH uses 20 for the `for` country (vanilla
  trees use 10) and 2 for a default tree (the generic tree uses 1); write
  `weight = 50` to outbid another mod.
- `requires (A)` — prerequisite. `requires (A && B)` needs both;
  `requires (A || B)` needs either. You can mix them:
  `requires (A && (B || C))`. `!` is not allowed (error E0302), and a
  focus can only require focuses of its own tree (E0610).
- `excludes (X)` — mutually exclusive; MARCH writes it on both focuses, so
  you only say it once (writing it twice, as above, is fine too). Several
  are joined with `||` (`excludes (X || Y)`: each of them excludes this
  focus); `&&` is error E0302, since "not both together" cannot be
  written in the game's focus files.
- `available (…)`, `bypass (…)` — conditions.
- `time` (default `70 days`), `icon` (default `goal_unknown`; `GFX_` is
  added; an image of your own from `icons/focus/industry.png` is
  `icon = industry`), `aiWeight` (default 1), `name` (required) and `desc`.
- `reward { … }` — runs on the country when the focus completes.

Focus names must be unique within your mod (they become
`belgium_rework__Industry` and so on; a clash is error E0701).

### Layout: automatic, with overrides

You never write `x` and `y`. Each focus is placed one row below its
lowest prerequisite, children are centred under their parent and branches
never overlap. To move a single focus, use `@layout`:

```march
focusTree BelgiumLayout for BEL {
    focus Root {
        name = "Root"
    }

    @layout(below: Root)
    focus Left requires (Root) {
        name = "Left"
    }

    @layout(rightOf: Left)
    focus Right requires (Root) {
        name = "Right"
    }

    @layout(x: 6, y: 0)
    focus Standalone {
        name = "Off to the side"
    }
}
```

`below`, `rightOf` and `leftOf` place a focus relative to another one
(focuses that depend on it move along); `x:`/`y:` pins exact grid
coordinates. `@layout(dx: 2, dy: 1)` moves just this focus two units right
and one row down from where the automatic layout puts it — nothing else
moves (this is what dragging a focus in MARCH Studio writes). `dx` and
`dy` may be negative, and either can be left out. To see the result without starting the game, run
`march preview` — it writes `target/preview.html`, a drawing of every
focus tree.

## National spirits

A national spirit (an "idea" in the game files) is a `spirit`:

```march
spirit WarEconomy for BEL {
    name = "War Economy"
    desc = "The nation prepares for the worst."
    picture = generic_production_bonus
    modifiers {
        stability = -5%
        productionSpeedIndustrialComplex = 10%
        politicalPowerGain = 0.1
    }
    available (!atWar)
    cancelIf (stability < 20%)
    onAdd { politicalPower += 10 }
}
```

- `modifiers { … }` — the spirit's bonuses and penalties, one
  `modifier = value` per line. Every modifier has a type and unit:
  `stability = -5` is error E0303 (did you mean `-5%`?), an unknown name is
  E0611. MARCH names are the game's names in camelCase, without a trailing
  `_factor` (`stability_factor` → `stability`,
  `production_speed_industrial_complex_factor` →
  `productionSpeedIndustrialComplex`); when a modifier without `_factor`
  exists too, the `_factor` one keeps it (`conscriptionFactor`). The pack
  ships the common ones; `march pack sync` adds every modifier of your
  game version. Anything else: `paradox { custom_modifier_tooltip = x }`
  inside the block.
- `picture` — the game shows sprite `GFX_idea_<picture>`
  (`generic_production_bonus` → `GFX_idea_generic_production_bonus`). An
  image of your own in `icons/ideas/war.png` is `picture = war`.
- `allowed (…)`, `allowedCivilWar (…)`, `available (…)`, `visible (…)`,
  `cancelIf (…)` (the spirit is removed when it becomes true);
  `onAdd { … }`, `onRemove { … }`; `hidden = true` hides it.
- `for BEL` adds `original_tag = BEL` to `allowed`, as the game's own
  spirits do.

Research and equipment bonuses, and modifiers against one country, are
written inside the spirit:

```march
spirit Arsenal for BEL {
    name = "Arsenal of Democracy"
    researchBonus { category = industry; bonus = 20% }
    equipmentBonus {
        equipment = infantry_equipment
        instant = true
        buildCostIc = -10%
        reliability = 5%
    }
    targetedModifier for GER {
        modifiers { attackBonusAgainst = 10%; defenseBonusAgainst = 10% }
    }
}
```

- `researchBonus` — faster research in one of the game's research
  categories (`industry`, `electronics`, `land_doctrine`, …).
- `equipmentBonus` — one equipment type, archetype or group of the game
  (`infantry_equipment`, `light_tank_chassis`,
  `mio_cat_eq_all_small_plane`) with percentage changes to its stats:
  `buildCostIc`, `reliability`, `softAttack`, `hardAttack`, `breakthrough`,
  `armorValue`, `maximumSpeed`, `airRange`, `airAttack`, `navalSpeed`, ….
  `instant = true` also improves what is already designed.
- `targetedModifier for GER { modifiers { … } }` — modifiers that only
  apply against Germany.

Research categories and equipment names are checked against your
installed game (W0301 without it).

Give and take spirits with effects:

```march
event NewCourse for Country BEL {
    title = "A New Course"
    option "Prepare" {
        addIdeas(WarEconomy)
        addTimedIdea(WarEconomy, 180 days)
    }
    option "Calm down" {
        if (hasIdea(WarEconomy)) { removeIdeas(WarEconomy) }
    }
}
```

`swapIdeas(remove: A, add: B)` replaces one spirit with another. A spirit
of the base game or another mod needs an `extern idea` first.

## Decisions

Decisions live in a category:

```march
decisionCategory BelgianPolitics for BEL {
    name = "Belgian Politics"
    icon = generic_political_actions
    visible (stability < 70%)

    decision ReformCabinet {
        name = "Reform the Cabinet"
        cost = 50
        days = 30 days
        fireOnlyOnce = true
        available (!atWar)
        modifiers { politicalPowerGain = 0.2 }
        complete { stability += 5% }
        remove { politicalPower += 25 }
    }
}
```

- Category: `name`, `desc`, `icon` (sprite `GFX_decision_category_<icon>`;
  your own: `icons/decision_categories/`), `picture` (sprite
  `GFX_decision_cat_picture_<picture>` beside the description), `priority`,
  `visibleWhenEmpty`, `allowed (…)`, `visible (…)`. `for BEL` limits it to
  Belgium (`original_tag = BEL` in `allowed`).
- Decision: `name`, `desc`, `icon` (sprite `GFX_decision_<icon>`; your
  own: `icons/decisions/`), `cost` (political power), `days` (it stays
  active this long, then `remove { … }` runs), `reEnableAfter`,
  `fireOnlyOnce`, `priority`, `aiWeight`; `allowed`, `visible`,
  `available` and `cancelIf` conditions; `complete { … }`, `remove { … }`,
  `onCancel { … }` and `modifiers { … }` (while active).

A **mission** is a decision with `missionDays`: it starts when its
`activation` condition holds, succeeds (running `complete`) when
`available` holds, and runs `timeout { … }` when time runs out.
`activation` or `timeout` on a decision without `missionDays` is error
E1317.

```march
decisionCategory Crises for BEL {
    name = "Crises"

    decision GovernmentCrisis {
        name = "Government Crisis"
        missionDays = 60 days
        isGood = false
        activation (stability < 20%)
        available (stability > 40%)
        timeout { stability -= 10% }
    }
}
```

A **targeted decision** is taken on another country or on a state: the
game lists it once per target. `target = Country` or `target = State`
makes one, and inside it `from` is the target:

```march
decisionCategory Works for BEL {
    name = "Public Works"

    decision FloodDefences {
        name = "Flood Defences"
        target = State
        targetStates = [State(6), State(7)]   // only these (picked on the map in Studio)
        mapMode = mapAndDecisions             // also on the map
        targetIf (from.controller == root)    // which targets get an entry
        available (from.isCoastal)
        cost = 25
        complete { from.infrastructure += 1 }
    }

    decision SupportAlly {
        name = "Support an Ally"
        target = Country
        targetArray = allies                  // the countries in our faction
        available (from.stability < 50%)
        complete { from.stability += 5% }
    }
}
```

- `targetStates = [ … ]` / `targetCountries = [ … ]` — the only
  candidates; without them every state (or country) is tried.
- `stateTarget` — which states are tried: `OwnedStates`,
  `ControlledStates`, a continent (`Europe`, `Asia`, …); default `Any`.
- `targetArray` — candidates from an array of the acting country:
  `allies`, `factionMembers`, `subjects`, `enemies`, `neighbors`,
  `occupiedCountries`, …, or states: `coreStates`, `ownedStates`,
  `controlledStates`.
- `targetIf (…)` is checked once a day per target, `targetRootIf (…)`
  once a day for your country only (keep the expensive checks there).
  `targetsDynamic = true` re-reads changing lists; `targetNonExisting =
  true` also targets countries that do not exist (yet).
- `from` is typed by `target`: `from.isCoastal` on a `target = Country`
  decision is an error. A targeting field without `target`, or of the
  other kind (`targetStates` on a country target), is error E1319.

To add decisions to one of the **game's categories** (Political Actions,
Economy, …) instead of a category of your own, name it with
`extendCategory`:

```march
extendCategory political_actions for BEL {
    decision MobiliseUnions {
        name = "Mobilise the Unions"
        cost = 75
        complete { stability += 5% }
    }
}
```

The category's name is the game's (`political_actions`,
`economy_decisions`, `foreign_politics`, … from
`common/decisions/categories`), checked against your installed game. Only
your decisions are written; the game's category and its own decisions
stay as they are. `for BEL` makes the decisions Belgium's only.

Effects: `activateDecision(D)`, `activateMission(D)`, `removeMission(D)`;
conditions: `hasDecision(D)`, `hasActiveMission(D)`.

## Characters

Country leaders, advisors, generals and admirals are `character`s with
one or more roles:

```march
character LeopoldIII for BEL {
    name = "Leopold III"
    portrait = portrait_BEL_king_leopold_iii
    recruitAtStart = true
    countryLeader {
        ideology = conservatism
    }
    corpsCommander {
        skill = 3
        attack = 2
        defense = 3
        planning = 2
        logistics = 2
        traits = [career_officer, organizer]
    }
}

character PaulVanZeeland for BEL {
    name = "Paul van Zeeland"
    recruitAtStart = true
    advisor {
        slot = politicalAdvisor
        cost = 150
        traits = [captain_of_industry]
    }
}
```

- Roles: `countryLeader { ideology traits }` (several for several
  ideologies), `advisor { slot cost traits aiWeight allowed (…)
  available (…) visible (…) onAdd { } onRemove { } }` (slots
  `politicalAdvisor`, `theorist`, `armyChief`, `navyChief`, `airChief`,
  `highCommand`), `corpsCommander` and `fieldMarshal` (`skill`, `attack`,
  `defense`, `planning`, `logistics`, `traits`), `navyLeader` (`skill`,
  `attack`, `defense`, `maneuvering`, `coordination`, `traits`).
- Ideologies and traits are written as in the game files
  (`conservatism`, `career_officer`) and checked against your installed
  game; without the game they are accepted with warning W0301.
- `portrait` — a sprite (`GFX_` is added; default `portrait_unknown`), or
  your own image from `icons/portraits/` by its key (`icons/portraits/leopold.png`
  → `portrait = leopold`; 156 × 210 like the game's portraits).
- `gender = Female`.
- `recruitAtStart = true` puts the character in the `for` country when a
  new game starts; `promoteAtStart = true` also makes them leader of their
  party (the country leader if it rules). Both need `for` a tag, and
  `promoteAtStart` a `countryLeader` role (error E1318).

Your own traits are `trait`s; characters use them like the game's:

```march
trait IronWill {
    kind = countryLeader
    name = "Iron Will"
    desc = "Never bends."
    modifiers { stability = 5%; politicalPowerGain = 0.1 }
}

trait TrenchVeteran {
    kind = land
    name = "Trench Veteran"
    defense = 2
    modifiers { armyCoreDefence = 5% }
}

character Emile for BEL {
    name = "Émile Galet"
    countryLeader { ideology = conservatism; traits = [IronWill] }
    corpsCommander { traits = [TrenchVeteran, career_officer] }
}
```

- `kind` — who can have it: `countryLeader` (country leaders and
  advisors), `land` (generals and field marshals), `corpsCommander`,
  `fieldMarshal`, `navy`, or `anyUnitLeader`. A trait on a role it does
  not fit (an Iron Will general) is error E0302; the game's own traits are
  checked per role too (a navy trait of the game on a general is unknown
  there).
- Country leader traits: `modifiers`, `equipmentBonus`,
  `targetedModifier` (as in spirits). Army and navy leader traits:
  `modifiers` (for the troops they lead), skill bonuses `attack`,
  `defense`, `planning`, `logistics`, `maneuvering`, `coordination`, and
  `traitType` (`personality` by default; `basic`, `status`, `assignable`,
  …). Mixing the two is error E1321.

During the game: `recruitCharacter(C)`, `retireCharacter(C)`,
`promoteCharacter(C)` and the condition `hasCharacter(C)`. A character
of the base game is `extern character GER_erwin_rommel`.

## Opinion modifiers

What one country thinks of another moves with opinion modifiers. The game
has its own (`large_increase`, `protest_action_light`, …); a mod defines
more with `opinionModifier`:

```march
opinionModifier DutchRivalry {
    name = "Old Rivalry"     // shown in the diplomacy screen
    value = -20
    decay = 1                // fades by 1 a day
    months = 12              // or `days`, `years`: gone after a year
    min = -50                // the value stays between these
    max = 0
}

opinionModifier BeneluxTrade {
    name = "Benelux Trade"
    value = 15
    trade = true             // counts as trade opinion
}

event BeneluxTalks for Country BEL {
    title = "Benelux Talks"
    option "Sign" {
        addOpinionModifier(target: HOL, modifier: BeneluxTrade)
        reverseAddOpinionModifier(target: HOL, modifier: large_increase)
        removeOpinionModifier(target: HOL, modifier: DutchRivalry)
    }
}
```

- The mod's modifiers and the game's are used the same way: the effects
  above, the condition `hasOpinionModifier(BeneluxTrade)`, and a setup's
  `diplomacy { opinion { FRA += DutchRivalry } }` (below). A name that is
  neither is an error (with the game installed; a warning, W0301, without).
- A modifier lasts until removed unless it has one of `days`, `months` or
  `years`; more than one is error E1380. `value = 0` changes nothing
  (warning W1380).
- `target = true` writes the game's `target = yes`.

## Ideologies

A mod adds ideologies with `ideology`, and changes the game's with
`extend ideology`:

```march
ideology Monarchism {
    name = "Monarchist"              // the adjective, as "Fascist"
    noun = "Monarchism"              // as "Fascism"
    desc = "Royal Rule"              // the kind of state
    colour = rgb(130, 60, 160)       // required (E1360)
    rules { canCreateFactions = true; canPuppet = true }
    modifiers { stability = 5% }     // for countries it rules
    ai = neutral                     // which of the game's AI behaviours

    subIdeology absoluteMonarchy { name = "Absolute Monarchy" }
    subIdeology constitutionalMonarchy {
        name = "Constitutional Monarchy"
        canBeRandomlySelected = false    // never given to random leaders
    }
    party BEL { name = "Royalists"; long = "Royalist Union of Belgium" }
}

extend ideology democratic {
    rules { canPuppet = true }       // sets this rule, keeps the others
    subIdeology christianDemocracy { name = "Christian Democracy" }
}
```

- The mod's ideologies work wherever the game's do: `hasGovernment(Monarchism)`,
  `government == Monarchism`, a setup's `politics { ruling = Monarchism;
  popularity { Monarchism = 30% } }`; its sub-ideologies in a country
  leader's `ideology = absoluteMonarchy`. They get the mod's prefixed id
  (`belgium__Monarchism`; `@id("monarchism")` pins one).
- `rules` takes the game's rules by their camelCase names
  (`canCreateFactions`, `canJoinFactions`, `canGuaranteeOtherIdeologies`,
  …; another name is E1362, with a suggestion). Other fields follow the
  game's keys: `canCollaborate`, `canHostGovernmentInExile`,
  `canBeBoosted`, `warImpactOnWorldTension`, `factionImpactOnWorldTension`,
  `factionModifiers { … }`, `factionNames = ["…"]`, `aiWantedUnitsFactor`.
- An ideology without sub-ideologies can't be any leader's (warning
  W1360). A name the game already uses for an ideology or sub-ideology is
  E1361: change the game's with `extend`, or pick another name.
- `extend ideology` changes only what it names; everything else in the
  game's ideology stays.
- Localisation is generated: the name, noun and description, the
  ideology's drift and acceptance modifiers ("Daily Monarchism Support"),
  sub-ideology names and descriptions, and party names (`party BEL`).
  Its icon is `icons/ideologies/Monarchism.png` (named like the ideology).
- The game keeps its ideologies in `common/ideologies/00_ideologies.txt`;
  MARCH adds new ones there too (and the `extend` changes, in the same
  file), so building needs the game installed.

## When things happen: `on`

The game runs *on_actions* when something happens: a war is declared, a
country capitulates, a state changes hands, a new game starts. `on` adds
effects to them:

```march
on warDeclared {
    if (defender == BEL) {
        defender.addStability(10%)
        attacker.addStability(-2%)
    }
    randomEvents { 100 = WarDeclared }   // one of these fires, by weight
}

on stateControlChanged {
    if (state.isCoastal) { oldController.addStability(-1%) }
}

on startup {                // a new game starts: runs in no country
    BEL.addStability(5%)
}

on monthly for BEL {        // on_monthly_BEL: Belgium only
    politicalPower += 5
}
```

- Each on_action is typed with the scopes the game runs it in. In `on
  warDeclared`, `attacker` (the game's ROOT) and `defender` (FROM) are
  countries, so `defender.owner` is an error (a state's owner) and
  `defender.addStability(5%)` is written `FROM = { add_stability = 0.05 }`.
  `this`, `root` and `from` work too; the names are only known inside
  their `on` block.
- Some names: `warDeclared` (`attacker`, `defender`), `capitulation`
  (`loser`, `winner`), `annexation` (`winner`, `annexed`), `puppeted`
  (`puppet`, `overlord`), `peace`, `civilWarEnd` (`winner`, `loser`),
  `stateControlChanged` (`newController`, `oldController`, `state`),
  `coupSucceeded`, `governmentChanged`, `factionJoined` (`member`,
  `leader`), `navalInvasion` (`invader`, `invadedState`),
  `unitLeaderCreated` (`leader`, `country`), `daily`/`weekly`/`monthly`.
  The editor completes them all and says who is who; the full list with
  the game's names is `packs/hoi4/data/overlay/on_actions.toml`.
- `startup` runs once when a new game starts (not when a save is loaded)
  and in no country: name the countries it changes, or loop over them.
- `for BEL` works on `daily`, `weekly` and `monthly` only (the game's
  `on_daily_BEL`); on another on_action it is error E1371.
- `randomEvents { 50 = A; 25 = B }` fires one of the events, picked by
  weight, in the on_action's scope (for `warDeclared`, the attacker).
  Weights are positive whole numbers (E1370 otherwise).
- All `on` blocks of the project, in any file, end up in one
  `common/on_actions/<mod>_on_actions.txt`, merged per on_action in
  declaration order, after what characters (`recruitAtStart`) and
  `extend` variables set at the start of a game. The game merges that
  file with its own on_actions and other mods', so nothing is replaced.

## Technologies

A new technology sits in one of the research screen's folders and hangs
off a technology already there:

```march
technology BelgianRifle {
    name = "FN Model 1938"
    desc = "A Belgian bolt-action rifle."
    folder = infantry_folder
    x = 2                        // column
    y = 1938                     // the folder's 1938 row (or a row number)
    cost = 1.5
    year = 1938
    after = [infantry_weapons1]  // the game's technology it follows
    categories = [infantry_weapons]
    enables = [infantry_equipment_2]
    stats for category_light_infantry { softAttack = 5% }
    stats for infantry { maxOrganisation = 2 }
    allowed (originalTag(BEL))
}

technology AlbertCanalPlans {
    name = "Albert Canal Plans"
    hidden = true                // given by an effect, not researched
    modifiers { researchSpeed = 2% }
}
```

- The screen only shows a technology that a shown technology of the same
  folder leads to. A new technology whose `after` chain reaches none is
  error E1351; the help names some shown ones to hang it off. A
  technology given only by effects says `hidden = true` and needs no
  folder; any other needs one (E1350).
- `after = [infantry_weapons1]` writes the path inside the game's
  `infantry.txt` (only that change: the rest of the file is the game's).
  `afterCost { infantry_weapons1 = 0.5 }` sets that path's cost factor.
  `after` may name the mod's own technologies too; one that comes after
  itself is error E1352.
- A `y` from 1900 on is a year: the folder's row for it, read from the
  installed game (E1354 if the folder has no such year; without the game
  it is row 0 with warning W1351, so give the row number then). Two
  technologies on one cell get warning W1350.
- `stats for X { … }` changes the stats of the sub-unit or unit category
  `X` (E1353 for anything else); the editor completes the stat names.
- Also: `enablesUnits`, `enablesEquipmentModules`, `enablesBuildings {
  radar_station = 1 }`, `xor`, `dependencies`, `allowBranch (…)`,
  `onResearchComplete { … }`, `aiWeight`. The technology's id is
  `<mod>__BelgianRifle`; its icon is `icons/technologies/BelgianRifle.png`.

The game's own technologies are changed with `extend`, key by key;
everything not mentioned stays as the game has it:

```march
extend technology infantry_weapons2 {
    cost = 1.4
    stats for category_light_infantry { softAttack = 10% }
}

extend technology basic_machine_tools {
    modifiers { researchSpeed = 1% }
    modifiers -= [productionFactoryMaxEfficiency]
    categories += [infantry_weapons]
    after += [BelgianRifle]          // a new path from it
}
```

All changes to one game file (several `extend`s, new technologies'
paths) end up in one patched copy of it. Replacing or removing the
game's paths (`after =`, `after -=`) is error E1355. The editor completes
the game's technologies after `extend technology `.

## States and provinces

A mod can draw the map's states anew. A **new state** gets the number
after the game's highest state, so code never writes its number: it names
it, like the game's own named states.

```march
state Kempen {
    name = "Kempen"
    provinces = [Province(6446), Province(11506)]
    category = rural                 // state_category (required)
    manpower = 120000
    owner = BEL
    cores += [BEL]
    buildings { infrastructure = 3 }
    victoryPoints { Province(6446) = 5 }
    at 1939.1.1 { owner = GER }
}

setup BEL { capital = Kempen }
effect claimIt() { Kempen.addCoreOf(NED) }
```

A new state takes everything a state's `setup` takes (see
[Starting positions](#starting-positions)), plus its `name` and its
`provinces`. Its list is written whole: `provinces -= [...]` in a new
state is an error (E1399). Without `name` the build warns (W1393) and the
game shows its MARCH name (`Kempen`). A province is in exactly one state: listing it in a new state
takes it out of the state it was in, **with its victory points and
province buildings**, including those the game adds at a later date.

The game's own states change provinces in their setup, with `+=` (moved
in, from wherever they were) and `-=` (moved out; then another state must
take them):

```march
setup State(6) { provinces -= [Province(3576)] }
setup State(7) { provinces += [Province(3576)] }
```

A `-=` of a province the state does not hold takes nothing out; the build
warns and names the state the province is in (W1392). Victory points and
province buildings follow their province: giving them in a state the
province has left is an error that says where it is now (E1324).

`provinces = [...]` is not allowed on a game state (E1397): the game needs
every state number, so a game state keeps at least one province (E1392).
A province's terrain is a `province` change:

```march
province Province(6446) { terrain = forest }
```

Land provinces take land categories and sea and lake provinces water ones
(`ocean`, `lakes`); the other way round is an error (E1323).

The build checks the whole map at once: a province in two states (E1390),
a land province in none (E1391), a sea province in a state (E1394), a new
state without provinces (E1393) or `category` (E1395), a state of only
lakes (E1392, E1393: lakes can join a state, but a state needs land), and warns when a
new state's provinces do not touch, or a change splits a game state
(W1390: a state the game itself splits, like one with islands, is only
warned about when the mod splits it further), or a new state has no owner
(W1391). It writes the changed state files, the new ones, and the map files
that follow the states: `map/buildings.txt` (every state keeps one air
base, one radar, six factory slots, …), `map/definition.csv` (terrain) and
the supply areas. Those map files are written whole, so two mods that both
change states clash.

Compile-time code sees the map as the mod draws it:
`Province(6446).state` is `Kempen` once Kempen lists it (and `State(7)`
once `setup State(7)` takes it with `+=`), and a changed or new state's
`coastal` follows its provinces.

**Numbers stay put.** The numbers of new states are kept in
`march.ids.toml` under `[numbered]`, in order: removing a state moves the
later ones down (no gaps), and the build warns (W0705) when a number
changes, as saves made before no longer match. Rename one with
`@renamedFrom(OldName)` to keep its number. A build needs the game's data
to number new states (E0705 without it).

## Starting positions

How a country or a state looks when the game starts is written as
**changes to the game's own history file**: a `setup` names what is
different, everything else stays as the game has it (including its DLC
branches, variables and later bookmarks).

```march
setup BEL {
    capital = State(6)
    stability = 65%
    warSupport = 15%
    researchSlots = 3
    politics {
        ruling = democratic
        lastElection = 1932.11.27
        popularity { democratic = 60%; fascism = 15%; communism = 5%; neutrality = 20% }
    }
    leader = BEL_hubert_pierlot          // recruited and promoted
    recruit += [BEL_paul_henri_spaak]
    spirits += [WarEconomy]              // a spirit of the mod …
    spirits -= [BEL_neutrality_idea]     // … or of the game
    research += [infantry_weapons1]
    diplomacy {
        guarantee += [NED, LUX]
        opinion { NED += 20; FRA += DutchRivalry }
        faction { name = "Benelux"; members += [NED, LUX] }
    }
    flags += [ReworkActive]
    variables { neutrality_points = 10 }
    at 1939.1.1 { stability = 55% }      // from the 1939 bookmark on
}

setup State(6) {
    owner = NED                          // the controller follows
    cores += [NED]; cores -= [BEL]
    category = city
    manpower = 1200000
    buildings { infrastructure = 4; arms_factory = 2 }
    provinceBuildings Province(6446) { naval_base = 3 }
    victoryPoints { Province(6446) = 10 }
    resources { steel = 6 }
}
```

- `field = value` replaces the game's value, for every player whatever DLC
  they own (also inside the game's `has_dlc` branches). When a later
  bookmark of the game sets it again (Belgium's 1939 politics), that re-set
  is dropped so your value holds.
- `field += [..]` adds for every player; `field -= [..]` removes wherever
  the file has it, and warns (W0904) when the game file doesn't have it.
- `at 1939.1.1 { … }` takes the same entries from that date on;
  `withDlc "By Blood Alone" { … }` / `withoutDlc "…" { … }` only for
  players with / without that DLC.
- Game things are named as in the game files (`democratic`,
  `infantry_weapons1`, `faction_template_allies`); the mod's own spirits,
  characters and flags by their MARCH names. Countries are tags, states
  `State(6)`, provinces `Province(6446)`.
- Diplomacy where the country is the junior side — `overlord = FRA`
  (with `autonomy = autonomy_dominion`), `joinFaction = ENG` — is written
  into its own file as effects of the other country.
- `opinion { … }` takes a number (`NED += 20`: a starting opinion of
  that size, through a modifier the build defines) or an opinion
  modifier, the mod's or the game's (`FRA += DutchRivalry`; `-=` removes
  one the game gives).
- A faction uses the installed game's templates (`template =
  faction_template_allies`; default `faction_template_generic`); `name`
  replaces the template's name.

`march build` reads the country's or state's file from the game install
(`history/countries/BEL - Belgium.txt`, `history/states/6-Belgium.txt`;
with a build variant's `[mods]`, the file as it stands after them),
applies the changes and writes the whole file under the same name, with a
first line naming the game version it was patched from — rebuild after a
game update. Without the game installed a setup is an error (E0909); one
country or state can have only one `setup` (E0612, also across
libraries). A state given to a country without a core on it, while it was
a core of the previous owner, is a warning (W0905).

In VS Code, hovering a field of a setup shows the game's own value
("game: `70%`").

## Starting armies

A country's army at the start of the game goes inside its `setup` as
`army { … }`: division templates, divisions, air wings and production
lines.

```march
setup BEL {
    army {
        template Infanterie {
            name = "Division d'Infanterie"   // the name in the game; default: Infanterie
            regiments = [[infantry, infantry, infantry], [infantry, infantry, infantry], [artillery_brigade]]
            support = [engineer, recon]
            namesGroup = BEL_INF_01
        }
        division "1e Infanterie" { template = Infanterie; at = Province(6446); experience = 10%; equipment = 80% }
        division { template = Infanterie; at = Province(516); nameOrder = 2 }
        production { equipment = infantry_equipment_1; factories = 2; progress = 50% }
    }
}
```

- `regiments` is a list of columns, each listed top to bottom; a template
  has at most 5 columns of 5 regiments and 5 support companies (E1340).
- A division without a name is named from its template's names group;
  `nameOrder = 2` takes the second name of the list.
- Sub-units (`infantry`, `armored_car`) and equipment are checked against
  the installed game. Something only a DLC unlocks — `armored_car` needs La
  Resistance, the new plane airframes need By Blood Alone — is an error
  (E1342) unless your `mod.toml` says the mod needs that DLC
  (`requires_dlc = ["La Resistance"]` under `[mod]`) or the army is inside
  `withDlc "La Resistance" { … }`.

The build writes the army to its own files (`history/units/<mod>_BEL.txt`
and `…_air.txt`) and changes Belgium's history file to load them, for
every player whatever DLC they own and at every bookmark. Only what the
army has is replaced: an army without air wings keeps the game's air force.

Different armies for different players and dates:

```march
setup BEL {
    army { template T { regiments = [[infantry, infantry]] } }   // everyone
    withDlc "By Blood Alone" {
        army { airWing { at = State(6); equipment = small_plane_airframe_1; amount = 24; design = "Hawker Fury"; creator = ENG } }
    }
    withoutDlc "By Blood Alone" {
        army { airWing { at = State(6); equipment = fighter_equipment_1; amount = 24 } }
    }
    at 1939.1.1 {
        army { template T39 { regiments = [[infantry, infantry, infantry]] } }   // from the 1939 bookmark on
    }
}
```

Anything the army language has no field for goes in `paradox { … }`
inside the part it belongs to (`force_equipment_variants` in a division,
`priority = 2` in a template). In the Studio, "Edit the army" imports the
game's army of a country as this text, nothing lost.

## Functions

Functions keep code in one place. There are three kinds:

```march
effect giveFactories(state: State, amount: Int = 1) {
    state.civilianFactories += amount
}

trigger isStrong(country: Country) -> Bool {
    let industrial = country.factories > 50
    return industrial && country.stability > 60%
}

comptime fn cost(tier: Int) -> Days {
    return tier * 35 days
}

event StrongBelgium for Country BEL {
    title = "Strength"
    when (isStrong(this))

    option "Build" {
        giveFactories(capital, amount: 2)
    }
}
```

- `effect` functions do things. They cannot return a value (the game has
  no way to return one).
- `trigger` functions check things and return `Bool`. Their body may only
  contain `let`, `if`/`else` and `return`.
- `comptime fn` runs while compiling; use it to compute numbers, names or
  durations (`time = cost(3)`).

Parameters have types; defaults (`amount: Int = 1`) make them optional;
callers can name them (`amount: 2`).

An `effect` or `trigger` runs in the scope it is called in. Put a scope in
front to run it somewhere else: in a state event, `owner.industrialDividend()`
runs `industrialDividend` for the state's owner (`owner = { … }`).

Functions are an organising tool: MARCH decides what reaches the game files.
A small function or one used once is pasted in place; a large one used in
many places becomes one scripted effect or scripted trigger; an unused one
is dropped. Force a choice with `@inline` or `@scriptedEffect`. Effect and
trigger functions may not call themselves, directly or through each other
(E0501) — the game cannot run recursion.

## Classes

A class is a template for content. It never reaches the game; each use
pastes its declarations, with the parameters filled in:

```march
class IndustryBranch(state: State, start: Focus) {
    focus Infra requires (start) {
        name = "Infrastructure in ${state.name}"
        time = 35 days
        reward { state.infrastructure += 1 }
    }
    focus Factories requires (Infra) {
        name = "Factories in ${state.name}"
        reward { state.civilianFactories += 2 }
    }
}

class CoastalBranch(state: State, start: Focus) : IndustryBranch(state, start) {
    focus Dockyard requires (Factories) {
        name = "Dockyard in ${state.name}"
        reward { state.dockyards += 1 }
    }
}

focusTree BelgiumIndustry for BEL {
    focus Industry {
        name = "Industrial Effort"
        reward { politicalPower += 50 }
    }
    IndustryBranch(State(34), Industry)    // Wallonia
    CoastalBranch(State(6), Industry)      // Flanders (coastal)
}
```

Each instance gets its own ids: `belgium_rework__IndustryBranch_34_Infra`,
`belgium_rework__CoastalBranch_6_Infra`, … (the arguments are part of the
name; references such as `Industry` are left out). `CoastalBranch` inherits
everything from `IndustryBranch` and adds a focus; a function with the same
name as one in the base class replaces it. Classes can also hold `const`s and
functions.

## Variables on countries and states: `extend`

`extend` adds your own data and methods to a scope type. Variables become
real Paradox variables stored on each country (or state), so they survive
saving and loading:

```march
extend Country {
    var warReadiness: Percent = 0%

    effect mobilize(level: Int) {
        this.warReadiness += level * 5%
        this.stability -= 2%
    }

    trigger isReady() -> Bool {
        return this.warReadiness >= 50%
    }
}

event Mobilisation for Country BEL {
    title = "Mobilisation"
    when (!this.isReady())

    option "Mobilise" {
        BEL.mobilize(2)
    }
}
```

The variable is stored as `belgium_rework__warReadiness`, so it cannot
clash with another mod's variable. Every variable starts at 0 in the game;
another default (`var warReadiness: Percent = 10%`) is set for every
country (or state) when a new game starts, in
`common/on_actions/belgium_rework_on_actions.txt`. Saves started before
the variable existed, and countries that appear later in a game (released
nations, civil wars), still start at 0. Characters cannot get a default
(error E0311).

Inside a country scope, methods are called like variables are read,
without `this.`: `mobilize(2)` in a focus reward or in another `extend
Country` method is `this.mobilize(2)`.

Another country's variable reads like any value: `warReadiness +=
GER.warReadiness / 2`.

A `Bool` variable is a flag you can test directly. The game stores numbers
only, so `true` is written 1 and `false` 0:

```march
extend Country {
    var rexBanned: Bool = false
}

option "Ban Rex" when (!rexBanned) {
    rexBanned = true            // set_variable = { m__rexBanned = 1 }
}

option "Lift the ban" when (rexBanned) {   // check_variable = { m__rexBanned > 0 }
    rexBanned = false
}
```

### Changing the game's own objects: `extend <construct>`

`extend` followed by a construct keyword and the name of one of the
game's objects changes that object instead of declaring a new one:

```march
extend technology infantry_weapons1 {
    cost = 0.8                       // replaces the game's value
    enables += [infantry_equipment_0]  // list fields take += and -=
}
```

The game object goes by its game name. MARCH finds the game file that
defines it (after the build variant's `[mods]`), applies the changes and
writes the whole file under its own name; everything you don't mention
stays as the game has it, and several changes to objects of one file end
up in that one file. Only constructs the game pack marks as extendable
take `extend` (E0614 lists them); one `extend` per object (E0612). The
editor completes them after `extend`. `extend Country { … }` — a type
followed by `{` — is still the type extension above.

## Compile-time code

### `const`

```march
const BonusFactories = 1
const BranchCost: Days = 35 days
```

### `comptime` blocks

A `comptime { }` block runs while compiling and can create declarations.
It can read the game's own data from your installed HOI4: `states` and
`countries` are lists you can loop over.

```march
focusTree Development for BEL {
    comptime {
        for (state in states where (state.owner == BEL)) {
            focus "Develop_${state.name}" {
                name = "Develop ${state.name}"
                time = 35 days
                reward { state.civilianFactories += BonusFactories }
            }
        }
    }
}
```

This makes one focus per Belgian state of your game version. Each state
has `id`, `name`, `owner`, `category` and `manpower`; each country has
`id` (its tag) and `name`. States whose English name is unique can also be
written by name (`Flanders` for `State(6)`), when the game pack knows them.

Game objects in compile-time code have typed properties: `s.id` is an
`Int` for states and provinces (`State(6).id + 1`), a `String` for country
tags; `s.manpower` is a number, `s.coastal` a `Bool`, `s.owner` a country,
`s.category` and `s.continent` identifiers.

### `static assert`

Stops the build with your message (E0402) if a compile-time condition is
false — handy to guard numbers you tune:

```march
static assert(BonusFactories <= 3, "too generous")
```

## Attributes

Attributes are notes to the compiler, written on the line before what they
apply to. They never appear in the game files.

| Attribute | Use |
|---|---|
| `@id("name")` / `@id(12)` | pin the generated name or event number |
| `@renamedFrom(Old)`, `@renamedFrom("events.old::Old")` | keep the old id after renaming or moving to another file (save games keep working) |
| `@layout(below: X)`, `@layout(rightOf: X)`, `@layout(leftOf: X)`, `@layout(x: 3, y: 2)`, `@layout(dx: 1, dy: 0)` | place a focus |
| `@deprecated("message")` | warn (W0501) wherever it is used |
| `@allow(lintName)` | silence a warning inside |
| `@debugOnly` | only in `march build --debug` |
| `@inline` / `@scriptedEffect` | force how a function is emitted |
| `@if(condition)` | include only when the condition holds (next section) |
| `@file("path")` | output file of a top-level `paradox { }` block |

```march
@id(12)
event PinnedEvent for Country BEL {
    title = "Pinned"
    option "OK" { politicalPower += 1 }
}

@renamedFrom(OldPeaceEvent)
event BelgiumPeaceRenamed for Country BEL {
    title = "Renamed"
    option "OK" { politicalPower += 1 }
}

@allow(neverFired)
@debugOnly
event DebugOnly for Country BEL {
    title = "Debug"
    option "OK" { politicalPower += 1000 }
}

@deprecated("use giveFactories")
effect oldHelper() {
    politicalPower += 1
}
```

Lint names for `@allow`: `neverFired` (W1101), `neverAvailable` (W1102),
`neverSet` (W1103), `neverChecked` (W1104), `missingLoc` (W1105),
`missingIcon` (W1106); the codes work too (`@allow(W1101)`). Any other
name is warning W1107. An unknown attribute is error E0106.

## Things defined elsewhere: `extern`

MARCH checks every reference. Things that exist outside your mod — in the
base game, or in another mod — are declared with `extern` so they can be
checked too:

```march
extern event KrCrisis = "kaiserreich.123"
extern flag some_mod_flag: Country
extern idea BelgianNeutrality

effect reactToOtherMod() {
    if (hasFlag(some_mod_flag)) {
        fire(KrCrisis)
    }
}
```

The first word is the kind (`event`, `flag`, `idea`, …), then the name you
use in MARCH, then optionally the game's name in quotes (needed when it is
not a valid MARCH name, like `kaiserreich.123`). `: Country` says which
scope a flag lives on; on an event it says what the event is for
(`extern event KrRiot = "kaiserreich.456": State`), so `fire` writes
`state_event`. Without it `fire` writes the first event effect that fits
where you call it (`country_event` in a country). A news event of
another mod is declared with `: news`
(`extern event KrNews = "kaiserreich.789": news`), so `fire` writes
`news_event`. `extern` names are used exactly as written, never prefixed.

Mods listed in `[mods]` in `mod.toml` are read by MARCH, so their events,
ideas and flags are usually known without `extern`.

Your mod's own flags are declared, not `extern`: they get your mod's
prefix like everything else, and `for` says where they live:

```march
flag RexBanned for Country        // showcase_belgium__RexBanned
flag Fortified for State

option "Ban Rex" {
    setFlag(RexBanned)            // set_country_flag
    capital.setStateFlag(Fortified)   // set_state_flag
}
```

## Build variants: `@if`

Some code only makes sense together with another mod. Wrap it in `@if`:

```march
@if(mod("kaiserreich")) {
    event KaiserreichOnly for Country BEL {
        title = "Kaiserreich"
        when (hasFlag(some_mod_flag))
        option "OK" { fire(KrCrisis) }
    }
}

@if(debug) {
    effect debugDump() {
        paradox { log = "[Root.GetName]: debug" }
    }
}
```

`mod("kaiserreich")` takes a key from `[mods]` in `mod.toml` (any other
text is error E0407, so a typo cannot silently drop code). It is true
when you build that variant: `march build --with kaiserreich`, or a named
variant from `[variants]` (`march build --variant kr`). Each variant is a
separate build in `target/<variant>/`, fully checked against that mod.
`debug` is true for `march build --debug`. `@if` works for top-level items,
inside declarations and inside effect blocks.

## Raw Paradox script: `paradox { }`

Anything MARCH has no syntax for yet can still be written in Paradox
script. A `paradox { }` block is copied into the output unchanged:

```march
effect rawStuff() {
    paradox {
        add_ideas = my_raw_idea   # Paradox comments work in here
        if = { limit = { has_dlc = "La Resistance" } add_stability = 0.01 }
    }
}

trigger hasResistanceDlc() -> Bool {
    return paradox { has_dlc = "La Resistance" }
}

event DlcCheck for Country BEL {
    title = "DLC"
    option "OK" {
        if (paradox { has_dlc = "La Resistance" }) {
            politicalPower += 10
        }
    }
}
```

It works as a statement (effect), as a condition (trigger), and at the top
of a file — then `@file` says which output file it goes to, relative to
the mod folder:

```march
@file("common/ideas/belgium_rework_ideas.txt")
paradox {
    ideas = {
        country = {
            my_raw_idea = { modifier = { stability_factor = 0.05 } }
        }
    }
}
```

`${…}` inside a raw block inserts a compile-time value
(`set_country_flag = ${flagName}`); write `\${` for a literal `${`. Raw
blocks are not checked, so prefer MARCH syntax when it exists.

## Modules and imports

Each file is a module named after its path below `src/`
(`src/events/belgium.march` is `events.belgium`). Declarations are private
to their file unless marked `pub`:

```march
import helpers.factories
import focus_utils.layout.{IndustryBranch, place}

pub effect sharedBoost() {
    politicalPower += 10
}
```

Events, focuses and other game content are always part of the mod, `pub`
or not; `pub` only decides who can *refer* to them by name. Any of them can
be imported by name:

```march
import events.politics.{DeManPlan}     // a `pub event`
import tree.belgium.{RecoveryPlan}     // a focus of a `pub focusTree`
```

The focuses of a `pub focusTree` are public with it; in a private tree,
mark single ones: `pub focus RecoveryPlan { … }`. In `extend`, either the
whole block is `pub` or single members are (`pub var reformProgress: Percent`,
`pub effect advanceReforms()`). Using something private from another file
says so: "`advanceReforms` is private to module `common`; mark it `pub`".
An import nothing uses is warning W0202, and defining a name you also
import (the local one wins) is warning W0203. The first part
of an import may also be a library from `mod.toml`
(`focus-utils` is imported as `focus_utils`).

## Text and localisation

Strings are text the player sees. MARCH creates the localisation keys and
writes `localisation/english/<mod id>_l_english.yml` (UTF-8 with BOM) for
you:

| You write | Key in the game |
|---|---|
| event `title` / `desc` | `belgium_rework.2.title`, `belgium_rework.2.desc` |
| option `"Call new elections"` | `belgium_rework.2.option1` |
| focus `name` / `desc` | `belgium_rework__Industry`, `belgium_rework__Industry_desc` |

`${…}` inserts compile-time values: `"Factories in ${state.name}"`.
Escapes: `\"`, `\\`, `\n`, `\t`, `\$`. Non-English characters are fine
(`"Liège"`, `"Ça va?"`). Strings cannot span lines.

Paradox's own text formatting (`[Root.GetName]`, `§Y…§!`) passes through
unchanged, since it is just text to MARCH.

Translations into other languages are handled outside the source code, with
a CSV table you can give to translators — see
[Projects and libraries](04-projects-and-libraries.md#translations).
