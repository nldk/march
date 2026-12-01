# Cross-platform (Windows, macOS) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** the whole workspace (CLI, language server, Studio) compiles for
Windows and macOS, and the platform-specific logic (user folders, Steam,
launching the game, paths) is right there and unit-tested on Linux.

**Architecture:** every platform decision is a pure function that takes its
inputs (OS, home, Documents known folder, environment, registry value) and
is tested on Linux for all three OSes; a thin `current()` wrapper gathers the
real inputs (`dirs` known folders, `windows-registry` on Windows only).
`scripts/cross-check.sh` runs `cargo check` for the four non-Linux targets.

**Tech Stack:** Rust 1.99 (rustup targets), `dirs` 6, `dunce` 1,
`windows-registry` (Windows only), mingw-w64 + wine (optional, Windows test run).

**Spec:** the task brief (no separate spec): cross-compile checks script,
fix target errors/warnings, Steam launch, Documents/OneDrive, macOS mod
folder, Steam library detection, file watching, line endings, docs.

## Global Constraints

- Targets: `x86_64-pc-windows-gnu`, `x86_64-pc-windows-msvc`,
  `aarch64-apple-darwin`, `x86_64-apple-darwin` — `cargo check --workspace --all-targets` clean (no warnings).
- No sudo; missing system packages are reported, not installed.
- Pure functions for platform logic; tests run on Linux.
- `cargo test --workspace`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check` green.

## Review Focus

- Git Bash/MSYS sets `HOME=/c/Users/x` on Windows: the home folder must come from `USERPROFILE`/the profile known folder, not `HOME` (test in Task 2).
- Documents redirected to OneDrive (`C:\Users\x\OneDrive\Documents`): the mod folder must follow it (test in Task 2).
- Steam's registry `SteamPath` uses forward slashes and lowercase (`c:/program files (x86)/steam`): it must still be accepted and come first (test in Task 3).
- `fs::canonicalize` on Windows returns `\\?\C:\…`: user-visible paths and the paths written into `.mod` descriptors must not carry it (Task 4, `dunce`).
- Sources checked out with CRLF on Windows: `.gitattributes` forces LF for test fixtures/snapshots (Task 4).

---

### Task 1: `scripts/cross-check.sh`

**Files:** Create `scripts/cross-check.sh`.

- [ ] Script installs missing rustup targets (`rustup target add`), runs
  `cargo check --workspace --all-targets --target <t>` with
  `RUSTFLAGS=-Dwarnings` for each target, prints a summary, exits non-zero on
  failure. `--test-windows` additionally runs `cargo test --target
  x86_64-pc-windows-gnu` under wine when `x86_64-w64-mingw32-gcc` and `wine`
  exist. Header comment lists requirements (rustup; mingw-w64-gcc + wine only
  for the optional Windows test run; cargo-xwin only if a dependency ever
  needs a C compiler for MSVC).
- [ ] Run it; record the failures; commit.

### Task 2: user folders (`march_gamepack::platform`)

**Files:** Create `crates/march-gamepack/src/platform.rs`; modify
`crates/march-hoi4/src/{lib,install,docs}.rs`, `crates/march-build/src/deps/resolve.rs`.

**Interfaces — Produces:**
- `pub struct UserDirs { pub home: Option<PathBuf>, pub documents: Option<PathBuf> }`
- `UserDirs::current() -> UserDirs` (`dirs::home_dir()`, `dirs::document_dir()`)
- `UserDirs::from_env(os: Os, env: &dyn Fn(&str) -> Option<OsString>) -> UserDirs` (Windows: `USERPROFILE`, never `HOME`; others: `HOME`; documents = home/Documents)
- `pub fn resolve_user_path(rel: &str, dirs: &UserDirs) -> Option<PathBuf>`:
  leading `Documents/` resolves against `documents`, else against `home`.
- `pub fn cache_dir(os: Os, dirs: &UserDirs, env: &dyn Fn(&str) -> Option<OsString>) -> Option<PathBuf>`

- [ ] Tests (in `platform.rs`): `windows_documents_follow_onedrive`,
  `windows_ignores_msys_home`, `macos_mod_dir_under_documents`,
  `linux_mod_dir_under_home`, `cache_dir_per_os`.
- [ ] Implement; `default_mod_dir` and both `default_cache_dir`s use it.
- [ ] Commit.

### Task 3: Steam roots and launching

**Files:** modify `crates/march-hoi4/src/install.rs`, `crates/march-gamepack/src/platform.rs` (Steam and launching live next to the user folders: every pack, the build tool and the Studio depend on `march-gamepack`).

**Interfaces — Produces:**
- `pub fn steam_roots(os: Os, dirs: &UserDirs, env: &dyn Fn(&str) -> Option<OsString>, registry: &[PathBuf]) -> Vec<PathBuf>` (Windows: registry values first, then `%ProgramFiles(x86)%\Steam`, `%ProgramFiles%\Steam`, `C:\Program Files (x86)\Steam`; macOS: `~/Library/Application Support/Steam`; Linux unchanged); de-duplicated.
- `march_gamepack::platform::launch_commands(os: Os, app_id: u64) -> Vec<LaunchCommand>`; `LaunchCommand { program: String, args: Vec<String> }`. Linux: `steam -applaunch <id>`, then `xdg-open steam://rungameid/<id>`; Windows: `cmd /C start "" steam://rungameid/<id>` (no console window); macOS: `open steam://rungameid/<id>`.
- `march_gamepack::platform::launch_game(app_id: u64) -> std::io::Result<()>`: tries each command until one spawns (child reaped on a thread).

- [ ] Tests: `windows_registry_steam_path_first`, `macos_steam_root`,
  `launch_commands_per_os`.
- [ ] Implement (registry read via `windows-registry`, cfg(windows) only).
- [ ] Commit.

### Task 4: paths, line endings, Windows test run

- [ ] Replace `fs::canonicalize` in non-test code with `dunce::canonicalize`.
- [ ] Add `.gitattributes` (`* text=auto eol=lf`, binaries `binary`).
- [ ] Run the Windows test suite under wine (if available); fix real failures
  (path separators in output, etc.); commit.

### Task 5: docs and finish

- [ ] README "Platforms" section; guide 01 install steps for Windows/macOS;
  contract 2 `[mod_dir]` wording (`Documents/` = Documents known folder);
  CHANGELOG line.
- [ ] `git merge main`; cross-check; test; clippy; fmt; commit.
