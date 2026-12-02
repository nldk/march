# march-studio-map

MARCH Studio's map scene: the installed game's map, drawn on the GPU with a
custom wgpu pipeline inside egui. Data comes only from `march-map` through
the project's game pack (`GamePack::map_source()`); the crate names no game.

```rust
// Once, when the app starts (eframe's wgpu render state):
march_studio_map::init(cc.wgpu_render_state.as_ref().unwrap());

// The scene tab:
let mut view = march_studio_map::MapView::new();
view.ui(ui, &mut studio_ctx); // loads the map in the background the first time
```

Without `init` the view still loads, hovers and selects, and says the GPU
renderer is not set up. `init_with` takes the egui renderer's MSAA sample
count and depth format when they are not eframe's defaults (1, none).

## How it draws

- The province raster is an `R32Uint` texture (uploaded once per map).
- Two 256-wide lookup textures per view, indexed by province id: colour
  (`Rgba8Unorm`, alpha = how much it covers the base) and info
  (`Rgba32Uint`: state, owner, mode group, flags). A mode switch or a
  selection uploads only these (~270 KB).
- `map.wgsl` colours each screen pixel, wraps x, supersamples when zoomed
  out, and finds borders by sampling neighbours: province < state < group
  (strategic regions, continents) < country < coast, widths and fades by
  zoom. Selection is a tinted fill and an accent outline; the hovered state
  is lightened.
- Zoomed in (from `smooth::SMOOTH_ZOOM` = 4 screen pixels per map pixel)
  shapes are smoothed instead: each nearby province's indicator is
  filtered with a Mitchell–Netravali cubic over the 4×4 pixels around the
  point, the largest wins, and the gradient gives the distance to each
  border, so borders are curves with exact anti-aliasing rather than pixel
  stairs (one-pixel islands keep their pixel). `smooth.rs` is the CPU
  mirror; hover picking (`pick::pick_drawn`) uses it so what is picked is
  what is drawn. Rivers get a cubic B-spline of the river mask there too.
- A dropped `MapView` frees its uniform buffer and lookup textures in
  every renderer set up with `init` (and the map's raster and look
  textures once no view shows them).
- The game look (`MapSource::look`): land colour map with relief from the
  height map, water colour map darkened with depth, a smooth river mask;
  mode colours blend over it (`MapMode::look_blend`). Decoded on the
  loading thread; toggled in the toolbar.
- Country names: the full label sits on the country's homeland, the
  connected landmass holding its capital (`Country::capital`, from the
  game's country history; else the piece with the most core states, else
  the largest). Another piece gets a full label only when it holds core
  states and is at least half the homeland (a split country); a colony at
  least the homeland's size gets a smaller, lighter label after every full
  one, where there is room. Labels are turned along the piece's main axis
  (pixel covariance, at most ±0.6 rad) and gently bent with it, drawn
  glyph by glyph, no taller than the land is thick; a crowded label is
  tried smaller (down to 8 pt) before it is left out. Labels never
  overlap (turned boxes, separating axes). State names stay level.
- Flags in the hover card and the political legend come from
  `MapSource::flag` (HOI4: the start's ruling party, then the plain flag;
  medium size), decoded once per tag; set by `load`, or
  `MapView::set_flag_source(spec.flags())` for a view of a map loaded
  elsewhere. Without one the country's colour swatch shows.
- Labels, mode markers (supply hubs, railways, victory points), toolbar,
  legend and hover card are egui shapes on top. Hover and click use the CPU
  raster (`pick`), never GPU readback; land smaller than 10 points on
  screen is picked within 6 points of the cursor.

## API

- `MapView`: `new`, `with_map(Arc<Map>)`, `with_loaded(Loaded)`,
  `unavailable(Unavailable)`, `load(MapSpec, &Context)`, `ui(ui, cx)`,
  `show(ui)`; `mode`/`set_mode`, `selection` (`MapSelection { province,
  state, owner }`), `select_province`, `select_state`, `clear_selection`,
  `hovered`, `fit_selection`, `fit_map`, `camera`/`camera_mut`,
  `province_on_screen`, `game_look` (pub field), `has_game_look`.
- `MapSpec::from_pack(pack)` (install from `MARCH_GAME_DIR` or the pack's
  detection, cache in `$MARCH_CACHE_DIR/packs/<id>` or the user cache) and
  `MapSpec::load()`.
- `MapMode`: `Political`, `States`, `Terrain`, `StrategicRegions`,
  `Supply`, `Resources`, `Buildings(i)` (index into `Scene::buildings`,
  every building in the data), `VictoryPoints`, `Continents`.
- `Scene` (tables, labels, region index), `modes::{colors, legend,
  overlay, detail}`, `pick::pick`, `labels::place`, `MapCamera`.

## Tests

`cargo test -p march-studio-map` runs without a GPU or the game. Needing
both (ignored):

```sh
cargo test -p march-studio-map --test screens -- --ignored --nocapture   # target/studio-screens/map_*.png, frame time
cargo test --release -p march-studio-map --test perf -- --ignored --nocapture  # mode switch < 50 ms
```

## Map picker

`PickerHost` (one per project in the shell) takes a view's
`StudioCtx.picker` request each frame, loads the map once (or shows a
list without the game), shows `MapPicker` and applies the `EditOp`s the
request's `on_pick` returns (a failed edit is a toast).

- `MapPicker::open(PickRequest)`, `.with_fallback(Catalog)` (what to list
  without a map: `Catalog::from_sources`), `.with_matching(..)` (the
  checker's answer for the constraint), `.with_eval(..)`,
  `ui(ctx, PickerMap::{Ready, Loading, Missing}) -> Option<PickOutcome>`
  (`Chosen(Vec<EditOp>)` or `Cancelled`).
- Single or list by `PickKind`; a click toggles in a list (order kept, no
  duplicates); `current` is preselected and framed; search by name, id,
  `State(6)` or tag; "Show only" dims other countries; the constraint
  (`owner == BEL`) dims and refuses what does not match, with the reason.
- `on_pick` runs inside `march_studio_ui::pick::with_names`, so
  `Picked::to_march` writes `State(6) // Flanders`.
- `MapView` picker mode: `set_pick_mode`, `take_clicked`, `set_marked`,
  `set_dimmed`, `fly_to`.

Screenshots: `cargo test -p march-studio-map --test picker_screens --
--ignored` (target/studio-screens/picker_*.png).
