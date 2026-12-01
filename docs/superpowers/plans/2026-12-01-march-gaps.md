# MARCH Known Gaps Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Close five known gaps: non-zero `extend var` defaults, reading another
scope's `extend var` in arithmetic, `trigger_for` on state events, extern news
events, and DXT-compressed icon textures.

**Architecture:** Core stays game-agnostic: game names come from pack data
(`[[scope]] every_effect`, `ref_match`, `[[enum]]`, `pack.toml [startup]`) or
`GamePack` capabilities (`startup_effects`, `asset_spec`). The checker passes
`extend` variables to code generation, which writes the start-of-game
initialiser into the file the pack names.

**Tech Stack:** Rust 2024 workspace; `texpresso` 2 (BC1/BC3 encoder, MIT),
`bcdec_rs` 0.2 (independent decoder, dev-dependency, MIT).

**Spec:** task brief (agent prompt, 2026-12-01) + contracts 1–4.

## Global Constraints

- Every generated form verified against the installed HOI4 1.20 files and `documentation/*.md`; no game files copied.
- No HOI4 names in core crates (`march-sema`, `march-codegen`, `march-ir`, `march-gamepack`, `march-assets`); `core_is_game_agnostic` test stays green.
- TDD: failing test first for each gap. Commit messages end with `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`.
- Contracts 1/2/4, guide (02 tour, 05 troubleshooting) and CHANGELOG updated with each gap.

## Review Focus

- A non-zero default on a scope the pack cannot iterate (HOI4 `Character`): still E0311, message names why.
- `BEL.readiness` used as an effect parameter (not a variable effect): copied into a temporary first.
- `capital.someStateVar * 2` (scope reached through a link): copied inside the linked scope.
- `extern event X: news` fired in a State scope: E0301, not a silent `state_event`.
- Icons whose sides are not multiples of 4 (vanilla has 45×45 DXT5): padded blocks decode to the original pixels' region.

---

### Task 1: `extend var` defaults at game start (gap 1)

**Files:** `crates/march-gamepack/src/{lib.rs,data.rs}`, `crates/march-ir/src/ir.rs`,
`crates/march-sema/src/{items.rs,lib.rs}`, `crates/march-codegen/src/{lib.rs,assemble.rs}`,
`crates/march-check/src/program.rs`, `crates/march-hoi4/src/{lib.rs,manifest.rs}`,
`packs/hoi4/{pack.toml,data/overlay/scopes.toml}`.

**Interfaces:**
- `march_gamepack::StartupEffects { path: String, blocks: Vec<String> }`; `GamePack::startup_effects(&self, mod_id: &str) -> Option<StartupEffects>` (default `None`). HOI4 from `pack.toml [startup] path = "common/on_actions/{mod_id}_on_actions.txt" blocks = ["on_actions", "on_startup", "effect"]`.
- `ScopeDef::every_effect: Option<String>` (HOI4 Country `every_country`, State `every_state`; Character none: `every_character` is country-scoped).
- `IrVar::needs_init(&self) -> bool` (default not zero/`no`).
- `CodegenInput::vars: Vec<IrVar>`, filled by `CheckOutput::codegen_input`.

- [ ] Tests: sema `extend_var_default_initialised_or_e0311` (Country `10%`, `5`, `true` OK; Character `5` E0311; fake pack without startup → E0311); codegen e2e in `march-hoi4/tests/codegen_e2e.rs` asserting `on_actions = { on_startup = { effect = { every_country = { set_variable = { m__readiness = 0.1 } } } } }` in `common/on_actions/m_on_actions.txt`; no file when every default is zero; march-check: no W1103 for a var only read but with a default.
- [ ] Implement; vars grouped per scope type in declaration order; Bool `true` written as the checker writes Bool assignments.
- [ ] Docs: contract 1 §9.2, contract 2 §4.1/§6/§7, contract 4 E0311 row, tour `extend`, troubleshooting E0311, CHANGELOG. Limits: new games only (on_startup does not run when a save is loaded), countries/states that appear later start at 0.

### Task 2: another scope's `extend var` in arithmetic (gap 2)

**Files:** `crates/march-ir/src/ir.rs` (`IrArg::ScopedVar { name, scope: IrScopeRef }`), `crates/march-codegen/src/lower.rs` (written `<scope keys>.name`, vanilla `RAJ.RAJ_agrarian_society_mobilization_speed`), `crates/march-sema/src/{gamevalue.rs,expr.rs}`, `crates/march-check/src/program.rs` (records a read).

- [ ] Tests in `march-sema/tests/game_values.rs`: `readiness += BEL.readiness * 2` → `set_variable = { global.m__tmp_1 = BEL.m__readiness } multiply_variable = { global.m__tmp_1 = 2 } add_to_variable = { m__readiness = var:global.m__tmp_1 }`; `warSupport += BEL.readiness` copies into a temporary; `ROOT`/`PREV` forms; condition `readiness > BEL.readiness` → `check_variable = { m__readiness > BEL.m__readiness }`; link scope copies in scope.
- [ ] Implement in `var_value` (plain base → `ScopedVar`; links/deep PREV → copy in scope) and `arg_of` (copy, no E0309).
- [ ] Docs: contract 1 §5.3, contract 4 E0309 row, troubleshooting E0309, CHANGELOG.

### Task 3: `fire(StateEvent, triggerFor: …)` (gap 3)

**Files:** `packs/hoi4/data/overlay/{country.toml,scopes.toml}`, `crates/march-hoi4/tests/overlay.rs` if it lists params.

- [ ] Test (sema with HOI4 pack): `capital.fire(S, triggerFor: Controller)` → `state_event = { id = m.2 trigger_for = controller }` (vanilla `events/USA.txt` `state_event = { id = usa.61 trigger_for = controller }`).
- [ ] `[[enum]] EventRecipient = Controller/Owner/Occupied/From/Prev/Root` → `controller owner occupied from prev root` (effects_documentation `state_event`); optional param `trigger_for` (`march_name = "triggerFor"`).
- [ ] Docs: contract 2 §7, tour events, CHANGELOG.

### Task 4: `extern event X = "…": news` (gap 4)

**Files:** `crates/march-sema/src/items.rs`, `packs/hoi4/data/overlay/country.toml` (`news = "no"` on `state_event`/`unit_leader_event` ref_match).

- [ ] Tests: `extern event N = "news.5": news` + `fire(N)` in Country → `news_event = { id = news.5 }`; in a State scope → E0301; `: Bogus` (neither scope type nor Bool field) → E0201 once.
- [ ] Implement: a name after `:` that is no scope type but a `Bool` field of the construct `defines`-ing the kind sets that attr `yes`.
- [ ] Docs: contract 1 §9.3, contract 2 §4.2, tour `extern`, CHANGELOG.

### Task 5: DXT1/DXT5 icon textures (gap 5)

**Files:** `crates/march-assets/{Cargo.toml,src/dds.rs}`, `crates/march-hoi4/src/assets.rs`, workspace `Cargo.toml`.

**Interfaces:** `DdsFormat::{Bgra8, Dxt1, Dxt5, DxtAuto}`; `DxtAuto` = DXT1 when every pixel is opaque, else DXT5.

- [ ] Tests: header (`DXT1`/`DXT5` FourCC, flags incl. LINEARSIZE, linear size = blocks × 8/16, like vanilla `gfx/interface/naval_deploy_button.dds`), size for 45×45, `bcdec_rs` decode within tolerance of the source (alpha exact for 0/255), auto picks DXT1 for opaque.
- [ ] HOI4 `asset_spec` icons → `DxtAuto` (vanilla loads DXT1/DXT5 interface textures, 25 DXT5 + 26 DXT1 in `gfx/interface`, incl. 45×45).
- [ ] Docs: contract 2 §7 assets table, contract 3 §1a if it names the format, CHANGELOG.

### Task 6: Finish

- [ ] `git merge main`; `cargo test --workspace`; `cargo clippy --all-targets -- -D warnings`; `cargo fmt --check`; ignored real-install tests in `march-hoi4` (`overlay.rs`, `codegen_e2e.rs`).
