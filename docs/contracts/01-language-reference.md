# Contract 1 — MARCH Language Reference

Status: **draft for review** (Phase 0). Normative for tracks A (parser), B (type
checker), C (code generation), D (game packs) and H (language server).

Spec: `docs/superpowers/specs/2026-11-30-march-design.md` (§5, §6, §15).
Examples: `examples/valid/`, `examples/invalid/`.

Deviations from the spec are listed in §12.

---

## 1. Source files

- Encoding UTF-8. An optional leading BOM (`EF BB BF`) is ignored.
- `\r\n` and `\n` are both a single newline. A lone `\r` is a newline too.
- **Spans are byte offsets into the file as read, BOM included** (the lexer
  skips the BOM but does not shift offsets). `LineIndex` uses the same basis.
- Extension `.march`. Every `.march` file under a project's `src/` folder is
  compiled; no file is special.
- A file is a **module**. Its module path is its path below `src/`, without the
  extension, with `/` replaced by `.`: `src/events/belgium.march` → `events.belgium`.

## 2. Lexical structure

### 2.1 Whitespace and comments
- Spaces and tabs separate tokens and are otherwise ignored.
- `// …` to end of line: comment.
- `/* … */`: block comment, **nests** (`/* a /* b */ c */` is one comment).
- `/// …` to end of line: **doc comment** token. Reserved: lexed and attached
  to the next item, but has no meaning in v1 (spec: doc comments postponed).

### 2.2 Identifiers
`[A-Za-z_][A-Za-z0-9_]*`. Identifiers are case-sensitive. Non-ASCII letters are
not allowed in identifiers (they are allowed in strings).

### 2.3 Keywords (exhaustive)
```
import pub let var const effect trigger comptime fn class extend construct
extern static assert if else for in where while return true false paradox this
```
Everything else — including `event`, `focusTree`, `focus`, `option`,
`requires`, `excludes`, `when`, `reward` — is an ordinary identifier. Their
meaning comes from **construct schemas** supplied by the game pack (§8).

Predeclared names (not keywords, can be shadowed with a warning):
`root`, `prev`, `from` (Paradox's `ROOT`, `PREV`, `FROM` scopes), and the type
names in §5.1.

### 2.4 Literals
| Literal | Examples | Value |
|---|---|---|
| Integer | `0`, `42`, `1_000` | `Int` |
| Decimal | `1.5`, `0.05` | `Fixed` (3 decimals max; more is error E0104) |
| Percent | `5%`, `12.5%` | `Percent` = the number / 100 (`5%` is `0.05`); more than 3 decimals after dividing (`0.25%`) is E0104 |
| Bool | `true`, `false` | `Bool` |
| String | `"Liège"` | `String` (§2.5) |
| Duration | `70 days`, `2 weeks`, `1 month`, `1 year` | `Days` (§2.6) |
| Date | `1936.1.1`, `1939.09.01` | `Date`: three dot-separated digit runs; month 1–12 and day 1–31 or **error E0613**; written as `year.month.day` |

Negative numbers are the unary `-` operator applied to a literal. A `+`
before a number literal (`+50%`, `+5`, `+1.5`, as the game shows modifier
values) is the literal itself; there is no unary `+` otherwise.

### 2.5 Strings
- Delimited by `"`. Escapes: `\"`, `\\`, `\n`, `\t`, `\$`. Any other `\x` is
  error E0105.
- May span lines? **No.** A newline inside a string is error E0101.
- **Interpolation**: `${expr}` inside a string inserts the value of `expr`.
  `$` not followed by `{` is a literal `$`. Write `\$` to get a literal `${`.

### 2.6 Durations
`<int-expr> <unit>` where unit is `day`, `days`, `week`, `weeks`, `month`,
`months`, `year`, `years`. Conversion: week = 7 days, month = 30 days,
year = 365 days. The unit word is only a unit when it directly follows an
expression on the same line; elsewhere `days` is an ordinary identifier.

### 2.7 Raw Paradox blocks
`paradox { … }` is lexed as **one token** containing the text between the braces:

- Braces are counted to find the matching `}`.
- Braces inside `"…"` strings do not count. Inside a string, `\"` does not end
  the string and `#` is not a comment.
- `#` outside a string starts a Paradox comment up to end of line; braces and
  `"` inside it do not count (`# don't "quote` opens no string).
- `${expr}` inside the raw text is interpolated (compile-time values only, E0401
  otherwise). `\${` gives a literal `${`.
- Reaching end of file before the matching `}` is error E0101 (unterminated).

Allowed positions: as a statement (effect context), as a condition operand
(trigger context, e.g. `if (paradox { has_dlc = "La Resistance" }) { … }`), and
as a top-level item (copied into its own output file; see §10).

### 2.8 Statement separation
A statement ends at a **newline** or a `;`. A newline does **not** end a
statement when:

1. it is inside `( … )` or `[ … ]`, or
2. the last token before it is a binary operator, `=`, an assignment operator,
   `,`, `.`, `(`, `[`, `->`, or `:`, or
3. the first token after it is `.`, `&&`, `||`, `)`, `]`, or `else`.

A `}` also ends the statement before it, so one-line blocks work:
`option "OK" { politicalPower += 1 }`. An attribute (`@name(...)`) followed by
a newline attaches to the next statement/entry/item; the newline after an
attribute never ends anything.

Two statements on one line without `;` are error E0103
(`politicalPower += 1 stability += 1%`).

## 3. Items (top level)

```
file        = { item } ;
item        = { attribute } [ "pub" ] item_body ;
item_body   = import | const_decl | function | class | extend | extend_construct
            | construct | extern | comptime_block | static_assert | generic_decl
            | raw_block | cond_group ;
```

### 3.1 Imports and visibility
```
import      = "import" path [ "." "{" ident { "," ident } "}" ] ;
path        = ident { "." ident } ;
```
- `import events.belgium` — a module of this project.
- `import focus_utils.layout` — the first segment may be a library name from
  `mod.toml` (`focus-utils` → `focus_utils`). Project modules win over library
  names; a clash is warning W0201.
- `import focus_utils.layout.{IndustryBranch, place}` — import specific names.
- `{…}` names any item or named declaration of the module, of every
  construct kind (`import events.politics.{DeManPlan}` for a `pub event`,
  `import tree.belgium.{RecoveryPlan}` for a focus of a `pub focusTree`).
  Declarations get their names after imports of other items are resolved,
  so names a module does not have as an item are looked up again once
  declarations are named; only then is an unknown name E0201.
- Items are private to their module unless marked `pub`. Generated game content
  (events, focuses…) is always emitted, `pub` only controls name visibility.
- **Nested declarations** (a `focus` of a `focusTree`, an `option`) are
  public when their top-level declaration is. `pub` may also be written on
  a nested declaration (`pub focus X { … }` inside a tree, also in class
  bodies and `comptime` blocks), which makes that one public.
- **`extend` members** are public when the `extend` is (`pub extend
  Country { … }`), or each on its own: `pub var x: Int`, `pub effect f()`.
- Using a private item, declaration, `extend` method or variable of another
  module is **E0202** "`x` is private to module `m`; mark it `pub`".
- An import (module alias or name) of the project's own code that nothing
  in the module looks up is warning **W0202** "unused import `x`" (code
  only checked in an inactive `@if` or a class that is never pasted does
  not count). A name the module both imports and defines itself is
  warning **W0203** at the local definition: the module's own wins.

### 3.2 Constants
```
const_decl  = "const" ident [ ":" type ] "=" expr ;
```
Compile-time constant; initialiser must be compile-time (E0401).

### 3.3 Conditional groups (build variants)
```
cond_group  = "@if" "(" expr ")" "{" { item | body_entry | stmt } "}" ;
```
`@if(mod("some-mod")) { … }` and `@if(debug) { … }`. The condition is
evaluated at compile time. **`mod("x")` takes a key of `[mods]` in `mod.toml`**
and is true when the build includes that mod: `march build --with x` (ad-hoc,
`x` is a `[mods]` key) or `march build --variant v` (a named variant from
`[variants]`, whose `with` list is used). `debug` is true for
`march build --debug`. See contract 3 §2. A `mod("x")` whose `x` is not a
`[mods]` key is **error E0407** (the help lists the keys). Allowed wherever items, body entries or statements are
allowed; contents must fit that position.

## 4. Attributes
```
attribute   = "@" ident [ "(" [ attr_arg { "," attr_arg } ] ")" ] ;
attr_arg    = expr | ident ":" expr ;
```
Written on the line(s) before an item, body entry or statement. `@if` followed
by `{` is a conditional group (§3.3), otherwise a normal attribute.

| Attribute | Applies to | Meaning |
|---|---|---|
| `@id("x")` / `@id(12)` | anything that gets a generated ID | Pin the generated ID (string for names, int for numeric IDs) |
| `@layout(below: X)`, `@layout(rightOf: X)`, `@layout(leftOf: X)`, `@layout(x: 3, y: 2)`, `@layout(dx: 1, dy: -1)` | constructs whose schema enables layout | Placement override: relative to another declaration, pinned to exact coordinates, or moved by `dx`/`dy` (either may be left out: 0) from the automatic position without moving anything else; the forms do not combine (E0608) |
| `@renamedFrom(Old)` / `@renamedFrom("events.old::Old")` | anything with a generated ID | Keep the old generated ID (save compatibility); the string form names a declaration that moved from another module |
| `@deprecated("msg")` | functions, classes, constructs instances | Warning W0501 at each use |
| `@allow(lintName, …)` | any | Silence the named warnings inside (lint names or codes, contract 4 §4: `neverFired`/`W1101` … `missingIcon`/`W1106`; anything else is W1107) |
| `@debugOnly` | any item/entry/statement | Only included in `--debug` builds |
| `@inline` | `effect`/`trigger` functions | Always inline |
| `@scriptedEffect` | `effect`/`trigger` functions | Always emit one scripted effect/trigger |
| `@if(expr)` | any | Include only if `expr` (compile-time) is true |
| `@file("path")` | top-level raw blocks only | Output file the raw text goes to (§10) |

Unknown attributes are error E0106.

## 5. Types

### 5.1 Type names
| Type | Meaning |
|---|---|
| `Bool` | true/false |
| `Int` | whole number |
| `Fixed` | Paradox fixed-point decimal (3 decimals) |
| `Percent` | a `Fixed` that is a fraction (`5%` = 0.05) |
| `Days` | an `Int` number of days |
| `String` | player-visible text (becomes localisation) |
| `Ident` | an identifier value (compile-time only; used to build names). A bare identifier naming one of the project's icons by key (`industry` for `icons/focus/industry.png`, `army_tank` for `icons/army/tank.png`) becomes the icon's generated name (contract 3 §1a) |
| `List<T>` | compile-time list |
| scope types | from the game pack, e.g. `Country`, `State`, `Character` |
| reference kinds | from construct schemas (`defines`), e.g. `Focus`, `Event` |
| enums | from the game pack, e.g. `Ideology`, `Building`; an enum backed by game data (contract 2 §4.6 `objects`, HOI4 `LeaderTrait`) takes the installed game's names (`career_officer`), any name with W0301 without game data |
| class names | compile-time class instances |

### 5.2 Assignability and units
- `Int` → `Fixed` is allowed. `Fixed` → `Int` is not.
- Units must match exactly: `Int`/`Fixed` → `Percent` is **error E0303**,
  so `stability += 5` (where `stability` is `Percent`) is rejected with help
  "did you mean `5%`?". `Int` → `Days` is also E0303 (write `70 days`).
- `Percent * Int` and `Int * Percent` → `Percent`; `Days * Int` and `Int * Days` → `Days`; `Percent + Percent` →
  `Percent`; `Percent + Fixed` and `Percent * Percent` → E0303.
- **`.value`** turns a `Percent` into a plain `Fixed` and `Days` into a
  plain `Int`, same number (`5%.value` is `0.05`, `(2 weeks).value` is
  `14`), at compile time and at runtime (`politicalPower +=
  rexistStrength.value * 100`; nothing extra is generated). On other types
  it is E0302.
- The same rules hold for game values: `stability * 2` is `Percent`,
  `stability + 5` is E0303 (help "did you mean `5%`?"), `1 - stability`
  too (help names `100%`); write `100% - stability`.

### 5.3 Compile-time vs runtime (constness)
Every expression is either **const** (known while compiling) or **runtime**
(only known in the game). Literals, constants, comptime function results,
class parameters, `Ident`/`List` values, and game data read at compile time are
const. Scope properties (`stability`, `this.warReadiness`), `extend` variables
and anything derived from them are runtime.

- A runtime value where only const is allowed is **error E0401**: e.g. in an ID,
  a string interpolation used as an ID, `static assert`, `@if`, a comptime block,
  or an effect parameter the game pack marks `accepts_variable = false`.
- Runtime arithmetic is lowered to temporary variables (spec §5.4). In
  effects they are the game's temporary variables when the pack has them
  there (`GamePack::effect_temporaries`; HOI4: `set_temp_variable = {
  m__tmp_1 = stability }`, read as `var:m__tmp_1`), so nothing the compiler
  makes up reaches save games; `var` locals and runtime arguments of
  `effect` functions too. Otherwise they are persistent global variables
  (`global_variable_prefix`). Either way they are never save IDs (W1130).

**Game values.** A property linked to a game value (contract 2 §4.3
`value`: `stability`, `politicalPower`, `capital.civilianFactories`) and a
pack `[[value]]` member (contract 2 §4.7: `armyExperience`, read-only,
assigning is E0308) can be read as numbers anywhere a runtime value is
allowed: arithmetic, `let`, `var`, `var`/`extend var` assignments,
runtime arguments of `effect` functions, effect parameters that accept
variables, comparisons. They are runtime. Their type is the property's
(or the value's `ty`/`unit`; `Fixed` when untyped).

- Where the game reads a variable (variable effects and comparisons) a
  game value is written as the game names it, after a scope keyword when
  it is read in another scope: `stability`, `BEL.stability`,
  `ROOT.political_power`, `PREV.industrial_complex_level`, `6.arms_factory_level`.
  A scope reached through links (`capital.…`) or a deeper `PREV` chain is
  entered and the value copied into a temporary there
  (`capital_scope = { set_variable = { t = industrial_complex_level } }`).
- An effect parameter always gets a copy (`warSupport += stability` →
  `set_variable = { t = stability } add_war_support = var:t`).
- `let x = <game value>` in effect context copies the value at that point
  (later changes to the game value do not change `x`).
- A property with no linked game value (HOI4: `manpower`, whose game
  variable may overflow) is **E0309** in these positions; the message
  names the property and what is missing.
- **Another scope's `extend` variable** (`BEL.readiness`,
  `root.readiness`, `capital.supply`) is read the same way: written
  `BEL.m__readiness` / `ROOT.m__readiness` where the game reads a variable
  (`IrArg::ScopedVar`, as vanilla reads `RAJ.RAJ_agrarian_society_…`),
  copied inside the scope behind links or a deep `PREV` chain, and copied
  into a temporary for an effect parameter.

**Runtime values in conditions.** Conditions cannot run effects, so in
trigger context (conditions, trigger blocks, `trigger` function bodies)
runtime arithmetic uses the pack's trigger-side temporary variables
(HOI4 `set_temp_variable`, `multiply_temp_variable`, …, which are
triggers that are always true): each comparison is preceded by the
temporaries it needs, in an `AND` when it is nested (`NOT`, `OR`).
`let` in a trigger block or `trigger` function puts them at its position.

| MARCH (condition) | Paradox |
|---|---|
| `stability < 30%` | `has_stability < 0.3` (the property's trigger, constant right side) |
| `stability > warSupport` | `check_variable = { stability > has_war_support }` |
| `BEL.stability > stability` | `check_variable = { BEL.stability > stability }` |
| `capital.civilianFactories >= 2` (no trigger) | `capital_scope = { NOT = { check_variable = { industrial_complex_level < 2 } } }` |
| `politicalPower > capital.civilianFactories * 10` | `capital_scope = { set_temp_variable = { t = industrial_complex_level } } multiply_temp_variable = { t = 10 } check_variable = { political_power > var:t }` |

A comparison whose left side must be read in a linked scope and whose
right side is runtime copies the left side into a temporary first.
Runtime arguments of `trigger` functions remain E0309.

## 6. Functions

```
function    = fn_kind ident "(" [ param { "," param } ] ")" [ "->" type ] block ;
fn_kind     = "effect" | "trigger" | "comptime" "fn" ;
param       = ident ":" type [ "=" expr ] ;
block       = "{" { stmt } "}" ;
```

- `effect` — runs in the game, effect context, no return value (E0502 if it
  returns a value).
- `trigger` — checks something; return type must be `Bool`; body may only
  contain `let`, `if/else` with `return`, and `return` (E0503 otherwise).
- `comptime fn` — runs only during compilation; any return type; may not
  contain runtime effects.
- **Recursion** (direct or indirect) between `effect`/`trigger` functions is
  **error E0501**. `comptime fn` may recurse (depth limit 256, E0504).
- **Compile-time work limits** (E0404): one check evaluates at most
  2,000,000 expressions at compile time (reported once, then compile-time
  evaluation stops), a compile-time string is at most 1 MiB and a list at
  most 1,000,000 values, a `while` loop runs at most 100,000 times. They
  keep builds and the language server responsive when compile-time code
  grows exponentially.
- Calls: `name(arg, arg, key: value)`. Named arguments after positional ones.
  Defaults from the parameter list.
- `scope.f(…)` with a free `effect`/`trigger` `f` runs `f` in that scope
  (`owner.industrialDividend()` → `owner = { <f> }`); methods of the
  scope's type and then pack effects of the same name come first.
- Emission rules (spec §5.4): small or single-use → inlined; large and
  multi-use → one scripted effect/trigger; unused → dropped; const result →
  result only. `@inline` / `@scriptedEffect` force it. "Small" threshold is
  the code generator's choice.

## 7. Statements (effect context)

```
stmt        = { attribute } stmt_body ;
stmt_body   = "let" ident [ ":" type ] "=" expr
            | "var" ident [ ":" type ] "=" expr
            | target assign_op expr
            | expr                                  (call / method call)
            | "if" "(" expr ")" block { "else" "if" "(" expr ")" block } [ "else" block ]
            | "for" "(" ident "in" expr [ "where" "(" expr ")" ] ")" block
            | "while" "(" expr ")" block            (comptime only, E0403 otherwise)
            | "return" [ expr ]
            | raw_block
            | generic_decl                          (only where a schema allows it)
            | cond_group ;
assign_op   = "=" | "+=" | "-=" | "*=" | "/=" ;
target      = expr ;                                (must be a property, variable or field)
```

- `let` binds an immutable value; `var` a mutable local (runtime → a temporary
  Paradox variable).
- `politicalPower += 50` — assignment to a **property** of the current scope.
  Which properties exist and which operators they support comes from the game
  pack's `[[property]]` data (contract 2 §4.3). Other effects are method calls:
  `addIdeas(MyIdea)` or `BEL.addIdeas(MyIdea)`.
- `X.stmt` changes scope: `capital.civilianFactories += 1` runs in the capital
  state. `BEL { … }` is **not** syntax; use `BEL.method()` or a `for`.
- `for (s in ownedStates where (s.isCoastal)) { … }` — iterates; `ownedStates`
  is an iterator from the game pack, lowered to `every_owned_state` with a
  `limit`. In a comptime context `for` iterates a `List` instead.

## 8. Generic declarations and constructs

### 8.1 Generic declaration syntax
```
generic_decl = [ "pub" ] keyword [ decl_name ] [ for_clause ] { clause } "{" { body_entry } "}"
             | [ "pub" ] keyword [ decl_name ] [ for_clause ] { clause } ;     (no body)
keyword      = ident ;                       (must name a construct, else E0601)
decl_name    = ident | string | object_name ;
object_name  = Upper_ident "(" args ")"      (`State(6)`, `Province(6446)`: a PascalCase
                                              name directly followed by "(")
             | date ;                         (`at 1939.1.1`)
for_clause   = "for" path [ expr ] ;
clause       = ident "(" expr ")" ;
body_entry   = { attribute } entry_body ;
entry_body   = ident "=" expr                (field)
             | ident "(" [ args ] ")"        (clause-or-call, see 8.3)
             | ident "{" { stmt } "}"        (named block)
             | generic_decl                  (nested declaration)
             | comptime_block                (compile-time generation inside a body)
             | stmt ;                        (loose statement, if the schema has a body context)
```

Examples:
```
event BelgiumPeace for Country BEL { … }
focusTree Belgium for BEL { … }
focus Factories requires (Industry) excludes (Neutrality) { … }
option "Good" { politicalPower += 50 }
```

### 8.2 `for` clause
`for Type` or `for Type target` or `for target`. If the single path names a scope
type it is the type, otherwise it is the target. The construct schema says what
is required (E0603 if wrong). The target is a **path** (`BEL`) or a call of a
type name (`State(6)`), never a general expression. After the `for` path(s),
`ident (` starts a header clause, so `for Country when (!atWar) {` reads
`when (!atWar)` as a clause; `State(6)` is a call because `State` directly
follows `for`/the type.

A construct declared `for Ident` takes one bare name as its target, kept as
the name itself (`IrScopeRef::Literal`), not resolved as a scope: the
HOI4 technology child `stats for category_light_infantry { … }` (the pack's
hook checks the name). A path of more than one part, or a call, is E0603
"`kw` is for one name".

### 8.2a Parser decisions for ambiguous body entries
The parser never consults schemas. It always produces:

| Source | AST | Reinterpreted by the checker when |
|---|---|---|
| `ident = expr` | `BodyEntryKind::Field` | body context is effect and `ident` is not a schema field → assignment statement |
| `ident { … }` | `BodyEntryKind::Block` | the schema has a child construct `ident` with `name none` → nested declaration; inside such a child's `{ }` (read as statements) a header-less `ident { … }` naming one of the child's blocks is that block (`advisor { onAdd { … } }`) |
| `ident ident …` / `ident "str" …` | `Nested` (keyword + name) | — |
| `ident (args)` | `ClauseOrCall` | see §8.3 |
| `kw (args) {` in a header (`focus requires (X) {`) | no name; `requires` is a clause | — (a declaration name is never directly followed by `(`) |
| other statements (`a.b += 1`, `if`, `for`, `let`) | `Stmt` | — |

### 8.3 Clause-or-call
Inside a declaration body, an entry of the form `name(args)`:
- is a **clause** if the construct schema declares a clause `name`;
- otherwise a **class instantiation** if `name` is a class whose entries fit
  this body (allowed in every body kind, including `decls` bodies like a
  `focusTree`);
- otherwise a **call** (effect) if the body allows loose statements;
- otherwise error E0604.

Clauses may appear in the header (before `{`) or as body entries; both forms
mean the same.

### 8.4 Construct schemas (game packs only)
Constructs are declared in a game pack's `lib/*.march` files. A `construct`
item in user or library code is **error E0602** (spec §15: libraries cannot
declare constructs in v1).

```
construct_decl  = "construct" ident [ "for" ( "scope" | type ) ] "{" { schema_entry } "}" ;
schema_entry    = "name" ( "id" ( "numeric" | "prefixed" ) | "ident" | "text" | "none" | "object" type )
                | "adds" "object" type "numbered"       (each declaration is a new game object, contract 2 §5)
                | "form" "extend"                       (the schema of `extend keyword …`, §9.2)
                | "defines" ident                       (reference kind, e.g. Focus)
                | "field" ident ":" type [ "=" expr ]   (no default → required)
                | "clause" ident ":" ( "trigger" [ "in" type ] | "refs" [ "any" ] type )
                | "block" ident ":" ( "effect" | "trigger" | "modifier" ) [ "in" type ]
                | "block" ident ":" "map" type "->" type
                | "body" ":" ( "effect" | "trigger" | "decls" | "none" | "patch" )
                | "body" ":" "map" type "->" type
                | "section" ident ":" type              (`at 1939.1.1 { … }`)
                | "child" ident [ "many" | "one" ]
                | "layout"                              (enables @layout)
                | "from" ident                          (the field typing `from`)
                | "scopes" "by" "object"                (scopes from the name's data)
                | "lower" "with" ( "comptime" "fn" path | "hook" string ) ;
```

- `name id numeric` — gets a numeric ID `<mod_id>.<n>` (events).
- `name id prefixed` — gets a prefixed name `<mod_id>__<Name>` (focuses).
- `name ident` — a plain identifier, used as written as the generated ID
  (no prefix); with `adds object T numbered` the generated ID is the
  object's number (below).
- `adds object T numbered` — each declaration is a new game object of the
  scope type `T` (HOI4 `state Kempen { … }` adds a `State`), numbered
  after the game's own, without gaps (contract 2 §5, contract 3 §4). Needs
  `name ident` (E0302 otherwise). The declaration's name then names the
  object everywhere a `T` is expected, in every module without an import,
  like a predeclared game object name (`capital = Kempen`), and its number
  works too (`State(1082)`). Such declarations are top-level only (E0607)
  and take no `@id` (E0704: a pinned number could leave a gap).
- `name text` — the name is display text (option `"Good"`).
- `name text optional` — display text that may be left out (`division "1e Infanterie" { … }` and `division { … }`); without one the ID is `<parent id>.<keyword><n>` and there is no loc entry.
- `name object T` — the name is a value of the enum `T`, usually backed by
  game data (contract 2 §4.6 `objects`): HOI4 `extendCategory
  political_actions { … }` names one of the game's decision categories.
  It is checked like an enum value (unknown with game data: E0201; any
  name with W0301 without it) and its game name is the generated ID, so
  the declaration adds to the game's object instead of defining one.
  `T` may also be a scope type (`Country`, `State`, `Province`: the name is
  a tag or an object name such as `State(6)`, and the generated ID is the
  game ID) or `Date`. Several constructs may share a keyword when each is
  `name object T` with a different `T` (`setup BEL` / `setup State(6)`);
  a declaration takes the one its name's type matches (otherwise E0801 at
  the second construct).
- `body: patch` — the declaration changes a game object instead of making
  one: no field is required and none gets a default; `f = v` replaces,
  `f += [a, b]` / `f -= [a]` on a `List` field add or remove items (an
  `IrBlock::Entries` under the field's name, contract 3). On a `block b:
  modifier`, `b -= [name, …]` removes the game object's modifiers of
  those names (`IrModifier::Remove`; each name must be a modifier, E0606
  for `=`/`+=`), while `b { … }` sets modifiers key by key. A second
  top-level `body: patch` declaration naming the same object (in the
  project or a library) is **error E0612**, labelled at the first.
- `form extend` — this schema is the keyword's **extend form**: the one
  `extend keyword <game object> { … }` uses (§9.2). It needs `name object
  T` and `body: patch` (**error E0615** otherwise). A keyword may have one
  plain schema (or several `name object` overloads) and one `form extend`
  schema; a second `form extend` of the keyword is E0801. Every other
  lookup of the keyword (`keyword Name { … }`, LSP, Studio lists) sees the
  plain schema only. The IR declaration carries the form
  (`IrDecl::form`, `DeclForm::Plain` / `DeclForm::Extend`), so one hook
  lowers both.
- `clause x: trigger in T` — the condition is checked in scope type `T`
  (a scope type; checked like any trigger in that scope), for a
  construct without `for` whose condition the game still evaluates in a
  scope (HOI4 technology `allowed (originalTag(BEL))`, in the country
  researching). Without `in` a trigger clause takes the construct's scope.
  `ClauseSchema::scope`.
- `block x: map K -> V` / `body: map K -> V` — key/value entries
  `key = value`, `key += value`, `key -= value`; keys are `K` values (an
  `Ident` key takes any name), values `V`. Lowered to `IrBlock::Entries`.
- `section kw: T` — inside the declaration, `kw <T value> { … }` takes the
  same entries as the declaration itself (`at 1939.1.1 { stability = 50% }`,
  `withDlc "By Blood Alone" { … }`); it becomes a child declaration with
  construct `kw` and the value's game text as its generated ID.
- `for scope` — the declaration's `for` clause chooses the scope type
  (`event … for Country`); `for Country` — the target must be a Country.
- `refs Focus` — the clause takes a boolean combination of references:
  `requires (A && (B || C))`. `refs any Focus` — alternatives only:
  references joined with `||` (`&&` is E0302). `!` is never allowed in a
  `refs` clause (E0302). In a child declaration (a `focus` of a
  `focusTree`), references must name children of the same parent
  declaration (**E0610** otherwise).
- Inside blocks, `this` is the construct's scope (or the `in` type).
- `from target` — the field `target` (an enum whose values are named like
  scope types, HOI4 `DecisionTarget`: `None`, `Country`, `State`) gives the
  scope type of `from` in the declaration's clauses and blocks and in its
  children: with `target = State`, `from.controller == root` is checked as
  a State property. The value is read from the source before the body is
  checked (the entries' order does not matter), else the field's default;
  a value that is not a scope type (`None`) leaves `from` untyped.
- `scopes by object` — with `name object T` of an enum `T`: the body of
  a declaration is typed with the scopes the game pack's data gives the
  object naming it (contract 2 §4.10 `[[object]]`), replacing the `for`
  scope: `this`/`root` (or no scope at all), `from`, and named aliases
  (`attacker`, `defender`, `state`) bound as names in the declaration
  (shadowed by a local of the same name; unknown outside it). Without
  data for the object the declaration is typed as usual. `scopes by
  object` on a construct that is not named by an enum value is E0302.
  HOI4: `on warDeclared { defender.addStability(5%) }` → `FROM = {
  add_stability = 0.05 }`.
- `block x: modifier` — a **modifier block**: `name = value` entries
  (plus `@if` groups and `paradox { … }`, passed through). `name` is a
  `[[modifier]]` of the game pack (contract 2 §4.8) by its MARCH name; an
  unknown name is **E0611** (the help names the MARCH name when the game
  name or its camelCase was written). The value must be compile-time
  (E0401) and of the modifier's type and unit (E0302/E0303); `+=`, other
  statements and a modifier set twice are E0606. IR:
  `IrBlock::Modifiers(Vec<IrModifier>)` with game names; `Bool` values are
  written `1`/`0`. Example (HOI4 `spirit`):
  `modifiers { stability = -5%  politicalPowerGain = 0.1 }` →
  `stability_factor = -0.05 political_power_gain = 0.1`.
- **Lowering.** `lower with hook "name"` calls the pack's Rust
  `LoweringHook`; `lower with comptime fn path` calls a pack function with the
  signature `comptime fn path(decl: Decl) -> Lowered`, where `Decl` mirrors
  `march_ir::IrDecl` and `Lowered` mirrors `march_ir::LoweringOutput` (output
  files with relative paths + extra localisation). Both are builtin comptime
  types available only in pack `lib/` code. Only top-level declarations are
  lowered (children are their parent's job). `Decl` has the fields `id`,
  `keyword`, `scope`, `target` (Strings, empty when absent) and `children`
  (`List<Decl>`), and the methods `field("x")` (Paradox text of a field;
  String fields give their localisation key), `has("x")`, `block("x")`
  (Paradox script of a block; functions it calls are always emitted as
  scripted effects/triggers) and `clause("x")` (trigger script, or the IDs of
  a `refs` clause). `Lowered(path, text)` is one output file; `a + b`
  combines outputs. In compile-time code `paradox { … }` evaluates to its text
  (a `String`), so lowerings build script with interpolation:
  ```
  comptime fn lowerNote(decl: Decl) -> Lowered {
      return Lowered("common/notes/${decl.id}.txt", paradox {
          ${decl.id} = { text = ${decl.field("text")} ${decl.block("run")} }
      })
  }
  ```
- Construct keywords are resolved through a **resolver keyed by
  (namespace, keyword)**. In v1 the only namespace is the game pack's id. This
  keeps spec §15's future namespaced library constructs possible.

Example (from the HOI4 pack, written in track D):
```
construct focus {
    name id prefixed
    defines Focus
    layout
    field name: String
    field icon: Ident = goal_unknown
    field time: Days = 70 days
    clause requires: refs Focus
    clause excludes: refs any Focus
    clause available: trigger
    clause bypass: trigger
    block reward: effect in Country
    lower with hook "focus"
}
```

Layout needs the whole tree, so the `focusTree` construct's hook (which receives
the tree with its `focus` children) does layout; `focus` itself only declares
`layout` to enable `@layout`.

## 9. Classes, `extend`, compile-time code

### 9.1 Classes (compile-time only)
```
class       = "class" ident "(" [ param { "," param } ] ")" [ ":" ident "(" [ args ] ")" ] "{" { class_entry } "}" ;
class_entry = function | const_decl | body_entry ;
```
- Instantiating a class (`IndustryBranch(Brabant, Industry)`) in a place where
  its body entries are allowed pastes those entries there, with parameters
  substituted. Parameters are always const.
- Generated IDs of declarations inside an instance follow contract 3 §5
  exactly: `<mod_id>__<Class>_<Arg…>_<Name>`. `@id` overrides.
- Single inheritance: `class NavalBranch(s: State, f: Focus) : IndustryBranch(s, f) { … }`
  adds entries after the base class's entries; functions with the same name
  replace the base's.
- A class body may instantiate classes, itself included, but an instance
  that is pasted again inside itself with the same arguments
  (`class C(n: Int) { C(n) }`, or `A(n)` → `B(n)` → `A(n)`) is **error
  E0506** (the message shows the chain); recursion with changing arguments
  must end behind a condition (`@if(n > 1) { Chain(n - 1) }`) and may nest
  at most 256 instances (E0504).
- Methods (`comptime fn`, `effect`, `trigger` inside a class) are called as
  `instance.method()` from comptime code.

### 9.2 `extend`
```
extend      = "extend" type "{" { [ "pub" ] ( "var" ident ":" type [ "=" expr ] | function ) } "}" ;
```
- `var` declares a persistent Paradox variable stored on every scope of that
  type (name: `<mod_id>__<var>`). The game starts every variable at 0. A
  non-zero default (compile-time constant) is set when a **new game
  starts**: code generation writes the pack's startup effects
  (contract 2 §6 `startup_effects`) running the scope type's
  `every_effect` (contract 2 §4.1) over `set` effects, one per variable,
  grouped per scope type in declaration order; `true` is written `1`.
  When the pack has no startup effects or the scope type no
  `every_effect` (HOI4: `Character`), a non-zero default is **E0311**.
  Limits: games already running (a save from before the mod or the
  variable existed) keep 0, and so do objects that appear later (HOI4:
  released or civil-war countries); a game cannot tell a loaded save from
  a new one, and setting it later would overwrite values the mod set
  meanwhile.
- A `Bool` variable is stored as a number: assigning `true`/`false`
  writes `1`/`0` (`set_variable = { m__banned = 1 }`, also for `var`
  locals), and the variable used as a condition (`when (banned)`,
  `if (BEL.banned)`, `!banned`) is true when above 0
  (`check_variable = { m__banned > 0 }`).
- Functions inside `extend` are methods; `this` is the extended scope.
  `BEL.mobilize(2)`.
- A bare call `mobilize(2)` in a scope of the extended type calls the
  method on the current scope (`this.mobilize(2)`), like bare variables.
  Lookup order of a bare call: locals, items and imports, builtins, scope
  constructors, methods of the current scope type, pack effects/triggers.
  A method of another scope type only is E0301.

#### `extend` of a construct
```
extend_construct = "extend" ident decl_name [ for_clause ] { clause } [ "{" { body_entry } "}" ] ;
```
A change to an object of the installed game through a pack construct:
`extend technology infantry_weapons1 { cost = 0.8 }`. The same words as a
generic declaration (§8.1) after `extend`. Disambiguation: `extend Ident {`
(and `extend Ident<…>` / `extend a.b`) is the type extension above;
`extend Ident` followed by anything else is `extend_construct`, whose
`ident` is a construct keyword.

- The keyword must have a `form extend` schema (§8.4): otherwise **error
  E0614** "`x` cannot be extended; constructs that can: …", naming the
  pack's extendable keywords.
- The name is the game object (`name object T` of the extend schema: an
  enum value of the game, W0301 without game data); its game name is the
  generated ID. The body is a `body: patch` body: `f = v` replaces,
  `f += [..]` / `f -= [..]` add or remove items; everything not mentioned
  is kept as the game has it.
- One `extend` per object: a second `extend keyword X` of the same object
  (in the project or a library) is **E0612**, labelled at the first.
- Game objects are named by their bare game names (no `game.` prefix).
- The pack's hook lowers it like the plain form, with `IrDecl::form =
  DeclForm::Extend`; it produces changes to the game file holding the
  object (`FilePatch` with a `PatchTarget::Holder` or `File` target,
  contract 2 §8.1), never a copy of the whole file.

### 9.3 Compile-time code
```
comptime_block = "comptime" "{" { stmt } "}" ;
static_assert  = "static" "assert" "(" expr [ "," string ] ")" ;
extern         = "extern" ident ident [ "=" string ] [ ":" type ] ;
```
- `comptime { … }` runs during compilation, at top level or as a declaration
  body entry. Declarations written inside it (via `generic_decl` statements)
  are emitted at that position. Game data is available as
  predeclared lists: `states`, `countries`, `ideologies`, … (exact names from
  the game pack).
- `static assert(cond, "message")` — the build fails with E0402 and the message
  if `cond` is false; `cond` must be const.
- `extern event KrCrisis = "kaiserreich.123"`, `extern flag some_flag: Country`
  — declares something defined outside the mod. The first ident is the
  reference kind (`event`, `flag`, `idea`, any `defines` kind or pack-defined
  kind), the second the name used in MARCH code, the optional string the
  game-side name (default: same as the MARCH name). `: Type` gives the scope
  type a flag/variable lives on, or the scope an event is for (`extern
  event KrRiot = "kr.456": State`, which makes `fire` choose the state
  event effect, contract 2 §4.2 `ref_match`). Instead of a type, the name
  of a `Bool` field of the construct that defines the kind says that
  field is true: `extern event KrNews = "kr.5": news` is a news event
  (`fire` writes `news_event`). A name after `:` that is neither a type
  nor such a field is E0201. Externs are never prefixed.

## 10. Expressions

Precedence (low → high):

| Level | Operators | Assoc |
|---|---|---|
| 1 | `\|\|` | left |
| 2 | `&&` | left |
| 3 | `== != < <= > >=` | none (`a < b < c` is E0102) |
| 4 | `+ -` | left |
| 5 | `* /` | left |
| 6 | unary `! -` | prefix |
| 7 | duration unit (`70 days`) | postfix |
| 8 | `.field`, `call(...)`, `[index]` | postfix |

Primary: literal, string, path, `this`, `( expr )`, `[ list ]`, `raw_block`.

- In **trigger context** (conditions, `trigger` bodies, `refs`/`trigger`
  clauses), `&&`/`||`/`!` lower to Paradox `AND`/`OR`/`NOT`; comparisons on
  properties lower to the game pack's `[[property]]` data (`stability < 30%` →
  `has_stability < 0.3`; operators the game lacks are rewritten, and `==`/`!=` on numbers become two strict comparisons, contract 2 §4.3); `government == Democratic` → `has_government = democratic`.
  When the property's trigger cannot take the right side (a runtime value)
  or the property has none, a property with a game value is compared with
  the game's variable comparison (§5.3 "Game values"); arithmetic in a
  condition uses trigger-side temporaries (§5.3).
- Equality on enum properties lowers to the matching trigger from the
  pack's `[[property]]` data; no matching trigger → E0305.
- Equality on **scopes** (`this == BEL`, `capital.owner == root`) is
  folded only when both sides are game objects without links (always the
  case for game data in compile-time code); otherwise it lowers to the
  pack's equality triggers (contract 2 §4.4), E0305 when there is none.
  `from` and `prev` at the top of a block have no known scope type (unless
  a schema `from` field types `from`, §8.4) and take the other side's.
- A top-level `raw_block` item must carry `@file("relative/path.txt")`, the
  output file (relative to the mod root) its text is appended to; without it
  E0107. `@file` is valid only on top-level raw blocks.

## 11. Localisation

- Every `String` that reaches the game becomes a localisation entry. **The
  type checker builds the keys** (they are in `LoweringInput::loc`):
  - a `String` field → `<generated_id>.<field>` (`belgium_rework.2.title`);
  - the display name of a `name text` construct (`option "Good"`) →
    `<parent_generated_id>.<keyword><n>`, `n` = 1-based position among that
    parent's children of this keyword (`belgium_rework.2.option1`).
  Lowerings use these keys and may add more entries in `LoweringOutput::loc`.
- Interpolated values render as: strings as-is, numbers in Paradox form
  (`5%` → `0.05`), references (`Focus`, events, `extend` vars) as their
  generated ID / game name, scopes as their game id (`BEL`, `6`). Same rule in
  `paradox { }` raw blocks.
- The source text is the default language (`english`). Other languages are
  handled by the CSV export/import (spec §10), not in source.
- Interpolation in player-visible strings must be const in v1 (E0401).

## 12. Deviations from the spec / additions

- Added `@file(...)` for top-level raw blocks (spec did not say where they go).
- `extern` takes a MARCH-side name plus optional game-side string
  (`extern event KrCrisis = "kaiserreich.123"`) because `kaiserreich.123` is not
  a valid MARCH path (spec example wrote it bare).
- `for` iterates with an optional `where (…)` filter, as in spec §5.7.
- `static assert` failure code is E0402 (spec gave no code).
- Provinces are referenced as `Province(516)` (HOI4 pack: a value-only
  scope type, contract 2 §4.1 `reference_only`; checked against the
  game's land provinces, W0301 without game data).
- The mod's own flags are declared with the HOI4 pack's `flag` construct:
  `flag RexBanned for Country` gets the prefixed name `<mod_id>__RexBanned`
  (kind `Flag`); `flag X for State` is set with `setStateFlag` (the
  country forms reject it, E0302).
- States are referenced as `State(6)`; the game pack may additionally predeclare
  PascalCase names from the game's English state names when unique
  (`Brabant`). Spec examples used `Brabant`; both work if the pack provides it.

## 13. Diagnostic codes used here

See contract 4 for the full registry. Codes introduced in this document:
E0101 unterminated string/raw block, E0102 unexpected token, E0103 missing
statement separator, E0104 too many decimals, E0105 bad escape, E0106 unknown
attribute, E0107 top-level raw block without `@file`, E0201 unknown name,
W0201 import shadowing, E0301 effect/trigger not valid in this scope, E0302
type mismatch, E0303 unit mismatch, E0305 no trigger for this comparison,
E0401 runtime value where const required, E0402 static assert failed, E0403
comptime-only statement at runtime, E0501 recursion, E0502 effect returns a value,
E0503 statement not allowed in trigger function, E0504 comptime recursion limit,
W0501 deprecated, E0601 unknown construct, E0602 construct declared outside a
game pack, E0603 wrong `for` clause, E0604 unknown clause, E0611 unknown
modifier, E0612 a second patch declaration of one game object, E0613 bad
date.
