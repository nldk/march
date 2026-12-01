# MARCH Studio — Part 1 Design (shell, focus tree editor, event editor)

Date: 2026-12-01
Parent spec: `docs/superpowers/specs/2026-11-30-march-design.md`
Mockups (brainstorm session): `.superpowers/brainstorm/5325-1796127273/content/`
(`studio-overview.html`, `studio-unity-v2.html`, `state-picker-v3.html`)

## 1. Intent and why

The user wants to make HOI4 mods **mostly visually**, in an editor that feels
like the **Unity editor**, but for HOI4 modding with MARCH. Things that are
awkward visually get a **MARCH code box**. Everything the editor makes is
saved as normal `.march` files (MARCH stays the source of truth), so the same
project still works with `march build`, VS Code and the language server.

The whole Studio is too big for one step (it ends with a full map editor), so
it is split into parts, agreed with the user in this order:

1. **Studio shell + focus tree editor + event editor** ← this document
2. Map view + map picker on every state/province/country field
3. More content types (national spirits, decisions, characters) — each needs
   new MARCH syntax first
4. 1936 setup editing (owners, cores, buildings, country setup)
5. Map editing (provinces between states, new states, then provinces/terrain)

User's words that set the bar: "you should be able to do anything", "like the
unity editor … only it is an editor for hoi4 modding with march", "most things
visually, only certain things need a box with march".

## 2. Goals, non-goals, anti-goals

### Goals (part 1)
- A desktop app `march-studio` (Rust, egui on wgpu) with a Unity-style docked
  layout: toolbar with ▶ Play, Hierarchy, Scene (tabs), Inspector, Project /
  assets, Console. Panels can be moved, docked, tabbed; layout is remembered.
- Open an existing MARCH project or create a new one (same as `march new`).
- **Focus tree editor**: canvas showing the tree exactly as HOI4 lays it out
  (reusing the HOI4 pack's layout code); select, drag to move (writes
  `@layout`), draw prerequisites (AND/OR), mark mutually exclusive, add/delete
  focuses, edit a focus in the Inspector (name, description, icon, time,
  available/bypass conditions, reward).
- **Event editor**: an in-game-like preview of the event (title, picture,
  description, options) with click-to-edit text; Inspector for target/scope,
  conditions (`when`), triggered-only / mean time to happen, hidden, news, and
  per-option effects.
- **Visual condition and effect lists**: rows built from the pack data
  (effects, triggers, properties, iterators, scope links), with nesting
  (`if/else if/else`, `&&`/`||`/`!` groups, scope changes, `for` loops), typed
  value inputs (numbers with units, enums, tags, references to focuses/events).
  Anything the lists can't show is a **MARCH code box** in place, with syntax
  highlighting and live errors; any list can be switched to code and back when
  the code is representable as rows.
- **Live checking**: the real parser + type checker run on every edit; errors
  and warnings show in the Console and on the item (red outline/marker) with
  "go to".
- **▶ Play**: build, install (same safety rules as `march install`), start
  HOI4 (via Steam). **Build** and **Preview** also available.
- **Undo/redo** for every edit.
- **Plays well with hand-written code**: files on disk are the truth; external
  changes (VS Code, git) reload live; Studio's edits change only the parts of
  the file they touch and keep comments and formatting style of untouched code.

### Non-goals (part 1; later parts)
- Map view and map picker (part 2) — in part 1, state/province/country fields
  are text/dropdown inputs with search; the 🗺️ button is reserved in the UI.
- National spirits, decisions, characters, setup and map editing (parts 3–5).
- Functions/classes/`extend` editing as visual objects: they are shown in the
  Hierarchy and edited in a code tab (full MARCH editor tab with highlighting
  and errors).
- Collaboration, multiplayer editing, a plugin system.
- Launching HOI4 directly into a chosen country (HOI4 has no supported command
  line for it).

### Anti-goals (would be failure even if it "works")
- Studio corrupting or reformatting the user's hand-written code beyond the
  parts it edits, or losing comments.
- A separate project format: the Studio must not store mod content anywhere
  except `.march` files (UI state like panel layout is fine in a dotfile).
- Getting out of sync with the compiler: what the Studio shows as valid must
  be exactly what `march build` accepts (same parser/checker, no second
  implementation).
- Visual lists that can express things the language can't, or silently drop
  code they can't show.
- A sluggish editor (typing or dragging must stay smooth on large mods).

## 3. Constraints
- Rust, **egui** (eframe with the **wgpu** backend), **egui_dock** for docking
  (user's decisions). Linux first (user's platform), Windows and macOS should
  work (egui/wgpu are cross-platform).
- Reuse existing crates: march-syntax (parse, format), march-sema (check),
  march-driver (project compile), march-build (session, build, install),
  march-hoi4 (pack, layout, preview positions), march-gamepack (pack data),
  march-assets (icons), march-check (lints).
- Game-specific UI (what an event or focus looks like, which fields are shown)
  must come from the pack / construct schemas where possible, so later parts
  and other games fit. Where HOI4-specific rendering is unavoidable (event
  window look, focus box look), it lives behind a pack-side "visuals" seam,
  not hard-coded in the core of the Studio.
- No network access from the Studio except what the build already does (git
  libraries).

## 4. Approaches considered

| Option | Trade-off |
|---|---|
| **egui + egui_dock on wgpu (chosen by user)** | Fast to build tool UIs (forms, trees, canvases, drag & drop), docking like Unity, GPU canvas for focus trees now and the map later via wgpu paint callbacks. Looks "tool-like"; styling limited. |
| iced on wgpu | Nicer default look, more structure; docking, big custom canvases and many forms are more work; smaller editor ecosystem. |
| Bevy engine + bevy_egui | Closest to "a game engine editor", 3D-ready; heavy, slow compiles, churn between versions, overkill until the map editor. |

## 5. Architecture

New crate `crates/march-studio` (binary `march-studio`; also `march studio`
subcommand that launches it if installed together — builder's call how).

```
UI (egui, egui_dock)
 ├── panels: Toolbar, Hierarchy, Scene tabs, Inspector, Project, Console
 ├── editors: FocusTreeEditor, EventEditor, CodeTab
 └── widgets: ConditionList, EffectList, ValueInput, CodeBox, IconPicker
        │ edits (commands with undo)
Document model
 ├── ProjectModel: files (text + AST + version), check results, pack, game data
 ├── Edit operations on the AST → minimal text edits (source-preserving)
 └── File watcher → reload on external change
        │
Existing crates: parse / check / format / build / install / layout
```

### 5.1 Source-preserving edits (key decision)
Edits are expressed as operations on declarations (e.g. "set field `time` of
focus X to 35 days", "add prerequisite B to focus X", "replace option 2's body
with this code"). Each operation is applied by **rewriting only the text span
of the affected node** (using AST spans from the parser), re-printing just that
node with the formatter's rules, then re-parsing. Untouched text (including
comments and the user's formatting) stays byte-identical. New declarations are
appended at a sensible place (end of the tree / file). If the formatter cannot
print a node without changing surrounding layout, fall back to re-printing the
smallest enclosing declaration.

The formatter currently prints whole files; the builder adds a "print one node"
entry point in march-syntax (additive).

### 5.2 Visual lists ↔ MARCH
- A condition/effect list is a view over a block's statements. Each statement
  the list understands becomes a row (property op, effect call with params,
  trigger, `if/else`, `&&/||/!` group, scope change, `for`); anything else
  (raw `paradox {}`, function calls with complex args, comptime code) becomes
  an inline **code row** showing the MARCH text, editable in place.
- Rows are generated from pack data: effect/trigger/property names, parameter
  types/units, enums. The "+ add" menu is searchable and grouped (Country /
  State / Character; Politics / Industry / Military …; grouping data in the
  pack overlay, defaulting to "Other").
- "Switch to MARCH code" turns the whole block into a code box; switching
  back is allowed when every statement is representable as rows.

### 5.3 Live checking
Edits are debounced (~150 ms) and the project is re-checked off the UI thread
(march-sema with its comptime budget). Results update the Console and per-item
markers. The UI never blocks on a check.

### 5.4 ▶ Play
Build (current variant) → install into the game's mod folder (respecting the
install marker / `--force` rule; Studio asks before forcing) → enable? (HOI4
launcher playsets can't be changed safely from outside — the Studio tells the
user once to enable the mod in the launcher) → start HOI4 via Steam
(`steam -applaunch 394360`, app id from the pack). ⏹ just stops watching; the
game is not killed. After a game session, the Console shows `march log`
results (error.log entries mapped to source).

### 5.5 Pack-side visuals seam
A generic interface in a new small crate or in march-gamepack for "how to
draw a construct": focus box size/spacing (from layout), event window
template, icon lookup (GFX name → image from the game install or mod
`icons/`, decoded from DDS for display). HOI4 implements it in march-hoi4.
Game images are read from the user's install at runtime, never shipped.

## 6. Focus tree editor (details)
- Canvas: pan/zoom, grid in HOI4 units, focus boxes with icon (real game/mod
  icon), name, days; prerequisite lines (solid AND, dashed OR), red exclusive
  markers; selection, multi-select, box-select.
- Drag a focus: writes `@layout(x:, y:)` (or `below/rightOf/leftOf` when
  snapped next to a focus — builder's call how to offer this), positions
  computed by the pack's layout so the canvas equals the game.
- Draw a prerequisite: drag from a focus's bottom edge to another focus;
  holding a modifier makes it an OR with an existing prerequisite group.
- Mutually exclusive: context menu on two selected focuses.
- New focus: double-click empty space or "+ focus" (name prompt).
- Delete: removes the declaration and references to it (requires/excludes),
  warns about save compatibility (W1130 rules) before removing.
- Inspector: name, description, icon (picker grid of game + mod icons with
  search), time (days), weight-related tree settings for the tree itself,
  available / bypass (condition lists), reward (effect list), `@id`,
  advanced code box.

## 7. Event editor (details)
- Preview pane: HOI4-like event window (title, picture from the game/mod,
  description, option buttons) with click-to-edit text; picture picker.
- Inspector: fires for (scope type + target), when (condition list),
  triggered-only vs mean time to happen, hidden, news, fire only once (fields
  as the pack construct defines them), immediate/after blocks, options (add,
  remove, reorder; each with its effect list and AI weight if the construct
  has it).
- "Fired by" list: where `fire(this event)` appears (from the checker's
  resolution data when available).

## 8. Shell (details)
- Hierarchy: Focus trees, Events, Functions & classes, Tests, Other
  declarations (grouped by construct keyword from the pack), plus source files.
  Search/filter. Create via context menu.
- Scene tabs: one per open editor (focus tree, event, code file).
- Project panel: icons/flags (thumbnails), loc CSV, mod.toml (simple form for
  name, version, game version, mods, variants).
- Console: build/check diagnostics with go-to, game log translation, build
  output.
- Toolbar: ▶ Play, Build, Preview, variant selector, undo/redo.
- Settings: game folder, mod folder (defaults detected), theme (dark/light).
- Panel layout and open tabs saved in `.march-studio/layout.json` in the
  project (git-ignorable; added to the `march new` .gitignore).

## 8a. Polished look (user requirement: "make the UI polished")
egui's default look is a plain debug-tool style; the Studio must not look like
that. Requirements:
- **Custom theme** (dark default + light): own colour palette, rounded corners,
  soft shadows on floating windows/menus, consistent spacing scale, hover and
  selection states on every interactive element, focus rings for keyboard use.
- **Typography**: a proper UI font (e.g. Inter) and a monospace code font
  (e.g. JetBrains Mono), bundled (open licences), clear size hierarchy.
- **Icon set**: one consistent icon font (e.g. Phosphor or Lucide via an egui
  icon crate) for toolbar, hierarchy, inspector and menus — no mixed emoji.
- **Motion**: short animations for panel/tab changes, hover, drag previews,
  canvas pan/zoom easing, toasts for build results.
- **Custom-drawn canvases**: focus boxes, connection lines, event window drawn
  with care (anti-aliased, game icons and pictures, subtle depth), not default
  widgets.
- **Empty states and onboarding**: welcome screen (recent projects, new
  project), helpful empty panels ("No events yet — + New event").
- **Themes (user's choice):** default **"Wartime"** — HOI4-inspired: dark
  olive/brown backgrounds, brass/gold accent, serif headings (UI text stays a
  readable sans), sharp-ish corners, thin brass borders on panels and the
  selected focus. Second theme **"Slate"** — modern IDE: calm dark grey, one
  blue accent, more rounding and space. Switchable in Settings (live, no
  restart); each has a light variant only if cheap (not required). Reference
  mockup: `.superpowers/brainstorm/5325-1796127273/content/theme-options.html`
  (cards B and A).
- Themes are data (a palette + style table), so more can be added later.
- A polish review pass at the end of part 1 (screenshots of every panel and
  editor reviewed against these points).

## 8b. Saving (decided by the user: explicit save + autosave)
- Edits live in the Studio's in-memory document until saved. **Ctrl+S** saves
  the current file, **Ctrl+Shift+S** all; unsaved items/files show a dot in
  the Hierarchy and tabs; ▶ Play / Build / Preview save all first; closing
  asks about unsaved changes.
- **Autosave** (Settings, on by default, every 2 minutes and on window
  focus loss) writes all unsaved files; it is a safety net, not per-edit.
- The file watcher ignores the Studio's own writes (compare content hash).
- **External change** (VS Code, git) to a file with **no** unsaved Studio
  changes: reload silently. With unsaved changes: dialog *Keep my changes*
  (Studio overwrites on next save) / *Load the file* (discard mine) / *Show
  diff*.
- **Undo/redo** history is per file and survives saves; it is cleared for a
  file that is reloaded from disk (with a toast saying so).

## 9. Decided by the user
- A Unity-like editor for HOI4 modding with MARCH; mostly visual, MARCH code
  boxes for the rest; everything saved as MARCH.
- Map picker on any state/province field (part 2), full map editing eventually
  ("you should be able to do anything").
- The five-part order above.
- Rust, GPU framework; egui (option A).
- The UI must look polished (§8a); default theme "Wartime" (HOI4-inspired),
  with "Slate" (modern IDE) selectable.
- Saving: explicit save like Unity plus periodic autosave (§8b).

## 10. My calls (correctable)
- Files on disk are the truth; Studio and hand edits coexist; live reload.
- Source-preserving node-level rewrites (§5.1).
- Condition/effect rows from pack data with grouping data in the overlay.
- ▶ Play starts HOI4 via Steam and does not touch launcher playsets.
- Studio is a separate binary (`march-studio`), reusing crates directly rather
  than through the language server.
- Pack-side visuals seam for HOI4-specific drawing.
- **Pack data for visual rows is in part 1's scope** (builder check Q2): the
  mechanism (rows from pack data) plus hand-typed overlay data for the most
  used HOI4 effects/triggers/properties — target ~150, chosen from what vanilla
  focus trees and events use most (count them in the 1.20 files), grouped into
  categories (Politics, Stability & war support, Industry & buildings, Military,
  Diplomacy, Ideas & characters, Flags & variables, Events & flow) with
  human-readable labels and parameter labels. New optional overlay fields:
  `label`, `group`, per-param `label` (additive, contract 2). Every other
  effect/trigger (generated layer, `raw` params) still appears in the "+ add"
  menu as a generic row with one input per named parameter; without a game
  install only overlay entries appear. Overlay names stay validated against the
  real 1.20 docs (ignored test).
- **Layout rules may change for dragging** (builder check Q3): add an offset
  form `@layout(dx: n, dy: n)` (relative to the focus's automatic position) and
  make the "shift tree so the leftmost focus is at x = 0" rule independent of
  pins, so dragging one focus never moves the others. Dragging writes `dx/dy`
  by default; dropping exactly on a grid slot next to a focus offers
  `below/rightOf/leftOf`; an explicit "Pin here" writes `x/y`. Contract 1 §4
  and contract 2 §7 are updated; existing projects' generated x/y may shift
  once (note in CHANGELOG).
- **Generic schema-driven Inspector** (builder check Q4): the Inspector edits
  any construct from its schema (fields by type, clauses as condition lists,
  `refs` clauses as reference pickers, blocks as effect/condition lists,
  children as sub-items). The focus tree and event editors are specialised
  scene views on top of it. `test`/`expect` and part 3's constructs therefore
  get an Inspector without new UI code. Declarations without a schema
  (functions, classes, extend) open in a code tab.
- Focuses/events produced by comptime code, classes or libraries are shown
  read-only with a link to their source.

## 11. Left to the builder
- Exact widget implementations, styling, icon decoding approach, threading
  model details, how drag-snapping offers relative layout, packaging
  (`march studio` subcommand vs separate install).
