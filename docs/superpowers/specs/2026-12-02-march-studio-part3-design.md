# MARCH Studio — Part 3 Design (national spirits, decisions, characters)

Date: 2026-12-02
Parent: `docs/superpowers/specs/2026-12-01-march-studio-part1-design.md` (§1 parts list)
Builds on: Studio part 1 (shell, document model, Inspector, focus/event editors,
pack `Visuals`), part 2 (map picker), and the `spirit` / `decisionCategory` /
`decision` / `character` constructs (`docs/superpowers/specs/2026-12-01-march-ideas-decisions-characters.md`).
Mockup: `.superpowers/brainstorm/25614-1796214333/content/part3-editors.html`
(approved by the user as shown).

## 1. Intent and why

The user wants to make HOI4 mods mostly visually ("you should be able to do
anything"). Part 1 gave visual editors for focus trees and events; the generic
Inspector already edits spirits, decisions and characters field by field.
Part 3 gives them the same treatment as events: a scene tab with an
**in-game-style preview** you edit directly, so the user sees what players
will see. The user also chose to close the **four language gaps** in these
areas so the editors don't send them back to raw Paradox script for the
interesting parts.

## 2. Goals, non-goals, anti-goals

### Goals
**Visual editors (one scene view per kind, decided by the user — option 1):**
- **Spirit editor**: preview drawn like the in-game idea tooltip (icon, name,
  description, modifiers coloured good/bad per the game's sign convention,
  research/equipment bonuses once gap 3 exists); click-to-edit name and
  description; icon picker (game idea sprites `GFX_idea_*` + mod icons) with
  search; modifier list with the grouped, searchable modifier picker and typed
  value inputs; allowed/available/cancel conditions; on add/on remove effects;
  "Used by" list (focuses, decisions, events that add/remove/check it).
- **Decision editor (category view)**: preview drawn like the decisions panel —
  the whole category with each decision's icon, name, cost, duration;
  unavailable ones greyed (evaluated against nothing at edit time = shown as
  "conditional"); drag to reorder decisions (source order); "+ New decision";
  selected decision edited in the side panel and Inspector (cost, days, once
  only, visible/available/activation, complete/remove/timeout effects, AI
  weight, mission fields, targeted fields once gap 1 exists); category settings
  (icon, picture, visible, allowed, target country).
- **Character editor**: character card preview (portrait, name, roles with
  their key data, traits as chips); portrait picker (game portraits via their
  GFX + drop a PNG into the mod's icons/portraits folder); roles as toggles
  (country leader, advisor, corps commander/field marshal, navy leader) each
  with its settings; trait picker filtered by role (game traits + the mod's own
  traits once gap 4 exists); "recruited by <tag> in 1936" and where else the
  character is recruited/used.
- **Hierarchy**: groups for spirits, decision categories (with decisions as
  children), characters (with roles as children); "+ New" for each; double-click
  opens the editor.
- **Polish** per part 1 §8a in both themes (Wartime, Slate); screenshots
  reviewed.

**Language gaps (decided by the user — include all four):**
1. **Targeted decisions**: decisions on a target country or state
   (`target_trigger`, `targets`, `target_array`, `state_target`, `on_map_area`
   and related fields — verify against vanilla 1.20), with `FROM`/target scope
   typing in their blocks; in the editor, targets use the part-2 map picker.
2. **Adding to vanilla categories**: a mod's decisions can go into an existing
   game category (e.g. `decision X in category political_actions`), checked
   against the game's categories (GameData), written to the right file without
   replacing the vanilla category.
3. **Spirit research/equipment bonuses** (and `targeted_modifier`, `rule` if
   cheap): typed blocks with research categories/equipment types from game data,
   shown in the preview.
4. **Mod-defined traits**: a `trait` construct (country leader traits, unit
   leader traits — the different trait kinds vanilla has) with modifiers, usable
   in characters and checked; written to the right common/ files.

### Non-goals (part 3)
- 1936 setup editing (part 4), map editing (part 5).
- Balance tools, AI simulation.

### Anti-goals
- Previews that disagree with what the game shows (wrong colours, wrong sign
  convention, missing modifiers) — preview data comes from the same checked
  program and pack data as the build.
- Editors that can express things the language can't, or silently drop code.
- Any regression of the part 1 guarantees (source-preserving edits, undo,
  save/conflict behaviour, game-agnostic core).

## 3. Constraints
- Same stack and rules as parts 1–2 (egui 0.37/wgpu, game-agnostic core,
  HOI4 specifics in march-hoi4 behind pack capabilities, never copy game files,
  edits via `march_edit::EditOp`).
- Previews' HOI4 look via the pack's `Visuals` capability (extend it with
  spirit-tooltip, decision-panel and character-card templates), like the event
  window.
- Builds against the shared Inspector widgets (condition/effect lists, modifier
  rows, pickers) rather than duplicating them.

## 4. Approaches considered
| Option | Trade-off |
|---|---|
| **One editor per kind (chosen)** | In-game look and direct interactions (drag decisions, drop portraits, click-to-edit); consistent with event/focus editors; more code per kind. |
| Generic preview system from pack data | New kinds/games get previews for free; plainer previews; special interactions still need custom code. |
| Inspector improvements only | Least work; no in-game view; doesn't match the approved mockups. |

## 5. Architecture
- New crates `march-studio-spirit`, `march-studio-decision`,
  `march-studio-character` (each `View::new(DeclPath)` + `ui(ui, cx)` like the
  event/focus views), registered in the shell's seams.
- Shared pickers (modifier picker, icon/portrait picker, trait picker) live in
  `march-studio-inspector` (or `march-studio-ui` widgets) so the Inspector and
  the views use the same ones.
- `march-gamepack::visuals` gains `spirit_tooltip()`, `decision_panel()`,
  `character_card()` templates (default None → generic look); HOI4 values from
  the 1.20 `interface/*.gui`/`.gfx` files read at runtime.
- Language gaps: pack constructs in `packs/hoi4/lib/*.march`, hooks in
  march-hoi4, pack data (overlay), checker support where scope typing is needed
  (targets), contracts + guide + examples.

## 6. Decided by the user
- Part 3 = visual editors for spirits, decisions, characters as in the approved
  mockup.
- Include all four language gaps.
- One editor per kind (option 1).

## 7. My calls (correctable)
- "Unavailable" decisions in the preview are shown as *conditional* (greyed
  with the condition summary on hover), since availability depends on game
  state at edit time.
- Trait picker filtered by role; portrait drop copies the PNG into
  `icons/portraits/` and uses the asset pipeline.
- "Used by" lists from the checker's symbols, like the event editor's
  "Fired by".
- Mod-defined traits get their own construct (`trait`) rather than inline
  definitions inside characters.
- When a mod adds decisions to a vanilla category (gap 2), the decision panel
  preview shows that category with the mod's decisions editable and the
  game's own decisions listed read-only (greyed, with a "vanilla" badge), so
  the user sees the category as players will.

## 8. Left to the builder
Exact construct syntax for the gap features (in the style of existing
constructs), preview layouts within the game's look, widget details, file
placement in the generated mod.
