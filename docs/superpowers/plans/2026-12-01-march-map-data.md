# MARCH Map Data Library Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A game-agnostic map data library (`crates/march-map`) that turns a
game's province bitmap, province definitions, states and countries into a
GPU-ready province raster plus lookups, borders, a fast binary cache and an
edit model — with the HOI4 reading behind an optional `GamePack` capability.

**Architecture:** `march-map` owns the generic model (`Map`), the algorithms
(raster, province stats, neighbours, border segments, outlines), the cache
and the edit model. It knows no file names: a `MapSource` trait (implemented
in `march-hoi4`) reads the game's files into a plain `MapInput`, which
`Map::build` turns into a `Map`. `march-gamepack` exposes
`GamePack::map_source() -> Option<&dyn MapSource>` (default `None`), the same
way it exposes `asset_spec()`.

**Tech Stack:** Rust 2024, no new third-party dependencies in `march-map`
except `sha2` and `thiserror` (both already workspace deps); `image` (png)
only as a dev-dependency for the render example.

**Spec:** `docs/superpowers/specs/2026-12-01-march-studio-part1-design.md`
(§1 parts 2, 4, 5) and the coordinator brief (scope 1–4); contracts 2 and 4.

## Global Constraints

- `crates/march-map/src/` never mentions `hoi4` (enforced by
  `crates/march-cli/tests/core_is_game_agnostic.rs`).
- No Paradox content in the repo: tests build tiny bitmaps/CSVs/scripts in
  code; real-install tests are `#[ignore]`.
- Dependency direction: `march-gamepack ──► march-map` (`march-map` depends
  on no MARCH crate), `march-hoi4 ──► march-map` (and `march-pdx` for reading).
- Warm load target: under 1 s on the real install (release); cold/warm
  timings measured in an ignored test.
- Every commit message ends with `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`.
- `cargo test --workspace`, `cargo clippy --all-targets -- -D warnings`,
  `cargo fmt --check` green before finishing.

## Review Focus

- Bitmap colours missing from the definitions → pixel id 0 and one
  `MapWarning::UnknownColor` per colour, never a panic (Task 2 test
  `unknown_colour_is_province_zero_with_one_warning`).
- A province listed in two states, or a state listing a province that does
  not exist → first state wins / province skipped, with a warning (Task 3
  test `province_in_two_states_first_wins`).
- Bottom-up and top-down BMPs, rows padded to 4 bytes (width 3) → same raster
  (Task 1 tests).
- Stale cache (an input file's mtime/size changes, game version changes,
  corrupt/truncated cache file) → rebuilt, never a wrong map or an error
  (Task 5 tests `stale_cache_is_rebuilt`, `corrupt_cache_is_rebuilt`).
- Horizontal wrap: provinces touching the left and right map edge are
  neighbours when `wrap_x` (Task 2 test `wrap_x_makes_edge_provinces_neighbours`).

---

## File Structure

```
crates/march-map/
  Cargo.toml
  README.md
  src/lib.rs        re-exports; MapError, MapWarning
  src/bmp.rs        24-bit BMP decoder → RgbImage
  src/input.rs      MapInput, ProvinceDef, ProvinceKind, Adjacency, State, Country, Region, MapSource trait
  src/raster.rs     ProvinceRaster (u32 ids, top-down rows), colour → id rasterising
  src/build.rs      Map::build: per-province stats, neighbours, edges
  src/map.rs        Map, Province, lookups, palettes
  src/borders.rs    BorderKind, Segment, border classification, outlines
  src/edit.rs       MapEdit, apply → inverse, Edited tracking
  src/cache.rs      binary format, fingerprint, load_cached
  src/bin.rs        little-endian writer/reader helpers
  tests/*.rs        fixture-map tests
  examples/render.rs
crates/march-gamepack/src/lib.rs   + fn map_source()
crates/march-hoi4/src/map.rs       Hoi4MapSource
crates/march-hoi4/tests/map.rs     fixture install + #[ignore] real install
```

### Task 1: Crate skeleton + BMP decoder

**Files:** Create `crates/march-map/{Cargo.toml,src/lib.rs,src/bmp.rs,tests/bmp.rs}`

**Interfaces — Produces:**
`pub struct RgbImage { pub width: u32, pub height: u32, pub pixels: Vec<[u8; 3]> }` (rows top-down, RGB);
`pub fn read_bmp(bytes: &[u8]) -> Result<RgbImage, MapError>`;
`pub fn write_bmp(img: &RgbImage) -> Vec<u8>` (24-bit bottom-up; used by tests and part 5).
`MapError` (thiserror): `Io { path, source }`, `Bitmap(String)`, `Cache(String)`, `Edit(String)`.

- [ ] Tests: `round_trips_odd_width` (width 3 → row padding), `top_down_bitmap` (negative height), `rejects_8_bit` (`MapError::Bitmap`), `truncated_is_error`.
- [ ] Implement BITMAPFILEHEADER + BITMAPINFOHEADER (≥ 40 bytes), `biBitCount == 24`, `biCompression == 0`, BGR → RGB.
- [ ] Tests pass; commit.

### Task 2: Input model, raster and province data

**Files:** `src/input.rs`, `src/raster.rs`, `src/build.rs`, `src/map.rs`, `tests/build.rs`

**Interfaces — Produces:**
```rust
pub type ProvinceId = u32; pub type StateId = u32;
pub enum ProvinceKind { Land, Sea, Lake }
pub struct ProvinceDef { id, color: [u8;3], kind, coastal: Option<bool>, terrain: String, continent: u32 }
pub enum AdjacencyKind { Crossing, Impassable }
pub struct Adjacency { from, to, kind, through: Option<ProvinceId> }
pub struct MapInput { image: RgbImage, provinces: Vec<ProvinceDef>, adjacencies: Vec<Adjacency>,
  states: Vec<State>, countries: Vec<Country>, regions: Vec<Region>, continents: Vec<String>,
  wrap_x: bool, warnings: Vec<MapWarning> }
pub struct ProvinceRaster { width, height, ids: Vec<u32> }   // 0 = no province
pub struct Province { def fields…, bbox: Rect, pixels: u32, centroid: [f32;2], label: [f32;2], neighbours: Vec<ProvinceId> }
impl Map { fn build(input: MapInput) -> Map; fn province(&self, id) -> Option<&Province>;
  fn province_at(&self, x, y) -> Option<ProvinceId>; fn raster(&self) -> &ProvinceRaster; fn warnings(&self) -> &[MapWarning] }
```
- [ ] Tests on a hand-made 6×4 map of 4 provinces: bbox, pixel count, centroid, label inside province, neighbours from raster plus `Crossing` adjacencies, coastal computed (land touching sea) when `coastal: None`, `unknown_colour_is_province_zero_with_one_warning`, `wrap_x_makes_edge_provinces_neighbours`.
- [ ] Implement: colour → id with a `HashMap<[u8;3], u32>` and a last-colour shortcut; one pass for stats; label = centroid pixel if inside, else the province pixel nearest to it.
- [ ] Commit.

### Task 3: States, countries, lookups

**Files:** `src/map.rs`, `src/input.rs`, `tests/states.rs`

**Interfaces — Produces:**
```rust
pub struct State { id, key: String, name: String, provinces: Vec<ProvinceId>, owner: Option<String>,
  controller: Option<String>, cores: Vec<String>, claims: Vec<String>, manpower: i64,
  category: Option<String>, buildings: BTreeMap<String, i64>,
  province_buildings: BTreeMap<ProvinceId, BTreeMap<String, i64>>,
  victory_points: Vec<(ProvinceId, f64)>, impassable: bool }
pub struct Country { tag: String, name: String, color: [u8;3] }
pub struct Region { id: u32, key: String, name: String, provinces: Vec<ProvinceId> }
Map::{state(id), states(), state_of(province) -> Option<StateId>, owner_of(province) -> Option<&str>,
  country(tag), countries(), state_at(x,y), owner_at(x,y), state_label(id) -> Option<[f32;2]>,
  province_palette(mode: ColorMode) -> Vec<[u8;4]> }   // indexed by province id, for a GPU lookup texture
pub enum ColorMode { Provinces, States, Political, Terrain? (no) }
```
- [ ] Tests: lookups chain pixel → province → state → owner; `province_in_two_states_first_wins`; unknown province in a state warns; political palette uses owner colour, sea = fixed water colour.
- [ ] Commit.

### Task 4: Borders and outlines

**Files:** `src/borders.rs`, `tests/borders.rs`

**Interfaces — Produces:**
`pub struct Segment { x0: u32, y0: u32, x1: u32, y1: u32 }` (pixel-corner coordinates, axis-aligned, merged runs);
`pub enum BorderKind { Province, State, Country, Coast }` (ordered by strength);
`Map::borders() -> Vec<(Segment, BorderKind)>`; `Map::state_outline(id) -> Vec<Segment>`; `Map::country_outline(tag) -> Vec<Segment>`.
Edges between province pairs are computed once in `build` (vertical runs per column, horizontal runs per row; wrap adds the edge at x = 0 and x = width) and classified on demand, so edits need no recompute.
- [ ] Tests: 4×4 map with two states → state outline lengths; coast vs country classification; runs merged (one segment for a straight 4-pixel boundary).
- [ ] Commit.

### Task 5: Cache

**Files:** `src/bin.rs`, `src/cache.rs`, `tests/cache.rs`

**Interfaces:**
```rust
pub trait MapSource: Send + Sync {
    fn version(&self, install: &Path) -> Option<String>;
    fn inputs(&self, install: &Path) -> Vec<PathBuf>;   // files and folders; mtime+size fingerprint
    fn read(&self, install: &Path) -> Result<MapInput, MapError>;
}
pub enum CacheStatus { Hit, Built }
pub fn load_cached(source: &dyn MapSource, install: &Path, cache_dir: &Path) -> Result<(Map, CacheStatus), MapError>;
pub fn cache_path(source, install, cache_dir) -> PathBuf  // <cache_dir>/<version>/map.bin
```
File: magic `MARCHMAP`, format u32, sha256 fingerprint (format, version, every input path + size + mtime), then `MapInput` with the image stored as the id raster RLE-encoded. Writes atomically (temp file + rename); a cache write failure is not an error.
- [ ] Tests (fake `MapSource` counting `read` calls): second load is `Hit` and equal map; `stale_cache_is_rebuilt` (touch input), `corrupt_cache_is_rebuilt`; version change → different path.
- [ ] Commit.

### Task 6: Edits

**Files:** `src/edit.rs`, `tests/edit.rs`

**Interfaces:**
```rust
pub enum MapEdit { SetOwner{state, owner: Option<String>}, SetController{..}, SetCores{state, cores},
  SetClaims{..}, SetManpower{..}, SetCategory{..}, SetBuilding{state, province: Option<ProvinceId>, building, level: Option<i64>},
  SetStateName{..}, MoveProvince{province, to: StateId}, AddState(State), RemoveState(StateId),
  SetCountryColor{tag, color} }
Map::apply(&mut self, edit: MapEdit) -> Result<MapEdit /* inverse */, MapError>;
Map::edited() -> &Edited { states: BTreeSet<StateId>, provinces: BTreeSet<ProvinceId>, countries: BTreeSet<String> };
Map::clear_edited();
```
Removing a state requires it to have no provinces (move them first). `AddState` with an existing id is an error.
- [ ] Tests: apply + inverse restores the map (`==`); move province updates `state_of`, both states' lists and borders; edited sets.
- [ ] Commit.

### Task 7: GamePack capability + HOI4 source

**Files:** `crates/march-gamepack/{Cargo.toml,src/lib.rs}`, `crates/march-hoi4/{Cargo.toml,src/lib.rs,src/map.rs}`, `crates/march-hoi4/tests/map.rs`, root `Cargo.toml` (workspace dep).

HOI4 reading: `map/default.map` (`definitions`, `provinces`, `adjacencies`, `continent` file names), `definition.csv` (`id;r;g;b;type;coastal;terrain;continent`), `adjacencies.csv` (`From;To;Type;Through;…`, `-1` → none, `impassable` → `Impassable`, else `Crossing`, last line `-1;…` ends it), `continent.txt`, `history/states/*.txt` (history blocks dated ≤ 1936.1.1 applied in date order; `owner`, `controller`, `add_core_of`, `add_claim_by`, `buildings` incl. `<province> = { … }`, `victory_points`), `map/strategicregions/*.txt`, `common/country_tags` (stop at `dynamic_tags`), `common/countries/<file>` + `common/countries/colors.txt` (`rgb`/`hsv`, `colors.txt` wins), English loc (`<TAG>`, else `<TAG>_DEF`; state/region keys). `wrap_x = true`.
- [ ] Fixture install test through `pack.map_source()` + `load_cached`; `#[ignore]` real-install test printing cold/warm timings and counts.
- [ ] Commit.

### Task 8: Render example, docs, finish

- `crates/march-map/examples/render.rs`: finds the install (`MARCH_GAME_DIR` or the pack's `detect_install`), loads through the cache, writes `target/map-political.png` (political palette, state borders grey, country borders black, coast dark).
- Docs: contract 2 §6 (`map_source`) and §7 (HOI4 map), contract 4 crate table + dependency graph (no new diagnostic codes: map problems are `MapWarning`s), `crates/march-map/README.md`, CHANGELOG.
- [ ] `git merge main`, full test/clippy/fmt, ignored tests, run example; commit.
