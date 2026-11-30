# MARCH Track B — Type Checker + Compile-Time Evaluator Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A new crate `march-sema` with `check(&CheckInput, &dyn GamePack) -> CheckOutput` that turns parsed MARCH files (AST) into typed IR (`IrDecl`s, generated functions, `extend` variables, localisation, raw files) plus diagnostics, using only game-pack data and pack-declared construct schemas.

**Architecture:** One `Checker` struct walks the AST in phases: (1) build construct schemas from the pack's `lib/` ASTs, (2) collect items of every module into a global item table (with their `@if`/`@debugOnly` conditions, evaluated lazily), (3) pre-assign IDs of named declarations, (4) generically check every function body (parameters are *opaque* values) to report errors and record call edges → recursion check, (5) process top-level items in source order, where expressions are evaluated to `TExpr { ty, kind: Const(Value) | Var | Cond | Prop | Opaque }`. Runtime code is lowered to IR while compile-time code is interpreted by the same statement executor in *comptime mode*. Calls to `effect`/`trigger` functions are specialised per (function, const args, caller scope type) into generated functions; call sites become `CallScripted { name }` and codegen chooses inline vs scripted from the emission info.

**Tech Stack:** Rust 1.99 (edition 2024), existing workspace crates. No new external dependencies.

**Spec:** `docs/superpowers/specs/2026-11-30-march-design.md` (§5, §8.3, §15) and contracts `docs/contracts/01–04`.

## Global Constraints

- `crates/march-sema/src/**` must not contain the string `hoi4` (any case); `crates/march-cli/tests/core_is_game_agnostic.rs` scans every crate's `src/`.
- Game knowledge only from `GamePack::id()`, `GamePack::data()` (`PackData`), `CheckInput::game` (`GameData`) and construct schemas from pack `lib/` ASTs.
- Generated names via `march_project::naming::{try_generated_name, NameTable}` (E0701, E0703); numeric IDs via `IdRegistry` (`@id` pin, E0702).
- Codes from contract 4; new codes in E02xx–E07xx ranges are added to the contract 4 table in the same commit.
- Shared-crate changes are additive only (new types, new optional serde fields, new methods).
- Every commit message ends with `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`.
- Finish green: `cargo test --workspace`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`.

## Review Focus

1. A function called from two scopes (Country and State) → each call checked against its caller's scope (E0301 at the bad call), not only the first. Test in Task 7.
2. Class instantiated twice with different args → distinct IDs, siblings (`requires (Infra)`) resolve to the same instance's ID. Test in Task 9.
3. `@if(debug) { const X = 1 }` / `@if(!debug) { const X = 2 }` → no duplicate-name error, active one wins. Test in Task 3.
4. Degraded mode (empty `GameData`): `BEL`, `State(6)` accepted with one W0301 each, comptime `states` list empty, no errors. Test in Task 4.
5. Runtime value used through a `let` alias inside an ID/interpolation (`let s = BEL.stability; focus "F_${s}"`) → still E0401. Test in Task 8.

## Key decisions (deviations recorded for the report)

- Checker lives in `march-sema`, not `march-ir` (march-ir stays plain types).
- `march-ir` additions: `IrVar` (and `ConstructRegistry::iter`). *As built:* generated
  functions, raw files and items use track C's `march_codegen::{FnDef, Item}`
  directly (`CheckOutput::codegen_input`), and `CheckOutput::program` gives
  track G's `march_check::Program`; tests parse MARCH text with the merged
  parser instead of hand-built ASTs; comptime lowerings (`Decl`/`Lowered`)
  are evaluated by the checker into `Item::Lowered`.
- `march-gamepack` additions: `ScopeDef.bare_literal: bool` (objects nameable by a bare identifier, e.g. tags) and `ScopeDef.list: Option<String>` (comptime list name, e.g. `states`); `GameData.objects` keyed by scope type name. HOI4 overlay `scopes.toml` gets these keys.
- `march-project` addition: `IdRegistry::rename(old, new) -> Option<u32>` for `@renamedFrom`.
- Loose statements of an effect/trigger construct body go to `IrDecl.blocks["body"]`.
- `name text` constructs: `generated_id` = loc key of the display name (`<parent>.option1`); `name none`: `<parent>.<keyword><n>`.
- String fields: `IrArg::Const(PdxValue::Ident(<loc key>))`, the text is in `loc`.
- Single-`value` effect params are emitted as `args = [("value", arg)]`.
- Scope values are relative to a scope depth; deeper uses get `Prev` chains (`Scoped` nesting).
- Literal scopes: in comptime mode game-data props (`state.owner`, `state.name`) win over links; at runtime links win.
- Function specialisation: `<mod_id>__<fn>` (first), `<mod_id>__<fn>_<n>` (n ≥ 2); `extend` methods `<mod_id>__<Type>_<method>`; runtime args passed in variables `<base>_<param>` set at the call site.
- Comptime lowering (`lower with comptime fn`) is not executed by the checker in v1; `CheckedDecl.lowering` tells codegen which lowering to run.

## File Structure

```
crates/march-sema/
  Cargo.toml
  src/lib.rs        check(), CheckInput, SourceInput, Variant, CheckOutput, CheckedDecl
  src/schema.rs     ConstructDecl → ConstructSchema, SchemaSet (registry + defaults + child info)
  src/items.rs      modules, item table, imports, visibility, conditions, name lookup
  src/value.rs      Value, ScopeVal, TExpr, rendering (interpolation, ID args, PdxValue)
  src/types.rs      TypeExpr → Type, arithmetic typing rules
  src/expr.rs       expression evaluation (const fold, scopes, properties, calls)
  src/cond.rs       trigger-context lowering
  src/stmt.rs       statement executor (effect / trigger fn / comptime modes)
  src/calls.rs      pack effects/triggers, arg binding, fn specialisation, emission info
  src/decl.rs       generic declarations, bodies, clauses, children, loc
  src/ids.rs        generated IDs (numeric/prefixed, @id, @renamedFrom, instances)
  src/class.rs      class instantiation, inheritance, methods
  src/attrs.rs      attribute validation, @if/@debugOnly/@deprecated/@allow
  src/recursion.rs  call graph cycles
  tests/support/mod.rs   AST builder, TestPack, check helpers
  tests/*.rs            one file per area + corpus.rs (hand-built corpus)
```

---

### Task 1: Crate skeleton, public API, shared additions, test support

**Files:** Create `crates/march-sema/{Cargo.toml,src/lib.rs}`, `tests/support/mod.rs`, `tests/api.rs`; modify `crates/march-ir/src/ir.rs`, `crates/march-gamepack/src/{data.rs,lib.rs}`, `crates/march-project/src/ids.rs`, `packs/hoi4/data/overlay/scopes.toml`.

**Produces:**
- `pub struct CheckInput { mod_id: String, files: Vec<SourceInput>, pack_lib: Vec<SourceInput>, libraries: Vec<String>, variant: Variant, game: GameData, ids: IdRegistry }`
- `pub struct SourceInput { path: String, module: String, source: String, ast: SourceFile, origin: NameOrigin }`
- `pub struct Variant { mods: Vec<String>, debug: bool }`
- `pub struct CheckOutput { decls: Vec<CheckedDecl>, functions: Vec<GeneratedFn>, vars: Vec<IrVar>, raw_files: Vec<RawFile>, loc: Vec<IrLoc>, ids: IdRegistry, diagnostics: Vec<Diagnostic> }` + `has_errors()`
- `pub struct CheckedDecl { decl: IrDecl, loc: Vec<IrLoc>, lowering: Lowering, module: String }` + `lowering_input(&self, mod_id) -> LoweringInput`
- march-ir: `GeneratedFn { name, march_name, kind: FnKind{Effect,Trigger}, body: IrBlock, emission: Emission{Auto,Inline,Scripted}, call_count: u32, size: u32, span }`, `IrVar { name, scope, ty: Type, default: IrArg, span }`, `RawFile { path, text, span }`.
- Test support: `b::*` builder fns (`id`, `path`, `int`, `pct`, `dec`, `s`, `days`, `call`, `named`, `field_of`, `bin`, `not`, `assign`, `let_`, `item_*`, `decl`, …) with unique spans; `TestPack` (Hoi4 overlay + extra test data); `pack_lib()` (event/option/focusTree/focus/`fire`); `run(files) -> CheckOutput`, `codes(&out)`.

- [ ] Test `empty_input_checks_clean`: `check` of no files → no diagnostics, empty output.
- [ ] Test `ids_rename` in march-project: rename moves number, old key removed, `next` unchanged.
- [ ] Implement; run `cargo test -p march-sema -p march-project`; commit.

### Task 2: Construct schemas

**Produces:** `SchemaSet::build(pack_id, lib files, data, diags) -> SchemaSet` with `resolve(keyword) -> Option<&ConstructSchema>`, `default_expr(keyword, field) -> Option<&Expr>`, `is_child_only(keyword)`, `ref_kinds()`.

- [ ] Tests: `focus` schema from AST has prefixed name, `defines Focus`, `time: Int(Days)` default `"70 days"` (source slice), refs clause `Refs("Focus")`, block `reward` effect in `Country`, hook `"focus"`; duplicate → E0801; `construct` in user file → E0602; unknown type in schema → E0201.
- [ ] Implement, test, commit.

### Task 3: Modules, items, imports, conditions, consts, extern, static assert

- [ ] Tests: unknown name E0201; private item via `import m.{x}` → E0202; duplicate item → E0203; `import lib.x` shadowed by project module `lib` → W0201; `@if(debug)` alt consts (Review Focus 3); `@if(mod("kr"))` follows `Variant.mods`; `@debugOnly` items dropped in release; unknown attribute E0106; `static assert(1 > 2, "m")` → E0402 with "m"; `static assert(BEL.stability > 1)` → E0401; const cycle → E0405; extern event usable as `Ref("Event")` with game name.
- [ ] Implement items.rs/attrs.rs, test, commit.

### Task 4: Values, types, expressions (const)

- [ ] Tests (via `const` + `static assert`): Int/Fixed/Percent/Days arithmetic and §5.2 unit rules (E0303 `5% + 1.5`), `Int * Percent → Percent`, durations (`2 weeks == 14 days`), string interpolation, list index/len/concat, `range`, enum values `Ideology.Democratic` and bare `Democratic`, `State(6)`, `BEL` with GameData (unknown → E0201) and degraded (W0301 once per object), comptime `states` list with `.name`/`.owner`; overflow/div-by-zero → E0404.
- [ ] Implement value.rs/types.rs/expr.rs const parts, test, commit.

### Task 5: Effect context: scopes, properties, effects, statements

- [ ] Tests (option bodies / effect fns, assert IR): `politicalPower += 50` → `Call add_political_power value 50`; `warSupport -= 2%` → value −0.02; `capital.civilianFactories += 2` → `Scoped{Path[capital_scope]}` with `level 2` + fixed params; `capital.politicalPower` → E0301; `stability += 5` → E0303 help "did you mean `5%`?"; method call `addBuildingConstruction(type: arms_factory, level: 1)`; unknown effect E0201; `for (s in ownedStates where (s.isCoastal…))` → `Iterate`; const `if` folds, runtime `if` → `IrEffect::If`; `while` at runtime → E0403; `var x = 1; x += stability…` temps; extend var `this.warReadiness += level * 5%` → `VarOp`; raw block interpolation renders refs/scopes/numbers.
- [ ] Implement stmt.rs/expr.rs runtime parts, test, commit.

### Task 6: Trigger context

- [ ] Tests: `!atWar && (government == Democratic || stability < 30%)` → `And[Not(Call has_war yes), Or[Call has_government democratic, Compare stability < 0.3]]`; `politicalPower >= 5` keeps `Ge` (codegen rewrites); enum `==` with no equals property → E0305; extend var compare → `CompareVar`; raw condition → `IrTrigger::Raw`; runtime arithmetic in trigger → E0309; effect as condition → E0310.
- [ ] Implement cond.rs, test, commit.

### Task 7: Functions

- [ ] Tests: `giveFactories(capital, amount: 2)` → call site `Scoped`-free `CallScripted`, generated fn body has `Scoped{capital}` level 2; default args; unknown named arg/missing arg → E0306; two scopes (Review Focus 1); recursion a↔b → E0501 even if unused; effect returning value → E0502; trigger fn with effect statement → E0503; `isStrong(this)` trigger body `And[Compare factories > 50, Compare stability > 0.6]`; comptime `cost(3)` → 105 days; comptime infinite recursion → E0504; `@inline`/`@scriptedEffect` emission; unused fn not emitted; call counts; runtime arg → `SetVar <fn>_<param>` before call; `@deprecated` → W0501 at call.
- [ ] Implement calls.rs/recursion.rs, test, commit.

### Task 8: Generic declarations

- [ ] Tests: event numeric ID `m.1`, `@id(12)` → `m.12`, existing registry key reused, `@renamedFrom`; focus `m__Industry`, `@id("x")`; E0701 `Liège`/`Liege`; E0703 `"日本"`; for-clause E0603 (missing/for wrong type/for on construct without for); unknown construct E0601; child not allowed E0607; required field missing E0605; unknown field in decls body E0606; clause-or-call: clause / effect call in effect body / E0604; refs `requires (A && (B || C))` → `RefExpr`; forward ref; trigger clause `available (!atWar)`; loc keys `m.1.title`, `m.1.option1`, `m__Industry.name`; field defaults filled (`time` 70 days, `icon`); `@layout(below: Root)`/`(x: 4, y: 0)` → `LayoutHint`, on non-layout construct → E0608; runtime in ID via let alias → E0401 (Review Focus 5).
- [ ] Implement decl.rs/ids.rs, test, commit.

### Task 9: Comptime blocks and classes

- [ ] Tests: `comptime { for (state in states where (state.owner == BEL)) { focus "Develop_${state.name}" … } }` with game data → two focuses `m__Develop_Brabant`, `m__Develop_Flanders`; runtime in decl name → E0401; top-level comptime block emits top-level decls; class `IndustryBranch(State(6), Industry)` → `m__IndustryBranch_6_Infra` requiring `m__Industry`, `m__IndustryBranch_6_Factories` requiring `..._Infra`; subclass `CoastalBranch(State(7), Industry)` → `m__CoastalBranch_7_{Infra,Factories,Dockyard}`; two instances (Review Focus 2); class methods (comptime) via `instance.method()`; method override in subclass; runtime class arg → E0401.
- [ ] Implement class.rs + comptime sinks, test, commit.

### Task 10: Hand-built corpus, docs, polish

- [ ] `tests/corpus.rs`: one test per `examples/valid` file (no errors) and per sema-relevant `examples/invalid` file (expected code), built with the AST builder in the same shape the parser will produce (contract 1 §8.2a).
- [ ] Update contract 4 (crate table: checker in `march-sema`; new codes), contract 2 (ScopeDef keys, GameData keys).
- [ ] `cargo test --workspace`, clippy, fmt; commit.

### Task 11 (on parser merge): `git merge main`, add `tests/corpus_files.rs` parsing every `examples/` file and checking it with the test pack; fix mismatches; commit.
