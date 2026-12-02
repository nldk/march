# MARCH Studio Part 3 Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Visual editors for national spirits, decisions and characters (in-game-style previews), plus the four language gaps: targeted decisions, decisions in vanilla categories, spirit research/equipment bonuses, mod-defined traits.

**Architecture:** Task 0 (coordinator) creates three view crates and pins the `Visuals` template methods; then four tracks run in parallel — one per editor and one for the language gaps — each owning its crate (plus named additive changes), writing its own detailed TDD plan from its brief, as in parts 1–2.

**Tech Stack:** Rust 2024, egui/eframe 0.37 (wgpu), existing march-* crates (march-edit, march-studio-ui, march-studio-inspector, march-studio-map picker, march-gamepack visuals, march-hoi4).

**Spec:** `docs/superpowers/specs/2026-12-02-march-studio-part3-design.md`

## Global Constraints
- Same rules as parts 1–2: game-agnostic core (no `hoi4` in core `src/`), HOI4 look only via `march_gamepack::visuals` implemented in march-hoi4, game files read at runtime and never copied, all edits as `march_edit::EditOp`, both themes (Wartime default, Slate) polished per part-1 spec §8a.
- Views follow the event/focus pattern: `View::new(DeclPath)` + `fn ui(&mut self, ui: &mut egui::Ui, cx: &mut StudioCtx)`.
- Reuse the Inspector's condition/effect lists, modifier rows and pickers; reuse the part-2 map picker (`cx.picker.request`) for every country/state target; reuse `march_studio_ui::pick` for writing picked values.
- Preview data comes from the checked program and pack data (same as the build).
- Machine has 14 GB RAM and several agents build at once: run cargo with `CARGO_BUILD_JOBS=3`.

## Review Focus
1. A spirit with a modifier the game shows inverted (higher = worse, e.g. consumer goods factories) → preview colours it red for positive values like the game (`modifier_sign_follows_game_convention`, Track 1).
2. Decisions edited in a vanilla category the mod extends → vanilla decisions stay untouched and read-only; reordering only moves the mod's own (`vanilla_decisions_are_read_only`, Track 2).
3. A character with no portrait / missing portrait sprite → placeholder card, no crash (`missing_portrait_uses_placeholder`, Track 3).
4. A trait used on a role it doesn't apply to (country-leader trait on a general) → checker error, and the editor's trait picker never offers it (`trait_kind_mismatch_is_an_error`, Track 4; `trait_picker_filters_by_role`, Track 3).
5. Targeted decision whose target is a state picked on the map → generated script uses the game's state-target form and the decision's blocks are typed with the target scope (`targeted_state_decision_script`, Track 4).

---

### Task 0: Skeleton crates and pinned Visuals templates (coordinator)
- Crates `march-studio-spirit`, `march-studio-decision`, `march-studio-character`, each with `pub struct SpiritView/DecisionView/CharacterView { pub decl: DeclPath }`, `new(DeclPath)`, `ui(&mut self, ui, cx)` (`todo!()`), workspace deps; shell seam entries that open them for `spirit` / `decisionCategory` / `character` declarations (behind the panic-catching seam).
- `march_gamepack::visuals::Visuals` gains default-`None` methods: `fn spirit_tooltip(&self) -> Option<&TooltipTemplate>`, `fn decision_panel(&self) -> Option<&DecisionPanelTemplate>`, `fn character_card(&self) -> Option<&CharacterCardTemplate>`, with the three template structs defined (fields chosen by Tracks 1–3 additively; start with size + text styles + optional sprite names, like `EventWindowTemplate`).

### Track 1 — Spirit editor (`march-studio-spirit`, HOI4 `spirit_tooltip`)
Tooltip-style preview (icon, name, description, modifiers coloured by the game's good/bad convention — derive from pack modifier data; add a `good_when` / sign field to `[[modifier]]` data additively, verified against the game's modifier docs/vanilla localisation), click-to-edit name/desc, icon picker (game `GFX_idea_*` via SpriteCache `sprite_names("GFX_idea_")` + mod icons), modifier list via the Inspector's modifier rows + grouped picker, allowed/available/cancel, on add/remove effects, research/equipment bonus display once Track 4 lands (behind a check for the fields), "Used by" (focuses/decisions/events that add/remove/check it, from symbols). Tests incl. `modifier_sign_follows_game_convention`; screenshots both themes.

### Track 2 — Decision editor (`march-studio-decision`, HOI4 `decision_panel`)
Category panel preview (icons, names, cost, duration; conditional decisions greyed with condition summary on hover), drag to reorder (source order via EditOps), "+ New decision", selected decision side panel (cost, days, once only, visible/available/activation, complete/remove/timeout, AI weight, mission fields, targeted fields once Track 4 lands), category settings; vanilla categories (once Track 4 lands): show the game's decisions read-only with a "vanilla" badge. Tests incl. `vanilla_decisions_are_read_only`, reorder ops; screenshots.

### Track 3 — Character editor (`march-studio-character`, HOI4 `character_card`)
Character card preview (portrait via SpriteCache from the game's portrait GFX, name, roles with key data, trait chips), portrait picker (game portraits + drop PNG → copy into `icons/portraits/` and reference it; extend the asset group spec in the HOI4 pack if needed), role toggles with settings (country leader ideology, advisor slot/cost, commander skills, navy leader), trait picker filtered by role (game traits from GameData + the mod's `trait` declarations once Track 4 lands), "recruited by … / used in" list. Hierarchy shows roles as children. Tests incl. `missing_portrait_uses_placeholder`, `trait_picker_filters_by_role`; screenshots.

### Track 4 — Language gaps (packs/hoi4/lib, march-hoi4 hooks, pack data, march-sema where needed)
1. Targeted decisions (country/state targets; `target_trigger`, `targets`, `target_array`, `state_target`, `on_map_area` — verify every field against vanilla 1.20 decisions), target-scope typing in blocks; `targeted_state_decision_script`.
2. Mod decisions in vanilla categories (`decision X in category <vanilla_id>` or similar), checked against the game's categories in GameData, written without replacing the vanilla category.
3. Spirit `researchBonus` / `equipmentBonus` (and `targetedModifier`, `rule` if cheap) typed from game data.
4. `trait` construct for mod-defined traits (country leader, unit leader, and other kinds vanilla has), with modifiers; checked use in characters (`trait_kind_mismatch_is_an_error`).
Contracts, guide, examples, CHANGELOG; ignored real-install tests for names. Publish each gap in a self-contained commit and tell the coordinator, so Tracks 1–3 can build on it early.
