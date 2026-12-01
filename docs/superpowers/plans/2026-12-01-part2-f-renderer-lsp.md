# Part 2 track F: renderer polish and LSP province support — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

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
- Hover at high zoom must pick the province drawn under the cursor, not the raw raster's — test `smooth_pick_matches_curve`.
- Countries without a flag file (dynamic tags, mods) show the colour swatch — test `flag_falls_back_to_none`.
- Closing and reopening map tabs repeatedly must not grow GPU memory — test `dropped_views_are_forgotten` (the drop queue drains in `prepare`).
- Completion inside `Province(` with 13 000 provinces must stay fast and filter by typed digits or name — test `province_completion_filters_by_prefix`.

---

### Task 1: Smooth borders (shader + CPU mirror)

**Files:** Create `crates/march-studio-map/src/smooth.rs`; modify `src/map.wgsl`, `src/pick.rs`, `src/view.rs` (uniform `extra.y` = smoothing on).

- [ ] Tests in `smooth.rs`: `staircase_contour_is_smooth` (on a 1:3 staircase the winner boundary along each column moves by < 0.6 px between adjacent columns sampled at 1/8 px), `single_pixel_survives`, `texel_centres_keep_their_id`.
- [ ] `pub fn province_at(raster_w, raster_h, ids: &dyn Fn(i32,i32)->u32, m: [f32;2]) -> u32` with Mitchell–Netravali (B = C = 1/3) weights; `SMOOTH_ZOOM` (physical px per map px) = 2.0.
- [ ] Shader: `smooth_sample(m)` returns winner + per-kind distances from `(W_win − W_j)/|∇(W_win − W_j)|`; used when `zoom ≥ SMOOTH_ZOOM`; old neighbour sampling below.
- [ ] `pick` uses `province_at` at the same zoom.
- [ ] Screenshots before/after at zoom 12 (Benelux coast) and 24; perf test still < 50 ms; commit.

### Task 2: GPU resource lifetime

**Files:** `src/gpu.rs`, `src/view.rs`.
- [ ] `impl Drop for MapView` pushes its id to a global `DROPPED: Mutex<Vec<u64>>`; `MapPaint::prepare` drains it, removes `views[id]` and runs `collect()`.
- [ ] Unit test `dropped_views_are_forgotten` on the queue (no GPU); screenshot harness drops views between shots.

### Task 3: Country labels

**Files:** `src/labels.rs`, `src/view.rs`.
- [ ] Tests: `one_label_per_country_unless_large` (second piece only when ≥ 1.0× home size, i.e. never for France/Algeria), `label_in_largest_landmass` (home = biggest connected land, ties by manpower), `curved_label_follows_axis` (principal-axis angle from the blob's pixel covariance; labels of long thin countries tilt, |angle| ≤ 30°).
- [ ] `LabelSpot` gains `angle: f32` (radians); `place` keeps rotated rects non-overlapping (rotated-rect AABB); drawing uses rotated galleys per glyph along a gentle arc.
- [ ] Screenshots of labels both themes; commit.

### Task 4: Flags

**Files:** `crates/march-map/src/cache.rs` (`MapSource::flag(&self, install, tag) -> Vec<PathBuf>`, default empty), `crates/march-hoi4/src/map.rs` (ruling party from `history/countries/<TAG> - *.txt`; `gfx/flags/medium/<TAG>_<ideology>.tga`, `gfx/flags/<TAG>_<ideology>.tga`, then without ideology), `crates/march-studio-map/src/flags.rs` (`Flags` cache: tag → `Option<TextureHandle>`, decoding with `march_studio_ui::sprites::decode_image`), `src/load.rs` (`MapSpec::flags()`), `src/view.rs` (hover card and Political legend draw the flag, else the swatch).
- [ ] Tests: `hoi4_flag_prefers_ruling_party` (fixture install), `flag_falls_back_to_none`; screenshot of hover card both themes; commit.

### Task 5: LSP province support

**Files:** `crates/march-lsp/src/completion.rs`, `src/hover.rs`, `src/analysis.rs`, `src/info.rs`; tests `crates/march-driver/tests/lsp_provinces.rs` (fixture install with definition.csv, states, localisation).
- [ ] Tests: `province_completion_lists_ids_with_state_and_terrain`, `state_completion_lists_names`, `province_completion_filters_by_prefix`, `hover_on_province_literal` (name, state, owner, terrain), `hover_on_state_literal` (name, owner, category).
- [ ] `hover::object_literal_at(text, offset) -> Option<(kind, id, start, end)>` (tokens `Ident ( Int )`); `info::object_markdown(game, kind, id)`; completion inside `X(` for pack scopes with game objects and `!bare_literal`, label = id, detail = name · state · terrain, filter text includes names; commit.

### Task 6: Finish
- [ ] README/CHANGELOG notes; `git merge main`; `cargo test --workspace`; `cargo clippy --all-targets -- -D warnings`; `cargo fmt --check`.
