# MARCH Integration Prep (build + CLI wiring) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Wire the HOI4 pack's generated data, game version, assets and translation CSVs into `march-build` and the `march` CLI, game-agnostically.

**Architecture:** New optional capabilities go on the `GamePack` trait as default methods (so other tracks' fake packs keep compiling) and are implemented by `Hoi4Pack`. `march-build` uses only those trait methods; `crates/march-cli/src/packs.rs` stays the only non-pack file naming the game. `PackRegistration`'s shape is unchanged (march-check also edits it); `Compiler` gains a defaulted method, `CompileResult` one field.

**Tech Stack:** Rust 2024 workspace, clap 4, march-assets (image/ddsfile/csv), tempfile tests.

**Spec:** `docs/superpowers/specs/2026-11-30-march-design.md` §7.2, §7.3, §8, §10; contracts 2–4.

## Global Constraints

- No `src/` file outside `march-hoi4` mentions `hoi4`, except `crates/march-cli/src/packs.rs` (`core_is_game_agnostic.rs`).
- Generated data is never committed or shipped; tests use hand-written docs fixtures, never copies of game files.
- New `GamePack` methods have default bodies; `PackRegistration` fields unchanged.
- Diagnostic codes registered in contract 4 §4 in the same change. New: W0902 (installed game version does not match `mod.toml` `game_version`).
- Nothing is written when any error exists (E0908 rules apply to asset and translation outputs too).
- Commits end with `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`.
- Finish: `cargo test --workspace`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`.

## Review Focus

- Real HOI4 install present on the dev machine: CLI tests must not depend on it — every CLI test that cares passes `--game-dir`/`MARCH_GAME_DIR` to a fake install or a non-install folder.
- `rawVersion` like `1.20.0.0` vs `game_version = "1.20.*"` must match; `"1.*"` matches; `"1.16.*"` warns. Test in Task 3.
- Asset file name collisions / non-PNG files produce diagnostics pointing at the asset file (rendered with its path), not at `mod.toml`. Test in Task 4.
- A malformed `loc/translations.csv` stops the build (E1005) instead of silently dropping translations. Test in Task 5.
- `march pack sync` with no install found is a clear error naming `--game-dir`. Test in Task 2.

---

### Task 1: GamePack capabilities + HOI4 implementation

**Files:**
- Modify: `crates/march-gamepack/src/lib.rs`, `crates/march-gamepack/Cargo.toml` (add `march-assets`; no cycle: assets depends on diagnostics/pdx/project only)
- Modify: `crates/march-hoi4/src/{lib.rs,docs.rs,manifest.rs}`, new `crates/march-hoi4/src/assets.rs`, `packs/hoi4/pack.toml` (`default_game_version = "1.20.*"`)
- Test: `crates/march-hoi4/tests/pack.rs`, `crates/march-hoi4/tests/docs.rs`

**Interfaces (Produces):**
```rust
// march-gamepack
pub trait GeneratedLayer: Send + Sync {
    fn cached_path(&self, install: &Path, cache: &Path) -> Result<PathBuf, PackError>;
    fn sync(&self, install: &Path, cache: &Path) -> Result<PathBuf, PackError>;
    fn load_with(&self, generated: &Path) -> Result<Box<dyn GamePack>, PackError>;
}
// on GamePack, all defaulted:
fn generated_layer(&self) -> Option<&dyn GeneratedLayer> { None }
fn installed_version(&self, install: &Path) -> Option<String> { None }
fn new_game_version(&self, installed: Option<&str>) -> Option<String> { None }
fn steam_app_id(&self) -> Option<u64> { None }
fn asset_spec(&self) -> Option<march_assets::AssetSpec> { None }
```
HOI4: `installed_version` = `rawVersion`; `new_game_version(Some("1.20.0.0"))` = `"1.20.*"` (first two dot parts + `.*`), `None` → `pack.toml` `default_game_version`; `steam_app_id` from manifest; `cached_path` = `<cache>/<sanitised version>/generated.toml` (shared with `sync_with`); `load_with` = `Hoi4Pack::load(root, Some(path))`; `asset_spec` with the track F values (icons Bgra8, groups `""`/`focus`/`ideas`, focus shine extra, flags 82×52 / 41×26 / 10×7, BottomLeft, 0.02).

- [ ] Tests: `generated_layer_round_trip` (fake install dir with `launcher-settings.json` `{"rawVersion":"1.20.0.0"}` + hand-written docs → `cached_path` ends `1.20.0.0/generated.toml`, `sync` writes it, `load_with` pack has the doc effect); `new_game_version_from_install_and_fallback`; `steam_app_id_is_394360`; `asset_spec_values` (group dirs, sprite names, flag sizes; focus shine sprite has `effectFile`, two `animation` blocks, `legacy_lazy_load = no`).
- [ ] Run, fail, implement, pass, commit.

### Task 2: Session uses the generated layer; `march pack sync`

**Files:** `crates/march-build/src/session.rs`, new `crates/march-build/src/pack.rs`, `crates/march-build/src/mods.rs` (`ModSearch.app_id`), `crates/march-cli/src/main.rs`; tests `crates/march-build/tests/session.rs`, `crates/march-cli/tests/cli.rs`.

**Interfaces:**
- `march_build::pack::pack_cache_dir(cache: Option<&Path>, id: &str) -> PathBuf` = `<cache or deps::default_cache_dir()>/packs/<id>`.
- `march_build::pack::sync(registration: &PackRegistration, game_dir: Option<&Path>, cache: Option<&Path>) -> Result<SyncReport, BuildError>`; `SyncReport { install: PathBuf, version: Option<String>, path: PathBuf }`. Errors: no generated layer → `Invalid("game pack `x` has no generated data")`; no install → `Invalid("… not found; pass --game-dir <folder>")`.
- `Session.notes: Vec<String>` — one-line notes the CLI prints as `note: …`. `Session::open`: overlay pack → install (opt or detect) → if layer and cached file exists, `load_with`; else note `generated data for the installed game (version X) is not cached; run `march pack sync` for full effect and trigger checking`.
- `ModSearch { app_id: Option<u64> }`: when set, only `<content>/<app_id>/<workshop id>` is searched.
- CLI: `march pack sync [--game <id>] [--game-dir DIR]` (game default: project's `mod.game`, else first pack); `--game-dir` env `MARCH_GAME_DIR` on build args and `new`.
- [ ] Tests: session test with a fake pack whose layer records `load_with`; CLI `pack_sync_writes_generated_and_build_uses_it` (fake install fixture; after sync, build no longer prints the note); `pack_sync_without_install_is_an_error`. Commit.

### Task 3: Game version warning and `march new` version; reload hint

**Files:** `crates/march-build/src/{session.rs,codes.rs,new.rs}`, new `crates/march-build/src/version.rs`, `crates/march-cli/src/{main.rs,packs.rs}`, contract 4.

**Interfaces:** `version::matches(pattern: &str, installed: &str) -> bool` (dot parts compared; `*` matches the rest; leading `v` ignored; pattern shorter without `*` = prefix match). `codes::GAME_VERSION_MISMATCH = "W0902"` at the `game_version` key. `march_build::new::default_game_version(registration, game_dir: Option<&Path>) -> String`: pack's `new_game_version(installed)` else `registration.game_version`. HOI4 reload hint: `gfx/` → `reload_textures` (alias `rt`); `interface/` → `reloadinterface`; `common/technologies/` → `reloadtechnologies`; `history/units/` → `reloadoob <TAG>`; other `.txt`/localisation → restart note (1.20 console docs list no file/localisation reload command).
- [ ] Tests: `version::matches` table; session W0902 for `1.16.*` vs fake `1.20.0.0`, none for `1.20.*`; CLI `new --game-dir <fake>` writes `game_version = "1.20.*"`; reload hint unit tests in packs.rs. Commit.

### Task 4: Assets in the build

**Files:** `crates/march-build/src/{build.rs,project.rs,compiler.rs}`, new `crates/march-build/src/assets.rs`, `crates/march-build/Cargo.toml` (+ march-assets, march-pdx); tests `crates/march-build/tests/assets.rs`.

**Interfaces:**
- `Project::load` registers every file below `icons/`, `flags/` (empty text) and `loc/translations.csv` (text) in `sources` with `Origin::Manifest`; `SourceDb::find_path(&Path) -> Option<FileId>`.
- `assets::build_assets(project, pack) -> (BuiltAssets, Vec<GeneratedFile>, Vec<Diagnostic>)`; `BuiltAssets { icons: Vec<IconSprite>, flags: Vec<String> }`.
- `Compiler::compile_with_assets(&self, project, variant, pack, assets: &BuiltAssets) -> CompileResult` defaulting to `compile` (seam for checker/lints); `BuildReport.assets: BuiltAssets`.
- Asset outputs join the compiler's files before the E0908 checks.
- [ ] Tests: `icons_and_flags_are_built` (fake pack with spec → `.dds`, `.gfx`, `.tga` in tree), `asset_diagnostics_point_at_the_file`, duplicate output with compiler → E0908. Commit.

### Task 5: Translations in the build + `march loc`

**Files:** `crates/march-project/src/manifest.rs` (`[localisation] languages`), `crates/march-build/src/{build.rs,compiler.rs}`, new `crates/march-build/src/loc.rs`, `crates/march-cli/src/main.rs`; tests `crates/march-build/tests/loc.rs`, `crates/march-cli/tests/cli.rs`, `crates/march-project` tests.

**Interfaces:**
- `Manifest.localisation: Localisation { languages: Vec<String> }` (`#[serde(default)]`).
- `CompileResult.loc: Option<LocFile>` — default-language source (seam: the real compiler fills it); `BuildReport.loc`.
- Build: if `result.loc` and `loc/translations.csv` exist → `to_loc_files(.., Fallback::Source)` → `pack.output_path(Localisation{language})` with `write_loc` bytes. CSV errors stop the build.
- `loc::TRANSLATIONS = "loc/translations.csv"`; `loc::export(project, source: &LocFile, out: &Path) -> Result<LocOutcome, BuildError>`, `loc::import(project, incoming: &Path) -> …`, `loc::report(project, source) -> …`; `LocOutcome { sources: SourceDb, diagnostics, summary: Vec<String> }`.
- CLI: `march loc export [-o FILE] [--source YML]`, `march loc import <CSV>`, `march loc report [--source YML]`; without `--source` the default-language text comes from compiling (check mode).
- [ ] Tests: build writes `common/widgets.txt`-style translated files with the fake compiler; malformed CSV is E1005; CLI round trip export → edit french cell → import → report shows french complete. Commit.

### Task 6: Contracts

- [ ] Contract 2 §6/§7: new trait methods, HOI4 values, `default_game_version`, pack sync CLI. Contract 3: `[localisation]`, `loc/translations.csv`, asset outputs, notes. Contract 4: W0902, compile seam (`compile_with_assets`, `CompileResult.loc`), dependency graph (gamepack → assets). Commit; run full verification.
