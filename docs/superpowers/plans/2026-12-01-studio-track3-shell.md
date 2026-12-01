# MARCH Studio Track 3 (application shell) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** The `march-studio` eframe application: welcome screen, docked Unity-style layout, toolbar with ▶ Play/Build/Preview, Hierarchy, Console, Project panel, Settings, saving/conflict/close flows and the `march studio` CLI subcommand.

**Architecture:** `crates/march-studio` becomes a lib + bin. The UI is one `Studio` struct with `fn ui(&mut self, ui: &mut egui::Ui)` (eframe-independent, so egui_kittest drives it headless); `main.rs` wraps it in `eframe::App`. Everything owned by other tracks is reached through `src/seams.rs`, which switches per cargo feature between the real crate and a small local stand-in in `src/stub/` (`stub-edit`, `stub-ui`, `stub-views`, all default-on until Track 7 turns them off). Long work (build, install, launch, preview, log) runs on a worker thread and streams `JobEvent`s to the UI.

**Update during execution:** Track 1 (march-edit) merged while this plan ran; the `stub-edit` stand-in was removed and the shell uses the real `Workspace` (check notify → repaint, `rescan` on focus regained, `conflict_text` for the diff, `can_undo/can_redo`, `set_variant`, `set_game_source`). ▶ Play starts the game with `march_gamepack::platform::launch_game`.

**Tech Stack:** Rust 2024, eframe/egui 0.37 (wgpu), egui_dock 0.22 (serde), egui-phosphor 0.14 (codepoints + TTF bytes only), egui_kittest 0.37 (tests, wgpu snapshots), similar 2 (diff), march-build, march-driver, march-preview.

**Spec:** `docs/superpowers/specs/2026-12-01-march-studio-part1-design.md` (§5.4, §8, §8a, §8b); parent plan `docs/superpowers/plans/2026-12-01-march-studio-part1.md` (Global Constraints, Task 0 interfaces, Track 3 brief).

## Global Constraints

- egui via eframe with the **wgpu** renderer; docking via egui_dock; one icon font (Phosphor); no emoji in UI text.
- Themes "Wartime" (default) and "Slate", switchable live; shell code draws with `ui.visuals()` colours so it follows whichever theme is applied.
- Files on disk are the truth; Ctrl+S saves the current file, Ctrl+Shift+S all; autosave every 2 min + on focus loss (setting, default on); Play/Build/Preview save all first; closing asks about unsaved changes.
- External change: clean → silent reload (toast); dirty → dialog *Keep my changes* / *Load the file* / *Show diff*.
- No `hoi4` (any case) in `crates/march-studio/src/` except `packs.rs` (checked by `crates/march-cli/tests/core_is_game_agnostic.rs`) — UI text names the game through the pack registration.
- No network except the build's own git fetches.
- Must compile on Windows/macOS: process launching and opening files behind `cfg(target_os)`.
- `cargo test --workspace`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check` green; additionally `cargo check -p march-studio --no-default-features` compiles (real-crate path).

## Review Focus

1. A project whose `.march` file does not parse → Studio opens, Hierarchy shows the last good declarations plus the file, Console shows the parse error; never a panic (`shell_survives_broken_file`, Task 4).
2. No game install detected and no mod folder known → Studio opens, Play reports "mod folder not known — set it in Settings" in the Console instead of failing silently (`opens_without_game_install`, Task 4; `play_without_mod_dir_explains`, Task 3).
3. A mod folder with the same id that MARCH did not install → Play stops and asks before `--force`; declining leaves the folder untouched (`play_asks_before_replacing_foreign_mod`, Task 3).
4. A corrupt or old `.march-studio/layout.json` → default layout, no crash (`broken_layout_file_falls_back_to_default`, Task 2).
5. Closing with unsaved changes when saving fails (read-only file) → window stays open and the error is shown (`close_save_failure_keeps_window_open`, Task 2).

---

### Task 1: Crate shape, seams and stand-ins

**Files:**
- Modify: `crates/march-studio/Cargo.toml` (lib + bin, features, deps), root `Cargo.toml` (workspace deps `similar`, `egui_kittest`)
- Create: `crates/march-studio/src/lib.rs`, `src/seams.rs`, `src/icons.rs`, `src/stub/{mod.rs,edit.rs,ui.rs,views.rs}`
- Modify: `crates/march-studio/src/main.rs`, `src/packs.rs`
- Create: `crates/march-hoi4/src/templates.rs` (`pub const NEW_PROJECT_MAIN`, `pub const DEFAULT_GAME_VERSION`); `crates/march-cli/src/packs.rs` uses them.

**Interfaces:**
- Produces: `seams::Workspace` (= `march_edit::Workspace` or `stub::edit::Workspace`, identical method signatures to the pinned ones), `seams::Toasts` (`info`, `error`, `ui`), `seams::apply_theme(ctx, ThemeKind)`, `seams::install_fonts(ctx)`, `seams::inspector_ui`, `seams::scene_ui` (real views or stub views), `seams::thumbnail(ctx, &mut Thumbs, path) -> Option<TextureHandle>`.
- `packs::registrations() -> &'static [PackRegistration]`; `packs::studio_info(game: &str) -> StudioPackInfo { game_name: &'static str, focus_tree_keyword, event_keyword, groups: &'static [(&'static str, &'static str)] }`.
- `stub::edit::Workspace` behaviour: loads every `.march` under the project (skipping `target/`, `.march-studio/`, hidden dirs); `decls()` lists top-level declarations from `march_syntax::parse`, keeping the last good list for a file whose parse fails; `apply` supports `ReplaceText`, `AddDecl` (top level, appended) and `RemoveDecl` (top level), others → `EditError::Invalid`; per-file undo/redo of text snapshots; `poll_external` compares disk text to last known disk text; `autosave_due` = any dirty and ≥ 120 s since the last save; checking = parse diagnostics.

- [ ] Write stub tests: `stub_lists_top_level_decls`, `stub_broken_file_keeps_last_good_decls`, `stub_undo_redo_round_trip`, `stub_external_change_clean_reloads_dirty_conflicts`.
- [ ] Implement; `cargo test -p march-studio` passes; `cargo check -p march-studio --no-default-features` compiles.
- [ ] Commit `feat(studio): shell crate shape, seams to other tracks, local stand-ins`.

### Task 2: Pure shell state — settings, recent projects, layout, close guard, conflicts

**Files:** Create `src/settings.rs`, `src/recent.rs`, `src/layout.rs`, `src/close.rs`, `src/conflict.rs`; tests inline (`#[cfg(test)]`).

**Interfaces:**
- `Settings { game_dir: Option<PathBuf>, mod_dir: Option<PathBuf>, theme: ThemeKind, autosave: bool }` (serde, stored in eframe storage key `march-studio.settings`).
- `RecentProjects { entries: Vec<RecentProject{ path, name, opened: u64 }> }` with `touch(path, name, now)` (dedupe, most recent first, max 10) and `remove(path)`.
- `Tab { Hierarchy, Inspector, Project, Console, Scene(SceneTab) }`, `SceneTab { kind: SceneKind /* FocusTree|Event|Code */, decl: Option<DeclPath>, file: PathBuf }`; `default_layout() -> DockState<Tab>`; `load_layout(root) -> DockState<Tab>` (falls back to default on missing/corrupt); `save_layout(root, &DockState<Tab>) -> io::Result<()>` writing `.march-studio/layout.json` `{"version":1,"dock":…}`.
- `CloseGuard` state machine: `on_close_requested(dirty: bool) -> CloseDecision {Allow, Cancel}`; `choose(CloseChoice{SaveAll,Discard,Cancel})`; `after_save(Result<(),String>)`; `state() -> CloseState {Idle, Asking, Error(String), Closing}`.
- `ConflictQueue` (files in conflict, front shown); `line_diff(mine, disk) -> Vec<DiffLine{tag, text}>`.

- [ ] Tests: `recent_projects_dedupe_and_cap`, `layout_round_trip` (custom split + scene tab saved, reloaded equal), `broken_layout_file_falls_back_to_default`, `close_clean_allows`, `close_dirty_asks_then_save_all_closes`, `close_discard_closes`, `close_cancel_stays`, `close_save_failure_keeps_window_open`, `conflict_diff_marks_changed_lines`.
- [ ] Implement, run, commit `feat(studio): settings, recent projects, layout persistence, close guard`.
- [ ] Add `.march-studio/` to `GITIGNORE` in `crates/march-build/src/new.rs`; extend the existing new-project test to assert it; commit.

### Task 3: Jobs — Build, Play, Preview, game log

**Files:** Create `src/jobs.rs`; Create `crates/march-studio/tests/play.rs`; Modify `crates/march-build/src/install.rs` (add `pub fn foreign_paths(mod_dir: &Path, id: &str) -> Vec<PathBuf>`, used by `install_with`); Move `checked_program` from `crates/march-cli/src/tools.rs` into `crates/march-driver/src/lib.rs` (pub), CLI calls it.

**Interfaces:**
- `JobKind { Check, Build, Play { force: bool }, Preview, ReadLog }`; `JobRequest { kind, project: PathBuf, variant: VariantSpec, game_dir, mod_dir }`.
- `JobEvent { Line(LineKind, String), Diagnostics(Vec<ConsoleDiag>), NeedsForce(Vec<PathBuf>), Launched, PreviewWritten(PathBuf), Done { ok: bool, summary: String } }`.
- `ConsoleDiag { severity, code, message, file: Option<PathBuf> /* project-relative */, line, col, help }`.
- `trait Launcher: Send + Sync { fn launch(&self, app_id: Option<u64>) -> Result<(), String>; fn open(&self, path: &Path) -> Result<(), String>; }`; `SystemLauncher` (Linux `steam -applaunch <id>`, fallback `xdg-open steam://rungameid/<id>`; Windows `cmd /C start steam://rungameid/<id>`; macOS `open steam://…`).
- `Toolchain { packs: &'static [PackRegistration], compiler: fn(&Session) -> Box<dyn Compiler>, launcher: Arc<dyn Launcher> }`; `run_job(&JobRequest, &Toolchain, &mut dyn FnMut(JobEvent))` and `spawn_job(req, toolchain) -> Receiver<JobEvent>`.
- Play: open session → build (Write) → `foreign_paths` non-empty and `!force` → `NeedsForce`, stop → install → tell once to enable the mod in the launcher → `launch(pack.steam_app_id())`.

- [ ] Tests (fake pack registration + fake compiler + temp mod dir + recording launcher): `play_builds_installs_and_launches`, `play_asks_before_replacing_foreign_mod` (folder untouched, no launch), `play_with_force_replaces`, `play_with_errors_does_not_install`, `play_without_mod_dir_explains`, `build_reports_diagnostics_with_file_and_line`.
- [ ] Implement, run, commit `feat(studio): build/play/preview jobs with injected launcher`.

### Task 4: The Studio UI — welcome, dock, panels, toolbar, dialogs

**Files:** Create `src/app.rs` (Studio), `src/welcome.rs`, `src/toolbar.rs`, `src/dock.rs` (TabViewer), `src/panels/{mod,hierarchy,console,project,scene,inspector}.rs`, `src/dialogs.rs` (folder picker, new project, settings, close prompt, conflict, force prompt); `crates/march-studio/tests/shell.rs`.

**Interfaces:**
- `Studio::new(ctx: &egui::Context, settings: Settings, recent: RecentProjects, toolchain: Toolchain) -> Studio`; `Studio::open_project(&mut self, root: &Path) -> Result<(), String>`; `Studio::ui(&mut self, ui: &mut egui::Ui)`; `Studio::is_dirty()`; accessors used by tests: `screen() -> Screen {Welcome, Project}`, `hierarchy_groups() -> Vec<HierarchyGroup>`, `console() -> &Console`.
- `hierarchy::group_decls(decls: &[DeclInfo], info: &StudioPackInfo, filter: &str) -> Vec<HierarchyGroup{ label, keyword(s), items: Vec<DeclInfo> }>`: pack groups first in registration order, then other keywords (humanised plural, sorted), then "Functions & classes" (`fn`, `function`, `effect`, `trigger`, `class`, `extend`), then "Tests" (`test`); filter is case-insensitive substring on name.
- Shortcuts: Ctrl+S, Ctrl+Shift+S, Ctrl+Z, Ctrl+Y / Ctrl+Shift+Z, F5 = Play.
- Autosave: `Workspace::autosave_due(now)` each frame (when enabled) and on `WindowFocused(false)`.

- [ ] Tests (egui_kittest, headless): `opens_without_game_install`, `shell_survives_broken_file`, `welcome_lists_recent_projects`, `hierarchy_groups_by_keyword_with_filter` (pure), `ctrl_s_saves_current_file`.
- [ ] Implement, run, commit per panel group.

### Task 5: `march studio` subcommand

**Files:** Modify `crates/march-cli/src/main.rs` (`Studio { dir: Option<PathBuf> }`), `docs/guide/03-cli-reference.md` (section `march studio`), `CHANGELOG.md`; test in `crates/march-cli/tests/cli.rs`.

**Interfaces:** finds `march-studio` (`$MARCH_STUDIO`, else next to the `march` executable, else on `PATH`), spawns it with the folder, returns; not found → error naming where it looked.

- [ ] Test `studio_launches_the_binary_next_to_march` (unix, `MARCH_STUDIO` = script writing its args) and `studio_reports_missing_binary`; implement; guide test passes; commit.

### Task 6: Screenshots and polish

**Files:** Create `crates/march-studio/tests/screens.rs` (`#[ignore]`, wgpu): welcome and main layout × Wartime/Slate → `target/studio-screens/*.png`.

- [ ] Generate, look at every PNG, fix spacing/colour/alignment issues found, regenerate.
- [ ] Final: `git merge main`, `cargo test --workspace`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`, `cargo check -p march-studio --no-default-features`; commit.
