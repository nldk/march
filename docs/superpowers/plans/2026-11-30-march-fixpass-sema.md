# MARCH fix pass (checker) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Fix the review findings in the checker (C1, C2, I3, I4, I7, minors, docs drift) so generated Paradox script is never silently wrong.

**Architecture:** All lowering decisions come from pack data (`packs/hoi4/data/overlay/*.toml`, additive fields documented in contract 2); the checker (`march-sema`) only reads them. Each finding gets a failing test first: unit tests in `crates/march-sema/tests/`, end-to-end tests through the `march` binary in `crates/march-cli/tests/fixpass.rs` (a new file, so the parallel agent's `e2e.rs` edits do not conflict).

**Tech Stack:** Rust workspace, `march` CLI, TOML pack data.

**Spec:** `docs/superpowers/specs/2026-11-30-march-design.md`, contracts `docs/contracts/01`–`04`.

## Global Constraints

- Core crates never name HOI4 (`core_is_game_agnostic.rs`); HOI4 names only in `packs/hoi4` and `march-hoi4`.
- Do not touch `march-build`, `march-check`, `march-hoi4/src/{focus,layout}.rs` (other agent).
- New pack data fields are optional (`#[serde(default)]`), so existing data files keep loading.
- New diagnostic codes are registered in contract 4 §4.
- Finish: `cargo test --workspace`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`.

## Review Focus

- `prev`/`from` (scope type unknown) compared with a typed scope: uses the known side's equality trigger (test in Task 1).
- Comparing scopes in compile-time code that are not game objects (`this` in `comptime`): E0401, not a fold (Task 1).
- `for (s in states where (s.owner == BEL))` in effect code (const list): filter still evaluated from game data (Task 1).
- `fire(X)` on an `extern event` without kind: keeps `country_event` in a Country scope (Task 2).
- Raw call with a `paradox { }` argument containing `${…}` interpolation (Task 3).

---

### Task 1 (C1): scope equality

**Files:** `crates/march-gamepack/src/data.rs` (`ScopeDef.equals_trigger: Option<String>`, `LinkDef.target: Option<String>`, `LinkDef.equals_trigger: Option<String>`), `packs/hoi4/data/overlay/scopes.toml`, `crates/march-sema/src/expr.rs` (`compare` → new `scope_compare`), `crates/march-sema/src/stmt.rs` (const-list `where` in comptime mode), names `root`/`prev`/`from`; contract 2 §4.1/§4.4, contract 1 §10, guide.

- [ ] Tests (RED): `crates/march-sema/tests/scopes_eq.rs` and `fixpass.rs::scope_equality_script`: `this == BEL` → `tag = BEL`; `this != BEL` → `NOT = { tag = BEL }`; `capital.owner == BEL` → `capital_scope = { is_owned_by = BEL }`; `capital == State(6)` → `capital_scope = { state = 6 }`; loop `s.owner == BEL` → `limit = { is_owned_by = BEL }`; state event `owner == BEL && controller != owner` → `is_owned_by = BEL` + `NOT = { is_controlled_by = OWNER }`; `root == from` → `tag = FROM`; `comptime_loop.march` still folds.
- [ ] Implement: fold only for two literal scopes without links; otherwise pick an orientation (chain side, target side) of least cost: the chain side is wrapped in its scope chain, the last link's `equals_trigger` replaces the last scope change, else the scope type's `equals_trigger`; the target side is written as a Paradox target (`THIS`/`PREV.PREV`/`ROOT`/`FROM`/literal, then `.TARGET` per link). No trigger or no target form → E0305. Unknown scope type on one side adopts the other's; both unknown → E0305 with help.
- [ ] Data: Country `equals_trigger = "tag"`, State `equals_trigger = "state"`; links: capital `target = "CAPITAL"`, owner `target = "OWNER"`, `equals_trigger = "is_owned_by"`, controller `target = "CONTROLLER"`, `equals_trigger = "is_controlled_by"` (all in the 1.20 docs; `tag = PREV.OWNER`, `is_controlled_by = OWNER` appear in vanilla).
- [ ] GREEN, commit.

### Task 2 (C2): `fire` picks the event effect

**Files:** `data.rs` (`ParamDef.ref_match: BTreeMap<String, toml::Value>`), `country.toml`/`state.toml` (overloads `country_event`, `news_event`, `state_event`, `unit_leader_event`, all `march_name = "fire"`), `value.rs` (`Value::Ref` gains `attrs: BTreeMap<String,String>`), `ids.rs` precollect (attrs: `scope` = `for` scope type, plus each Bool field's const value), `items.rs` (extern `: Type` → `scope`), `calls.rs` `pack_call` (overload resolution by `ref_match`, first match fitting the scope; none → E0301 listing valid scopes).

- [ ] Tests (RED) `fixpass.rs::fire_picks_event_kind`: `fire(N)` (news) → `news_event = { id = m.2 }`; in `capital.fire(S, delay: 2 days)` → `capital_scope = { state_event = { id = m.3 days = 2 } }`; `fire(S)` in a country scope → E0301; `extern event K = "kr.1": State` fired in a state scope → `state_event`; extern without kind → `country_event`.
- [ ] Implement, GREEN, contract 2 §4.2 + §7, commit.

### Task 3 (I3): raw calls

**Files:** `calls.rs` `pack_call`; `docs/guide/02-language-tour.md`; contract 2 §3.

- [ ] Tests (RED) in `crates/march-sema/tests/effects.rs` with a pack whose effect has one `raw` `value` param: `addTimedIdea(idea: X, days: 30)` → `add_timed_idea = { idea = X days = 30 }`; `addTimedIdea(X)` → `add_timed_idea = X`; `addTimedIdea(paradox { idea = X days = 30 })` → block; undeclared `GER_character_token_air_chief` passes as ident; one diagnostic only for a wrong call.
- [ ] Implement: for an all-`raw` call, args are not bound to params: one positional → `value`; named → block entries (identifiers → game names, other values via `arg_of`); a raw block argument → its text as the block. Unknown-name lookups for bare identifiers in raw args are skipped. `pack_call` never returns `None` once a def exists (no second "unknown function").
- [ ] Guide text matches; GREEN; commit.

### Task 4 (I4): instantiation recursion and comptime budget

**Files:** `class.rs`, `checker.rs` (instance stack, step counter), `calls.rs`/`stmt.rs` (count steps), `codes.rs` (`E0506` class instantiation cycle; budget overrun reuses E0404 with "compile-time work limit"); contract 1 §6/§9.1, contract 4.

- [ ] Tests (RED) `crates/march-sema/tests/classes.rs`: `class A(n: Int) { B(n) }` + `class B(n: Int) { A(n) }` in a focusTree → E0506 quickly; `class C(n: Int) { C(n) }` → E0506; string doubling ×40 in comptime → E0404 (test runs under a timeout thread).
- [ ] Implement: stack of class items being pasted; re-entering a class already on the stack (same class, any args) → E0506 naming the chain. Step budget 1,000,000 evaluation steps and strings limited to 1 MiB → E0404.
- [ ] GREEN, commit.

### Task 5 (I7): `==`/`!=` on numeric properties

**Files:** `expr.rs` `compare_trigger`.

- [ ] Tests (RED) `fixpass.rs`: `stability == 30%` → `NOT = { has_stability < 0.3 } NOT = { has_stability > 0.3 }` (an `AND`), `!=` → `OR = { has_stability < 0.3 has_stability > 0.3 }`.
- [ ] Implement as `And([Not(Compare <), Not(Compare >)])` / `Or([Compare <, Compare >])` in the property's scope chain; contract 2 §4.3 table; commit.

### Task 6: minors

**Files:** `decl.rs` (refs clauses), `calls.rs` (`builtin_mod`), `lib.rs` (`Variant.known_mods: Option<Vec<String>>`), `march-driver/src/lib.rs` (fill it), `types.rs` (`Percent * Percent`), `expr.rs` (error help).

- [ ] Tests (RED), one per item, in `crates/march-sema/tests/decls.rs` / `values.rs`: `excludes (A && C)` → E0302 explaining mutual exclusion; `mod("typo")` with known mods → E0405? no: new **E0407** "unknown `[mods]` key" listing keys; `requires (!A)` → exactly one error E0302; `5% * 5%` → E0303; `requires (OtherTree.Focus)` (focus of another tree) → E0607-style error **E0610**; `add_political_power(5)` → help "did you mean `addPoliticalPower`?"; `AND` → help "use `&&`".
- [ ] Implement, register codes, GREEN, commit.

### Task 7: docs drift

- [ ] Guide 02 (`stability >= 50%` → `NOT = { has_stability < 0.5 }`), contract 2 §4.3 example (`trigger = "has_stability"`), `class_branch.march` comments (check `history/states/6-*.txt`, `7-*.txt` and `STATE_6`/`STATE_7` loc). Commit.

### Task 8: verification

- [ ] `cargo test --workspace`, clippy, fmt; final commit.
