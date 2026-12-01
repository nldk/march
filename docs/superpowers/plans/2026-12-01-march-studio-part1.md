# MARCH Studio Part 1 Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A polished, Unity-style desktop editor (`march-studio`) with a docked shell, schema-driven Inspector, visual focus tree editor and event editor, saving as source-preserving edits to `.march` files.

**Architecture:** Task 0 (coordinator) creates six crates with pinned interfaces; six tracks then run in parallel, each owning one crate (plus named additive changes elsewhere). Each track writes its own detailed TDD plan from its brief below, as in earlier waves. The shell composes the other crates.

**Tech Stack:** Rust 2024, eframe/egui 0.37 (wgpu backend), egui_dock 0.22, egui-phosphor 0.14, notify, existing march-* crates.

**Spec:** `docs/superpowers/specs/2026-12-01-march-studio-part1-design.md`

## Global Constraints

- egui via eframe with the **wgpu** renderer; docking via egui_dock; one icon font (Phosphor); bundled fonts with open licences (Inter for UI, JetBrains Mono for code, a serif for "Wartime" headings, e.g. EB Garamond / Libre Baskerville).
- Themes: default **"Wartime"** (HOI4-inspired: dark olive/brown, brass accent, serif headings, sharp-ish corners, thin brass borders); **"Slate"** selectable live. Themes are data.
- Files on disk are the truth; Studio holds unsaved edits in memory; Ctrl+S / Ctrl+Shift+S; autosave every 2 min + on focus loss (setting, default on); external change → silent reload if clean, dialog (Keep mine / Load file / Show diff) if dirty; undo per file survives saves, cleared on reload.
- Edits rewrite only the affected node's text span; untouched text byte-identical (comments kept).
- What the Studio shows as valid == what `march build` accepts (same parser/checker; no second implementation).
- Core studio crates are game-agnostic: no `hoi4` in `src/` except `crates/march-studio/src/packs.rs` (pack registration, like `march-cli/src/packs.rs`); add it to the allow-list in `crates/march-cli/tests/core_is_game_agnostic.rs`.
- No network from the Studio except the build's own git library fetches; project loading uses `LoadOptions::offline`.
- Linux first; must also compile on Windows/macOS (no Linux-only APIs without cfg).
- Every crate: `cargo test`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check` green.

## Review Focus

1. A Studio edit to a file with hand-written comments/odd formatting elsewhere → only the edited node's text changes (Track 1 test `untouched_text_is_byte_identical`).
2. The user edits the same file in VS Code while Studio has unsaved changes → conflict dialog, nothing silently lost (Track 1 test `external_change_while_dirty_is_a_conflict`).
3. A file with syntax errors (half-typed code) is open → Hierarchy/Inspector keep working on the last good parse, editing is refused for broken declarations with a clear message, never a panic (Track 1 `edit_on_broken_file_is_refused_cleanly`, Track 3 `shell_survives_broken_file`).
4. Huge mods (hundreds of focuses/events) → canvas and typing stay smooth; checks off the UI thread (Track 5 `canvas_500_focuses_frame_budget`, Track 1 `check_runs_off_thread`).
5. No HOI4 install found → Studio still opens, icons show placeholders, warnings explain what's missing (Track 2 `missing_sprite_uses_placeholder`, Track 3 `opens_without_game_install`).

---

### Task 0: Skeleton crates and pinned interfaces (coordinator, sequential)

**Files:** Create `crates/march-edit`, `crates/march-studio-ui`, `crates/march-studio-inspector`, `crates/march-studio-focus`, `crates/march-studio-event`, `crates/march-studio` (bin `march-studio`); root `Cargo.toml` workspace deps; allow-list entry in `core_is_game_agnostic.rs`.

**Interfaces (produced, pinned — tracks implement exactly these; additive extensions allowed and must be reported):**

`march-edit` (headless document model, no egui):
```rust
pub struct DeclPath { pub file: PathBuf /* project-relative */, pub segments: Vec<(String /* keyword */, String /* name or display text */)> }
pub enum EditOp {
    SetField     { decl: DeclPath, field: String, value: Option<String> },   // MARCH expr text; None removes
    SetClause    { decl: DeclPath, clause: String, expr: Option<String> },
    SetBlock     { decl: DeclPath, block: String, body: Option<String> },    // statements text
    SetAttribute { decl: DeclPath, name: String, args: Option<String> },     // None removes; Some("") = bare @name
    AddDecl      { file: PathBuf, parent: Option<DeclPath>, text: String },
    RemoveDecl   { decl: DeclPath },
    RenameDecl   { decl: DeclPath, new_name: String },                       // adds @renamedFrom for ID-bearing constructs
    ReplaceText  { file: PathBuf, start: u32, end: u32, text: String },      // code boxes
}
pub enum EditError { NotFound(DeclPath), Broken { file: PathBuf, message: String }, Invalid(String), Io(String) }
pub struct Document { pub path: PathBuf, pub text: String, pub dirty: bool, pub version: u64 /* + private AST, undo */ }
pub struct DeclInfo { pub path: DeclPath, pub keyword: String, pub name: String, pub span: march_diagnostics::Span, pub generated_id: Option<String>, pub read_only: bool }
pub enum ExternalChange { Reloaded(PathBuf), Conflict(PathBuf) }
pub struct CheckSnapshot { pub version: u64, pub diagnostics: Vec<(PathBuf, march_diagnostics::Diagnostic)>, pub output: Option<std::sync::Arc<march_sema::CheckOutput>> }
pub struct Workspace { /* private */ }
impl Workspace {
    pub fn open(root: &Path, pack: Arc<dyn GamePack>) -> Result<Workspace, EditError>;
    pub fn root(&self) -> &Path;
    pub fn pack(&self) -> &Arc<dyn GamePack>;
    pub fn documents(&self) -> impl Iterator<Item = &Document>;
    pub fn document(&self, file: &Path) -> Option<&Document>;
    pub fn decls(&self) -> Vec<DeclInfo>;
    pub fn apply(&mut self, op: EditOp) -> Result<(), EditError>;
    pub fn undo(&mut self, file: &Path) -> bool;
    pub fn redo(&mut self, file: &Path) -> bool;
    pub fn save(&mut self, file: &Path) -> Result<(), EditError>;
    pub fn save_all(&mut self) -> Result<(), EditError>;
    pub fn poll_external(&mut self) -> Vec<ExternalChange>;
    pub fn resolve_conflict(&mut self, file: &Path, keep_mine: bool) -> Result<(), EditError>;
    pub fn autosave_due(&self, now: std::time::Instant) -> bool;
    pub fn request_check(&mut self);
    pub fn latest_check(&self) -> Option<Arc<CheckSnapshot>>;
}
```

`march-studio-ui` (theme, widgets, shared studio context):
```rust
pub enum ThemeKind { Wartime, Slate }
pub struct Theme { /* palette + style table */ }
impl Theme { pub fn get(kind: ThemeKind) -> Theme; pub fn apply(&self, ctx: &egui::Context); }
pub fn install_fonts(ctx: &egui::Context);
pub enum Selection { None, Decl(march_edit::DeclPath), File(PathBuf) }
pub struct SpriteCache { /* private */ }          // GFX name / image path → egui texture; game install + mod icons
impl SpriteCache { pub fn new(game_dir: Option<PathBuf>, project_root: PathBuf) -> Self;
                   pub fn texture(&mut self, ctx: &egui::Context, sprite: &str) -> egui::TextureHandle; }  // placeholder if missing
pub struct StudioCtx<'a> { pub ws: &'a mut march_edit::Workspace, pub selection: &'a mut Selection, pub theme: &'a Theme,
                           pub sprites: &'a mut SpriteCache, pub toasts: &'a mut Toasts }
pub struct Toasts; impl Toasts { pub fn info(&mut self, msg: impl Into<String>); pub fn error(&mut self, msg: impl Into<String>); pub fn ui(&mut self, ctx: &egui::Context); }
pub mod widgets;  // buttons, section headers, field rows, code box (with highlighting via march_syntax::lexer), icon buttons, empty states
```

`march-studio-inspector`:
```rust
pub struct Inspector; impl Inspector { pub fn new() -> Self; pub fn ui(&mut self, ui: &mut egui::Ui, cx: &mut StudioCtx); }
pub struct ConditionList; pub struct EffectList;   // reusable list widgets
impl EffectList    { pub fn ui(ui: &mut egui::Ui, cx: &mut StudioCtx, decl: &DeclPath, block: &str); }
impl ConditionList { pub fn ui(ui: &mut egui::Ui, cx: &mut StudioCtx, decl: &DeclPath, clause_or_block: &str); }
```

`march-studio-focus`: `pub struct FocusTreeView; impl FocusTreeView { pub fn new(tree: DeclPath) -> Self; pub fn ui(&mut self, ui: &mut egui::Ui, cx: &mut StudioCtx); }`

`march-studio-event`: `pub struct EventView; impl EventView { pub fn new(event: DeclPath) -> Self; pub fn ui(&mut self, ui: &mut egui::Ui, cx: &mut StudioCtx); }`

`march-studio` (bin): eframe app composing all of the above.

- [ ] **Step 1:** Create the six crates with these signatures (bodies `todo!()` or minimal), workspace deps, allow-list entry; `cargo build --workspace` and `cargo clippy --all-targets -- -D warnings` green.
- [ ] **Step 2:** Commit `chore(studio): skeleton crates and pinned interfaces`.

### Track 1 — `march-edit` (document model)
Source-preserving node edits (add `march_syntax::format_node` print-one-node entry point, additive), EditOp application with re-parse, per-file undo/redo, save/save_all/autosave, file watcher (notify) ignoring own writes by content hash, external change handling, decls listing (incl. read-only for comptime/class/library-produced), background checking on a worker thread using the same driver path as `march build` but with in-memory texts (reuse march-driver / SemaSemantics code; add an in-memory entry point if needed), `RenameDecl` with `@renamedFrom`. Tests include Review Focus 1–3 and `check_runs_off_thread`; round-trip property test: apply random field edits to every examples/valid file → still parses, and untouched lines identical.

### Track 2 — `march-studio-ui` (theme, fonts, icons, widgets, sprites)
Wartime + Slate themes (palette/style tables, live switch), bundled fonts (licences in `assets/fonts/LICENSES.md`), Phosphor icons, widgets (field rows, section headers, primary/secondary buttons, code box with MARCH highlighting from `march_syntax::lexer` and inline diagnostics, empty states, toasts, animated hover/selection), SpriteCache (parse `interface/*.gfx` spriteTypes from game install + mod output/icons with `march_pdx::reader`; decode DDS (add decoding; `image_dds` or `ddsfile`) and PNG/TGA; LRU; placeholder). A `widget_gallery` example binary rendering every widget in both themes, plus a screenshot test harness (egui_kittest or offscreen render) producing PNGs under target/ for the coordinator to review. Test: `missing_sprite_uses_placeholder`.

### Track 3 — `march-studio` (shell)
eframe app: welcome screen (recent projects, New project via march-build's `new`, Open), egui_dock layout (Hierarchy, Scene tabs, Inspector, Project/assets, Console) persisted in `.march-studio/layout.json` (add to `march new` .gitignore), toolbar (▶ Play: save all → build → install respecting marker, ask before --force → `steam -applaunch <app id>`; Build; Preview; variant selector; undo/redo), Hierarchy grouped by construct keyword with dirty dots, search, create via context menu, Console (diagnostics with go-to, build output, `march log` after a session), Project panel (icons/flags thumbnails, mod.toml form), Settings (game dir, mod dir, theme, autosave), keyboard shortcuts, close-with-unsaved prompt, conflict dialog UI, `march studio` subcommand that launches the binary if installed alongside. Uses mocks of Inspector/Focus/Event views until those tracks merge (their pinned `ui` signatures). Tests: `shell_survives_broken_file`, `opens_without_game_install`, layout persistence, Play pipeline with a fake pack and temp mod dir (no real HOI4 launch in tests).

### Track 4 — `march-studio-inspector` (schema-driven Inspector + visual lists + pack row data)
Inspector for any construct from its ConstructSchema (fields by type: text, number with unit, enum dropdown, reference picker with search, icon picker via SpriteCache; clauses → ConditionList; refs clauses → reference picker with AND/OR; blocks → EffectList/ConditionList; children → sub-items; attributes incl. @id/@layout; advanced code box). Condition/Effect rows from pack data (property ops, effect calls with params, triggers, if/else, &&/||/! groups, scope changes, for loops), code rows for anything else, "switch to code"/back, searchable grouped "+ add" menu. **Pack data**: overlay fields `label`, `group`, per-param `label` (additive in march-gamepack, contract 2); hand-type ~150 most-used HOI4 effects/triggers/properties chosen by counting usage in vanilla 1.20 common/national_focus and events (write the counting script/test, ignored), with groups per spec §10; validate against real docs (ignored test). Coordinate with the parallel "ideas/decisions/characters" agent which also edits overlay files: put your entries in new files `packs/hoi4/data/overlay/ui_*.toml` and labels for existing entries via a separate `labels.toml` keyed by game name. Tests: row round-trip (statements → rows → same text), code-row fallback for unknown statements, edits produce the expected EditOps.

### Track 5 — `march-studio-focus` (focus tree editor) + layout change
Canvas (pan/zoom with easing, grid, focus boxes drawn with icons via SpriteCache, prerequisite lines solid/dashed, exclusive markers, selection/multi/box select), drag → `@layout(dx:, dy:)` (implement the new offset form in march-hoi4 layout + make the leftmost-shift rule independent of pins; update contract 1 §4, contract 2 §7, CHANGELOG note), snap offers below/rightOf/leftOf, "Pin here" → x/y; draw prerequisite by dragging from bottom edge (modifier = OR group); mutually exclusive via context menu; new/delete focus (delete warns per W1130 rules); read-only display for generated focuses; positions identical to march-hoi4 layout (test against hook output). Tests: `drag_writes_offset_and_others_do_not_move`, `canvas_500_focuses_frame_budget` (layout+paint under 8 ms on this machine, ignored if CI), prerequisite edit ops.

### Track 6 — `march-studio-event` (event editor) + visuals seam
Generic `Visuals` capability in march-gamepack (event window template: sizes, title/desc/picture/option areas, fonts/colours hints; focus box size) with HOI4 implementation in march-hoi4 (look approximating the in-game event window using game GFX for frame/picture when available, styled fallback otherwise). Event view: in-game-like preview with click-to-edit title/desc/options (writes SetField / child edits), picture picker (event pictures from SpriteCache), options add/remove/reorder, per-option EffectList (from Track 4 API — use a stub until merged), "Fired by" list from `CheckOutput.symbols` references. Tests: text edit → expected EditOp, option reorder, fired-by list from a checked sample project.

### Track 7 (after all merge) — integration and polish pass (coordinator + one agent)
Wire real views into the shell, end-to-end scenario test (open example project → edit focus → save → `march build` output changed accordingly), screenshot review of every panel in both themes against spec §8a, fix list, final review.
