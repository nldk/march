# march-map

The map data under MARCH Studio's map view, map picker and its setup and
map editors. It works for any game: a game pack supplies a `MapSource`
(`GamePack::map_source()`; contract 2 §6) that reads the game's files into a
plain `MapInput`. This crate builds everything else from that.

```rust
let source = pack.map_source().expect("game has a map");
let (map, status) = march_map::load_cached(source, &install, &pack_cache_dir)?;

let province = map.province_at(x, y);            // pixel → province id (0 = none)
let state = map.state_of(id);                    // → state id
let owner = map.owner_of(id);                    // → country tag
let provinces = &map.state(6).unwrap().provinces;
let colors = map.palette(ColorMode::Political);  // RGBA per province id
```

- **Raster**: `map.raster()` is one `u32` province id per pixel, rows
  top-down. Upload it as an `R32Uint` texture and colour it in a shader
  with a `palette(…)` lookup texture; repaint the map by uploading a new
  palette (a few KB), not a new raster.
- **Provinces**: definition (`kind`, `terrain`, `continent`, colour),
  bounding box, pixel count, centroid, `label` (a pixel inside, near the
  centre), `neighbours` (from the raster and crossings), `coastal`.
- **States, countries, regions** as the game sets them up at its start date
  (a country's `capital` state included, when the source knows it).
- **Information data**: state `resources`, `supply_nodes()` (supply
  hubs) and `railways()` (level and provinces), strategic regions,
  continents and terrain names.
- **Look**: `MapSource::look(install)` names the game's own map pictures
  (colour, water, height and river maps) for a viewer to read at runtime;
  `read_bmp8` decodes the 8-bit indexed height and river maps. They are
  not part of the cache.
- **Borders**: `borders()` gives every boundary between provinces as merged
  axis-aligned segments on pixel corners, each with a `BorderKind`
  (`Province < State < Country < Coast`); `state_outline(id)` and
  `country_outline(tag)` give one area's outline. The kind is decided when
  asked, so ownership edits need no recompute.
- **Cache**: `<pack cache>/<game version>/map.bin`, rebuilt when the game
  version or any input file's size or modification time changes, or when
  the file is damaged. HOI4 1.20: cold 0.5 s, warm 0.14 s (release; dev
  builds optimise this crate too, warm 0.13 s, cold 1.1 s).
- **Edits**: `map.apply(MapEdit::…)` returns the inverse edit (undo/redo);
  `map.edited()` lists the states, provinces and countries changed and
  whether the raster changed. Edits cover owners, controllers, cores,
  whole-state replacement, moving provinces between states, adding and
  removing states, countries, province definitions, new provinces and
  painted pixels. Nothing is written to game files yet.

Problems in game data never stop loading: they are `map.warnings()`
(unknown bitmap colours, provinces in two states, …).

Render the installed game's political map to `target/map-political.png`:

```sh
cargo run --release -p march-map --example render
```

The crate's `src/` never names a game (`core_is_game_agnostic` test); the
example uses the HOI4 pack.
