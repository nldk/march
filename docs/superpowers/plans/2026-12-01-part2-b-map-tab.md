# Studio Part 2 — Track B: the Map in the Studio shell

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans. Steps use checkbox (`- [ ]`) syntax.

**Goal:** The M1 `MapView` as a **Map** scene tab of the Studio, map
selections as `Selection::{State, Province, Country}` both ways, a
"Map & setup" Hierarchy group (Map, Countries, States), the mode and camera
remembered per project, and a read-only Inspector card for map selections
with a clickable **Used in** list.

**Spec:** `docs/superpowers/specs/2026-12-01-march-studio-part2-map-design.md`
(§2 goals: map scene tab, "Used in"); parent plan
`docs/superpowers/plans/2026-12-01-march-studio-part2.md` (Global
Constraints, Review Focus 1).

## Design

- **Shared world data without widening `StudioCtx`.** `StudioCtx` is pinned
  and built by other crates' tests, so `march-studio-ui` gets a small
  `shared` module that keeps two things in the egui context (like
  `Theme::current`): the loaded `Arc<march_map::Map>` (`shared::map(ctx)`,
  set by the shell every frame) and a **go-to request**
  (`shared::request_go_to(ctx, file, offset)`, taken by the shell once per
  frame and turned into `Action::GoTo`). Views (Inspector card, later the
  picker) read the map from there.
- **Shell (`march-studio`)**: `Tab::Map`; `panels/map.rs` owns `MapPanel`
  (one `MapView`, created at project open and loading in the background via
  `MapView::load`; `MapView::unavailable` with the reason when the pack has
  no map or the game is not installed). Per frame `MapPanel::tick` polls
  loading (also while the tab is hidden: the Hierarchy lists and the card need
  the data). In the tab: selection sync —
  external `Selection` change → map selection + camera flies there;
  map click → `Selection::State` (land) / `Selection::Province` (sea, or
  Alt+click). Mode/camera/game look saved to `.march-studio/map.json`
  (debounced; restored after the first frame).
- `march_studio_map::init(render_state)` in `main.rs` from
  `cc.wgpu_render_state`; without it a Console warning (the view already
  says the GPU renderer is missing).
- **Hierarchy**: group "Map & setup" (only when the pack reads a map): *Map*
  (opens the tab), *Countries* and *States* (expandable, filterable, rows
  `BEL Belgium` / `6 Flanders`; click selects, double-click opens the map and
  flies there).
- **Inspector**: `InspectorEnv` gains defaulted methods
  `selected() -> Selection`, `select_any(Selection)`, `check_output()`;
  `show` dispatches State/Province/Country to `ui/world.rs` cards. Data from
  `shared::map`. Model `model/used_in.rs`: `used_in(out, kind, id)` →
  `Use { label, file, offset, line }` from `symbols.refs` with
  `Target::GameObject`, labelled by the innermost enclosing definition.
- Flags: `Visuals::country_flag(tag)` (defaulted; HOI4 → `gfx/flags/TAG.tga`).
- Capital: `march_map::Country.capital` (HOI4 reads `history/countries`),
  cache format bumped.

## Tasks

- [x] 1. `march-studio-ui::shared` (map + go-to) with unit tests.
- [x] 2. `used_in` model + test on a checked sample (sema + game data).
- [x] 3. Inspector env additions + world cards (state/province/country), kittest
      test card renders from a map, Used-in click requests go-to.
- [x] 4. Shell: `Tab::Map`, `MapPanel`, loading, selection sync, persistence,
      menu/toolbar entry, go-to handling, `init` in main.
- [x] 5. Hierarchy "Map & setup" group.
- [x] 6. Tests: `map_tab_without_install_explains`, selection round trip
      map ↔ Inspector, list selection flies, persistence round trip.
- [x] 7. `Visuals::country_flag`, map capital.
- [x] 8. Screenshots (both themes) to `target/studio-screens/map-tab/`; iterate.
- [x] 9. Merge main, full test/clippy/fmt.

## Done, and limits

- Highlight: the map view (track E) syncs `cx.highlight` and takes
  `take_fit()` itself inside `MapView::ui`; the shell only turns
  `take_show()` into opening/focusing the Map tab.
- A country selection is not highlighted on the map (`MapSelection` is
  province/state based): the camera flies to the country's home continent
  (the capital's), and the Inspector shows its card.
- Camera restore goes through `MapCamera::fit`, which caps zoom at 12×: a
  saved closer zoom reopens at 12×.
- "Used in" lists names resolved to the object and constructor literals
  (`State(6)`); later uses through a variable (`let s = State(6)`) are only
  counted at the literal.
- The map cache format is bumped (capitals): the first open after updating
  rebuilds it once.
