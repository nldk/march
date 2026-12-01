# Studio Track M1 — GPU Map Renderer Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** `march-studio-map` renders the installed game's map in the Studio's map scene tab on the GPU: Political/States (stage A), information modes with legends (B) and the game's own look (C), with smooth wrap-around pan/zoom, labels, a hover card and click selection.

**Architecture:** `march-map` stays the only source of map data (additive fields for stage B/C). The studio crate keeps the province raster as an `R32Uint` texture and two small per-province lookup textures (colour, info: state/owner/group/flags) laid out 256 wide; a WGSL fragment shader colours pixels, finds borders by neighbour sampling (kind from the info table: province < state < country < coast, plus a mode "group" border), wraps x, and blends the game-look textures. Pan/zoom, labels, hover and picking are CPU-side (egui painter + `Map::province_at`); no GPU readback.

**Tech Stack:** Rust 2024, egui/eframe 0.37, egui-wgpu 0.37 (`CallbackTrait`), wgpu 30, WGSL, egui_kittest (wgpu) for screenshots.

**Spec:** `docs/superpowers/specs/2026-12-01-march-studio-part2-map-design.md` (parent plan: `docs/superpowers/plans/2026-12-01-march-studio-part2.md`, Track M1).

## Global Constraints
- Rendering on wgpu via egui paint callback; province id raster as an integer texture; per-province colour table updated per mode (no per-pixel CPU redraw).
- Hover/selection via CPU id lookup (`march_map::Map::province_at`), not GPU readback.
- Core crates game-agnostic: no `hoi4` in `crates/march-studio-map/src` or `crates/march-map/src`; game data only through `GamePack::map_source()` / march-map.
- Stages A → B → C, each committed and tested; 60 fps pan/zoom; mode switch < 50 ms; map ready < 1 s warm.
- Without a game install the map tab explains what's missing (never panics).
- Works on the GL backend too: tables are textures (no storage buffers; `downlevel_webgl2` limits), every texture ≤ 8192 px wide.
- Never copy game files; stage C textures are read from the install at runtime.
- Changes outside `crates/march-studio-map` are additive only (`march-map`, the HOI4 map source, docs).

## Review Focus
1. Panning across the date line and picking near the seam (`pick_across_seam`): world x wraps, labels and selection show on every visible copy.
2. One-pixel islands at low zoom stay hoverable (`tiny_island_is_pickable`): nearest land province within 6 screen px wins over the sea under the cursor.
3. No install / no map support / load failure (`map_without_install_explains`): a themed empty state naming the problem and `MARCH_GAME_DIR`.
4. Renderer not initialised (shell forgot `march_studio_map::init`): map tab still works on the CPU side and shows a one-line notice instead of a blank or a panic (`uninitialised_renderer_explains`).
5. Province ids are sparse / larger than the province count: tables are sized by `Map::id_bound()`, not the province count (`tables_cover_id_bound`).

---

### Task 1: Camera (wrap-around pan/zoom with easing)

**Files:** Create `crates/march-studio-map/src/camera.rs`.

**Interfaces — Produces:** `MapCamera { center: Vec2 /*map px*/, zoom: f32 /*screen pt per map px*/ }` with `to_screen(view: Rect, world: Pos2) -> Pos2`, `to_world(view, screen) -> Pos2` (x unwrapped), `wrap_x(x: f32, width: f32) -> f32`, `pan_by(screen_delta)`, `zoom_at(view, screen, factor)`, `fit(view, world: Rect, instant: bool)`, `animate(dt) -> bool`, `set_bounds(map_size, wraps)`; zoom limits from the view (`min_zoom` = whole map height fits, `MAX_ZOOM = 24.0`).

- [ ] Tests: `zoom_keeps_point_under_cursor`, `fit_centres_rect`, `pan_wraps_center_x` (center stays in `[0, width)`), `y_is_clamped` (map never leaves the view vertically when it fits), `to_world_wraps_left_of_zero`.
- [ ] Implement; run `cargo test -p march-studio-map camera`; commit.

### Task 2: Scene tables, picking, labels (CPU side, no GPU)

**Files:** Create `src/scene.rs` (tables), `src/pick.rs`, `src/labels.rs`, `src/modes.rs`.

**Interfaces — Produces:**
- `MapMode` enum (`Political, States` in A; `Terrain, StrategicRegions, Supply, Resources, Buildings(BuildingKind), VictoryPoints, Continents` in B), `MapMode::ALL`, `name()`, `icon()`.
- `Tables { width: u32 /*256*/, rows: u32, colors: Vec<[u8;4]>, info: Vec<[u32;4]> }` with `table_dims(id_bound) -> (u32,u32)`; `Scene::new(Arc<Map>)`, `Scene::tables(mode, &Selection) -> Tables`, info = `[state, owner_index, group, flags]`, flags bit0 water, bit1 selected, bit2 dimmed.
- `Legend { title, entries: Vec<LegendEntry { color, label, value: Option<String> }>, gradient: Option<(Color32, Color32, String, String)> }` from `Scene::legend(mode)`.
- `pick(map, world: Pos2, radius_px: f32) -> Option<ProvinceId>`: exact province if land, else nearest land province within the radius (map px), else the water province.
- `Labels::build(&Map) -> Labels` (country labels at their largest connected land blob; state labels at `Map::state_label`), `Labels::visible(camera, view, zoom) -> Vec<PlacedLabel>` with greedy overlap rejection.

- [ ] Tests: `tables_cover_id_bound`, `palette_matches_march_map` (Political/States colours equal `Map::palette`), `selection_sets_flag`, `pick_exact`, `tiny_island_is_pickable`, `pick_across_seam`, `country_label_on_largest_blob`, `labels_do_not_overlap`, `legend_lists_owners` — all on a synthetic `MapInput` built in `tests/common`.
- [ ] Implement; commit.

### Task 3: wgpu pipeline (stage A rendering)

**Files:** Create `src/gpu.rs`, `src/map.wgsl`; modify `Cargo.toml` (`egui-wgpu = "0.37"`, `bytemuck`).

**Interfaces — Produces:** `pub fn init(render_state: &egui_wgpu::RenderState)` (idempotent; stores `GpuMaps` in `callback_resources`), `pub fn is_initialised(render_state) -> bool`; `MapPaint` (`CallbackTrait`) carrying `Arc<Map>`, `Arc<Tables>` + version, optional `Arc<LookImages>` and a `Uniforms` POD (center, zoom in physical px, view size, map size, hover state/province, colours per border kind, look blend, province-border fade).

- [ ] Shader: full-rect triangle; map coord = center + (local − size/2)/zoom; x wrapped, outside y → background; 2×2 supersampling of colour when zoom < 1; borders via 8-direction neighbour samples at three radii (≤ 2.5 screen px), kind from info table, alpha by kind width and zoom fade; selected fill tint + accent outline; hovered state lightened.
- [ ] Test (ignored, GPU): `renders_political_pixels` — kittest render of a synthetic map; pixel at a land province centre ≈ owner colour, at a country border ≈ border colour.
- [ ] Commit.

### Task 4: `MapView` (scene tab)

**Files:** Create `src/view.rs`, `src/load.rs`, `src/card.rs`, `src/legend.rs`; modify `src/lib.rs`.

**Interfaces — Produces:** `MapView::new()`, `MapView::with_map(Arc<Map>)`, `MapView::unavailable(reason: String)`, `ui(&mut self, ui, cx: &mut StudioCtx)` (loads from `cx.ws.pack().map_source()`, install from `MARCH_GAME_DIR` or `detect_install`, cache `$MARCH_CACHE_DIR/packs/<id>` or user cache, in a background thread), `show(&mut self, ui)` (no StudioCtx), `mode()/set_mode()`, `selection() -> Option<MapSelection { province, state, owner }>`, `select_state(id)`, `fit_selection()`, `camera()/camera_mut()`, `hovered()`.
- Toolbar overlay (mode menu, look toggle, fit), legend card, hover card (province, terrain, state id + name, owner name/tag + colour, controller, cores, category, buildings, VPs, mode line), keyboard (arrows/WASD pan, +/− zoom, F fit selection, Home fit map), drag pan, wheel zoom at cursor, click select / Esc clear.

- [ ] Tests (kittest, no GPU): `map_without_install_explains`, `uninitialised_renderer_explains`, `click_selects_state`, `hover_card_names_state`, `mode_switch_under_50ms` (ignored, real install), `frame_time` (ignored, real install, GPU).
- [ ] Screenshots (ignored, GPU, real install): `screens` → `target/studio-screens/map_<mode>_<theme>.png`; inspect them and iterate.
- [ ] Commit (stage A done).

### Task 5: Stage B data in march-map (additive) and B modes

**Files:** Modify `crates/march-map/src/{input.rs,map.rs,cache.rs,lib.rs}`, `crates/march-hoi4/src/map.rs`, `crates/march-map/README.md`; extend `src/modes.rs`, `src/scene.rs`.

**Interfaces — Produces (march-map):** `State::resources: BTreeMap<String, f64>`; `MapInput::{supply_nodes: Vec<ProvinceId>, railways: Vec<Railway { level: u32, provinces: Vec<ProvinceId> }>}`; `Map::supply_nodes()`, `Map::railways()`, `Map::region_index()` (province → region position); cache `FORMAT` 2.

- 1.20 supply is supply hubs (`map/supply_nodes.txt`) + railways (`map/railways.txt`), not the old supply areas: Supply mode colours land by state infrastructure, draws railways (width by level) and hub markers.
- [ ] Tests: `march-map` `resources_and_supply_round_trip_cache`; hoi4 `reads_resources_supply_nodes_railways` (install-gated like the existing map tests); studio `legend_for_every_mode`, `buildings_mode_ramps_by_level`, `regions_get_group_borders`.
- [ ] Screenshots for every B mode in both themes; commit.

### Task 6: Stage C game look

**Files:** Modify `crates/march-map/src/{cache.rs,bmp.rs,lib.rs}` (`MapSource::look(&self, install) -> MapLook` default empty; `MapLook { colormap, water_colormap, heightmap, rivers: Option<PathBuf> }`; `read_bmp8(bytes) -> IndexedImage`), `crates/march-hoi4/src/map.rs`; create `src/look.rs`; extend shader.

- Look images are decoded in the loader thread (`decode_dds` from march-studio-ui for colormaps, `read_bmp8` for heightmap/rivers), uploaded once; shader: land = colormap × hillshade (heightmap gradient), water = water colormap darkened by depth, rivers (indices < 254) blue lines at zoom ≥ 1.5, mode colour blended over the terrain (Political 0.55, info modes 0.8); "Game look" toggle, on by default when the images exist.
- [ ] Tests: `read_bmp8_indexed`, `look_paths_exist` (install-gated), `look_off_without_images`; screenshots `map_political_game_<theme>.png`; commit.

### Task 7: Docs and finish
- [ ] `crates/march-studio-map/README.md` (API, `init`, modes, limits), `march-map` README additions, CHANGELOG entry.
- [ ] `git merge main`; `cargo test --workspace`; `cargo clippy --all-targets -- -D warnings`; `cargo fmt --check`.
