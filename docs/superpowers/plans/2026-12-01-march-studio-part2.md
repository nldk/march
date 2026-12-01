# MARCH Studio Part 2 (Map) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A GPU-rendered map scene (political/states → information modes → game look) and a map picker on every state/province/country field, plus a `Province` type in MARCH.

**Architecture:** New core crate `march-studio-map` renders `march-map` data with a custom wgpu pipeline inside egui (paint callback) and exposes `MapView` (scene tab) and `MapPicker` (modal). Views reach the picker through a hook on `StudioCtx`, so they don't depend on the map crate. `Province` is added to MARCH through pack data like `State`.

**Tech Stack:** Rust 2024, egui/eframe 0.37 (wgpu), egui-wgpu paint callbacks, WGSL, march-map.

**Spec:** `docs/superpowers/specs/2026-12-01-march-studio-part2-map-design.md`

## Global Constraints
- Rendering on wgpu via egui paint callback; province id raster as an integer texture; per-province colour table updated per mode (no per-pixel CPU redraw).
- Hover/selection via CPU id lookup (`march_map::Map::province_at`), not GPU readback.
- Core crates game-agnostic (no `hoi4` in `src/`); game data only through `GamePack::map_source()` / march-map.
- Stages A → B → C, each mergeable; 60 fps pan/zoom; mode switch < 50 ms; map ready < 1 s warm.
- Without a game install: map tab explains, picker falls back to a searchable list.
- Picker items come from the same `GameData` the checker uses; picked values written as `EditOp`s with name comments (`State(6) // Flanders`, `Province(1234) // Flanders, province 1234`).

## Review Focus
1. No HOI4 install → Studio opens, map tab explains, picker lists still work (`picker_without_install_is_a_list`).
2. Map wraps east–west → panning across the date line and picking near the seam work (`pick_across_seam`).
3. Very small provinces / islands at low zoom → still hoverable via nearest-province fallback within a few pixels (`tiny_island_is_pickable`).
4. Field takes a list of states → multi-select, order preserved, duplicates prevented (`multi_pick_writes_list`).
5. Checker rejects a picked value (e.g. state not owned when the field requires an owned state) → picker shows the reason instead of writing invalid code (`picker_respects_checker_constraints` where expressible; otherwise a diagnostic after writing).

---

### Task 0: Skeleton `march-studio-map` + StudioCtx pick hook (coordinator)
- Crate with `pub struct MapView; impl MapView { pub fn new() -> Self; pub fn ui(&mut self, ui: &mut egui::Ui, cx: &mut StudioCtx) }`, `pub enum PickKind { State, Province, Country, States, Provinces, Countries }`, `pub enum Picked { State(u32), Province(u32), Country(String), States(Vec<u32>), Provinces(Vec<u32>), Countries(Vec<String>) }`, `pub struct MapPicker; impl MapPicker { pub fn open(kind: PickKind, current: Option<Picked>) -> Self; pub fn ui(&mut self, ctx: &egui::Context, cx: &mut StudioCtx) -> Option<PickResult> }` (`PickResult::Chosen(Picked) | Cancelled`).
- In `march-studio-ui` (after part 1 track 2 merges): `StudioCtx` gets `pub picker: &'a mut dyn PickerHost` with `fn request(&mut self, kind: PickKind, current: Option<Picked>, on_pick: Box<dyn FnOnce(&mut march_edit::Workspace, Picked)>)` — the shell owns the open picker. (`PickKind`/`Picked` live in march-studio-ui so views don't depend on the map crate; march-studio-map re-exports them.)

### Track M1 — renderer + Stage A, then B, then C (one agent, sequential stages)
Renderer (pipeline, textures, camera with easing, wrap-around), Political + States modes, borders by kind, labels, hover card, selection, fit-to-selection; then B modes (terrain, strategic regions, supply per 1.20 data, resources, buildings, victory points, continents) with legends (extend march-map as needed); then C (terrain/colour textures, water, rivers from the install). Tests: palette upload sizes, camera math, seam handling, tiny-island pick, perf (ignored), screenshots per mode in both themes to target/studio-screens/.

### Track M2 — `Province` in MARCH (language; independent)
`Province` scope/reference type + `Province(n)` literal via pack data like `State` (checked against GameData; degraded mode without install), overlay params typed `Province` for HOI4 effects/triggers taking province ids (verify names against 1.20 docs), contract 1/2 + guide + examples + LSP completion/hover for provinces. TDD.

### Track M3 — picker + integration (after part 1 tracks merge)
`MapPicker` modal (search names/ids/tags, mode switcher, "show only <tag>", multi-select by kind, Use/Cancel), PickerHost in the shell, 🗺️ buttons on Inspector fields/rows/event+focus editors for State/Province/Country-typed params (types from pack data/schemas), code-box gutter action on `State(…)`/`Province(…)`/tags, name comments, `where` filter preview via the checker's comptime evaluation, "Used in" list from symbols, list fallback without install. Tests: Review Focus 1, 4, 5; edit ops for single/multi picks; gutter action detection.
