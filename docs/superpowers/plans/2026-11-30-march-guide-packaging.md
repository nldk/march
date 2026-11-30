# User Guide and Packaging Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A beginner-friendly user guide (`docs/guide/`), a top-level README and CHANGELOG, and a `march` binary that works after `cargo install --path crates/march-cli` without the source tree.

**Architecture:** The guide is Markdown, checked by a test that parses every ```` ```march ```` block with `march_syntax::parse`. Packaging embeds `packs/<id>/{pack.toml,checks.toml,data/**,lib/**}` into the `march` binary with a dependency-free `build.rs`; when `locate_pack_dir` finds nothing, the embedded copy is extracted once into a content-addressed cache folder and loaded with `Hoi4Pack::from_dir` (packs need a real `lib_dir()` path, so extraction beats an in-memory constructor; `march-hoi4` stays unchanged).

**Tech Stack:** Rust 2024, cargo build scripts, Markdown.

**Spec:** `docs/superpowers/specs/2026-11-30-march-design.md`, contracts `docs/contracts/01–04`.

## Global Constraints

- Only `crates/march-cli` changes in Rust (plus new docs); no code of march-sema / `march test` is touched.
- Game-agnostic rule: no `src/` file outside `march-hoi4` names `hoi4` except `crates/march-cli/src/packs.rs` (`tests/core_is_game_agnostic.rs`).
- Pack search order stays: `$MARCH_PACKS_DIR/<id>`, `<exe dir>/packs/<id>`, `<exe dir>/../share/march/packs/<id>`; the embedded copy is the last fallback.
- No new crates.io dependencies (build offline).
- Guide: friendly, concrete, no marketing; one short note at the top of the guide that end-to-end builds arrive with the type checker (`march build` currently reports E0906).
- CLI reference generated from the real `--help` output.
- `cargo test --workspace`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check` green.

## Review Focus

- Two `march` processes extracting the embedded pack at once: both must end with a complete pack (write to a temp folder, then rename; losing the rename race is fine). Test: `extract_twice_reuses_folder`.
- Cache folder not writable: fall back to the system temp folder rather than failing. Covered by the `extract_to(base)` API taking the base folder; `load` tries cache then temp.
- A stale extraction from an older `march` must never be used: folder name includes a hash of the embedded contents. Test: `folder_name_depends_on_contents`.
- Guide snippets that are meant to be wrong (unit mismatch, missing `;`) must be marked ```` ```march-invalid ```` so the test skips them; a typo'd fence language (```` ```marhc ````) would silently skip a snippet — the test also fails on any fence language starting with `mar` other than `march`/`march-invalid`.
- Docs drifting from `--help`: the CLI reference test checks every subcommand name and every long flag in `--help` output appears in `03-cli-reference.md`.

---

### Task 1: Embedded game packs

**Files:**
- Create: `crates/march-cli/build.rs`, `crates/march-cli/src/embedded.rs`
- Modify: `crates/march-cli/src/packs.rs` (`load_hoi4`), `crates/march-cli/src/main.rs` (`mod embedded;`)
- Test: unit tests in `embedded.rs`; `packs.rs` test `embedded_pack_matches_bundled`

**Interfaces:**
- Produces: `embedded::files(id: &str) -> Vec<(&'static str, &'static [u8])>` (paths relative to the pack root, `/`-separated); `embedded::extract_to(id: &str, base: &Path) -> io::Result<PathBuf>` returning `<base>/bundled-packs/<id>-<hash16>`; `embedded::extract(id) -> Option<PathBuf>` (base = `march_build::deps::default_cache_dir()`, then `std::env::temp_dir()/march`).
- `build.rs` writes `$OUT_DIR/embedded_packs.rs` with `static EMBEDDED: &[(&str, &str, &[u8])] = &[(pack_id, rel_path, include_bytes!(abs))…]` for every pack folder under `../../packs` (files: `pack.toml`, `checks.toml`, everything below `data/` and `lib/`, sorted), and `cargo:rerun-if-changed=../../packs`.

- [x] Step 1: tests in `embedded.rs`: `hoi4_pack_is_embedded` (files contain `pack.toml`, `checks.toml`, `lib/event.march`, `data/overlay/country.toml`, bytes equal to the source files), `extract_writes_every_file`, `extract_twice_reuses_folder`, `folder_name_depends_on_contents` (hash helper differs for different inputs); in `packs.rs`: `embedded_pack_matches_bundled` (extract to a tempdir, `Hoi4Pack::from_dir`, effects/triggers/properties/scopes equal `Hoi4Pack::bundled()`, same lib file contents).
- [x] Step 2: run `cargo test -p march-cli embedded` → fails (module missing).
- [x] Step 3: implement build.rs + embedded.rs (FNV-1a 64 over path+bytes for the hash; extract into `<target>.tmp-<pid>-<nanos>`, rename, ignore rename error if target exists); `load_hoi4`: `locate_pack_dir` → `embedded::extract` → `Hoi4Pack::bundled()` last.
- [x] Step 4: tests pass; `cargo install --path crates/march-cli --root <scratch>` then run `<scratch>/bin/march new x && march check` from another folder with `MARCH_CACHE_DIR` set: reaches E0906 (compiler), not a pack error.
- [x] Step 5: commit.

### Task 2: Guide snippet test + guide

**Files:**
- Create: `crates/march-cli/tests/guide.rs`, `docs/guide/01-getting-started.md` … `06-how-it-works.md`, `README.md`, `CHANGELOG.md`

- [x] Step 1: `guide.rs`: `guide_march_snippets_parse` (every ```` ```march ```` block in `docs/guide/*.md` and `README.md` parses with zero diagnostics; fails on unknown `mar*` fence languages; asserts at least 20 snippets); `cli_reference_covers_help` (runs the built binary's `--help` for each subcommand; every subcommand and `--long` flag appears in `03-cli-reference.md`).
- [x] Step 2: run → fails (no guide).
- [x] Step 3: write the guide files, README (overview + quick start + install), CHANGELOG 0.1.0 (unreleased).
- [x] Step 4: tests pass.
- [x] Step 5: commit.

### Task 3: Verify

- [x] `cargo test --workspace`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`; commit fixes.
