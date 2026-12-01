# MARCH Studio — Part 2 Design (map view and map picker)

Date: 2026-12-01
Parent: `docs/superpowers/specs/2026-12-01-march-studio-part1-design.md` (§1 parts list)
Depends on: part 1 (shell, SpriteCache, Inspector, document model) and the map data
library `march-map` (being built; plan `docs/superpowers/plans/2026-12-01-march-map-data.md`).
Mockups: `.superpowers/brainstorm/5325-1796127273/content/studio-unity-v2.html` (map
scene), `state-picker-v3.html` (field → map picker).

## 1. Intent and why

The user wants to pick states, provinces and countries on a map instead of
knowing numbers (`State(6)` is Flanders, not Brabant — exactly the kind of
mistake this prevents), and to see the map in the Studio like a Unity scene. In
the user's words: "if you have an event that takes a province or a focus that
takes one, if you click on the box for the province the picker opens and you
can pick". Later parts (4: 1936 setup, 5: map editing) build on this view.

Map look, decided by the user: **eventually the game's own look (C)**, built in
stages: **A** political/state modes first, then **B** information modes, then
**C** the game look. Rendering approach decided by the user: **GPU shader on
wgpu** (option 1).

## 2. Goals, non-goals, anti-goals

### Goals (part 2)
- **Map scene tab**: GPU-rendered map of the installed game (plus the mod's own
  changes once part 4 exists), smooth pan/zoom (wheel, drag, keyboard), fit-to-
  selection, minimap optional.
- **Stage A map modes**: *Political* (states coloured by owner's map colour,
  country borders thick, state borders thin), *States* (each state a distinct
  colour), plus *Selection highlight* overlay; labels (country names at large
  zoom-out, state names when zoomed in) rendered with the theme's fonts.
- **Stage B map modes** (after A works): Terrain, Strategic regions, Supply
  areas (or the 1.20 supply nodes/hubs — follow what the game actually uses),
  Resources, Buildings (factories/dockyards/infrastructure), Victory points,
  Continents; a legend panel per mode.
- **Stage C** (after B): the game's own look — terrain/colour textures, water,
  rivers, borders like in game; political colours blended over it. Read from
  the user's install at runtime; nothing shipped.
- **Hover** shows a tooltip card: province id, state id + name, owner/controller
  (flag), cores, category, key buildings; **click** selects (Inspector shows the
  state's data read-only in part 2; editable in part 4).
- **Map picker**: every field/param whose type is a State, Province or Country
  (or a list of them) gets a 🗺️ button in the Inspector, condition/effect rows
  and the event/focus editors; also a 🗺️ gutter action next to `State(…)`,
  province literals and tags in code boxes. Opens a modal map with search
  (names, ids, tags), mode switcher, "show only <tag>" filter, single or
  multi-select per the field's type, and Use/Cancel. The chosen value is
  written as an `EditOp` with a name comment (`State(6) // Flanders`).
- **Filter preview**: for a `for (s in states where (…))` or `where` clause
  under the cursor/selection, highlight which states it selects (evaluated by
  the checker's comptime machinery against game data).
- **"Used in"** in the state Inspector: where the state/country appears in the
  mod (from `CheckOutput.symbols`), clickable.
- Performance: 60 fps pan/zoom on this machine; map ready in under 1 s warm
  (march-map cache) after the project opens; mode switches under 50 ms.

### Non-goals (later parts)
- Editing owners/cores/buildings (part 4), moving provinces or painting (part 5).
- 3D terrain; unit/army display; date scrubbing.

### Anti-goals
- A second source of truth for map data: always the installed game (+ later the
  mod's overrides) via march-map, never copied data.
- Studio unusable without HOI4 installed: the map tab explains what's missing
  and the picker falls back to a searchable list.
- Pick results that disagree with the compiler (e.g. picker offers a state the
  checker rejects): picker items come from the same `GameData` the checker uses.

## 3. Constraints
- egui 0.37 / eframe wgpu backend; custom rendering via egui's wgpu paint
  callback (`egui_wgpu::Callback`) with our own pipeline and WGSL shaders.
- Province id raster as an integer texture (R32Uint/R16Uint), per-province
  colour lookup as a storage buffer or 1-D/2-D texture; border detection in the
  fragment shader (neighbour sampling) or precomputed border mask from march-map.
- Game-agnostic core: rendering crate knows "provinces, states, countries,
  colours", not HOI4; game specifics come through march-map's trait / the pack.
- Picker integrates through part 1's interfaces (Inspector field widgets,
  `StudioCtx`, `EditOp`), additively.

## 4. Approaches considered

| Option | Trade-off |
|---|---|
| **GPU shader on wgpu (chosen)** | Instant recolouring (update the small colour table), crisp borders at any zoom, hover/picking via id texture, foundation for stage C and part 5 painting. More upfront work (custom wgpu pipeline in egui). |
| CPU-rendered image | Simpler; every recolour redraws ~11 M pixels (lag), blurry/blocky zoom, C would need a rewrite. |
| Vector polygons in egui | Too slow for ~13 000 provinces; bitmap→polygon conversion is a project itself. |

## 5. Architecture
- New crate `march-studio-map` (core): `MapRenderer` (wgpu pipeline, textures,
  colour table, zoom/pan camera, label layout), `MapMode` trait (colour per
  province + legend + tooltip lines) with built-in modes (political, states;
  B modes as data-driven modes over march-map data), `MapView` widget (scene
  tab), `MapPicker` modal (`fn pick(ui, cx, kind: PickKind, current) ->
  Option<Picked>`), hover/selection via a CPU-side id raster lookup (exact, no
  GPU readback).
- `march-map` provides the data (province raster, definitions, states,
  countries, adjacency, borders, B-mode data); add what B needs there.
- Integration in Inspector / rows / code boxes / focus & event editors through a
  small hook in `march-studio-ui` (e.g. `StudioCtx::pick_on_map(kind, …)`), so
  views don't depend on the map crate directly.

## 6. Stages and order
1. Renderer + Political/States modes + pan/zoom + hover/select + labels.
2. Picker modal + field integration everywhere + code-box gutter action +
   filter preview + "Used in".
3. Stage B modes with legends.
4. Stage C game look.
Each stage is mergeable and testable on its own.

## 7. Decided by the user
- Map picker on any state/province/country field; map as a Studio scene.
- Map look C, delivered A → B → C.
- GPU shader rendering on wgpu.

## 8. My calls (correctable)
- Modal picker (not docked) with search, filter, multi-select by field type.
- Name comments written next to picked ids (`// Flanders`).
- CPU-side id lookup for hover/picking (no GPU readback latency).
- Filter preview for `where` clauses.
- Without a game install: list-based picker fallback.
- **Provinces in MARCH** (gap found while reviewing this design): MARCH has
  `State(6)` but no way to write a province. Part 2 adds a `Province` scope/
  reference type with the literal `Province(1234)`, defined through pack data
  like `State` (HOI4 effects/triggers that take province ids — building
  construction on a province, victory points, etc. — get `Province`-typed
  params in the overlay), checked against `GameData` like states. Contract 1/2
  and the guide are updated. The picker's province mode writes `Province(n) //
  <state name>, province n`.

## 9. Left to the builder
- Texture formats, shader details, label placement algorithm, tooltip styling
  within the theme, camera easing, how B modes map onto the 1.20 data files.
