# Part 2 track F: renderer polish and LSP province support — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [x]`) syntax for tracking.

**Goal:** Smooth map borders at high zoom, one well-placed label per country, flags in the hover card and legend, no GPU leaks per view, and `Province(…)`/`State(…)` completion and hover in the language server.

**Architecture:** Borders are smoothed in `map.wgsl`: above a zoom threshold the fragment shader evaluates a Mitchell–Netravali-filtered indicator field per province over the 4×4 texels around the point; the winner is the fill, and the analytic gradient gives the distance to each neighbouring province, so borders follow smooth curves with exact anti-aliasing. A Rust mirror (`smooth::province_at`) keeps hover picking consistent with what is drawn. Flags come through a new default `MapSource::flag` (candidate image paths per tag; HOI4: ruling party flag, then the base flag) and a small per-view texture cache. LSP: generic over pack scopes that are written in call form (`!bare_literal`) and have objects in `GameData`.

**Tech Stack:** Rust, egui 0.37, egui-wgpu/wgpu (WGSL), egui_kittest for GPU screenshots, lsp-types.

**Spec:** `docs/superpowers/specs/2026-12-01-march-studio-part2-map-design.md` (§2 goals: 60 fps, mode switch < 50 ms; §3 game-agnostic core).

## Global Constraints

- Game-agnostic core: `march-studio-map` and `march-lsp` name no HOI4 file; game paths live in `march-hoi4`.
- Never copy game files; fixtures are hand-written.
- 60 fps pan/zoom, mode switch < 50 ms (`cargo test --release -p march-studio-map --test perf -- --ignored`).
- Works on the GL backend: no storage buffers, textures ≤ 8192 px wide.
- Renderer changes stay in shader/labels/textures (agent E adds a highlight overlay to the same crate).

## Review Focus

- One-pixel islands and one-pixel-wide straits must not vanish when smoothed (Mitchell keeps the texel's own id at its centre) — test `smooth::tests::single_pixel_survives`.
- Hover at high zoom must pick the province drawn under the cursor, not the raw raster's — test `pick_drawn_follows_smoothed_shapes`.
- Countries without a flag file (dynamic tags, mods) show the colour swatch — test `flag_falls_back_to_none`.
- Closing and reopening map tabs repeatedly must not grow GPU memory — GPU test `dropped_views_free_gpu_resources` (`Drop` calls `gpu::release_view` in every renderer `init` registered).
- Completion inside `Province(` with 13 000 provinces must stay fast and filter by typed digits or name — test `province_completion_filters_by_prefix`.

---

### Task 1: Smooth borders (shader + CPU mirror)

**Files:** Create `crates/march-studio-map/src/smooth.rs`; modify `src/map.wgsl`, `src/pick.rs`, `src/view.rs` (uniform `extra.y` = smoothing on).

- [x] Tests in `smooth.rs`: `staircase_contour_is_smooth` (on a 1:3 staircase the winner boundary along each column moves by < 0.6 px between adjacent columns sampled at 1/8 px), `single_pixel_survives`, `texel_centres_keep_their_id`.
- [x] `pub fn province_at(raster_w, raster_h, ids: &dyn Fn(i32,i32)->u32, m: [f32;2]) -> u32` with Mitchell–Netravali (B = C = 1/3) weights; `SMOOTH_ZOOM` (physical px per map px) = 4.0; the linear distance estimate is mapped back to a true distance by `DISTANCE_TABLE` (measured across a straight edge).
- [x] Shader: `smooth_sample(m)` returns winner + per-kind distances from `(W_win − W_j)/|∇(W_win − W_j)|`; used when `zoom ≥ SMOOTH_ZOOM`; old neighbour sampling below.
- [x] `pick` uses `province_at` at the same zoom.
- [x] Screenshots before/after at zoom 12 (Benelux coast) and 24; perf test still < 50 ms; commit.

### Task 2: GPU resource lifetime

**Files:** `src/gpu.rs`, `src/view.rs`.
- [x] `impl Drop for MapView` calls `gpu::release_view(id)`: for each renderer registered by `init` (weak refs), remove `views[id]` and `collect()`.
- [x] GPU test `dropped_views_free_gpu_resources` (`gpu::resident` counts).

### Task 3: Country labels

**Files:** `src/labels.rs`, `src/view.rs`.
- [x] Tests: `one_label_per_country_unless_large` (second piece only when ≥ 50 % of the largest, `SECOND_LABEL_SHARE`), `label_in_largest_landmass` (home = biggest connected land, ties by manpower), `country_label_follows_its_main_axis` (principal-axis angle from the blob's pixel covariance, |angle| ≤ `MAX_ANGLE` = 0.6 rad).
- [x] `LabelSpot` gains `angle: f32` (radians); `place` keeps turned boxes non-overlapping (`LabelBox::overlaps`, separating axes); drawing uses rotated galleys per glyph along a gentle arc.
- [x] Screenshots of labels both themes; commit.

### Task 4: Flags

**Files:** `crates/march-map/src/cache.rs` (`MapSource::flag(&self, install, tag) -> Vec<PathBuf>`, default empty), `crates/march-hoi4/src/map.rs` (ruling party from `history/countries/<TAG> - *.txt`; `gfx/flags/medium/<TAG>_<ideology>.tga`, `gfx/flags/<TAG>_<ideology>.tga`, then without ideology), `crates/march-studio-map/src/flags.rs` (`Flags` cache: tag → `Option<TextureHandle>`, decoding with `march_studio_ui::sprites::decode_image`), `src/load.rs` (`MapSpec::flags()`), `src/view.rs` (hover card and Political legend draw the flag, else the swatch).
- [x] Tests: `hoi4_flag_prefers_ruling_party` (fixture install), `flag_falls_back_to_none`; screenshot of hover card both themes; commit.

### Task 5: LSP province support

**Files:** `crates/march-lsp/src/completion.rs`, `src/hover.rs`, `src/analysis.rs`, `src/info.rs`; tests `crates/march-driver/tests/lsp_provinces.rs` (fixture install with definition.csv, states, localisation).
- [x] Tests: `province_completion_lists_ids_with_state_and_terrain`, `state_completion_lists_names`, `province_completion_filters_by_prefix`, `hover_on_province_literal` (name, state, owner, terrain), `hover_on_state_literal` (name, owner, category).
- [x] `hover::object_literal_at(text, offset) -> Option<(kind, id, start, end)>` (tokens `Ident ( Int )`); `info::object_markdown(game, kind, id)`; completion inside `X(` for pack scopes with game objects and `!bare_literal`, label = id, detail = name · state · terrain, filter text includes names; commit.

### Task 6: Finish
- [x] README/CHANGELOG notes; `git merge main`; `cargo test --workspace`; `cargo clippy --all-targets -- -D warnings`; `cargo fmt --check`.

### Task 7 (follow-up after merge): homeland labels
- [x] `march_map::Country::capital: Option<StateId>` (cache format 3); HOI4 reads the start's `capital` from `history/countries` (`country_capitals_from_history`).
- [x] Homeland = the landmass with the capital, else the most core states, else the largest; a second full label needs core states and ≥ 50 % of the homeland; colonies at least the homeland's size get a smaller (0.5×), lighter (0.55) label after all full ones (`country_label_sits_on_the_capital_landmass`, `without_a_capital_the_core_landmass_is_home`, `a_second_full_label_needs_cores_and_size`).
- [x] Text no taller than the land is thick; a crowded label is retried at 0.8× down to 8 pt before it is left out (`thin_country_gets_a_smaller_label`, `crowded_label_shrinks_before_it_is_dropped`).
