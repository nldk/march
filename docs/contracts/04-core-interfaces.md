# Contract 4 — Core Interfaces

Status: **draft for review** (Phase 0). The Rust crates are the normative
form of this contract; this document maps them and owns the diagnostic code
registry.

## 1. Crates

| Crate | Holds | Owned by track |
|---|---|---|
| `march-diagnostics` | `FileId`, `Span`, `LineIndex`, `Diagnostic`, `Severity`, `Label` | shared (changes need review) |
| `march-syntax` | `ast` (contract), `lexer`, `parse`, `format` | A |
| `march-pdx` | `PdxNode`/`PdxValue`/`Fixed`, script + localisation writers, Paradox reader (`reader`: `read_script`, `read_script_verbatim`, `read_loc`), patch engine (`patch`: `PatchOp`, `apply`, `drop_later_resets`, `view`, `CondEval`; contract 2 §8.1) | C (reader: G, patch: part 4 A) |
| `march-ir` | `types` (`Type`, `UnitKind`, `Constness`), `ir` (typed IR, `LoweringInput`, `IrVar`), `construct` (`ConstructSchema`, `ConstructRegistry`) — plain types only | B |
| `march-sema` | type checker and comptime evaluator: `check(&CheckInput, &dyn GamePack) -> CheckOutput` (→ `march_codegen::CodegenInput` / `march_check::Program`), `load_pack_lib` | B |
| `march-project` | `mod.toml`, `march.lock`, `march.ids.toml`, naming, output layout, source maps | E |
| `march-gamepack` | pack data format, `GamePack` and `LoweringHook` traits | D |
| `march-preview` | game-agnostic tree preview model (`TreePreview`) and self-contained HTML/SVG renderer (spec §10) | preview |
| `march-map` | game-agnostic map data for MARCH Studio: `MapSource` trait (implemented by packs, `GamePack::map_source`), `MapInput`, `Map` (province raster `ProvinceRaster` of `u32` ids top-down, `Province` with bbox/pixels/centroid/label/neighbours/coastal, `State`, `Country`, `Region`, lookups pixel → province → state → owner/controller, `palette(ColorMode)` per province id for GPU colouring), border segments (`borders`, `state_outline`, `country_outline`, `BorderKind` Province < State < Country < Coast), binary cache (`load_cached`, `cache_path`: `<pack cache>/<version>/map.bin`, SHA-256 fingerprint of version + input sizes/mtimes), edits (`MapEdit`, `Map::apply` → inverse, `Map::edited`), BMP read/write; problems in game data are `MapWarning`s, no diagnostic codes | Studio |
| `march-hoi4` | the HOI4 game pack (only crate allowed to name HOI4) | D |
| `march-cli` | the `march` binary | E (LSP subcommand: H) |
| `march-driver` | the compile stage: parse → `march_sema::check` → `march_codegen::generate` as a `march_build::compiler::Compiler` (`Driver`), `check_project` for `march preview`, `lsp::SemaSemantics` for the language server | integration |
| `march-check` | lints over `march_check::Program` (what codegen gets + `@allow`s, externs, used ID keys, compiler temporaries), mod conflict checker, `error.log` translator, save-compatibility IDs (`target/<variant>/<mod_id>.ids.json`), `march test` runner/index/results (§5); game knowledge from `GamePack::check_rules()` (`march_gamepack::checks::CheckRules`) | G, I |

New crates expected in tracks: `march-codegen` (C), `march-build` (E),
`march-assets` (F), `march-check` (G), `march-lsp` (H). They depend on the
crates above, never the other way round.

Dependency graph (arrow = "depends on"):

```
march-cli ──► everything
march-driver ──► march-build, march-sema, march-codegen, march-syntax, march-lsp
march-build ──► march-gamepack, march-assets, march-pdx, march-project
march-hoi4 ──► march-gamepack ──► march-ir ──► march-pdx ──► march-diagnostics
                     │                 └────► march-diagnostics
                     ├──► march-project ──► march-diagnostics
                     └──► march-preview (no dependencies)
                     └──► march-assets ──► march-pdx, march-project
                     └──► march-map (no MARCH dependencies; sha2, thiserror)
march-syntax ──► march-diagnostics
```

Rule (enforced by `crates/march-cli/tests/core_is_game_agnostic.rs`): no
`src/` file outside `march-hoi4` mentions `hoi4`, except
`crates/march-cli/src/packs.rs`, the single place where game packs are
registered.

## 2. Pipeline

```
.march files
  │  A: lex + parse                      → ast::SourceFile          (+ Diagnostics)
  │  B: resolve imports, constructs,
  │     types, constness, comptime,
  │     classes, IDs (march.ids.toml)    → Vec<ir::IrDecl>, scripted fns, IrLoc
  │  C: lower IR → Paradox               → Vec<PdxNode> per output file, LocFile
  │     (D's LoweringHooks for constructs
  │      that name a hook)
  │  E: write files, descriptor,
  │     source map, install              → target/<variant>/…
  ▼
mod folder
```

**Build-tool seams** (`march-build::compiler`): the build first converts
assets (contract 3 §1a), then calls `Compiler::compile_with_assets(project,
variant, pack, &BuiltAssets)` — default: `compile(project, variant, pack)` —
so the checker can resolve icon references against `BuiltAssets::icons`
(sprite names per icon) and flags. The compiler returns
`CompileResult { files, source_map, diagnostics, ids, loc, program, patches }`; `loc`
is the default-language `LocFile` (also written in `files`), from which the
build writes the other languages from `loc/translations.csv` and `march loc`
exports/reports (contract 3 §1b). Codegen's own `CodegenInput::translations`
must not be used as well, or the two write the same paths (E0908).
`patches` (`Vec<ir::FilePatch>`, from `CodegenOutput::patches`, i.e. every
hook's `LoweringOutput::patches` in declaration order) are changes to the
game's own files: `build_checked` applies them with
`march_build::game_patch` (contract 2 §8.2) using `CheckEnv { sprite_roots,
game_install, variant_mods }` (`Session::check_env` fills the install and
the folders of the `[mods]` the variant includes) and writes each patched
file into the mod folder under the game's path (E0909/E0910/W0904/W0905).
`march_build::game_patch::apply_file_patch(nodes, patch, cond)` is the
same step for tools and tests.

**The driver** (`march-driver`, game-agnostic): `Driver { game: GameSource }`
implements `Compiler`; the CLI (`march-cli/src/tools.rs: compiler(session)`)
creates it with the session's game install (`--game-dir`, `MARCH_GAME_DIR`,
or detected). Per build it:

1. Parses every `.march` file of `Project::sources` (`march_syntax::parse`,
   with the `FileId`s the project registered). Own files are the modules of
   their path below `src/` (`src/events/belgium.march` → `events.belgium`,
   `NameOrigin::Own`); library files get the library's import name in front
   (`focus-utils` → `focus_utils.<path>`) and `NameOrigin::library(name,
   version)`.
2. Loads the pack's `lib/` with `march_sema::load_pack_lib`, using the
   `FileId`s `Session::open` registered for them
   (`Project::register_pack_lib`, `Origin::PackLib`), so diagnostics in pack
   files render as `<pack>/lib/<file>`. Without a session (tests) the ids
   follow the project's files.
3. Reads game data with `GamePack::load_game(install)`; if that fails the
   build continues without it (degraded mode, W0903).
4. Builds `march_sema::CheckInput` (variant mods/debug, game data,
   `Project::ids`, library import names, the icon names of `BuiltAssets`)
   and runs `march_sema::check`.
5. Without errors so far: `march_codegen::generate(output.codegen_input(),
   output.construct_registry(), pack)`; its default-language
   `CodegenOutput::loc` becomes `CompileResult::loc`.
6. Returns every diagnostic (parse, game data, checker, codegen), the
   updated `IdRegistry` (always), and — only without errors — the files,
   source map, `loc` and `program = output.program(mod_id)`, on which the
   build runs the lints (W1101–W1106, with the icons' sprites and the
   game install's sprite files as known sprites; W1106 is skipped when the
   install folder holds no sprite at all), save-compatibility checks and, in
   debug builds, the `march test` runner.

`march_driver::check_project` (steps 1–4) also serves `march preview`
(`tools::checked_program`), and `march_driver::lsp::SemaSemantics`
implements the language server's `Semantics` seam with the same module and
origin rules (game data read once per pack from `MARCH_GAME_DIR` or the
detected install; diagnostics of the checked files only; libraries loaded
offline — `LoadOptions::offline`, never a git fetch). Without errors it also
runs the lints W1101–W1105 and W1130 against `target/default/`'s last build.

`march_sema::CheckOutput::symbols` (`march_sema::SymbolTable`) is the
resolution side table tools use, filled even for erroneous programs: every
identifier use → its `Target` (a source definition by name span, a pack
effect/trigger/property/link/iterator, an enum value, a scope type, a game
object, `root`/`prev`/`from`, a builtin), every definition (`DefInfo`: kind,
type, header, parameters, generated IDs — one per class instantiation —,
localisation, scope), the type/constness/scope of each checked expression and
the scope type and context (effect, trigger, compile time) of blocks.
Lookups: `def`, `def_at`, `target_at`, `expr_at`, `expr_ending_at`,
`region_at`, `references`, `pack_references`. The language server's
`Semantics::symbols()` hands the last check's table over; `Semantics::game()`
the game objects (tags, states) for completion.

Every stage returns its result **and** a `Vec<Diagnostic>`; a stage runs on
partial input when earlier stages reported errors where it can (the language
server needs that), but nothing is written to disk if any error exists.

`march preview [--out FILE]` branches off after B: the checked `IrDecl`s and
`IrLoc`s go to `march_gamepack::previews` (each pack's `GamePack::preview`,
contract 2 §6) and `march_preview::render_html`, written to
`target/preview.html` by default (`march-cli/src/tools.rs:
checked_program`, using `march_driver::check_project`).

Each `Diagnostic` has a code from the registry below, a primary span, optional
secondary labels and an optional help line. Rendering (colours, source
snippets) is track E/H's job; `LineIndex` maps offsets to line/column.

## 3. Key types (summary — see rustdoc)

- `ir::Typed<T> { node, ty: Type, constness: Constness, span }`
- `types::Type::is_assignable_to` — `Int(u)` → `Fixed(u)` ok; units must match
  (`Int(None)` → `Fixed(Percent)` is the `stability += 5` error E0303).
- `ir::IrDecl` — one construct instance: generated ID, fields, clauses
  (`IrClause::Trigger` or `IrClause::Refs(RefExpr)`), blocks (effect/trigger),
  children, layout hint.
- `ir::LoweringInput { decl, loc, mod_id, build }` — handed to a game pack's
  `LoweringHook`, which returns `LoweringOutput { files, loc, patches }` or
  diagnostics. `patches: Vec<FilePatch { target: PatchTarget::Country(tag) |
  State(id), steps: Vec<PatchStep { within, op: PatchOp, carry, carry_from,
  span }>, span }>`: changes to a game file found with the pack's
  `StartData` (`within`: the block the op applies in, e.g. `["state",
  "history"]`; `carry`: paths whose later date-block re-sets are dropped
  from `carry_from`, the start when `None`).
- `ir::IrBlock::Entries(Vec<IrEntry { key, op: EntryOp::{Set, Add, Sub},
  value, span }>)` — a `body: patch` list change (`spirits += [X]`: key `X`,
  no value) or a `map K -> V` block (`popularity { democratic = 60% }`).
- `construct::ConstructSchema { body_map, sections, … }`,
  `BlockSchema::map`, `BodyCtx::{Patch, Map}`, `BlockCtx::Map`,
  `SectionSchema { keyword, ty }`, `NameKind::Object` with enum, scope type
  or `Date`; `ConstructRegistry::resolve_named(ns, keyword, name_type)` for
  keywords with several constructs (contract 1 §8.2). `build: BuildContext { requires_dlc, dlc_objects, game_data, objects }`:
  the mod's `[mod] requires_dlc`, the game objects only a DLC unlocks
  (`"<Kind>:<id>"` → `"; "`-joined DLC names, from the objects' `dlc` prop;
  `BuildContext::dlc_of(kind, id)`) and whether game data was loaded; the
  driver fills it (`march_driver::build_context(project, pack, game)`,
  through `GameData::build_context`), `CodegenInput::build` carries it.
  Two more members, not serialised: `objects: Arc<GameFacts>`, the game
  objects of the kinds the pack's hooks read (kind → id → props, the
  kinds of `GamePack::hook_objects()`, from `GameData::facts`; read with
  `has_object(kind, id)`, `game_object(kind, id)`, `game_objects(kind)`),
  and `declared: Arc<BTreeMap<kind, BTreeSet<generated id>>>`, the ids the
  mod's own plain declarations define (`defines` kind of their schema),
  filled by code generation (`march_codegen::assemble::build_with_declared`;
  read with `is_declared(kind, id)`): a hook tells the mod's objects from
  the game's.
- `LoweringHook::check_all(decls, build)` (default none): checks across
  every declaration lowered by one hook (cycles, cells), called once per
  hook after lowering (`march_codegen::assemble::check_all`).
- `ir::IrModifier::Remove { game_name, span }` — `modifiers -= [name]` in a
  `body: patch` (an `extend`): the modifier goes from the game object;
  plain lowering skips it.
- `ir::IrTrigger::CompareVar` — comparing a Paradox variable; written with the
  pack's `VariableSyntax`.
- `ir::IrArg::GameValue { name, scope }` — a game value read like a
  variable (`stability`, `BEL.stability`); `ir::IrTrigger::CompareGameValue`
  compares one with the pack's `check` trigger; `ir::IrTrigger::SetTemp` /
  `TempOp` are trigger-side temporaries for arithmetic inside conditions
  (`VariableSyntax::temp_*`); `ir::IrEffect::SetTemp` / `TempOp` the
  effect-side ones (`GamePack::effect_temporaries`). `march-check` records temporaries as variable
  writes and never game values (contract 1 §5.3).
- `ir::IrArg::ScopedVar { name, scope }` — another scope's variable read
  where the game reads variables (`BEL.m__readiness`); `march-check`
  records it as a read of `name`.
- `ir::IrVar` (`CheckOutput::vars`, `CodegenInput::vars`) — an `extend`
  variable; `needs_init()` when its default is not 0/`no`: code generation
  sets it in `GamePack::startup_effects` (contract 2 §6) and `march-check`
  counts that as a write (W1103).
- `construct::ConstructRegistry::resolve(namespace_path, keyword)` — searches
  namespaces in order. In v1 the path is just `[pack_id]`.
- `march_pdx::patch::{PatchOp, PatchNote, CondEval}` — changes on top of a
  game file (Studio part 4): `apply(&mut nodes, &ops, &cond) -> Vec<PatchNote>`,
  `drop_later_resets(&mut nodes, path, from)`, `view(&nodes, at, &cond)`; the
  pack's `CondEval` says which `if` limits are DLC conditions. Semantics in
  contract 2 §8.1. `march_build::mods::game_file_layers(install, mods, rel)`
  finds the file to patch for a variant.

## 4. Diagnostic code registry

Codes are stable once released. `E` = error (build fails), `W` = warning.
Ranges: 01 lexing/parsing, 02 names/imports, 03 types/scopes, 04 constness and
compile-time evaluation, 05 functions, 06 constructs, 07 naming/IDs, 08 schema
registry, 09 project/manifest, 10 assets, 11 checks/lints, 12 code generation.

| Code | Meaning | Contract |
|---|---|---|
| E0101 | unterminated string, raw block or block comment | 1 §2.1, §2.5, §2.7 |
| E0102 | unexpected token | 1 |
| E0103 | two statements on one line without `;` | 1 §2.8 |
| E0104 | decimal with more than 3 decimals | 1 §2.4 |
| E0105 | invalid escape in string | 1 §2.5 |
| E0106 | unknown attribute | 1 §4 |
| E0107 | top-level raw block without `@file` | 1 §10 |
| E0108 | number literal too large (does not fit in 64 bits) | 1 §2.4 |
| E0109 | code nested too deeply (more than 100 levels of expressions, statements, bodies or items); the rest of the file is not parsed | 1 |
| E0201 | unknown name (also an `extern … : x` whose `x` is neither a type nor a `Bool` field of the kind's construct) | 1, 1 §9.3 |
| W0201 | project module shadows a library name | 1 §3.1 |
| W0202 | unused import (module alias or imported name nothing in the module looks up) | 1 §3.1 |
| W0203 | a module defines a name it also imports (its own definition wins) | 1 §3.1 |
| E0301 | effect/trigger/property not valid in this scope | 1 §7 |
| E0302 | type mismatch | 1 §5 |
| E0303 | unit mismatch (`stability += 5`) | 1 §5.2 |
| E0305 | no trigger for this comparison | 1 §10 |
| E0401 | runtime value where a compile-time value is required | 1 §5.3 |
| E0402 | `static assert` failed | 1 §9.3 |
| E0403 | compile-time-only statement (`while`) at runtime | 1 §7 |
| E0501 | recursion between effect/trigger functions | 1 §6 |
| E0502 | effect function returns a value | 1 §6 |
| E0503 | statement not allowed in a trigger function | 1 §6 |
| E0504 | comptime recursion limit (256) exceeded: `comptime fn` calls or nested class instances | 1 §6, §9.1 |
| E0506 | class instance pasted inside itself with the same arguments (instantiation cycle) | 1 §9.1 |
| W0501 | use of something marked `@deprecated` | 1 §4 |
| E0601 | unknown construct keyword | 1 §8 |
| E0602 | `construct` declared outside a game pack | 1 §8.4 |
| E0603 | wrong `for` clause for this construct | 1 §8.2 |
| E0604 | unknown clause (and body takes no calls) | 1 §8.3 |
| E0701 | two sources produce the same generated name | 3 §5 |
| E0702 | pinned ID already used by another declaration | 3 §4 |
| E0703 | generated name is empty after sanitising | 3 §5 |
| W0702 | `march.ids.toml` entry used by no build recorded in `target/*/` (any variant, debug or not) | 3 §4 |
| E0801 | construct declared twice in one namespace | 4 |
| E0802 | game pack `lib/` folder or file cannot be read | 2 §5 |
| E0803 | `lower with comptime fn`: function missing, wrong signature, or does not return `Lowered` | 1 §8.4 |
| E1001 | asset image cannot be decoded as PNG | 3 §1, `march-assets` |
| E1002 | two asset files produce the same sprite, texture or flag name | 3 §1, `march-assets` |
| E1003 | asset file name has nothing left after sanitising (e.g. `日本.png`) | 3 §5, `march-assets` |
| E1004 | flag file name uses characters outside `[A-Za-z0-9_]` | 3 §1, `march-assets` |
| E1005 | malformed translation CSV (not UTF-8, bad header, syntax, row without key) | 3 §1, `march-assets` |
| E1006 | key appears twice in a translation CSV (first row wins) | 3 §1, `march-assets` |
| W1001 | flag image aspect ratio differs from the target size (stretched) | 3 §1, `march-assets` |
| W1002 | file in an asset folder ignored (not PNG, or no icon kind covers its folder) | 3 §1, `march-assets` |
| W1003 | translations missing for a language | 3 §1, `march-assets` |
| W1004 | stale translations (source text changed since translation) | 3 §1, `march-assets` |
| W1005 | translation table has keys the source no longer has | 3 §1, `march-assets` |
| W1101 | event (pack rule `unreferenced`) nothing fires; `@allow(neverFired)` | 4, `march-check` |
| W1102 | focus (pack rule `prerequisites`) can never become available: prerequisite cycle, mutually exclusive with its prerequisites, or requires one that never is; `@allow(neverAvailable)` | 4, `march-check` |
| W1103 | flag or variable checked but never set; `@allow(neverSet)` | 4, `march-check` |
| W1104 | flag or variable set but never checked; `@allow(neverChecked)` | 4, `march-check` |
| W1105 | player-visible text without localisation; `@allow(missingLoc)` | 4, `march-check` |
| W1106 | sprite reference no known sprite matches; `@allow(missingIcon)` | 4, `march-check` |
| W1107 | `@allow(…)` argument is not a lint name or lint code (reported by the checker at the argument) | 1 §4, `march-sema` |
| W1110 | another mod writes the same file (`march check --conflicts`) | 3 §6, `march-check` |
| W1111 | another mod or the base game defines the same ID (event, focus, idea, decision, scripted effect/trigger) in another file | 3 §6, `march-check` |
| W1112 | another mod or the base game defines the same localisation key (same language) | 3 §6, `march-check` |
| W1113 | another mod's `replace_path` covers a folder this mod writes to | 3 §6, `march-check` |
| W1114 | a file of another mod could not be read and was skipped | 2 §8, `march-check` |
| W1120 | `error.log` entry about one of this mod's files (`march log`), at its `.march` source | 3 §7, `march-check` |
| W1130 | an ID existing saves use (event, focus, flag, variable, …; not compiler temporaries) is gone since the last *installed* build of the same variant and kind (debug or not; `<mod_id>[.debug].installed.ids.json`, written by `march install`); no warning before a first install | 3 §4, §6, `march-check` |
| E1201 | recursion between functions reached code generation (guard; normally E0501) | 4 |
| E1202 | effect function used as a condition, or trigger function as a statement | 4 |
| E1203 | construct cannot be lowered (unknown, pack has no such hook, or comptime lowering output missing) | 2 §6 |
| E1204 | output path not relative to the mod folder (absolute, `\`, `..`, drive letter) | 3 §6 |
| E1205 | one localisation key with two different texts | 1 §11 |
| E1301 | Paradox script: `}` without a matching `{` (`march_pdx::reader`) | 2 §8 |
| E1302 | Paradox script: `{` never closed | 2 §8 |
| E1303 | Paradox script: unterminated string | 2 §8 |
| E1304 | Paradox script: operator without key or value | 2 §8 |
| E1305 | localisation file: malformed line | 2 §8 |
| E1310 | HOI4 `event`: scope type has no event kind (or `news` on a non-country event) | 2 §7 |
| E1311 | HOI4 `focusTree`: `for` target is not a country tag | 2 §7 |
| E1312 | HOI4 `@layout` names a focus that is not in the same tree | 2 §7 |
| E1313 | HOI4 `@layout` hints form a cycle | 2 §7 |
| E1314 | HOI4 `@layout(x:, y:)`: two focuses pinned less than two units apart on one row | 2 §7 |
| E1315 | HOI4 `test` without any `expect` | 2 §7 |
| W1316 | HOI4 `focusTree` with neither a `for` target nor `default = true` (no country gets it) | 2 §7 |
| E1317 | HOI4 `decision`: `activation` or `timeout` without `missionDays` (only missions use them) | 2 §7 |
| E1318 | HOI4 `character`: `recruitAtStart`/`promoteAtStart` without a `for` tag, or `promoteAtStart` without a `countryLeader` role | 2 §7 |
| E1319 | HOI4 `decision`: a targeting field (`targetStates`, `targetIf`, …) without `target`, or of the other kind of target | 2 §7 |
| E1320 | HOI4 `targetedModifier` without its `for` country | 2 §7 |
| E1321 | HOI4 `trait`: unit leader skills or `traitType` on a country leader trait, or bonuses on a unit leader trait | 2 §7 |
| E1322 | HOI4 `setup`: a change the history file cannot express (a state-block field inside `at`/`withDlc`, `-=` with no undoing effect at a date, `puppet -=`, `+=` on a level) | 2 §8.2 |
| E1323 | HOI4 `province`: a water terrain category (`ocean`, `lakes`, any `is_water = yes`) on a land province, or a land category on a sea or lake province | 2 §8.3 |
| E1324 | HOI4 state layout: a state's `victoryPoints` or `provinceBuildings` (also in `at` / `withDlc`) for a province that ends in another state (moved out); the message names the state it is in | 2 §8.3 |
| E1390 | HOI4 state layout: a province put in two states (two new states, or a new state and a setup's `provinces +=`) | 2 §8.3 |
| E1391 | HOI4 state layout: a land province taken out of its state (`provinces -=`) and put in no other | 2 §8.3 |
| E1392 | HOI4 state layout: a game state left without provinces, or with only lakes (the game needs every state number, and a state of lakes has nothing to build on or move into) | 2 §8.3 |
| E1393 | HOI4 `state`: a new state without provinces, or with only lakes (the game has no lake-only state: nothing to build on or move into) | 2 §8.3 |
| E1394 | HOI4 state layout: a sea province (or one the map lacks) in a state | 2 §8.3 |
| E1395 | HOI4 `state`: a new state without `category` | 2 §8.3 |
| E1396 | HOI4 `province`: a province given its terrain twice | 2 §8.3 |
| E1397 | HOI4 `setup State(n)`: `provinces = [...]` (only `+=` / `-=`), or `provinces` inside `at` / `withDlc` | 2 §8.3 |
| E1398 | HOI4 `setup State(n)` of one of the mod's new states (its setup goes in its `state` declaration) | 2 §8.3 |
| E1399 | HOI4 `state`: `provinces -= [...]` in a new state (its list is written whole with `provinces = [...]`) | 2 §8.3 |
| W1390 | HOI4 state layout: the provinces of a new state do not all touch, or the mod's changes split a game state into more groups of touching provinces than the game has (a state the game already splits, an island, is not warned about as such) | 2 §8.3 |
| W1391 | HOI4 `state`: a new state without `owner` | 2 §8.3 |
| W1392 | HOI4 `setup State(n)`: `provinces -= [Province(p)]` of a province state n does not hold (it takes nothing out); the message names the state it is in | 2 §8.3 |
| W1393 | HOI4 `state`: a new state without `name` (its MARCH name is written as its localisation `STATE_<id>`) | 2 §8.3 |
| E1360 | HOI4 `ideology`: no colour, or a colour that is not three values 0–255 | 2 §7 |
| E1361 | HOI4 `ideology`/`subIdeology` named like one of the game's ideologies or sub-ideologies (its key, or its MARCH name, which would hide the game's) | 2 §7 |
| E1362 | HOI4 `ideology` `rules { … }`: a name that is not one of the game's rules (`IdeologyRule`) | 2 §7 |
| W1360 | HOI4 `ideology` without sub-ideologies (no country leader can have it) | 2 §7 |
| E1370 | HOI4 `on`: a `randomEvents` weight that is not a positive whole number | 2 §7 |
| E1371 | HOI4 `on … for TAG` on an on_action other than `daily`/`weekly`/`monthly` (only those have per-country `on_<x>_TAG` forms) | 2 §7 |
| E1380 | HOI4 `opinionModifier` with more than one of `days`, `months`, `years` | 2 §7 |
| W1380 | HOI4 `opinionModifier` with `value = 0` (it changes nothing) | 2 §7 |
| E1350 | HOI4 `technology`: no `folder` on a technology that is not `hidden`, or a folder the game does not have | 2 §7 |
| E1351 | HOI4 `technology` the research screen does not show: no chain of `after` reaches a technology the game shows in its folder (set `hidden = true` for one granted by effects) | 2 §7 |
| E1352 | HOI4 `technology` that comes after itself (an `after` cycle) | 2 §7 |
| E1353 | HOI4 `stats for X` in a technology: no target, or `X` is no sub-unit or unit category of the game | 2 §7 |
| E1354 | HOI4 `technology`: `y` is a year (1900 or later) the folder has no row for | 2 §7 |
| E1355 | HOI4 `extend technology`: a change the game file cannot take (`after =`/`after -=`, `enablesBuildings -=`) | 2 §7 |
| W1350 | HOI4 `technology` on the same cell of its folder as another technology (the mod's or the game's) | 2 §7 |
| W1351 | HOI4 `technology`: `y` given as a year without the game's data (written as row 0) | 2 §7 |
| E0306 | `-=` (or `+=` with a negative constant) on an `add_only` property (track B) | 2 §4.3 |
| E0202 | item, declaration, `extend` method or variable is private to its module (`pub` missing): "`x` is private to module `m`; mark it `pub`" | 1 §3.1 |
| E0203 | name defined twice in one module (among items active in this build) | 1 §3 |
| E0307 | bad call arguments: missing, unknown or duplicate named argument, too many | 1 §6 |
| E0308 | cannot assign: not a `var`, property or variable, or the property lacks that operator | 1 §7 |
| E0309 | runtime value not possible here: a property without a readable game value (`manpower`: no `[[property]] value`), arithmetic at compile time, a runtime trigger function argument | 1 §5.3 |
| E0310 | effect used as a condition, or trigger used as a statement | 1 §7 |
| E0311 | `extend var` default is not zero/`false` and the pack cannot set it at game start (no `startup_effects`, or no `every_effect` for the scope type: HOI4 `Character`) | 1 §9.2 |
| W0301 | game object not checked: no game data (degraded mode, once per object) | 2 §3 |
| E0404 | compile-time evaluation failed (overflow, division by zero, index out of range, loop limit 100000, work limit 2000000 steps, string over 1 MiB, list over 1000000 values) | 1 §6, §9.3 |
| E0405 | constant or `@if` condition depends on itself | 1 §3.2 |
| E0406 | effect (game change) at compile time (`comptime fn`, top-level `comptime`) | 1 §6 |
| E0407 | `mod("x")` with `x` not a `[mods]` key of `mod.toml` | 1 §3.3 |
| E0505 | trigger function path without `return`, or `comptime fn` ends without its value | 1 §6 |
| E0605 | required field or declaration name missing | 1 §8 |
| E0606 | entry not allowed in this body (unknown field/block, statement in a `decls` body, field set twice) | 1 §8 |
| E0607 | construct not allowed here (child of another construct, not a child of this one, second `one` child) | 1 §8.4 |
| E0608 | invalid `@layout` (construct without `layout`, bad arguments) | 1 §4 |
| E0609 | attribute not valid here (`@file` outside a top-level raw block) | 1 §4 |
| E0610 | `refs` clause of a child declaration names a child of another parent (a focus of another tree) | 1 §8.4 |
| E0611 | unknown modifier in a modifier block (`block x: modifier`) | 1 §8.4, 2 §4.8 |
| E0612 | a second `body: patch` declaration of the same game object (`setup BEL` twice, in the project or a library); labelled at the first | 1 §8.2 |
| E0613 | date literal out of range (month 1–12, day 1–31) | 1 §2.4 |
| E0704 | `@id`/`@renamedFrom` argument of the wrong kind (`@id("x")` on a numeric ID, `@id` on a numbered object, …) | 3 §4–§5 |
| E0705 | a numbered mod object (`adds object T numbered`, a new state) in a build that writes output without game data to number it after the game's own | 2 §5, 3 §4 |
| W0705 | a numbered mod object's number differs from the last build's (`<mod_id>.ids.json`): saves made before do not match | 3 §4 |
| E0901 | invalid `mod.toml`, `march.lock`, `march.ids.toml` or library manifest | 3 §2–§4 |
| E0902 | `mod.game` names a game pack this `march` does not have | 3 §2 |
| E0903 | unknown `--variant`, or `--with` key not in `[mods]` | 3 §2 |
| E0904 | library cannot be found, fetched or matched to a version | 3 §2–§3 |
| E0905 | library requirements cannot be unified (one version per major) | 3 §3, §5 |
| E0906 | compile stage not available in this build of `march` | 4 §2 |
| E0907 | locked git library does not match its `march.lock` checksum | 3 §3 |
| E0908 | generated output path is absolute, escapes the mod folder or is duplicated | 3 §6 |
| E0909 | a change on top of a game file (`setup`, a state's provinces, a province's terrain) without a game install to read it from (or a pack without `StartData`) | 2 §8.2–8.3 |
| E0910 | the game file a `setup` changes doesn't exist in the game (or the variant's `[mods]`) | 2 §8.2 |
| W0904 | a `setup` removes (`-=`) something the game file doesn't have | 2 §8.2 |
| W0905 | a state setup gives the state to a country without a core on it while it was a core of the previous owner | 2 §8.2 |
| W0901 | `[mods]` dependency is not installed | 3 §2 |
| W0902 | installed game version is not covered by `mod.toml` `game_version` | 3 §2, 2 §6 |
| W0903 | game data cannot be read from the install (`--game-dir`/detected); the build checks without it (degraded mode) | 2 §3, `march-driver` |

Tracks add codes in their range by editing this table in the same change.

## 5. `march test` (spec §8.1)

Tests are game pack constructs; the core only knows what the pack's
`CheckRules::tests` (`TestRules`, TOML `[tests]`) says: `construct` (test
declarations), `expect` (their check children, numbered from 1),
`runner_hook`, `runner_id` (`{mod_id}` replaced), `command` (what the user
types in game; `{runner_id}`, `{mod_id}` replaced) and `log` (the game log,
relative to the parent of the user mod folder).

- **Build** (`march-build`): only when `Variant::debug` and the compiler
  returned the program, `march_check::test_runner(program, pack, rules,
  sources)` calls `runner_hook` once with a synthetic `IrDecl` (`construct` =
  the hook name, `generated_id` = the runner ID, field `run` = run ID as a
  string, `children` = every top-level test with inlined calls replaced as in
  code generation, `span` = the first test's). Its files are added to the mod
  folder (paths checked like other output, E0908) and
  `target/<variant>/<mod_id>.tests.json` (`TestIndex`: `run_id`,
  `runner_id`, `command`, `tests: [{ id, name, at, expects }]`, positions as
  `{ file, line, column }`, 1-based) is written. The run ID is 8 hex digits
  fingerprinting the test IDs and the runner. A debug build without tests
  removes an old index; normal builds never contain test code (the
  per-test hooks produce nothing).
- **Log protocol**: lines containing `MARCH_TEST` followed by fields
  separated by whitespace or `|` (anything before the marker, such as the
  game's `[time][date]: ` prefix, is ignored): `MARCH_TEST BEGIN <run>`,
  `MARCH_TEST <test id> <n> PASS|FAIL`, `MARCH_TEST END <run>`. A run lasts
  from `BEGIN` to its `END` (or the next `BEGIN` / end of log); only the
  latest run is reported; malformed lines are ignored.
- **Report** (`march_check::TestReport`): per test PASS / FAIL (any expect
  failed) / NOT RUN (any expect missing), failed and missing expects with
  their source position, notes for results of unknown tests, a run without
  `END` and a run ID other than the index's (another build).
- **CLI**: `march test [build args] [--mod-dir DIR]` builds with `debug`
  forced on, installs and prints the console command (`index.command`).
  `march test --results [--log FILE]` (default log: the pack's `[tests] log`)
  prints the report; exit code 1 unless a run exists and every expect
  passed (a FAIL, a NOT RUN or no run at all fail).
