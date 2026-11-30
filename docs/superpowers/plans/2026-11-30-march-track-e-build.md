# MARCH Track E — Build Tool + CLI Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** `march new/build/check/install/watch/fmt/lsp` working end to end with the
compile stage injected (parser/checker/codegen come from other tracks).

**Architecture:** New game-agnostic crate `crates/march-build` holds project
loading, dependency resolution, the `Compiler` trait, the build/install
pipeline and terminal diagnostics rendering. `crates/march-cli` is a thin clap
front end; the only place that names the game pack crate is
`crates/march-cli/src/packs.rs` (`packs()` registry), which the
game-agnostic test allow-lists.

**Tech Stack:** Rust 2024, clap, toml/serde, semver, `sha2` (checksums),
`notify` (watch), `tempfile` + `insta` (tests), `git` CLI (shelled out).

**Spec:** `docs/superpowers/specs/2026-11-30-march-design.md` §8, §15;
contracts `docs/contracts/03-project-files.md` (normative), `04-core-interfaces.md`,
`02-game-pack.md` §6.

## Global Constraints

- `crates/march-build/src/**` never contains the string `hoi4` (any case).
- Output layout (contract 3 §6): `target/<variant>/<mod_id>/…`,
  `target/<variant>/<mod_id>.marchmap.json`, descriptor files from
  `GamePack::descriptor` relative to `target/<variant>/`.
- Nothing is written to disk if any diagnostic has `Severity::Error`.
- Codes: project/build use `E09xx`/`W09xx`, registered in contract 4 §4 table.
- Install never deletes anything outside `<mod_dir>/<mod_id>` and
  `<mod_dir>/<mod_id>.mod` (plus its own temp names `<mod_id>.march-new`,
  `<mod_id>.march-old`, `<mod_id>.mod.march-new`).
- Library prefix compat key: major for ≥1.0, `0.<minor>` below 1.0 (`NameOrigin::library`).
- `march.lock` source: `git+<url>#<commit>` or `path+<relative path>`; checksum = sha256 hex of the library's files.

## Decisions (contract gaps)

- **Library manifest:** a library folder has `march-lib.toml`:
  `[library] version = "1.4.1"` and optional `[libraries]` (same schema as
  `mod.toml`). Sources in `src/`. For git `version` requirements the tag
  (`v1.4.1` or `1.4.1`) selects the version; `march-lib.toml` must agree (E0904).
- **Effective mods of a build:** `[mods]` keys named in no variant are always
  included; variant/`--with` keys are added. `Variant.mods` holds the effective
  list; `descriptor()` gets a manifest clone filtered to it.
- **`--debug`** builds into the same `target/<variant>/` (output is fully
  synchronised every build).
- **Multiple `--with`**: ad-hoc variant name is the keys joined by `+`;
  `--with` and `--variant` are mutually exclusive.
- Diagnostics without a natural source location point at `mod.toml` (FileId 0
  is always `mod.toml` in the `SourceDb`).

## Codes

E0901 invalid mod.toml / project file · E0902 unknown game pack · E0903 unknown
variant or `--with` mod · E0904 library could not be resolved · E0905 library
version conflict · E0906 compiler not available yet · E0907 locked checksum
mismatch · E0908 invalid or duplicate output path · W0901 `[mods]` dependency
not installed.

## Review Focus

1. Project path / mod dir with spaces (`Paradox Interactive/…`) → install works, `.mod` written next to folder (install test uses `mod dir/` with a space).
2. Re-running `build` after removing a source output → stale file deleted, unrelated `target/` content untouched (build test).
3. Generated path with `..` or absolute → E0908, nothing written (build test).
4. Existing `<mod_dir>/<mod_id>` from a previous install plus a sibling mod → replaced; sibling untouched (install test).
5. Lockfile present and still satisfying → locked commit reused, no upgrade to newer tag (git test).

---

### Task 1: Crate skeleton, codes, SourceDb, diagnostics rendering

**Files:** Create `crates/march-build/{Cargo.toml,src/lib.rs,src/codes.rs,src/source.rs,src/render.rs}`, `tests/render.rs`; modify root `Cargo.toml`.

**Produces:** `SourceDb { files: Vec<SourceFile> }`, `SourceFile { id: FileId, display: String, path: PathBuf, text: String, origin: Origin }`, `Origin::{Manifest, Own, Library { name, version }}`, `SourceDb::add(display, path, text, origin) -> FileId`, `SourceDb::get(FileId)`; `render::render(diag, &SourceDb, color: bool) -> String`, `render_all`.

- [ ] Failing insta snapshot test: error with primary label + secondary label + help, tab in line; render without colour:
  `error[E0302]: type mismatch` / `  --> src/main.march:2:5` / gutter `|`, `^^^` under primary, `-` under secondary, `= help: …`.
- [ ] Implement; ANSI colours only when `color`. Pass; commit.

### Task 2: Variants, project loading, `march new`

**Files:** `src/variant.rs`, `src/project.rs`, `src/new.rs`, `tests/new.rs`, `tests/variant.rs`.

**Produces:** `Variant { name: String, mods: Vec<String>, debug: bool }`, `VariantSpec::{Default, Named(String), With(Vec<String>)}`, `resolve_variant(&Manifest, &VariantSpec, debug, &SourceDb) -> Result<Variant, Diagnostic>`; `Project { root, manifest, sources: SourceDb, ids: IdRegistry, libraries: Vec<ResolvedLibrary>, mods: Vec<ModStatus>, game_install: Option<PathBuf> }`; `new_project(&NewOptions) -> Result<PathBuf, BuildError>` with `NewOptions { path, id: Option<String>, game, game_version, main_template }`; `derive_mod_id(&str) -> String`.

- [ ] Tests: `new` creates mod.toml (Manifest::parse ok, id derived from `"My Mod-2"` = `my_mod_2`), `src/main.march`, `icons/`, `.gitignore` containing `target/`; refuses non-empty dir; invalid `--id` rejected. Variants: default, named, `--with a --with b` → name `a+b`, unknown → E0903; unconditional mods included.
- [ ] Implement; pass; commit.

### Task 3: Compiler trait + build pipeline

**Files:** `src/compiler.rs`, `src/build.rs`, `tests/build.rs`.

**Produces:**
```rust
pub trait Compiler { fn compile(&self, project: &Project, variant: &Variant, pack: &dyn GamePack) -> CompileResult; }
pub struct CompileResult { pub files: Vec<GeneratedFile>, pub source_map: SourceMap, pub diagnostics: Vec<Diagnostic>, pub ids: Option<IdRegistry> }
pub struct GeneratedFile { pub path: String /* relative to mod folder, '/' */, pub bytes: Vec<u8> }
pub struct PlaceholderCompiler; // E0906
pub fn build(project: &Project, variant: &Variant, pack: &dyn GamePack, compiler: &dyn Compiler, write: bool) -> BuildReport
pub struct BuildReport { pub diagnostics: Vec<Diagnostic>, pub out_dir: PathBuf, pub changed: Vec<String>, pub written: bool }
```
- [ ] Tests with fake compiler + fake pack (neutral names): tree + descriptor + marchmap written; ids file updated; stale file removed; error → nothing written; `..` path → E0908; two variants → two dirs.
- [ ] Implement (write only changed files, delete stale under `<mod_id>/`, prune empty dirs); pass; commit.

### Task 4: Libraries — manifest, checksum, path + git resolution, lockfile, unification

**Files:** `src/deps/{mod.rs,library.rs,checksum.rs,git.rs,resolve.rs}`, `tests/deps_path.rs`, `tests/deps_git.rs`, `tests/lock.rs`.

**Produces:** `ResolvedLibrary { name, version: semver::Version, root: PathBuf, source: String, checksum: String }`; `resolve_libraries(root, &Manifest, &Lockfile, &ResolveOptions, &SourceDb) -> Result<(Vec<ResolvedLibrary>, Lockfile), Vec<Diagnostic>>`; `ResolveOptions { cache_dir: PathBuf }`; `compat_key(&Version) -> String`.

Unification: requirements grouped per (name, compat class of the best candidate); highest tag satisfying all requirements of the class; locked version preferred if it still satisfies; transitive `[libraries]` from `march-lib.toml` until fixpoint. Different sources for the same (name, class) → E0905.
- [ ] Tests: lockfile round-trip; path lib resolved with source `path+../lib`, checksum stable/changes on edit; git repo with tags v1.0.0, v1.2.0, v2.0.0: `version="1"` → 1.2.0; two reqs `1.0` + transitive `1.2` → one 1.2.0; `1` + `2` coexist; rev pin; lock reused when newer tag appears; conflict `=1.0.0` + `1.2` → E0905. Skip git tests if `git` missing.
- [ ] Implement; pass; commit.

### Task 5: `[mods]` check, install, fmt/lsp stubs, watch filter

**Files:** `src/mods.rs`, `src/install.rs`, `src/tools.rs`, `src/watch.rs`, `tests/install.rs`, `tests/mods.rs`.

**Produces:** `check_mods(root, &Manifest, &ModSearch, &SourceDb) -> (Vec<ModStatus>, Vec<Diagnostic>)` (W0901); `install(project, variant, pack, mod_dir) -> Result<PathBuf, BuildError>`; `Formatter` trait + `run_fmt`; `watch::is_relevant(root, path) -> bool`, `watch::run(...)`.
- [ ] Tests: install into temp dir with a space touches only own paths, replaces previous install, keeps sibling; missing workshop mod → W0901, present path mod → no warning; watch filter ignores `target/`.
- [ ] Implement; pass; commit.

### Task 6: CLI wiring

**Files:** `crates/march-cli/src/{main.rs,packs.rs,commands.rs}`, `crates/march-cli/Cargo.toml`, `crates/march-cli/tests/{cli.rs,core_is_game_agnostic.rs}`.

- [ ] Tests: `march new x` then `march build` in it exits non-zero with `E0906` in stderr and writes no `target/`; `march fmt` / `march lsp` print "not available yet".
- [ ] Implement subcommands `new build check install watch fmt lsp` with `--variant`, `--with`, `--debug`, `--mod-dir`, `--game-dir`; allow-list `src/packs.rs` in the agnostic test; register codes in contract 4; commit.
- [ ] `cargo test --workspace`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check` green.
