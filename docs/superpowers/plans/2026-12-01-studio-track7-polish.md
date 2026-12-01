# Studio Track 7 — Integration and Polish Pass

> **For agentic workers:** executed inline (superpowers:executing-plans), TDD for behaviour fixes. Steps use checkbox (`- [x]`) syntax.

**Goal:** Part 1 of MARCH Studio works end to end on real projects (showcase, examples) and looks consistently polished in both themes; the known integration gaps from tracks 1–6 are closed.

**Architecture:** No new subsystems. The shell (`march-studio`) switches to the real Inspector; small shared fixes go to the crate that owns the behaviour (toasts → `march-studio-ui`, drag hint → `march-studio-focus`, sprite probe → `march-studio-event`). The embedded game packs move from `march-cli` to a new tiny crate `march-embedded-packs` used by the CLI and the Studio. The Phosphor icon font is vendored into `march-studio-ui` (egui-phosphor 0.14 is built against egui 0.36; no 0.37 release exists).

**Spec:** `docs/superpowers/specs/2026-12-01-march-studio-part1-design.md` (§2, §8a, §8b). Parent plan: `2026-12-01-march-studio-part1.md` (Global Constraints, Review Focus, Track 7).

## Global Constraints
- Same as the part-1 plan. Core studio crates stay game-agnostic (only `march-studio/src/packs.rs` names a game).
- Don't edit the map renderer (`march-studio-map`), march-sema / pack data / showcase sources, march-lsp / march-driver perf code (other agents).
- Tests use temp dirs; never the real HOI4 mod folder; never start the game.
- `cargo test --workspace`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check` green before finishing.

## Review Focus
1. Scenario: a Studio edit + save on the showcase changes `march build` output exactly as expected; every other generated file is byte-identical (`scenarios.rs`).
2. Conflict flow: external edit while dirty → dialog → keep mine / load file (UI-driven, not just the model).
3. Undo/redo across Inspector and canvas edits of the same file restores the original text byte for byte.
4. An installed Studio (no source tree, no `$MARCH_PACKS_DIR`) finds the HOI4 pack (embedded copy).
5. Only one egui in `Cargo.lock`.

---

### Task 1: Wire the real Inspector; pack groups for spirits/decisions/characters
**Files:** `crates/march-studio/Cargo.toml` (drop `stub-inspector`), `src/seams.rs`, delete `src/stub/`, `src/packs.rs` (groups + templates).
- [x] Remove the stub feature; Inspector = `march_studio_inspector::Inspector`.
- [x] Pack groups: Focus trees, Events, National spirits, Decisions (categories), Characters, each with a "New …" template that `march build` accepts (test: each template added to a fresh hoi4 project checks clean).

### Task 2: Shared embedded packs
**Files:** Create `crates/march-embedded-packs/{Cargo.toml,build.rs,src/lib.rs}` (moved from `march-cli/build.rs`, `march-cli/src/embedded.rs`); modify `march-cli` (use it), `march-studio/src/packs.rs` (same fallback chain as the CLI).
- [x] Tests move with the code; Studio test `studio_loads_embedded_pack_without_source_tree` (load_from(None, extract_to(tmp))).

### Task 3: One egui — vendor the Phosphor font
**Files:** `crates/march-studio-ui/assets/fonts/Phosphor.ttf` + licence entry, `src/icons.rs` (constants, generated from egui-phosphor 0.14 codepoints, MIT), `fonts.rs`; drop `egui-phosphor` from all Cargo.toml.
- [x] `cargo tree -i egui@0.36` finds nothing.

### Task 4: Integration gaps
- [x] Toasts sit above the status bar (`Toasts::set_bottom_inset`, shell sets it to the status bar height). Test in march-studio-ui: toast rect bottom ≤ screen − inset.
- [x] egui_dock style from the theme palette (tabs, separators, tab bar, focused accent).
- [x] Event view: sprite missing → `SpriteCache::is_missing` (no probe texture).
- [x] Focus drag hint shows the numbers (`@layout(dx: 2, dy: 1)`); test via kittest label.
- [x] Character roles in the Hierarchy: nested declarations listed under their parent (expandable rows; focuses, options, roles). Test: showcase/characters example lists roles.
- [x] Code tab highlighting uses `march_studio_ui::highlight` (theme colours) instead of its own.

### Task 5: End-to-end scenarios (`crates/march-studio/tests/scenarios.rs`)
Real HOI4 pack (bundled), real compiler (`driver_compiler`), copies of `showcase/` and `examples/valid` in temp dirs; build before and after with the march-build session (no game install).
- [x] `focus_inspector_canvas_save_build`: select a focus in the tree view, change `time` and a reward row in the Inspector (UI clicks/typing), drag it on the canvas, Ctrl+S → generated focus file differs only in the focus's `cost`, reward line and x/y; every other output file byte-identical; source diff limited to the focus.
- [x] `event_edit_title_add_option_reorder`: edit title in the event view, add an option with an effect, move it up → loc + event output as expected, others identical.
- [x] `spirit_add_modifier`: Inspector adds a modifier row to a spirit → ideas file gains it.
- [x] `conflict_keep_mine` / `conflict_load_file`: dirty doc + external write → dialog buttons.
- [x] `undo_redo_across_inspector_and_canvas`.

### Task 6: Polish screenshots (`crates/march-studio/tests/polish.rs`, ignored, wgpu)
Welcome, main layout, focus tab, event tab, Inspector (focus/event/spirit/decision/character), add menu, code tab, console with errors, settings, conflict dialog, save prompt × Wartime/Slate → `target/studio-screens/polish/*.png`. Review each against §8a, fix, regenerate until consistent.

### Task 7: Performance
- [x] Release-mode frame timing on the showcase: pan the focus tree, type in the Inspector; Studio frame (`Studio::ui`) times p50/p95/max; fix > 16 ms.

### Task 8: Docs
- [x] README Studio section, `docs/guide/07-studio.md`, CHANGELOG.

### Task 9: Finish
- [x] `git merge main`; workspace test / clippy / fmt.

## Notes from execution

- The shell still used the stub Inspector (feature `stub-inspector`); removed.
- The Studio loaded the bare pack (92 effects) while `march build` merges the
  installed game's synced layer (554): `with_generated_layer` is public in
  march-build and the Studio uses it.
- Character roles: march-edit's walk lists `role { … }` blocks of `name none`
  constructs (not blocks of the parent) as declarations `""` / `#n`; field
  edits on them stay Inspector text rewrites (march-edit refuses SetField).
- Found by the scenarios: clashing list ids (event view + Inspector draw the
  same list), a U+2715 glyph no bundled font has, AddDecl without a blank
  line after a multi-line sibling.
- Inspector performance: every list re-parsed and re-formatted the whole
  file and re-listed declarations per frame (~40 ms frames on the
  showcase). Cached parse by text, per-frame declaration list, schemas per
  check: ~2 ms.
- Double-click in the Hierarchy could not be driven through egui_kittest
  (the scenario uses the row's context menu "Open", same action).
- `slot = politicalAdvisor` (examples/valid/character_basic.march) fails
  E0302 with the installed game's synced data (also with `march check`):
  pack data / checker issue for the language owner; the scenarios use
  characters without an advisor.
